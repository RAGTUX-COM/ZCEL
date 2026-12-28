//! Sorting and filtering the fields of a pivot table, as the buttons on
//! its headings do: by labels, by dates and by the values of a value
//! field, and the highest and lowest items (Top 10).
//!
//! What Excel does, each checked against it: labels compare as text, case
//! aside, whatever they hold (10 is less than 3), by the name the table
//! shows an item under. Label filters choose the records first; then the
//! value filters, in the order they were set, each within the items above
//! its field and over the records the ones before it left. An item with
//! no value counts as 0. A filter on one axis leaves the lines of the
//! other where they were, though they may have nothing left in them. Tied
//! items are both in a Top 10, and where the highest items are to reach a
//! percentage or a sum, the one that reaches it is in.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::Book;
use super::filter::{DynamicKind, wildcard_match};
use super::pivot_groups::FieldGroup;
use super::pivot_options::sort_items;
use super::pivots::{
    BaseItem, DataField, PivotDim, PivotField, PivotLine, PivotTable, is_pivot_item,
};
use crate::formula::{self, Expr};
use crate::{CellRef, CellValue, DateSystem};

/// How a field's items are kept in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotSort {
    pub descending: bool,
    /// The value field they go by; by their labels without one.
    pub by: Option<PivotSortBy>,
}

/// The values a field's items are sorted by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotSortBy {
    /// The value field, among the table's.
    pub data: usize,
    /// The line of the other axis whose values count, as the items of its
    /// fields (each by its field's name), outermost first; the grand
    /// totals when empty.
    pub line: Vec<(String, String)>,
}

/// A comparison of a label, date or value filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PivotCompare {
    Equal,
    NotEqual,
    BeginsWith,
    NotBeginsWith,
    EndsWith,
    NotEndsWith,
    Contains,
    NotContains,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Between,
    NotBetween,
}

impl PivotCompare {
    pub const ALL: [Self; 14] = [
        Self::Equal,
        Self::NotEqual,
        Self::BeginsWith,
        Self::NotBeginsWith,
        Self::EndsWith,
        Self::NotEndsWith,
        Self::Contains,
        Self::NotContains,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::Between,
        Self::NotBetween,
    ];

    /// The comparisons that take a pattern of text: labels' alone.
    pub const fn is_text(self) -> bool {
        matches!(
            self,
            Self::BeginsWith
                | Self::NotBeginsWith
                | Self::EndsWith
                | Self::NotEndsWith
                | Self::Contains
                | Self::NotContains
        )
    }

    /// Whether it takes two bounds.
    pub const fn takes_two(self) -> bool {
        matches!(self, Self::Between | Self::NotBetween)
    }

    /// Whether something that compares with the first bound as `low` and
    /// with the second as `high` passes. The text patterns are not
    /// comparisons.
    fn holds(self, low: Ordering, high: Ordering) -> bool {
        match self {
            Self::Equal => low.is_eq(),
            Self::NotEqual => low.is_ne(),
            Self::Greater => low.is_gt(),
            Self::GreaterOrEqual => low.is_ge(),
            Self::Less => low.is_lt(),
            Self::LessOrEqual => low.is_le(),
            Self::Between => low.is_ge() && high.is_le(),
            Self::NotBetween => low.is_lt() || high.is_gt(),
            _ => false,
        }
    }
}

/// What a label filter lets through.
#[derive(Debug, Clone, PartialEq)]
pub enum PivotLabelTest {
    /// Labels that compare so with a text, `*` and `?` standing for any
    /// characters and any one in the comparisons for equality and parts
    /// (`high` is the second bound of a range).
    Text {
        compare: PivotCompare,
        value: String,
        high: String,
    },
    /// Dates that compare so with a day, as the book's serials.
    Date {
        compare: PivotCompare,
        value: f64,
        high: f64,
    },
    /// Dates in a period: this month, a quarter of any year.
    Period(DynamicKind),
}

