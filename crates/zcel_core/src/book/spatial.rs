//! Finding the ranges that hold a cell without looking at every range.
//!
//! A sheet keeps several lists of ranges that the grid asks about for every
//! cell it draws: style and number format layers, merged cells, links and
//! rules. [`Indexed`] keeps such a list together with an index over it, so
//! the question "which items hold this cell, in list order" costs two
//! binary searches over what lies near the cell, however long the list is.
//!
//! The index is derived from the list and built when first asked, a tile
//! of rows at a time. Any change to the list goes through `DerefMut`, which
//! drops the index, so it can never disagree with the list.

use std::collections::HashMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use crate::{CellRange, CellRef, ConditionalRule, MAX_COLS, MAX_ROWS, ValidationRule};

/// Rows per tile, as a power of two. A tile is built the first time a cell
/// in it is asked about, from the ranges that reach it.
const TILE_SHIFT: u32 = 8;
const TILE_ROWS: u32 = 1 << TILE_SHIFT;

/// Ranges reaching more tiles than this, such as whole columns, are not
/// filed under every tile they reach but kept in one list that every tile
/// looks through when it is built.
const FILED_TILES: u32 = 4;

/// Range queries over more tiles than this go through the list instead,
/// which is quicker than building that many tiles.
const QUERIED_TILES: u32 = 16;

/// Something on a sheet that covers some ranges of cells.
pub(crate) trait Ranged {
    fn ranges(&self) -> &[CellRange];
}

impl<T> Ranged for (CellRange, T) {
    fn ranges(&self) -> &[CellRange] {
        std::slice::from_ref(&self.0)
    }
}

impl Ranged for CellRange {
    fn ranges(&self) -> &[CellRange] {
        std::slice::from_ref(self)
    }
}

impl Ranged for ValidationRule {
    fn ranges(&self) -> &[CellRange] {
        ValidationRule::ranges(self)
    }
}

impl Ranged for ConditionalRule {
    fn ranges(&self) -> &[CellRange] {
        &self.ranges
    }
}

/// A list of items that cover ranges, with an index from cells to the
/// items covering them. Reads go to the list as a `Vec`; writes do too,
/// and drop the index.
pub(crate) struct Indexed<T> {
    items: Vec<T>,
    index: OnceLock<Index>,
}

impl<T> Default for Indexed<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: OnceLock::new(),
        }
    }
}

/// A copy starts without an index: copies are mostly kept for undo, and
/// one that is put back builds its own when it is first asked.
impl<T: Clone> Clone for Indexed<T> {
    fn clone(&self) -> Self {
        self.items.clone().into()
    }
}

impl<T: fmt::Debug> fmt::Debug for Indexed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.items.fmt(f)
    }
}

impl<T> From<Vec<T>> for Indexed<T> {
    fn from(items: Vec<T>) -> Self {
        Self {
            items,
            index: OnceLock::new(),
        }
    }
}

impl<T> FromIterator<T> for Indexed<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Vec::from_iter(iter).into()
    }
}

impl<T> Deref for Indexed<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.items
    }
}

impl<T> DerefMut for Indexed<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        self.index.take();
        &mut self.items
    }
}

impl<T> IntoIterator for Indexed<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Indexed<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Indexed<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.deref_mut().iter_mut()
    }
}

/// Tells whether one of `ranges` holds the whole of a range, without
/// looking at each of them when they are many.
pub(crate) fn held_by(ranges: &[CellRange]) -> impl Fn(&CellRange) -> bool + '_ {
    let holds = |of: &CellRange, r: &CellRange| of.contains(r.start) && of.contains(r.end);
    let index = (ranges.len() > 1).then(|| Indexed::from(ranges.to_vec()));
    move |r| match &index {
        None => ranges.iter().any(|of| holds(of, r)),
        Some(index) => {
            let over = index.hits(r.start);
            over.iter().any(|&i| holds(&index[i as usize], r))
        }
    }
}

/// The positions in the list of the items covering a cell, lowest first.
pub(crate) enum Hits<'a> {
    Indexed(&'a [u32]),
    /// For a cell off the sheet, which the index does not cover.
    Scanned(Vec<u32>),
}

