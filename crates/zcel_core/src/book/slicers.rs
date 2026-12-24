//! Slicers: buttons for the items of a table's column or of a PivotTable
//! field, which filter what they are connected to when they are clicked.
//! A slicer is a drawing (`DrawingKind::Slicer`); what it filters is in
//! its cache, which several slicers may share, as in a file.
//!
//! A slicer holds no filter of its own. A table's slicer shows and sets
//! the filter of the column, and a PivotTable's the items its field
//! hides, whichever area of the table the field is in or none. The rules
//! here are Excel 365's, recorded by `tools/oracle/windows/make-slicers.ps1`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::drawings::{Drawing, DrawingId, DrawingKind};
use super::filter::{ColumnFilter, FilterScope};
use super::pivots::{PivotTable, item_order, item_text};
use super::{Anchor, Book, SheetId};
use crate::{AutoFilter, CellRef};

/// The height of a new slicer's buttons and the size of the slicer, in EMU.
pub const SLICER_BUTTON_HEIGHT: i64 = 241_300;
pub const SLICER_SIZE: (i64, i64) = (1_828_800, 2_524_125);
/// The style slicers have that name none.
pub const DEFAULT_SLICER_STYLE: &str = "SlicerStyleLight1";
/// The most columns of buttons a slicer has.
pub const MAX_SLICER_COLUMNS: u32 = 20_000;

/// What the item of an empty cell is called.
const BLANK: &str = "(blank)";

/// How a slicer is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slicer {
    /// Its name, which no other slicer of the book has; its drawing's too.
    pub name: String,
    /// The name of its cache ([`SlicerCache::name`]).
    pub cache: String,
    pub caption: String,
    /// The caption, with the Multi-Select and Clear Filter buttons, is
    /// shown over the items.
    pub show_header: bool,
    pub columns: u32,
    /// The height of a button in EMU.
    pub button_height: i64,
    /// A slicer style by name; the book's default without one.
    pub style: Option<String>,
    /// It cannot be moved or sized with the pointer (`lockedPosition`).
    pub locked: bool,
    /// The first item in view in the file (`startItem`).
    pub start_item: u32,
    /// The name the file has it under, which a save finds it by.
    pub file_name: Option<String>,
}

impl Slicer {
    /// A slicer of `cache` as Excel makes a new one.
    pub fn new(name: &str, cache: &str, caption: &str) -> Self {
        Self {
            name: name.to_owned(),
            cache: cache.to_owned(),
            caption: caption.to_owned(),
            show_header: true,
            columns: 1,
            button_height: SLICER_BUTTON_HEIGHT,
            style: None,
            locked: false,
            start_item: 0,
            file_name: None,
        }
    }
}

/// What a slicer filters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlicerSource {
    /// A column of a table, each by the id its file gives it.
    Table { table: u32, column: u32 },
    /// A field of the PivotTables that name the cache among their
    /// [`PivotTable::slicers`].
    Pivot,
    /// Something zcel does not have (a data model's field): the cache is
    /// kept for the file, and its slicers are drawings of another kind.
    Unknown,
}

/// Which items stand out for having no data left by the other filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlicerCross {
    /// None: every item looks and stands alike.
    None,
    /// They are dimmed and come last.
    #[default]
    DataFirst,
    /// They are dimmed in their place.
    InPlace,
}

/// What the slicers of one table column or PivotTable field share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlicerCache {
    /// The name files and formulas know it by (`Slicer_Region`).
    pub name: String,
    /// The column's or field's name.
    pub field: String,
    pub source: SlicerSource,
    /// Items go Z to A.
    pub descending: bool,
    /// Days, months and the user's own lists go in their order.
    pub custom_lists: bool,
    pub cross: SlicerCross,
    /// Items with no data are not shown at all.
    pub hide_no_data: bool,
    /// Items a PivotTable remembers that its data no longer has are shown.
    pub show_missing: bool,
    /// The items as last known, for a slicer with no PivotTable left.
    pub kept: Vec<SlicerItem>,
    /// The part of the file it was read from.
    pub part: Option<String>,
    /// The file has it with no slicer of it, and it is kept so.
    pub bare: bool,
}

impl SlicerCache {
    pub fn new(name: &str, field: &str, source: SlicerSource) -> Self {
        Self {
            name: name.to_owned(),
            field: field.to_owned(),
            source,
            descending: false,
            custom_lists: true,
            cross: SlicerCross::default(),
            hide_no_data: false,
            show_missing: true,
            kept: Vec::new(),
            part: None,
            bare: false,
        }
    }
}

/// One button of a slicer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlicerItem {
    /// The value as the filter names it.
    pub item: String,
    /// What the button says.
    pub label: String,
    /// The filter lets it through.
    pub selected: bool,
    /// Some record the other filters let through has it.
    pub has_data: bool,
}

/// What clicking or dragging over a slicer's buttons asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlicerPick {
    /// These items and no others: a click, a drag, or Shift and a click.
    Only(RangeInclusive<usize>),
    /// Each of these the other way: with Ctrl held, or in Multi-Select.
    Toggle(RangeInclusive<usize>),
    /// Every item (Clear Filter).
    All,
}

impl SlicerPick {
    /// Which of `selected` are selected after the pick. When none would
    /// be, all are: a slicer never filters everything out.
    pub fn apply(&self, selected: &[bool]) -> Vec<bool> {
        let picked: Vec<bool> = selected
            .iter()
            .enumerate()
            .map(|(i, was)| match self {
                Self::Only(run) => run.contains(&i),
                Self::Toggle(run) => *was != run.contains(&i),
                Self::All => true,
            })
            .collect();
        if picked.contains(&true) {
            picked
        } else {
            vec![true; selected.len()]
        }
    }
}

/// Puts `items` in the order `cache` asks for; `order` compares two items
/// going up.
fn sort_items(
    items: &mut [SlicerItem],
    cache: &SlicerCache,
    lists: &[Vec<String>],
    order: &dyn Fn(&SlicerItem, &SlicerItem) -> Ordering,
) {
    // The first list with every item of text in it orders them.
    let place = |list: &[String], label: &str| {
        list.iter()
            .position(|l| l.to_lowercase() == label.to_lowercase())
    };
    let list = lists.iter().find(|list| {
        cache.custom_lists
            && items.iter().any(|i| i.item != BLANK)
            && items
                .iter()
                .all(|i| i.item == BLANK || place(list, &i.label).is_some())
    });
    items.sort_by(|a, b| {
        // The blank stays last whichever way the others go.
        (a.item == BLANK).cmp(&(b.item == BLANK)).then_with(|| {
            let up = match list {
                Some(list) => place(list, &a.label).cmp(&place(list, &b.label)),
                None => order(a, b),
            };
            if cache.descending { up.reverse() } else { up }
        })
    });
}

