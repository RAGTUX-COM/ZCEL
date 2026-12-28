//! A sheet's cells, kept by rows so that reading a range touches only the
//! rows it spans and the cells in them, in row-major order, however much
//! else the sheet holds.
//!
//! Rows are grouped in pages of [`PAGE_ROWS`], and each row is a vector of
//! its cells sorted by column. Pages and rows sit behind `Arc`: cloning a
//! sheet (as saving in the background does) copies one pointer per page,
//! and a later edit copies only the page and the row it changes.

use std::fmt;
use std::sync::Arc;

use super::Cell;
use crate::{Axis, CellRange, CellRef, LinesMap, MAX_ROWS};

const PAGE_BITS: u32 = 6;
const PAGE_ROWS: u32 = 1 << PAGE_BITS;
const ROW_MASK: u32 = PAGE_ROWS - 1;

/// One row's cells, sorted by column.
type Row = Vec<(u32, Cell)>;

#[derive(Clone)]
struct Page {
    /// How many of its rows hold something.
    occupied: u32,
    rows: [Option<Arc<Row>>; PAGE_ROWS as usize],
}

impl Page {
    fn new() -> Self {
        Self {
            occupied: 0,
            rows: std::array::from_fn(|_| None),
        }
    }
}

/// The occupied cells of one sheet.
#[derive(Clone, Default)]
pub(super) struct Cells {
    /// By page number (`row / PAGE_ROWS`), up to the last page that holds
    /// something.
    pages: Vec<Option<Arc<Page>>>,
    len: usize,
    /// Occupied cells in each column, up to the last occupied column.
    col_counts: Vec<u32>,
}

