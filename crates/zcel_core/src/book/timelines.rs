//! Timelines: a bar of years, quarters, months or days that filters the
//! PivotTables it is connected to by a field of dates. A timeline is a
//! drawing (`DrawingKind::Timeline`); what it filters is in its cache,
//! which several timelines may share, as in a file.
//!
//! A timeline holds no filter of its own: it shows and sets the date
//! filter its field has in every connected table, whichever area of the
//! table the field is in or none. The filter goes by the dates themselves,
//! so a field grouped by months can be cut in the middle of one. Only a
//! timeline connected to no table keeps what was chosen in it. The rules
//! here are Excel 365's, recorded by `tools/oracle/windows/make-slicers.ps1`.
//!
//! Dates here are days as 1900 serials whatever the book's date system,
//! but for those in a [`PivotLabelTest`], which are the book's.

use std::collections::HashSet;
use std::sync::Arc;

use super::drawings::{Drawing, DrawingId, DrawingKind};
use super::filter::DynamicKind;
use super::pivot_filters::{PivotCompare, PivotLabelTest};
use super::pivot_groups::FieldKind;
use super::pivots::PivotTable;
use super::{Anchor, Book, SheetId};
use crate::CellValue;
use crate::format::{DateTime, date_serial, serial_to_datetime};

/// The size of a new timeline in EMU.
pub const TIMELINE_SIZE: (i64, i64) = (3_336_425, 1_371_600);
/// The last day there is, December 31, 9999.
const LAST_DAY: f64 = 2_958_465.;

/// The last day a timeline's bounds can end on, 31 December 9998: Excel
/// does not open a file with a later one.
const LAST_END: f64 = 2_958_100.;
/// The style timelines have that name none.
pub const DEFAULT_TIMELINE_STYLE: &str = "TimeSlicerStyleLight1";

/// What the blocks of a timeline stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum TimelineLevel {
    Years,
    Quarters,
    #[default]
    Months,
    Days,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The date a day is, those outside the years dates have taken in.
fn date(day: f64) -> DateTime {
    serial_to_datetime(day.floor().clamp(1., LAST_DAY)).unwrap_or_default()
}

fn month_name(d: &DateTime) -> &'static str {
    MONTHS[(d.month.clamp(1, 12) - 1) as usize]
}

fn quarter(d: &DateTime) -> u32 {
    (d.month.max(1) - 1) / 3 + 1
}

impl TimelineLevel {
    pub const ALL: [Self; 4] = [Self::Years, Self::Quarters, Self::Months, Self::Days];

    /// The number a file has it by.
    pub fn number(self) -> u32 {
        self as u32
    }

    pub fn from_number(n: u32) -> Option<Self> {
        Self::ALL.get(n as usize).copied()
    }

    /// Its name in the timeline's menu.
    pub fn name(self) -> &'static str {
        match self {
            Self::Years => "YEARS",
            Self::Quarters => "QUARTERS",
            Self::Months => "MONTHS",
            Self::Days => "DAYS",
        }
    }

    /// The first day of the period `day` is in.
    pub fn start(self, day: f64) -> f64 {
        let d = date(day);
        match self {
            Self::Years => date_serial(d.year, 1, 1),
            Self::Quarters => date_serial(d.year, i64::from(quarter(&d)) * 3 - 2, 1),
            Self::Months => date_serial(d.year, i64::from(d.month), 1),
            Self::Days => day.floor(),
        }
    }

    /// The first day of the period after the one `day` is in.
    pub fn next(self, day: f64) -> f64 {
        let d = date(day);
        match self {
            Self::Years => date_serial(d.year + 1, 1, 1),
            Self::Quarters => date_serial(d.year, i64::from(quarter(&d)) * 3 + 1, 1),
            Self::Months => date_serial(d.year, i64::from(d.month) + 1, 1),
            Self::Days => day.floor() + 1.,
        }
    }

    /// The coarsest level both ends of the days `from..=to` are whole in.
    pub fn of_range(from: f64, to: f64) -> Self {
        let whole = |l: &Self| l.start(from) == from && l.next(to) == to + 1.;
        Self::ALL.into_iter().find(whole).unwrap_or(Self::Days)
    }

    /// What the block of the period `day` is in says over it.
    pub fn label(self, day: f64) -> String {
        let d = date(day);
        match self {
            Self::Years => d.year.to_string(),
            Self::Quarters => format!("Q{}", quarter(&d)),
            Self::Months => month_name(&d).to_uppercase(),
            Self::Days => d.day.to_string(),
        }
    }

    /// The periods the upper line of labels names, and what it calls the
    /// one `day` is in; none over years.
    pub fn upper_label(self, day: f64) -> Option<(f64, String)> {
        let d = date(day);
        match self {
            Self::Years => None,
            Self::Quarters | Self::Months => Some((Self::Years.start(day), d.year.to_string())),
            Self::Days => Some((
                Self::Months.start(day),
                format!("{} {}", month_name(&d).to_uppercase(), d.year),
            )),
        }
    }
}

/// How a timeline is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// Its name, which no other slicer or timeline of the book has; its
    /// drawing's too.
    pub name: String,
    /// The name of its cache ([`TimelineCache::name`]).
    pub cache: String,
    pub caption: String,
    /// The caption, with the Clear Filter button, is shown.
    pub show_header: bool,
    /// What is chosen is written under the header.
    pub show_label: bool,
    /// The level is shown, to be changed.
    pub show_level: bool,
    pub show_bar: bool,
    pub level: TimelineLevel,
    /// The day at the left edge; the last days are in view without one.
    pub scroll: Option<f64>,
    /// A timeline style by name; the book's default without one.
    pub style: Option<String>,
    /// The name the file has it under, which a save finds it by.
    pub file_name: Option<String>,
}

impl Timeline {
    /// A timeline of `cache` as Excel makes a new one.
    pub fn new(name: &str, cache: &str, caption: &str) -> Self {
        Self {
            name: name.to_owned(),
            cache: cache.to_owned(),
            caption: caption.to_owned(),
            show_header: true,
            show_label: true,
            show_level: true,
            show_bar: true,
            level: TimelineLevel::Months,
            scroll: None,
            style: None,
            file_name: None,
        }
    }
}