impl Book {
    /// The caches of the book's slicers.
    pub fn slicer_caches(&self) -> &[SlicerCache] {
        &self.slicer_caches
    }

    /// Sets the slicer caches a file has.
    pub fn set_slicer_caches(&mut self, caches: Vec<SlicerCache>) {
        self.slicer_caches = caches;
    }

    pub fn slicer_cache(&self, name: &str) -> Option<&SlicerCache> {
        self.slicer_caches.iter().find(|c| c.name == name)
    }

    /// Changes the settings of a slicer cache.
    pub fn change_slicer_cache(&mut self, name: &str, change: impl FnOnce(&mut SlicerCache)) {
        if let Some(cache) = self.slicer_caches.iter_mut().find(|c| c.name == name) {
            change(cache);
        }
    }

    /// Every slicer of the book: its sheet, its drawing and itself.
    pub fn slicers(&self) -> impl Iterator<Item = (SheetId, DrawingId, &Arc<Slicer>)> {
        self.sheets.iter().flat_map(|s| {
            s.grid.drawings.iter().filter_map(|d| match &d.kind {
                DrawingKind::Slicer(slicer) => Some((s.id, d.id, slicer)),
                _ => None,
            })
        })
    }

    pub fn slicer(&self, sheet: SheetId, id: DrawingId) -> Option<&Arc<Slicer>> {
        match &self.drawing(sheet, id)?.kind {
            DrawingKind::Slicer(slicer) => Some(slicer),
            _ => None,
        }
    }

    /// Changes how a slicer is shown. Its drawing follows its name.
    pub fn change_slicer(
        &mut self,
        sheet: SheetId,
        id: DrawingId,
        change: impl FnOnce(&mut Slicer),
    ) -> bool {
        let Some(drawing) = self.drawing_mut(sheet, id) else {
            return false;
        };
        let DrawingKind::Slicer(slicer) = &mut drawing.kind else {
            return false;
        };
        change(Arc::make_mut(slicer));
        let name = slicer.name.clone();
        drawing.name = name;
        true
    }

    /// `wanted` when no slicer or timeline is called that, or else with the first
    /// number after it that makes it free ("Region 1"), as Excel names a
    /// second slicer.
    pub fn fresh_slicer_name(&self, wanted: &str) -> String {
        let taken = |name: &str| {
            let mut names = (self.slicers().map(|(_, _, s)| &s.name))
                .chain(self.timelines().map(|(_, _, t)| &t.name));
            names.any(|n| n.to_lowercase() == name.to_lowercase())
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        (1..)
            .map(|n| format!("{wanted} {n}"))
            .find(|name| !taken(name))
            .expect("some number is free")
    }

    /// The name a copy of slicer or timeline `name` gets: its own when that
    /// is free, or else the word it starts with and the first free number.
    pub(super) fn fresh_copy_name(&self, name: &str) -> String {
        if self.fresh_slicer_name(name) == name {
            return name.to_owned();
        }
        let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        let word = match name.rsplit_once(' ') {
            Some((word, n)) if number(n) => word,
            _ => name,
        };
        (1..)
            .map(|n| format!("{word} {n}"))
            .find(|n| self.fresh_slicer_name(n) == *n)
            .expect("some number is free")
    }

    /// The name a new cache of `field` gets: `prefix` (`Slicer_`) and the
    /// field, what a name cannot hold made `_`, and a number where that is
    /// taken.
    pub(super) fn fresh_cache_name(&self, prefix: &str, field: &str) -> String {
        let tidy: String = field
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let base = format!("{prefix}{tidy}");
        let taken = |name: &str| {
            let same = |n: &str| n.to_lowercase() == name.to_lowercase();
            self.slicer_caches.iter().any(|c| same(&c.name))
                || self.timeline_caches.iter().any(|c| same(&c.name))
                || self.names().iter().any(|n| same(n.name()))
                || self.tables.iter().any(|t| same(&t.name))
        };
        std::iter::once(base.clone())
            .chain((1..).map(|n| format!("{base}{n}")))
            .find(|name| !taken(name))
            .expect("some number is free")
    }

    /// Puts a slicer of `cache` on `sheet`, in front of its other drawings,
    /// captioned with the name of its field.
    fn put_slicer(&mut self, sheet: SheetId, anchor: Anchor, cache: &str) -> Option<DrawingId> {
        let field = self.slicer_cache(cache)?.field.clone();
        let name = self.fresh_slicer_name(&field);
        let slicer = Slicer::new(&name, cache, &field);
        self.push_drawing(sheet, name, anchor, DrawingKind::Slicer(Arc::new(slicer)))
    }

    /// Makes a slicer of a table's column and puts it on `sheet`.
    pub fn add_table_slicer(
        &mut self,
        sheet: SheetId,
        anchor: Anchor,
        table: &str,
        column: &str,
    ) -> Option<DrawingId> {
        self.grid(sheet)?;
        let t = self
            .tables
            .iter_mut()
            .find(|t| t.name.eq_ignore_ascii_case(table))?;
        // Columns made since the file was read have no id yet.
        let next = t.columns.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        for (id, c) in (next..).zip(t.columns.iter_mut().filter(|c| c.id == 0)) {
            c.id = id;
        }
        let c = t
            .columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(column))?;
        let (source, field) = (
            SlicerSource::Table {
                table: t.id,
                column: c.id,
            },
            c.name.clone(),
        );
        // Excel gives a column's second slicer the cache of its first.
        let had = self.slicer_caches.iter().find(|c| c.source == source);
        let name = match had {
            Some(cache) => cache.name.clone(),
            None => {
                let name = self.fresh_cache_name("Slicer_", &field);
                self.slicer_caches
                    .push(SlicerCache::new(&name, &field, source));
                name
            }
        };
        self.put_slicer(sheet, anchor, &name)
    }

    /// Makes a slicer of field `field` of PivotTable `index` and puts it on
    /// `sheet`. Its items are listed by the next refresh of the table.
    pub fn add_pivot_slicer(
        &mut self,
        sheet: SheetId,
        anchor: Anchor,
        index: usize,
        field: usize,
    ) -> Option<DrawingId> {
        self.grid(sheet)?;
        let field = self.pivots.get(index)?.fields.get(field)?.name.clone();
        let of_field = |cache: &String| {
            self.slicer_cache(cache)
                .is_some_and(|c| c.field.eq_ignore_ascii_case(&field))
        };
        let had = self.pivots[index].slicers.iter().find(|c| of_field(c));
        let name = match had {
            Some(cache) => cache.clone(),
            None => {
                let name = self.fresh_cache_name("Slicer_", &field);
                self.slicer_caches
                    .push(SlicerCache::new(&name, &field, SlicerSource::Pivot));
                self.connect_slicer(&name, index, true);
                name
            }
        };
        self.put_slicer(sheet, anchor, &name)
    }