impl fmt::Debug for Cells {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// Where `col` is or would go in a row. A row filled from column A has
/// each cell at its column's index, which saves the search.
fn find(row: &[(u32, Cell)], col: u32) -> Result<usize, usize> {
    if let Some((c, _)) = row.get(col as usize)
        && *c == col
    {
        return Ok(col as usize);
    }
    row.binary_search_by_key(&col, |(c, _)| *c)
}

/// The index of the first cell of a row at or after `col`.
fn lower_bound(row: &[(u32, Cell)], col: u32) -> usize {
    match find(row, col) {
        Ok(i) | Err(i) => i,
    }
}

impl Cells {
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether these are the cells of a copy, neither changed since. Cells
    /// that are equal but in rows of their own do not count.
    pub fn is_shared_with(&self, other: &Self) -> bool {
        let same = |(a, b): (&Option<Arc<Page>>, &Option<Arc<Page>>)| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.pages.len() == other.pages.len() && self.pages.iter().zip(&other.pages).all(same)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn row(&self, row: u32) -> Option<&Row> {
        let page = self.pages.get((row >> PAGE_BITS) as usize)?.as_deref()?;
        page.rows[(row & ROW_MASK) as usize].as_deref()
    }

    /// The cells of `row`, sorted by column.
    fn row_cells(&self, row: u32) -> &[(u32, Cell)] {
        self.row(row).map_or(&[], Vec::as_slice)
    }

    /// A row that holds something, for changing it in place.
    fn row_mut(&mut self, row: u32) -> Option<&mut Row> {
        let page = self.pages.get_mut((row >> PAGE_BITS) as usize)?.as_mut()?;
        let page = Arc::make_mut(page);
        page.rows[(row & ROW_MASK) as usize]
            .as_mut()
            .map(Arc::make_mut)
    }

    pub fn get(&self, at: &CellRef) -> Option<&Cell> {
        let row = self.row(at.row)?;
        find(row, at.col).ok().map(|i| &row[i].1)
    }

    pub fn get_mut(&mut self, at: &CellRef) -> Option<&mut Cell> {
        // Look before copying a shared page or row for nothing.
        let i = find(self.row(at.row)?, at.col).ok()?;
        Some(&mut self.row_mut(at.row)?[i].1)
    }

    pub fn contains_key(&self, at: &CellRef) -> bool {
        self.get(at).is_some()
    }

    /// Stores a cell, returning the one it replaced.
    pub fn insert(&mut self, at: CellRef, cell: Cell) -> Option<Cell> {
        let p = (at.row >> PAGE_BITS) as usize;
        if self.pages.len() <= p {
            self.pages.resize(p + 1, None);
        }
        let page = Arc::make_mut(self.pages[p].get_or_insert_with(|| Arc::new(Page::new())));
        let slot = &mut page.rows[(at.row & ROW_MASK) as usize];
        if slot.is_none() {
            page.occupied += 1;
        }
        let row = Arc::make_mut(slot.get_or_insert_with(Default::default));
        match find(row, at.col) {
            Ok(i) => Some(std::mem::replace(&mut row[i].1, cell)),
            Err(i) => {
                // Rows are many and mostly filled once, left to right:
                // a row of one cell holds exactly one (a sheet with a
                // single column is all such rows), short rows double,
                // and longer ones grow by a quarter.
                if row.len() == row.capacity() {
                    let more = match row.len() {
                        0 => 1,
                        n if n < 8 => n,
                        n => n / 4,
                    };
                    row.reserve_exact(more);
                }
                row.insert(i, (at.col, cell));
                self.len += 1;
                let c = at.col as usize;
                if self.col_counts.len() <= c {
                    self.col_counts.resize(c + 1, 0);
                }
                self.col_counts[c] += 1;
                None
            }
        }
    }

    pub fn remove(&mut self, at: &CellRef) -> Option<Cell> {
        let i = find(self.row(at.row)?, at.col).ok()?;
        let p = (at.row >> PAGE_BITS) as usize;
        let page = Arc::make_mut(self.pages[p].as_mut().expect("the row exists"));
        let slot = &mut page.rows[(at.row & ROW_MASK) as usize];
        let row = Arc::make_mut(slot.as_mut().expect("the row exists"));
        let (_, cell) = row.remove(i);
        if row.is_empty() {
            *slot = None;
            page.occupied -= 1;
            if page.occupied == 0 {
                self.pages[p] = None;
                self.trim_pages();
            }
        }
        self.len -= 1;
        self.uncount_col(at.col);
        Some(cell)
    }

    fn uncount_col(&mut self, col: u32) {
        self.col_counts[col as usize] -= 1;
        while self.col_counts.last() == Some(&0) {
            self.col_counts.pop();
        }
    }

    fn trim_pages(&mut self) {
        while matches!(self.pages.last(), Some(None)) {
            self.pages.pop();
        }
    }

    /// The last row that holds something.
    pub fn last_row(&self) -> Option<u32> {
        let p = self.pages.len().checked_sub(1)?;
        let page = self.pages[p].as_deref()?;
        let r = page.rows.iter().rposition(Option::is_some)?;
        Some(((p as u32) << PAGE_BITS) + r as u32)
    }

    /// The last column that holds something.
    pub fn last_col(&self) -> Option<u32> {
        self.col_counts.len().checked_sub(1).map(|c| c as u32)
    }

    /// How many cells of column `col` hold something.
    pub fn col_len(&self, col: u32) -> usize {
        self.col_counts.get(col as usize).map_or(0, |n| *n as usize)
    }

    /// The occupied cells of `range`, in row-major order. Takes time in
    /// the rows of `range` that hold something and the cells found, not in
    /// the size of the sheet.
    pub fn range(&self, range: CellRange) -> RangeIter<'_> {
        let last_row = self.last_row().map_or(0, |r| r.min(range.end.row));
        let empty = self.last_row().is_none_or(|r| r < range.start.row)
            || self.last_col().is_none_or(|c| c < range.start.col);
        RangeIter {
            cells: self,
            range,
            next_row: if empty { u32::MAX } else { range.start.row },
            last_row,
            row: 0,
            current: [].iter(),
        }
    }

