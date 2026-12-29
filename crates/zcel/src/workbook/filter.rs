//! Sorting from the Data menu, and the AutoFilter: dropdown buttons on its
//! headings and the menu of a column's values they open, with a search
//! box over the values, number, text and date conditions (Excel's Custom
//! AutoFilter dialog among them), and filtering by cell colour, font
//! colour and icon.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, ElementId, KeyDownEvent, Menu, MenuItem, MouseButton, MouseDownEvent,
    MouseMoveEvent, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};
use zcel_core::{
    CellRange, CellRef, CellValue, Color, ColumnFilter, Condition, Criteria, DateSystem,
    DynamicKind, FilterColors, FilterOp, FilterScope, IconStyle, LookPart, SheetId, SortBy,
    TextBuffer,
};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::dialog_field::{column, framed, row};
use super::document::Notice;
use super::filter_dates::{DateTree, Tick};
use super::sort_warning::Asking;
use super::text_input::TextTarget;
use super::{
    Cancel, Confirm, MoveDown, MoveLeft, MoveRight, MoveUp, TabNext, TabPrev, Workbook, chrome,
    colors, controls, dialog, flyout, sheet_look, widgets,
};
use crate::state::{FilterKind, GridState, SortScope};
use crate::workbook::tokens::{self, TokenStyle};
use gpui::Role;
use gpui::accesskit::HasPopup;

/// Excel's flyout is 267 wide; its search box and its checked list are
/// 230 wide from 30, 7 from the right edge, the box 22 high and a row of
/// the list 18. Excel's flyout opens with a list 251 high and is resized
/// by a grip; zcel's has no grip, and its list is 251 high or as much of
/// that as the window has room for under the heading.
const MENU_W: f32 = 267.;
const INSET_X: f32 = 30.;
const INSET_R: f32 = 7.;
const SEARCH_H: f32 = 22.;
const ROW_H: f32 = 18.;
const LIST_H: f32 = 251.;
/// Each level of the tree of dates stands this far in from the one above,
/// beside the button that opens it.
const LEVEL_X: f32 = 11.;
const OPENER_W: f32 = 14.;
/// The least of the list a short window leaves: four rows.
const LIST_MIN_H: f32 = 4. * ROW_H;
/// What the flyout holds besides its menu rows and its list: the search
/// box, OK and Cancel, and the space round them.
const REST_H: f32 = 84.;
/// OK of the flyout is as wide as Cancel, 51.
const BUTTON_MIN_W: f32 = 51.;
/// Where a heading and a colour of the Filter by Color submenu start.
const SUB_HEADING_X: f32 = 15.;
/// The tallest a submenu grows before it scrolls.
const SUB_MAX_H: f32 = 440.;
/// The Custom AutoFilter dialog is 609 wide, its conditions 165, and And
/// and Or stand 40 in from them.
const CUSTOM_W: f32 = 609.;
const CONDITION_W: f32 = 165.;
const AND_OR_X: f32 = 40.;
/// Top 10 AutoFilter is 295 wide: two combo boxes of 96 round a spin box
/// of 61.
const TOP_W: f32 = 295.;
const TOP_COMBO_W: f32 = 96.;
const TOP_SPIN_W: f32 = 61.;
const MENU_CONTEXT: &str = "FilterMenu";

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
    /// The column's dates, listed as a tree before its other values.
    dates: DateTree,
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
    /// The column's colours and icons, for Filter by Color.
    colors: FilterColors,
    /// Whether the column is filtered now, which Clear Filter waits for.
    filtered: bool,
    /// Where the keyboard is in the flyout, and whether a key put it
    /// there: the pointer lights an item without the focus ring.
    zone: Zone,
    ring: bool,
    /// The open submenu and the item lit in it.
    sub: Option<(Sub, usize)>,
    /// Where the checked list is scrolled to.
    scroll: UniformListScrollHandle,
    /// The column's heading, as the Custom AutoFilter dialog names it.
    heading: String,
    top: bool,
    percent: bool,
    count: TextBuffer,
}

impl FilterMenu {
    /// What is searched for, in lower case.
    fn needle(&self) -> String {
        self.search.text().trim().to_lowercase()
    }

    /// The indices of the values the search leaves showing.
    fn shown(&self) -> Vec<usize> {
        let needle = self.needle();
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
            && self.dates.ticks(&self.needle()).all(|on| on)
            && (self.blanks.unwrap_or(true) || !self.search.text().is_empty())
    }

    /// Ticks or unticks every value the search shows.
    fn set_all(&mut self, on: bool) {
        for i in self.shown() {
            self.checked[i] = on;
        }
        self.dates.set_all(&self.needle(), on);
        if self.search.text().is_empty()
            && let Some(b) = &mut self.blanks
        {
            *b = on;
        }
    }

    /// The filter the ticks describe, `None` when everything shows.
    fn filter(&self) -> Option<ColumnFilter> {
        let every = self.checked.iter().all(|c| *c)
            && self.dates.ticks("").all(|on| on)
            && self.blanks.unwrap_or(true);
        (!every).then(|| ColumnFilter {
            values: self
                .values
                .iter()
                .zip(&self.checked)
                .filter(|(_, c)| **c)
                .map(|(v, _)| v.clone())
                .collect(),
            dates: self.dates.ticked(),
            blanks: self.blanks.unwrap_or(false),
            criteria: None,
            bounds: None,
        })
    }

    /// Whether typing meant for `field` goes to the field being typed
    /// into ([`Self::buffer`]). The menu's fields share one focus, so
    /// whichever is asked about stands for the current one; none takes
    /// typing while the keyboard is on the flyout's menu, list or buttons.
    pub(super) fn field_is(&self, _field: FilterField) -> bool {
        self.typing()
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
    /// The heading of its group in the submenus Sort by Color, when `sort`,
    /// and Filter by Color.
    fn heading(self, sort: bool) -> &'static str {
        match self {
            Self::Fill(_) if sort => "Sort by Cell Color",
            Self::Font(_) if sort => "Sort by Font Color",
            Self::Icon(..) if sort => "Sort by Cell Icon",
            Self::Fill(_) => "Filter by Cell Color",
            Self::Font(_) => "Filter by Font Color",
            Self::Icon(..) => "Filter by Cell Icon",
        }
    }

    /// What the submenu shows for it, and its name for a screen reader:
    /// a swatch of the fill, an "A" in the font's colour, the icon, or
    /// Excel's words for none.
    fn sample(self) -> (String, Div) {
        let swatch = || {
            div()
                .w(px(28.))
                .h(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(colors::stroke1())
        };
        let hex = |color: Color| format!("#{:06X}", color.to_rgb());
        match self {
            Self::Fill(Some(color)) => (
                format!("Cell color {}", hex(color)),
                swatch().bg(gpui::rgb(color.to_rgb())),
            ),
            Self::Fill(None) => ("No Fill".to_owned(), div().child("No Fill")),
            Self::Font(Some(color)) => (
                format!("Font color {}", hex(color)),
                swatch()
                    .text_color(gpui::rgb(color.to_rgb()))
                    .semibold()
                    .child("A"),
            ),
            Self::Font(None) => ("Automatic".to_owned(), div().child("Automatic")),
            Self::Icon(style, Some(index)) => {
                let (glyph, color) = style.glyph(usize::from(index));
                (
                    format!("Icon {}", index + 1),
                    div().text_color(gpui::rgb(color)).child(glyph),
                )
            }
            Self::Icon(_, None) => ("No Icon".to_owned(), div().child("No Icon")),
        }
    }

    fn criteria(self) -> Criteria {
        match self {
            Self::Fill(color) => Criteria::Color { color, font: false },
            Self::Font(color) => Criteria::Color { color, font: true },
            Self::Icon(style, index) => Criteria::Icon { style, index },
        }
    }

    /// What Sort by Color puts on top.
    fn sort_by(self) -> SortBy {
        match self {
            Self::Fill(color) => SortBy::Color { color, font: false },
            Self::Font(color) => SortBy::Color { color, font: true },
            Self::Icon(style, index) => SortBy::Icon { style, index },
        }
    }
}

/// Where the keyboard is in the open flyout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Zone {
    /// A row of the menu part, by its place in [`MENU_ROWS`].
    Item(usize),
    Search,
    /// A row of the checked list, by its place in [`FilterMenu::rows`].
    List(usize),
    Ok,
    Cancel,
}

/// A row of the flyout's menu part, in Excel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuRow {
    SortAscending,
    SortDescending,
    SortByColor,
    SheetView,
    Clear,
    ByColor,
    Conditions,
}

const MENU_ROWS: [MenuRow; 7] = [
    MenuRow::SortAscending,
    MenuRow::SortDescending,
    MenuRow::SortByColor,
    MenuRow::SheetView,
    MenuRow::Clear,
    MenuRow::ByColor,
    MenuRow::Conditions,
];

impl MenuRow {
    /// Whether a separator follows the row, as in Excel's flyout.
    fn ends_group(self) -> bool {
        matches!(self, Self::SortByColor | Self::SheetView | Self::Conditions)
    }

    /// The submenu the row opens.
    fn sub(self) -> Option<Sub> {
        match self {
            Self::SortByColor => Some(Sub::SortColors),
            Self::ByColor => Some(Sub::Colors),
            Self::Conditions => Some(Sub::Conditions),
            _ => None,
        }
    }

