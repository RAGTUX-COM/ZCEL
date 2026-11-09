//! Which formulas read which cells, so that finding the readers of a
//! changed cell costs about the logarithm of the number of references plus
//! the readers found, rather than a scan of every wide range, and adding
//! or removing a reference costs the same.
//!
//! Each referenced range is placed in a two-level index over the sheet it
//! reads. Across columns it is split into the nodes of a segment tree over
//! the sheet's columns that exactly cover its columns (one node for a
//! single column or `A:A`, a handful for `C1:S1`); within each such node it
//! goes into an interval tree over rows, at the highest node of a binary
//! tree over the sheet's rows whose midpoint it contains. A cell's readers
//! are then found by walking the column nodes above its column and, in
//! each, the row nodes above its row. Nodes of both trees are numbered
//! implicitly, so only those holding something are stored.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;

use super::Addr;
use crate::{CellRange, CellRef, SheetId};

/// Levels below the root of the column tree: the sheet has `2^14` columns.
const COL_BITS: u32 = 14;
/// Levels below the root of the row tree: the sheet has `2^20` rows.
const ROW_BITS: u32 = 20;

/// A node keeps its references in a list until it has this many, then in
/// two ordered maps so that a lookup reads only those that match.
const SMALL_NODE: usize = 32;

/// A hash for the engine's small integer keys (sheets, cells, nodes),
/// several times faster than the default one, which guards against
/// adversarial keys that a spreadsheet does not need to fear.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FastHash;

impl BuildHasher for FastHash {
    type Hasher = FastHasher;

    fn build_hasher(&self) -> FastHasher {
        FastHasher(0)
    }
}

/// The hasher behind [`FastHash`]: Firefox's (and rustc's) multiply and
/// rotate, with a final rotation so that the low bits a table indexes by
/// depend on every word hashed.
pub(crate) struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, FastHash>;
pub(crate) type FastSet<K> = std::collections::HashSet<K, FastHash>;

/// Formulas and the ranges they read, by the sheet read. A formula may
/// add the same range more than once; it is counted, and found while any
/// count is left.
#[derive(Debug, Clone, Default)]
pub(super) struct Readers {
    /// Each sheet's index is shared between clones of the book until one
    /// of them changes it.
    sheets: FastMap<SheetId, Arc<SheetIndex>>,
}

impl Readers {
    pub fn insert(&mut self, sheet: SheetId, range: CellRange, formula: Addr) {
        let index = self.sheets.entry(sheet).or_default();
        Arc::make_mut(index).insert(range, formula);
    }

    pub fn remove(&mut self, sheet: SheetId, range: CellRange, formula: Addr) {
        let Some(index) = self.sheets.get_mut(&sheet) else {
            return;
        };
        let index = Arc::make_mut(index);
        index.remove(range, formula);
        if index.is_empty() {
            self.sheets.remove(&sheet);
        }
    }

    /// Adds the formulas reading `cell`, possibly more than once each.
    pub fn readers_of(&self, cell: Addr, out: &mut Vec<Addr>) {
        if let Some(index) = self.sheets.get(&cell.sheet) {
            index.stab(cell.at, out);
        }
    }

    /// Every formula reading anything on `sheet`, sorted.
    pub fn formulas_reading(&self, sheet: SheetId) -> Vec<Addr> {
        let mut out: Vec<Addr> = self
            .sheets
            .get(&sheet)
            .into_iter()
            .flat_map(|index| index.nodes.values())
            .flat_map(Node::formulas)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Forgets every reference to `sheet`.
    pub fn forget_sheet(&mut self, sheet: SheetId) {
        self.sheets.remove(&sheet);
    }

    /// How many references are indexed, counting each once.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.sheets.values().map(|i| i.refs).sum()
    }
}

/// One reference in a row node: rows `start..=end`, read by `formula`,
/// `count` times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Item {
    start: u32,
    end: u32,
    formula: Addr,
    count: u32,
}

const NO_ADDR: Addr = Addr {
    sheet: SheetId(0),
    at: CellRef::new(0, 0),
};
const LAST_ADDR: Addr = Addr {
    sheet: SheetId(u32::MAX),
    at: CellRef::new(u32::MAX, u32::MAX),
};

#[derive(Debug, Clone)]
enum Node {
    /// The one reference of one formula, which is what most nodes hold
    /// (each formula of a filled column reads its own row), kept without
    /// an allocation of its own.
    One(Item),
    Small(Vec<Item>),
    /// The same references twice: by `(start, end, formula)` and by
    /// `(end, start, formula)`, each with its count. Boxed, so the few
    /// large nodes do not make every node their size.
    Large(Box<Ordered>),
}

