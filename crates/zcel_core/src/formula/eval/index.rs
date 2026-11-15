//! Indexes over the cells of ranges that lookups and criteria search, so
//! that the 200th `VLOOKUP(x, A:B, 2, FALSE)` over the same column finds
//! its row in a few steps instead of comparing every cell again.
//!
//! An index maps each value in a range to the positions holding it, in
//! order, so the first match, the last match, how many match and which
//! all match are cheap. The [`LookupCache`] keeps indexes between
//! evaluations; whoever owns the cells tells it which cells changed, and
//! it drops every index over them.

use std::cmp::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use super::criteria::text_as_number;
use super::fold::{FoldedText, fold_hash};
use super::groupby::GroupCache;
use super::{CellSource, compare_numbers};
use crate::{CellRange, CellRef, CellValue, SheetId};

/// Ranges with fewer cells than this are searched cell by cell: an index
/// would save next to nothing.
pub(super) const MIN_INDEXED_CELLS: u64 = 64;

/// Most ranges the cache remembers, indexed or only seen once.
const MAX_ENTRIES: usize = 64;

/// Most positions all indexes together hold, about 12 bytes each.
const MAX_POSITIONS: usize = 1 << 22;

/// Indexes over ranges of cells, kept between evaluations.
///
/// A range gets an index the second time it is searched, so a range
/// searched once costs no more than the search; entries beyond the limits
/// go least recently used first.
///
/// The owner of the cells must call [`LookupCache::invalidate`] (or one of
/// its wider forms) whenever the value a cell shows changes, before
/// anything is evaluated again; indexes are never checked against the
/// cells. Those calls take `&mut self` and cost one comparison for a cell
/// outside every indexed range.
///
/// Lookups during evaluation take `&self`, from several threads at once
/// when a batch of formulas is evaluated together: the cache is behind a
/// lock held only to find or store an entry, never while an index is
/// built or searched, and it hands out indexes as `Arc`s that stay valid
/// while it changes.
#[derive(Default)]
pub struct LookupCache {
    entries: Mutex<Entries>,
    /// The groupings of GROUPBY and PIVOTBY, dropped as indexes are.
    groups: GroupCache,
}

/// A copy of a book starts with an empty cache rather than sharing one.
impl Clone for LookupCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for LookupCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("LookupCache");
        if let Ok(entries) = self.entries.try_lock() {
            out.field("entries", &entries.list.len())
                .field("positions", &entries.positions);
        }
        out.field("groups", &self.groups).finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct Entries {
    list: Vec<Entry>,
    /// The smallest range taking in every entry's range, whatever its
    /// sheet, so most changes are found to miss every entry at once.
    bounds: Option<CellRange>,
    /// Positions held by all indexes.
    positions: usize,
    /// Counts searches, to find the least recently used entry.
    clock: u64,
}

#[derive(Debug)]
struct Entry {
    sheet: SheetId,
    range: CellRange,
    slot: Slot,
    used: u64,
}

#[derive(Debug)]
enum Slot {
    /// Searched once since it last changed.
    Seen,
    Indexed(Arc<RangeIndex>),
    /// Too big to index; searched cell by cell until it changes.
    Unindexable,
}

