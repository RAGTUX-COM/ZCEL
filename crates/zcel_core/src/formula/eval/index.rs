//! Indexes over the cells of ranges that lookups and criteria search, so
//! that the 200th `VLOOKUP(x, A:B, 2, FALSE)` over the same column finds
//! its row in a few steps instead of comparing every cell again.
//!
//! An index maps each value in a range to the positions holding it, in
//! order, so the first match, the last match, how many match and which
//! all match are cheap. Its values are sorted, so nearest-match searches,
//! comparisons such as `">=5"` and wildcard patterns starting with fixed
//! text find their cells by binary search too. The [`LookupCache`] keeps
//! indexes between evaluations; whoever owns the cells tells it which
//! cells changed, and it drops every index over them.

use std::cmp::Ordering;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use super::criteria::{
    Criterion, Glob, Order, Span, Unequal, Wanted, glob_match_folded, glob_prefix, text_as_number,
};
use super::ets::EtsCache;
use super::fold::{FoldedText, cmp_text, fold_hash, with_folded};
use super::groupby::GroupCache;
use super::{CellSource, compare_numbers, is_out};
use crate::{CellRange, CellRef, CellValue, SheetId};

/// Ranges with fewer cells than this are searched cell by cell: an index
/// would save next to nothing.
pub(super) const MIN_INDEXED_CELLS: u64 = 64;

/// Most ranges the cache remembers, indexed or only seen once.
const MAX_ENTRIES: usize = 64;

