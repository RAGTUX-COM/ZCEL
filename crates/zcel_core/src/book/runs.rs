//! Copies of one formula standing in a line are one entry each in the
//! dependency index, not one per formula.
//!
//! A filled column of `=A1*B1+C1` holds a hundred thousand copies, each
//! reading three cells of its own row. Indexed one by one, those are
//! three hundred thousand references; as a run (the copies in D1:D100000,
//! each one row further from the formula their tree was made from) they
//! are three, `A1:A100000`, `B1:B100000` and `C1:C100000`, each standing
//! for the run. Finding the readers of a changed cell then works out
//! which copies of the run read it from the tree's references, exactly:
//! the copy in D7 for A7, every copy for a `$X$1:$Y$100` they all read.
//!
//! A run is kept in step with the cells: a copy joins one when it is
//! written beside it (extending it, or joining two), and leaves it when
//! it is taken out (shortening it, or splitting it in two). Each change
//! re-registers the run's references, which costs about what linking one
//! formula does.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::deps::FastMap;
use super::{Addr, Book};
use crate::formula::SharedTree;
use crate::{CellRange, CellRef, SheetId};

/// The sheet of a dependency index entry that stands for a run rather
/// than one formula; its row is the run's number.
const RUN_SHEET: SheetId = SheetId(u32::MAX);

/// Which way a run goes from its first copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Down,
    Across,
}

impl Way {
    /// The `(rows, cols)` from one copy to the next.
    fn step(self) -> (i32, i32) {
        match self {
            Self::Down => (1, 0),
            Self::Across => (0, 1),
        }
    }
}

/// Copies of one tree in a line on one sheet, each one step further from
/// the formula the tree was made from than the one before it.
#[derive(Debug, Clone)]
struct Run {
    tree: Arc<SharedTree>,
    sheet: SheetId,
    way: Way,
    first: CellRef,
    len: u32,
    /// The first copy's distance from the tree's own formula.
    offset: (i32, i32),
    /// What is registered for the run in the dependency index.
    linked: Vec<(SheetId, CellRange)>,
}

impl Run {
    /// The cell of the `k`th copy.
    fn cell(&self, k: u32) -> CellRef {
        match self.way {
            Way::Down => CellRef::new(self.first.row + k, self.first.col),
            Way::Across => CellRef::new(self.first.row, self.first.col + k),
        }
    }

    fn last(&self) -> CellRef {
        self.cell(self.len - 1)
    }

    /// The `k`th copy's distance from the tree's own formula.
    fn offset_of(&self, k: u32) -> (i64, i64) {
        let k = i64::from(k);
        let (dr, dc) = self.way.step();
        (
            i64::from(self.offset.0) + k * i64::from(dr),
            i64::from(self.offset.1) + k * i64::from(dc),
        )
    }

    /// What the copies read between them: each reference of the tree as
    /// it reaches from the first copy to the last. A reference moves at
    /// most one step from one copy to the next, so this is the box around
    /// the first and the last.
    fn unions(&self) -> Vec<(SheetId, CellRange)> {
        let (first, last) = (self.offset_of(0), self.offset_of(self.len - 1));
        let mut out: Vec<(SheetId, CellRange)> = self
            .tree
            .reads()
            .iter()
            .filter_map(|read| {
                let a = read.at(first.0, first.1)?;
                let b = read.at(last.0, last.1)?;
                let sheet = read.sheet.unwrap_or(self.sheet);
                Some((sheet, a.union(&b)))
            })
            .collect();
        out.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        out
    }

    /// Adds the copies that read `at` on `sheet`.
    fn readers_of(&self, sheet: SheetId, at: CellRef, out: &mut Vec<Addr>) {
        let (off_rows, off_cols) = (i64::from(self.offset.0), i64::from(self.offset.1));
        let len = i64::from(self.len);
        for read in self.tree.reads() {
            if read.sheet.unwrap_or(self.sheet) != sheet {
                continue;
            }
            let [r0, c0, r1, c1] = read.moves;
            let moved = |v: u32, moves: bool, d: i64| i64::from(v) + if moves { d } else { 0 };
            let (start, end) = (read.range.start, read.range.end);
            // The ends of the reference for the first copy, along the run
            // (where each copy moves on by `k`) and across it (where they
            // all agree).
            let rows = (
                moved(start.row, r0, off_rows),
                r0,
                moved(end.row, r1, off_rows),
                r1,
            );
            let cols = (
                moved(start.col, c0, off_cols),
                c0,
                moved(end.col, c1, off_cols),
                c1,
            );
            let ((a, ma, b, mb), (c, _, d, _), x, y) = match self.way {
                Way::Down => (rows, cols, i64::from(at.row), i64::from(at.col)),
                Way::Across => (cols, rows, i64::from(at.col), i64::from(at.row)),
            };
            if !(c.min(d) <= y && y <= c.max(d)) {
                continue;
            }
            for (lo, hi) in copies_covering(a, ma, b, mb, x, len) {
                for k in lo..=hi {
                    out.push(Addr {
                        sheet: self.sheet,
                        at: self.cell(k as u32),
                    });
                }
            }
        }
    }
}