/// A large node's references in both orders.
#[derive(Debug, Clone, Default)]
struct Ordered {
    by_start: BTreeMap<(u32, u32, Addr), u32>,
    by_end: BTreeMap<(u32, u32, Addr), u32>,
}

impl Node {
    fn len(&self) -> usize {
        match self {
            Self::One(_) => 1,
            Self::Small(items) => items.len(),
            Self::Large(ordered) => ordered.by_start.len(),
        }
    }

    fn formulas(&self) -> Box<dyn Iterator<Item = Addr> + '_> {
        match self {
            Self::One(item) => Box::new(std::iter::once(item.formula)),
            Self::Small(items) => Box::new(items.iter().map(|i| i.formula)),
            Self::Large(ordered) => Box::new(ordered.by_start.keys().map(|k| k.2)),
        }
    }

    /// Adds a reference; returns whether it is new rather than counted again.
    fn insert(&mut self, start: u32, end: u32, formula: Addr) -> bool {
        let new = Item {
            start,
            end,
            formula,
            count: 1,
        };
        let same = |i: &Item| i.start == start && i.end == end && i.formula == formula;
        match self {
            Self::One(item) if same(item) => {
                item.count += 1;
                false
            }
            Self::One(item) => {
                *self = Self::Small(vec![*item, new]);
                true
            }
            Self::Small(items) if items.is_empty() => {
                *self = Self::One(new);
                true
            }
            Self::Small(items) => {
                if let Some(item) = items.iter_mut().find(|i| same(i)) {
                    item.count += 1;
                    return false;
                }
                items.push(new);
                if items.len() > SMALL_NODE {
                    let mut ordered = Ordered::default();
                    for i in items.drain(..) {
                        ordered
                            .by_start
                            .insert((i.start, i.end, i.formula), i.count);
                        ordered.by_end.insert((i.end, i.start, i.formula), i.count);
                    }
                    *self = Self::Large(Box::new(ordered));
                }
                true
            }
            Self::Large(ordered) => {
                let n = ordered.by_start.entry((start, end, formula)).or_insert(0);
                *n += 1;
                *ordered.by_end.entry((end, start, formula)).or_insert(0) += 1;
                *n == 1
            }
        }
    }

    /// Takes away one count of a reference; returns whether it is gone.
    fn remove(&mut self, start: u32, end: u32, formula: Addr) -> bool {
        let gone = match self {
            Self::One(item) => {
                if item.start != start || item.end != end || item.formula != formula {
                    return false;
                }
                item.count -= 1;
                let gone = item.count == 0;
                if gone {
                    *self = Self::Small(Vec::new());
                }
                gone
            }
            Self::Small(items) => {
                let Some(i) = items
                    .iter()
                    .position(|i| i.start == start && i.end == end && i.formula == formula)
                else {
                    return false;
                };
                items[i].count -= 1;
                let gone = items[i].count == 0;
                if gone {
                    items.swap_remove(i);
                    if let [last] = items[..] {
                        *self = Self::One(last);
                    }
                }
                gone
            }
            Self::Large(ordered) => {
                let Ordered { by_start, by_end } = &mut **ordered;
                let key = (start, end, formula);
                let Some(n) = by_start.get_mut(&key) else {
                    return false;
                };
                *n -= 1;
                let gone = *n == 0;
                if gone {
                    by_start.remove(&key);
                    by_end.remove(&(end, start, formula));
                } else {
                    *by_end
                        .get_mut(&(end, start, formula))
                        .expect("kept in step") -= 1;
                }
                gone
            }
        };
        if let Self::Large(ordered) = self
            && ordered.by_start.len() <= SMALL_NODE / 2
        {
            let items = ordered
                .by_start
                .iter()
                .map(|(&(start, end, formula), &count)| Item {
                    start,
                    end,
                    formula,
                    count,
                })
                .collect();
            *self = Self::Small(items);
        }
        gone
    }

    /// Adds the formulas whose rows take in `row`, given that every
    /// reference here takes in `mid`.
    fn stab(&self, row: u32, mid: u32, out: &mut Vec<Addr>) {
        match self {
            Self::One(item) => {
                if item.start <= row && row <= item.end {
                    out.push(item.formula);
                }
            }
            Self::Small(items) => out.extend(
                items
                    .iter()
                    .filter(|i| i.start <= row && row <= i.end)
                    .map(|i| i.formula),
            ),
            // Above the midpoint every reference ends below `row`; below
            // it every one starts above.
            Self::Large(ordered) if row < mid => out.extend(
                ordered
                    .by_start
                    .range(..=(row, u32::MAX, LAST_ADDR))
                    .map(|(k, _)| k.2),
            ),
            Self::Large(ordered) => {
                out.extend(ordered.by_end.range((row, 0, NO_ADDR)..).map(|(k, _)| k.2));
            }
        }
    }
}

