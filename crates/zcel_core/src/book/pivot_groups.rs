//! Grouped pivot fields: a field whose items are groups of another
//! field's values (or of its own), as Excel's Group command makes them:
//! dates and times by a unit, numbers in ranges, and items put together
//! by hand. Each value is put in its group by where the group comes
//! among the field's names, which are those Excel writes (`groupItems`).

use super::Book;
use super::pivots::{PivotField, PivotTable};
use crate::format::{date_serial, serial_to_datetime};
use crate::{CellRef, CellValue, format_general};

/// A field whose items are groups of the values of field `base`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldGroup {
    pub base: usize,
    pub by: GroupBy,
}

impl FieldGroup {
    /// Whether the groups have an order of their own, of time or size,
    /// rather than their names'.
    pub(super) const fn is_ordered(&self) -> bool {
        !matches!(self.by, GroupBy::Items(_))
    }
}

/// How a field's values are put into groups.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupBy {
    /// Numbers in ranges `interval` wide from `start` up to `end`, with a
    /// group for those below and one for those above (`rangePr startNum
    /// endNum groupInterval`).
    Numbers {
        start: f64,
        end: f64,
        interval: f64,
        /// The start and end were the data's own (`autoStart`,
        /// `autoEnd`), and follow it.
        auto_start: bool,
        auto_end: bool,
    },
    /// Dates and times by `unit` (`rangePr groupBy`), from `start` to
    /// `end` (serials), days `interval` at a time.
    Dates {
        unit: DateUnit,
        start: f64,
        end: f64,
        interval: f64,
        auto_start: bool,
        auto_end: bool,
    },
    /// Each of the base field's values, as its cache lists them, in the
    /// group at that place among the field's names (`discretePr`).
    Items(Vec<usize>),
}

/// What dates are grouped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
    Months,
    Quarters,
    Years,
}

impl DateUnit {
    /// In the order Excel's Grouping dialog lists them.
    pub const ALL: [Self; 7] = [
        Self::Seconds,
        Self::Minutes,
        Self::Hours,
        Self::Days,
        Self::Months,
        Self::Quarters,
        Self::Years,
    ];