/// Most positions all indexes together hold, about 12 bytes each (16 for
/// text once a search wants it in order).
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
    /// The series FORECAST.ETS fitted last.
    ets: EtsCache,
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
        self.ets.invalidate(|s, r| s == sheet && overlaps(r, range));
        let entries = self.entries.get_mut().unwrap_or_else(|e| e.into_inner());
        if !entries.bounds.is_some_and(|b| overlaps(b, range)) {
            return;
        }
        entries.remove(|e| e.sheet == sheet && overlaps(e.range, range));
    }

    /// Forgets what is known about the ranges of a sheet.
    pub fn invalidate_sheet(&mut self, sheet: SheetId) {
        self.groups.invalidate_sheet(sheet);
        self.ets.invalidate(|s, _| s == sheet);
        self.entries
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .remove(|e| e.sheet == sheet);
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.groups.clear();
        self.ets.clear();
        *self.entries.get_mut().unwrap_or_else(|e| e.into_inner()) = Entries::default();
    }

    /// The series FORECAST.ETS fitted last.
    pub(super) fn ets(&self) -> &EtsCache {
        &self.ets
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
        // A formula that has had its room is given no more cells, and what
        // it makes of none is not to be kept for others.
        if is_out() {
            return None;
        }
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
    /// Positions of errors and pictures, which no key here matches.
    errors: Vec<u32>,
    /// Positions of every filled cell, in order, for the approximate
    /// lookups that pass over empty cells; worked out the first time one
    /// wants it.
    filled: OnceLock<Vec<u32>>,
    /// Text cells that read as numbers, by that number, for criteria;
    /// worked out the first time a criterion wants a number.
    numeric_text: OnceLock<(Vec<f64>, Vec<u32>)>,
    /// Text cells by text ignoring case, then position, for nearest
    /// matches, comparisons and patterns; worked out the first time one
    /// wants it.
    text_order: OnceLock<Vec<u32>>,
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
        let mut errors = Vec::new();
        cells.for_each_cell(sheet, range, &mut |at, v| {
            let p = position(at);
            match v {
                CellValue::Number(n) => numbers.push((*n + 0., p)),
                CellValue::Text(t) => texts.push((fold_hash(t), p)),
                CellValue::Bool(b) => bools[usize::from(*b)].push(p),
                CellValue::Error(_) | CellValue::Picture(_) => errors.push(p),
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
            errors,
            filled: OnceLock::new(),
            numeric_text: OnceLock::new(),
            text_order: OnceLock::new(),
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
            + self.errors.len()
    }

    /// The positions of every filled cell, in order.
    pub fn filled(&self) -> &[u32] {
        self.filled.get_or_init(|| {
            let mut out = [
                &self.text_positions[..],
                &self.number_positions,
                &self.bools[0],
                &self.bools[1],
                &self.errors,
            ]
            .concat();
            put_in_order(&mut out, self.area());
            out
        })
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
    /// Lookups match numbers exactly, unlike criteria, which compare them
    /// to 15 digits.
    pub fn find(&self, cells: &dyn CellSource, key: Key, last: bool) -> Option<u32> {
        let runs = match key {
            Key::Number(n) => vec![self.exactly(n)],
            _ => self.runs(cells, key),
        };
        pick(&runs, last)
    }

    /// The positions of the numbers exactly equal to `n`, in order.
    fn exactly(&self, n: f64) -> &[u32] {
        let start = self.numbers.partition_point(|v| *v < n);
        let end = start + self.numbers[start..].partition_point(|v| *v <= n);
        &self.number_positions[start..end]
    }

    /// The cells an equality criterion for `key` matches: for a number,
    /// text that reads as it as well.
    fn equal<'a>(&'a self, cells: &dyn CellSource, key: Key) -> Selection<'a> {
        let mut runs = self.runs(cells, key);
        if let Key::Number(n) = key {
            let (values, positions) = self.numeric_text.get_or_init(|| self.numeric_texts(cells));
            runs.extend(number_runs(values, positions, n));
        }
        Selection {
            index: self,
            runs,
            ordered: true,
            pattern: None,
            part: None,
        }
    }

    /// The cells a criterion passes, when the index can find them: an
    /// equality, a comparison, or a wildcard pattern starting with fixed
    /// text. `None` for criteria that blanks or cells of several kinds may
    /// pass, which are tested cell by cell.
    pub fn select<'a>(
        &'a self,
        cells: &dyn CellSource,
        criterion: &'a Criterion,
    ) -> Option<Selection<'a>> {
        if let Some(wanted) = criterion.wanted() {
            let key = match wanted {
                Wanted::Number(n) => Key::Number(n),
                Wanted::Text(t) => Key::Text(t),
                Wanted::Bool(b) => Key::Bool(b),
            };
            return Some(self.equal(cells, key));
        }
        let (part, range, pattern) = match criterion.span()? {
            Span::Numbers(order, n) => {
                let range = ordered_range(&self.numbers, order, |v| compare_numbers(*v, n));
                (Part::Numbers, range, None)
            }
            Span::Texts(order, pattern) => {
                let texts = self.text_order(cells);
                let range =
                    ordered_range(texts, order, |p| pattern.cmp_text(self.text_at(cells, *p)));
                (Part::Texts, range, None)
            }
            Span::Bools(order, b) => {
                let runs = [false, true]
                    .into_iter()
                    .filter(|x| order.holds(x.cmp(&b)))
                    .map(|x| &self.bools[usize::from(x)][..])
                    .collect();
                return Some(Selection {
                    index: self,
                    runs,
                    ordered: true,
                    pattern: None,
                    part: None,
                });
            }
            Span::Pattern(pattern) => (Part::Texts, self.prefixed(cells, pattern)?, Some(pattern)),
        };
        Some(self.part_selection(cells, part, range, pattern))
    }

    /// The cells at `range` of the numbers or texts in order.
    fn part_selection<'a>(
        &'a self,
        cells: &dyn CellSource,
        part: Part,
        range: Range<usize>,
        pattern: Option<&'a [Glob]>,
    ) -> Selection<'a> {
        let positions = match part {
            Part::Numbers => &self.number_positions[..],
            Part::Texts => self.text_order(cells),
        };
        Selection {
            index: self,
            runs: vec![&positions[range.clone()]],
            ordered: false,
            pattern,
            part: Some((part, range)),
        }
    }

    /// How many cells a `<>` criterion fails: the index's cells equal to
    /// its value (numbers only for a number), or matching its pattern.
    pub fn count_failing(&self, cells: &dyn CellSource, unequal: Unequal) -> Option<usize> {
        let selection = match unequal {
            Unequal::Number(n) => self.runs_of(cells, Key::Number(n)),
            Unequal::Text(t) => self.runs_of(cells, Key::Text(t)),
            Unequal::Bool(b) => self.runs_of(cells, Key::Bool(b)),
            Unequal::Pattern(pattern) => {
                let range = self.prefixed(cells, pattern)?;
                self.part_selection(cells, Part::Texts, range, Some(pattern))
            }
        };
        Some(selection.count(cells))
    }

    /// The cells holding a value equal to `key`, of its kind.
    fn runs_of<'a>(&'a self, cells: &dyn CellSource, key: Key) -> Selection<'a> {
        Selection {
            index: self,
            runs: self.runs(cells, key),
            ordered: true,
            pattern: None,
            part: None,
        }
    }

    /// Where in the text order the texts starting with the fixed text
    /// `pattern` starts with are; `None` when it starts with a wildcard,
    /// and every text would have to be tried.
    fn prefixed(&self, cells: &dyn CellSource, pattern: &[Glob]) -> Option<Range<usize>> {
        let prefix = glob_prefix(pattern);
        if prefix.is_empty() {
            return None;
        }
        let texts = self.text_order(cells);
        let folded = FoldedText::from_lower(prefix);
        // Text below the prefix, then text starting with it.
        let start = texts.partition_point(|p| folded.cmp_text(self.text_at(cells, *p)).is_lt());
        let len = texts[start..]
            .partition_point(|p| starts_with_folded(self.text_at(cells, *p), folded.as_str()));
        Some(start..start + len)
    }

    /// Where a wildcard pattern first matches (or last, when `last`), when
    /// it starts with fixed text: `None` when it starts with a wildcard.
    pub fn find_pattern(
        &self,
        cells: &dyn CellSource,
        pattern: &[Glob],
        last: bool,
    ) -> Option<Option<u32>> {
        let range = self.prefixed(cells, pattern)?;
        let matching = self.text_order(cells)[range]
            .iter()
            .copied()
            .filter(|p| glob_match_folded(pattern, self.text_at(cells, *p)));
        Some(if last { matching.max() } else { matching.min() })
    }

    /// Where a nearest-match search for `key` lands, the way XLOOKUP's
    /// and XMATCH's linear searches go: an equal value, or else the
    /// closest below it (`below`) or above it, numbers matching exactly
    /// and ordering before text, text (ignoring case) before booleans,
    /// errors and blanks left out. Of several equally close values, the
    /// first, or the last when `last`. The same as going through every
    /// cell keeping the closest.
    pub fn nearest(
        &self,
        cells: &dyn CellSource,
        key: Key,
        below: bool,
        last: bool,
    ) -> Option<u32> {
        if let Some(found) = self.nearest_of_kind(cells, key, below, last) {
            return Some(found);
        }
        // Else the closest value of the kinds past it.
        let kinds: &[Kind] = match (key, below) {
            (Key::Number(_), true) | (Key::Bool(_), false) => &[],
            (Key::Text(_), true) => &[Kind::Number],
            (Key::Bool(_), true) => &[Kind::Text, Kind::Number],
            (Key::Number(_), false) => &[Kind::Text, Kind::Bool],
            (Key::Text(_), false) => &[Kind::Bool],
        };
        kinds
            .iter()
            .find_map(|kind| self.extreme(cells, *kind, below, last))
    }

    /// [`Self::nearest`] among the values of the key's own kind.
    fn nearest_of_kind(
        &self,
        cells: &dyn CellSource,
        key: Key,
        below: bool,
        last: bool,
    ) -> Option<u32> {
        // Below, the last value at most the key; above, the first at
        // least it. `ord` orders the value at a place against the key.
        let edge = |len: usize, ord: &dyn Fn(usize) -> Ordering| -> Option<usize> {
            let (mut lo, mut hi) = (0, len);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let o = ord(mid);
                if (below && o.is_le()) || (!below && o.is_lt()) {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if below {
                lo.checked_sub(1)
            } else {
                (lo < len).then_some(lo)
            }
        };
        match key {
            Key::Number(n) => {
                let values = &self.numbers;
                let i = edge(values.len(), &|i| {
                    values[i].partial_cmp(&n).unwrap_or(Ordering::Equal)
                })?;
                pick(&[self.exactly(values[i])], last)
            }
            Key::Bool(b) => {
                // The closest first.
                let order: &[bool] = match (below, b) {
                    (true, true) => &[true, false],
                    (false, false) => &[false, true],
                    (true, false) => &[false],
                    (false, true) => &[true],
                };
                let run = order
                    .iter()
                    .map(|x| &self.bools[usize::from(*x)][..])
                    .find(|r| !r.is_empty())?;
                pick(&[run], last)
            }
            Key::Text(t) => {
                let texts = self.text_order(cells);
                let i = edge(texts.len(), &|i| t.cmp_text(self.text_at(cells, texts[i])))?;
                pick(&[self.same_text(cells, i)], last)
            }
        }
    }

    /// The text positions holding the text at place `i` of the text
    /// order, ignoring case: a run in position order.
    fn same_text(&self, cells: &dyn CellSource, i: usize) -> &[u32] {
        let texts = self.text_order(cells);
        let found = self.text_at(cells, texts[i]);
        let same = |p: &u32| cmp_text(self.text_at(cells, *p), found);
        let start = texts.partition_point(|p| same(p).is_lt());
        let end = texts.partition_point(|p| same(p).is_le());
        &texts[start..end]
    }

    /// Where the largest value of a kind is (`largest`), or the smallest;
    /// of several, the first or the last.
    fn extreme(
        &self,
        cells: &dyn CellSource,
        kind: Kind,
        largest: bool,
        last: bool,
    ) -> Option<u32> {
        match kind {
            Kind::Number => {
                let v = if largest {
                    self.numbers.last()
                } else {
                    self.numbers.first()
                };
                pick(&[self.exactly(*v?)], last)
            }
            Kind::Text => {
                let len = self.text_order(cells).len();
                let i = if largest { len.checked_sub(1)? } else { 0 };
                (len > 0).then(|| pick(&[self.same_text(cells, i)], last))?
            }
            Kind::Bool => {
                let order = if largest { [1, 0] } else { [0, 1] };
                let run = order
                    .iter()
                    .map(|b| &self.bools[*b][..])
                    .find(|r| !r.is_empty())?;
                pick(&[run], last)
            }
        }
    }

    /// The text of a text position, which an index never outlives.
    fn text_at<'c>(&self, cells: &'c dyn CellSource, p: u32) -> &'c str {
        self.text(cells, p).unwrap_or_default()
    }

    /// The text positions by text ignoring case, then position.
    fn text_order(&self, cells: &dyn CellSource) -> &[u32] {
        self.text_order.get_or_init(|| {
            let mut texts: Vec<(&str, u32)> = self
                .text_positions
                .iter()
                .map(|p| (self.text_at(cells, *p), *p))
                .collect();
            texts.sort_unstable_by(|a, b| cmp_text(a.0, b.0).then(a.1.cmp(&b.1)));
            texts.into_iter().map(|(_, p)| p).collect()
        })
    }

    /// How many cells the range has.
    fn area(&self) -> usize {
        self.range.rows() as usize * self.range.cols() as usize
    }

    /// The text cells that read as numbers, by number then position.
    fn numeric_texts(&self, cells: &dyn CellSource) -> (Vec<f64>, Vec<u32>) {
        let mut found: Vec<(f64, u32)> = self
            .text_positions
            .iter()
            .filter_map(|p| {
                Some((
                    text_as_number(self.text(cells, *p)?, cells.date_system())? + 0.,
                    *p,
                ))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().unzip()
    }
}

/// The kinds of value lookups order, in the order they sort in.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Number,
    Text,
    Bool,
}