impl PivotLabelTest {
    /// Whether an item passes that the table shows as `label` and whose
    /// value is `item`, today being `today` (a 1900 serial) and the
    /// book's dates those of `system`.
    pub fn passes(&self, item: &str, label: &str, today: f64, system: DateSystem) -> bool {
        match self {
            Self::Text {
                compare,
                value,
                high,
            } => {
                let (label, value) = (label.to_lowercase(), value.to_lowercase());
                let like = |pattern: String| wildcard_match(&pattern, &label);
                match compare {
                    PivotCompare::Equal => like(value),
                    PivotCompare::NotEqual => !like(value),
                    PivotCompare::BeginsWith => like(format!("{value}*")),
                    PivotCompare::NotBeginsWith => !like(format!("{value}*")),
                    PivotCompare::EndsWith => like(format!("*{value}")),
                    PivotCompare::NotEndsWith => !like(format!("*{value}")),
                    PivotCompare::Contains => like(format!("*{value}*")),
                    PivotCompare::NotContains => !like(format!("*{value}*")),
                    other => {
                        let to = |other: &str| crate::collation::compare(&label, other);
                        other.holds(to(&value), to(high))
                    }
                }
            }
            Self::Date {
                compare,
                value,
                high,
            } => item.parse::<f64>().is_ok_and(|day| {
                let day = day.floor();
                compare.holds(day.total_cmp(value), day.total_cmp(high))
            }),
            Self::Period(kind) => item
                .parse::<f64>()
                .is_ok_and(|day| kind.in_period(system.to_1900(day), today)),
        }
    }
}

/// A field's label or date filter.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotLabelFilter {
    pub test: PivotLabelTest,
    /// When it was set among the table's filters: the lowest first.
    pub turn: u32,
}

/// What the highest or lowest items of a Top 10 filter are to reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotTopOf {
    /// So many items.
    Items,
    /// That percentage of all the items' total.
    Percent,
    /// That total.
    Sum,
}

/// What a value filter lets through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PivotValueTest {
    /// Items whose value compares so with a number.
    Compare {
        compare: PivotCompare,
        value: f64,
        high: f64,
    },
    /// The highest (or lowest) items, until they reach `count`.
    Top {
        top: bool,
        of: PivotTopOf,
        count: f64,
    },
}

impl PivotValueTest {
    /// Which of the items with these values, those of a field under one
    /// item of the fields above it, pass.
    fn passing(&self, values: &[f64]) -> Vec<bool> {
        let (top, of, count) = match *self {
            Self::Compare {
                compare,
                value,
                high,
            } => {
                let holds =
                    |v: &f64| !v.is_nan() && compare.holds(v.total_cmp(&value), v.total_cmp(&high));
                return values.iter().map(holds).collect();
            }
            Self::Top { top, of, count } => (top, of, count),
        };
        let mut order: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
        order.sort_by(f64::total_cmp);
        if top {
            order.reverse();
        }
        let enough = match of {
            PivotTopOf::Items => count,
            PivotTopOf::Percent => count / 100. * order.iter().sum::<f64>(),
            PivotTopOf::Sum => count,
        };
        let mut reached = 0.;
        let mut last = None;
        for value in &order {
            if reached >= enough {
                break;
            }
            reached += if of == PivotTopOf::Items { 1. } else { *value };
            last = Some(*value);
        }
        values
            .iter()
            .map(|v| last.is_some_and(|last| if top { *v >= last } else { *v <= last }))
            .collect()
    }
}

/// A field's value or Top 10 filter.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotValueFilter {
    /// The value field it goes by, among the table's.
    pub data: usize,
    pub test: PivotValueTest,
    /// When it was set among the table's filters: the lowest first.
    pub turn: u32,
}

/// The value of an item of an axis, given the items of its fields down to
/// it, for value field `data`, over one line of the other axis.
pub(super) type ValueOf<'a> = dyn Fn(&[String], &[String], usize) -> Option<CellValue> + 'a;