    /// Every occupied cell, in row-major order.
    pub fn iter(&self) -> RangeIter<'_> {
        self.range(CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(u32::MAX - 1, u32::MAX - 1),
        ))
    }

    pub fn keys(&self) -> impl Iterator<Item = CellRef> + '_ {
        self.iter().map(|(at, _)| at)
    }

    pub fn values(&self) -> impl Iterator<Item = &Cell> + '_ {
        self.iter().map(|(_, cell)| cell)
    }

    /// The nearest occupied cell of `row` before (`forward` false) or
    /// after `col`.
    pub fn next_in_row(&self, row: u32, col: u32, forward: bool) -> Option<u32> {
        let cells = self.row_cells(row);
        if forward {
            let i = match find(cells, col) {
                Ok(i) => i + 1,
                Err(i) => i,
            };
            cells.get(i).map(|(c, _)| *c)
        } else {
            let i = lower_bound(cells, col);
            i.checked_sub(1).map(|i| cells[i].0)
        }
    }

    /// The nearest occupied cell of column `col` above (`forward` false)
    /// or below `row`. Skips pages that hold nothing.
    pub fn next_in_col(&self, col: u32, row: u32, forward: bool) -> Option<u32> {
        if self.col_len(col) == 0 {
            return None;
        }
        if forward {
            let next = row.checked_add(1).filter(|r| *r < MAX_ROWS)?;
            let below = CellRange::new(CellRef::new(next, col), CellRef::new(MAX_ROWS - 1, col));
            return self.range(below).next().map(|(at, _)| at.row);
        }
        let mut r = row.min(self.last_row()? + 1);
        while r > 0 {
            r -= 1;
            match self.pages.get((r >> PAGE_BITS) as usize) {
                Some(Some(page)) => {
                    if let Some(cells) = page.rows[(r & ROW_MASK) as usize].as_deref()
                        && find(cells, col).is_ok()
                    {
                        return Some(r);
                    }
                }
                // Jump to the last row of the page before.
                _ => r &= !ROW_MASK,
            }
        }
        None
    }

    /// Moves cells for rows or columns inserted or deleted, returning the
    /// cells that were deleted, in row-major order. Rows move whole, so
    /// inserting or deleting rows costs the number of rows after the edit,
    /// not the number of cells.
    pub fn shift(&mut self, edit: &impl LinesMap) -> Vec<(CellRef, Cell)> {
        match edit.axis() {
            Axis::Rows => self.shift_rows(edit),
            Axis::Cols => self.shift_cols(edit),
        }
    }

    fn shift_rows(&mut self, edit: &impl LinesMap) -> Vec<(CellRef, Cell)> {
        let mut moved: Vec<(u32, Arc<Row>)> = Vec::new();
        let first_page = (edit.first() >> PAGE_BITS) as usize;
        for p in first_page..self.pages.len() {
            let Some(page) = self.pages[p].as_mut() else {
                continue;
            };
            let page = Arc::make_mut(page);
            for (i, slot) in page.rows.iter_mut().enumerate() {
                let r = ((p as u32) << PAGE_BITS) + i as u32;
                if r < edit.first() {
                    continue;
                }
                if let Some(row) = slot.take() {
                    page.occupied -= 1;
                    moved.push((r, row));
                }
            }
            if page.occupied == 0 {
                self.pages[p] = None;
            }
        }
        let mut deleted = Vec::new();
        for (r, row) in moved {
            match edit.line(r) {
                Some(to) => self.put_row(to, row),
                None => {
                    let row = Arc::try_unwrap(row).unwrap_or_else(|shared| (*shared).clone());
                    for (col, cell) in row {
                        self.len -= 1;
                        self.uncount_col(col);
                        deleted.push((CellRef::new(r, col), cell));
                    }
                }
            }
        }
        self.trim_pages();
        deleted
    }

    /// Puts a whole row where there is none.
    fn put_row(&mut self, at: u32, row: Arc<Row>) {
        let p = (at >> PAGE_BITS) as usize;
        if self.pages.len() <= p {
            self.pages.resize(p + 1, None);
        }
        let page = Arc::make_mut(self.pages[p].get_or_insert_with(|| Arc::new(Page::new())));
        let slot = &mut page.rows[(at & ROW_MASK) as usize];
        debug_assert!(slot.is_none(), "rows are taken out before any goes back");
        page.occupied += 1;
        *slot = Some(row);
    }

    fn shift_cols(&mut self, edit: &impl LinesMap) -> Vec<(CellRef, Cell)> {
        let mut deleted = Vec::new();
        if self.last_col().is_none_or(|c| c < edit.first()) {
            return deleted;
        }
        for p in 0..self.pages.len() {
            let Some(page) = self.pages[p].as_mut() else {
                continue;
            };
            let touches = page
                .rows
                .iter()
                .flatten()
                .any(|row| row.last().is_some_and(|(c, _)| *c >= edit.first()));
            if !touches {
                continue;
            }
            let page = Arc::make_mut(page);
            for (i, slot) in page.rows.iter_mut().enumerate() {
                let Some(shared) = slot.as_mut() else {
                    continue;
                };
                if shared.last().is_none_or(|(c, _)| *c < edit.first()) {
                    continue;
                }
                let r = ((p as u32) << PAGE_BITS) + i as u32;
                let row = Arc::make_mut(shared);
                let from = lower_bound(row, edit.first());
                let tail: Vec<(u32, Cell)> = row.drain(from..).collect();
                for (col, cell) in tail {
                    match edit.line(col) {
                        Some(to) => row.push((to, cell)),
                        None => deleted.push((CellRef::new(r, col), cell)),
                    }
                }
                if row.is_empty() {
                    *slot = None;
                    page.occupied -= 1;
                }
            }
            if page.occupied == 0 {
                self.pages[p] = None;
            }
        }
        self.trim_pages();
        self.len -= deleted.len();
        let mut counts = Vec::new();
        for (col, n) in self.col_counts.iter().enumerate() {
            if let Some(to) = edit.line(col as u32) {
                let to = to as usize;
                if counts.len() <= to {
                    counts.resize(to + 1, 0);
                }
                counts[to] += n;
            }
        }
        while counts.last() == Some(&0) {
            counts.pop();
        }
        self.col_counts = counts;
        deleted.sort_unstable_by_key(|(at, _)| *at);
        deleted
    }
}