/// The first position in some runs, each in order, or the last.
fn pick(runs: &[&[u32]], last: bool) -> Option<u32> {
    if last {
        runs.iter().filter_map(|r| r.last()).max().copied()
    } else {
        runs.iter().filter_map(|r| r.first()).min().copied()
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

/// The part of `values`, sorted, that orders against a value as `order`
/// wants; `ord` orders an entry against that value, agreeing with the sort.
fn ordered_range<T>(
    values: &[T],
    order: Order,
    ord: impl Fn(&T) -> Ordering,
) -> std::ops::Range<usize> {
    let below = || values.partition_point(|v| ord(v).is_lt());
    let at_most = || values.partition_point(|v| ord(v).is_le());
    match order {
        Order::Lt => 0..below(),
        Order::Le => 0..at_most(),
        Order::Gt => at_most()..values.len(),
        Order::Ge => below()..values.len(),
    }
}

/// Whether text, ignoring case, starts with lower-cased `prefix`.
fn starts_with_folded(text: &str, prefix: &str) -> bool {
    with_folded(text, |chars| {
        prefix.chars().all(|p| chars.next() == Some(p))
    })
}

/// Cells an index picked out for a criterion: runs of positions, and
/// possibly a pattern the text at each must still match.
pub(super) struct Selection<'a> {
    index: &'a RangeIndex,
    runs: Vec<&'a [u32]>,
    /// Whether each run is in position order.
    ordered: bool,
    pattern: Option<&'a [Glob]>,
    /// The part of the index's numbers or texts in order that the one
    /// run is, when it is one.
    part: Option<(Part, Range<usize>)>,
}

/// The values of an index kept in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Numbers,
    Texts,
}

