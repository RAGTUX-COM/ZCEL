//! Hidden rows and AutoFilter: a header row whose columns can each limit
//! the rows below it to chosen values.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use super::advanced_filter::AdvancedFilter;
use super::sort::SortValue;
use super::{Book, Grid};
use crate::format::{date_serial, serial_to_datetime, weekday};
use crate::formula::{self, Expr};
use crate::{
    Axis, CellRange, CellRef, CellValue, Color, IconLook, IconStyle, LineEdit, MAX_ROWS, SheetId,
};

/// Which values a filtered column shows: a list of what cells display,
/// matched ignoring case, or a condition instead.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnFilter {
    pub values: Vec<String>,
    /// Years, months, days or times whose dates show too, whatever the
    /// cells display.
    pub dates: Vec<DateGroup>,
    /// Whether empty cells show.
    pub blanks: bool,
    /// A condition the cells must meet; the list above is ignored then.
    pub criteria: Option<Criteria>,
    /// What the condition came to when rows were last filtered, which
    /// files keep beside it.
    pub bounds: Option<FilterBounds>,
}

/// A year of dates, or a month, day, hour, minute or second within one: a
/// tick in the tree of dates of Excel's filter menu.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateGroup {
    pub year: i64,
    /// The month, day, hour, minute and second, as far as the group goes.
    within: Vec<u32>,
}

impl DateGroup {
    /// What files call each level, the year first.
    pub const LEVELS: [&'static str; 6] = ["year", "month", "day", "hour", "minute", "second"];

    /// The group `within` narrows `year` down to; anything past the second
    /// is left out.
    pub fn new(year: i64, mut within: Vec<u32>) -> Self {
        within.truncate(Self::LEVELS.len() - 1);
        Self { year, within }
    }

    /// The second the 1900 serial `serial` falls in; `None` when it is no
    /// date.
    pub fn of(serial: f64) -> Option<Self> {
        let d = serial_to_datetime(serial)?;
        Some(Self {
            year: d.year,
            within: vec![d.month, d.day, d.hour, d.minute, d.second],
        })
    }

    /// The parts under the year: month, day, hour, minute, second.
    pub fn within(&self) -> &[u32] {
        &self.within
    }

    /// How deep the group goes: 0 for a year, 5 for a second.
    pub fn level(&self) -> usize {
        self.within.len()
    }

    /// The group at `level` this one is in.
    pub fn up_to(&self, level: usize) -> Self {
        Self::new(
            self.year,
            self.within[..level.min(self.within.len())].to_vec(),
        )
    }

    pub fn contains(&self, other: &Self) -> bool {
        self.year == other.year && other.within.starts_with(&self.within)
    }
}

/// The numbers Excel writes beside a condition, as of the last time it
/// filtered: a top filter's cut-off (`filterVal`), a column's average, or
/// the start and end of a period of dates (`val` and `maxVal`, the end
/// not included), as serials in the workbook's date system.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FilterBounds {
    pub val: f64,
    pub max: Option<f64>,
}

// Bounds are never NaN.
impl Eq for FilterBounds {}

/// How a filter compares a cell with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterOp {
    Equal,
    NotEqual,
    GreaterThan,
    GreaterOrEqual,
    LessThan,
    LessOrEqual,
}

impl FilterOp {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Equal, "equal"),
        (Self::NotEqual, "notEqual"),
        (Self::GreaterThan, "greaterThan"),
        (Self::GreaterOrEqual, "greaterThanOrEqual"),
        (Self::LessThan, "lessThan"),
        (Self::LessOrEqual, "lessThanOrEqual"),
    ];

    /// The operator as files name it.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(o, _)| *o == self)
            .map_or("equal", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(o, _)| *o)
    }
}

/// One comparison of a custom filter: the cell against `value`, a number
/// or text (text may hold `*` and `?` wildcards).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    pub op: FilterOp,
    pub value: String,
}

impl Condition {
    /// Whether a cell holding `value` and showing `shown` meets the
    /// condition, as Excel judges it: numbers are compared with a number
    /// and text with text, and a cell of the other kind, or an empty one,
    /// meets only "does not equal". A condition on nothing (Excel writes
    /// "does not equal" nothing as a space) asks whether the cell is
    /// empty.
    fn passes(&self, value: Option<&CellValue>, shown: &str) -> bool {
        let target = self.value.trim();
        if target.is_empty() {
            return match self.op {
                FilterOp::Equal => shown.is_empty(),
                FilterOp::NotEqual => !shown.is_empty(),
                _ => false,
            };
        }
        if shown.is_empty() {
            return self.op == FilterOp::NotEqual;
        }
        let number = match value {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        };
        match (number, target.parse::<f64>()) {
            (Some(n), Ok(target)) => {
                return match self.op {
                    FilterOp::Equal => n == target,
                    FilterOp::NotEqual => n != target,
                    FilterOp::GreaterThan => n > target,
                    FilterOp::GreaterOrEqual => n >= target,
                    FilterOp::LessThan => n < target,
                    FilterOp::LessOrEqual => n <= target,
                };
            }
            (None, Err(_)) => {}
            _ => return self.op == FilterOp::NotEqual,
        }
        let compare = crate::collation::compare;
        let (text, target) = (shown.to_lowercase(), self.value.to_lowercase());
        match self.op {
            FilterOp::Equal => wildcard_match(&target, &text),
            FilterOp::NotEqual => !wildcard_match(&target, &text),
            FilterOp::GreaterThan => compare(&text, &target).is_gt(),
            FilterOp::GreaterOrEqual => compare(&text, &target).is_ge(),
            FilterOp::LessThan => compare(&text, &target).is_lt(),
            FilterOp::LessOrEqual => compare(&text, &target).is_le(),
        }
    }
}