/// What the timelines of one PivotTable field share. The tables connected
/// to it name it among their [`PivotTable::timelines`].
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineCache {
    /// The name files know it by (`NativeTimeline_When`).
    pub name: String,
    /// The field's name; empty for a cache zcel cannot read (of a data
    /// model), which is kept for the file.
    pub field: String,
    /// What is chosen, for a timeline connected to no table.
    pub kept: Option<PivotLabelTest>,
    /// The first day of the first year and the first day after the last
    /// year of the data as last known.
    pub bounds: Option<(f64, f64)>,
    /// The part of the file it was read from.
    pub part: Option<String>,
    /// The file has it with no timeline of it, and it is kept so.
    pub bare: bool,
}

impl TimelineCache {
    pub fn new(name: &str, field: &str) -> Self {
        Self {
            name: name.to_owned(),
            field: field.to_owned(),
            kept: None,
            bounds: None,
            part: None,
            bare: false,
        }
    }

    fn place(&self, pivot: &PivotTable) -> Option<usize> {
        let mut fields = pivot.fields.iter();
        fields.position(|f| f.name.eq_ignore_ascii_case(&self.field))
    }
}

/// What a timeline's filter lets through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimelineChoice {
    /// Every date: there is no filter.
    All,
    /// The days from the first to the second, both whole.
    Days(f64, f64),
    /// Dates that are not one run of days: before or after a day, a
    /// quarter of any year.
    Other,
}

/// What a copied or cut timeline was of: its cache, with what was chosen
/// then, and the PivotTables it filtered, by sheet and name.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineTies {
    cache: TimelineCache,
    pivots: Vec<(SheetId, String)>,
}

/// What a timeline shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineShown {
    /// The first day there is and the first after the last.
    pub bounds: (f64, f64),
    pub choice: TimelineChoice,
    /// The choice in words.
    pub label: String,
}

/// The days of a period relative to `today`, if it is one run of them.
fn period_days(kind: DynamicKind, today: f64) -> Option<(f64, f64)> {
    use DynamicKind as D;
    let today = today.floor();
    let week = today - (today - 1.).rem_euclid(7.);
    let whole = |level: TimelineLevel, on: f64| (level.start(on), level.next(on) - 1.);
    let around = |level: TimelineLevel, by: i32| {
        whole(
            level,
            match by {
                -1 => level.start(today) - 1.,
                1 => level.next(today),
                _ => today,
            },
        )
    };
    let (quarters, months, years) = (
        TimelineLevel::Quarters,
        TimelineLevel::Months,
        TimelineLevel::Years,
    );
    Some(match kind {
        D::Today => (today, today),
        D::Tomorrow => (today + 1., today + 1.),
        D::Yesterday => (today - 1., today - 1.),
        D::ThisWeek => (week, week + 6.),
        D::NextWeek => (week + 7., week + 13.),
        D::LastWeek => (week - 7., week - 1.),
        D::ThisMonth => around(months, 0),
        D::NextMonth => around(months, 1),
        D::LastMonth => around(months, -1),
        D::ThisQuarter => around(quarters, 0),
        D::NextQuarter => around(quarters, 1),
        D::LastQuarter => around(quarters, -1),
        D::ThisYear => around(years, 0),
        D::NextYear => around(years, 1),
        D::LastYear => around(years, -1),
        D::YearToDate => (years.start(today), today),
        D::Quarter(_) | D::Month(_) | D::AboveAverage | D::BelowAverage => return None,
    })
}

/// `Mar 1, 2024`.
fn day_label(day: f64) -> String {
    let d = date(day);
    format!("{} {}, {}", month_name(&d), d.day, d.year)
}

/// The days `from..=to` as a timeline says them: `Feb - Jun 2024`.
pub fn timeline_days_label(from: f64, to: f64) -> String {
    days_label(from, to, TimelineLevel::of_range(from, to))
}

/// The days `from..=to` as a timeline says them, in the periods of
/// `level`.
fn days_label(from: f64, to: f64, level: TimelineLevel) -> String {
    let (a, b) = (date(from), date(to));
    let one_year = a.year == b.year;
    // The name of a period within its year.
    let part = |d: &DateTime| match level {
        TimelineLevel::Quarters => format!("Q{}", quarter(d)),
        TimelineLevel::Months => month_name(d).to_owned(),
        _ => format!("{} {}", month_name(d), d.day),
    };
    match level {
        TimelineLevel::Years if one_year => a.year.to_string(),
        TimelineLevel::Years => format!("{} - {}", a.year, b.year),
        TimelineLevel::Days if from == to => day_label(from),
        TimelineLevel::Days if one_year && a.month == b.month => {
            format!("{} - {} {}", part(&a), b.day, a.year)
        }
        TimelineLevel::Days if one_year => format!("{} - {}, {}", part(&a), part(&b), a.year),
        TimelineLevel::Days => format!("{} - {}", day_label(from), day_label(to)),
        _ if one_year && part(&a) == part(&b) => format!("{} {}", part(&a), a.year),
        _ if one_year => format!("{} - {} {}", part(&a), part(&b), a.year),
        _ => format!("{} {} - {} {}", part(&a), a.year, part(&b), b.year),
    }
}

/// Filters field `field` by `test`, or takes its date filter off: a report
/// filter set to an item lets the others through again.
fn set_test(pivot: &mut PivotTable, field: usize, test: Option<PivotLabelTest>) {
    if pivot.fields[field].label_filter.as_ref().map(|f| &f.test) == test.as_ref() {
        return;
    }
    if test.is_some()
        && let Some((_, item)) = pivot.filters.iter_mut().find(|(at, _)| *at == field)
    {
        *item = None;
    }
    pivot.filter_labels(field, test);
}

impl Book {
    /// The caches of the book's timelines.
    pub fn timeline_caches(&self) -> &[TimelineCache] {
        &self.timeline_caches
    }

    /// Sets the timeline caches a file has.
    pub fn set_timeline_caches(&mut self, caches: Vec<TimelineCache>) {
        self.timeline_caches = caches;
    }

    pub fn timeline_cache(&self, name: &str) -> Option<&TimelineCache> {
        self.timeline_caches.iter().find(|c| c.name == name)
    }

    fn change_timeline_cache(&mut self, name: &str, change: impl FnOnce(&mut TimelineCache)) {
        if let Some(cache) = self.timeline_caches.iter_mut().find(|c| c.name == name) {
            change(cache);
        }
    }