/// The copies `k` in `0..len` whose reference, from `a + k` (or `a`, when
/// `ma` is false) to `b + k` (or `b`) in either order, takes in `x`: at
/// most two runs of them, as inclusive `(first, last)`.
fn copies_covering(a: i64, ma: bool, b: i64, mb: bool, x: i64, len: i64) -> Vec<(i64, i64)> {
    const ALL: (i64, i64) = (i64::MIN, i64::MAX);
    const NONE: (i64, i64) = (1, 0);
    // The `k` with `c + k` (or `c`) at most, or at least, `x`.
    let at_most = |c: i64, m: bool| match (m, c <= x) {
        (true, _) => (i64::MIN, x - c),
        (false, true) => ALL,
        (false, false) => NONE,
    };
    let at_least = |c: i64, m: bool| match (m, c >= x) {
        (true, _) => (x - c, i64::MAX),
        (false, true) => ALL,
        (false, false) => NONE,
    };
    let meet = |p: (i64, i64), q: (i64, i64)| (p.0.max(q.0).max(0), p.1.min(q.1).min(len - 1));
    let mut out = Vec::with_capacity(2);
    let ab = meet(at_most(a, ma), at_least(b, mb));
    let ba = meet(at_most(b, mb), at_least(a, ma));
    for (lo, hi) in [ab, ba] {
        if lo <= hi {
            out.push((lo, hi));
        }
    }
    // Both orders hold where the ends meet at `x`; count those copies once.
    if let [p, q] = out[..]
        && p.0 <= q.1
        && q.0 <= p.1
    {
        out = vec![(p.0.min(q.0), p.1.max(q.1))];
    }
    out
}

/// Every run in the book.
#[derive(Debug, Clone, Default)]
pub(super) struct Runs {
    runs: FastMap<u32, Run>,
    /// Runs down a column by `(sheet, column, first row)`, and runs of one
    /// copy, which go either way.
    down: BTreeMap<(SheetId, u32, u32), u32>,
    /// Runs across a row by `(sheet, row, first column)`.
    across: BTreeMap<(SheetId, u32, u32), u32>,
    next: u32,
}

impl Runs {
    /// The run holding the copy in `addr`.
    fn holding(&self, addr: Addr) -> Option<u32> {
        let Addr { sheet, at } = addr;
        let down = self
            .down
            .range(..=(sheet, at.col, at.row))
            .next_back()
            .filter(|((s, col, _), id)| {
                *s == sheet && *col == at.col && self.runs[*id].last().row >= at.row
            });
        if let Some((_, id)) = down {
            return Some(*id);
        }
        self.across
            .range(..=(sheet, at.row, at.col))
            .next_back()
            .filter(|((s, row, _), id)| {
                *s == sheet && *row == at.row && self.runs[*id].last().col >= at.col
            })
            .map(|(_, id)| *id)
    }

    /// Has the runs of each tree in `renamed` (by its address) take the
    /// tree written anew in its place, as their copies did.
    pub(super) fn retree(&mut self, renamed: &FastMap<usize, Arc<SharedTree>>) {
        for run in self.runs.values_mut() {
            if let Some(tree) = renamed.get(&(Arc::as_ptr(&run.tree) as usize)) {
                run.tree = tree.clone();
            }
        }
    }

    fn key(run: &Run) -> (SheetId, u32, u32) {
        match run.way {
            Way::Down => (run.sheet, run.first.col, run.first.row),
            Way::Across => (run.sheet, run.first.row, run.first.col),
        }
    }

    fn insert(&mut self, run: Run) -> u32 {
        let mut id = self.next;
        while self.runs.contains_key(&id) {
            id = id.wrapping_add(1);
        }
        self.next = id.wrapping_add(1);
        let key = Self::key(&run);
        match run.way {
            Way::Down => self.down.insert(key, id),
            Way::Across => self.across.insert(key, id),
        };
        self.runs.insert(id, run);
        id
    }

    fn take(&mut self, id: u32) -> Run {
        let run = self.runs.remove(&id).expect("a run that is there");
        let key = Self::key(&run);
        match run.way {
            Way::Down => self.down.remove(&key),
            Way::Across => self.across.remove(&key),
        };
        run
    }
}

/// The entry standing for run `id` in the dependency index.
fn token(id: u32) -> Addr {
    Addr {
        sheet: RUN_SHEET,
        at: CellRef::new(id, 0),
    }
}