impl LookupCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets what is known about ranges holding `at`, whose value changed.
    pub fn invalidate(&mut self, sheet: SheetId, at: CellRef) {
        self.invalidate_range(sheet, CellRange::single(at));
    }

    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Forgets what is known about ranges overlapping `range`.
    pub fn invalidate_range(&mut self, sheet: SheetId, range: CellRange) {
        self.groups.invalidate_range(sheet, range);
        let entries = self.entries.get_mut().unwrap_or_else(|e| e.into_inner());
        if !entries.bounds.is_some_and(|b| overlaps(b, range)) {
            return;
        }
        entries.remove(|e| e.sheet == sheet && overlaps(e.range, range));
    }

    /// Forgets what is known about the ranges of a sheet.
    pub fn invalidate_sheet(&mut self, sheet: SheetId) {
        self.groups.invalidate_sheet(sheet);
        self.entries
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .remove(|e| e.sheet == sheet);
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.groups.clear();
        *self.entries.get_mut().unwrap_or_else(|e| e.into_inner()) = Entries::default();
    }

    /// The groupings of GROUPBY and PIVOTBY.
    pub(super) fn groups(&self) -> &GroupCache {
        &self.groups
    }

    /// How many ranges have an index.
    #[cfg(test)]
    pub(crate) fn indexes(&self) -> usize {
        let entries = self.lock();
        let indexed = |e: &&Entry| matches!(e.slot, Slot::Indexed(_));
        entries.list.iter().filter(indexed).count()
    }

    /// The index over `range` of `sheet`: the one kept, or one made by
    /// `build` when the range was searched before. `None` the first time,
    /// and for ranges too big to index (`build` giving `None`).
    pub(super) fn index(
        &self,
        sheet: SheetId,
        range: CellRange,
        build: impl FnOnce() -> Option<RangeIndex>,
    ) -> Option<Arc<RangeIndex>> {
        {
            let mut entries = self.lock();
            entries.clock += 1;
            let now = entries.clock;
            match entries.find(sheet, range) {
                Some(entry) => {
                    entry.used = now;
                    match &entry.slot {
                        Slot::Indexed(index) => return Some(index.clone()),
                        Slot::Unindexable => return None,
                        Slot::Seen => {}
                    }
                }
                None => {
                    entries.insert(Entry {
                        sheet,
                        range,
                        slot: Slot::Seen,
                        used: now,
                    });
                    return None;
                }
            }
        }
        // Building reads cells, which must not find the cache locked.
        // Threads that ask at the same moment each build one; the last
        // stored is kept, and all of them are right.
        let built = build().filter(|i| i.len() <= MAX_POSITIONS).map(Arc::new);
        let mut entries = self.lock();
        let len = built.as_ref().map_or(0, |i| i.len());
        let entry = entries.find(sheet, range)?;
        entry.slot = match &built {
            Some(index) => Slot::Indexed(index.clone()),
            None => Slot::Unindexable,
        };
        entries.positions += len;
        entries.evict();
        built
    }
}

impl Entries {
    fn find(&mut self, sheet: SheetId, range: CellRange) -> Option<&mut Entry> {
        self.list
            .iter_mut()
            .find(|e| e.sheet == sheet && e.range == range)
    }

    fn insert(&mut self, entry: Entry) {
        self.bounds = Some(match self.bounds {
            Some(b) => union(b, entry.range),
            None => entry.range,
        });
        self.list.push(entry);
        self.evict();
    }

    /// Drops the least recently used entries until within the limits.
    fn evict(&mut self) {
        while self.list.len() > MAX_ENTRIES
            || (self.positions > MAX_POSITIONS && self.list.len() > 1)
        {
            let Some(oldest) = self
                .list
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.used)
                .map(|(i, _)| i)
            else {
                return;
            };
            let gone = self.list.swap_remove(oldest);
            self.positions -= gone.positions();
        }
    }

    fn remove(&mut self, gone: impl Fn(&Entry) -> bool) {
        let before = self.list.len();
        self.list.retain(|e| !gone(e));
        if self.list.len() == before {
            return;
        }
        self.positions = self.list.iter().map(Entry::positions).sum();
        self.bounds = self.list.iter().map(|e| e.range).reduce(union);
    }
}

impl Entry {
    fn positions(&self) -> usize {
        match &self.slot {
            Slot::Indexed(index) => index.len(),
            Slot::Seen | Slot::Unindexable => 0,
        }
    }
}

fn overlaps(a: CellRange, b: CellRange) -> bool {
    a.start.row <= b.end.row
        && b.start.row <= a.end.row
        && a.start.col <= b.end.col
        && b.start.col <= a.end.col
}