    /// The name a file gives it (`groupBy`).
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Seconds => "seconds",
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
            Self::Months => "months",
            Self::Quarters => "quarters",
            Self::Years => "years",
        }
    }

    pub fn from_file(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.file_name() == name)
    }

    /// What Excel calls it, in the Grouping dialog and in the names of the
    /// fields grouping makes ("Months (Date)").
    pub const fn label(self) -> &'static str {
        match self {
            Self::Seconds => "Seconds",
            Self::Minutes => "Minutes",
            Self::Hours => "Hours",
            Self::Days => "Days",
            Self::Months => "Months",
            Self::Quarters => "Quarters",
            Self::Years => "Years",
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The days of each month in a leap year, which grouping by days lists.
const MONTH_DAYS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A date as Excel's grouping labels write it: `1/15/2024`.
fn short_date(serial: f64) -> String {
    match serial_to_datetime(serial) {
        Some(d) => format!("{}/{}/{}", d.month, d.day, d.year),
        None => format_general(serial),
    }
}

impl GroupBy {
    /// How many ranges there are from the start to the end. An end at
    /// which a range would start is in the one before (2 to 12 by 5 is
    /// 2-6 and 7-12).
    fn ranges(start: f64, end: f64, interval: f64) -> usize {
        if interval <= 0. || end < start {
            return 1;
        }
        (((end - start) / interval).ceil() as usize).max(1)
    }

    /// Where `value` goes among the groups' names, as [`Self::names`]
    /// lists them (or, for items, the field's names): `None` for a value
    /// no group takes (text among numbers, a blank, an item never seen).
    /// `base_items` are the base field's values as its cache lists them.
    pub fn index(&self, value: Option<&CellValue>, base_items: &[String]) -> Option<usize> {
        let number = match value {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        };
        match self {
            Self::Items(of) => {
                let text = super::pivots::item_text(value);
                let at = base_items.iter().position(|i| *i == text)?;
                of.get(at).copied()
            }
            Self::Numbers {
                start,
                end,
                interval,
                ..
            } => {
                let n = number?;
                let count = Self::ranges(*start, *end, *interval);
                Some(if n < *start {
                    0
                } else if n > *end {
                    count + 1
                } else {
                    (((n - start) / interval).floor() as usize).min(count - 1) + 1
                })
            }
            Self::Dates {
                unit,
                start,
                end,
                interval,
                ..
            } => {
                let n = number?;
                let last = self.names().len() - 1;
                if n < *start {
                    return Some(0);
                }
                if n.floor() > end.floor() {
                    return Some(last);
                }
                let d = serial_to_datetime(n)?;
                let first = serial_to_datetime(*start)?;
                let at = match unit {
                    DateUnit::Seconds => 1 + d.second as usize,
                    DateUnit::Minutes => 1 + d.minute as usize,
                    DateUnit::Hours => 1 + d.hour as usize,
                    DateUnit::Months => d.month as usize,
                    DateUnit::Quarters => 1 + (d.month as usize - 1) / 3,
                    DateUnit::Years => 1 + (d.year - first.year).max(0) as usize,
                    DateUnit::Days if *interval > 1. => {
                        1 + ((n.floor() - start.floor()) / interval).floor() as usize
                    }
                    DateUnit::Days => {
                        // The day of the year, counted as in a leap year.
                        let before =
                            date_serial(2000, i64::from(d.month), 1) - date_serial(2000, 1, 1);
                        before as usize + d.day as usize
                    }
                };
                Some(at.min(last))
            }
        }
    }

    /// The groups' names, as Excel writes them (`groupItems`): one for the
    /// values below the start, one for each group, one for those above
    /// the end. Items grouped by hand are named by the field.
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Items(_) => Vec::new(),
            Self::Numbers {
                start,
                end,
                interval,
                ..
            } => {
                // Whole numbers end a range one short of the next's start
                // (1-4, 5-8); others at it (0.5-1, 1-1.5).
                let whole = start.fract() == 0. && interval.fract() == 0.;
                let count = Self::ranges(*start, *end, *interval);
                let mut out = vec![format!("<{}", format_general(*start))];
                let mut top = *start;
                for k in 0..count {
                    let from = start + k as f64 * interval;
                    top = if whole {
                        from + interval - 1.
                    } else {
                        from + interval
                    };
                    if k + 1 == count {
                        top = top.max(*end);
                    }
                    out.push(format!("{}-{}", format_general(from), format_general(top)));
                }
                let taken_in = count > 0 && top == *end && (end - start) % interval == 0.;
                let above = if whole && !taken_in { top + 1. } else { top };
                out.push(format!(">{}", format_general(above)));
                out
            }
            Self::Dates {
                unit,
                start,
                end,
                interval,
                ..
            } => {
                let mut out = vec![format!("<{}", short_date(*start))];
                match unit {
                    DateUnit::Seconds | DateUnit::Minutes => {
                        out.extend((0..60).map(|m| format!(":{m:02}")));
                    }
                    DateUnit::Hours => out.extend((0..24).map(|h| {
                        let half = if h < 12 { "AM" } else { "PM" };
                        format!("{} {half}", if h % 12 == 0 { 12 } else { h % 12 })
                    })),
                    DateUnit::Months => out.extend(MONTHS.iter().map(|m| (*m).to_owned())),
                    DateUnit::Quarters => out.extend((1..=4).map(|q| format!("Qtr{q}"))),
                    DateUnit::Years => {
                        let year = |s: f64| serial_to_datetime(s).map_or(1900, |d| d.year);
                        out.extend((year(*start)..=year(*end)).map(|y| y.to_string()));
                    }
                    DateUnit::Days if *interval > 1. => {
                        let mut from = start.floor();
                        while from <= end.floor() {
                            let to = (from + interval - 1.).min(end.floor());
                            out.push(format!("{} - {}", short_date(from), short_date(to)));
                            from += interval;
                        }
                    }
                    DateUnit::Days => {
                        for (name, days) in MONTHS.iter().zip(MONTH_DAYS) {
                            out.extend((1..=days).map(|d| format!("{d}-{name}")));
                        }
                    }
                }
                out.push(format!(">{}", short_date(*end)));
                out
            }
        }
    }
}

/// What a field's values are, for grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Dates,
    Numbers,
    /// Text, or a mix: grouped by hand.
    Items,
}

/// What Excel's Grouping dialog asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Grouping {
    /// Dates by each of `units`, from `start` to `end` (the data's first
    /// day and the day after its last when `None`), days `days` at a
    /// time.
    Dates {
        units: Vec<DateUnit>,
        start: Option<f64>,
        end: Option<f64>,
        days: f64,
    },
    /// Numbers in ranges `by` wide, from `start` to `end` (the data's
    /// least and greatest when `None`).
    Numbers {
        start: Option<f64>,
        end: Option<f64>,
        by: f64,
    },
    /// These items of the field into a group of their own.
    Items(Vec<String>),
}