    /// Every timeline of the book: its sheet, its drawing and itself.
    pub fn timelines(&self) -> impl Iterator<Item = (SheetId, DrawingId, &Arc<Timeline>)> {
        self.sheets.iter().flat_map(|s| {
            s.grid.drawings.iter().filter_map(|d| match &d.kind {
                DrawingKind::Timeline(timeline) => Some((s.id, d.id, timeline)),
                _ => None,
            })
        })
    }

    pub fn timeline(&self, sheet: SheetId, id: DrawingId) -> Option<&Arc<Timeline>> {
        match &self.drawing(sheet, id)?.kind {
            DrawingKind::Timeline(timeline) => Some(timeline),
            _ => None,
        }
    }

    /// Changes how a timeline is shown. Its drawing follows its name.
    pub fn change_timeline(
        &mut self,
        sheet: SheetId,
        id: DrawingId,
        change: impl FnOnce(&mut Timeline),
    ) -> bool {
        let Some(drawing) = self.drawing_mut(sheet, id) else {
            return false;
        };
        let DrawingKind::Timeline(timeline) = &mut drawing.kind else {
            return false;
        };
        change(Arc::make_mut(timeline));
        let name = timeline.name.clone();
        drawing.name = name;
        true
    }

    /// The fields of PivotTable `index` a timeline can be of: the columns
    /// that hold dates and nothing else.
    pub fn timeline_fields(&self, index: usize) -> Vec<usize> {
        let fields = self.pivots.get(index).map_or(0, |p| p.fields.len());
        (0..fields)
            .filter(|f| {
                self.pivots[index].fields[*f].formula.is_none() && self.takes_timeline(index, *f)
            })
            .collect()
    }

    /// Whether the values of field `field` of PivotTable `index` are what a
    /// timeline can be of: dates alone, and none after the year 9997, of
    /// which Excel makes none.
    fn takes_timeline(&self, index: usize, field: usize) -> bool {
        self.pivot_field_kind(index, field) == FieldKind::Dates
            && self
                .field_days(index, field)
                .is_none_or(|(_, last)| TimelineLevel::Years.next(last) <= LAST_END)
    }

    /// The first and the last date of field `field` of PivotTable `index`.
    fn field_days(&self, index: usize, field: usize) -> Option<(f64, f64)> {
        let system = self.date_system();
        let days = self.pivot_field_cells(index, field).into_iter();
        let days = days.filter_map(|c| match c {
            Some(CellValue::Number(n)) => Some(system.to_1900(*n)),
            _ => None,
        });
        days.fold(None, |met: Option<(f64, f64)>, day| {
            let (low, high) = met.unwrap_or((day, day));
            Some((low.min(day), high.max(day)))
        })
    }

    /// Makes a timeline of field `field` of PivotTable `index` and puts it
    /// on `sheet`, scrolled to the last dates. `None` for a field that does
    /// not hold dates.
    pub fn add_timeline(
        &mut self,
        sheet: SheetId,
        anchor: Anchor,
        index: usize,
        field: usize,
    ) -> Option<DrawingId> {
        self.grid(sheet)?;
        if !self.timeline_fields(index).contains(&field) {
            return None;
        }
        let field = self.pivots[index].fields[field].name.clone();
        let of_field = |cache: &&String| {
            self.timeline_cache(cache)
                .is_some_and(|c| c.field.eq_ignore_ascii_case(&field))
        };
        // Excel gives a field's second timeline the cache of its first.
        let had = self.pivots[index].timelines.iter().find(of_field);
        let cache = match had {
            Some(cache) => cache.clone(),
            None => {
                let name = self.fresh_cache_name("NativeTimeline_", &field);
                self.timeline_caches.push(TimelineCache::new(&name, &field));
                self.connect_timeline(&name, index, true);
                name
            }
        };
        let name = self.fresh_slicer_name(&field);
        let timeline = Timeline::new(&name, &cache, &field);
        self.push_drawing(
            sheet,
            name,
            anchor,
            DrawingKind::Timeline(Arc::new(timeline)),
        )
    }

    /// Takes a timeline off its sheet, and its cache with the last timeline
    /// of it. A PivotTable stays filtered where the field is on its rows or
    /// columns and shows every date where it is not, as in Excel. Returns
    /// the PivotTables to work out again.
    pub fn remove_timeline(&mut self, sheet: SheetId, id: DrawingId) -> Vec<usize> {
        let Some(cache) = self.timeline(sheet, id).map(|t| t.cache.clone()) else {
            return Vec::new();
        };
        self.remove_drawing(sheet, id);
        if self.timelines().any(|(_, _, t)| t.cache == cache) {
            return Vec::new();
        }
        let connected = self.timeline_pivots(&cache);
        for index in &connected {
            self.connect_timeline(&cache, *index, false);
        }
        self.timeline_caches.retain(|c| c.name != cache);
        connected
    }

    /// What a copy of a timeline of cache `cache` takes along.
    pub fn timeline_ties(&self, cache: &str) -> Option<TimelineTies> {
        let of = self.timeline_cache(cache)?;
        let mut held = of.clone();
        (held.kept, held.bounds) = (self.timeline_test(of), self.timeline_bounds(of));
        Some(TimelineTies {
            cache: held,
            pivots: self.places_of(&self.timeline_pivots(cache)),
        })
    }

    /// Whether the cache a copied timeline was of is still there.
    fn has_timeline_cache_of(&self, ties: &TimelineTies) -> bool {
        self.timeline_cache(&ties.cache.name).is_some_and(|c| {
            let now = self.timeline_pivots(&c.name);
            c.field.eq_ignore_ascii_case(&ties.cache.field)
                && self.same_data(&now, &self.pivots_at(&ties.pivots))
        })
    }

    /// The PivotTables pasting a timeline of `ties` connects again: those it
    /// had, when it was cut and no other timeline of its cache is left.
    pub fn tied_pivots(&self, ties: &TimelineTies) -> Vec<usize> {
        match self.has_timeline_cache_of(ties) {
            true => Vec::new(),
            false => self.pivots_at(&ties.pivots),
        }
    }