/// The references to one sheet.
#[derive(Debug, Clone, Default)]
struct SheetIndex {
    /// By `column node << 32 | row node`, each numbered as in a binary
    /// heap (`1 << level | prefix`).
    nodes: FastMap<u64, Node>,
    /// References at each pair of levels, and which levels have any.
    counts: Vec<[u32; ROW_BITS as usize + 1]>,
    col_levels: u32,
    row_levels: [u32; COL_BITS as usize + 1],
    /// Distinct references, for tests.
    refs: usize,
}

/// The column-tree nodes covering exactly `lo..=hi`, as `(level, prefix)`.
fn col_nodes(lo: u32, hi: u32) -> impl Iterator<Item = (u32, u32)> {
    let (mut l, mut r) = (lo, hi + 1);
    let mut level = COL_BITS;
    let mut out = Vec::new();
    while l < r {
        if l & 1 == 1 {
            out.push((level, l));
            l += 1;
        }
        if r & 1 == 1 {
            r -= 1;
            out.push((level, r));
        }
        l >>= 1;
        r >>= 1;
        // Past the root `l == r`, so the loop ends.
        level = level.saturating_sub(1);
    }
    out.into_iter()
}

/// The row-tree node a reference to rows `start..=end` lives in: the
/// highest whose midpoint it takes in.
fn row_node(start: u32, end: u32) -> (u32, u32) {
    let level = if start == end {
        ROW_BITS
    } else {
        (start ^ end).leading_zeros() - (32 - ROW_BITS)
    };
    (level, start >> (ROW_BITS - level))
}

fn key(col: (u32, u32), row: (u32, u32)) -> u64 {
    (u64::from((1 << col.0) | col.1) << 32) | u64::from((1 << row.0) | row.1)
}

impl SheetIndex {
    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The range clamped to the sheet, as `(columns, rows)`.
    fn spans(range: CellRange) -> ((u32, u32), (u32, u32)) {
        let max_col = (1 << COL_BITS) - 1;
        let max_row = (1 << ROW_BITS) - 1;
        (
            (range.start.col.min(max_col), range.end.col.min(max_col)),
            (range.start.row.min(max_row), range.end.row.min(max_row)),
        )
    }

    fn count(&mut self, col_level: u32, row_level: u32, delta: i32) {
        if self.counts.is_empty() {
            self.counts = vec![[0; ROW_BITS as usize + 1]; COL_BITS as usize + 1];
        }
        let n = &mut self.counts[col_level as usize][row_level as usize];
        *n = n.wrapping_add_signed(delta);
        let bit = 1 << row_level;
        if *n == 0 {
            self.row_levels[col_level as usize] &= !bit;
            if self.row_levels[col_level as usize] == 0 {
                self.col_levels &= !(1 << col_level);
            }
        } else {
            self.row_levels[col_level as usize] |= bit;
            self.col_levels |= 1 << col_level;
        }
    }

    fn insert(&mut self, range: CellRange, formula: Addr) {
        let ((c0, c1), (r0, r1)) = Self::spans(range);
        let row = row_node(r0, r1);
        let mut new = false;
        for col in col_nodes(c0, c1) {
            let node = self
                .nodes
                .entry(key(col, row))
                .or_insert_with(|| Node::Small(Vec::new()));
            if node.insert(r0, r1, formula) {
                new = true;
                self.count(col.0, row.0, 1);
            }
        }
        self.refs += usize::from(new);
    }

    fn remove(&mut self, range: CellRange, formula: Addr) {
        let ((c0, c1), (r0, r1)) = Self::spans(range);
        let row = row_node(r0, r1);
        let mut gone = false;
        for col in col_nodes(c0, c1) {
            let k = key(col, row);
            let Some(node) = self.nodes.get_mut(&k) else {
                continue;
            };
            if node.remove(r0, r1, formula) {
                gone = true;
                if node.len() == 0 {
                    self.nodes.remove(&k);
                }
                self.count(col.0, row.0, -1);
            }
        }
        self.refs -= usize::from(gone);
    }