/// Whether `text` matches `pattern`, where `*` stands for any text, `?`
/// for any one character, and `~` before either (or itself) for that
/// character.
pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    fn go(p: &[char], t: &[char]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some(('~', [c @ ('*' | '?' | '~'), rest @ ..])) => {
                t.first() == Some(c) && go(rest, &t[1..])
            }
            Some(('*', rest)) => (0..=t.len()).any(|i| go(rest, &t[i..])),
            Some(('?', rest)) => !t.is_empty() && go(rest, &t[1..]),
            Some((c, rest)) => t.first() == Some(c) && go(rest, &t[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    go(&p, &t)
}

/// Dates relative to today (and two averages), as Excel's dynamic filters
/// offer them. Named as files name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicKind {
    Tomorrow,
    Today,
    Yesterday,
    NextWeek,
    ThisWeek,
    LastWeek,
    NextMonth,
    ThisMonth,
    LastMonth,
    NextQuarter,
    ThisQuarter,
    LastQuarter,
    NextYear,
    ThisYear,
    LastYear,
    YearToDate,
    /// A quarter of any year, 1 to 4.
    Quarter(u8),
    /// A month of any year, 1 to 12.
    Month(u8),
    AboveAverage,
    BelowAverage,
}

impl DynamicKind {
    const NAMED: [(Self, &'static str); 18] = [
        (Self::Tomorrow, "tomorrow"),
        (Self::Today, "today"),
        (Self::Yesterday, "yesterday"),
        (Self::NextWeek, "nextWeek"),
        (Self::ThisWeek, "thisWeek"),
        (Self::LastWeek, "lastWeek"),
        (Self::NextMonth, "nextMonth"),
        (Self::ThisMonth, "thisMonth"),
        (Self::LastMonth, "lastMonth"),
        (Self::NextQuarter, "nextQuarter"),
        (Self::ThisQuarter, "thisQuarter"),
        (Self::LastQuarter, "lastQuarter"),
        (Self::NextYear, "nextYear"),
        (Self::ThisYear, "thisYear"),
        (Self::LastYear, "lastYear"),
        (Self::YearToDate, "yearToDate"),
        (Self::AboveAverage, "aboveAverage"),
        (Self::BelowAverage, "belowAverage"),
    ];

    pub fn name(self) -> String {
        match self {
            Self::Quarter(q) => format!("Q{q}"),
            Self::Month(m) => format!("M{m}"),
            other => Self::NAMED
                .iter()
                .find(|(k, _)| *k == other)
                .map_or_else(String::new, |(_, n)| (*n).to_owned()),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(q) = name.strip_prefix('Q') {
            return q
                .parse()
                .ok()
                .filter(|q| (1..=4).contains(q))
                .map(Self::Quarter);
        }
        if let Some(m) = name.strip_prefix('M') {
            return m
                .parse()
                .ok()
                .filter(|m| (1..=12).contains(m))
                .map(Self::Month);
        }
        Self::NAMED
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(k, _)| *k)
    }

    /// Whether the kind looks at dates (rather than at the average).
    pub fn is_date(self) -> bool {
        !matches!(self, Self::AboveAverage | Self::BelowAverage)
    }

    /// The days of a period relative to today, `today` being a 1900
    /// serial: its first day and the day after its last, as Excel writes
    /// them beside the filter. `None` for a quarter or month of any year
    /// and the averages.
    pub fn period(self, today: f64) -> Option<(f64, f64)> {
        let t = today.floor();
        let date = serial_to_datetime(t)?;
        let week = t - weekday(t) as f64;
        let month = |offset: i64| {
            let m = date.year * 12 + i64::from(date.month) - 1 + offset;
            date_serial(m.div_euclid(12), m.rem_euclid(12) + 1, 1)
        };
        let quarter = |offset: i64| {
            let q = date.year * 4 + i64::from((date.month - 1) / 3) + offset;
            date_serial(q.div_euclid(4), q.rem_euclid(4) * 3 + 1, 1)
        };
        let year = |offset: i64| date_serial(date.year + offset, 1, 1);
        Some(match self {
            Self::Today => (t, t + 1.),
            Self::Tomorrow => (t + 1., t + 2.),
            Self::Yesterday => (t - 1., t),
            Self::ThisWeek => (week, week + 7.),
            Self::NextWeek => (week + 7., week + 14.),
            Self::LastWeek => (week - 7., week),
            Self::ThisMonth => (month(0), month(1)),
            Self::NextMonth => (month(1), month(2)),
            Self::LastMonth => (month(-1), month(0)),
            Self::ThisQuarter => (quarter(0), quarter(1)),
            Self::NextQuarter => (quarter(1), quarter(2)),
            Self::LastQuarter => (quarter(-1), quarter(0)),
            Self::ThisYear => (year(0), year(1)),
            Self::NextYear => (year(1), year(2)),
            Self::LastYear => (year(-1), year(0)),
            Self::YearToDate => (year(0), t + 1.),
            Self::Quarter(_) | Self::Month(_) | Self::AboveAverage | Self::BelowAverage => {
                return None;
            }
        })
    }

    /// Whether the day `day` falls in the period, today being `today`,
    /// both as 1900 serials. Weeks start on Sunday.
    pub(super) fn in_period(self, day: f64, today: f64) -> bool {
        let Some(d) = serial_to_datetime(day) else {
            return false;
        };
        let Some(t) = serial_to_datetime(today) else {
            return false;
        };
        let week = today.floor() - weekday(today) as f64;
        let months = |x: &crate::format::DateTime| x.year * 12 + i64::from(x.month) - 1;
        let quarters = |x: &crate::format::DateTime| x.year * 4 + i64::from((x.month - 1) / 3);
        let day_floor = day.floor();
        match self {
            Self::Today => day_floor == today.floor(),
            Self::Tomorrow => day_floor == today.floor() + 1.,
            Self::Yesterday => day_floor == today.floor() - 1.,
            Self::ThisWeek => (week..week + 7.).contains(&day_floor),
            Self::NextWeek => (week + 7.0..week + 14.).contains(&day_floor),
            Self::LastWeek => (week - 7.0..week).contains(&day_floor),
            Self::ThisMonth => months(&d) == months(&t),
            Self::NextMonth => months(&d) == months(&t) + 1,
            Self::LastMonth => months(&d) == months(&t) - 1,
            Self::ThisQuarter => quarters(&d) == quarters(&t),
            Self::NextQuarter => quarters(&d) == quarters(&t) + 1,
            Self::LastQuarter => quarters(&d) == quarters(&t) - 1,
            Self::ThisYear => d.year == t.year,
            Self::NextYear => d.year == t.year + 1,
            Self::LastYear => d.year == t.year - 1,
            Self::YearToDate => d.year == t.year && day_floor <= today.floor(),
            Self::Quarter(q) => (d.month - 1) / 3 + 1 == u32::from(q),
            Self::Month(m) => d.month == u32::from(m),
            Self::AboveAverage | Self::BelowAverage => false,
        }
    }
}

/// A condition a filtered column's cells must meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Criteria {
    /// One or two comparisons, both (`and`) or either of which must hold.
    Custom {
        first: Condition,
        second: Option<Condition>,
        and: bool,
    },
    /// The `count` highest (or lowest) numbers, or that percentage of them.
    Top {
        top: bool,
        percent: bool,
        count: u32,
    },
    /// Dates in a period relative to today, or numbers above or below the
    /// column's average.
    Dynamic(DynamicKind),
    /// Cells filled with `color` (or, with `font`, written in it); `None`
    /// is cells with no fill (or the default font colour).
    Color { color: Option<Color>, font: bool },
    /// Cells showing the `index`-th icon of `style` from a conditional
    /// format, or no icon at all.
    Icon { style: IconStyle, index: Option<u8> },
}

impl fmt::Display for Criteria {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = |c: &Condition| {
            let sign = match c.op {
                FilterOp::Equal => "=",
                FilterOp::NotEqual => "\u{2260}",
                FilterOp::GreaterThan => ">",
                FilterOp::GreaterOrEqual => "\u{2265}",
                FilterOp::LessThan => "<",
                FilterOp::LessOrEqual => "\u{2264}",
            };
            format!("{sign} {}", c.value)
        };
        match self {
            Self::Custom { first, second, and } => match second {
                Some(second) => write!(
                    f,
                    "{} {} {}",
                    op(first),
                    if *and { "and" } else { "or" },
                    op(second)
                ),
                None => f.write_str(&op(first)),
            },
            Self::Top {
                top,
                percent,
                count,
            } => write!(
                f,
                "{} {count}{}",
                if *top { "Top" } else { "Bottom" },
                if *percent { "%" } else { "" }
            ),
            Self::Dynamic(kind) => write!(f, "{}", kind.name()),
            Self::Color { color, font } => match (color, font) {
                (Some(_), false) => f.write_str("By fill colour"),
                (None, false) => f.write_str("No fill"),
                (Some(_), true) => f.write_str("By font colour"),
                (None, true) => f.write_str("Default font colour"),
            },
            Self::Icon { style, index } => match index {
                Some(i) => write!(f, "Icon {} of {}", i + 1, style.name()),
                None => f.write_str("No icon"),
            },
        }
    }
}

/// What a cell shows that a filter or a sort can go by (see
/// [`Book::shown_look`]): no fill, the automatic colour and no icon are
/// `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ShownLook {
    pub fill: Option<Color>,
    pub font: Option<Color>,
    pub icon: Option<IconLook>,
}