impl Book {
    /// Adds the copy of `tree` in `addr`, `offset` from the tree's own
    /// formula, to the runs: to the end of a run it continues, joining the
    /// run beyond it too, or as a run of its own.
    pub(super) fn join_run(&mut self, addr: Addr, tree: &Arc<SharedTree>, offset: (i32, i32)) {
        self.join_line(addr, 1, tree, offset);
    }

    /// Adds `len` copies of `tree` down from `start`, the first `offset`
    /// from the tree's own formula and each one row further, as
    /// [`Book::join_run`] adds one.
    /// Copies of a tree that reads more than its references are linked by
    /// what each reads, not as runs, and are left out.
    fn join_line(&mut self, start: Addr, len: u32, tree: &Arc<SharedTree>, offset: (i32, i32)) {
        if tree.reads_more() {
            return;
        }
        let Addr { sheet, at } = start;
        let fits =
            |run: &Run, way: Way| Arc::ptr_eq(&run.tree, tree) && (run.way == way || run.len == 1);
        // The run ending just before the line going `way`, which it would
        // continue.
        let ending_before = |runs: &Runs, way: Way| {
            let (dr, dc) = way.step();
            let prev = CellRef::new(
                at.row.checked_sub(dr as u32)?,
                at.col.checked_sub(dc as u32)?,
            );
            let id = runs.holding(Addr { sheet, at: prev })?;
            let run = &runs.runs[&id];
            let next = (i64::from(offset.0), i64::from(offset.1));
            (fits(run, way) && run.last() == prev && run.offset_of(run.len) == next).then_some(id)
        };
        // The run starting just after the line going `way`, which would go
        // on from it.
        let starting_after = |runs: &Runs, way: Way| {
            let (dr, dc) = way.step();
            let n = len as i32;
            let next = CellRef::new(at.row + (n * dr) as u32, at.col + (n * dc) as u32);
            let id = runs.holding(Addr { sheet, at: next })?;
            let run = &runs.runs[&id];
            let then = (offset.0 + n * dr, offset.1 + n * dc);
            (fits(run, way) && run.first == next && run.offset == then).then_some(id)
        };
        let ways: &[Way] = if len == 1 {
            &[Way::Down, Way::Across]
        } else {
            &[Way::Down]
        };
        let (way, before, after) = ways
            .iter()
            .map(|&way| {
                (
                    way,
                    ending_before(&self.runs, way),
                    starting_after(&self.runs, way),
                )
            })
            .find(|(_, before, after)| before.is_some() || after.is_some())
            .unwrap_or((Way::Down, None, None));
        let (mut first, mut first_offset, mut total) = (at, offset, len);
        if let Some(id) = before {
            let run = self.drop_run(id);
            (first, first_offset, total) = (run.first, run.offset, run.len + len);
        }
        if let Some(id) = after {
            total += self.drop_run(id).len;
        }
        self.add_run(Run {
            tree: tree.clone(),
            sheet,
            way,
            first,
            len: total,
            offset: first_offset,
            linked: Vec::new(),
        });
    }

    /// Adds many copies to the runs at once, as [`Book::join_run`] adds
    /// each, linking each line of them down a column once.
    pub(super) fn join_runs(&mut self, mut copies: Vec<(Addr, Arc<SharedTree>, (i32, i32))>) {
        copies.sort_unstable_by_key(|(a, _, _)| (a.sheet, a.at.col, a.at.row));
        let continues = |p: &(Addr, Arc<SharedTree>, (i32, i32)),
                         q: &(Addr, Arc<SharedTree>, (i32, i32))| {
            p.0.sheet == q.0.sheet
                && p.0.at.col == q.0.at.col
                && p.0.at.row + 1 == q.0.at.row
                && Arc::ptr_eq(&p.1, &q.1)
                && (p.2.0 + 1, p.2.1) == q.2
        };
        let mut i = 0;
        while i < copies.len() {
            let mut j = i + 1;
            while j < copies.len() && continues(&copies[j - 1], &copies[j]) {
                j += 1;
            }
            let (addr, tree, offset) = copies[i].clone();
            self.join_line(addr, (j - i) as u32, &tree, offset);
            i = j;
        }
    }

    /// Takes the copy in `addr` out of its run, shortening or splitting
    /// it. Does nothing for a cell in no run.
    pub(super) fn leave_run(&mut self, addr: Addr) {
        let Some(id) = self.runs.holding(addr) else {
            return;
        };
        let run = self.drop_run(id);
        // The one copy's place is reckoned rather than looked for, or
        // writing over a long run cell by cell would walk all of it for
        // each.
        let k = match run.way {
            Way::Down => addr.at.row - run.first.row,
            Way::Across => addr.at.col - run.first.col,
        };
        self.add_piece(&run, 0, k);
        self.add_piece(&run, k + 1, run.len);
    }