/// A summary as a filter or a sort takes it: nothing is 0, and what is no
/// number is not one.
fn number(value: Option<CellValue>) -> f64 {
    match value {
        None => 0.,
        // Never -0, which would come before 0.
        Some(CellValue::Number(n)) => n + 0.,
        Some(_) => f64::NAN,
    }
}

impl PivotField {
    /// Whether the field's label filter lets `item` through.
    pub(super) fn label_passes(&self, item: &str, today: f64, system: DateSystem) -> bool {
        self.label_filter
            .as_ref()
            .is_none_or(|f| f.test.passes(item, self.item_caption(item), today, system))
    }

    /// Whether the field's date filter lets a record through whose cell
    /// holds `value`.
    pub(super) fn date_passes(
        &self,
        value: Option<&CellValue>,
        today: f64,
        system: DateSystem,
    ) -> bool {
        self.label_filter.as_ref().is_none_or(|f| match value {
            Some(CellValue::Number(n)) => f.test.passes(&n.to_string(), "", today, system),
            _ => false,
        })
    }

    /// Whether the field has a filter of its own, or items hidden.
    pub fn is_filtered(&self) -> bool {
        self.label_filter.is_some() || self.value_filter.is_some() || !self.hidden.is_empty()
    }

    /// Puts `items`, the field's, in the order its sort by labels gives
    /// them. Groups of dates and of numbers go in the order of time and
    /// size rather than by their names.
    /// Others in one of `lists` go by it.
    pub(super) fn sort_labels(&self, items: &mut [String], lists: &[Vec<String>]) {
        let Some(PivotSort {
            descending,
            by: None,
        }) = &self.sort
        else {
            return;
        };
        let place = |item: &String| self.cache_items.iter().position(|c| c == item);
        let ordered = self.group.as_ref().is_some_and(FieldGroup::is_ordered);
        if ordered {
            items.sort_by_key(place);
        } else {
            sort_items(items, &|i| self.item_caption(i).to_owned(), lists);
        }
        if *descending {
            items.reverse();
        }
    }
}

impl PivotTable {
    /// The turn of the next filter set: after all the others.
    fn next_turn(&self) -> u32 {
        let turns = self.fields.iter().flat_map(|f| {
            let label = f.label_filter.as_ref().map(|f| f.turn);
            label
                .into_iter()
                .chain(f.value_filter.as_ref().map(|f| f.turn))
        });
        turns.max().unwrap_or(0).saturating_add(1)
    }

    /// Filters `field` by its labels, or takes that filter off. Unless the
    /// table allows several filters on a field, its others go.
    pub fn filter_labels(&mut self, field: usize, test: Option<PivotLabelTest>) {
        let (turn, several) = (self.next_turn(), self.several_filters);
        let Some(f) = self.fields.get_mut(field) else {
            return;
        };
        if test.is_some() && !several {
            f.value_filter = None;
            f.hidden.clear();
        }
        f.label_filter = test.map(|test| PivotLabelFilter { test, turn });
    }

    /// Filters `field` by the values of value field `data`, or takes that
    /// filter off. Unless the table allows several filters on a field, its
    /// others go.
    pub fn filter_values(&mut self, field: usize, by: Option<(usize, PivotValueTest)>) {
        let (turn, several) = (self.next_turn(), self.several_filters);
        let Some(f) = self.fields.get_mut(field) else {
            return;
        };
        if by.is_some() && !several {
            f.label_filter = None;
            f.hidden.clear();
        }
        f.value_filter = by.map(|(data, test)| PivotValueFilter { data, test, turn });
    }