impl Extend<(CellRef, Cell)> for Cells {
    fn extend<T: IntoIterator<Item = (CellRef, Cell)>>(&mut self, iter: T) {
        for (at, cell) in iter {
            self.insert(at, cell);
        }
    }
}

impl IntoIterator for Cells {
    type Item = (CellRef, Cell);
    type IntoIter = std::vec::IntoIter<(CellRef, Cell)>;

    /// Every cell, in row-major order.
    fn into_iter(self) -> Self::IntoIter {
        let mut out = Vec::with_capacity(self.len);
        for (p, page) in self.pages.into_iter().enumerate() {
            let Some(page) = page else {
                continue;
            };
            let page = Arc::try_unwrap(page).unwrap_or_else(|shared| (*shared).clone());
            for (i, row) in page.rows.into_iter().enumerate() {
                let Some(row) = row else {
                    continue;
                };
                let r = ((p as u32) << PAGE_BITS) + i as u32;
                let row = Arc::try_unwrap(row).unwrap_or_else(|shared| (*shared).clone());
                out.extend(row.into_iter().map(|(c, cell)| (CellRef::new(r, c), cell)));
            }
        }
        out.into_iter()
    }
}

/// The occupied cells of a range, in row-major order (see
/// [`Cells::range`]).
pub(super) struct RangeIter<'a> {
    cells: &'a Cells,
    range: CellRange,
    /// The next row to look at; past `last_row` when done.
    next_row: u32,
    last_row: u32,
    /// The row `current` belongs to.
    row: u32,
    current: std::slice::Iter<'a, (u32, Cell)>,
}