impl<'a> Selection<'a> {
    /// The cells both pass, when that is quick to work out: two parts of
    /// the same values in order of the same index, such as `">=5"` and
    /// `"<10"` over one range.
    pub fn both(&self, other: &Self, cells: &dyn CellSource) -> Option<Selection<'a>> {
        let ((part, a), (other_part, b)) = (self.part.as_ref()?, other.part.as_ref()?);
        if !std::ptr::eq(self.index, other.index) || part != other_part {
            return None;
        }
        let pattern = match (self.pattern, other.pattern) {
            (Some(_), Some(_)) => return None,
            (p, q) => p.or(q),
        };
        let start = a.start.max(b.start);
        let range = start..a.end.min(b.end).max(start);
        Some(self.index.part_selection(cells, *part, range, pattern))
    }

    /// At most how many cells pass.
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.len()).sum()
    }

    fn passes(&self, cells: &dyn CellSource, p: u32) -> bool {
        self.pattern
            .is_none_or(|g| glob_match_folded(g, self.index.text_at(cells, p)))
    }

    /// How many cells pass.
    pub fn count(&self, cells: &dyn CellSource) -> usize {
        match self.pattern {
            None => self.len(),
            Some(_) => self
                .runs
                .iter()
                .flat_map(|r| r.iter())
                .filter(|p| self.passes(cells, **p))
                .count(),
        }
    }

    /// The positions of the cells that pass, in order.
    pub fn positions(&self, cells: &dyn CellSource) -> Vec<u32> {
        let mut out: Vec<u32> = match self.pattern {
            None => self.runs.concat(),
            Some(_) => self
                .runs
                .iter()
                .flat_map(|r| r.iter())
                .copied()
                .filter(|p| self.passes(cells, *p))
                .collect(),
        };
        if !self.ordered || self.runs.len() > 1 {
            put_in_order(&mut out, self.index.area());
        }
        out
    }
}