    /// Shows only the items of `field` not in `hidden`. Unless the table
    /// allows several filters on a field, its others go.
    pub fn filter_by_hand(&mut self, field: usize, hidden: Vec<String>) {
        let several = self.several_filters;
        let Some(f) = self.fields.get_mut(field) else {
            return;
        };
        if !hidden.is_empty() && !several {
            f.label_filter = None;
            f.value_filter = None;
        }
        f.hidden = hidden;
    }

    /// Takes every filter off `field`: its own, and its hidden items.
    pub fn clear_field_filters(&mut self, field: usize) {
        if let Some(f) = self.fields.get_mut(field) {
            f.label_filter = None;
            f.value_filter = None;
            f.hidden.clear();
        }
    }

    /// The headings with a button to sort and filter by
    /// ([`PivotTable::heading_cells`]), each with the fields it is for,
    /// outermost first: those whose labels share its column, or all the
    /// fields across the top.
    pub fn heading_fields(&self) -> Vec<(CellRef, Vec<usize>)> {
        let start = self.range.start;
        self.heading_cells()
            .into_iter()
            .map(|at| {
                let col = at.col - start.col;
                if col >= self.label_cols {
                    return (at, self.cols.clone());
                }
                let dims = self.row_dims();
                let here = dims
                    .iter()
                    .enumerate()
                    .filter_map(|(level, dim)| match dim {
                        PivotDim::Field(f)
                            if self.label_place(level).is_some_and(|p| p.0 == col) =>
                        {
                            Some(*f)
                        }
                        _ => None,
                    });
                (at, here.collect())
            })
            .filter(|(_, fields)| !fields.is_empty())
            .collect()
    }

    /// The items of the axis that field `field` is not on which the cell
    /// `at` is under, each with its field's name: the line whose values
    /// sort the field when that cell is chosen. `None` for a cell that is
    /// no value of the table, or on a line of one value field alone.
    pub fn line_through(&self, field: usize, at: CellRef) -> Option<Vec<(String, String)>> {
        if !self.is_value_cell(at) {
            return None;
        }
        let (dims, keys, place) = if self.rows.contains(&field) {
            let place = at.col - self.range.start.col - self.label_cols;
            (self.col_dims(), &self.column_keys, place)
        } else {
            let place = at.row - self.range.start.row - self.header_rows;
            (self.row_dims(), &self.line_keys, place)
        };
        let items = dims.into_iter().zip(keys.get(place as usize)?);
        let line = items.filter_map(|(dim, item)| match dim {
            PivotDim::Field(f) if is_pivot_item(item) => {
                Some((self.fields.get(f)?.name.clone(), item.clone()))
            }
            _ => None,
        });
        Some(line.collect())
    }

    /// Follows the value fields from `before`: a sort or a filter by one
    /// goes on by it wherever it has moved to, and goes with it, as in
    /// Excel, when it is taken away. Ones set with the change are left.
    pub(super) fn follow_values(&mut self, before: &[DataField], old: &[PivotField]) {
        if self.data == before {
            return;
        }
        let same = |a: &DataField, b: &DataField| a.name == b.name;
        // Renamed in place, a value field is still where it was.
        let now = |at: usize| -> Option<usize> {
            let was = before.get(at)?;
            self.data.iter().position(|d| same(d, was)).or_else(|| {
                let here = self.data.get(at)?;
                (self.data.len() == before.len() && !before.iter().any(|d| same(d, here)))
                    .then_some(at)
            })
        };
        for field in &mut self.fields {
            let old = old.iter().find(|f| f.name == field.name);
            if let Some(sort) = &mut field.sort
                && old.is_some_and(|o| o.sort.as_ref() == Some(sort))
                && let Some(by) = &mut sort.by
            {
                match now(by.data) {
                    Some(at) => by.data = at,
                    None => field.sort = None,
                }
            }
            if let Some(filter) = &mut field.value_filter
                && old.is_some_and(|o| o.value_filter.as_ref() == Some(filter))
            {
                match now(filter.data) {
                    Some(at) => filter.data = at,
                    None => field.value_filter = None,
                }
            }
        }
    }