    /// Takes a slicer off its sheet, and its cache with the last slicer of
    /// it. A table stays as the slicer filtered it. A PivotTable does where
    /// the field is in one of its areas; the filter of a field in none goes
    /// with the slicer, as in Excel. Returns the PivotTables to work out
    /// again.
    pub fn remove_slicer(&mut self, sheet: SheetId, id: DrawingId) -> Vec<usize> {
        let Some(cache) = self.slicer(sheet, id).map(|s| s.cache.clone()) else {
            return Vec::new();
        };
        self.remove_drawing(sheet, id);
        if self.slicers().any(|(_, _, s)| s.cache == cache) {
            return Vec::new();
        }
        let connected = self.slicer_pivots(&cache);
        for index in &connected {
            self.connect_slicer(&cache, *index, false);
        }
        self.slicer_caches.retain(|c| c.name != cache);
        connected
    }

    /// The table and the sheet column a table's slicer filters.
    pub fn slicer_column(&self, cache: &SlicerCache) -> Option<(&super::Table, u32)> {
        let SlicerSource::Table { table, column } = cache.source else {
            return None;
        };
        let table = self.tables.iter().find(|t| t.id == table)?;
        let at = table.columns.iter().position(|c| c.id == column)?;
        Some((table, table.range.start.col + at as u32))
    }

    /// The PivotTables connected to slicer cache `cache`.
    pub fn slicer_pivots(&self, cache: &str) -> Vec<usize> {
        let connected = |p: &PivotTable| p.slicers.iter().any(|c| c == cache);
        (0..self.pivots.len())
            .filter(|i| connected(&self.pivots[*i]) && self.contains_sheet(self.pivots[*i].sheet))
            .collect()
    }

    /// The PivotTables slicer cache `cache` can be connected to (Report
    /// Connections): those reading the cache of data its own read, by the
    /// part of the file or, made here, from the same cells. With no table
    /// left, any with the field.
    pub fn slicer_connections(&self, cache: &str) -> Vec<usize> {
        let Some(slicer) = self.slicer_cache(cache) else {
            return Vec::new();
        };
        if slicer.source != SlicerSource::Pivot {
            return Vec::new();
        }
        let ours = self.slicer_pivots(cache);
        let like = |p: &PivotTable, q: &PivotTable| p.can_share_cache(q);
        (0..self.pivots.len())
            .filter(|i| {
                let p = &self.pivots[*i];
                ours.contains(i)
                    || (self.contains_sheet(p.sheet)
                        && p.fields
                            .iter()
                            .any(|f| f.name.eq_ignore_ascii_case(&slicer.field))
                        && (ours.is_empty() || ours.iter().any(|o| like(&self.pivots[*o], p))))
            })
            .collect()
    }

    /// Connects PivotTable `index` to a slicer cache or takes it off. A
    /// table connected to a slicer of others is filtered as they are.
    pub fn connect_slicer(&mut self, cache: &str, index: usize, on: bool) {
        let Some(slicer) = self.slicer_cache(cache).cloned() else {
            return;
        };
        let others = self.slicer_pivots(cache);
        if others.contains(&index) == on || index >= self.pivots.len() {
            return;
        }
        let field = |p: &PivotTable| {
            p.fields
                .iter()
                .position(|f| f.name.eq_ignore_ascii_case(&slicer.field))
        };
        let Some(at) = field(&self.pivots[index]) else {
            return;
        };
        if !on {
            self.keep_items_of_slicers(&[index]);
            self.arrange_pivot(index, |p| p.slicers.retain(|c| c != cache));
            return;
        }
        let first = others.first().copied();
        let hidden = match first {
            Some(first) => field(&self.pivots[first])
                .map(|f| hidden_items(&self.pivots[first], f))
                .unwrap_or_default(),
            // As the slicer left it, for a slicer no table is connected to.
            None if !slicer.kept.is_empty() => {
                let out = slicer.kept.iter().filter(|i| !i.selected);
                out.map(|i| i.item.clone()).collect()
            }
            None => hidden_items(&self.pivots[index], at),
        };
        self.change_slicer_cache(cache, |c| c.kept.clear());
        let known = self.pivot_field_first_items(index, at);
        self.arrange_pivot(index, |p| {
            p.slicers.push(cache.to_owned());
            // The table lists the field's items, which the slicer's name.
            if p.fields[at].items.is_empty() {
                p.fields[at].items = known;
            }
            hide_items(p, at, hidden);
        });
    }

    /// Notes what the slicers connected to these PivotTables and no others
    /// show, which they go on showing when the tables go.
    pub(super) fn keep_items_of_slicers(&mut self, going: &[usize]) {
        self.keep_choice_of_timelines(going);
        let caches: HashSet<String> = going
            .iter()
            .filter_map(|i| self.pivots.get(*i))
            .flat_map(|p| p.slicers.iter().cloned())
            .collect();
        for cache in caches {
            if self.slicer_pivots(&cache).iter().all(|i| going.contains(i)) {
                let items = self.every_slicer_item(&cache, &[]);
                self.change_slicer_cache(&cache, |c| c.kept = items);
            }
        }
    }

    /// The buttons of slicer cache `cache`, in the order they stand;
    /// `lists` are the custom lists that may order them.
    pub fn slicer_items(&self, cache: &str, lists: &[Vec<String>]) -> Vec<SlicerItem> {
        let Some(cache) = self.slicer_cache(cache) else {
            return Vec::new();
        };
        self.items_of_cache(cache, lists)
    }

    /// Every item of slicer cache `cache`, those its settings hide too, in
    /// the order they would stand.
    pub fn every_slicer_item(&self, cache: &str, lists: &[Vec<String>]) -> Vec<SlicerItem> {
        let Some(slicer) = self.slicer_cache(cache) else {
            return Vec::new();
        };
        let all = SlicerCache {
            show_missing: true,
            hide_no_data: false,
            ..slicer.clone()
        };
        self.items_of_cache(&all, lists)
    }

    fn items_of_cache(&self, cache: &SlicerCache, lists: &[Vec<String>]) -> Vec<SlicerItem> {
        let mut items = match cache.source {
            SlicerSource::Table { .. } => self.table_slicer_items(cache, lists),
            SlicerSource::Pivot => self.pivot_slicer_items(cache, lists),
            SlicerSource::Unknown => return Vec::new(),
        };
        if cache.hide_no_data {
            items.retain(|i| i.has_data);
        }
        match cache.cross {
            SlicerCross::None => items.iter_mut().for_each(|i| i.has_data = true),
            SlicerCross::DataFirst => items.sort_by_key(|i| !i.has_data),
            SlicerCross::InPlace => {}
        }
        items
    }