/// The colours and icons a filtered column's cells show (see
/// [`Book::filter_colors_in`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterColors {
    pub fills: Vec<Option<Color>>,
    pub fonts: Vec<Option<Color>>,
    /// The icon set and which of its icons, lowest first; `None` for
    /// cells with no icon.
    pub icons: Vec<Option<(IconStyle, u8)>>,
}

/// The last sort applied to a block, as files remember it for the sort
/// dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortState {
    /// The rows sorted (below the headings).
    pub range: CellRange,
    /// What was sorted by, first key first.
    pub keys: Vec<SortCondition>,
    pub case_sensitive: bool,
    /// Columns were put in order rather than rows.
    pub left_to_right: bool,
    /// How Chinese text was compared (`stroke` or `pinYin`), if the file
    /// says.
    pub method: Option<String>,
}

/// One key of a remembered sort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortCondition {
    pub range: CellRange,
    pub descending: bool,
    pub by: SortBy,
    /// The list whose order the values were put in, separated by commas.
    pub custom_list: Option<String>,
}

/// What of its cells a key of a remembered sort looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    Value,
    /// Cells filled with `color` (or, with `font`, written in it) came
    /// first, or last when the key was descending.
    Color {
        color: Option<Color>,
        font: bool,
    },
    Icon {
        style: IconStyle,
        index: Option<u8>,
    },
}

impl SortState {
    pub fn new(range: CellRange) -> Self {
        Self {
            range,
            keys: Vec::new(),
            case_sensitive: false,
            left_to_right: false,
            method: None,
        }
    }

    /// The sort after an edit to the sheet's rows or columns; `None` when
    /// its cells are all deleted.
    pub(super) fn after(self, edit: &LineEdit) -> Option<Self> {
        Some(Self {
            range: edit.map_range(self.range)?,
            keys: self
                .keys
                .into_iter()
                .filter_map(|key| {
                    Some(SortCondition {
                        range: edit.map_range(key.range)?,
                        ..key
                    })
                })
                .collect(),
            ..self
        })
    }
}

impl SortCondition {
    /// A key by the values of `range`.
    pub fn by_value(range: CellRange, descending: bool) -> Self {
        Self {
            range,
            descending,
            by: SortBy::Value,
            custom_list: None,
        }
    }
}

/// What a column's cells are measured against: the column's numbers in
/// the data rows, when a criterion needs them.
#[derive(Debug, Default)]
struct ColumnStats {
    average: Option<f64>,
    /// The number the `count`-th highest (or lowest) value is, for a top
    /// filter: cells on the right side of it pass.
    top_bound: Option<f64>,
    today: f64,
}

impl ColumnFilter {
    /// A filter showing only `values` (and blanks when `blanks`).
    pub fn values(values: Vec<String>, blanks: bool) -> Self {
        Self {
            values,
            blanks,
            ..Self::default()
        }
    }

    /// A filter by a condition.
    pub fn by(criteria: Criteria) -> Self {
        Self {
            criteria: Some(criteria),
            ..Self::default()
        }
    }

    fn matcher(&self) -> impl Fn(Option<&str>) -> bool + '_ {
        let values: HashSet<String> = self.values.iter().map(|v| v.to_lowercase()).collect();
        move |shown| match shown {
            None | Some("") => self.blanks,
            Some(text) => values.contains(&text.to_lowercase()),
        }
    }

    /// Whether a cell showing `shown` (`None`: empty) passes a filter by a
    /// list of values. A filter by a condition is judged on the whole cell
    /// when rows are filtered.
    pub fn matches(&self, shown: Option<&str>) -> bool {
        self.matcher()(shown)
    }
}

/// A filter over a block of data. Its first row holds the headings; rows
/// below that fail any column's filter are hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoFilter {
    /// Headings and data.
    pub range: CellRange,
    /// Filters by sheet column; columns without one show every row.
    pub columns: BTreeMap<u32, ColumnFilter>,
    /// The last sort applied to the data rows, if files remember one.
    pub sort_state: Option<SortState>,
    /// The sheet columns whose heading has no dropdown button.
    pub buttonless: BTreeMap<u32, NoButton>,
}

/// Why a filter's heading has no dropdown button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoButton {
    /// It was switched off, as a macro can.
    Hidden,
    /// The heading is merged with the one before it.
    Merged,
}

impl AutoFilter {
    pub fn new(range: CellRange) -> Self {
        Self {
            range,
            columns: BTreeMap::new(),
            sort_state: None,
            buttonless: BTreeMap::new(),
        }
    }

    /// The filter after an edit to the sheet's rows or columns; `None`
    /// when its cells are all deleted.
    pub(super) fn after(self, edit: &LineEdit) -> Option<Self> {
        let range = edit.map_range(self.range)?;
        let (columns, buttonless) = match edit.axis {
            Axis::Rows => (self.columns, self.buttonless),
            Axis::Cols => (
                self.columns
                    .into_iter()
                    .filter_map(|(col, f)| Some((edit.map_line(col)?, f)))
                    .collect(),
                self.buttonless
                    .into_iter()
                    .filter_map(|(col, why)| Some((edit.map_line(col)?, why)))
                    .collect(),
            ),
        };
        Some(Self {
            range,
            columns,
            sort_state: self.sort_state.and_then(|s| s.after(edit)),
            buttonless,
        })
    }

    pub fn header_row(&self) -> u32 {
        self.range.start.row
    }

    /// The rows below the headings, or `None` if there are none.
    pub fn data(&self) -> Option<CellRange> {
        let r = self.range;
        (r.end.row > r.start.row)
            .then(|| CellRange::new(CellRef::new(r.start.row + 1, r.start.col), r.end))
    }
}

/// Which filter of a sheet: its AutoFilter, or that of the table called
/// this.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FilterScope {
    Sheet,
    Table(String),
}

/// A sheet's filter and hidden rows, to undo changing them.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterSnapshot {
    filter: Option<AutoFilter>,
    advanced: Option<AdvancedFilter>,
    hidden_rows: super::LineSet,
}

impl Book {
    // ---- AutoFilter ------------------------------------------------------

    pub fn auto_filter(&self, sheet: SheetId) -> Option<&AutoFilter> {
        self.grid(sheet)?.filter.as_ref()
    }