    /// Follows the items value fields are compared with ("Difference
    /// From") from `before`, each named by its place among its field's: to
    /// where a sort or a move put it, and where the field has it no more,
    /// the field's values are shown as they are, as in Excel. One set with
    /// the change is left.
    pub(super) fn follow_base_items(&mut self, before: &Self) {
        for d in &mut self.data {
            let (BaseItem::Item(at), true) = (d.base_item, d.show_as.needs_item()) else {
                continue;
            };
            let was = before.data.iter().find(|was| was.name == d.name);
            let was = was.filter(|w| (w.show_as, w.base_item) == (d.show_as, d.base_item));
            let old = was.and_then(|w| before.fields.get(w.base_field));
            let (Some(old), Some(now)) = (old, self.fields.get(d.base_field)) else {
                continue;
            };
            let same = old.name.eq_ignore_ascii_case(&now.name);
            let Some(item) = old.items.get(at).filter(|_| same && !now.items.is_empty()) else {
                continue;
            };
            match now.items.iter().position(|i| i == item) {
                Some(at) => d.base_item = BaseItem::Item(at),
                None => d.show_as_they_are(),
            }
        }
    }

    /// The value filters of the fields on the axes in the order they are
    /// worked out, each with whether its field is on the rows and its
    /// level there.
    pub(super) fn value_filters(&self) -> Vec<(bool, usize, &PivotValueFilter)> {
        let on = |axis: &'_ [usize], rows: bool| -> Vec<(bool, usize, &PivotValueFilter)> {
            axis.iter()
                .enumerate()
                .filter_map(|(level, f)| {
                    let filter = self.fields.get(*f)?.value_filter.as_ref()?;
                    (filter.data < self.data.len()).then_some((rows, level, filter))
                })
                .collect()
        };
        let mut out = on(&self.rows, true);
        out.extend(on(&self.cols, false));
        out.sort_by_key(|(_, _, f)| f.turn);
        out
    }

    /// The items of the axis with the fields `other` that a sort by one of
    /// its lines names; every one of them (the grand totals) when they are
    /// not the outermost of that axis any more.
    fn sort_line(&self, by: &PivotSortBy, other: &[usize]) -> Vec<String> {
        let named = by.line.iter().zip(other);
        if by.line.len() <= other.len()
            && named
                .clone()
                .all(|((name, _), f)| self.fields.get(*f).is_some_and(|f| f.name == *name))
        {
            named.map(|((_, item), _)| item.clone()).collect()
        } else {
            Vec::new()
        }
    }

    /// Where each item of the axis `axis` that is sorted by values goes
    /// among those under the same items above it: by the items from the
    /// outermost to it, for the fields so sorted. `keys` are the axis's
    /// items, `rank` a field's own order, which equal values keep.
    pub(super) fn value_places(
        &self,
        axis: &[usize],
        other: &[usize],
        keys: &[Vec<String>],
        rank: &dyn Fn(usize, &str) -> usize,
        value: &ValueOf,
    ) -> HashMap<Vec<String>, usize> {
        let mut places = HashMap::new();
        for (level, field) in axis.iter().enumerate() {
            let sort = self.fields.get(*field).and_then(|f| f.sort.as_ref());
            let Some(PivotSort {
                descending,
                by: Some(by),
            }) = sort
            else {
                continue;
            };
            if by.data >= self.data.len() {
                continue;
            }
            let line = self.sort_line(by, other);
            for items in siblings(keys, level).into_values() {
                let mut valued: Vec<(f64, Vec<String>)> = items
                    .into_iter()
                    .map(|key| (number(value(&key, &line, by.data)), key))
                    .collect();
                valued.sort_by(|(a, x), (b, y)| {
                    let order = a.total_cmp(b);
                    let order = if *descending { order.reverse() } else { order };
                    order.then_with(|| rank(*field, &x[level]).cmp(&rank(*field, &y[level])))
                });
                for (at, (_, key)) in valued.into_iter().enumerate() {
                    places.insert(key, at);
                }
            }
        }
        places
    }
}