    fn icon(self) -> Option<&'static str> {
        match self {
            Self::SortAscending => Some("text_sort_ascending"),
            Self::SortDescending => Some("text_sort_descending"),
            Self::Clear => Some("filter_dismiss"),
            _ => None,
        }
    }

    /// How far down the flyout the row starts.
    fn top(self) -> f32 {
        let before = MENU_ROWS.iter().take_while(|row| **row != self);
        let separators = before.clone().filter(|row| row.ends_group()).count();
        flyout::MENU_PAD_Y
            + before.count() as f32 * flyout::ITEM_H
            + separators as f32 * flyout::SEPARATOR_H
    }
}

/// A submenu of the flyout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sub {
    /// Text, Number or Date Filters.
    Conditions,
    /// Filter by Color.
    Colors,
    /// Sort by Color, with Custom Sort after the colours.
    SortColors,
}

/// A row of the checked list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListRow {
    All,
    /// A year, month and so on of the tree of dates.
    Date(usize),
    Value(usize),
    Blanks,
}

/// A key of the flyout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
    Left,
    Right,
    Tab,
    BackTab,
    Enter,
    Space,
    Escape,
}

/// What a key of the flyout asks for, once the keyboard's place has
/// moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The key is the search box's own.
    Pass,
    Nothing,
    Run(MenuRow),
    /// The item at this place of the open submenu.
    Pick(usize),
    Confirm,
    Close,
}

/// How an item of the flyout is drawn and told to a screen reader.
#[derive(Default)]
struct ItemLook {
    icon: Option<&'static str>,
    submenu: bool,
    /// Whether its submenu is open.
    open: bool,
    checked: bool,
    enabled: bool,
    lit: bool,
    ring: bool,
    /// What a screen reader is told besides its name.
    says: Option<String>,
}

/// The places in a submenu of conditions before which Excel draws a
/// separator.
fn preset_breaks(kind: FilterKind) -> &'static [usize] {
    match kind {
        FilterKind::Number => &[2, 7, 10],
        FilterKind::Text => &[2, 4, 6],
        // Equals; Before to Between; the days, weeks, months, quarters
        // and years; Year to Date; All Dates in the Period; Custom.
        FilterKind::Date => &[1, 4, 7, 10, 13, 16, 19, 20, 36],
    }
}

impl FilterMenu {
    /// Whether typing goes to a text field: always in the two dialogs,
    /// and in the flyout while the keyboard is in the search box.
    fn typing(&self) -> bool {
        self.pane != Pane::Values || (self.zone == Zone::Search && self.sub.is_none())
    }

    /// A menu row's label as Excel writes it, `&` before its access key.
    fn row_label(&self, row: MenuRow) -> String {
        let label = match (row, self.kind) {
            (MenuRow::SortAscending, FilterKind::Text) => "&Sort A to Z",
            (MenuRow::SortAscending, FilterKind::Number) => "&Sort Smallest to Largest",
            (MenuRow::SortAscending, FilterKind::Date) => "&Sort Oldest to Newest",
            (MenuRow::SortDescending, FilterKind::Text) => "S&ort Z to A",
            (MenuRow::SortDescending, FilterKind::Number) => "S&ort Largest to Smallest",
            (MenuRow::SortDescending, FilterKind::Date) => "S&ort Newest to Oldest",
            (MenuRow::SortByColor, _) => "Sor&t by Color",
            (MenuRow::SheetView, _) => "Sheet &View",
            (MenuRow::Clear, _) => {
                return format!("&Clear Filter From \"{}\"", self.heading.replace('&', "&&"));
            }
            (MenuRow::ByColor, _) => "F&ilter by Color",
            (MenuRow::Conditions, FilterKind::Text) => "Text &Filters",
            (MenuRow::Conditions, FilterKind::Number) => "Number &Filters",
            (MenuRow::Conditions, FilterKind::Date) => "Date &Filters",
        };
        label.to_owned()
    }

    /// Whether a menu row can be chosen. Sheet views are Excel's and not
    /// zcel's: the row is shown disabled.
    fn row_enabled(&self, row: MenuRow) -> bool {
        match row {
            MenuRow::SheetView => false,
            MenuRow::Clear => self.criteria.is_some() || self.filtered,
            MenuRow::SortByColor | MenuRow::ByColor => !self.color_picks().is_empty(),
            _ => true,
        }
    }

    /// The enabled menu row with the access key `c`.
    fn row_with_key(&self, c: char) -> Option<usize> {
        let c = c.to_lowercase().next()?;
        MENU_ROWS.iter().position(|row| {
            let (text, key) = controls::access_label(&self.row_label(*row));
            self.row_enabled(*row) && controls::access_key(&text, key) == Some(c)
        })
    }

    /// What Sort by Color and Filter by Color offer: each fill, font colour and icon the
    /// column shows, in Excel's three groups. A group is offered when it
    /// has a colour or an icon, with its "none" among them.
    fn color_picks(&self) -> Vec<ColorPick> {
        let c = &self.colors;
        let mut picks = Vec::new();
        if c.fills.iter().any(Option::is_some) {
            picks.extend(c.fills.iter().map(|fill| ColorPick::Fill(*fill)));
        }
        if c.fonts.iter().any(Option::is_some) {
            picks.extend(c.fonts.iter().map(|font| ColorPick::Font(*font)));
        }
        if let Some((style, _)) = c.icons.iter().flatten().next().copied() {
            picks.extend(c.icons.iter().map(|icon| match icon {
                Some((style, index)) => ColorPick::Icon(*style, Some(*index)),
                None => ColorPick::Icon(style, None),
            }));
        }
        picks
    }

    /// The rows of the checked list: (Select All), the dates and the other
    /// values the search leaves, and (Blanks) when the column has empty cells and nothing
    /// is searched for.
    fn rows(&self) -> Vec<ListRow> {
        let mut rows = vec![ListRow::All];
        rows.extend(
            self.dates
                .shown(&self.needle())
                .into_iter()
                .map(ListRow::Date),
        );
        rows.extend(self.shown().into_iter().map(ListRow::Value));
        if self.blanks.is_some() && self.search.text().is_empty() {
            rows.push(ListRow::Blanks);
        }
        rows
    }

    fn list_label(&self, row: ListRow) -> SharedString {
        match row {
            ListRow::All => "(Select All)".into(),
            ListRow::Date(node) => self.dates.label(node).into(),
            ListRow::Value(i) => self.values[i].clone().into(),
            ListRow::Blanks => "(Blanks)".into(),
        }
    }

    fn list_checked(&self, row: ListRow) -> bool {
        match row {
            ListRow::All => self.all_checked(),
            ListRow::Date(node) => self.dates.tick(node) == Tick::On,
            ListRow::Value(i) => self.checked[i],
            ListRow::Blanks => self.blanks.unwrap_or(false),
        }
    }

    /// The tick of a row, which for (Select All) and a group of dates may
    /// stand for a part.
    fn list_tick(&self, row: ListRow) -> Tick {
        match row {
            ListRow::Date(node) => self.dates.tick(node),
            ListRow::All => {
                let needle = self.needle();
                let blanks = self.blanks.filter(|_| self.search.text().is_empty());
                let values = self.shown().into_iter().map(|i| self.checked[i]);
                Tick::of(values.chain(self.dates.ticks(&needle)).chain(blanks))
            }
            row => Tick::of([self.list_checked(row)]),
        }
    }

    /// Opens or closes the group of dates at the list's row `at`, as Right
    /// and Left do; Left on a closed one goes to the group it is in.
    fn open_dates(&mut self, at: usize, open: bool) {
        let rows = self.rows();
        let Some(ListRow::Date(node)) = rows.get(at).copied() else {
            return;
        };
        if self.dates.is_open(node) == Some(!open) {
            self.dates.set_open(node, open);
        } else if !open && let Some(parent) = self.dates.parent(node) {
            let at = rows.iter().position(|r| *r == ListRow::Date(parent));
            self.zone = at.map_or(self.zone, Zone::List);
        }
    }

    /// Ticks or clears a row of the list.
    fn toggle(&mut self, row: ListRow) {
        match row {
            ListRow::All => self.set_all(!self.all_checked()),
            ListRow::Date(node) => self.dates.toggle(node),
            ListRow::Value(i) => self.checked[i] = !self.checked[i],
            ListRow::Blanks => {
                if let Some(b) = &mut self.blanks {
                    *b = !*b;
                }
            }
        }
    }

    /// How many items the submenu `sub` has.
    fn sub_len(&self, sub: Sub) -> usize {
        match sub {
            Sub::Conditions => presets(self.kind).len(),
            Sub::Colors => self.color_picks().len(),
            Sub::SortColors => self.color_picks().len() + 1,
        }
    }

    /// Opens a submenu with its first item lit.
    fn open_sub(&mut self, sub: Sub) {
        if self.sub_len(sub) > 0 {
            self.sub = Some((sub, 0));
        }
    }

    /// The enabled menu row after (`forward`) or before the row `from`,
    /// or the first or last one with `None`.
    fn next_item(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        let enabled = |i: &usize| self.row_enabled(MENU_ROWS[*i]);
        match (from, forward) {
            (None, true) => (0..MENU_ROWS.len()).find(enabled),
            (None, false) => (0..MENU_ROWS.len()).rev().find(enabled),
            (Some(i), true) => (i + 1..MENU_ROWS.len()).find(enabled),
            (Some(i), false) => (0..i).rev().find(enabled),
        }
    }

    /// Puts the keyboard in the search box, its text selected so that
    /// typing replaces it.
    fn enter_search(&mut self) {
        self.zone = Zone::Search;
        self.field = FilterField::Search;
        self.search.select_all();
    }