    /// Stores a filter as files record it, without hiding or showing rows.
    pub fn set_auto_filter(&mut self, sheet: SheetId, filter: Option<AutoFilter>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.filter = filter;
        }
    }

    /// Puts a filter's headings on `range` and shows every row, those an
    /// advanced filter hid too.
    pub fn add_auto_filter(&mut self, sheet: SheetId, range: CellRange) {
        self.clear_advanced_filter(sheet);
        self.remove_auto_filter(sheet);
        self.set_auto_filter(sheet, Some(AutoFilter::new(range)));
    }

    /// Removes the sheet's filter, showing the rows it hid.
    pub fn remove_auto_filter(&mut self, sheet: SheetId) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        if let Some(data) = grid.filter.take().and_then(|f| f.data()) {
            grid.hidden_rows.remove_all(data.start.row..=data.end.row);
        }
        self.hidden_rows_changed();
    }

    /// Sets (or with `None`, clears) the filter of one column of the
    /// sheet's AutoFilter, then hides the rows that fail it.
    pub fn set_column_filter(&mut self, sheet: SheetId, col: u32, filter: Option<ColumnFilter>) {
        self.set_column_filter_in(sheet, &FilterScope::Sheet, col, filter);
    }

    /// The filter `scope` names on `sheet`.
    pub fn filter_in(&self, sheet: SheetId, scope: &FilterScope) -> Option<&AutoFilter> {
        match scope {
            FilterScope::Sheet => self.auto_filter(sheet),
            FilterScope::Table(name) => self
                .table_named(name)
                .filter(|t| t.sheet == sheet)
                .and_then(|t| t.filter.as_ref()),
        }
    }

    /// Every filter on `sheet` with buttons to draw: the sheet's, then its
    /// tables'.
    pub fn filters_on(&self, sheet: SheetId) -> Vec<(FilterScope, &AutoFilter)> {
        let mut out: Vec<(FilterScope, &AutoFilter)> = self
            .auto_filter(sheet)
            .map(|f| (FilterScope::Sheet, f))
            .into_iter()
            .collect();
        out.extend(self.tables_on(sheet).filter_map(|t| {
            t.filter
                .as_ref()
                .map(|f| (FilterScope::Table(t.name.clone()), f))
        }));
        out
    }

    /// The filter covering `at`: a table's when the cell is in a table with
    /// one, else the sheet's when its range holds the cell.
    pub fn filter_at(&self, sheet: SheetId, at: CellRef) -> Option<(FilterScope, &AutoFilter)> {
        if let Some(t) = self.table_at(sheet, at) {
            return t
                .filter
                .as_ref()
                .map(|f| (FilterScope::Table(t.name.clone()), f));
        }
        self.auto_filter(sheet)
            .filter(|f| f.range.contains(at))
            .map(|f| (FilterScope::Sheet, f))
    }

    /// Stores the filter `scope` names as given, without hiding or showing
    /// rows. A table's filter keeps its table's range.
    pub fn set_filter_in(
        &mut self,
        sheet: SheetId,
        scope: &FilterScope,
        filter: Option<AutoFilter>,
    ) {
        match scope {
            FilterScope::Sheet => self.set_auto_filter(sheet, filter),
            FilterScope::Table(name) => {
                if let Some(t) = self
                    .tables
                    .iter_mut()
                    .find(|t| t.sheet == sheet && t.name.eq_ignore_ascii_case(name))
                {
                    t.filter = filter;
                    t.sync_filter();
                }
            }
        }
    }

    /// Removes the filter `scope` names, showing the rows it hid.
    pub fn remove_filter_in(&mut self, sheet: SheetId, scope: &FilterScope) {
        let data = self.filter_in(sheet, scope).and_then(AutoFilter::data);
        match scope {
            FilterScope::Sheet => self.remove_auto_filter(sheet),
            FilterScope::Table(_) => {
                self.set_filter_in(sheet, scope, None);
                if let Some(data) = data {
                    let rows: Vec<u32> = (data.start.row..=data.end.row).collect();
                    self.set_lines_hidden(sheet, Axis::Rows, rows, false);
                }
            }
        }
    }

    /// [`Book::set_column_filter`] for the filter `scope` names.
    pub fn set_column_filter_in(
        &mut self,
        sheet: SheetId,
        scope: &FilterScope,
        col: u32,
        filter: Option<ColumnFilter>,
    ) {
        let Some(mut auto) = self.filter_in(sheet, scope).cloned() else {
            return;
        };
        if !auto.range.contains_col(col) {
            return;
        }
        match filter {
            Some(f) => auto.columns.insert(col, f),
            None => auto.columns.remove(&col),
        };
        self.set_filter_in(sheet, scope, Some(auto));
        self.filter_rows_in(sheet, scope);
    }

    /// Hides the rows the sheet's filter rejects and shows the others,
    /// first growing the filter over data added just below it.
    pub fn filter_rows(&mut self, sheet: SheetId) {
        self.filter_rows_in(sheet, &FilterScope::Sheet);
    }

    /// [`Book::filter_rows`] for the filter `scope` names; a table's filter
    /// covers its table's rows, which grow by other means.
    pub fn filter_rows_in(&mut self, sheet: SheetId, scope: &FilterScope) {
        let Some(grid) = self.grid(sheet) else {
            return;
        };
        let Some(filter) = self.filter_in(sheet, scope) else {
            return;
        };
        let mut filter = filter.clone();
        if *scope == FilterScope::Sheet {
            filter.range.end.row = data_end(grid, filter.range);
        }
        let Some(data) = filter.data() else {
            self.set_filter_in(sheet, scope, Some(filter));
            return;
        };
        let eval = self.conditional_eval(sheet);
        let stats: Vec<(u32, &ColumnFilter, ColumnStats)> = filter
            .columns
            .iter()
            .map(|(col, f)| (*col, f, self.column_stats(sheet, *col, &data, f)))
            .collect();
        let bounds: Vec<(u32, Option<FilterBounds>)> = stats
            .iter()
            .map(|(col, f, st)| (*col, self.bounds_of(f, st)))
            .collect();
        let hidden: Vec<(u32, bool)> = (data.start.row..=data.end.row)
            .map(|row| {
                let shows = stats.iter().all(|(col, f, st)| {
                    self.passes_filter(sheet, &eval, CellRef::new(row, *col), f, st)
                });
                (row, !shows)
            })
            .collect();
        let rows = |hide: bool| {
            hidden
                .iter()
                .filter(move |(_, h)| *h == hide)
                .map(|(r, _)| *r)
        };
        let (hide, show): (Vec<u32>, Vec<u32>) = (rows(true).collect(), rows(false).collect());
        self.set_lines_hidden(sheet, Axis::Rows, hide, true);
        self.set_lines_hidden(sheet, Axis::Rows, show, false);
        for (col, b) in bounds {
            if let Some(f) = filter.columns.get_mut(&col) {
                f.bounds = b;
            }
        }
        self.set_filter_in(sheet, scope, Some(filter));
    }

    /// What a column's condition came to, for the file.
    fn bounds_of(&self, filter: &ColumnFilter, stats: &ColumnStats) -> Option<FilterBounds> {
        let single = |val: f64| FilterBounds { val, max: None };
        match filter.criteria.as_ref()? {
            Criteria::Top { .. } => stats.top_bound.map(single),
            Criteria::Dynamic(kind) if !kind.is_date() => stats.average.map(single),
            Criteria::Dynamic(kind) => {
                let (start, end) = kind.period(stats.today)?;
                let system = self.date_system();
                Some(FilterBounds {
                    val: system.from_1900(start),
                    max: Some(system.from_1900(end)),
                })
            }
            _ => None,
        }
    }

    /// What a column's criterion measures its cells against.
    fn column_stats(
        &self,
        sheet: SheetId,
        col: u32,
        data: &CellRange,
        filter: &ColumnFilter,
    ) -> ColumnStats {
        let mut stats = ColumnStats::default();
        let Some(criteria) = &filter.criteria else {
            return stats;
        };
        let numbers = || -> Vec<f64> {
            (data.start.row..=data.end.row)
                .filter_map(|row| match self.get(sheet, CellRef::new(row, col)) {
                    Some(CellValue::Number(n)) => Some(*n),
                    _ => None,
                })
                .collect()
        };
        match criteria {
            Criteria::Top {
                top,
                percent,
                count,
            } => {
                let mut nums = numbers();
                if nums.is_empty() {
                    return stats;
                }
                nums.sort_by(f64::total_cmp);
                if *top {
                    nums.reverse();
                }
                // A percentage is rounded down, to one at least, as Excel does:
                // 50% of seven numbers is three.
                let n = if *percent {
                    (nums.len() as f64 * f64::from(*count) / 100.).floor() as usize
                } else {
                    *count as usize
                };
                stats.top_bound = Some(nums[n.clamp(1, nums.len()) - 1]);
            }
            Criteria::Dynamic(kind) if !kind.is_date() => {
                let nums = numbers();
                if !nums.is_empty() {
                    stats.average = Some(nums.iter().sum::<f64>() / nums.len() as f64);
                }
            }
            Criteria::Dynamic(_) => {
                let today = Expr::Call("TODAY".into(), Box::default());
                if let CellValue::Number(n) = formula::evaluate(&today, self, sheet) {
                    stats.today = self.date_system().to_1900(n);
                }
            }
            _ => {}
        }
        stats
    }

    /// Whether the cell at `at` passes `filter`.
    fn passes_filter(
        &self,
        sheet: SheetId,
        eval: &super::ConditionalEval,
        at: CellRef,
        filter: &ColumnFilter,
        stats: &ColumnStats,
    ) -> bool {
        let Some(criteria) = &filter.criteria else {
            return filter.matches(self.display(sheet, at).as_deref())
                || !filter.dates.is_empty()
                    && self
                        .date_group(sheet, at)
                        .is_some_and(|d| filter.dates.iter().any(|g| g.contains(&d)));
        };
        let value = self.get(sheet, at);
        let number = match value {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        };
        match criteria {
            Criteria::Custom { first, second, and } => {
                let shown = self.display(sheet, at).unwrap_or_default();
                let a = first.passes(value, &shown);
                match second {
                    Some(second) => {
                        let b = second.passes(value, &shown);
                        if *and { a && b } else { a || b }
                    }
                    None => a,
                }
            }
            Criteria::Top { top, .. } => match (number, stats.top_bound) {
                (Some(n), Some(bound)) => {
                    if *top {
                        n >= bound
                    } else {
                        n <= bound
                    }
                }
                _ => false,
            },
            Criteria::Dynamic(DynamicKind::AboveAverage) => {
                matches!((number, stats.average), (Some(n), Some(a)) if n > a)
            }
            Criteria::Dynamic(DynamicKind::BelowAverage) => {
                matches!((number, stats.average), (Some(n), Some(a)) if n < a)
            }
            Criteria::Dynamic(kind) => {
                number.is_some_and(|n| kind.in_period(self.date_system().to_1900(n), stats.today))
            }
            Criteria::Color { color, font } => {
                let actual = self.shown_colors(eval, at);
                let actual = if *font { actual.1 } else { actual.0 };
                actual.map(|c| c.to_rgb()) == color.map(|c| c.to_rgb())
            }
            Criteria::Icon { style, index } => {
                let icon = self.conditional_look(eval, at).and_then(|look| look.icon);
                match index {
                    Some(i) => icon
                        .is_some_and(|icon| icon.style == *style && icon.index == usize::from(*i)),
                    None => icon.is_none(),
                }
            }
        }
    }

    /// The fill and font colour a cell shows, a conditional format's over
    /// its own, as Excel's filter by colour sees them (`None`: no fill, or
    /// the automatic font colour).
    pub fn shown_colors(
        &self,
        eval: &super::ConditionalEval,
        at: CellRef,
    ) -> (Option<Color>, Option<Color>) {
        let style = self.style_at(eval.sheet, at);
        let look = self.conditional_look(eval, at);
        let fill = look
            .as_ref()
            .and_then(|l| l.style.fill)
            .unwrap_or_else(|| style.shown_fill());
        let font = look
            .as_ref()
            .and_then(|l| l.style.font_color)
            .unwrap_or(style.font_color);
        (fill, font)
    }

    /// The colours and the icon a cell shows, conditional formats among
    /// them, as filters go by them.
    pub fn shown_look(&self, sheet: SheetId, at: CellRef) -> ShownLook {
        let eval = self.conditional_eval(sheet);
        let (fill, font) = self.shown_colors(&eval, at);
        ShownLook {
            fill,
            font,
            icon: self.conditional_look(&eval, at).and_then(|l| l.icon),
        }
    }

    /// The fill colours, font colours and conditional format icons the
    /// cells of column `col` below the filter's headings show, for Excel's
    /// Filter by Color: each colour once, in the order the column first
    /// shows it, then `None` (no fill, the automatic colour, no icon)
    /// where some cell has it, as Excel's menu lists them. Icons go
    /// lowest first, in each set.
    pub fn filter_colors_in(&self, sheet: SheetId, scope: &FilterScope, col: u32) -> FilterColors {
        let mut colors = FilterColors::default();
        let Some(grid) = self.grid(sheet) else {
            return colors;
        };
        let Some(filter) = self.filter_in(sheet, scope) else {
            return colors;
        };
        let mut range = filter.range;
        if *scope == FilterScope::Sheet {
            range.end.row = data_end(grid, range);
        }
        let eval = self.conditional_eval(sheet);
        let rgb = |c: Option<Color>| c.map(|c| c.to_rgb());
        let mut icons = Vec::new();
        for row in range.start.row + 1..=range.end.row {
            let at = CellRef::new(row, col);
            let (fill, font) = self.shown_colors(&eval, at);
            if !colors.fills.iter().any(|f| rgb(*f) == rgb(fill)) {
                colors.fills.push(fill);
            }
            if !colors.fonts.iter().any(|f| rgb(*f) == rgb(font)) {
                colors.fonts.push(font);
            }
            let icon = self
                .conditional_look(&eval, at)
                .and_then(|l| l.icon)
                .map(|i| (i.style, i.index as u8));
            if !icons.contains(&icon) {
                icons.push(icon);
            }
        }
        // No fill, the automatic colour and no icon last, as Excel's menu
        // lists them; icons lowest first.
        colors.fills.sort_by_key(Option::is_none);
        colors.fonts.sort_by_key(Option::is_none);
        icons.sort_by_key(|i| i.map_or((u8::MAX, u8::MAX), |(s, n)| (s as u8, n)));
        colors.icons = icons;
        colors
    }

    /// The second the date at `at` falls in: a number whose format shows a
    /// day, a month or a year, which is what Excel's filter menu lists in
    /// its tree of dates.
    fn date_group(&self, sheet: SheetId, at: CellRef) -> Option<DateGroup> {
        let Some(CellValue::Number(n)) = self.get(sheet, at) else {
            return None;
        };
        self.format_at(sheet, at)
            .filter(|f| f.has_calendar_date())?;
        DateGroup::of(self.date_system().to_1900(*n))
    }

    /// What Excel's filter menu lists of column `col`: its dates, each once,
    /// later years first, and what its other cells show, in sort order, each
    /// with whether the column's list of values lets it through.
    pub fn filter_list_in(&self, sheet: SheetId, scope: &FilterScope, col: u32) -> FilterList {
        let mut list = FilterList::default();
        let (Some(grid), Some(filter)) = (self.grid(sheet), self.filter_in(sheet, scope)) else {
            return list;
        };
        let current = filter.columns.get(&col);
        let passes = |shown: Option<&str>, date: Option<&DateGroup>| {
            current.is_none_or(|f| {
                f.matches(shown) || date.is_some_and(|d| f.dates.iter().any(|g| g.contains(d)))
            })
        };
        let mut end = filter.range.end.row;
        if *scope == FilterScope::Sheet {
            end = data_end(grid, filter.range);
        }
        let mut dates: BTreeMap<DateGroup, bool> = BTreeMap::new();
        let mut seen: HashMap<String, (SortValue, String, bool)> = HashMap::new();
        for row in filter.range.start.row + 1..=end {
            let at = CellRef::new(row, col);
            let shown = self.display(sheet, at).filter(|s| !s.is_empty());
            if let Some(date) = self.date_group(sheet, at) {
                let passes = passes(shown.as_deref(), Some(&date));
                *dates.entry(date).or_default() |= passes;
            } else if let (Some(value), Some(shown)) = (self.get(sheet, at), shown) {
                let passes = passes(Some(&shown), None);
                seen.entry(shown.to_lowercase())
                    .or_insert_with(|| (SortValue::of(value), shown, passes));
            } else {
                list.blanks = Some(passes(None, None));
            }
        }
        list.dates = dates.into_iter().collect();
        list.dates.sort_by_key(|(d, _)| std::cmp::Reverse(d.year));
        let mut values: Vec<(SortValue, String, bool)> = seen.into_values().collect();
        values.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        list.values = values.into_iter().map(|(_, s, on)| (s, on)).collect();
        list
    }

    /// The last sort of a block of the sheet with no filter, as files
    /// remember it.
    pub fn sheet_sort(&self, sheet: SheetId) -> Option<&SortState> {
        self.grid(sheet)?.sort_state.as_deref()
    }

    pub fn set_sheet_sort(&mut self, sheet: SheetId, sort: Option<SortState>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.sort_state = sort.map(Box::new);
        }
    }

    /// The values the cells of column `col` under the headings of `filter`
    /// show, each once whatever its case, as the column sorts and with an
    /// empty cell last: what a slicer lists.
    pub(super) fn filter_items(
        &self,
        sheet: SheetId,
        filter: &AutoFilter,
        col: u32,
    ) -> Vec<FilterItem> {
        let Some(data) = filter.data() else {
            return Vec::new();
        };
        let eval = self.conditional_eval(sheet);
        let stats: Vec<(u32, &ColumnFilter, ColumnStats)> = filter
            .columns
            .iter()
            .map(|(col, f)| (*col, f, self.column_stats(sheet, *col, &data, f)))
            .collect();
        let mut seen: HashMap<String, (Option<SortValue>, FilterItem)> = HashMap::new();
        for row in data.start.row..=data.end.row {
            let (mut passes, mut others_pass) = (true, true);
            for (c, f, st) in &stats {
                let ok = self.passes_filter(sheet, &eval, CellRef::new(row, *c), f, st);
                *(if *c == col {
                    &mut passes
                } else {
                    &mut others_pass
                }) &= ok;
            }
            let at = CellRef::new(row, col);
            let shown = self.display(sheet, at).filter(|s| !s.is_empty());
            let key = shown.as_ref().map(|s| s.to_lowercase()).unwrap_or_default();
            let (_, item) = seen.entry(key).or_insert_with(|| {
                let sort = self.get(sheet, at).filter(|_| shown.is_some());
                let item = FilterItem {
                    shown,
                    passes: false,
                    others_pass: false,
                };
                (sort.map(SortValue::of), item)
            });
            item.passes |= passes;
            item.others_pass |= others_pass;
        }
        let mut items: Vec<(Option<SortValue>, FilterItem)> = seen.into_values().collect();
        items.sort_by(|a, b| {
            a.0.is_none()
                .cmp(&b.0.is_none())
                .then_with(|| match (&a.0, &b.0) {
                    (Some(a), Some(b)) => a.cmp(b),
                    _ => std::cmp::Ordering::Equal,
                })
                .then_with(|| a.1.shown.cmp(&b.1.shown))
        });
        items.into_iter().map(|(_, item)| item).collect()
    }

    /// The sheet's filter and hidden rows, to put back with
    /// [`Book::restore_filter`].
    pub fn filter_snapshot(&self, sheet: SheetId) -> FilterSnapshot {
        let grid = self.grid(sheet);
        FilterSnapshot {
            filter: grid.and_then(|g| g.filter.clone()),
            advanced: grid.and_then(|g| g.advanced_filter),
            hidden_rows: grid.map(|g| g.hidden_rows.clone()).unwrap_or_default(),
        }
    }

    pub fn restore_filter(&mut self, sheet: SheetId, snapshot: FilterSnapshot) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.filter = snapshot.filter;
            grid.advanced_filter = snapshot.advanced;
            grid.hidden_rows = snapshot.hidden_rows;
        }
        self.hidden_rows_changed();
    }
}