impl Book {
    /// The values of field `field`'s column in pivot table `index`'s
    /// source, record by record.
    pub fn pivot_field_values(&self, index: usize, field: usize) -> Vec<CellValue> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let Some((sheet, source)) = self.pivot_source(pivot) else {
            return Vec::new();
        };
        let Some(name) = pivot.fields.get(field).map(|f| f.name.as_str()) else {
            return Vec::new();
        };
        let Some(col) = self.pivot_column(sheet, source, name) else {
            return Vec::new();
        };
        (source.start.row + 1..=source.end.row)
            .filter_map(|row| self.get(sheet, CellRef::new(row, col)).cloned())
            .collect()
    }

    /// The date format field `field` of pivot table `index` shows its
    /// items in, as Excel does when the field is not grouped: its first
    /// number's, when that is a date's and the field holds only numbers.
    pub(super) fn pivot_field_date_format(
        &self,
        index: usize,
        field: usize,
    ) -> Option<crate::NumberFormat> {
        if self.pivot_field_kind(index, field) != FieldKind::Dates {
            return None;
        }
        let pivot = self.pivots.get(index)?;
        let (sheet, source) = self.pivot_source(pivot)?;
        let name = pivot.fields.get(field)?.name.as_str();
        let col = self.pivot_column(sheet, source, name)?;
        (source.start.row + 1..=source.end.row)
            .map(|row| CellRef::new(row, col))
            .find(|at| matches!(self.get(sheet, *at), Some(CellValue::Number(_))))
            .and_then(|at| self.format_at(sheet, at))
            .filter(|f| f.is_date())
            .cloned()
    }

    /// Whether field `field` of pivot table `index` holds dates (its first
    /// number is shown as one), numbers, or other values, which Excel's
    /// Group command groups by dates, in ranges or by hand.
    pub fn pivot_field_kind(&self, index: usize, field: usize) -> FieldKind {
        let Some(pivot) = self.pivots.get(index) else {
            return FieldKind::Items;
        };
        let Some((sheet, source)) = self.pivot_source(pivot) else {
            return FieldKind::Items;
        };
        let Some(name) = pivot.fields.get(field).map(|f| f.name.as_str()) else {
            return FieldKind::Items;
        };
        let Some(col) = self.pivot_column(sheet, source, name) else {
            return FieldKind::Items;
        };
        let mut kind = None;
        for row in source.start.row + 1..=source.end.row {
            let at = CellRef::new(row, col);
            match self.get(sheet, at) {
                None => {}
                Some(CellValue::Number(_)) => {
                    if kind.is_none() {
                        let date = self.format_at(sheet, at).is_some_and(|f| f.is_date());
                        kind = Some(if date {
                            FieldKind::Dates
                        } else {
                            FieldKind::Numbers
                        });
                    }
                }
                Some(_) => return FieldKind::Items,
            }
        }
        kind.unwrap_or(FieldKind::Items)
    }

    /// Groups field `field` of pivot table `index` as Excel's Group
    /// command does: dates into a new field for each unit ("Months
    /// (Date)"), put on the axis in the date's place, coarsest outermost;
    /// numbers in ranges in the field itself; items into a new field
    /// ("Product2") outside the field, the items picked named "Group1"
    /// (or the next number free) and the others each a group of its own.
    /// Says why not, changing nothing, when the field cannot be grouped
    /// so. The table is rearranged, to be refreshed.
    pub fn group_pivot_field(
        &mut self,
        index: usize,
        field: usize,
        grouping: &Grouping,
    ) -> Result<(), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        if let Grouping::Items(picked) = grouping {
            if pivot.fields.get(field).is_none() {
                return Err("There is no such field".to_owned());
            }
            let picks: Vec<(usize, String)> =
                picked.iter().map(|item| (field, item.clone())).collect();
            return self
                .group_pivot_items(index, &picks)
                .map_err(|_| "Select two or more items to group".to_owned());
        }
        let pivot = self.pivot_grouped(index, pivot, field, grouping)?;
        self.arrange_pivot(index, |p| *p = pivot);
        Ok(())
    }

    /// `pivot`, a layout of pivot table `index` (its own, or one not yet
    /// given to it), with field `field` grouped by dates or in ranges as
    /// [`Self::group_pivot_field`] groups it.
    pub fn pivot_grouped(
        &self,
        index: usize,
        pivot: &PivotTable,
        field: usize,
        grouping: &Grouping,
    ) -> Result<PivotTable, String> {
        let values = self.pivot_field_values(index, field);
        let target = pivot
            .fields
            .get(field)
            .ok_or_else(|| "There is no such field".to_owned())?;
        if !matches!(grouping, Grouping::Items(_)) && (target.formula.is_some() || !target.database)
        {
            return Err("Only a field of the data can be grouped".to_owned());
        }
        if !matches!(grouping, Grouping::Items(_)) && pivot.hand_parent(field).is_some() {
            return Err("Ungroup the field\u{2019}s items first".to_owned());
        }
        let numbers: Vec<f64> = values
            .iter()
            .filter_map(|v| match v {
                CellValue::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        let least = numbers.iter().copied().fold(f64::INFINITY, f64::min);
        let most = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let name = target.name.clone();
        let mut pivot = pivot.clone();
        // Grouped again by dates or in ranges: the grouping it has goes
        // first, as Excel's Grouping dialog replaces it.
        if !matches!(grouping, Grouping::Items(_))
            && let Some(grouped) = (0..pivot.fields.len()).rev().find(|f| {
                pivot.fields[*f].group.as_ref().is_some_and(|g| {
                    g.base == field
                        && matches!(g.by, GroupBy::Dates { .. } | GroupBy::Numbers { .. })
                })
            })
        {
            take_grouping(&mut pivot, grouped);
        }
        match grouping {
            Grouping::Numbers { start, end, by } => {
                if numbers.is_empty() || *by <= 0. {
                    return Err("Only numbers can be grouped in ranges".to_owned());
                }
                let by = GroupBy::Numbers {
                    start: start.unwrap_or(least),
                    end: end.unwrap_or(most),
                    interval: *by,
                    auto_start: start.is_none(),
                    auto_end: end.is_none(),
                };
                let f = &mut pivot.fields[field];
                f.cache_items = by.names();
                f.items.clone_from(&f.cache_items);
                f.hidden.clear();
                f.group = Some(FieldGroup { base: field, by });
            }
            Grouping::Dates {
                units,
                start,
                end,
                days,
            } => {
                if numbers.is_empty() || units.is_empty() {
                    return Err("Only dates can be grouped by days, months or years".to_owned());
                }
                let start_at = start.unwrap_or(least.floor());
                let end_at = end.unwrap_or(most.floor() + 1.);
                let mut made = Vec::new();
                for unit in units {
                    let by = GroupBy::Dates {
                        unit: *unit,
                        start: start_at,
                        end: end_at,
                        interval: if *unit == DateUnit::Days {
                            days.max(1.)
                        } else {
                            1.
                        },
                        auto_start: start.is_none(),
                        auto_end: end.is_none(),
                    };
                    let names = by.names();
                    made.push(pivot.fields.len());
                    pivot.fields.push(PivotField {
                        name: format!("{} ({name})", unit.label()),
                        items: names.clone(),
                        cache_items: names,
                        group: Some(FieldGroup { base: field, by }),
                        database: false,
                        ..PivotField::default()
                    });
                }
                // Coarsest outermost, where the date was.
                made.reverse();
                place_instead(&mut pivot.rows, field, &made);
                place_instead(&mut pivot.cols, field, &made);
            }
            Grouping::Items(_) => {
                return Err("Items are grouped in the table itself".to_owned());
            }
        }
        Ok(pivot)
    }

    /// Takes the grouping of field `field` away, as Excel's Ungroup does:
    /// fields grouping dates or items go, the field they grouped taking
    /// their place; numbers grouped in place are their own values again.
    pub fn ungroup_pivot_field(&mut self, index: usize, field: usize) -> Result<(), String> {
        let mut pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?
            .clone();
        if !take_grouping(&mut pivot, field) {
            return Err("The field is not grouped".to_owned());
        }
        self.arrange_pivot(index, |p| *p = pivot);
        Ok(())
    }

    /// The field Excel's Grouping dialog groups from a label of field
    /// `field` of pivot table `index`: the dates or numbers a field
    /// grouping them in ranges groups (a "Jan" of "Months (Date)" is
    /// Date's), else `field` itself.
    pub fn pivot_grouped_field(&self, index: usize, field: usize) -> usize {
        self.pivots
            .get(index)
            .and_then(|p| p.fields.get(field)?.group.as_ref())
            .filter(|g| matches!(g.by, GroupBy::Dates { .. } | GroupBy::Numbers { .. }))
            .map_or(field, |g| g.base)
    }

    /// How field `field` of pivot table `index` is grouped by dates or in
    /// ranges, as the Grouping dialog shows it to change: each unit its
    /// dates are grouped by, and the start and end typed (`None` where
    /// they are the data's own). `None` when it is not grouped so.
    pub fn pivot_field_grouping(&self, index: usize, field: usize) -> Option<Grouping> {
        let pivot = self.pivots.get(index)?;
        let by: Vec<&GroupBy> = pivot
            .fields
            .iter()
            .filter_map(|f| f.group.as_ref().filter(|g| g.base == field).map(|g| &g.by))
            .collect();
        let typed = |at: f64, auto: bool| (!auto).then_some(at);
        match by.first()? {
            GroupBy::Numbers {
                start,
                end,
                interval,
                auto_start,
                auto_end,
            } => Some(Grouping::Numbers {
                start: typed(*start, *auto_start),
                end: typed(*end, *auto_end),
                by: *interval,
            }),
            GroupBy::Dates {
                start,
                end,
                auto_start,
                auto_end,
                ..
            } => {
                let unit_of = |b: &&GroupBy| match b {
                    GroupBy::Dates { unit, interval, .. } => Some((*unit, *interval)),
                    _ => None,
                };
                let units: Vec<(DateUnit, f64)> = by.iter().filter_map(unit_of).collect();
                Some(Grouping::Dates {
                    units: DateUnit::ALL
                        .into_iter()
                        .filter(|u| units.iter().any(|(v, _)| v == u))
                        .collect(),
                    start: typed(*start, *auto_start),
                    end: typed(*end, *auto_end),
                    days: units
                        .iter()
                        .find(|(u, _)| *u == DateUnit::Days)
                        .map_or(1., |(_, days)| *days),
                })
            }
            GroupBy::Items(_) => None,
        }
    }
}

/// Takes the grouping of field `field` out of `pivot`: numbers grouped in
/// place are their own values again; every field grouping the same values
/// by dates or items goes, the field they grouped taking their place.
/// `false` when the field is not grouped.
fn take_grouping(pivot: &mut PivotTable, field: usize) -> bool {
    let Some(group) = pivot.fields.get(field).and_then(|f| f.group.clone()) else {
        return false;
    };
    if group.base == field {
        let f = &mut pivot.fields[field];
        f.group = None;
        f.cache_items.clear();
        f.items.clear();
        f.hidden.clear();
        return true;
    }
    // Every field grouping the same values goes.
    let gone: Vec<usize> = (0..pivot.fields.len())
        .filter(|f| {
            *f != group.base
                && pivot.fields[*f]
                    .group
                    .as_ref()
                    .is_some_and(|g| g.base == group.base)
        })
        .collect();
    remove_group_fields(pivot, &gone, group.base);
    true
}

/// Takes the fields `gone`, which group the values of field `base`, out
/// of `pivot`: off the rows, columns, filters and values, `base` taking
/// their place on an axis it is not on, and the later fields moving
/// down into their places.
pub(super) fn remove_group_fields(pivot: &mut PivotTable, gone: &[usize], base: usize) {
    for axis in [&mut pivot.rows, &mut pivot.cols] {
        if let Some(p) = axis.iter().position(|f| gone.contains(f)) {
            axis.retain(|f| !gone.contains(f));
            if !axis.contains(&base) {
                axis.insert(p.min(axis.len()), base);
            }
        }
    }
    pivot.filters.retain(|(f, _)| !gone.contains(f));
    pivot.data.retain(|d| !gone.contains(&d.field));
    // Later fields move down into the places of those gone.
    let moved = |f: usize| f - gone.iter().filter(|g| **g < f).count();
    for f in pivot.rows.iter_mut().chain(pivot.cols.iter_mut()) {
        *f = moved(*f);
    }
    for (f, _) in &mut pivot.filters {
        *f = moved(*f);
    }
    for d in &mut pivot.data {
        d.field = moved(d.field);
        if gone.contains(&d.base_field) {
            d.base_field = base;
        }
        d.base_field = moved(d.base_field);
    }
    for f in &mut pivot.fields {
        if let Some(g) = &mut f.group {
            g.base = moved(g.base);
        }
    }
    let mut i = 0;
    pivot.fields.retain(|_| {
        i += 1;
        !gone.contains(&(i - 1))
    });
}

/// `axis` with `made` in the place of `field`, if it is there.
fn place_instead(axis: &mut Vec<usize>, field: usize, made: &[usize]) {
    if let Some(at) = axis.iter().position(|f| *f == field) {
        axis.splice(at..=at, made.iter().copied());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i64, m: i64, d: i64) -> CellValue {
        CellValue::Number(date_serial(y, m, d))
    }

    #[test]
    fn numbers_fall_in_ranges_named_as_excel_names_them() {
        let by = GroupBy::Numbers {
            start: 1.,
            end: 12.,
            interval: 4.,
            auto_start: false,
            auto_end: false,
        };
        // Excel's groupItems for Units grouped 1 to 12 by 4.
        assert_eq!(by.names(), ["<1", "1-4", "5-8", "9-12", ">13"]);
        let at = |n: f64| by.index(Some(&CellValue::Number(n)), &[]);
        assert_eq!(
            [at(0.5), at(1.), at(4.), at(5.), at(12.), at(13.)],
            [Some(0), Some(1), Some(1), Some(2), Some(3), Some(4)]
        );
        assert_eq!(by.index(Some(&CellValue::Text("x".into())), &[]), None);
        // Excel's for an end where a range would start.
        let names = |start, end, interval| {
            GroupBy::Numbers {
                start,
                end,
                interval,
                auto_start: true,
                auto_end: true,
            }
            .names()
        };
        assert_eq!(names(2., 12., 5.), ["<2", "2-6", "7-12", ">12"]);
        assert_eq!(names(2., 12., 11.), ["<2", "2-12", ">13"]);
        assert_eq!(names(2., 12., 10.), ["<2", "2-12", ">12"]);
        assert_eq!(names(2., 4., 1.), ["<2", "2-2", "3-4", ">4"]);
        assert_eq!(
            names(2., 12., 2.5),
            ["<2", "2-4.5", "4.5-7", "7-9.5", "9.5-12", ">12"]
        );
    }

    #[test]
    fn dates_go_by_month_quarter_year_and_runs_of_days() {
        let (start, end) = (date_serial(2024, 1, 15), date_serial(2025, 11, 12));
        let dates = |unit, interval| GroupBy::Dates {
            unit,
            start,
            end,
            interval,
            auto_start: true,
            auto_end: true,
        };
        let months = dates(DateUnit::Months, 1.);
        assert_eq!(months.names().len(), 14);
        assert_eq!(months.names()[0], "<1/15/2024");
        assert_eq!(months.names()[13], ">11/12/2025");
        assert_eq!(months.index(Some(&date(2025, 3, 14)), &[]), Some(3));
        let years = dates(DateUnit::Years, 1.);
        assert_eq!(years.names(), ["<1/15/2024", "2024", "2025", ">11/12/2025"]);
        assert_eq!(years.index(Some(&date(2025, 3, 14)), &[]), Some(2));
        let quarters = dates(DateUnit::Quarters, 1.);
        assert_eq!(quarters.index(Some(&date(2024, 8, 19)), &[]), Some(3));
        // Sixty days at a time, the last run cut short at the end, as in
        // Excel's pivot-group-days.xlsx.
        let days = dates(DateUnit::Days, 60.);
        let names = days.names();
        assert_eq!(names[1], "1/15/2024 - 3/14/2024");
        assert_eq!(names[12], "11/5/2025 - 11/12/2025");
        assert_eq!(names.len(), 14);
        assert_eq!(days.index(Some(&date(2024, 4, 3)), &[]), Some(2));
        let each_day = dates(DateUnit::Days, 1.);
        assert_eq!(each_day.names().len(), 368);
        assert_eq!(each_day.index(Some(&date(2025, 3, 1)), &[]), Some(61));
        assert_eq!(each_day.names()[61], "1-Mar");
    }

    #[test]
    fn items_go_in_the_group_they_were_put_in() {
        let by = GroupBy::Items(vec![1, 1, 0]);
        let items = ["Apples".to_owned(), "Pears".to_owned(), "Figs".to_owned()];
        let at = |t: &str| by.index(Some(&CellValue::Text(t.into())), &items);
        assert_eq!(
            [at("Apples"), at("Figs"), at("Kiwis")],
            [Some(1), Some(0), None]
        );
    }
}