    /// Puts a copied or cut timeline of this book on `sheet`. As in Excel a
    /// copy is one more timeline of the same cache, and one that was cut
    /// filters its PivotTables as before. Returns those to work out again.
    pub fn paste_timeline(
        &mut self,
        sheet: SheetId,
        mut drawing: Drawing,
        ties: &TimelineTies,
    ) -> Option<(DrawingId, Vec<usize>)> {
        self.grid(sheet)?;
        let DrawingKind::Timeline(timeline) = &mut drawing.kind else {
            return None;
        };
        let timeline = Arc::make_mut(timeline);
        timeline.name = self.fresh_copy_name(&timeline.name);
        timeline.file_name = None;
        let name = timeline.name.clone();
        let again = self.tied_pivots(ties);
        if !self.has_timeline_cache_of(ties) {
            let mut cache = ties.cache.clone();
            let had = self.timeline_caches.iter().find(|c| {
                let shared = |i: &usize| self.pivots[*i].timelines.contains(&c.name);
                c.field == cache.field && !again.is_empty() && again.iter().all(shared)
            });
            if let Some(had) = had {
                timeline.cache.clone_from(&had.name);
            } else {
                if self.is_cache_name_taken(&cache.name) {
                    (cache.name, cache.part) =
                        (self.fresh_cache_name("NativeTimeline_", &cache.field), None);
                }
                cache.bare = false;
                timeline.cache.clone_from(&cache.name);
                let name = cache.name.clone();
                self.timeline_caches.push(cache);
                for index in &again {
                    self.connect_timeline(&name, *index, true);
                }
            }
        }
        // Its element in the file names the one it is a copy of.
        (drawing.source, drawing.carried, drawing.moved_from) = (None, None, None);
        let id = self.paste_drawing(sheet, drawing)?;
        self.drawing_mut(sheet, id)?.name = name;
        Some((id, again))
    }

    /// The PivotTables connected to timeline cache `cache`.
    pub fn timeline_pivots(&self, cache: &str) -> Vec<usize> {
        let connected = |p: &PivotTable| p.timelines.iter().any(|c| c == cache);
        (0..self.pivots.len())
            .filter(|i| connected(&self.pivots[*i]) && self.contains_sheet(self.pivots[*i].sheet))
            .collect()
    }

    /// The PivotTables timeline cache `cache` can be connected to (Report
    /// Connections): those reading the cache of data its own read, and with
    /// no table left any with the field.
    pub fn timeline_connections(&self, cache: &str) -> Vec<usize> {
        let Some(timeline) = self.timeline_cache(cache) else {
            return Vec::new();
        };
        let ours = self.timeline_pivots(cache);
        let like = |i: &usize| {
            let p = &self.pivots[*i];
            ours.is_empty() || ours.iter().any(|o| self.pivots[*o].can_share_cache(p))
        };
        (0..self.pivots.len())
            .filter(|i| {
                let p = &self.pivots[*i];
                ours.contains(i)
                    || (self.contains_sheet(p.sheet)
                        && timeline
                            .place(p)
                            .is_some_and(|f| self.takes_timeline(*i, f))
                        && like(i))
            })
            .collect()
    }

    /// Connects PivotTable `index` to a timeline cache or takes it off. A
    /// table connected to a timeline takes what is chosen in it.
    pub fn connect_timeline(&mut self, cache: &str, index: usize, on: bool) {
        let Some(timeline) = self.timeline_cache(cache).cloned() else {
            return;
        };
        let others = self.timeline_pivots(cache);
        if others.contains(&index) == on || index >= self.pivots.len() {
            return;
        }
        let Some(at) = timeline.place(&self.pivots[index]) else {
            return;
        };
        if !on {
            self.keep_choice_of_timelines(&[index]);
            self.arrange_pivot(index, |p| p.timelines.retain(|c| c != cache));
            return;
        }
        let own = |p: &PivotTable| {
            let field = p.fields.get(timeline.place(p)?)?;
            Some(field.label_filter.as_ref()?.test.clone())
        };
        let test = match others.is_empty() {
            false => self.timeline_test(&timeline),
            true if timeline.kept.is_some() => timeline.kept.clone(),
            true => own(&self.pivots[index]),
        };
        self.change_timeline_cache(cache, |c| c.kept = None);
        let known = self.pivot_field_first_items(index, at);
        self.arrange_pivot(index, |p| {
            p.timelines.push(cache.to_owned());
            // The file lists the items of a timeline's field.
            if p.fields[at].items.is_empty() {
                p.fields[at].items = known;
            }
            set_test(p, at, test);
        });
    }

    /// Notes what the timelines connected to these PivotTables and no
    /// others show, which they go on showing when the tables go.
    pub(super) fn keep_choice_of_timelines(&mut self, going: &[usize]) {
        let caches: HashSet<String> = going
            .iter()
            .filter_map(|i| self.pivots.get(*i))
            .flat_map(|p| p.timelines.iter().cloned())
            .collect();
        for name in caches {
            if self
                .timeline_pivots(&name)
                .iter()
                .all(|i| going.contains(i))
                && let Some(cache) = self.timeline_cache(&name)
            {
                let (test, bounds) = (self.timeline_test(cache), self.timeline_bounds(cache));
                self.change_timeline_cache(&name, |c| (c.kept, c.bounds) = (test, bounds));
            }
        }
    }

    /// The date filter timeline cache `cache` shows: that of the first
    /// connected table with one.
    pub fn timeline_test(&self, cache: &TimelineCache) -> Option<PivotLabelTest> {
        let connected = self.timeline_pivots(&cache.name);
        if connected.is_empty() {
            return cache.kept.clone();
        }
        connected.into_iter().find_map(|i| {
            let pivot = &self.pivots[i];
            let filter = pivot.fields[cache.place(pivot)?].label_filter.as_ref()?;
            Some(filter.test.clone())
        })
    }

    /// The whole years the data of a timeline's tables is in: the first day
    /// and the first after the last.
    pub fn timeline_bounds(&self, cache: &TimelineCache) -> Option<(f64, f64)> {
        let index = self.timeline_pivots(&cache.name).into_iter().next();
        let found = index.and_then(|index| {
            let field = cache.place(&self.pivots[index])?;
            self.field_days(index, field)
        });
        match found {
            Some((low, high)) => {
                let years = TimelineLevel::Years;
                Some((years.start(low), years.next(high).min(LAST_END)))
            }
            // A file can say anything.
            None => {
                let (start, end) = cache.bounds?;
                let (start, end) = (start.clamp(0., LAST_END), end.clamp(0., LAST_END));
                (start < end).then_some((start, end))
            }
        }
    }