    /// What `step` does in the flyout, as in Excel's: Up and Down move
    /// through the menu's rows, a submenu's items and the checked list;
    /// Right or Enter opens a row's submenu and Left or Escape closes
    /// it; Tab goes from the menu to the search box, the list, OK and
    /// Cancel, and round; Space ticks a row of the list; Enter is OK
    /// from the box and the list.
    fn press(&mut self, step: Step) -> Outcome {
        if let Some((sub, lit)) = self.sub {
            let last = self.sub_len(sub).saturating_sub(1);
            self.ring = true;
            match step {
                Step::Up => self.sub = Some((sub, lit.saturating_sub(1))),
                Step::Down => self.sub = Some((sub, (lit + 1).min(last))),
                Step::Enter | Step::Space => return Outcome::Pick(lit),
                Step::Left | Step::Escape | Step::Tab | Step::BackTab => self.sub = None,
                Step::Right => {}
            }
            return Outcome::Nothing;
        }
        if step == Step::Escape {
            return Outcome::Close;
        }
        // The caret's keys are the search box's.
        if self.zone == Zone::Search && matches!(step, Step::Left | Step::Right | Step::Space) {
            return Outcome::Pass;
        }
        self.ring = true;
        let last_row = self.rows().len().saturating_sub(1);
        match (self.zone, step) {
            (zone, Step::Tab | Step::BackTab) => {
                let forward = step == Step::Tab;
                let item = |menu: &Self| match menu.next_item(None, true) {
                    Some(i) => Zone::Item(i),
                    None => Zone::Search,
                };
                let to = match (zone, forward) {
                    (Zone::Item(_), true) | (Zone::List(_), false) => Zone::Search,
                    (Zone::Search, true) | (Zone::Ok, false) => Zone::List(0),
                    (Zone::List(_), true) | (Zone::Cancel, false) => Zone::Ok,
                    (Zone::Ok, true) => Zone::Cancel,
                    (Zone::Cancel, true) | (Zone::Search, false) => item(self),
                    (Zone::Item(_), false) => Zone::Cancel,
                };
                match to {
                    Zone::Search => self.enter_search(),
                    to => self.zone = to,
                }
            }
            (Zone::Item(i), Step::Up | Step::Down) => {
                if let Some(to) = self.next_item(Some(i), step == Step::Down) {
                    self.zone = Zone::Item(to);
                } else if step == Step::Down {
                    // Past the menu's last row is the search box.
                    self.enter_search();
                }
            }
            (Zone::Item(i), Step::Enter | Step::Space) => return Outcome::Run(MENU_ROWS[i]),
            (Zone::Item(i), Step::Right) if MENU_ROWS[i].sub().is_some() => {
                return Outcome::Run(MENU_ROWS[i]);
            }
            (Zone::Search, Step::Down) => self.zone = Zone::List(0),
            (Zone::Search, Step::Up) => {
                if let Some(to) = self.next_item(None, false) {
                    self.zone = Zone::Item(to);
                }
            }
            (Zone::List(0), Step::Up) => self.enter_search(),
            (Zone::List(row), Step::Up) => self.zone = Zone::List(row - 1),
            (Zone::List(row), Step::Down) => self.zone = Zone::List((row + 1).min(last_row)),
            (Zone::List(row), Step::Left | Step::Right) => {
                self.open_dates(row, step == Step::Right);
            }
            (Zone::List(row), Step::Space) => {
                if let Some(row) = self.rows().get(row).copied() {
                    self.toggle(row);
                }
            }
            (Zone::Search | Zone::List(_) | Zone::Ok, Step::Enter) => return Outcome::Confirm,
            (Zone::Ok, Step::Space) => return Outcome::Confirm,
            (Zone::Cancel, Step::Enter | Step::Space) => return Outcome::Close,
            (Zone::Ok, Step::Right) => self.zone = Zone::Cancel,
            (Zone::Cancel, Step::Left) => self.zone = Zone::Ok,
            _ => {}
        }
        Outcome::Nothing
    }
}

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

/// The cell menu's Sort, with Excel's commands in its order.
pub(super) fn sort_submenu(state: &GridState, up: &'static str, down: &'static str) -> MenuItem {
    let grouped = state.is_grouped();
    let by_look = grouped || state.active_pivot().is_some();
    MenuItem::submenu(Menu {
        disabled: false,
        name: "Sort".into(),
        items: vec![
            MenuItem::action(up, super::SortAscending).disabled(grouped),
            MenuItem::action(down, super::SortDescending).disabled(grouped),
            MenuItem::action("Put Selected Cell Color On Top", super::PutCellColorOnTop)
                .disabled(by_look),
            MenuItem::action("Put Selected Font Color On Top", super::PutFontColorOnTop)
                .disabled(by_look),
            MenuItem::action("Put Selected Formatting Icon On Top", super::PutIconOnTop)
                .disabled(by_look),
            MenuItem::action("Custom Sort\u{2026}", super::sort::SortDialog).disabled(by_look),
        ],
    })
}

impl Workbook {
    /// Data > Sort: by the active cell's column.
    pub(super) fn sort(&mut self, descending: bool, window: &mut Window, cx: &mut Context<Self>) {
        // In a PivotTable, the field at the cell.
        if self.state.active_pivot().is_some() {
            self.refusable(cx, |s| s.sort_pivot_by_active(descending).unwrap_or(Ok(())));
            return;
        }
        // Text that cannot be entered keeps its editor.
        if !self.state.commit() {
            cx.notify();
            return;
        }
        if !self.asks_to_expand(Asking::Sort { descending }, window, cx) {
            self.sort_cells(descending, false, cx);
        }
    }