/// What a filter's menu lists of its column (see
/// [`Book::filter_list_in`]), each with whether it is ticked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterList {
    pub dates: Vec<(DateGroup, bool)>,
    pub values: Vec<(String, bool)>,
    /// `None` when no cell is empty.
    pub blanks: Option<bool>,
}

/// A value of a filtered column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilterItem {
    /// What its cells show; `None` for empty ones.
    pub shown: Option<String>,
    /// The column's own filter lets some cell with it through.
    pub passes: bool,
    /// The filters of the other columns let some row with it through.
    pub others_pass: bool,
}

/// The last row of a filter over `range`, grown over rows just below it
/// that hold something in its columns, as data typed under a list is.
fn data_end(grid: &Grid, range: CellRange) -> u32 {
    let mut end = range.end.row;
    let filled = |row: u32| {
        (range.start.col..=range.end.col)
            .any(|col| grid.cells.contains_key(&CellRef::new(row, col)))
    };
    while end + 1 < MAX_ROWS && filled(end + 1) {
        end += 1;
    }
    end
}

/// Moves the filter for rows or columns inserted or deleted (hidden rows
/// move in `hidden.rs`). A filter whose cells are all deleted goes,
/// showing its rows.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.sort_state = grid
        .sort_state
        .take()
        .and_then(|s| s.after(edit))
        .map(Box::new);
    let Some(filter) = grid.filter.take() else {
        return;
    };
    let data = filter.data();
    match filter.after(edit) {
        Some(filter) => grid.filter = Some(filter),
        // Deleted rows took their hidden rows with them; deleted columns
        // leave the rows, which should show again.
        None if edit.axis == Axis::Cols => {
            if let Some(data) = data {
                grid.hidden_rows.remove_all(data.start.row..=data.end.row);
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LineEdit, SortKey};

    #[test]
    fn criteria_judge_numbers_text_dates_colours_and_icons() {
        use crate::{Color, IconSet, IconStyle, Rule, StylePatch};
        let mut book = Book::new();
        let s = book.first_sheet();
        for (row, (name, n)) in [
            ("Head", "n"),
            ("apple", "5"),
            ("Banana", "15"),
            ("cherry", "25"),
            ("", "35"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = row as u32;
            if !name.is_empty() {
                book.set_input(s, CellRef::new(row, 0), name).unwrap();
            }
            book.set_input(s, CellRef::new(row, 1), n).unwrap();
        }
        book.add_auto_filter(s, CellRange::new(CellRef::new(0, 0), CellRef::new(4, 1)));
        let hidden = |book: &Book| -> Vec<u32> { book.hidden_rows(s).collect() };
        let custom = |first: (FilterOp, &str), second: Option<(FilterOp, &str)>, and: bool| {
            Criteria::Custom {
                first: Condition {
                    op: first.0,
                    value: first.1.into(),
                },
                second: second.map(|(op, v)| Condition {
                    op,
                    value: v.into(),
                }),
                and,
            }
        };

        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(custom(
                (FilterOp::GreaterThan, "10"),
                None,
                true,
            ))),
        );
        assert_eq!(hidden(&book), [1]);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(custom(
                (FilterOp::GreaterOrEqual, "15"),
                Some((FilterOp::LessThan, "30")),
                true,
            ))),
        );
        assert_eq!(hidden(&book), [1, 4]);
        book.set_column_filter(
            s,
            0,
            Some(ColumnFilter::by(custom(
                (FilterOp::Equal, "*an*"),
                None,
                true,
            ))),
        );
        // Wildcards ignore case; an empty cell fails everything but "not equal".
        assert_eq!(hidden(&book), [1, 3, 4]);
        book.set_column_filter(
            s,
            0,
            Some(ColumnFilter::by(custom(
                (FilterOp::NotEqual, "apple"),
                None,
                true,
            ))),
        );
        assert_eq!(hidden(&book), [1, 4], "the second column still hides row 5");
        book.set_column_filter(s, 0, None);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Top {
                top: true,
                percent: false,
                count: 2,
            })),
        );
        assert_eq!(hidden(&book), [1, 2]);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Top {
                top: false,
                percent: true,
                count: 50,
            })),
        );
        assert_eq!(hidden(&book), [3, 4]);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Dynamic(
                DynamicKind::AboveAverage,
            ))),
        );
        assert_eq!(hidden(&book), [1, 2], "20 is the average");

        // Dates: today's month and a fixed quarter.
        book.set_input(s, CellRef::new(1, 1), "=TODAY()").unwrap();
        book.set_input(s, CellRef::new(2, 1), "=TODAY()-400")
            .unwrap();
        book.set_input(s, CellRef::new(3, 1), "=DATE(2030,5,1)")
            .unwrap();
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Dynamic(DynamicKind::ThisMonth))),
        );
        assert_eq!(hidden(&book), [2, 3, 4]);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Dynamic(DynamicKind::Quarter(2)))),
        );
        assert!(hidden(&book).contains(&4) && !hidden(&book).contains(&3));
        assert_eq!(DynamicKind::from_name("Q2"), Some(DynamicKind::Quarter(2)));
        assert_eq!(DynamicKind::Month(11).name(), "M11");
        assert_eq!(
            DynamicKind::from_name("thisWeek").map(|k| k.name()),
            Some("thisWeek".into())
        );

        // Colours come from the cell's style, icons from conditional formats.
        book.set_style(
            s,
            CellRange::single(CellRef::new(2, 0)),
            StylePatch {
                fill: Some(Some(Color::rgb(0xFFFF00))),
                ..StylePatch::default()
            },
        );
        book.set_column_filter(
            s,
            0,
            Some(ColumnFilter::by(Criteria::Color {
                color: Some(Color::rgb(0xFFFF00)),
                font: false,
            })),
        );
        book.set_column_filter(s, 1, None);
        assert_eq!(hidden(&book), [1, 3, 4]);
        book.set_column_filter(
            s,
            0,
            Some(ColumnFilter::by(Criteria::Color {
                color: None,
                font: false,
            })),
        );
        assert_eq!(hidden(&book), [2]);
        for row in 1..=4 {
            book.set_input(s, CellRef::new(row, 1), &(row * 10).to_string())
                .unwrap();
        }
        book.set_conditional_rules(
            s,
            vec![crate::ConditionalRule::new(
                vec![CellRange::new(CellRef::new(1, 1), CellRef::new(4, 1))],
                Rule::IconSet(IconSet::new(IconStyle::Arrows3)),
                StylePatch::default(),
            )],
        );
        book.set_column_filter(s, 0, None);
        book.set_column_filter(
            s,
            1,
            Some(ColumnFilter::by(Criteria::Icon {
                style: IconStyle::Arrows3,
                index: Some(2),
            })),
        );
        assert_eq!(
            hidden(&book),
            [1, 2, 3],
            "only 40 reaches the last icon's 67%"
        );
        assert_eq!(
            Criteria::Top {
                top: true,
                percent: true,
                count: 10
            }
            .to_string(),
            "Top 10%"
        );
        assert_eq!(
            custom(
                (FilterOp::GreaterThan, "10"),
                Some((FilterOp::LessThan, "20")),
                true
            )
            .to_string(),
            "> 10 and < 20"
        );
    }

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    /// A list of fruit and amounts under headings in A1:B1.
    fn fruit() -> Book {
        let mut book = Book::new();
        for (cell, input) in [
            ("A1", "Fruit"),
            ("B1", "Qty"),
            ("A2", "Apple"),
            ("B2", "3"),
            ("A3", "pear"),
            ("B3", "5"),
            ("A4", "apple"),
            ("B4", "1"),
            ("B5", "2"),
            ("A6", "Fig"),
            ("B6", "4"),
        ] {
            book.set_input(S, at(cell), input).unwrap();
        }
        book.add_auto_filter(S, range("A1:B6"));
        book
    }

    fn hidden(book: &Book) -> Vec<u32> {
        book.hidden_rows(S).map(|r| r + 1).collect()
    }

    fn only(values: &[&str]) -> ColumnFilter {
        ColumnFilter {
            dates: Vec::new(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            blanks: false,
            criteria: None,
            bounds: None,
        }
    }

    #[test]
    fn filters_hide_rows_that_fail_any_column() {
        let mut book = fruit();
        let list = book.filter_list_in(S, &FilterScope::Sheet, 0);
        let all = |v: &str| (v.to_owned(), true);
        assert_eq!(list.values, [all("Apple"), all("Fig"), all("pear")]);
        assert_eq!((list.dates, list.blanks), (Vec::new(), Some(true)));
        book.set_column_filter(S, 0, Some(only(&["APPLE", "fig"])));
        assert_eq!(hidden(&book), [3, 5], "case is ignored; blanks fail");
        book.set_column_filter(S, 1, Some(only(&["1", "4"])));
        assert_eq!(hidden(&book), [2, 3, 5]);
        book.set_column_filter(S, 0, None);
        assert_eq!(hidden(&book), [2, 3, 5]);
    }

    #[test]
    fn blanks_and_displayed_values_match() {
        let mut book = fruit();
        book.set_input(S, at("B2"), "50%").unwrap();
        book.set_column_filter(
            S,
            0,
            Some(ColumnFilter {
                dates: Vec::new(),
                values: Vec::new(),
                blanks: true,
                criteria: None,
                bounds: None,
            }),
        );
        assert_eq!(hidden(&book), [2, 3, 4, 6]);
        book.set_column_filter(S, 0, None);
        book.set_column_filter(S, 1, Some(only(&["50%"])));
        assert_eq!(hidden(&book), [3, 4, 5, 6]);
    }

    #[test]
    fn removing_the_filter_shows_its_rows_and_undo_restores_it() {
        let mut book = fruit();
        book.set_row_hidden(S, 20, true);
        let before = book.filter_snapshot(S);
        book.set_column_filter(S, 0, Some(only(&["pear"])));
        assert_eq!(hidden(&book), [2, 4, 5, 6, 21]);
        let filtered = book.filter_snapshot(S);
        book.remove_auto_filter(S);
        assert_eq!(book.auto_filter(S), None);
        assert_eq!(hidden(&book), [21], "rows outside the filter stay hidden");
        book.restore_filter(S, filtered);
        assert_eq!(hidden(&book), [2, 4, 5, 6, 21]);
        book.restore_filter(S, before);
        assert_eq!(hidden(&book), [21]);
        assert!(book.auto_filter(S).unwrap().columns.is_empty());
    }

    #[test]
    fn filters_grow_over_data_typed_below() {
        let mut book = fruit();
        book.set_input(S, at("A7"), "pear").unwrap();
        book.set_column_filter(S, 0, Some(only(&["Fig"])));
        assert_eq!(hidden(&book), [2, 3, 4, 5, 7]);
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B7"));
    }

    #[test]
    fn filters_and_hidden_rows_follow_inserted_and_deleted_lines() {
        let mut book = fruit();
        book.set_column_filter(S, 1, Some(only(&["5"])));
        assert_eq!(hidden(&book), [2, 4, 5, 6]);
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 2, 2))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("A1:B8"));
        assert_eq!(hidden(&book), [2, 6, 7, 8], "new rows show");
        book.undo_lines(undo);
        assert_eq!(hidden(&book), [2, 4, 5, 6]);

        book.edit_lines(S, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("B1:C6"));
        assert_eq!(filter.columns.keys().copied().collect::<Vec<_>>(), [2]);
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 2, 1))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("B1:B6"));
        assert!(filter.columns.is_empty(), "its column went");
        // Deleting every filtered column removes the filter and its hiding.
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 1, 1))
            .unwrap();
        assert_eq!(book.auto_filter(S), None);
        assert_eq!(hidden(&book), Vec::<u32>::new());
    }

    #[test]
    fn deleting_filtered_rows_drops_them_from_the_hidden_set() {
        let mut book = fruit();
        book.set_column_filter(S, 1, Some(only(&["5"])));
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 1, 2))
            .unwrap();
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B4"));
        assert_eq!(hidden(&book), [2, 3, 4]);
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 0, 4))
            .unwrap();
        assert_eq!(book.auto_filter(S), None);
        assert!(hidden(&book).is_empty());
    }

    #[test]
    fn sorting_a_filtered_list_moves_only_visible_rows() {
        let mut book = fruit();
        book.set_column_filter(S, 0, Some(only(&["apple", "fig"])));
        let data = book.auto_filter(S).unwrap().data().unwrap();
        book.sort(S, data, &[SortKey::descending(1)]).unwrap();
        let col = |c: &str| {
            (1..=6)
                .map(|r| book.display(S, at(&format!("{c}{r}"))).unwrap_or_default())
                .collect::<Vec<_>>()
        };
        assert_eq!(col("A"), ["Fruit", "Fig", "pear", "Apple", "", "apple"]);
        assert_eq!(col("B"), ["Qty", "4", "5", "3", "2", "1"]);
        assert_eq!(hidden(&book), [3, 5]);
    }
}