impl Book {
    /// The items of a field of pivot table `index` sorted once by what is
    /// at `at`, as Excel's Sort buttons sort them: by the labels for a
    /// label; for a value by the values beside it, down its column where
    /// it is on an item's line, or along the row of the grand totals.
    /// `label` is the field a label there is of. The field, and its items
    /// in their new order.
    pub fn sorted_by_pivot_cell(
        &self,
        index: usize,
        at: CellRef,
        label: Option<usize>,
        descending: bool,
    ) -> Option<(usize, Vec<String>)> {
        let pivot = self.pivots.get(index)?;
        let worked = self.pivot_output(index).ok()?;
        if worked.range != pivot.range || !pivot.range.contains(at) {
            return None;
        }
        if !pivot.is_value_cell(at) {
            let field = label?;
            let mut items = worked.items.get(field)?.clone();
            let by_label = PivotField {
                sort: Some(PivotSort {
                    descending,
                    by: None,
                }),
                ..pivot.fields[field].clone()
            };
            by_label.sort_labels(&mut items, self.lists_of(pivot));
            return Some((field, items));
        }
        let start = pivot.range.start;
        let (top, left) = (
            start.row + worked.header_rows,
            start.col + worked.label_cols,
        );
        let line = (at.row - top) as usize;
        let column = (at.col - left) as usize;
        // On an item's line its field is sorted; else its column's.
        let down = matches!(worked.lines.get(line)?, PivotLine::Grand);
        let (kinds, keys, dims, own) = if down {
            (
                &worked.columns,
                &worked.column_keys,
                pivot.col_dims(),
                column,
            )
        } else {
            (&worked.lines, &worked.line_keys, pivot.row_dims(), line)
        };
        let key = keys.get(own)?;
        let level = key.len().checked_sub(1)?;
        let PivotDim::Field(field) = *dims.get(level)? else {
            return None;
        };
        let mut valued: Vec<(f64, String)> = Vec::new();
        for (n, other) in keys.iter().enumerate() {
            let beside = other.len() == key.len() && other[..level] == key[..level];
            if !beside || kinds.get(n) != kinds.get(own) {
                continue;
            }
            let cell = if down {
                CellRef::new(at.row, left + n as u32)
            } else {
                CellRef::new(top + n as u32, at.col)
            };
            let value = worked.cells.iter().find(|(at, _)| *at == cell);
            valued.push((number(value.map(|(_, v)| v.clone())), other[level].clone()));
        }
        valued.sort_by(|(a, _), (b, _)| {
            let order = a.total_cmp(b);
            if descending { order.reverse() } else { order }
        });
        // Those items take the places they had, in their new order.
        let mut sorted = valued.iter().map(|(_, item)| item);
        let items = worked.items.get(field)?.iter().map(|item| {
            if valued.iter().any(|(_, i)| i == item) {
                sorted.next().unwrap_or(item).clone()
            } else {
                item.clone()
            }
        });
        Some((field, items.collect()))
    }

    /// Today, as a 1900 serial, for a table with a filter that goes by it
    /// (0 for any other).
    pub fn today_for_pivots(&self, pivot: &PivotTable) -> f64 {
        let by_today = pivot.fields.iter().any(|f| {
            let test = f.label_filter.as_ref().map(|f| &f.test);
            matches!(test, Some(PivotLabelTest::Period(_)))
        });
        if !by_today {
            return 0.;
        }
        self.today()
    }

    /// Today as a 1900 serial, as `TODAY` gives it.
    pub fn today(&self) -> f64 {
        let today = Expr::Call("TODAY".into(), Box::default());
        match formula::evaluate(&today, self, self.first_sheet()) {
            CellValue::Number(n) => self.date_system().to_1900(n),
            _ => 0.,
        }
    }
}