    /// Takes the copies on `sheet` in the cells `hit` picks out of their
    /// runs at once.
    pub(super) fn leave_runs_where(&mut self, sheet: SheetId, hit: impl Fn(CellRef) -> bool) {
        let on_sheet = (sheet, 0, 0)..=(sheet, u32::MAX, u32::MAX);
        let ids: Vec<u32> = self
            .runs
            .down
            .range(on_sheet.clone())
            .chain(self.runs.across.range(on_sheet))
            .map(|(_, id)| *id)
            .filter(|id| {
                let run = &self.runs.runs[id];
                (0..run.len).any(|k| hit(run.cell(k)))
            })
            .collect();
        for id in ids {
            let run = self.drop_run(id);
            self.add_pieces(&run, &hit);
        }
    }

    /// Adds the pieces of a dropped run between the copies `gone` picks.
    fn add_pieces(&mut self, run: &Run, gone: impl Fn(CellRef) -> bool) {
        let mut k = 0;
        while k < run.len {
            if gone(run.cell(k)) {
                k += 1;
                continue;
            }
            let start = k;
            while k < run.len && !gone(run.cell(k)) {
                k += 1;
            }
            self.add_piece(run, start, k);
        }
    }

    /// Adds the copies `from` to `to` (not included) of a dropped run, if
    /// there are any.
    fn add_piece(&mut self, run: &Run, from: u32, to: u32) {
        if from >= to {
            return;
        }
        let (rows, cols) = run.offset_of(from);
        self.add_run(Run {
            tree: run.tree.clone(),
            sheet: run.sheet,
            way: run.way,
            first: run.cell(from),
            len: to - from,
            offset: (rows as i32, cols as i32),
            linked: Vec::new(),
        });
    }

    /// Registers a run and what it reads.
    fn add_run(&mut self, mut run: Run) {
        run.linked = run.unions();
        let linked = run.linked.clone();
        let id = Arc::make_mut(&mut self.runs).insert(run);
        for (sheet, range) in linked {
            self.dependents.insert(sheet, range, token(id));
        }
    }

    /// Takes run `id` out, with what it reads.
    fn drop_run(&mut self, id: u32) -> Run {
        let run = Arc::make_mut(&mut self.runs).take(id);
        for (sheet, range) in &run.linked {
            self.dependents.remove(*sheet, *range, token(id));
        }
        run
    }

    /// Replaces each run's entry among `found` (from the dependency
    /// index, for a change to `cell`) with the copies in it that read
    /// `cell`.
    pub(super) fn expand_runs(&self, cell: Addr, found: &mut Vec<Addr>) {
        if !found.iter().any(|a| a.sheet == RUN_SHEET) {
            return;
        }
        let mut copies = Vec::new();
        found.retain(|a| {
            if a.sheet != RUN_SHEET {
                return true;
            }
            if let Some(run) = self.runs.runs.get(&a.at.row) {
                run.readers_of(cell.sheet, cell.at, &mut copies);
            }
            false
        });
        found.extend(copies);
    }

    /// Replaces each run's entry among `found` with every copy in it.
    pub(super) fn every_copy_in_runs(&self, found: &mut Vec<Addr>) {
        if !found.iter().any(|a| a.sheet == RUN_SHEET) {
            return;
        }
        let mut copies = Vec::new();
        found.retain(|a| {
            if a.sheet != RUN_SHEET {
                return true;
            }
            if let Some(run) = self.runs.runs.get(&a.at.row) {
                copies.extend((0..run.len).map(|k| Addr {
                    sheet: run.sheet,
                    at: run.cell(k),
                }));
            }
            false
        });
        found.extend(copies);
        found.sort_unstable();
        found.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The copies a brute force over every `k` finds.
    fn by_hand(a: i64, ma: bool, b: i64, mb: bool, x: i64, len: i64) -> Vec<i64> {
        (0..len)
            .filter(|&k| {
                let (p, q) = (a + i64::from(ma) * k, b + i64::from(mb) * k);
                p.min(q) <= x && x <= p.max(q)
            })
            .collect()
    }

    #[test]
    fn copies_covering_a_cell_are_found_exactly() {
        for a in -3..8 {
            for b in -3..8 {
                for (ma, mb) in [(false, false), (true, true), (true, false), (false, true)] {
                    for x in -2..12 {
                        let found: Vec<i64> = copies_covering(a, ma, b, mb, x, 6)
                            .into_iter()
                            .flat_map(|(lo, hi)| lo..=hi)
                            .collect();
                        assert_eq!(found, by_hand(a, ma, b, mb, x, 6), "{a} {ma} {b} {mb} {x}");
                    }
                }
            }
        }
    }
}