impl Deref for Hits<'_> {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        match self {
            Self::Indexed(hits) => hits,
            Self::Scanned(hits) => hits,
        }
    }
}

impl<T: Ranged> Indexed<T> {
    /// The items covering `at`, by position in the list, lowest first.
    pub(crate) fn hits(&self, at: CellRef) -> Hits<'_> {
        if self.items.is_empty() {
            return Hits::Indexed(&[]);
        }
        if at.row >= MAX_ROWS || at.col >= MAX_COLS {
            return Hits::Scanned(self.scan(|r| r.contains(at)));
        }
        Hits::Indexed(self.index().at(at))
    }

    /// The items with a range sharing a cell with `range`, by position in
    /// the list, lowest first.
    pub(crate) fn hits_in(&self, range: CellRange) -> Vec<u32> {
        if self.items.is_empty() {
            return Vec::new();
        }
        let tiles = (range.end.row >> TILE_SHIFT) - (range.start.row >> TILE_SHIFT) + 1;
        if tiles > QUERIED_TILES || range.end.row >= MAX_ROWS || range.end.col >= MAX_COLS {
            return self.scan(|r| r.intersection(&range).is_some());
        }
        self.index().within(range)
    }

    /// The first item covering `at`.
    pub(crate) fn first_at(&self, at: CellRef) -> Option<&T> {
        let hits = self.hits(at);
        hits.first().map(|&i| &self.items[i as usize])
    }

    /// The last item covering `at`.
    pub(crate) fn last_at(&self, at: CellRef) -> Option<&T> {
        let hits = self.hits(at);
        hits.last().map(|&i| &self.items[i as usize])
    }

    fn scan(&self, mut hit: impl FnMut(&CellRange) -> bool) -> Vec<u32> {
        (0u32..)
            .zip(&self.items)
            .filter(|(_, item)| item.ranges().iter().any(&mut hit))
            .map(|(i, _)| i)
            .collect()
    }

    fn index(&self) -> &Index {
        self.index.get_or_init(|| Index::new(&self.items))
    }
}

/// Which ranges reach which tiles, and the tiles built so far.
struct Index {
    /// Every range on the sheet, cut to the sheet, with its item's position
    /// in the list, in list order.
    entries: Vec<(CellRange, u32)>,
    /// The entries reaching tile `t` (but at most [`FILED_TILES`] tiles in
    /// all) are `filed[starts[t]..starts[t + 1]]`, in list order.
    starts: Vec<u32>,
    filed: Vec<u32>,
    /// Entries reaching more tiles, in list order.
    tall: Vec<u32>,
    tiles: Vec<OnceLock<Box<Tile>>>,
}

impl Index {
    fn new<T: Ranged>(items: &[T]) -> Self {
        let last_row = MAX_ROWS - 1;
        let last_col = MAX_COLS - 1;
        let mut entries = Vec::with_capacity(items.len());
        for (i, item) in (0u32..).zip(items) {
            for r in item.ranges() {
                if r.start.row > last_row || r.start.col > last_col {
                    continue;
                }
                let end = CellRef::new(r.end.row.min(last_row), r.end.col.min(last_col));
                entries.push((
                    CellRange {
                        start: r.start,
                        end,
                    },
                    i,
                ));
            }
        }
        let tile_count = entries
            .iter()
            .map(|(r, _)| (r.end.row >> TILE_SHIFT) as usize + 1)
            .max()
            .unwrap_or(0);
        let span = |r: &CellRange| (r.start.row >> TILE_SHIFT)..=(r.end.row >> TILE_SHIFT);
        let is_tall = |r: &CellRange| span(r).count() as u32 > FILED_TILES;

        // Counted first, then filed, so each tile's entries lie together.
        let mut starts = vec![0u32; tile_count + 1];
        let mut tall = Vec::new();
        for (e, (r, _)) in (0u32..).zip(&entries) {
            if is_tall(r) {
                tall.push(e);
            } else {
                for t in span(r) {
                    starts[t as usize + 1] += 1;
                }
            }
        }
        for t in 0..tile_count {
            starts[t + 1] += starts[t];
        }
        let mut next = starts.clone();
        let mut filed = vec![0u32; starts[tile_count] as usize];
        for (e, (r, _)) in (0u32..).zip(&entries) {
            if !is_tall(r) {
                for t in span(r) {
                    let slot = &mut next[t as usize];
                    filed[*slot as usize] = e;
                    *slot += 1;
                }
            }
        }
        Self {
            entries,
            starts,
            filed,
            tall,
            tiles: (0..tile_count).map(|_| OnceLock::new()).collect(),
        }
    }