#[cfg(test)]
mod excel_rules {
    use super::*;

    fn passes(op: FilterOp, target: &str, value: Option<CellValue>, shown: &str) -> bool {
        Condition {
            op,
            value: target.to_owned(),
        }
        .passes(value.as_ref(), shown)
    }

    #[test]
    fn numbers_meet_numbers_and_text_meets_text_as_in_excel() {
        use FilterOp::*;
        let ten = || Some(CellValue::Number(10.));
        let text = |t: &str| Some(CellValue::Text(t.into()));
        // A number against a number.
        assert!(passes(GreaterThan, "5", ten(), "10"));
        // Text that looks like a number is not one: only "does not
        // equal" lets it through a number, as Excel showed text "10"
        // under <>10 and hid it under >=1.
        assert!(passes(NotEqual, "10", text("10"), "10"));
        assert!(!passes(GreaterOrEqual, "1", text("1"), "1"));
        // Text conditions, wildcards included, never match a number.
        assert!(!passes(Equal, "*1*", ten(), "10"));
        assert!(passes(NotEqual, "*1*", ten(), "10"));
        assert!(!passes(LessThan, "b", ten(), "10"));
        assert!(passes(GreaterThan, "b", text("b2"), "b2"));
        // ~ makes a wildcard plain.
        assert!(passes(Equal, "*~**", text("a*b"), "a*b"));
        assert!(!passes(Equal, "*~**", text("ab"), "ab"));
        // "Does not equal" nothing, written as a space, is "not empty".
        assert!(passes(NotEqual, " ", text("x"), "x"));
        assert!(!passes(NotEqual, " ", None, ""));
        assert!(passes(Equal, "", None, ""));
        // An empty cell meets only "does not equal".
        assert!(passes(NotEqual, "5", None, ""));
        assert!(!passes(LessThan, "5", None, ""));
    }