    /// What the timelines of cache `cache` show.
    pub fn timeline_shown(&self, cache: &str) -> Option<TimelineShown> {
        let cache = self.timeline_cache(cache)?;
        let bounds = self.timeline_bounds(cache).unwrap_or_else(|| {
            let today = date_serial(2000, 1, 1);
            (today, TimelineLevel::Years.next(today))
        });
        let system = self.date_system();
        let (choice, label) = match self.timeline_test(cache) {
            None | Some(PivotLabelTest::Text { .. }) => {
                (TimelineChoice::All, "All Periods".to_owned())
            }
            Some(PivotLabelTest::Date {
                compare,
                value,
                high,
            }) => {
                let (from, to) = (system.to_1900(value), system.to_1900(high));
                let day = day_label(from);
                match compare {
                    PivotCompare::Between => (
                        TimelineChoice::Days(from, to),
                        timeline_days_label(from, to),
                    ),
                    PivotCompare::Equal => (TimelineChoice::Days(from, from), day),
                    PivotCompare::NotEqual => (TimelineChoice::Other, format!("Not {day}")),
                    PivotCompare::Less => (TimelineChoice::Other, format!("Before {day}")),
                    PivotCompare::LessOrEqual => {
                        (TimelineChoice::Other, format!("Before or on {day}"))
                    }
                    PivotCompare::Greater => (TimelineChoice::Other, format!("After {day}")),
                    PivotCompare::GreaterOrEqual => {
                        (TimelineChoice::Other, format!("After or on {day}"))
                    }
                    _ => (
                        TimelineChoice::Other,
                        format!("Not between {day} - {}", day_label(to)),
                    ),
                }
            }
            Some(PivotLabelTest::Period(kind)) => match (period_days(kind, self.today()), kind) {
                (Some((from, to)), _) => (
                    TimelineChoice::Days(from, to),
                    days_label(from, to, TimelineLevel::Days),
                ),
                (None, DynamicKind::Quarter(q)) => {
                    (TimelineChoice::Other, format!("All dates in Q{q}"))
                }
                (None, DynamicKind::Month(m)) => {
                    let day = date(date_serial(2000, i64::from(m), 1));
                    let name = month_name(&day);
                    (TimelineChoice::Other, format!("All dates in {name}"))
                }
                (None, _) => (TimelineChoice::All, "All Periods".to_owned()),
            },
        };
        Some(TimelineShown {
            bounds,
            choice,
            label,
        })
    }

    /// Lets through the days `days` alone, both ends whole, or every date,
    /// in the tables of timeline cache `cache`. Returns the PivotTables
    /// whose filter changed, for the caller to work out again.
    pub fn filter_by_timeline(&mut self, cache: &str, days: Option<(f64, f64)>) -> Vec<usize> {
        let Some(timeline) = self.timeline_cache(cache).cloned() else {
            return Vec::new();
        };
        let system = self.date_system();
        let test = days.map(|(a, b)| {
            let (from, to) = (a.min(b).floor(), a.max(b).floor());
            PivotLabelTest::Date {
                compare: match from == to {
                    true => PivotCompare::Equal,
                    false => PivotCompare::Between,
                },
                value: system.from_1900(from),
                high: system.from_1900(to),
            }
        });
        let connected = self.timeline_pivots(cache);
        if connected.is_empty() {
            self.change_timeline_cache(cache, |c| c.kept = test);
            return Vec::new();
        }
        let mut changed = Vec::new();
        for index in connected {
            let Some(field) = timeline.place(&self.pivots[index]) else {
                continue;
            };
            let before = self.pivots[index].clone();
            self.arrange_pivot(index, |p| set_test(p, field, test.clone()));
            if self.pivots[index] != before {
                changed.push(index);
            }
        }
        changed
    }