    fn table_slicer_items(&self, cache: &SlicerCache, lists: &[Vec<String>]) -> Vec<SlicerItem> {
        let Some((table, col)) = self.slicer_column(cache) else {
            return Vec::new();
        };
        let filter = table
            .filter
            .clone()
            .unwrap_or_else(|| AutoFilter::new(table.filter_range()));
        // As the column's cells sort, numbers before text.
        let found = self.filter_items(table.sheet, &filter, col);
        let mut items: Vec<SlicerItem> = found
            .iter()
            .map(|f| SlicerItem {
                item: f.shown.clone().unwrap_or_else(|| BLANK.to_owned()),
                label: f.shown.clone().unwrap_or_else(|| BLANK.to_owned()),
                selected: f.passes,
                has_data: f.others_pass,
            })
            .collect();
        let places: HashMap<String, usize> = items
            .iter()
            .enumerate()
            .map(|(at, i)| (i.item.clone(), at))
            .collect();
        sort_items(&mut items, cache, lists, &|a, b| {
            places[&a.item].cmp(&places[&b.item])
        });
        items
    }

    fn pivot_slicer_items(&self, cache: &SlicerCache, lists: &[Vec<String>]) -> Vec<SlicerItem> {
        let connected = self.slicer_pivots(&cache.name);
        let mut items: Vec<SlicerItem> = Vec::new();
        // The items the data still has, in any of the tables.
        let mut present: HashSet<String> = HashSet::new();
        let mut order = None;
        for index in connected {
            let pivot = &self.pivots[index];
            let Some(field) = pivot
                .fields
                .iter()
                .position(|f| f.name.eq_ignore_ascii_case(&cache.field))
            else {
                continue;
            };
            order.get_or_insert((index, field));
            let mut hidden: HashSet<String> = hidden_items(pivot, field).into_iter().collect();
            // A filter by label on the rows or columns shows in the slicer.
            let on_axis = pivot.rows.contains(&field) || pivot.cols.contains(&field);
            let f = &pivot.fields[field];
            if on_axis && f.label_filter.is_some() && !self.filters_records(pivot, field) {
                let today = self.today_for_pivots(pivot);
                let passes = |i: &&String| !f.label_passes(i, today, self.date_system());
                hidden.extend(f.items.iter().filter(passes).cloned());
            }
            let met = self.pivot_items_left(index, field);
            let known = pivot.fields[field].items.iter().map(|i| (i, false));
            let known = known.chain(met.iter().map(|(i, passes)| (i, *passes)));
            for (item, has_data) in known {
                match items.iter_mut().find(|i| i.item == *item) {
                    Some(found) => found.has_data |= has_data,
                    None => items.push(SlicerItem {
                        item: item.clone(),
                        label: pivot.fields[field].item_caption(item).to_owned(),
                        selected: !hidden.contains(item),
                        has_data,
                    }),
                }
            }
            present.extend(met.into_iter().map(|(item, _)| item));
        }
        let Some((index, field)) = order else {
            return cache.kept.clone();
        };
        if !cache.show_missing {
            items.retain(|i| present.contains(&i.item));
        }
        // Groups of dates and numbers go by time and size.
        let field = &self.pivots[index].fields[field];
        let ordered = field.group.as_ref().is_some_and(|g| g.is_ordered());
        let place = |i: &SlicerItem| field.cache_items.iter().position(|c| *c == i.item);
        sort_items(&mut items, cache, lists, &|a, b| {
            if ordered {
                place(a).cmp(&place(b))
            } else {
                item_order(&a.label, &b.label)
            }
        });
        items
    }

    /// The items of field `field` of PivotTable `index` that its records
    /// have, each with whether some record with it passes every filter of
    /// the table but this field's own.
    fn pivot_items_left(&self, index: usize, field: usize) -> Vec<(String, bool)> {
        let pivot = &self.pivots[index];
        let Some((sheet, source)) = self.pivot_source(pivot) else {
            return Vec::new();
        };
        let headings = self.pivot_headings(sheet, source);
        let column = |f: usize| {
            let read = match &pivot.fields[f].group {
                Some(group) if group.base != f => group.base,
                _ => f,
            };
            let name = &pivot.fields.get(read)?.name;
            let at = headings.iter().position(|h| h.eq_ignore_ascii_case(name))?;
            Some(source.start.col + at as u32)
        };
        let Some(own) = column(field) else {
            return Vec::new();
        };
        // The other fields that filter, with what they let through.
        let today = self.today_for_pivots(pivot);
        let on_axis = |f: &usize| pivot.rows.contains(f) || pivot.cols.contains(f);
        let mut others: Vec<usize> = pivot.rows.iter().chain(&pivot.cols).copied().collect();
        others.extend(pivot.filters.iter().map(|(f, _)| *f));
        others.extend(pivot.sliced_fields(&self.slicer_caches));
        others.sort_unstable();
        others.dedup();
        let others: Vec<(usize, u32, HashSet<String>)> = others
            .into_iter()
            .filter(|f| *f != field)
            .filter_map(|f| {
                let hidden: HashSet<String> = hidden_items(pivot, f).into_iter().collect();
                Some((f, column(f)?, hidden))
            })
            .filter(|(f, _, hidden)| {
                !hidden.is_empty() || (on_axis(f) && pivot.fields[*f].label_filter.is_some())
            })
            .collect();
        // Those that go by the records' own dates.
        let dated: Vec<(usize, u32)> = (0..pivot.fields.len())
            .filter(|f| *f != field && self.filters_records(pivot, *f))
            .filter_map(|f| Some((f, column(f)?)))
            .collect();
        let by_items = |f: &usize| on_axis(f) && !dated.iter().any(|(d, _)| d == f);
        let last_row = self
            .used_range(sheet)
            .map_or(source.start.row, |u| u.end.row)
            .min(source.end.row);
        let mut out: Vec<(String, bool)> = Vec::new();
        let mut at_item: HashMap<String, usize> = HashMap::new();
        for row in source.start.row + 1..=last_row {
            let cells = source.start.col..=source.end.col;
            if cells
                .into_iter()
                .all(|col| self.get(sheet, CellRef::new(row, col)).is_none())
            {
                continue;
            }
            let text =
                |f: usize, col: u32| pivot.item_of(f, self.get(sheet, CellRef::new(row, col)));
            let passes = others.iter().all(|(f, col, hidden)| {
                let item = text(*f, *col);
                !hidden.contains(&item)
                    && (!by_items(f)
                        || pivot.fields[*f].label_passes(&item, today, self.date_system()))
            }) && dated.iter().all(|(f, col)| {
                let value = self.get(sheet, CellRef::new(row, *col));
                pivot.fields[*f].date_passes(value, today, self.date_system())
            });
            let item = text(field, own);
            match at_item.get(&item) {
                Some(at) => out[*at].1 |= passes,
                None => {
                    at_item.insert(item.clone(), out.len());
                    out.push((item, passes));
                }
            }
        }
        out
    }