    #[test]
    fn periods_run_as_excel_writes_them() {
        // Excel on Sunday 2026-11-15 (46341) wrote these val and maxVal.
        let today = 46341.;
        for (kind, start, end) in [
            (DynamicKind::Today, 46341., 46342.),
            (DynamicKind::Tomorrow, 46342., 46343.),
            (DynamicKind::ThisWeek, 46341., 46348.),
            (DynamicKind::LastWeek, 46334., 46341.),
            (DynamicKind::ThisMonth, 46327., 46357.),
            (DynamicKind::NextMonth, 46357., 46388.),
            (DynamicKind::LastQuarter, 46204., 46296.),
            (DynamicKind::ThisYear, 46023., 46388.),
            (DynamicKind::NextYear, 46388., 46753.),
            (DynamicKind::YearToDate, 46023., 46342.),
        ] {
            assert_eq!(kind.period(today), Some((start, end)), "{kind:?}");
        }
        assert_eq!(DynamicKind::Quarter(1).period(today), None);
        assert_eq!(DynamicKind::AboveAverage.period(today), None);
    }

    /// Dates of the 1904 system, times to the second beside one another,
    /// blanks, dates that are text and Reapply after an edit.
    #[test]
    fn groups_of_dates_hold_what_excel_puts_in_them() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_date_system(crate::DateSystem::From1904);
        let at = |r| CellRef::new(r, 0);
        let half = 0.5;
        let second = 1. / 86_400.;
        let day = 43_830.; // 2024-01-01 in the 1904 system.
        let cells = [
            "When".to_owned(),
            day.to_string(),
            (day + half).to_string(),
            (day + half + second).to_string(),
            String::new(),
            "'2024-01-01".to_owned(),
            (day + 366.).to_string(),
        ];
        for (r, input) in (0..).zip(&cells) {
            if !input.is_empty() {
                book.set_input(s, at(r), input).unwrap();
            }
        }
        let format = crate::NumberFormat::new("yyyy-mm-dd hh:mm:ss");
        for r in [1, 2, 3, 6] {
            book.set_cell_format(s, at(r), Some(format.clone()));
        }
        let range = CellRange::new(at(0), at(6));
        book.set_auto_filter(s, Some(AutoFilter::new(range)));
        let list = book.filter_list_in(s, &FilterScope::Sheet, 0);
        let dates: Vec<_> = list
            .dates
            .iter()
            .map(|(d, _)| (d.year, d.within()))
            .collect();
        assert_eq!(
            dates,
            [
                (2025, &[1, 1, 0, 0, 0][..]),
                (2024, &[1, 1, 0, 0, 0]),
                (2024, &[1, 1, 12, 0, 0]),
                (2024, &[1, 1, 12, 0, 1]),
            ]
        );
        assert_eq!(list.values, [("2024-01-01".to_owned(), true)]);
        assert_eq!(list.blanks, Some(true));