fn union(a: CellRange, b: CellRange) -> CellRange {
    CellRange::new(
        CellRef::new(a.start.row.min(b.start.row), a.start.col.min(b.start.col)),
        CellRef::new(a.end.row.max(b.end.row), a.end.col.max(b.end.col)),
    )
}

/// A value to find in an index.
#[derive(Debug, Clone, Copy)]
pub(super) enum Key<'a> {
    Number(f64),
    Text(&'a FoldedText),
    Bool(bool),
}

/// The values of a range of cells, each with the positions holding it. A
/// position counts cells row by row from the range's start.
#[derive(Debug)]
pub(super) struct RangeIndex {
    sheet: SheetId,
    range: CellRange,
    /// Text cells by [`fold_hash`] of their text, then position.
    text_hashes: Vec<u64>,
    text_positions: Vec<u32>,
    /// Hashes shared by texts that differ, which are checked one by one.
    collisions: Vec<u64>,
    /// Number cells by value (`-0` as `0`), then position.
    numbers: Vec<f64>,
    number_positions: Vec<u32>,
    /// Positions of `FALSE` and of `TRUE`.
    bools: [Vec<u32>; 2],
    /// Text cells that read as numbers, by that number, for criteria;
    /// worked out the first time a criterion wants a number.
    numeric_text: OnceLock<(Vec<f64>, Vec<u32>)>,
}

impl RangeIndex {
    /// Indexes the cells of `range`; `None` when it has too many cells for
    /// positions to count.
    pub fn build(cells: &dyn CellSource, sheet: SheetId, range: CellRange) -> Option<Self> {
        let area = u64::from(range.rows()) * u64::from(range.cols());
        if area > u64::from(u32::MAX) {
            return None;
        }
        let position = |at: CellRef| -> u32 {
            (at.row - range.start.row) * range.cols() + (at.col - range.start.col)
        };
        let mut texts: Vec<(u64, u32)> = Vec::new();
        let mut numbers: Vec<(f64, u32)> = Vec::new();
        let mut bools: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
        cells.for_each_cell(sheet, range, &mut |at, v| {
            let p = position(at);
            match v {
                CellValue::Number(n) => numbers.push((*n + 0., p)),
                CellValue::Text(t) => texts.push((fold_hash(t), p)),
                CellValue::Bool(b) => bools[usize::from(*b)].push(p),
                // Lookups and equality criteria never match errors.
                CellValue::Error(_) => {}
            }
        });
        // Each value's positions stay in order.
        texts.sort_unstable();
        numbers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut index = Self {
            sheet,
            range,
            text_hashes: texts.iter().map(|(h, _)| *h).collect(),
            text_positions: texts.iter().map(|(_, p)| *p).collect(),
            collisions: Vec::new(),
            numbers: numbers.iter().map(|(n, _)| *n).collect(),
            number_positions: numbers.iter().map(|(_, p)| *p).collect(),
            bools,
            numeric_text: OnceLock::new(),
        };
        index.collisions = index.find_collisions(cells);
        Some(index)
    }