    /// Filters as clicking the buttons of slicer cache `cache` asks:
    /// `pick` counts them as [`Book::slicer_items`] lists them for `lists`.
    /// Returns the PivotTables whose filter changed, for the caller to
    /// work out again.
    pub fn pick_in_slicer(
        &mut self,
        cache: &str,
        pick: &SlicerPick,
        lists: &[Vec<String>],
    ) -> Vec<usize> {
        let shown = self.slicer_items(cache, lists);
        let was: Vec<bool> = shown.iter().map(|i| i.selected).collect();
        let now = pick.apply(&was);
        if now == was {
            return Vec::new();
        }
        let mut keep: Vec<String> = Vec::new();
        // Items the slicer does not show stay as they are unless others
        // are chosen in their place.
        if !matches!(pick, SlicerPick::Only(_)) {
            let hidden = self.every_slicer_item(cache, &[]).into_iter();
            keep.extend(
                hidden
                    .filter(|i| i.selected || now.iter().all(|on| *on))
                    .map(|i| i.item)
                    .filter(|i| !shown.iter().any(|s| s.item == *i)),
            );
        }
        let chosen = shown.into_iter().zip(now).filter(|(_, on)| *on);
        keep.extend(chosen.map(|(i, _)| i.item));
        self.filter_by_slicer(cache, &keep)
    }

    /// Lets through the items `keep` alone of what slicer cache `cache`
    /// filters. A table's rows are hidden at once; the PivotTables whose
    /// filter changed are returned, for the caller to work out again.
    pub fn filter_by_slicer(&mut self, cache: &str, keep: &[String]) -> Vec<usize> {
        let Some(slicer) = self.slicer_cache(cache).cloned() else {
            return Vec::new();
        };
        let keep: HashSet<&str> = keep.iter().map(String::as_str).collect();
        let every = self.every_slicer_item(cache, &[]);
        let all = every.iter().all(|i| keep.contains(i.item.as_str()));
        if let Some((table, col)) = self.slicer_column(&slicer) {
            let (sheet, scope) = (table.sheet, FilterScope::Table(table.name.clone()));
            let filter = (!all && !keep.is_empty()).then(|| {
                let values = every.iter().map(|i| &i.item);
                let values = values.filter(|i| *i != BLANK && keep.contains(i.as_str()));
                ColumnFilter::values(values.cloned().collect(), keep.contains(BLANK))
            });
            if table.filter.is_none() {
                let range = table.filter_range();
                self.set_filter_in(sheet, &scope, Some(AutoFilter::new(range)));
            }
            self.set_column_filter_in(sheet, &scope, col, filter);
            return Vec::new();
        }
        let hidden: Vec<String> = if all || keep.is_empty() {
            Vec::new()
        } else {
            let out = every.iter().filter(|i| !keep.contains(i.item.as_str()));
            out.map(|i| i.item.clone()).collect()
        };
        let connected = self.slicer_pivots(cache);
        if connected.is_empty() {
            self.change_slicer_cache(cache, |c| {
                for item in &mut c.kept {
                    item.selected = !hidden.contains(&item.item);
                }
            });
        }
        let mut changed = Vec::new();
        for index in connected {
            let pivot = &self.pivots[index];
            let Some(field) = pivot
                .fields
                .iter()
                .position(|f| f.name.eq_ignore_ascii_case(&slicer.field))
            else {
                continue;
            };
            let before = pivot.clone();
            self.arrange_pivot(index, |p| hide_items(p, field, hidden.clone()));
            if self.pivots[index] != before {
                changed.push(index);
            }
        }
        changed
    }

    /// Takes away what a change to the book left without a source: the
    /// slicers of a table or a column that went, and the caches no slicer
    /// is of. The names of the caches' columns follow the tables'. Says
    /// whether anything changed.
    pub fn settle_slicers(&mut self) -> bool {
        let mut caches = std::mem::take(&mut self.slicer_caches);
        let before = caches.clone();
        self.slicer_caches.clone_from(&caches);
        caches.retain(|c| {
            !matches!(c.source, SlicerSource::Table { .. }) || self.slicer_column(c).is_some()
        });
        for cache in &mut caches {
            if let SlicerSource::Table { table, column } = cache.source
                && let Some(t) = self.tables.iter().find(|t| t.id == table)
                && let Some(c) = t.columns.iter().find(|c| c.id == column)
                && c.name != cache.field
            {
                cache.field.clone_from(&c.name);
            }
        }
        let gone: Vec<(SheetId, DrawingId)> = self
            .slicers()
            .filter(|(_, _, s)| !caches.iter().any(|c| c.name == s.cache))
            .map(|(sheet, id, _)| (sheet, id))
            .collect();
        for (sheet, id) in &gone {
            self.remove_drawing(*sheet, *id);
        }
        let used: HashSet<String> = self.slicers().map(|(_, _, s)| s.cache.clone()).collect();
        caches.retain(|c| c.bare || used.contains(&c.name));
        let changed = !gone.is_empty() || caches != before;
        self.slicer_caches = caches;
        self.settle_timelines() || changed
    }
}

/// The items field `field` of `pivot` leaves out: all but the one its
/// report filter is set to, or those it hides.
fn hidden_items(pivot: &PivotTable, field: usize) -> Vec<String> {
    let f = &pivot.fields[field];
    let set = pivot.filters.iter().find(|(at, _)| *at == field);
    match set.and_then(|(_, item)| item.as_ref()) {
        Some(item) => {
            let all = f.items.iter().chain(&f.cache_items);
            let mut out: Vec<String> = all.filter(|i| *i != item).cloned().collect();
            out.sort();
            out.dedup();
            out
        }
        None => f.hidden.clone(),
    }
}

/// Hides `hidden` alone of field `field`: a report filter is set to the
/// item that is left when one is, and shows several items otherwise.
fn hide_items(pivot: &mut PivotTable, field: usize, hidden: Vec<String>) {
    let left: Vec<String> = {
        let items = pivot.fields[field].items.iter();
        items.filter(|i| !hidden.contains(i)).cloned().collect()
    };
    pivot.filter_by_hand(field, hidden);
    // A slicer that shows every item leaves no label filter on them.
    if pivot.fields[field].hidden.is_empty() {
        pivot.fields[field].label_filter = None;
    }
    if let Some((_, item)) = pivot.filters.iter_mut().find(|(at, _)| *at == field) {
        *item = None;
        let f = &mut pivot.fields[field];
        f.multiple = !f.hidden.is_empty();
        if let (true, [one]) = (f.multiple, left.as_slice()) {
            *item = Some(one.clone());
            f.multiple = false;
            f.hidden.clear();
        }
    }
}