impl<'a> Iterator for RangeIter<'a> {
    type Item = (CellRef, &'a Cell);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((col, cell)) = self.current.next() {
                if *col <= self.range.end.col {
                    return Some((CellRef::new(self.row, *col), cell));
                }
                self.current = [].iter();
            }
            if self.next_row > self.last_row {
                return None;
            }
            let r = self.next_row;
            let p = (r >> PAGE_BITS) as usize;
            match self.cells.pages.get(p) {
                Some(Some(page)) => {
                    self.next_row = r + 1;
                    if let Some(row) = page.rows[(r & ROW_MASK) as usize].as_deref() {
                        let from = lower_bound(row, self.range.start.col);
                        self.row = r;
                        self.current = row[from..].iter();
                    }
                }
                // Nothing on this page: on to the next one.
                _ => self.next_row = ((p as u32) + 1) << PAGE_BITS,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::book::Content;
    use crate::{CellValue, LineEdit};

    fn cell(n: u32) -> Cell {
        Cell {
            text: n.to_string().into(),
            content: Content::Value(CellValue::Number(f64::from(n))),
            implicit: None,
            quoted: false,
        }
    }

    fn number(c: &Cell) -> u32 {
        c.text.parse().unwrap()
    }

    /// A small deterministic generator, so failures repeat.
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

    fn check(cells: &Cells, model: &BTreeMap<CellRef, u32>, rng: &mut Rng, rows: u32, cols: u32) {
        assert_eq!(cells.len(), model.len());
        let all: Vec<(CellRef, u32)> = cells.iter().map(|(at, c)| (at, number(c))).collect();
        let expected: Vec<(CellRef, u32)> = model.iter().map(|(at, n)| (*at, *n)).collect();
        assert_eq!(all, expected, "row-major iteration");
        assert_eq!(cells.last_row(), model.keys().map(|at| at.row).max());
        assert_eq!(cells.last_col(), model.keys().map(|at| at.col).max());
        for _ in 0..20 {
            let (r0, r1) = (rng.next(rows), rng.next(rows));
            let (c0, c1) = (rng.next(cols), rng.next(cols));
            let range = CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
            let got: Vec<CellRef> = cells.range(range).map(|(at, _)| at).collect();
            let want: Vec<CellRef> = model
                .keys()
                .copied()
                .filter(|at| range.contains(*at))
                .collect();
            assert_eq!(got, want, "{range}");
            let at = CellRef::new(rng.next(rows), rng.next(cols));
            assert_eq!(cells.get(&at).map(number), model.get(&at).copied());
            let down = model
                .keys()
                .filter(|a| a.col == at.col && a.row > at.row)
                .map(|a| a.row)
                .min();
            let up = model
                .keys()
                .filter(|a| a.col == at.col && a.row < at.row)
                .map(|a| a.row)
                .max();
            assert_eq!(cells.next_in_col(at.col, at.row, true), down);
            assert_eq!(cells.next_in_col(at.col, at.row, false), up);
            let right = model
                .keys()
                .filter(|a| a.row == at.row && a.col > at.col)
                .map(|a| a.col)
                .min();
            let left = model
                .keys()
                .filter(|a| a.row == at.row && a.col < at.col)
                .map(|a| a.col)
                .max();
            assert_eq!(cells.next_in_row(at.row, at.col, true), right);
            assert_eq!(cells.next_in_row(at.row, at.col, false), left);
        }
    }

    #[test]
    fn matches_an_ordered_map_through_random_edits() {
        let mut rng = Rng(7);
        let (rows, cols) = (700, 40);
        let mut cells = Cells::default();
        let mut model = BTreeMap::new();
        let mut snapshot = None;
        for step in 0..4_000u32 {
            let at = CellRef::new(rng.next(rows), rng.next(cols));
            match rng.next(10) {
                0..=5 => {
                    assert_eq!(
                        cells.insert(at, cell(step)).map(|c| number(&c)),
                        model.insert(at, step)
                    );
                }
                6..=8 => {
                    assert_eq!(cells.remove(&at).map(|c| number(&c)), model.remove(&at));
                }
                _ => {
                    if let Some(c) = cells.get_mut(&at) {
                        *c = cell(step);
                        model.insert(at, step);
                    }
                }
            }
            if step % 500 == 0 {
                check(&cells, &model, &mut rng, rows, cols);
                // A clone keeps what it saw, whatever happens to the original.
                if let Some((copy, seen)) = snapshot.take() {
                    check(&copy, &seen, &mut rng, rows, cols);
                }
                snapshot = Some((cells.clone(), model.clone()));
            }
        }
        check(&cells, &model, &mut rng, rows, cols);
        let all: Vec<(CellRef, u32)> = cells.into_iter().map(|(at, c)| (at, number(&c))).collect();
        assert_eq!(all, model.into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn shifts_match_mapping_every_cell() {
        let mut rng = Rng(11);
        for round in 0..40 {
            let (rows, cols) = (300, 30);
            let mut cells = Cells::default();
            let mut model = BTreeMap::new();
            for n in 0..600 {
                let at = CellRef::new(rng.next(rows), rng.next(cols));
                cells.insert(at, cell(n));
                model.insert(at, n);
            }
            let copy = cells.clone();
            let axis = if round % 2 == 0 {
                Axis::Rows
            } else {
                Axis::Cols
            };
            let size = if axis == Axis::Rows { rows } else { cols };
            let edit = LineEdit {
                axis,
                start: rng.next(size),
                count: 1 + rng.next(5),
                insert: rng.next(2) == 0,
            };
            let deleted: Vec<(CellRef, u32)> = cells
                .shift(&edit)
                .into_iter()
                .map(|(at, c)| (at, number(&c)))
                .collect();
            let mut want_deleted = Vec::new();
            let mut shifted = BTreeMap::new();
            for (at, n) in &model {
                match edit.map_cell(*at) {
                    Some(to) => {
                        shifted.insert(to, *n);
                    }
                    None => want_deleted.push((*at, *n)),
                }
            }
            assert_eq!(deleted, want_deleted, "{edit:?}");
            check(&cells, &shifted, &mut rng, rows + 10, cols + 10);
            check(&copy, &model, &mut rng, rows, cols);
        }
    }

    #[test]
    fn a_clone_shares_rows_until_one_changes() {
        let mut cells = Cells::default();
        for r in 0..200 {
            for c in 0..5 {
                cells.insert(CellRef::new(r, c), cell(r * 10 + c));
            }
        }
        let copy = cells.clone();
        let shared =
            |a: &Cells, b: &Cells, r: u32| std::ptr::eq(a.row(r).unwrap(), b.row(r).unwrap());
        assert!(shared(&cells, &copy, 150));
        *cells.get_mut(&CellRef::new(150, 2)).unwrap() = cell(7);
        assert!(!shared(&cells, &copy, 150), "the changed row is copied");
        assert!(shared(&cells, &copy, 151), "its neighbours are not");
        assert!(shared(&cells, &copy, 10), "nor other pages' rows");
        assert_eq!(copy.get(&CellRef::new(150, 2)).map(number), Some(1502));
    }
}