    /// Carries a change of the date filter of a timeline's field in
    /// PivotTable `index`, which was `before`, to the other tables of the
    /// timeline. Returns those, for the caller to work out again.
    pub fn follow_timelines(&mut self, index: usize, before: &PivotTable) -> Vec<usize> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let mut news: Vec<(TimelineCache, Option<PivotLabelTest>)> = Vec::new();
        for name in &pivot.timelines {
            let Some(cache) = self.timeline_cache(name) else {
                continue;
            };
            let test = |p: &PivotTable| {
                let filter = p.fields[cache.place(p)?].label_filter.as_ref()?;
                Some(filter.test.clone())
            };
            let page = |p: &PivotTable| {
                let at = cache.place(p)?;
                p.filters.iter().find(|(f, _)| *f == at)?.1.clone()
            };
            // Choosing one item in the field's report filter takes the
            // dates chosen in the timeline away.
            let paged = page(pivot).is_some() && page(pivot) != page(before);
            let now = if paged { None } else { test(pivot) };
            if now != test(before) {
                news.push((cache.clone(), now));
            }
        }
        let mut changed = Vec::new();
        for (cache, test) in news {
            for at in self.timeline_pivots(&cache.name) {
                let Some(field) = cache.place(&self.pivots[at]) else {
                    continue;
                };
                let was = self.pivots[at].clone();
                self.arrange_pivot(at, |p| match (at == index, &test) {
                    // The item chosen stays.
                    (true, None) => p.fields[field].label_filter = None,
                    (true, Some(_)) => {}
                    (false, _) => set_test(p, field, test.clone()),
                });
                if at != index && self.pivots[at] != was {
                    changed.push(at);
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    /// Takes away the timelines of PivotTable `index`, just refreshed,
    /// whose field no longer holds dates alone, with their filters, as
    /// Excel does, or has one after the year 9997, where Excel refuses to
    /// refresh the table. Returns the PivotTables to work out again.
    pub fn drop_timelines_without_dates(&mut self, index: usize) -> Vec<usize> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let gone: Vec<TimelineCache> = pivot
            .timelines
            .iter()
            .filter_map(|name| self.timeline_cache(name))
            .filter(|c| {
                self.pivot_source(pivot).is_some()
                    && c.place(pivot)
                        .is_some_and(|f| !self.takes_timeline(index, f))
            })
            .cloned()
            .collect();
        let mut changed = Vec::new();
        for cache in gone {
            changed.extend(self.filter_by_timeline(&cache.name, None));
            let of_it: Vec<(SheetId, DrawingId)> = self
                .timelines()
                .filter(|(_, _, t)| t.cache == cache.name)
                .map(|(sheet, id, _)| (sheet, id))
                .collect();
            for (sheet, id) in of_it {
                self.remove_timeline(sheet, id);
            }
        }
        changed
    }

    /// Takes away the timeline caches no timeline is of. Says whether
    /// there were any.
    pub(super) fn settle_timelines(&mut self) -> bool {
        let used: HashSet<String> = self.timelines().map(|(_, _, t)| t.cache.clone()).collect();
        let before = self.timeline_caches.len();
        self.timeline_caches
            .retain(|c| c.bare || used.contains(&c.name));
        before != self.timeline_caches.len()
    }

    /// Whether the date filter of field `field` of `pivot` goes by the
    /// dates of the records rather than by its items: where a timeline is
    /// connected, whichever area the field is in, and where its items are
    /// groups of dates.
    pub(super) fn filters_records(&self, pivot: &PivotTable, field: usize) -> bool {
        let f = &pivot.fields[field];
        if !f
            .label_filter
            .as_ref()
            .is_some_and(|l| l.test.is_of_dates())
        {
            return false;
        }
        let on_axis = pivot.rows.contains(&field) || pivot.cols.contains(&field);
        (on_axis && f.group.as_ref().is_some_and(|g| g.base == field))
            || pivot.timed_fields(&self.timeline_caches).contains(&field)
    }
}

impl PivotLabelTest {
    /// Whether it is of dates, not of labels.
    pub fn is_of_dates(&self) -> bool {
        !matches!(self, Self::Text { .. })
    }
}

impl PivotTable {
    /// The fields the timelines connected to the table are of.
    pub fn timed_fields(&self, caches: &[TimelineCache]) -> Vec<usize> {
        self.timelines
            .iter()
            .filter_map(|name| caches.iter().find(|c| c.name == *name))
            .filter_map(|c| c.place(self))
            .collect()
    }
}

/// Takes the timelines off a copied sheet: what they filter is on the
/// sheet it was copied from.
pub(super) fn leave_behind(drawings: &mut Vec<Drawing>) {
    drawings.retain(|d| !matches!(d.kind, DrawingKind::Timeline(_)));
}

#[cfg(test)]
mod tests {
    use super::super::pivot_groups::{DateUnit, Grouping};
    use super::super::pivots::{Aggregate, DataField, PivotField, PivotSource};
    use super::*;
    use crate::{CellRange, CellRef, Follows, Marker};

    const HEADS: [&str; 4] = ["Region", "Product", "When", "Amount"];
    // The data the states below were read from Excel with.
    const ROWS: [[&str; 4]; 10] = [
        ["North", "Apples", "1/15/2024 6:00", "10"],
        ["North", "Pears", "2/29/2024", "20"],
        ["South", "Apples", "4/1/2024", "30"],
        ["South", "Figs", "5/28/2024 18:00", "40"],
        ["East", "Pears", "10/24/2024", "50"],
        ["East", "Apples", "5/2/2024", "60"],
        ["West", "Figs", "1/15/2025", "70"],
        ["West", "Pears", "7/15/2025", "80"],
        ["North", "Apples", "12/1/2025", "90"],
        ["South", "Pears", "2/12/2025", "100"],
    ];

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn day(y: i64, m: i64, d: i64) -> f64 {
        date_serial(y, m, d)
    }

    fn anchor() -> Anchor {
        Anchor::TwoCell {
            from: Marker::new(7, 0, 1, 0),
            to: Marker::new(12, 0, 9, 0),
            follows: Follows::Move,
            size: None,
        }
    }

    const CACHE: &str = "NativeTimeline_When";

    /// PivotTables One (by Region) and Two (by Product) of the data, One
    /// with a timeline of When, to which Two is connected.
    fn book() -> (Book, SheetId, DrawingId) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        for (row, cells) in (0u32..).zip(std::iter::once(&HEADS).chain(&ROWS)) {
            for (col, text) in (0u32..).zip(cells) {
                book.set_input(data, CellRef::new(row, col), text).unwrap();
            }
        }
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        for (name, place, row) in [("One", "A3", 0), ("Two", "E3", 1)] {
            book.add_pivot_table(PivotTable {
                source: PivotSource {
                    sheet: Some("Data".to_owned()),
                    range: Some(CellRange::new(at("A1"), at("D11"))),
                    name: None,
                },
                fields: HEADS
                    .map(|name| PivotField {
                        name: name.to_owned(),
                        ..PivotField::default()
                    })
                    .to_vec(),
                rows: vec![row],
                data: vec![DataField {
                    field: 3,
                    name: format!("Sum {name}"),
                    function: Aggregate::Sum,
                    ..DataField::default()
                }],
                cache_part: Some("cache".to_owned()),
                ..PivotTable::new(name, sheet, at(place))
            });
        }
        let id = book.add_timeline(sheet, anchor(), 0, 2).unwrap();
        book.connect_timeline(CACHE, 1, true);
        refresh(&mut book);
        (book, sheet, id)
    }

    fn refresh(book: &mut Book) {
        for index in 0..book.pivot_tables().len() {
            book.refresh_pivot(index).unwrap();
        }
    }

    /// A table's cells below its heading as the oracle writes them.
    fn cells(book: &Book, index: usize) -> String {
        let pivot = &book.pivot_tables()[index];
        let (start, end) = (pivot.range.start, pivot.range.end);
        let rows = start.row + 1..=end.row;
        let texts = rows.flat_map(|r| (start.col..=end.col).map(move |c| CellRef::new(r, c)));
        let text = |at| book.display(pivot.sheet, at).unwrap_or_default();
        texts.map(text).collect::<Vec<_>>().join("|")
    }

    fn filter(book: &mut Book, days: Option<(f64, f64)>) {
        for index in book.filter_by_timeline(CACHE, days) {
            book.refresh_pivot(index).unwrap();
        }
    }

    fn label(book: &Book) -> String {
        book.timeline_shown(CACHE).unwrap().label
    }

    const ALL: &str = "East|110|North|120|South|170|West|150|Grand Total|550";
    const FEB_TO_JUN: &str = "East|60|North|20|South|70|Grand Total|150";

    #[test]
    fn a_copy_shares_the_cache_and_a_cut_one_keeps_its_tables() {
        let (mut book, sheet, id) = book();
        filter(&mut book, Some((day(2024, 2, 1), day(2024, 6, 30))));
        let ties = book.timeline_ties(CACHE).unwrap();
        let drawing = book.drawing(sheet, id).unwrap().clone();
        let names = |book: &Book| -> Vec<String> {
            let all = book.timelines().map(|(_, _, t)| t.name.clone());
            all.collect()
        };
        // Excel's names: a number after the word, counting on.
        for _ in 0..2 {
            let (copy, again) = book.paste_timeline(sheet, drawing.clone(), &ties).unwrap();
            assert!(again.is_empty());
            assert_eq!(book.drawing(sheet, copy).unwrap().source, None);
        }
        assert_eq!(names(&book), ["When", "When 1", "When 2"]);
        assert_eq!(book.timeline_caches().len(), 1);

        let all: Vec<_> = book.timelines().map(|(_, id, _)| id).collect();
        for id in all {
            book.remove_timeline(sheet, id);
        }
        refresh(&mut book);
        assert_eq!(cells(&book, 0), ALL);
        let (_, again) = book.paste_timeline(sheet, drawing, &ties).unwrap();
        assert_eq!(again, [0, 1]);
        refresh(&mut book);
        assert_eq!(names(&book), ["When"]);
        assert_eq!(cells(&book, 0), FEB_TO_JUN);
        assert_eq!(label(&book), "Feb - Jun 2024");
        assert_eq!(book.timeline_pivots(CACHE), [0, 1]);
    }

    #[test]
    fn a_range_filters_every_connected_table_as_excel_s_does() {
        let (mut book, ..) = book();
        let shown = book.timeline_shown(CACHE).unwrap();
        assert_eq!(shown.bounds, (day(2024, 1, 1), day(2026, 1, 1)));
        assert_eq!(shown.choice, TimelineChoice::All);
        assert_eq!(cells(&book, 0), ALL);
        // From to, table One, the label.
        type Case = ((i64, i64, i64), (i64, i64, i64), &'static str, &'static str);
        let cases: [Case; 5] = [
            ((2024, 2, 1), (2024, 6, 30), FEB_TO_JUN, "Feb - Jun 2024"),
            (
                (2024, 2, 10),
                (2024, 5, 2),
                "East|60|North|20|South|30|Grand Total|110",
                "Feb 10 - May 2, 2024",
            ),
            // The last day is whole: a time in its evening is in.
            (
                (2024, 1, 15),
                (2024, 5, 28),
                "East|60|North|30|South|70|Grand Total|160",
                "Jan 15 - May 28, 2024",
            ),
            (
                (2024, 5, 28),
                (2024, 5, 28),
                "South|40|Grand Total|40",
                "May 28, 2024",
            ),
            (
                (2020, 5, 28),
                (2021, 5, 28),
                "Grand Total|",
                "May 28, 2020 - May 28, 2021",
            ),
        ];
        for (from, to, table, text) in cases {
            let d = |(y, m, d)| day(y, m, d);
            filter(&mut book, Some((d(from), d(to))));
            assert_eq!(cells(&book, 0), table, "{text}");
            assert_eq!(label(&book), text);
        }
        filter(&mut book, Some((day(2024, 2, 1), day(2024, 6, 30))));
        assert_eq!(
            cells(&book, 1),
            "Apples|90|Figs|40|Pears|20|Grand Total|150"
        );
        filter(&mut book, None);
        assert_eq!(
            (cells(&book, 0).as_str(), label(&book).as_str()),
            (ALL, "All Periods")
        );
    }

    #[test]
    fn a_field_on_an_area_or_grouped_is_filtered_by_its_dates() {
        let (mut book, ..) = book();
        let spring = Some((day(2024, 2, 1), day(2024, 6, 30)));
        book.arrange_pivot(0, |p| p.rows = vec![0, 2]);
        filter(&mut book, spring);
        refresh(&mut book);
        assert!(
            cells(&book, 0).starts_with("East|60|5/2/2024"),
            "{}",
            cells(&book, 0)
        );
        assert!(cells(&book, 0).ends_with("Grand Total|150"));
        // As a report filter set to an item, which the range replaces.
        book.arrange_pivot(0, |p| (p.rows, p.filters) = (vec![0], vec![(2, None)]));
        refresh(&mut book);
        assert_eq!(cells(&book, 0), FEB_TO_JUN);
        let before = book.pivot_tables()[0].clone();
        let item = day(2024, 5, 2).to_string();
        book.arrange_pivot(0, |p| p.filters[0].1 = Some(item));
        assert_eq!(book.follow_timelines(0, &before), [1]);
        refresh(&mut book);
        assert_eq!(
            (cells(&book, 0).as_str(), label(&book).as_str()),
            ("East|60|Grand Total|60", "All Periods")
        );
        filter(&mut book, spring);
        assert_eq!(book.pivot_tables()[0].filters, [(2, None)]);
        assert_eq!(cells(&book, 0), FEB_TO_JUN);
    }

    #[test]
    fn a_range_cuts_groups_of_dates_in_the_middle() {
        let (mut book, ..) = book();
        book.arrange_pivot(0, |p| p.rows = vec![2]);
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Quarters, DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(0, 2, &by).unwrap();
        refresh(&mut book);
        let year = |book: &Book| {
            let table = cells(book, 0);
            let mut parts = table.split('|').map(str::to_owned);
            (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next_back().unwrap(),
            )
        };
        assert_eq!(year(&book), ("2024".into(), "210".into(), "550".into()));
        filter(&mut book, Some((day(2024, 2, 10), day(2024, 6, 30))));
        assert_eq!(year(&book), ("2024".into(), "150".into(), "150".into()));
        assert!(!cells(&book, 0).contains("2025"), "{}", cells(&book, 0));
        // Only the dates themselves can have a timeline.
        assert_eq!(book.timeline_fields(0), [2]);
    }

    #[test]
    fn a_date_filter_of_one_table_is_the_timeline_s_and_every_table_s() {
        let (mut book, ..) = book();
        let compare = |compare, a: (i64, i64, i64), b: (i64, i64, i64)| PivotLabelTest::Date {
            compare,
            value: day(a.0, a.1, a.2),
            high: day(b.0, b.1, b.2),
        };
        let (march, may) = ((2024, 3, 1), (2024, 5, 1));
        let cases = [
            (
                compare(PivotCompare::Less, march, march),
                "Before Mar 1, 2024",
                "North|30|Grand Total|30",
            ),
            (
                compare(PivotCompare::NotBetween, march, may),
                "Not between Mar 1, 2024 - May 1, 2024",
                "East|110|North|120|South|140|West|150|Grand Total|520",
            ),
            (
                PivotLabelTest::Period(DynamicKind::Quarter(2)),
                "All dates in Q2",
                "East|60|South|70|Grand Total|130",
            ),
        ];
        for (test, text, table) in cases {
            let before = book.pivot_tables()[1].clone();
            book.arrange_pivot(1, |p| p.filter_labels(2, Some(test)));
            assert_eq!(book.follow_timelines(1, &before), [0]);
            refresh(&mut book);
            assert_eq!(label(&book), text);
            assert_eq!(cells(&book, 0), table, "{text}");
            assert_eq!(
                book.timeline_shown(CACHE).unwrap().choice,
                TimelineChoice::Other
            );
        }
        // An item hidden by hand is the one table's alone.
        filter(&mut book, None);
        let before = book.pivot_tables()[0].clone();
        book.arrange_pivot(0, |p| p.filter_by_hand(2, vec!["45306.25".into()]));
        assert_eq!(book.follow_timelines(0, &before), []);
        assert_eq!(label(&book), "All Periods");
    }

    #[test]
    fn what_is_chosen_stays_with_a_timeline_connected_to_nothing() {
        let (mut book, sheet, id) = book();
        filter(&mut book, Some((day(2024, 2, 1), day(2024, 6, 30))));
        book.connect_timeline(CACHE, 1, false);
        refresh(&mut book);
        // Its field is in no area, so it shows every date again.
        assert!(cells(&book, 1).ends_with("Grand Total|550"));
        assert_eq!(cells(&book, 0), FEB_TO_JUN);
        book.connect_timeline(CACHE, 0, false);
        refresh(&mut book);
        assert_eq!(
            (cells(&book, 0).as_str(), label(&book).as_str()),
            (ALL, "Feb - Jun 2024")
        );
        assert_eq!(
            book.timeline_shown(CACHE).unwrap().bounds,
            (day(2024, 1, 1), day(2026, 1, 1))
        );
        assert_eq!(book.timeline_connections(CACHE), [0, 1]);
        filter(&mut book, Some((day(2025, 2, 1), day(2025, 6, 30))));
        book.connect_timeline(CACHE, 0, true);
        refresh(&mut book);
        assert_eq!(cells(&book, 0), "South|100|Grand Total|100");
        // Another table connected takes the choice, and gives it up with
        // the timeline.
        book.connect_timeline(CACHE, 1, true);
        assert_eq!(book.remove_timeline(sheet, id), [0, 1]);
        refresh(&mut book);
        assert_eq!(cells(&book, 0), ALL);
        assert!(book.timeline_caches().is_empty());
    }

    #[test]
    fn a_second_timeline_shares_the_cache_and_text_ends_both() {
        let (mut book, sheet, id) = book();
        let second = book.add_timeline(sheet, anchor(), 0, 2).unwrap();
        assert_eq!(book.timeline_caches().len(), 1);
        assert_eq!(book.timeline(sheet, second).unwrap().name, "When 1");
        assert_eq!(book.remove_timeline(sheet, second), []);
        assert_eq!(book.timeline_caches().len(), 1);
        assert_eq!(book.add_timeline(sheet, anchor(), 0, 0), None, "not dates");
        filter(&mut book, Some((day(2024, 2, 1), day(2024, 6, 30))));
        let data = book.first_sheet();
        book.set_input(data, at("C3"), "soon").unwrap();
        assert_eq!(book.drop_timelines_without_dates(0), [0, 1]);
        refresh(&mut book);
        assert_eq!(cells(&book, 0), ALL);
        assert!(book.timeline(sheet, id).is_none() && book.timeline_caches().is_empty());
    }

    #[test]
    fn a_blank_date_is_in_no_range() {
        let (mut book, ..) = book();
        let data = book.first_sheet();
        book.set_input(data, at("C3"), "").unwrap();
        filter(&mut book, Some((day(2024, 1, 1), day(2025, 12, 31))));
        assert_eq!(
            cells(&book, 0),
            "East|110|North|100|South|170|West|150|Grand Total|530"
        );
        assert_eq!(label(&book), "2024 - 2025");
    }

    #[test]
    fn labels_are_excel_s() {
        let said = |a: (i64, i64, i64), b: (i64, i64, i64)| {
            let (from, to) = (day(a.0, a.1, a.2), day(b.0, b.1, b.2));
            days_label(from, to, TimelineLevel::of_range(from, to))
        };
        let cases = [
            ((2024, 1, 1), (2024, 1, 31), "Jan 2024"),
            ((2024, 1, 1), (2024, 12, 31), "2024"),
            ((2024, 12, 1), (2025, 2, 28), "Dec 2024 - Feb 2025"),
            ((2024, 4, 1), (2024, 6, 30), "Q2 2024"),
            ((2024, 4, 1), (2024, 9, 30), "Q2 - Q3 2024"),
            ((2024, 10, 1), (2025, 3, 31), "Q4 2024 - Q1 2025"),
            ((2024, 12, 10), (2025, 2, 3), "Dec 10, 2024 - Feb 3, 2025"),
            ((2024, 5, 5), (2024, 5, 9), "May 5 - 9 2024"),
        ];
        for (from, to, text) in cases {
            assert_eq!(said(from, to), text);
        }
        let last_year = period_days(DynamicKind::LastYear, day(2026, 12, 24)).unwrap();
        assert_eq!(last_year, (day(2025, 1, 1), day(2025, 12, 31)));
        assert_eq!(
            days_label(last_year.0, last_year.1, TimelineLevel::Days),
            "Jan 1 - Dec 31, 2025"
        );
        let week = period_days(DynamicKind::ThisWeek, day(2026, 12, 24)).unwrap();
        assert_eq!(week, (day(2026, 12, 20), day(2026, 12, 26)));
    }
}