impl PivotTable {
    /// Whether slicers can be connected to this table and to `other` at
    /// once, which takes one cache for both: the file's, or for two made
    /// since it was read the one they will be written with, being of the
    /// same data and with no groups or calculations of their own.
    pub fn can_share_cache(&self, other: &Self) -> bool {
        let plain = |f: &super::pivots::PivotField| {
            f.group.is_none() && f.formula.is_none() && f.calculated_items.is_empty()
        };
        match (&self.cache_part, &other.cache_part) {
            (Some(ours), Some(theirs)) => ours == theirs,
            (None, None) => {
                self.part.is_none()
                    && other.part.is_none()
                    && self.source == other.source
                    && self.fields.len() == other.fields.len()
                    && self
                        .fields
                        .iter()
                        .zip(&other.fields)
                        .all(|(a, b)| a.name == b.name && plain(a) && plain(b))
            }
            _ => false,
        }
    }

    /// The fields the slicers connected to the table are of.
    pub fn sliced_fields(&self, caches: &[SlicerCache]) -> Vec<usize> {
        let of = |name: &String| caches.iter().find(|c| c.name == *name);
        let place = |c: &SlicerCache| {
            self.fields
                .iter()
                .position(|f| f.name.eq_ignore_ascii_case(&c.field))
        };
        self.slicers
            .iter()
            .filter_map(of)
            .filter_map(place)
            .collect()
    }

    /// The item of field `field` a record is in whose cell in the field's
    /// column holds `value`: the value, or the group it goes in.
    pub(super) fn item_of(&self, field: usize, value: Option<&crate::CellValue>) -> String {
        let f = &self.fields[field];
        f.group
            .as_ref()
            .and_then(|g| {
                let base = &self.fields.get(g.base)?.cache_items;
                f.cache_items.get(g.by.index(value, base)?).cloned()
            })
            .unwrap_or_else(|| item_text(value))
    }
}

/// Takes the slicers off a copied sheet: what they filter is on the sheet
/// it was copied from.
pub(super) fn leave_behind(drawings: &mut Vec<Drawing>) {
    drawings.retain(|d| !matches!(d.kind, DrawingKind::Slicer(_)));
}

#[cfg(test)]
mod tests {
    use super::super::pivots::{Aggregate, DataField, PivotField, PivotSource};
    use super::*;
    use crate::{CellRange, Follows, Marker, Table, TableColumn};

    const HEADS: [&str; 5] = ["Region", "Product", "Quarter", "Units", "Amount"];
    // The data of Excel's `slicers-*.xlsx`.
    const ROWS: [[&str; 5]; 10] = [
        ["North", "Apples", "Q1", "4", "120"],
        ["North", "Pears", "Q2", "7", "80"],
        ["South", "Apples", "Q1", "2", "95"],
        ["South", "Figs", "Q3", "9", "40"],
        ["East", "Pears", "Q4", "12", "150"],
        ["East", "Apples", "Q2", "3", "60"],
        ["West", "Figs", "Q1", "5", "70"],
        ["West", "Pears", "Q3", "8", "110"],
        ["North", "Apples", "Q4", "1", "30"],
        ["South", "Pears", "", "6", "25"],
    ];

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn anchor() -> Anchor {
        Anchor::TwoCell {
            from: Marker::new(7, 0, 1, 0),
            to: Marker::new(10, 0, 14, 0),
            follows: Follows::Stay,
            size: None,
        }
    }