/// The different items of level `level` among `keys`, each with the items
/// above it, by those.
fn siblings(keys: &[Vec<String>], level: usize) -> BTreeMap<Vec<String>, Vec<Vec<String>>> {
    let mut out: BTreeMap<Vec<String>, Vec<Vec<String>>> = BTreeMap::new();
    let mut met: HashSet<&[String]> = HashSet::new();
    for key in keys {
        let Some(own) = key.get(..=level) else {
            continue;
        };
        if met.insert(own) {
            out.entry(own[..level].to_vec())
                .or_default()
                .push(own.to_vec());
        }
    }
    out
}

/// The items from the outermost to level `level` among `keys` that
/// `filter` keeps, `value` giving each one's.
pub(super) fn kept_by_value(
    filter: &PivotValueFilter,
    level: usize,
    keys: &[Vec<String>],
    value: &ValueOf,
) -> HashSet<Vec<String>> {
    siblings(keys, level)
        .into_values()
        .flat_map(|items| {
            let values: Vec<f64> = items
                .iter()
                .map(|key| number(value(key, &[], filter.data)))
                .collect();
            let passing = filter.test.passing(&values);
            items.into_iter().zip(passing)
        })
        .filter(|(_, passes)| *passes)
        .map(|(key, _)| key)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(compare: PivotCompare, value: &str, high: &str) -> PivotLabelTest {
        PivotLabelTest::Text {
            compare,
            value: value.to_owned(),
            high: high.to_owned(),
        }
    }

    fn passes(test: &PivotLabelTest, label: &str) -> bool {
        test.passes(label, label, 45_000., DateSystem::default())
    }

    #[test]
    fn labels_are_compared_as_text_without_case_and_with_wildcards() {
        let begins = text(PivotCompare::BeginsWith, "n?r", "");
        assert!(passes(&begins, "North"));
        assert!(!passes(&begins, "South"));
        assert!(passes(&text(PivotCompare::Contains, "UT", ""), "South"));
        assert!(!passes(&text(PivotCompare::NotContains, "UT", ""), "South"));
        // Ten is before three, as in Excel.
        assert!(passes(&text(PivotCompare::Less, "3", ""), "10"));
        let between = text(PivotCompare::Between, "b", "m");
        assert!(passes(&between, "East"));
        assert!(!passes(&between, "West"));
    }

    #[test]
    fn a_filter_replaces_the_fields_others_unless_several_are_allowed() {
        let field = |name: &str| PivotField {
            name: name.to_owned(),
            items: vec!["a".to_owned(), "b".to_owned()],
            ..PivotField::default()
        };
        let sheet = Book::new().first_sheet();
        let mut pivot = PivotTable::new("P", sheet, CellRef::new(0, 0));
        pivot.fields = vec![field("One"), field("Two")];
        pivot.rows = vec![0, 1];
        let top = PivotValueTest::Top {
            top: true,
            of: PivotTopOf::Items,
            count: 1.,
        };
        let label = text(PivotCompare::Equal, "a", "");
        pivot.filter_labels(0, Some(label.clone()));
        pivot.filter_values(0, Some((0, top)));
        assert!(pivot.fields[0].label_filter.is_none());
        pivot.filter_by_hand(0, vec!["b".to_owned()]);
        assert!(pivot.fields[0].value_filter.is_none());
        assert_eq!(pivot.fields[0].hidden, ["b"]);
        assert!(!pivot.fields[1].is_filtered(), "another field's stand");
        pivot.clear_field_filters(0);
        assert!(!pivot.fields[0].is_filtered());
        pivot.several_filters = true;
        pivot.filter_labels(0, Some(label));
        pivot.filter_values(0, Some((0, top)));
        assert!(pivot.fields[0].label_filter.is_some());
        assert!(pivot.fields[0].value_filter.is_some());
    }
}