    /// Adds the formulas reading `at`.
    fn stab(&self, at: CellRef, out: &mut Vec<Addr>) {
        let mut col_levels = self.col_levels;
        while col_levels != 0 {
            let cl = col_levels.trailing_zeros();
            col_levels &= col_levels - 1;
            let col = (cl, at.col >> (COL_BITS - cl));
            let mut row_levels = self.row_levels[cl as usize];
            while row_levels != 0 {
                let rl = row_levels.trailing_zeros();
                row_levels &= row_levels - 1;
                let prefix = at.row >> (ROW_BITS - rl);
                if let Some(node) = self.nodes.get(&key(col, (rl, prefix))) {
                    let span = 1u32 << (ROW_BITS - rl);
                    let mid = (prefix << (ROW_BITS - rl)) + span / 2;
                    node.stab(at.row, mid, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self, below: u32) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % u64::from(below)) as u32
        }
    }

    const S: SheetId = SheetId(0);

    fn addr(n: u32) -> Addr {
        Addr {
            sheet: SheetId(1),
            at: CellRef::new(n, 0),
        }
    }

    fn range(rng: &mut Rng) -> CellRange {
        let r0 = rng.next(5_000);
        let c0 = rng.next(60);
        // A mix of single cells, short and long runs, whole columns and
        // whole rows, as sheets have.
        let (r1, c1) = match rng.next(6) {
            0 => (r0, c0),
            1 => (r0 + rng.next(10), c0),
            2 => (r0 + rng.next(3_000), c0 + rng.next(4)),
            3 => (r0, c0 + rng.next(30)),
            4 => (crate::MAX_ROWS - 1, c0),
            _ => (r0 + rng.next(2), crate::MAX_COLS - 1),
        };
        let r0 = if r1 == crate::MAX_ROWS - 1 { 0 } else { r0 };
        CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
    }

    #[test]
    fn finds_what_a_list_would_through_random_edits() {
        let mut rng = Rng(3);
        let mut index = Readers::default();
        let mut model: Vec<(CellRange, Addr)> = Vec::new();
        for step in 0..6_000 {
            if rng.next(3) == 0 && !model.is_empty() {
                let (r, f) = model.swap_remove(rng.next(model.len() as u32) as usize);
                index.remove(S, r, f);
            } else {
                let r = range(&mut rng);
                // Some formulas read the same range twice.
                let f = addr(rng.next(800));
                index.insert(S, r, f);
                model.push((r, f));
            }
            if step % 300 == 0 {
                let copy = index.clone();
                for _ in 0..200 {
                    let at = CellRef::new(rng.next(5_100), rng.next(80));
                    let mut got = Vec::new();
                    copy.readers_of(Addr { sheet: S, at }, &mut got);
                    got.sort_unstable();
                    got.dedup();
                    let mut want: Vec<Addr> = model
                        .iter()
                        .filter(|(r, _)| r.contains(at))
                        .map(|(_, f)| *f)
                        .collect();
                    want.sort_unstable();
                    want.dedup();
                    assert_eq!(got, want, "readers of {at} at step {step}");
                }
                let mut all: Vec<Addr> = model.iter().map(|(_, f)| *f).collect();
                all.sort_unstable();
                all.dedup();
                assert_eq!(index.formulas_reading(S), all);
            }
        }
        for (r, f) in model.drain(..) {
            index.remove(S, r, f);
        }
        assert_eq!(index.len(), 0);
        assert!(index.sheets.is_empty(), "nothing is left behind");
    }

    #[test]
    fn whole_columns_and_running_totals_are_found_without_scanning() {
        let mut index = Readers::default();
        // A running total down column C and a sum of the whole column.
        for row in 0..50_000 {
            let r = CellRange::new(CellRef::new(0, 2), CellRef::new(row, 2));
            index.insert(S, r, addr(row));
        }
        let column = CellRange::new(CellRef::new(0, 2), CellRef::new(crate::MAX_ROWS - 1, 2));
        index.insert(S, column, addr(99_999));
        let mut out = Vec::new();
        index.readers_of(
            Addr {
                sheet: S,
                at: CellRef::new(49_990, 2),
            },
            &mut out,
        );
        out.sort_unstable();
        assert_eq!(out.len(), 11);
        out.clear();
        index.readers_of(
            Addr {
                sheet: S,
                at: CellRef::new(10, 3),
            },
            &mut out,
        );
        assert!(out.is_empty(), "column D is read by nothing");
    }

    #[test]
    fn column_nodes_cover_exactly() {
        for (lo, hi) in [(0, 0), (2, 18), (0, 16_383), (5, 9), (16_383, 16_383)] {
            let mut covered: Vec<u32> = col_nodes(lo, hi)
                .flat_map(|(level, prefix)| {
                    let width = 1 << (COL_BITS - level);
                    (prefix * width)..(prefix + 1) * width
                })
                .collect();
            covered.sort_unstable();
            assert_eq!(covered, (lo..=hi).collect::<Vec<_>>());
        }
    }
}