    fn data() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.rename_sheet(sheet, "Data").unwrap();
        for (row, cells) in std::iter::once(&HEADS).chain(&ROWS).enumerate() {
            for (col, text) in cells.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                let at = CellRef::new(row as u32, col as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        (book, sheet)
    }

    /// The data as a table with slicers of Region and Quarter.
    fn table() -> (Book, SheetId) {
        let (mut book, sheet) = data();
        let columns = HEADS.map(|name| TableColumn {
            name: name.to_owned(),
            ..TableColumn::default()
        });
        let mut table = Table::new(sheet, "Sales", range("A1:E11"), columns.to_vec());
        table.filter = Some(AutoFilter::new(table.range));
        book.add_table(table).unwrap();
        for column in ["Region", "Quarter"] {
            book.add_table_slicer(sheet, anchor(), "Sales", column)
                .unwrap();
        }
        (book, sheet)
    }

    /// PivotTables One and Two of the data: Amount by Region, Units by
    /// Product, One with slicers of Region and Quarter and Two on the
    /// first.
    fn pivots() -> Book {
        let (mut book, _) = data();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        for (name, place, row, value) in [("One", "A3", 0, 4), ("Two", "E3", 1, 3)] {
            book.add_pivot_table(PivotTable {
                source: PivotSource {
                    sheet: Some("Data".to_owned()),
                    range: Some(range("A1:E11")),
                    name: None,
                },
                fields: HEADS
                    .map(|name| PivotField {
                        name: name.to_owned(),
                        subtotal: true,
                        ..PivotField::default()
                    })
                    .to_vec(),
                rows: vec![row],
                data: vec![DataField {
                    field: value,
                    name: format!("Sum of {}", HEADS[value]),
                    function: Aggregate::Sum,
                    ..DataField::default()
                }],
                cache_part: Some("cache".to_owned()),
                ..PivotTable::new(name, sheet, place.parse().unwrap())
            });
        }
        for field in [0, 2] {
            book.add_pivot_slicer(sheet, anchor(), 0, field).unwrap();
        }
        book.connect_slicer("Slicer_Region", 1, true);
        refresh(&mut book);
        book
    }

    fn refresh(book: &mut Book) {
        for index in 0..book.pivot_tables().len() {
            book.refresh_pivot(index).unwrap();
        }
    }

    /// The items as the oracle's transcript writes them.
    fn shown(book: &Book, cache: &str) -> String {
        let items = book.slicer_items(cache, &[]);
        let one = |i: &SlicerItem| {
            let sign = if i.selected { '+' } else { '-' };
            let mark = if i.has_data { "" } else { "~" };
            format!("{sign}{}{mark}", i.label)
        };
        items.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn pick(book: &mut Book, cache: &str, pick: &SlicerPick) {
        for index in book.pick_in_slicer(cache, pick, &[]) {
            book.refresh_pivot(index).unwrap();
        }
    }

    fn run(book: &Book, cache: &str, from: &str, to: &str) -> RangeInclusive<usize> {
        let items = book.slicer_items(cache, &[]);
        let at = |label: &str| items.iter().position(|i| i.label == label).unwrap();
        let (a, b) = (at(from), at(to));
        a.min(b)..=a.max(b)
    }

    /// What was done, as (slicer, how, from, to), and what the two slicers
    /// showed after in Excel, with the table's rows.
    type Step = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    );
    const R: &str = "Slicer_Region";
    const Q: &str = "Slicer_Quarter";
    const STEPS: [Step; 19] = [
        (
            R,
            "toggle",
            "North",
            "North",
            "+East -North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "toggle",
            "North",
            "North",
            "+East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "only",
            "East",
            "South",
            "+East +North +South -West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "only",
            "West",
            "South",
            "-East -North +South +West",
            "+Q1 +Q3 +(blank) +Q2~ +Q4~",
        ),
        (
            R,
            "toggle",
            "East",
            "North",
            "+East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "toggle",
            "East",
            "South",
            "-East -North -South +West",
            "+Q1 +Q3 +Q2~ +Q4~ +(blank)~",
        ),
        (
            R,
            "only",
            "North",
            "North",
            "-East +North -South -West",
            "+Q1 +Q2 +Q4 +Q3~ +(blank)~",
        ),
        (
            R,
            "toggle",
            "East",
            "South",
            "+East -North +South -West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "all",
            "",
            "",
            "+East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "only",
            "North",
            "West",
            "-East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "only",
            "East",
            "North",
            "+East +North -South -West",
            "+Q1 +Q2 +Q4 +Q3~ +(blank)~",
        ),
        (
            R,
            "only",
            "North",
            "North",
            "-East +North -South -West",
            "+Q1 +Q2 +Q4 +Q3~ +(blank)~",
        ),
        (
            R,
            "toggle",
            "East",
            "East",
            "+East +North -South -West",
            "+Q1 +Q2 +Q4 +Q3~ +(blank)~",
        ),
        (
            R,
            "toggle",
            "North",
            "North",
            "+East -North -South -West",
            "+Q2 +Q4 +Q1~ +Q3~ +(blank)~",
        ),
        // The last one taken off leaves them all on.
        (
            R,
            "toggle",
            "East",
            "East",
            "+East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "toggle",
            "East",
            "East",
            "-East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
        (
            R,
            "toggle",
            "North",
            "North",
            "-East -North +South +West",
            "+Q1 +Q3 +(blank) +Q2~ +Q4~",
        ),
        (
            R,
            "toggle",
            "East",
            "South",
            "+East +North -South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)~",
        ),
        (
            R,
            "all",
            "",
            "",
            "+East +North +South +West",
            "+Q1 +Q2 +Q3 +Q4 +(blank)",
        ),
    ];
    const VISIBLE: [&[u32]; 19] = [
        &[4, 5, 6, 7, 8, 9, 11],
        &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[2, 3, 4, 5, 6, 7, 10, 11],
        &[4, 5, 8, 9, 11],
        &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[8, 9],
        &[2, 3, 10],
        &[4, 5, 6, 7, 11],
        &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[2, 3, 4, 5, 8, 9, 10, 11],
        &[2, 3, 6, 7, 10],
        &[2, 3, 10],
        &[2, 3, 6, 7, 10],
        &[6, 7],
        &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[2, 3, 4, 5, 8, 9, 10, 11],
        &[4, 5, 8, 9, 11],
        &[2, 3, 6, 7, 8, 9, 10],
        &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    ];

    fn step(book: &mut Book, (cache, how, from, to, ..): &Step) {
        let what = match *how {
            "all" => SlicerPick::All,
            "only" => SlicerPick::Only(run(book, cache, from, to)),
            _ => SlicerPick::Toggle(run(book, cache, from, to)),
        };
        pick(book, cache, &what);
    }

    fn rows(book: &Book, sheet: SheetId) -> Vec<u32> {
        (2..=11)
            .filter(|r| !book.is_row_hidden(sheet, r - 1))
            .collect()
    }

    #[test]
    fn a_table_s_slicers_do_what_excel_s_do() {
        let (mut book, sheet) = table();
        for (s, visible) in STEPS.iter().zip(VISIBLE) {
            step(&mut book, s);
            assert_eq!(shown(&book, R), s.4, "{s:?}");
            assert_eq!(shown(&book, Q), s.5, "{s:?}");
            assert_eq!(rows(&book, sheet), visible, "{s:?}");
        }
        // An item with no data can be chosen, which leaves no rows; the
        // items the other slicer's filter leaves none of go last.
        step(&mut book, &(R, "only", "North", "North", "", ""));
        step(&mut book, &(Q, "only", "Q3", "Q3", "", ""));
        assert_eq!(shown(&book, R), "-South -West -East~ +North~");
        assert_eq!(shown(&book, Q), "-Q1 -Q2 -Q4 +Q3~ -(blank)~");
        assert!(rows(&book, sheet).is_empty());
        step(&mut book, &(Q, "only", "Q1", "Q1", "", ""));
        assert_eq!(shown(&book, R), "+North -South -West -East~");
        assert_eq!(rows(&book, sheet), [2]);
        // The table's filter is the slicer's, whoever set it.
        let table = &book.tables()[0];
        assert_eq!(table.filter.as_ref().unwrap().columns.len(), 2);
        let scope = FilterScope::Table("Sales".into());
        let blanks = ColumnFilter::values(Vec::new(), true);
        book.set_column_filter_in(sheet, &scope, 0, None);
        book.set_column_filter_in(sheet, &scope, 2, Some(blanks));
        assert_eq!(shown(&book, Q), "-Q1 -Q2 -Q3 -Q4 +(blank)");
        assert_eq!(shown(&book, R), "+South +East~ +North~ +West~");
    }

    #[test]
    fn a_pivot_table_s_slicers_do_what_excel_s_do() {
        let mut book = pivots();
        let sheet = book.sheet_by_name("Pivot").unwrap();
        for s in &STEPS {
            step(&mut book, s);
            assert_eq!(shown(&book, R), s.4, "{s:?}");
            assert_eq!(shown(&book, Q), s.5, "{s:?}");
        }
        let cell = |book: &Book, at: &str| book.display(sheet, at.parse().unwrap());
        // Region is on no area of Two, and filters it all the same.
        step(&mut book, &(R, "only", "North", "North", "", ""));
        assert_eq!(cell(&book, "B5").as_deref(), Some("230"));
        assert_eq!(cell(&book, "F6").as_deref(), Some("12"));
        // Quarter filters One alone, and items another table still has data
        // for have data.
        step(&mut book, &(Q, "toggle", "Q1", "Q1", "", ""));
        assert_eq!(cell(&book, "B5").as_deref(), Some("110"));
        assert_eq!(cell(&book, "F6").as_deref(), Some("12"));
        assert_eq!(shown(&book, R), "-East +North -South -West");
        // Its slicer deleted, the filter of a field on no area goes; the
        // cache goes with its last slicer.
        let of = |book: &Book, cache: &str| {
            let found = book.slicers().find(|(_, _, s)| s.cache == cache);
            found.map(|(sheet, id, _)| (sheet, id))
        };
        let (on, id) = of(&book, Q).unwrap();
        assert_eq!(book.remove_slicer(on, id), [0]);
        refresh(&mut book);
        assert_eq!(cell(&book, "B5").as_deref(), Some("230"));
        assert!(book.slicer_cache(Q).is_none());
        // A field on the rows stays filtered without its slicer.
        let (on, id) = of(&book, R).unwrap();
        assert_eq!(book.remove_slicer(on, id), [0, 1]);
        refresh(&mut book);
        assert_eq!(cell(&book, "B5").as_deref(), Some("230"));
        assert_eq!(cell(&book, "F7").as_deref(), Some("57"));
    }

    #[test]
    fn a_report_filter_and_its_slicer_show_the_same() {
        let mut book = pivots();
        step(&mut book, &(R, "only", "North", "North", "", ""));
        book.arrange_pivot(0, |p| {
            p.rows.clear();
            p.filters.push((0, None));
        });
        refresh(&mut book);
        assert_eq!(shown(&book, R), "-East +North -South -West");
        step(&mut book, &(R, "toggle", "South", "South", "", ""));
        let field = |book: &Book| {
            let p = &book.pivot_tables()[0];
            (p.filters[0].1.clone(), p.fields[0].multiple)
        };
        assert_eq!(field(&book), (None, true), "(Multiple Items)");
        step(&mut book, &(R, "only", "South", "South", "", ""));
        assert_eq!(field(&book), (Some("South".to_owned()), false));
        assert_eq!(shown(&book, R), "-East -North +South -West");
        step(&mut book, &(R, "all", "", "", "", ""));
        assert_eq!(field(&book), (None, false));
        assert_eq!(shown(&book, R), "+East +North +South +West");
    }

    #[test]
    fn a_slicer_can_be_connected_to_the_tables_of_its_cache() {
        let mut book = pivots();
        assert_eq!(book.slicer_pivots(R), [0, 1]);
        assert_eq!(book.slicer_connections(Q), [0, 1]);
        step(&mut book, &(R, "only", "North", "North", "", ""));
        // Taken off both, it keeps its items, and filters a table it is
        // put on again as it was left.
        book.connect_slicer(R, 1, false);
        book.connect_slicer(R, 0, false);
        assert_eq!(shown(&book, R), "-East +North -South -West");
        pick(&mut book, R, &SlicerPick::Only(0..=0));
        assert_eq!(shown(&book, R), "+East -North -South -West");
        book.connect_slicer(R, 1, true);
        assert_eq!(
            book.pivot_tables()[1].fields[0].hidden,
            ["North", "South", "West"]
        );
        // A table taken out leaves its slicers their items.
        book.remove_pivot_table(1);
        assert_eq!(shown(&book, R), "+East -North -South -West");
        // One reading other data is not offered.
        book.arrange_pivot(0, |p| p.cache_part = Some("other".to_owned()));
        assert_eq!(book.slicer_connections(Q), [0]);
    }

    #[test]
    fn slicers_go_with_what_they_filter() {
        let (mut book, sheet) = table();
        let count = |book: &Book| (book.slicers().count(), book.slicer_caches().len());
        // The column's new heading is the field's name.
        book.set_input(sheet, "A1".parse().unwrap(), "Area")
            .unwrap();
        let mut table = book.tables()[0].clone();
        table.columns[0].name = "Area".to_owned();
        book.set_tables(vec![table]);
        assert!(book.settle_slicers());
        assert_eq!(book.slicer_caches()[0].field, "Area");
        assert!(!book.settle_slicers());
        // Deleting a column takes its slicer; undoing it brings it back.
        let edit = crate::LineEdit {
            axis: crate::Axis::Cols,
            start: 2,
            count: 1,
            insert: false,
        };
        let undo = book.edit_lines(sheet, edit).unwrap();
        assert_eq!(count(&book), (1, 1));
        book.undo_lines(undo);
        assert_eq!(count(&book), (2, 2));
        // A copy of the sheet has no table, and no slicers.
        book.duplicate_sheet(sheet).unwrap();
        assert_eq!(count(&book), (2, 2));
        book.remove_table("Sales");
        assert!(book.settle_slicers());
        assert_eq!(count(&book), (0, 0));
    }

    #[test]
    fn slicers_and_caches_are_named_as_excel_names_them() {
        let (mut book, sheet) = table();
        let id = book
            .add_table_slicer(sheet, anchor(), "Sales", "region")
            .unwrap();
        let second = book.slicer(sheet, id).unwrap();
        assert_eq!((&*second.name, &*second.cache), ("Region 1", R));
        assert_eq!(second.caption, "Region");
        assert_eq!(book.drawing(sheet, id).unwrap().name, "Region 1");
        assert!(book.remove_slicer(sheet, id).is_empty());
        assert!(book.slicer_cache(R).is_some(), "the other slicer has it");
        assert_eq!(
            book.fresh_cache_name("Slicer_", "Unit price ($)"),
            "Slicer_Unit_price____"
        );
        assert_eq!(book.fresh_cache_name("Slicer_", "region"), "Slicer_region1");
    }

    #[test]
    fn a_cache_s_settings_order_and_mark_its_items() {
        let (mut book, _) = table();
        step(&mut book, &(R, "only", "North", "North", "", ""));
        let set = |book: &mut Book, change: &dyn Fn(&mut SlicerCache)| {
            book.change_slicer_cache(Q, |c| change(c));
            shown(book, Q)
        };
        assert_eq!(
            set(&mut book, &|c| c.cross = SlicerCross::InPlace),
            "+Q1 +Q2 +Q3~ +Q4 +(blank)~"
        );
        assert_eq!(
            set(&mut book, &|c| c.cross = SlicerCross::None),
            "+Q1 +Q2 +Q3 +Q4 +(blank)"
        );
        assert_eq!(
            set(&mut book, &|c| c.descending = true),
            "+Q4 +Q3 +Q2 +Q1 +(blank)"
        );
        assert_eq!(set(&mut book, &|c| c.hide_no_data = true), "+Q4 +Q2 +Q1");
        // Items a hidden button stands for are not lost by a click.
        step(&mut book, &(Q, "toggle", "Q1", "Q1", "", ""));
        step(&mut book, &(R, "all", "", "", "", ""));
        assert_eq!(shown(&book, Q), "+Q4 +Q3 +Q2 -Q1 +(blank)");
        // A list with every item in it orders them.
        let list = ["q3", "q1", "q4", "q2"].map(str::to_owned).to_vec();
        let order = |book: &Book| -> Vec<String> {
            let items = book.slicer_items(Q, std::slice::from_ref(&list));
            items.into_iter().map(|i| i.label).collect()
        };
        book.change_slicer_cache(Q, |c| c.descending = false);
        assert_eq!(order(&book), ["Q3", "Q1", "Q4", "Q2", "(blank)"]);
        book.change_slicer_cache(Q, |c| c.custom_lists = false);
        assert_eq!(order(&book), ["Q1", "Q2", "Q3", "Q4", "(blank)"]);
    }
}