    fn tile(&self, t: usize) -> Option<&Tile> {
        let slot = self.tiles.get(t)?;
        Some(slot.get_or_init(|| Box::new(self.build(t))))
    }

    fn at(&self, at: CellRef) -> &[u32] {
        self.tile((at.row >> TILE_SHIFT) as usize)
            .map_or(&[], |tile| tile.at(at))
    }

    fn within(&self, range: CellRange) -> Vec<u32> {
        let mut out = Vec::new();
        for t in (range.start.row >> TILE_SHIFT)..=(range.end.row >> TILE_SHIFT) {
            if let Some(tile) = self.tile(t as usize) {
                tile.within(range, &mut out);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Works out tile `t`: the rows where the entries reaching it start or
    /// stop cut it into bands, and the columns where those over a band
    /// start or stop cut the band into runs, each with the items over it.
    /// It takes time in the entries reaching the tile times its bands, of
    /// which there are at most [`TILE_ROWS`].
    fn build(&self, t: usize) -> Tile {
        let top = (t as u32) << TILE_SHIFT;
        let bottom = top + TILE_ROWS; // exclusive
        let filed = &self.filed[self.starts[t] as usize..self.starts[t + 1] as usize];
        let reaches = |e: &u32| {
            let r = &self.entries[*e as usize].0;
            r.start.row < bottom && r.end.row >= top
        };
        let tall = self.tall.iter().filter(|e| reaches(e));
        let mut here: Vec<u32> = filed.iter().chain(tall).copied().collect();
        here.sort_unstable();
        if here.is_empty() {
            return Tile::default();
        }

        let mut rows = vec![top];
        for &e in &here {
            let r = &self.entries[e as usize].0;
            rows.push(r.start.row.max(top));
            rows.push((r.end.row + 1).min(bottom));
        }
        rows.sort_unstable();
        rows.dedup();
        rows.retain(|&row| row < bottom);

        let mut tile = Tile::default();
        let mut lists: HashMap<Vec<u32>, (u32, u32)> = HashMap::new();
        let mut cols: Vec<(u32, bool, u32)> = Vec::new();
        let mut open: Vec<u32> = Vec::new();
        let mut items: Vec<u32> = Vec::new();
        for &row in &rows {
            tile.bands.push(row);
            tile.band_runs.push(tile.runs.len() as u32);
            // Where each entry over the band starts and stops, in column
            // order, stops before starts at the same column.
            cols.clear();
            for &e in &here {
                let r = &self.entries[e as usize].0;
                if r.start.row <= row && r.end.row >= row {
                    cols.push((r.start.col, true, e));
                    if r.end.col + 1 < MAX_COLS {
                        cols.push((r.end.col + 1, false, e));
                    }
                }
            }
            cols.sort_unstable();
            open.clear();
            let mut i = 0;
            let mut col = 0;
            loop {
                while let Some(&(c, starts, e)) = cols.get(i)
                    && c == col
                {
                    match open.binary_search(&e) {
                        Ok(at) if !starts => _ = open.remove(at),
                        Err(at) if starts => open.insert(at, e),
                        _ => {}
                    }
                    i += 1;
                }
                items.clear();
                items.extend(open.iter().map(|&e| self.entries[e as usize].1));
                items.dedup();
                let (lo, hi) = match lists.get(&items) {
                    Some(&span) => span,
                    None => {
                        let lo = tile.hits.len() as u32;
                        tile.hits.extend_from_slice(&items);
                        let span = (lo, tile.hits.len() as u32);
                        lists.insert(items.clone(), span);
                        span
                    }
                };
                let band_start = *tile.band_runs.last().expect("pushed above") as usize;
                match tile.runs.last() {
                    Some(last)
                        if tile.runs.len() > band_start && (last.lo, last.hi) == (lo, hi) => {}
                    _ => tile.runs.push(Run { col, lo, hi }),
                }
                match cols.get(i) {
                    Some(&(c, _, _)) => col = c,
                    None => break,
                }
            }
        }
        tile.band_runs.push(tile.runs.len() as u32);
        tile
    }
}

/// The items over each cell of one tile of rows, as bands of rows cut into
/// runs of columns. A tile nothing reaches has no bands.
#[derive(Default)]
struct Tile {
    /// The first row of each band, ascending, the first being the tile's
    /// first row; a band runs to the next one.
    bands: Vec<u32>,
    /// Band `b`'s runs are `runs[band_runs[b]..band_runs[b + 1]]`.
    band_runs: Vec<u32>,
    runs: Vec<Run>,
    /// The item lists the runs point into, each shared by every run that
    /// has it.
    hits: Vec<u32>,
}

/// Columns from `col` up to the next run's, covered by the items
/// `hits[lo..hi]` of their tile.
struct Run {
    col: u32,
    lo: u32,
    hi: u32,
}

impl Tile {
    fn band(&self, b: usize) -> &[Run] {
        &self.runs[self.band_runs[b] as usize..self.band_runs[b + 1] as usize]
    }

    fn at(&self, at: CellRef) -> &[u32] {
        if self.bands.is_empty() {
            return &[];
        }
        let runs = self.band(self.bands.partition_point(|&r| r <= at.row) - 1);
        let run = &runs[runs.partition_point(|r| r.col <= at.col) - 1];
        &self.hits[run.lo as usize..run.hi as usize]
    }

    fn within(&self, range: CellRange, out: &mut Vec<u32>) {
        for b in 0..self.bands.len() {
            let next = self.bands.get(b + 1).map_or(u32::MAX, |&r| r - 1);
            if self.bands[b] > range.end.row || next < range.start.row {
                continue;
            }
            let runs = self.band(b);
            for (i, run) in runs.iter().enumerate() {
                let last = runs.get(i + 1).map_or(u32::MAX, |r| r.col - 1);
                if run.col <= range.end.col && last >= range.start.col {
                    out.extend_from_slice(&self.hits[run.lo as usize..run.hi as usize]);
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small fixed-seed generator, so failures repeat.
    pub(crate) struct Rng(u64);

    impl Rng {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }

        pub(crate) fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        pub(crate) fn below(&mut self, n: u32) -> u32 {
            (self.next() % u64::from(n.max(1))) as u32
        }

        pub(crate) fn chance(&mut self, percent: u32) -> bool {
            self.below(100) < percent
        }

        /// A row near where tiles meet or the sheet ends, or a low one.
        pub(crate) fn row(&mut self) -> u32 {
            match self.below(4) {
                0 => (TILE_ROWS * self.below(5) + self.below(8)).saturating_sub(4),
                1 => MAX_ROWS - 1 - self.below(8),
                _ => self.below(3 * TILE_ROWS),
            }
            .min(MAX_ROWS - 1)
        }

        pub(crate) fn col(&mut self) -> u32 {
            match self.below(5) {
                0 => MAX_COLS - 1 - self.below(4),
                _ => self.below(24),
            }
        }

        /// A range of any shape: a cell, a block, whole rows or columns,
        /// or the whole sheet.
        pub(crate) fn range(&mut self) -> CellRange {
            let (r, c) = (self.row(), self.col());
            match self.below(10) {
                0 => CellRange::columns(c, (c + self.below(3)).min(MAX_COLS - 1)),
                1 => CellRange::rows_span(r, (r + self.below(3)).min(MAX_ROWS - 1)),
                2 => CellRange::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1)),
                3 => CellRange::single(CellRef::new(r, c)),
                4 => CellRange::new(CellRef::new(r, c), CellRef::new(self.row(), self.col())),
                _ => CellRange::new(
                    CellRef::new(r, c),
                    CellRef::new(
                        (r + self.below(TILE_ROWS + 20)).min(MAX_ROWS - 1),
                        (c + self.below(6)).min(MAX_COLS - 1),
                    ),
                ),
            }
        }

        /// A cell near the edges of `ranges`, or anywhere.
        pub(crate) fn probe(&mut self, ranges: &[CellRange]) -> CellRef {
            if ranges.is_empty() || self.chance(20) {
                return CellRef::new(self.row(), self.col());
            }
            let r = ranges[self.below(ranges.len() as u32) as usize];
            let near = |v: u32, d: u32, max: u32| (v + d).saturating_sub(1).min(max - 1);
            let row = [r.start.row, r.end.row][self.below(2) as usize];
            let col = [r.start.col, r.end.col][self.below(2) as usize];
            CellRef::new(
                near(row, self.below(3), MAX_ROWS),
                near(col, self.below(3), MAX_COLS),
            )
        }
    }

    fn scanned(items: &[Vec<CellRange>], at: CellRef) -> Vec<u32> {
        (0u32..)
            .zip(items)
            .filter(|(_, rs)| rs.iter().any(|r| r.contains(at)))
            .map(|(i, _)| i)
            .collect()
    }

    struct Multi(Vec<CellRange>);

    impl Ranged for Multi {
        fn ranges(&self) -> &[CellRange] {
            &self.0
        }
    }

    #[test]
    fn hits_match_a_scan_of_every_range() {
        let mut rng = Rng::new(7);
        for round in 0..40 {
            let count = [1, 3, 10, 60, 300][round % 5];
            let items: Vec<Vec<CellRange>> = (0..count)
                .map(|_| (0..1 + rng.below(3)).map(|_| rng.range()).collect())
                .collect();
            let all: Vec<CellRange> = items.iter().flatten().copied().collect();
            let indexed: Indexed<Multi> = items.iter().cloned().map(Multi).collect();
            for _ in 0..400 {
                let at = rng.probe(&all);
                assert_eq!(*indexed.hits(at), scanned(&items, at)[..], "at {at}");
            }
            for _ in 0..60 {
                let a = rng.probe(&all);
                let b = if rng.chance(50) {
                    rng.probe(&all)
                } else {
                    CellRef::new(
                        (a.row + rng.below(40)).min(MAX_ROWS - 1),
                        (a.col + rng.below(5)).min(MAX_COLS - 1),
                    )
                };
                let range = CellRange::new(a, b);
                let expected: Vec<u32> = (0u32..)
                    .zip(&items)
                    .filter(|(_, rs)| rs.iter().any(|r| r.intersection(&range).is_some()))
                    .map(|(i, _)| i)
                    .collect();
                assert_eq!(indexed.hits_in(range), expected, "in {range}");
            }
        }
    }

    #[test]
    fn writes_drop_the_index() {
        let cell = |s: &str| s.parse::<CellRef>().unwrap();
        let mut merges: Indexed<CellRange> = vec![CellRange::new(cell("A1"), cell("B2"))].into();
        assert_eq!(*merges.hits(cell("B2")), [0]);
        merges.push(CellRange::new(cell("C300"), cell("D301")));
        assert_eq!(*merges.hits(cell("D301")), [1]);
        merges.remove(0);
        assert!(merges.hits(cell("B2")).is_empty());
        for m in &mut merges {
            m.end = cell("E400");
        }
        assert_eq!(*merges.hits(cell("E400")), [0]);
        let copy = merges.clone();
        merges.clear();
        assert!(merges.hits(cell("E400")).is_empty());
        assert_eq!(*copy.hits(cell("E400")), [0]);
        // Cells off the sheet are looked for in the list.
        let off = CellRange::new(cell("A1"), CellRef::new(MAX_ROWS + 5, 0));
        let wide: Indexed<CellRange> = vec![off].into();
        assert_eq!(*wide.hits(CellRef::new(MAX_ROWS + 1, 0)), [0]);
        assert_eq!(*wide.hits(CellRef::new(MAX_ROWS - 1, 0)), [0]);
    }
}