        let hidden =
            |book: &Book| -> Vec<u32> { (0..=7).filter(|r| book.is_row_hidden(s, *r)).collect() };
        let by = |within: Vec<u32>, blanks| ColumnFilter {
            dates: vec![DateGroup::new(2024, within)],
            blanks,
            ..ColumnFilter::default()
        };
        book.set_column_filter(s, 0, Some(by(vec![1, 1, 12, 0, 1], false)));
        assert_eq!(hidden(&book), [1, 2, 4, 5, 6]);
        // A text that looks like a date is in no group.
        book.set_column_filter(s, 0, Some(by(vec![], true)));
        assert_eq!(hidden(&book), [5, 6]);
        book.set_input(s, at(6), &day.to_string()).unwrap();
        assert_eq!(hidden(&book), [5, 6], "until it is applied again");
        book.filter_rows(s);
        assert_eq!(hidden(&book), [5]);
    }

    /// The menu of a long column opens soon enough. Run it with
    /// `--release -- --ignored --nocapture` for the time.
    #[test]
    #[ignore = "measures"]
    fn a_long_column_of_dates_is_listed_fast() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |r| CellRef::new(r, 0);
        let rows = 200_000;
        let inputs: Vec<_> = (1..=rows)
            .map(|r| (s, at(r), (40_000. + f64::from(r) / 24.).to_string()))
            .collect();
        book.apply(&inputs);
        let range = CellRange::new(at(0), at(rows));
        book.set_format(s, range, crate::NumberFormat::new("yyyy-mm-dd hh:mm"));
        book.set_auto_filter(s, Some(AutoFilter::new(range)));
        let start = std::time::Instant::now();
        let list = book.filter_list_in(s, &FilterScope::Sheet, 0);
        println!("{} dates in {:?}", list.dates.len(), start.elapsed());
        assert_eq!(list.dates.len(), rows as usize);
    }
}