/// Sorts distinct positions below `area`; when they are at least one in
/// 64 of the area, by marking them in a bit set, which is then no bigger
/// than they are and quicker than sorting.
pub(super) fn put_in_order(positions: &mut [u32], area: usize) {
    if positions.len() < 2 {
        return;
    }
    if positions.len().saturating_mul(64) < area {
        positions.sort_unstable();
        return;
    }
    let mut bits = vec![0u64; area.div_ceil(64)];
    for &p in positions.iter() {
        bits[p as usize / 64] |= 1 << (p % 64);
    }
    let mut i = 0;
    for (w, mut word) in bits.into_iter().enumerate() {
        while word != 0 {
            positions[i] = w as u32 * 64 + word.trailing_zeros();
            i += 1;
            word &= word - 1;
        }
    }
}

/// Of the cells criteria picked out, keyed by criterion, the fewest: one
/// criterion's, or two criteria's together where [`Selection::both`] can
/// tell, keyed by the first.
pub(super) fn fewest<'a, K: Copy>(
    selections: Vec<(K, Selection<'a>)>,
    cells: &dyn CellSource,
) -> Option<(K, Selection<'a>)> {
    let mut together = Vec::new();
    for (i, (k, a)) in selections.iter().enumerate() {
        for (_, b) in &selections[i + 1..] {
            if let Some(both) = a.both(b, cells) {
                together.push((*k, both));
            }
        }
    }
    selections
        .into_iter()
        .chain(together)
        .min_by_key(|(_, s)| s.len())
}