    /// The hashes whose texts are not all the same, ignoring case.
    fn find_collisions(&self, cells: &dyn CellSource) -> Vec<u64> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.text_hashes.len() {
            let hash = self.text_hashes[i];
            let end = i + self.text_hashes[i..].partition_point(|h| *h == hash);
            if end - i > 1 {
                let first = self
                    .text(cells, self.text_positions[i])
                    .map(FoldedText::new);
                let same = first.is_some_and(|first| {
                    self.text_positions[i + 1..end]
                        .iter()
                        .all(|p| self.text(cells, *p).is_some_and(|t| first.eq(t)))
                });
                if !same {
                    out.push(hash);
                }
            }
            i = end;
        }
        out
    }

    /// How many positions the index holds.
    pub fn len(&self) -> usize {
        self.text_positions.len()
            + self.number_positions.len()
            + self.bools[0].len()
            + self.bools[1].len()
    }

    /// The cell at a position.
    pub fn cell(&self, p: u32) -> CellRef {
        let cols = self.range.cols();
        CellRef::new(
            self.range.start.row + p / cols,
            self.range.start.col + p % cols,
        )
    }

    fn text<'c>(&self, cells: &'c dyn CellSource, p: u32) -> Option<&'c str> {
        match cells.value(self.sheet, self.cell(p)) {
            Some(CellValue::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// The runs of positions holding a value equal to `key`, each run in
    /// order.
    fn runs<'a>(&'a self, cells: &dyn CellSource, key: Key) -> Vec<&'a [u32]> {
        match key {
            Key::Number(n) => number_runs(&self.numbers, &self.number_positions, n),
            Key::Bool(b) => vec![&self.bools[usize::from(b)][..]],
            Key::Text(text) => {
                let hash = fold_hash(text.as_str());
                let start = self.text_hashes.partition_point(|h| *h < hash);
                let end = start + self.text_hashes[start..].partition_point(|h| *h == hash);
                let run = &self.text_positions[start..end];
                let equal = |p: &u32| self.text(cells, *p).is_some_and(|t| text.eq(t));
                if run.is_empty() {
                    Vec::new()
                } else if self.collisions.binary_search(&hash).is_err() {
                    // Every text in the run is the same: check one.
                    if equal(&run[0]) {
                        vec![run]
                    } else {
                        Vec::new()
                    }
                } else {
                    run.split(|p| !equal(p)).filter(|r| !r.is_empty()).collect()
                }
            }
        }
    }

    /// The first position holding a value equal to `key`, or the last.
    pub fn find(&self, cells: &dyn CellSource, key: Key, last: bool) -> Option<u32> {
        let runs = self.runs(cells, key);
        if last {
            runs.iter().filter_map(|r| r.last()).max().copied()
        } else {
            runs.iter().filter_map(|r| r.first()).min().copied()
        }
    }

    /// Every position whose cell an equality criterion for `key` matches,
    /// in order: for a number, text that reads as it as well.
    pub fn matching(&self, cells: &dyn CellSource, key: Key) -> Vec<u32> {
        let mut runs = self.runs(cells, key);
        if let Key::Number(n) = key {
            let (values, positions) = self.numeric_text.get_or_init(|| self.numeric_texts(cells));
            runs.extend(number_runs(values, positions, n));
        }
        let mut out: Vec<u32> = runs.concat();
        if runs.len() > 1 {
            out.sort_unstable();
        }
        out
    }

    /// The text cells that read as numbers, by number then position.
    fn numeric_texts(&self, cells: &dyn CellSource) -> (Vec<f64>, Vec<u32>) {
        let mut found: Vec<(f64, u32)> = self
            .text_positions
            .iter()
            .filter_map(|p| Some((text_as_number(self.text(cells, *p)?)? + 0., *p)))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().unzip()
    }
}

/// The runs of `positions` whose values (sorted, each run of one value in
/// position order) equal `n` to 15 significant digits.
fn number_runs<'a>(values: &[f64], positions: &'a [u32], n: f64) -> Vec<&'a [u32]> {
    // Values equal to `n` lie within a relative 1e-14 of it; the window
    // is wider to be safe, and each value in it is checked.
    let slack = if n.is_finite() { n.abs() * 4e-14 } else { 0. };
    let (low, high) = (n - slack, n + slack);
    let start = values.partition_point(|v| *v < low);
    let end = start + values[start..].partition_point(|v| *v <= high);
    let mut runs = Vec::new();
    let mut i = start;
    while i < end {
        let v = values[i];
        let j = i + values[i..end].partition_point(|x| x.total_cmp(&v) == Ordering::Equal);
        if compare_numbers(v, n).is_eq() {
            runs.push(&positions[i..j]);
        }
        i = j;
    }
    runs
}