    /// Sorts the cells selected, or with `expand` the data around them.
    pub(super) fn sort_cells(&mut self, descending: bool, expand: bool, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.sort_by_active(descending, expand));
        self.report(result);
    }

    /// Put Selected Cell Color, Font Color or Formatting Icon On Top.
    pub(super) fn put_on_top(
        &mut self,
        part: LookPart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.is_grouped() {
            self.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
            cx.notify();
            return;
        }
        if self.state.active_pivot().is_some() {
            self.notice = Some(Notice::error("A PivotTable is sorted by its values"));
            cx.notify();
            return;
        }
        if !self.state.commit() {
            cx.notify();
            return;
        }
        if !self.asks_to_expand(Asking::OnTop(part), window, cx) {
            self.put_cells_on_top(part, false, cx);
        }
    }

    /// Puts the cells that look like the active one on top, of the cells
    /// selected or with `expand` of the data around them.
    pub(super) fn put_cells_on_top(
        &mut self,
        part: LookPart,
        expand: bool,
        cx: &mut Context<Self>,
    ) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.put_look_on_top(part, expand));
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
                .filter(|col| (first..=last).contains(col) && !filter.buttonless.contains_key(col))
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
        let (left, top, side) = self.dropdown_at(col, row_h, false);
        let look = if filtered {
            sheet_look::Dropdown::Filtered
        } else {
            sheet_look::Dropdown::Arrow
        };
        let name = format!("Filter {}", zcel_core::column_name(col));
        let button = Access::new(Role::Button, name)
            .description(if filtered { "Filtered" } else { "" })
            .popup(HasPopup::Menu)
            .expanded(false)
            .apply(div().id(("filter-button", col as usize)))
            .cursor_pointer()
            .child(sheet_look::dropdown_button(side, look));
        let open: Press = Rc::new(move |this, window, cx| {
            this.open_filter_menu(scope.clone(), col, window, cx);
        });
        let button = on_expand(button, false, cx, open.clone()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                open(this, window, cx);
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
            .filter(|(_, f)| {
                f.header_row() == active.row
                    && f.range.contains_col(active.col)
                    && !f.buttonless.contains_key(&active.col)
            })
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
        // It lists values, which a calculation under way may still change.
        if self.is_calculating() {
            return;
        }
        // Nothing filters in a group, in Excel either.
        if self.state.is_grouped() {
            self.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
            cx.notify();
            return;
        }
        if !self.state.commit() {
            return;
        }
        let list = self.state.filter_list_in(&scope, col);
        let current = self
            .state
            .filter_in(&scope)
            .and_then(|f| f.columns.get(&col))
            .cloned();
        let (values, checked) = list.values.into_iter().unzip();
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
            dates: DateTree::new(list.dates),
            values,
            checked,
            blanks: list.blanks,
            criteria,
            pane: Pane::Values,
            search: TextBuffer::default(),
            field: FilterField::Search,
            first_op: CustomOp::Equals,
            first: TextBuffer::default(),
            and: true,
            second_op: None,
            second: TextBuffer::default(),
            colors,
            filtered: current.is_some(),
            zone: Zone::Search,
            ring: false,
            sub: None,
            scroll: UniformListScrollHandle::new(),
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
        // One begun under the menu: what was ticked stays, to be taken
        // after it.
        if self.is_calculating() {
            return;
        }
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

    /// A text field of the flyout or of one of its two dialogs, named
    /// `name`: the shared field of a dialog, on the menu's own text.
    #[track_caller]
    fn filter_field(
        &self,
        field: FilterField,
        name: &str,
        menu: &FilterMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let buffer = match field {
            FilterField::Search => &menu.search,
            FilterField::First => &menu.first,
            FilterField::Second => &menu.second,
            FilterField::Count => &menu.count,
        };
        self.dialog_field(
            TextTarget::Filter(field),
            name,
            buffer.text(),
            menu.field == field && menu.typing(),
            false,
            window,
            cx,
            move |this, _, cx| {
                this.edit_filter_menu(cx, |m| {
                    m.field = field;
                    if field == FilterField::Search {
                        m.zone = Zone::Search;
                        m.sub = None;
                    }
                });
            },
        )
    }

    /// The open AutoFilter: Excel's flyout under the heading, or, once a
    /// condition is being typed, its Custom AutoFilter or Top 10
    /// AutoFilter dialog.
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
        let header = filter?.header_row();
        let menu = self.filter_menu.as_ref()?;
        // All three hold the keyboard with the flyout's focus, as a menu
        // does (`keyboard.rs`).
        let part = super::keyboard::Part::Menu;
        match menu.pane {
            Pane::Values => Some(super::keyboard::drawing(part, || {
                self.render_filter_flyout(menu, header, window, cx)
            })),
            Pane::Custom => Some(dialog::scope_as(part, || {
                self.render_filter_custom(menu, window, cx)
            })),
            Pane::Top => Some(dialog::scope_as(part, || {
                self.render_filter_top(menu, window, cx)
            })),
        }
    }

    /// A key in the flyout: moves the keyboard's place in it, or runs
    /// what the place it is on does.
    fn filter_key(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.filter_menu else {
            return;
        };
        let outcome = menu.press(step);
        if let Zone::List(row) = menu.zone {
            menu.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        match outcome {
            Outcome::Pass => cx.propagate(),
            Outcome::Nothing => cx.notify(),
            Outcome::Run(row) => self.run_filter_row(row, window, cx),
            Outcome::Pick(at) => self.pick_filter_sub(at, window, cx),
            Outcome::Confirm => self.confirm_filter_menu(window, cx),
            Outcome::Close => self.close_filter_menu(window, cx),
        }
    }

    /// Runs a row of the flyout's menu: sorts, clears the filter, or
    /// opens the row's submenu.
    fn run_filter_row(&mut self, row: MenuRow, window: &mut Window, cx: &mut Context<Self>) {
        let Some((scope, col)) = self.filter_menu.as_ref().map(|m| (m.scope.clone(), m.col)) else {
            return;
        };
        match row {
            MenuRow::SortAscending | MenuRow::SortDescending if self.is_calculating() => {}
            MenuRow::SortAscending | MenuRow::SortDescending => {
                let descending = row == MenuRow::SortDescending;
                self.close_filter_menu(window, cx);
                let mut result = Ok(());
                self.update(cx, |s| {
                    result = s.sort_filter_column_in(&scope, col, descending);
                });
                self.report(result);
            }
            MenuRow::Clear => self.apply_column_filter(None, window, cx),
            MenuRow::ByColor => self.edit_filter_menu(cx, |m| m.open_sub(Sub::Colors)),
            MenuRow::Conditions => self.edit_filter_menu(cx, |m| m.open_sub(Sub::Conditions)),
            MenuRow::SortByColor => self.edit_filter_menu(cx, |m| m.open_sub(Sub::SortColors)),
            // Shown as Excel shows it, and not zcel's to run.
            MenuRow::SheetView => {}
        }
    }

    /// Takes the item `at` of the open submenu.
    fn pick_filter_sub(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let calculating = self.is_calculating();
        let Some(menu) = &mut self.filter_menu else {
            return;
        };
        let Some((sub, _)) = menu.sub.take() else {
            return;
        };
        match sub {
            Sub::Conditions => {
                if let Some((_, preset)) = presets(menu.kind).get(at).copied() {
                    self.pick_filter_preset(preset, window, cx);
                }
            }
            Sub::Colors => {
                if let Some(pick) = menu.color_picks().get(at).copied() {
                    let filter = ColumnFilter::by(pick.criteria());
                    self.apply_column_filter(Some(filter), window, cx);
                }
            }
            Sub::SortColors if calculating => {}
            Sub::SortColors => {
                let (scope, col) = (menu.scope.clone(), menu.col);
                let pick = menu.color_picks().get(at).copied();
                self.close_filter_menu(window, cx);
                match pick {
                    Some(pick) => {
                        let mut result = Ok(());
                        self.update(cx, |s| {
                            result = s.sort_filter_by_look(&scope, col, pick.sort_by());
                        });
                        self.report(result);
                    }
                    None => self.custom_sort_of_filter(&scope, col, window, cx),
                }
            }
        }
        cx.notify();
    }

    /// Custom Sort after the colours: the Sort dialog on the filter's data.
    fn custom_sort_of_filter(
        &mut self,
        scope: &FilterScope,
        col: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((filter, data)) = self
            .state
            .filter_in(scope)
            .and_then(|f| Some((f, f.data()?)))
        else {
            return;
        };
        let start = CellRef::new(filter.header_row(), data.start.col);
        let scope = SortScope {
            range: CellRange::new(start, data.end),
            header: true,
            above: false,
        };
        self.show_sort_dialog_of(scope, col, window, cx);
    }

    /// An item of the flyout or of its submenu, drawn as a menu's
    /// (`flyout::item`): `written` is its label with `&` before its
    /// access key, `press` what choosing it runs, and `point` what the
    /// pointer over it does to the menu (whether anything changed).
    fn filter_item(
        id: ElementId,
        written: &str,
        look: ItemLook,
        cx: &mut Context<Self>,
        press: Press,
        point: impl Fn(&mut FilterMenu) -> bool + 'static,
    ) -> Stateful<Div> {
        let (text, key) = controls::access_label(written);
        let access = controls::access_key(&text, key);
        let mut el = Access::new(Role::MenuItem, text.clone())
            .disabled(!look.enabled)
            .access_key(access.map(|c| c.to_uppercase().to_string()))
            .current(look.lit && look.ring);
        if look.submenu {
            el = el.popup(HasPopup::Menu).expanded(look.open);
        }
        if let Some(text) = look.says {
            el = el.description(text);
        }
        let el = el.apply(div().id(id));
        let el = if look.enabled {
            on_press(el, cx, press.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        press(this, window, cx);
                    }),
                )
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                    if let Some(menu) = &mut this.filter_menu
                        && point(menu)
                    {
                        cx.notify();
                    }
                }))
        } else {
            el
        };
        flyout::item(
            el,
            flyout::Item {
                icon: look.icon,
                label: controls::underlined(&text, key),
                shortcut: None,
                submenu: look.submenu,
                checked: look.checked,
                enabled: look.enabled,
                lit: look.lit,
                ring: look.ring,
            },
        )
    }

    /// Excel's AutoFilter flyout: the sort items, the colour and the
    /// condition submenus, the search box, the checked list of the
    /// column's values with (Select All), and OK and Cancel. It is drawn
    /// as a flyout is (`flyout.rs`), to the measurements of Excel's: 267
    /// wide, the box and the list 230 wide from 30.
    fn render_filter_flyout(
        &self,
        menu: &FilterMenu,
        header: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let viewport = window.viewport_size();
        let left = (self.grid_left() + self.state.header_width() + self.col_x(menu.col))
            .clamp(0., (f32::from(viewport.width) - MENU_W).max(0.));
        // Below the bars above the grid, the column headers, and the
        // heading row, wherever frozen and hidden rows put it.
        let top = self.grid_top() + self.state.header_height() + self.row_y(header + 1);
        // The list takes what the window leaves below the menu's rows.
        let rows_h = MenuRow::Conditions.top() + flyout::ITEM_H + flyout::SEPARATOR_H;
        let room = f32::from(viewport.height) - top - rows_h - REST_H;
        let list_h = room.clamp(LIST_MIN_H, LIST_H);
        let in_menu = menu.sub.is_none();
        let mut items: Vec<AnyElement> = Vec::new();
        for (i, row) in MENU_ROWS.into_iter().enumerate() {
            let look = ItemLook {
                icon: row.icon(),
                submenu: row.sub().is_some(),
                open: row.sub().is_some() && menu.sub.map(|(s, _)| s) == row.sub(),
                checked: row == MenuRow::Conditions && menu.criteria.is_some(),
                enabled: menu.row_enabled(row),
                lit: menu.zone == Zone::Item(i),
                ring: menu.ring && in_menu,
                says: (row == MenuRow::Conditions)
                    .then(|| menu.criteria.clone())
                    .flatten()
                    .map(|text| format!("Filtered: {text}")),
            };
            let press: Press = Rc::new(move |this, window, cx| {
                this.edit_filter_menu(cx, |m| {
                    m.zone = Zone::Item(i);
                    m.ring = false;
                });
                this.run_filter_row(row, window, cx);
            });
            let item = Self::filter_item(
                ElementId::from(("filter-item", i)),
                &menu.row_label(row),
                look,
                cx,
                press,
                move |m| {
                    let moved = m.zone != Zone::Item(i) || m.ring;
                    m.zone = Zone::Item(i);
                    m.ring = false;
                    // Another row's submenu closes as the pointer comes
                    // to this one.
                    if m.sub.is_some_and(|(s, _)| Some(s) != row.sub()) {
                        m.sub = None;
                        return true;
                    }
                    moved
                },
            );
            // A condition the list cannot show is said where it is set.
            items.push(match &menu.criteria {
                Some(text) if row == MenuRow::Conditions => {
                    controls::tooltip(item, format!("Filtered: {text}")).into_any_element()
                }
                _ => item.into_any_element(),
            });
            if row.ends_group() {
                items.push(flyout::separator().into_any_element());
            }
        }

        // The search box, with Excel's word in it while it is empty.
        let search = self
            .filter_field(FilterField::Search, "Search", menu, window, cx)
            .relative()
            .h(px(SEARCH_H))
            .when(menu.search.text().is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(tokens::SPACE_8))
                        .text_color(colors::fg3())
                        .child("Search"),
                )
            });
        let rows = menu.rows();
        let list_focus = match menu.zone {
            Zone::List(row) if menu.ring => Some(row),
            _ => None,
        };
        let list = uniform_list(
            "filter-values",
            rows.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let Some(menu) = &this.filter_menu else {
                    return Vec::new();
                };
                let rows = menu.rows();
                // The list is drawn after the menu around it, and its first
                // row is also made alone, to measure it: that one is not
                // where the keyboard is.
                let measured = range == (0..1) && rows.len() > 1;
                super::keyboard::drawing(super::keyboard::Part::Menu, || {
                    range
                        .filter_map(|r| rows.get(r).map(|row| (r, *row)))
                        .map(|(r, row)| {
                            let focused = list_focus == Some(r) && !measured;
                            Self::filter_check_row(r, row, menu, focused, cx)
                        })
                        .collect()
                })
            }),
        )
        .track_scroll(&menu.scroll)
        .size_full();
        let list = controls::list_box(dialog::list("Values"))
            .h(px(list_h))
            .child(list);
        let on_ok = menu.zone == Zone::Ok && menu.ring;
        let ok = Self::filter_button("OK", true, on_ok, cx, Self::confirm_filter_menu);
        let on_cancel = menu.zone == Zone::Cancel && menu.ring;
        let cancel = Self::filter_button("Cancel", false, on_cancel, cx, Self::close_filter_menu);
        let inset = || div().pl(px(INSET_X)).pr(px(INSET_R)).flex().flex_col();
        let panel = Access::new(Role::Dialog, "AutoFilter")
            .apply(div().id("filter-menu"))
            .key_context(MENU_CONTEXT)
            .track_focus(&self.filter_focus);
        let panel = flyout::menu_box(panel)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(MENU_W))
            .occlude()
            .children(items)
            .child(inset().pt_1().child(search))
            .child(inset().pt_1().child(list))
            .child(
                div()
                    .pr(px(INSET_R))
                    .py_2()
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
                    // A click beside an open submenu closes it.
                    this.edit_filter_menu(cx, |m| m.sub = None);
                }),
            );
        // The flyout's keys come before the search box's, which take
        // what the flyout passes on (the caret's Left and Right).
        macro_rules! keys {
            ($el:expr, { $($action:ty => $step:expr),* $(,)? }) => {
                $el$(.on_action(cx.listener(move |this, _: &$action, window, cx| {
                    this.filter_key($step, window, cx);
                })))*
            };
        }
        let panel = keys!(panel, {
            MoveUp => Step::Up,
            MoveDown => Step::Down,
            MoveLeft => Step::Left,
            MoveRight => Step::Right,
            TabNext => Step::Tab,
            TabPrev => Step::BackTab,
            Confirm => Step::Enter,
            Cancel => Step::Escape,
        });
        // Space is typing, and so is a letter: outside the search box
        // Space presses what the keyboard is on and a letter is an
        // item's access key.
        let panel = panel.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let Some(menu) = &this.filter_menu else {
                return;
            };
            if menu.typing() || event.keystroke.modifiers.modified() {
                return;
            }
            let key = event.keystroke.key.as_str();
            let mut letters = key.chars();
            if key == "space" {
                cx.stop_propagation();
                this.filter_key(Step::Space, window, cx);
            } else if let (Some(c), None) = (letters.next(), letters.next())
                && menu.sub.is_none()
                && let Some(row) = menu.row_with_key(c)
            {
                cx.stop_propagation();
                this.edit_filter_menu(cx, |m| {
                    m.zone = Zone::Item(row);
                    m.ring = true;
                });
                this.run_filter_row(MENU_ROWS[row], window, cx);
            }
        }));
        let panel = self.text_keys(panel, TextTarget::Filter(FilterField::Search), cx);
        let backdrop = dialog::backdrop(cx, Self::close_filter_menu);
        let sub = self.render_filter_sub(menu, (left, top), cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(backdrop)
            .child(panel)
            .children(sub)
    }

    /// A row of the checked list: a checkbox a press ticks or clears.
    fn filter_check_row(
        at: usize,
        row: ListRow,
        menu: &FilterMenu,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = menu.list_label(row);
        let tick = menu.list_tick(row);
        let level = match row {
            ListRow::Date(node) => menu.dates.level(node),
            _ => 0,
        };
        let open = match row {
            ListRow::Date(node) => menu.dates.is_open(node),
            _ => None,
        };
        let toggle: Press = Rc::new(move |this, _, cx| {
            this.edit_filter_menu(cx, |m| {
                m.toggle(row);
                m.zone = Zone::List(at);
                m.ring = false;
                m.sub = None;
            });
        });
        let mut access = Access::new(Role::CheckBox, label.clone())
            .toggled(tick == Tick::On)
            .current(focused);
        if tick == Tick::Some {
            access.toggled = Some(gpui::accesskit::Toggled::Mixed);
        }
        if let ListRow::Date(_) = row {
            access = access.level(level + 1);
        }
        if let Some(open) = open {
            access = access.expanded(open);
        }
        let el = access.apply(div().id(("filter-value", at)));
        let el = on_press(el, cx, toggle.clone()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.filter_focus, cx);
                toggle(this, window, cx);
            }),
        );
        let mark = if tick == Tick::Some {
            controls::part_mark()
        } else {
            controls::check_mark(tick == Tick::On, false)
        };
        // Beside a tree every row leaves room for the button that opens a
        // group, a press of which ticks nothing.
        let mark = if menu.dates.is_empty() {
            mark
        } else {
            let opener = div()
                .w(px(OPENER_W))
                .h(px(ROW_H))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .when_some(open, |d, open| {
                    let icon = if open {
                        "chevron_down"
                    } else {
                        "chevron_right"
                    };
                    d.child(chrome::icon(icon, 10., colors::fg2()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                window.focus(&this.filter_focus, cx);
                                this.edit_filter_menu(cx, |m| {
                                    m.zone = Zone::List(at);
                                    m.ring = false;
                                    m.sub = None;
                                    m.open_dates(at, !open);
                                });
                            }),
                        )
                });
            div()
                .pl(px(LEVEL_X * level as f32))
                .flex()
                .items_center()
                .child(opener)
                .child(mark)
        };
        controls::marked(el, mark, label, focused, false)
            .h(px(ROW_H))
            .w_full()
            .overflow_hidden()
    }

    /// The open submenu of the flyout, beside the row that opens it: the
    /// conditions of the column's kind, or the colours and icons its
    /// cells show. `origin` is the flyout's corner.
    fn render_filter_sub(
        &self,
        menu: &FilterMenu,
        origin: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (sub, lit) = menu.sub?;
        let pick = |at: usize| -> Press {
            Rc::new(move |this, window, cx| {
                this.edit_filter_menu(cx, |m| {
                    if let Some((_, lit)) = &mut m.sub {
                        *lit = at;
                    }
                });
                this.pick_filter_sub(at, window, cx);
            })
        };
        let point = |at: usize| {
            move |m: &mut FilterMenu| {
                let ring = m.ring;
                match &mut m.sub {
                    Some((_, lit)) if *lit != at || ring => {
                        *lit = at;
                        m.ring = false;
                        true
                    }
                    _ => false,
                }
            }
        };
        let ring = menu.ring;
        let look = |at: usize| ItemLook {
            enabled: true,
            lit: lit == at,
            ring,
            ..ItemLook::default()
        };
        let mut items: Vec<AnyElement> = Vec::new();
        let row = match sub {
            Sub::Conditions => {
                let list = presets(menu.kind);
                let breaks = preset_breaks(menu.kind);
                for (at, (label, _)) in list.iter().enumerate() {
                    if breaks.contains(&at) {
                        items.push(flyout::separator().into_any_element());
                    }
                    let id = ElementId::from(("filter-preset", at));
                    let item = Self::filter_item(id, label, look(at), cx, pick(at), point(at));
                    items.push(item.into_any_element());
                }
                MenuRow::Conditions
            }
            Sub::Colors | Sub::SortColors => {
                let sort = sub == Sub::SortColors;
                let heading = |text: &'static str| {
                    div()
                        .h(px(flyout::ITEM_H))
                        .pl(px(SUB_HEADING_X))
                        .flex()
                        .flex_none()
                        .items_center()
                        .type_body_strong()
                        .child(text)
                        .into_any_element()
                };
                let mut last = None;
                for (at, pick_as) in menu.color_picks().into_iter().enumerate() {
                    let group = std::mem::discriminant(&pick_as);
                    if last != Some(group) {
                        last = Some(group);
                        items.push(heading(pick_as.heading(sort)));
                    }
                    let (name, sample) = pick_as.sample();
                    let l = look(at);
                    // The colour itself stands where an item's text does.
                    let el = Access::new(Role::MenuItem, name)
                        .current(l.lit && l.ring)
                        .apply(div().id(("filter-color", at)));
                    let press = pick(at);
                    let over = point(at);
                    let el = on_press(el, cx, press.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                press(this, window, cx);
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                            if let Some(menu) = &mut this.filter_menu
                                && over(menu)
                            {
                                cx.notify();
                            }
                        }));
                    items.push(
                        controls::focus_ring(el, l.lit && l.ring)
                            .h(px(flyout::ITEM_H))
                            .px(px(SUB_HEADING_X))
                            .flex()
                            .flex_none()
                            .items_center()
                            .cursor_pointer()
                            .radius_medium()
                            .when(l.lit, |d| d.bg(colors::bg1_hover()))
                            .child(sample)
                            .into_any_element(),
                    );
                }
                if sort {
                    let at = menu.color_picks().len();
                    items.push(flyout::separator().into_any_element());
                    let id = ElementId::from(("filter-color", at));
                    let label = "C&ustom Sort\u{2026}";
                    let item = Self::filter_item(id, label, look(at), cx, pick(at), point(at));
                    items.push(item.into_any_element());
                    MenuRow::SortByColor
                } else {
                    MenuRow::ByColor
                }
            }
        };
        let (name, _) = controls::access_label(&menu.row_label(row));
        let at = gpui::point(
            px(origin.0 + MENU_W - tokens::STROKE_THIN),
            px(origin.1 + row.top()),
        );
        let list = Access::new(Role::Menu, name).apply(div().id("filter-sub"));
        Some(gpui::deferred(
            gpui::anchored()
                .position(at)
                .snap_to_window_with_margin(px(tokens::SPACE_4))
                .child(
                    // The date conditions run long: they scroll.
                    flyout::menu_box(list)
                        .max_h(px(SUB_MAX_H))
                        .overflow_y_scroll()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                        )
                        .children(items),
                ),
        ))
    }

    /// One of the AutoFilter's two dialogs on its `panel`, with OK and
    /// Cancel and their keys: Enter is OK and Escape closes.
    fn filter_dialog(
        &self,
        panel: Stateful<Div>,
        field: FilterField,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = panel
            .key_context(MENU_CONTEXT)
            .track_focus(&self.filter_focus)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_filter_menu),
                dialog::button("Cancel", cx, Self::close_filter_menu),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.confirm_filter_menu(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_filter_menu(window, cx)),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::backdrop(cx, Self::close_filter_menu))
            .child(self.text_keys(panel, TextTarget::Filter(field), cx))
    }

    /// Excel's Custom AutoFilter dialog: "Show rows where" the column
    /// meets one condition, and or or another, each an operator from
    /// Excel's list and a value, with its hint on wildcards. It is laid
    /// out as Excel's, 609 wide: the conditions 165 wide in a group
    /// named for the column, And and Or between them.
    fn render_filter_custom(
        &self,
        menu: &FilterMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let kind = menu.kind;
        let labels: Vec<SharedString> = CustomOp::ALL
            .iter()
            .map(|op| op.label(kind).into())
            .collect();
        // The second condition may be none: Excel's blank, first in its
        // list.
        let with_blank: Vec<SharedString> = std::iter::once(SharedString::default())
            .chain(labels.iter().cloned())
            .collect();
        let place = |op: CustomOp| CustomOp::ALL.iter().position(|o| *o == op);
        let first_op = widgets::combo(
            "Filter Condition 1",
            &labels,
            place(menu.first_op),
            &[],
            CONDITION_W,
            cx,
            |this, at, _, cx| {
                this.edit_filter_menu(cx, |m| m.first_op = CustomOp::ALL[at]);
            },
        );
        let first = self
            .filter_field(FilterField::First, "Filter Value 1", menu, window, cx)
            .flex_1();
        let and_or = dialog::group(
            "And or Or",
            [
                dialog::choice("&And", menu.and, cx, |this, _, cx| {
                    this.edit_filter_menu(cx, |m| m.and = true);
                }),
                dialog::choice("&Or", !menu.and, cx, |this, _, cx| {
                    this.edit_filter_menu(cx, |m| m.and = false);
                }),
            ],
        );
        let second_op = widgets::combo(
            "Filter Condition 2",
            &with_blank,
            Some(menu.second_op.and_then(place).map_or(0, |at| at + 1)),
            &[],
            CONDITION_W,
            cx,
            |this, at, _, cx| {
                this.edit_filter_menu(cx, |m| {
                    m.second_op = at.checked_sub(1).map(|at| CustomOp::ALL[at]);
                });
            },
        );
        let second = self
            .filter_field(FilterField::Second, "Filter Value 2", menu, window, cx)
            .flex_1();
        let conditions = column()
            .gap_1()
            .child(row().child(first_op).child(first))
            .child(div().pl(px(AND_OR_X)).child(and_or))
            .child(row().child(second_op).child(second));
        let panel = dialog::panel(
            "Custom Autofilter",
            CUSTOM_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child("Show rows where")
        .child(
            div()
                .mt_1()
                .child(framed(SharedString::from(menu.heading.clone()), conditions)),
        )
        .child(
            div()
                .mt_1()
                .child("Use ? to represent any single character"),
        )
        .child("Use * to represent any series of characters");
        self.filter_dialog(panel, menu.field, cx)
    }

    /// Excel's Top 10 AutoFilter dialog: Show the top or the bottom so
    /// many items or percent, 295 wide.
    fn render_filter_top(&self, menu: &FilterMenu, window: &Window, cx: &mut Context<Self>) -> Div {
        let ends: [SharedString; 2] = ["Top".into(), "Bottom".into()];
        let units: [SharedString; 2] = ["Items".into(), "Percent".into()];
        let which = widgets::combo(
            "Show",
            &ends,
            Some(usize::from(!menu.top)),
            &[],
            TOP_COMBO_W,
            cx,
            |this, at, _, cx| this.edit_filter_menu(cx, |m| m.top = at == 0),
        );
        let count = self.dialog_spin(
            TextTarget::Filter(FilterField::Count),
            "Count",
            menu.count.text(),
            menu.field == FilterField::Count,
            TOP_SPIN_W,
            window,
            cx,
            |this, _, cx| this.edit_filter_menu(cx, |m| m.field = FilterField::Count),
            |this, up, _, cx| {
                this.edit_filter_menu(cx, |m| {
                    let now: u32 = m.count.text().trim().parse().unwrap_or(10);
                    let to = if up {
                        now.saturating_add(1)
                    } else {
                        now.saturating_sub(1)
                    };
                    m.count = TextBuffer::new(to.clamp(1, 500).to_string());
                });
            },
        );
        let unit = widgets::combo(
            "Items or percent",
            &units,
            Some(usize::from(menu.percent)),
            &[],
            TOP_COMBO_W,
            cx,
            |this, at, _, cx| this.edit_filter_menu(cx, |m| m.percent = at == 1),
        );
        let panel = dialog::panel(
            "Top 10 AutoFilter",
            TOP_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child("Show")
        .child(row().mt_1().pl_2().child(which).child(count).child(unit));
        self.filter_dialog(panel, FilterField::Count, cx)
    }

    /// OK or Cancel of the flyout: a button of the shared look, with the
    /// ring when the keyboard is on it.
    fn filter_button(
        label: &'static str,
        default: bool,
        focused: bool,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let press: Press = Rc::new(press);
        let el = Access::new(Role::Button, label)
            .current(focused)
            .apply(div().id(label));
        let el = on_press(el, cx, press.clone()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                press(this, window, cx);
            }),
        );
        let look = if default {
            controls::Button::Brand
        } else {
            controls::Button::Standard
        };
        controls::button(el, look, focused, false)
            .min_w(px(BUTTON_MIN_W))
            .child(label)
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
            dates: DateTree::default(),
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
            colors: FilterColors::default(),
            filtered: false,
            zone: Zone::Search,
            ring: false,
            sub: None,
            scroll: UniformListScrollHandle::new(),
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

    /// The flyout of a text column with three values and empty cells.
    fn flyout_menu() -> FilterMenu {
        let mut m = menu(FilterKind::Text, "", None);
        m.pane = Pane::Values;
        m.field = FilterField::Search;
        m.heading = "Name".to_owned();
        m.values = vec!["apple".to_owned(), "fig".to_owned(), "pear".to_owned()];
        m.checked = vec![true; 3];
        m.blanks = Some(true);
        m
    }

    #[test]
    fn the_flyouts_rows_are_excels_with_their_access_keys() {
        let m = flyout_menu();
        let labels: Vec<String> = MENU_ROWS.iter().map(|row| m.row_label(*row)).collect();
        assert_eq!(
            labels,
            [
                "&Sort A to Z",
                "S&ort Z to A",
                "Sor&t by Color",
                "Sheet &View",
                "&Clear Filter From \"Name\"",
                "F&ilter by Color",
                "Text &Filters",
            ]
        );
        let mut numbers = flyout_menu();
        numbers.kind = FilterKind::Number;
        assert_eq!(
            numbers.row_label(MenuRow::SortAscending),
            "&Sort Smallest to Largest"
        );
        assert_eq!(
            numbers.row_label(MenuRow::SortDescending),
            "S&ort Largest to Smallest"
        );
        assert_eq!(numbers.row_label(MenuRow::Conditions), "Number &Filters");
        // Nothing is filtered and no cell is coloured: Excel greys Clear
        // and both rows of colours; zcel has no sheet views.
        let enabled: Vec<bool> = MENU_ROWS.iter().map(|row| m.row_enabled(*row)).collect();
        assert_eq!(enabled, [true, true, false, false, false, false, true]);
        assert_eq!(m.row_with_key('f'), Some(6));
        assert_eq!(m.row_with_key('O'), Some(1));
        // A disabled row's key does nothing.
        assert_eq!(m.row_with_key('c'), None);
        // The separators, as Excel's: the rows start where it draws them.
        assert_eq!(MenuRow::SortAscending.top(), flyout::MENU_PAD_Y);
        assert_eq!(
            MenuRow::Conditions.top(),
            flyout::MENU_PAD_Y + 6. * flyout::ITEM_H + 2. * flyout::SEPARATOR_H
        );
    }

    #[test]
    fn the_checked_list_has_select_all_first_and_blanks_last() {
        let mut m = flyout_menu();
        assert_eq!(
            m.rows(),
            [
                ListRow::All,
                ListRow::Value(0),
                ListRow::Value(1),
                ListRow::Value(2),
                ListRow::Blanks
            ]
        );
        assert!(m.list_checked(ListRow::All));
        m.toggle(ListRow::Value(1));
        assert!(!m.list_checked(ListRow::All) && !m.checked[1]);
        m.toggle(ListRow::All);
        assert!(m.checked.iter().all(|c| *c));
        m.toggle(ListRow::All);
        assert!(m.checked.iter().all(|c| !*c) && m.blanks == Some(false));
        // A search leaves the values it finds, without (Blanks).
        m.search = TextBuffer::new("p".to_owned());
        assert_eq!(
            m.rows(),
            [ListRow::All, ListRow::Value(0), ListRow::Value(2)]
        );
    }

    #[test]
    fn the_keys_move_through_the_flyout_as_excels() {
        let mut m = flyout_menu();
        // It opens with the keyboard in the search box: typing searches.
        assert_eq!(m.zone, Zone::Search);
        assert!(m.typing() && m.field_is(FilterField::Search));
        // The caret's keys stay the box's.
        assert_eq!(m.press(Step::Left), Outcome::Pass);
        // Tab: the list, OK, Cancel, the menu's first row, and the box.
        let mut round = Vec::new();
        for _ in 0..5 {
            assert_eq!(m.press(Step::Tab), Outcome::Nothing);
            round.push(m.zone);
        }
        assert_eq!(
            round,
            [
                Zone::List(0),
                Zone::Ok,
                Zone::Cancel,
                Zone::Item(0),
                Zone::Search
            ]
        );
        assert_eq!(m.press(Step::BackTab), Outcome::Nothing);
        assert_eq!(m.zone, Zone::Item(0));
        // Off the box nothing is typed.
        assert!(!m.typing() && !m.field_is(FilterField::Search));
        // Down passes the rows Excel greys, to Text Filters, and on to
        // the box; Up from the box comes back.
        m.press(Step::Down);
        assert_eq!(m.zone, Zone::Item(1));
        m.press(Step::Down);
        assert_eq!(m.zone, Zone::Item(6));
        m.press(Step::Down);
        assert_eq!(m.zone, Zone::Search);
        m.press(Step::Up);
        assert_eq!(m.zone, Zone::Item(6));
        // Right opens the submenu, whose keys are its own until Left.
        assert_eq!(m.press(Step::Right), Outcome::Run(MenuRow::Conditions));
        m.open_sub(Sub::Conditions);
        assert_eq!(m.sub, Some((Sub::Conditions, 0)));
        m.press(Step::Down);
        m.press(Step::Down);
        assert_eq!(m.press(Step::Enter), Outcome::Pick(2));
        assert_eq!(presets(FilterKind::Text)[2].0, "Begins With…");
        m.press(Step::Left);
        assert_eq!((m.sub, m.zone), (None, Zone::Item(6)));
        // Enter on a row runs it.
        m.press(Step::Up);
        assert_eq!(m.press(Step::Enter), Outcome::Run(MenuRow::SortDescending));
        // In the list Space ticks and Enter is OK.
        m.zone = Zone::List(0);
        m.press(Step::Down);
        m.press(Step::Down);
        assert_eq!(m.zone, Zone::List(2));
        assert_eq!(m.press(Step::Space), Outcome::Nothing);
        assert!(!m.checked[1]);
        assert_eq!(m.press(Step::Enter), Outcome::Confirm);
        for _ in 0..9 {
            m.press(Step::Down);
        }
        assert_eq!(m.zone, Zone::List(4));
        // Up from the first row is the box again.
        m.zone = Zone::List(0);
        m.press(Step::Up);
        assert_eq!(m.zone, Zone::Search);
        // The buttons: Space and Enter press, Escape closes from anywhere.
        m.zone = Zone::Ok;
        assert_eq!(m.press(Step::Space), Outcome::Confirm);
        m.press(Step::Right);
        assert_eq!(m.zone, Zone::Cancel);
        assert_eq!(m.press(Step::Enter), Outcome::Close);
        assert_eq!(m.press(Step::Escape), Outcome::Close);
    }

    #[test]
    fn filter_by_color_offers_the_groups_that_have_a_colour() {
        let mut m = flyout_menu();
        assert!(m.color_picks().is_empty());
        m.colors.fills = vec![Some(Color::rgb(0xFFFF00)), None];
        m.colors.fonts = vec![None];
        let picks = m.color_picks();
        assert_eq!(
            picks,
            [
                ColorPick::Fill(Some(Color::rgb(0xFFFF00))),
                ColorPick::Fill(None)
            ]
        );
        assert!(m.row_enabled(MenuRow::ByColor));
        assert_eq!(picks[0].heading(false), "Filter by Cell Color");
        // Sort by Color has the same, and Custom Sort after them.
        assert!(m.row_enabled(MenuRow::SortByColor));
        assert_eq!(picks[0].heading(true), "Sort by Cell Color");
        assert_eq!(m.sub_len(Sub::SortColors), 3);
        assert_eq!(picks[0].sample().0, "Cell color #FFFF00");
        assert_eq!(picks[1].sample().0, "No Fill");
    }

    #[test]
    fn the_separators_of_the_conditions_stand_where_excels_do() {
        // Before Begins With, Contains and Custom Filter in a text
        // column; before Greater Than, Top 10 and Custom Filter in one of
        // numbers.
        let before = |kind: FilterKind| -> Vec<&'static str> {
            let list = presets(kind);
            preset_breaks(kind).iter().map(|at| list[*at].0).collect()
        };
        assert_eq!(
            before(FilterKind::Text),
            ["Begins With…", "Contains…", "Custom Filter…"]
        );
        assert_eq!(
            before(FilterKind::Number),
            ["Greater Than…", "Top 10…", "Custom Filter…"]
        );
        assert_eq!(before(FilterKind::Date).last(), Some(&"Custom Filter…"));
    }

    mod window {
        use gpui::accesskit::{Role, Toggled};
        use gpui::{Entity, TestAppContext, VisualTestContext};
        use zcel_core::{Book, CellRef};

        use super::super::*;
        use crate::workbook::a11y_shell::seen;
        use crate::workbook::key_bindings;

        /// A workbook with a filter over Name and Qty, the menu of
        /// `col` open.
        fn open(cx: &mut TestAppContext, col: u32) -> (Entity<Workbook>, &mut VisualTestContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            let rows = [("Name", "Qty"), ("pear", "3"), ("apple", "7"), ("fig", "1")];
            wb.update_in(vcx, |wb, window, cx| {
                for (r, (name, qty)) in rows.iter().enumerate() {
                    wb.state.set_cell(CellRef::new(r as u32, 0), name).unwrap();
                    wb.state.set_cell(CellRef::new(r as u32, 1), qty).unwrap();
                }
                wb.state.select(CellRef::new(0, 0), false);
                wb.state.toggle_filter().unwrap();
                wb.open_filter_menu(FilterScope::Sheet, col, window, cx);
            });
            vcx.run_until_parked();
            (wb, vcx)
        }

        fn of(role: Role, name: &str) -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        }

        fn has(role: Role, name: &str) -> bool {
            seen::last_frame()
                .iter()
                .any(|a| a.role == role && a.label == name)
        }

        fn keys(vcx: &mut VisualTestContext, keys: &str) {
            vcx.simulate_keystrokes(keys);
            vcx.run_until_parked();
        }

        #[gpui::test]
        fn the_flyout_is_excels_and_the_search_box_has_the_keyboard(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 0);
            let sort = of(Role::MenuItem, "Sort A to Z");
            assert_eq!(sort.access_key.as_deref(), Some("S"));
            assert!(!sort.disabled);
            assert!(of(Role::MenuItem, "Sort by Color").disabled);
            assert!(of(Role::MenuItem, "Sheet View").disabled);
            assert!(of(Role::MenuItem, "Clear Filter From \"Name\"").disabled);
            assert!(of(Role::MenuItem, "Filter by Color").disabled);
            let conditions = of(Role::MenuItem, "Text Filters");
            assert_eq!(conditions.access_key.as_deref(), Some("F"));
            assert_eq!(conditions.expanded, Some(false));
            of(Role::ListBox, "Values");
            of(Role::Button, "OK");
            of(Role::Button, "Cancel");
            // Typing searches, and the list follows.
            let search = of(Role::TextInput, "Search");
            assert!(search.current);
            vcx.simulate_input("p");
            vcx.run_until_parked();
            assert_eq!(of(Role::TextInput, "Search").value.as_deref(), Some("p"));
            let rows = wb.read_with(vcx, |wb, _| wb.filter_menu.as_ref().unwrap().rows());
            assert_eq!(rows, [ListRow::All, ListRow::Value(0), ListRow::Value(2)]);
            // Down goes to the list, where Space clears (Select All) and
            // Down and Space tick "apple"; Enter is OK.
            keys(vcx, "down space down space enter");
            let (open, hidden) = wb.read_with(vcx, |wb, _| {
                (
                    wb.filter_menu.is_some(),
                    (1..4).filter(|r| wb.state.is_row_hidden(*r)).count(),
                )
            });
            assert!(!open);
            assert_eq!(
                hidden, 1,
                "pear is hidden; fig, which the search left out, keeps its tick"
            );
        }

        #[gpui::test]
        fn sort_by_color_puts_a_colour_on_top(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 0);
            wb.update_in(vcx, |wb, window, cx| {
                wb.close_filter_menu(window, cx);
                wb.state.select(CellRef::new(3, 0), false);
                wb.state.set_fill(Some(Color::rgb(0xFF0000)));
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            let names = |vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    [1, 2, 3].map(|r| wb.state.display(CellRef::new(r, 0)).unwrap())
                })
            };
            // From the search box to the menu's first row, and T opens the
            // colours, the first lit.
            keys(vcx, "tab tab tab tab t");
            let row = of(Role::MenuItem, "Sort by Color");
            assert!(!row.disabled);
            assert_eq!(row.expanded, Some(true));
            assert!(of(Role::MenuItem, "Cell color #FF0000").current);
            assert!(has(Role::MenuItem, "No Fill"));
            assert!(has(Role::MenuItem, "Custom Sort\u{2026}"));
            keys(vcx, "enter");
            assert!(wb.read_with(vcx, |wb, _| wb.filter_menu.is_none()));
            assert_eq!(names(vcx), ["fig", "pear", "apple"]);
            let by = wb.read_with(vcx, |wb, _| {
                let sort = wb.state.auto_filter().unwrap().sort_state.clone();
                sort.unwrap().keys[0].by
            });
            let red = Some(Color::rgb(0xFF0000));
            assert_eq!(
                by,
                SortBy::Color {
                    color: red,
                    font: false
                }
            );
            keys(vcx, crate::workbook::primary("z"));
            assert_eq!(names(vcx), ["pear", "apple", "fig"]);
            // The last item is the Sort dialog, on the filter's data.
            wb.update_in(vcx, |wb, window, cx| {
                wb.state.select(CellRef::new(20, 9), false);
                wb.open_filter_menu(FilterScope::Sheet, 1, window, cx);
            });
            vcx.run_until_parked();
            assert!(of(Role::MenuItem, "Sort by Color").disabled, "no colour");
            keys(vcx, "escape");
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            keys(vcx, "tab tab tab tab t down down enter");
            let range = wb.read_with(vcx, |wb, _| {
                wb.sort_ui.dialog.as_ref().map(|d| d.cells().to_string())
            });
            assert_eq!(range.as_deref(), Some("A1:B4"));
        }

        #[gpui::test]
        fn the_cell_menus_colour_on_top_asks_what_goes_with_it(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 0);
            wb.update_in(vcx, |wb, window, cx| {
                wb.close_filter_menu(window, cx);
                wb.state.toggle_filter().unwrap();
                wb.state.select(CellRef::new(3, 0), false);
                wb.state.set_fill(Some(Color::rgb(0xFF0000)));
                wb.state.select(CellRef::new(3, 0), false);
                wb.state.select(CellRef::new(1, 0), true);
                cx.notify();
            });
            let cells = |vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    let at = |r, c| wb.state.display(CellRef::new(r, c)).unwrap();
                    [1, 2, 3].map(|r| at(r, 0) + &at(r, 1))
                })
            };
            for (answer, after) in [
                ("enter", ["fig1", "pear3", "apple7"]),
                ("alt-c enter", ["fig3", "pear7", "apple1"]),
            ] {
                vcx.dispatch_action(crate::workbook::PutCellColorOnTop);
                vcx.run_until_parked();
                assert!(has(Role::Dialog, "Sort Warning"));
                keys(vcx, answer);
                assert_eq!(cells(vcx), after);
                keys(vcx, crate::workbook::primary("z"));
                assert_eq!(cells(vcx), ["pear3", "apple7", "fig1"]);
            }
        }

        #[gpui::test]
        fn dates_are_a_tree_the_keys_open_and_tick(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 0);
            wb.update_in(vcx, |wb, window, cx| {
                wb.close_filter_menu(window, cx);
                let dates = ["2024-01-05", "2024-02-29", "2025-03-01"];
                for (r, date) in (1..).zip(dates) {
                    wb.state.set_cell(CellRef::new(r, 0), date).unwrap();
                }
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            let labels = |vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    let menu = wb.filter_menu.as_ref().unwrap();
                    let rows = menu.rows();
                    rows.iter()
                        .map(|r| menu.list_label(*r).to_string())
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(labels(vcx), ["(Select All)", "2025", "2024"]);
            assert_eq!(of(Role::CheckBox, "2024").expanded, Some(false));
            // To 2024, Right opens it, and January loses its tick.
            keys(vcx, "down down down right");
            assert_eq!(
                labels(vcx),
                ["(Select All)", "2025", "2024", "January", "February"]
            );
            assert_eq!(of(Role::CheckBox, "2024").expanded, Some(true));
            keys(vcx, "down space");
            assert_eq!(of(Role::CheckBox, "2024").toggled, Some(Toggled::Mixed));
            assert_eq!(of(Role::CheckBox, "January").toggled, Some(Toggled::False));
            // Left goes to the year, and once more closes it.
            keys(vcx, "left");
            assert!(of(Role::CheckBox, "2024").current);
            keys(vcx, "left");
            assert_eq!(labels(vcx), ["(Select All)", "2025", "2024"]);
            keys(vcx, "enter");
            wb.update_in(vcx, |wb, window, cx| {
                let filter = wb.state.auto_filter().unwrap().columns[&0].clone();
                let group = zcel_core::DateGroup::new;
                assert_eq!(filter.dates, [group(2025, vec![]), group(2024, vec![2])]);
                assert!(filter.values.is_empty());
                let hidden = [1, 2, 3].map(|r| wb.state.is_row_hidden(r));
                assert_eq!(hidden, [true, false, false]);
                // The menu comes back with the ticks it made.
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            assert_eq!(of(Role::CheckBox, "2024").toggled, Some(Toggled::Mixed));
            assert_eq!(of(Role::CheckBox, "2025").toggled, Some(Toggled::True));
        }

        #[gpui::test]
        fn the_menu_rows_run_by_the_keys_and_escape_closes(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 0);
            // Shift+Tab goes to the menu; Down, then Enter sorts Z to A.
            keys(vcx, "shift-tab");
            assert!(of(Role::MenuItem, "Sort A to Z").current);
            keys(vcx, "down");
            assert!(of(Role::MenuItem, "Sort Z to A").current);
            keys(vcx, "enter");
            let first = wb.read_with(vcx, |wb, _| {
                assert!(wb.filter_menu.is_none());
                wb.state.display(CellRef::new(1, 0))
            });
            assert_eq!(first.as_deref(), Some("pear"));
            // A letter is a row's access key while the box is left.
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            keys(vcx, "shift-tab s");
            let first = wb.read_with(vcx, |wb, _| wb.state.display(CellRef::new(1, 0)));
            assert_eq!(first.as_deref(), Some("apple"));
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_filter_menu(FilterScope::Sheet, 0, window, cx);
            });
            vcx.run_until_parked();
            keys(vcx, "escape");
            assert!(wb.read_with(vcx, |wb, _| wb.filter_menu.is_none()));
        }

        #[gpui::test]
        fn the_conditions_open_excels_two_dialogs(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, 1);
            of(Role::MenuItem, "Sort Smallest to Largest");
            // Number Filters, by its key: a menu of Excel's conditions.
            keys(vcx, "shift-tab f");
            assert_eq!(of(Role::MenuItem, "Number Filters").expanded, Some(true));
            of(Role::Menu, "Number Filters");
            assert!(of(Role::MenuItem, "Equals…").current);
            // Greater Than opens Custom AutoFilter with its operator.
            keys(vcx, "down down enter");
            let frame = seen::last_frame();
            assert!(
                frame
                    .iter()
                    .any(|a| a.role == Role::Dialog && a.label == "Custom Autofilter")
            );
            let first = of(Role::ComboBox, "Filter Condition 1");
            assert_eq!(first.value.as_deref(), Some("is greater than"));
            assert_eq!(
                of(Role::ComboBox, "Filter Condition 2").value.as_deref(),
                Some("")
            );
            assert!(of(Role::TextInput, "Filter Value 1").current);
            of(Role::TextInput, "Filter Value 2");
            assert_eq!(of(Role::RadioButton, "And").toggled, Some(Toggled::True));
            assert_eq!(
                of(Role::RadioButton, "Or").shortcut.as_deref(),
                Some("Alt+O")
            );
            assert!(has(Role::Button, "OK") && has(Role::Button, "Cancel"));
            vcx.simulate_input("2");
            // Alt+O is Or and Alt+A is And: no tab of the ribbon takes
            // the letter while the dialog has the keyboard.
            keys(vcx, "alt-o");
            assert_eq!(of(Role::RadioButton, "Or").toggled, Some(Toggled::True));
            keys(vcx, "alt-a");
            assert_eq!(of(Role::RadioButton, "And").toggled, Some(Toggled::True));
            assert!(has(Role::Dialog, "Custom Autofilter"));
            keys(vcx, "enter");
            let hidden = wb.read_with(vcx, |wb, _| {
                assert!(wb.filter_menu.is_none());
                (1..4).filter(|r| wb.state.is_row_hidden(*r)).count()
            });
            assert_eq!(hidden, 1, "1 is not greater than 2");

            // Top 10 is a dialog of two combo boxes round a spin box.
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_filter_menu(FilterScope::Sheet, 1, window, cx);
                wb.pick_filter_preset(Preset::Top, window, cx);
            });
            vcx.run_until_parked();
            assert!(has(Role::Dialog, "Top 10 AutoFilter"));
            assert_eq!(of(Role::ComboBox, "Show").value.as_deref(), Some("Top"));
            assert_eq!(
                of(Role::ComboBox, "Items or percent").value.as_deref(),
                Some("Items")
            );
            assert_eq!(of(Role::SpinButton, "Count").value.as_deref(), Some("10"));
            vcx.simulate_input("1");
            keys(vcx, "enter");
            let hidden = wb.read_with(vcx, |wb, _| {
                assert!(wb.filter_menu.is_none());
                (1..4).filter(|r| wb.state.is_row_hidden(*r)).count()
            });
            assert_eq!(hidden, 2, "the top one of three");
        }
    }
}
