//! What a formula reads the values of when it runs, as against the
//! references in its text: `IF(FALSE,A1,5)`, `INDEX(A1:A5,3)`,
//! `ROW(A1:A3)` and `LET(r,A1:A3,ROWS(r))` name A1 and never look at it.
//!
//! Every reference in a formula's text links it to the cells it names
//! ([`Book::dependencies`]), which is the order a calculation goes by, and
//! which line edits and tracing need. A formula goes round in a circle only
//! through the values it uses, though, and Excel finds that out by running
//! it: a circular reference is a cell met while it is still being worked
//! out, so `=IF(B1,A1,5)` in A1 is one while B1 is TRUE and none while it
//! is FALSE. So when a calculation finds cells waiting on one another,
//! [`Book::settle`] runs their formulas and watches what they read. The
//! first read that meets a cell not worked out yet is what a formula waits
//! for; what it does after that rests on a value that may change, and is
//! not looked at.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::calc::source_cycles;
use super::deps::{FastMap, FastSet};
use super::spill::intersection;
use super::{Addr, Book};
use crate::calc_run::stopped;
use crate::formula::{self, CellSource, Expr, Watch};
use crate::{CellRange, CellRef, CellValue, ExternalSheet, ExternalTarget, SheetId};

/// The cells a calculation has yet to work out.
#[derive(Default)]
pub(super) struct Unsettled {
    /// The rows of them in each column, so that a range is looked up by
    /// what it holds and not by what is beside it.
    rows: BTreeMap<(SheetId, u32), BTreeSet<u32>>,
    /// The cells that show in more than themselves, and where: the arrays
    /// that spill and the data tables.
    areas: BTreeMap<Addr, CellRange>,
}

impl Unsettled {
    pub(super) fn contains(&self, cell: Addr) -> bool {
        self.rows
            .get(&(cell.sheet, cell.at.col))
            .is_some_and(|rows| rows.contains(&cell.at.row))
    }

    /// Plain cells, whatever they show in.
    pub(super) fn of(cells: &[Addr]) -> Self {
        let mut out = Self::default();
        for &cell in cells {
            out.insert(cell, None);
        }
        out
    }

    /// Adds a cell, and where it shows when that is in more than itself.
    fn insert(&mut self, cell: Addr, area: Option<CellRange>) {
        let column = self.rows.entry((cell.sheet, cell.at.col)).or_default();
        column.insert(cell.at.row);
        if let Some(area) = area {
            self.areas.insert(cell, area);
        }
    }

    pub(super) fn settle(&mut self, cell: Addr) {
        if let Some(rows) = self.rows.get_mut(&(cell.sheet, cell.at.col)) {
            rows.remove(&cell.at.row);
        }
        self.areas.remove(&cell);
    }

    /// One of those that show in `range`, `besides` not counted: the last,
    /// or else the first.
    pub(super) fn one_within(
        &self,
        sheet: SheetId,
        range: CellRange,
        besides: Option<Addr>,
        last: bool,
    ) -> Option<Addr> {
        let mut columns = self
            .rows
            .range((sheet, range.start.col)..=(sheet, range.end.col));
        let in_column = |(&(sheet, col), rows): (&(SheetId, u32), &BTreeSet<u32>)| {
            let mut rows = rows
                .range(range.start.row..=range.end.row)
                .map(|&row| Addr {
                    sheet,
                    at: CellRef::new(row, col),
                })
                .filter(|a| Some(*a) != besides);
            if last { rows.next_back() } else { rows.next() }
        };
        let found = match last {
            true => columns.rev().find_map(in_column),
            false => columns.find_map(in_column),
        };
        found.or_else(|| {
            let shows = |(cell, area): (&Addr, &CellRange)| {
                (cell.sheet == sheet
                    && Some(*cell) != besides
                    && intersection(*area, range).is_some())
                .then_some(*cell)
            };
            self.areas.iter().find_map(shows)
        })
    }

    /// Those that show in `range`, up to `most` of them.
    fn within(&self, sheet: SheetId, range: CellRange, most: usize) -> Vec<Addr> {
        let mut out: Vec<Addr> = self
            .rows
            .range((sheet, range.start.col)..=(sheet, range.end.col))
            .flat_map(|(&(sheet, col), rows)| {
                rows.range(range.start.row..=range.end.row)
                    .map(move |&row| Addr {
                        sheet,
                        at: CellRef::new(row, col),
                    })
            })
            .take(most)
            .collect();
        for (cell, area) in &self.areas {
            if out.len() < most
                && cell.sheet == sheet
                && !range.contains(cell.at)
                && intersection(*area, range).is_some()
            {
                out.push(*cell);
            }
        }
        out
    }
}

/// The book as a formula being watched reads it.
struct Watched<'a, F> {
    book: &'a Book,
    /// Which of the cells a read is watched for are in a range, up to so
    /// many of them.
    within: F,
    /// The cells the first such read met.
    met: Mutex<Vec<Addr>>,
    /// Reads are not looked at: that first one is past, or the function
    /// running has said what it uses.
    paused: AtomicBool,
}

impl<F: Fn(SheetId, CellRange, usize) -> Vec<Addr> + Sync> Watched<'_, F> {
    fn read(&self, sheet: SheetId, range: CellRange) {
        if !self.paused.load(Ordering::Relaxed) {
            self.note((self.within)(sheet, range, usize::MAX));
        }
    }

    fn met(&self) -> MutexGuard<'_, Vec<Addr>> {
        self.met.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, met: Vec<Addr>) {
        if !met.is_empty() {
            self.paused.store(true, Ordering::Relaxed);
            *self.met() = met;
        }
    }
}

impl<F: Fn(SheetId, CellRange, usize) -> Vec<Addr> + Sync> Watch for Watched<'_, F> {
    fn waits_in(&self, sheet: SheetId, range: CellRange) -> bool {
        !self.paused.load(Ordering::Relaxed) && !(self.within)(sheet, range, 1).is_empty()
    }

    fn uses(&self, sheet: SheetId, range: CellRange) {
        self.read(sheet, range);
    }

    fn uses_cells(&self, sheet: SheetId, cells: &[CellRef]) {
        if !self.paused.load(Ordering::Relaxed) {
            let met = cells
                .iter()
                .flat_map(|at| (self.within)(sheet, CellRange::single(*at), usize::MAX))
                .collect();
            self.note(met);
        }
    }

    fn filled(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(CellRef)) {
        self.book.for_each_cell(sheet, range, &mut |at, _| f(at));
    }

    fn pause(&self, paused: bool) {
        self.paused
            .store(paused || !self.met().is_empty(), Ordering::Relaxed);
    }
}

impl<F: Fn(SheetId, CellRange, usize) -> Vec<Addr> + Sync> CellSource for Watched<'_, F> {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.read(sheet, CellRange::single(at));
        self.book.value(sheet, at)
    }

    fn for_each_cell(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    ) {
        self.read(sheet, range);
        self.book.for_each_cell(sheet, range, f);
    }

    /// The size of a spill is the value of its formula.
    fn spill_range(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        self.read(sheet, CellRange::single(at));
        self.book.spill_range(sheet, at)
    }

    fn watch(&self) -> Option<&dyn Watch> {
        Some(self)
    }

    fn date_system(&self) -> crate::format::DateSystem {
        CellSource::date_system(self.book)
    }

    fn lookup_cache(&self) -> Option<&formula::LookupCache> {
        CellSource::lookup_cache(self.book)
    }

    fn name(
        &self,
        sheet: SheetId,
        name: &str,
        origin: Option<CellRef>,
    ) -> Option<std::borrow::Cow<'_, Expr>> {
        CellSource::name(self.book, sheet, name, origin)
    }

    fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        CellSource::sheet_by_name(self.book, name)
    }

    fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        CellSource::is_formula(self.book, sheet, at)
    }

    fn pivot_tables(&self) -> &[crate::PivotTable] {
        CellSource::pivot_tables(self.book)
    }

    fn pivot_worked(&self, index: usize) -> Option<crate::PivotOutput> {
        CellSource::pivot_worked(self.book, index)
    }

    fn sheets_between(&self, first: SheetId, last: SheetId) -> Vec<SheetId> {
        CellSource::sheets_between(self.book, first, last)
    }

    fn formula_text(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        CellSource::formula_text(self.book, sheet, at)
    }

    fn sheet_index(&self, sheet: SheetId) -> Option<u32> {
        CellSource::sheet_index(self.book, sheet)
    }

    fn sheet_count(&self) -> u32 {
        CellSource::sheet_count(self.book)
    }

    fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        CellSource::is_row_hidden(self.book, sheet, row)
    }

    fn number_format_code(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        CellSource::number_format_code(self.book, sheet, at)
    }

    fn h_align(&self, sheet: SheetId, at: CellRef) -> crate::style::HAlign {
        CellSource::h_align(self.book, sheet, at)
    }

    fn is_unlocked(&self, sheet: SheetId, at: CellRef) -> bool {
        CellSource::is_unlocked(self.book, sheet, at)
    }

    fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        CellSource::col_width(self.book, sheet, col)
    }

    fn sheet_name(&self, sheet: SheetId) -> Option<String> {
        CellSource::sheet_name(self.book, sheet)
    }

    fn calc_automatic(&self) -> bool {
        CellSource::calc_automatic(self.book)
    }

    fn external_sheet(&self, book: &str, sheet: &str) -> Option<&ExternalSheet> {
        CellSource::external_sheet(self.book, book, sheet)
    }

    fn external_name(&self, book: &str, name: &str) -> Option<ExternalTarget> {
        CellSource::external_name(self.book, book, name)
    }

    fn table_range(
        &self,
        sref: &formula::StructuredRef,
        sheet: SheetId,
        origin: Option<CellRef>,
    ) -> std::result::Result<(SheetId, CellRange), crate::CellError> {
        CellSource::table_range(self.book, sref, sheet, origin)
    }
}

impl Book {
    /// `cells` a calculation has yet to work out, such as those waiting
    /// when it stalled, as [`Book::settle`] takes them.
    pub(super) fn unsettled(&self, cells: impl IntoIterator<Item = Addr>) -> Unsettled {
        let mut out = Unsettled::default();
        for cell in cells {
            self.add_unsettled(cell, &mut out);
        }
        out
    }

    pub(super) fn add_unsettled(&self, cell: Addr, to: &mut Unsettled) {
        let table = self.data_table_standing(cell).map(|t| t.range);
        to.insert(cell, table.or_else(|| self.calc.spills.active_area(cell)));
    }

    /// Runs the formula in `cell`; with what it gives, the cells the first
    /// of its reads that `within` answers for met.
    fn watch(
        &self,
        cell: Addr,
        within: impl Fn(SheetId, CellRange, usize) -> Vec<Addr> + Sync,
    ) -> Option<(formula::Evaluation, Vec<Addr>)> {
        let watched = Watched {
            book: self,
            within,
            met: Mutex::default(),
            paused: AtomicBool::new(false),
        };
        let result = self.work_out(&watched, cell)?;
        let mut met = watched.met().split_off(0);
        met.sort_unstable();
        met.dedup();
        Some((result, met))
    }

    /// Whether the formula in `cell` uses the value of a cell of `area`,
    /// itself not counted unless `area` is that cell alone.
    pub(super) fn uses_values_in(&self, cell: Addr, area: CellRange) -> bool {
        let own = CellRange::single(cell.at);
        self.watch(cell, |sheet, range, _| {
            let hit = (sheet == cell.sheet)
                .then(|| intersection(range, area))
                .flatten();
            match hit {
                Some(hit) if hit != own || area == own => vec![cell],
                _ => Vec::new(),
            }
        })
        .is_some_and(|(_, met)| !met.is_empty())
    }

    /// Works out the cells of `cycle`, which wait on one another by the
    /// references in their formulas (`edges`, from a cell to its readers),
    /// and returns the cells that are done, some of which may be from
    /// elsewhere among the `unsettled`. Those that turn out to use one
    /// another's values in a circle show 0 and are listed as circular
    /// references, or are iterated when the settings say so. Stopped, it
    /// returns those that are done by then.
    pub(super) fn settle(
        &mut self,
        cycle: &[Addr],
        unsettled: &mut Unsettled,
        edges: &FastMap<Addr, Vec<Addr>>,
    ) -> Vec<Addr> {
        let mut known: FastSet<Addr> = cycle.iter().copied().collect();
        let mut queue: VecDeque<Addr> = cycle.iter().copied().collect();
        queue.make_contiguous().sort_unstable();
        // How many cells each formula met that it waits for, and which
        // formulas wait for a cell.
        let mut waiting: FastMap<Addr, usize> = FastMap::default();
        let mut readers: FastMap<Addr, Vec<Addr>> = FastMap::default();
        let mut settled = Vec::new();
        loop {
            while let Some(cell) = queue.pop_front() {
                if stopped() {
                    return settled;
                }
                let met = if self.is_table_only(cell) {
                    // A data table has no formula to run: it waits for all
                    // that feed it.
                    let mut feeders: Vec<Addr> = known
                        .iter()
                        .filter(|c| unsettled.contains(**c) && **c != cell)
                        .filter(|c| edges.get(*c).is_some_and(|r| r.contains(&cell)))
                        .copied()
                        .collect();
                    feeders.sort_unstable();
                    if feeders.is_empty() && !self.compute_data_table_when_due(cell) {
                        return settled;
                    }
                    feeders
                } else {
                    let watched = self.watch(cell, |sheet, range, most| {
                        unsettled.within(sheet, range, most)
                    });
                    if watched.as_ref().is_some_and(|(r, _)| r.unfinished) && stopped() {
                        return settled;
                    }
                    match watched {
                        Some((mut result, met)) if met.is_empty() => {
                            self.record(cell, &mut result);
                            let shown = self.place(cell, result.value, result.spill);
                            self.set_result(cell, shown);
                            met
                        }
                        Some((_, met)) => met,
                        None => Vec::new(),
                    }
                };
                if met.is_empty() {
                    finish(cell, unsettled, &mut waiting, &mut readers, &mut queue);
                    settled.push(cell);
                    continue;
                }
                waiting.insert(cell, met.len());
                for m in met {
                    readers.entry(m).or_default().push(cell);
                    if known.insert(m) {
                        queue.push_back(m);
                    }
                }
            }
            if waiting.is_empty() {
                return settled;
            }
            // A data table whose formulas read its own results is not a
            // circular reference: as in Excel it is worked out from the
            // results as they stand, and the formulas then read the new
            // ones.
            let mut stuck: Vec<Addr> = waiting.keys().copied().collect();
            stuck.sort_unstable();
            let tables: Vec<Addr> = stuck
                .iter()
                .filter(|c| self.is_table_only(**c))
                .copied()
                .collect();
            let through = if !tables.is_empty() {
                for &cell in &tables {
                    if !self.compute_data_table_when_due(cell) {
                        return settled;
                    }
                }
                tables
            } else if self.settings.iterative {
                if !self.iterate_cycle(&stuck) {
                    return settled;
                }
                stuck
            } else {
                let circular: Vec<Addr> = source_cycles(&waiting, &readers)
                    .into_iter()
                    .flatten()
                    .collect();
                for &cell in &circular {
                    self.calc.spills.clear(cell);
                    self.set_result(cell, CellValue::Number(0.));
                    self.calc.circular.insert(cell);
                }
                circular
            };
            // Every member settles before any reader is released, so no
            // member is computed again from the others' new values.
            for cell in &through {
                waiting.remove(cell);
            }
            for &cell in &through {
                finish(cell, unsettled, &mut waiting, &mut readers, &mut queue);
            }
            settled.extend(through);
        }
    }

    /// Whether `cell` stands for a data table and holds no formula.
    fn is_table_only(&self, cell: Addr) -> bool {
        self.is_data_table_anchor(cell) && self.cell(cell).is_none_or(|c| c.formula().is_none())
    }
}

/// Marks `cell` as worked out and queues the formulas that waited for it
/// alone.
fn finish(
    cell: Addr,
    unsettled: &mut Unsettled,
    waiting: &mut FastMap<Addr, usize>,
    readers: &mut FastMap<Addr, Vec<Addr>>,
    queue: &mut VecDeque<Addr>,
) {
    unsettled.settle(cell);
    for reader in readers.remove(&cell).unwrap_or_default() {
        if let Some(n) = waiting.get_mut(&reader) {
            *n -= 1;
            if *n == 0 {
                waiting.remove(&reader);
                queue.push_back(reader);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellRange, CellRef, SheetId};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn with(cells: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in cells {
            book.apply(&[(s, at(cell), (*input).to_owned())]);
        }
        (book, s)
    }

    /// What Excel 365 showed for each formula in A1, with no circular
    /// reference reported (over COM, 2026-12-24).
    #[test]
    fn a_formula_may_ask_where_its_own_cell_is() {
        for (formula, want) in [
            ("=ROW(A1)", "1"),
            ("=ROWS(A:A)", "1048576"),
            ("=COLUMNS(1:1)", "16384"),
            ("=COLUMN(A1)", "1"),
            ("=SUM(ROW(A1:A3))", "6"),
            ("=AREAS((A1,B1))", "2"),
            ("=ISREF(A1)", "TRUE"),
            ("=SHEET(A1)", "1"),
            ("=SHEETS(A1)", "1"),
            ("=ISFORMULA(A1)", "TRUE"),
            ("=FORMULATEXT(A1)", "=FORMULATEXT(A1)"),
            (r#"=CELL("row",A1)"#, "1"),
            (r#"=CELL("address",A1)"#, "$A$1"),
            ("=OFFSET(A1,1,1)", "0"),
            ("=ROW(OFFSET(A1,1,1))", "2"),
            ("=ROW(INDEX(A1:A5,3))", "3"),
            (r#"=ROW(INDIRECT("A1"))"#, "1"),
            ("=ROW((A1))", "1"),
            ("=ROWS(A1:B2 A1:A3)", "2"),
            ("=ROW(A1:INDEX(A1:A5,3))", "1"),
            ("=ROWS(IF(TRUE,A1:A3))", "3"),
            ("=ROW(CHOOSE(1,A1,B1))", "1"),
            ("=ROWS(OFFSET(A1,0,0,3,1))", "3"),
            ("=ROWS(Sheet1!A1:A3)", "3"),
        ] {
            let (book, s) = with(&[("A1", formula)]);
            assert_eq!(
                book.display(s, at("A1")).as_deref(),
                Some(want),
                "{formula}"
            );
            assert!(book.circular_references().is_empty(), "{formula}");
        }
    }

    #[test]
    fn a_formula_that_uses_its_own_value_is_still_circular() {
        for formula in [
            "=ROWS(A1+1)",
            r#"=CELL("contents",A1)"#,
            r#"=CELL("type",A1)"#,
            "=TYPE(A1)",
            "=ISBLANK(A1)",
            "=COUNTBLANK(A1)",
            "=ROW(A1)+A1",
            "=SUM(OFFSET(A1,0,0,3,1))",
            "=FILTER(A1:A3,B1:B3>-1,7)",
        ] {
            let (book, s) = with(&[("A1", formula)]);
            assert_eq!(book.circular_references(), [(s, at("A1"))], "{formula}");
        }
    }

    /// As Excel 365 has it (over COM, 2026-12-27): rows none of which are
    /// kept are not looked at, nor what comes after a cell of a matrix that
    /// is no number.
    #[test]
    fn cells_that_are_not_come_to_make_no_circle() {
        for (cells, formula, shown) in [
            (vec![], "=FILTER(E1:E3,H1:H3>1/0)", "#DIV/0!"),
            (vec![], "=FILTER(E1:E3,H1:H3>1,7)", "7"),
            (vec![("D1", "=NA()")], "=MMULT(D1:E2,H1:H1)", "#N/A"),
            (vec![("D1", "x")], "=MMULT(D1:E2,H1:H1)", "#VALUE!"),
        ] {
            let (book, s) = with(&[cells, vec![("E1", formula)]].concat());
            assert_eq!(book.circular_references(), [], "{formula}");
            let is = book.display(s, at("E1"));
            assert_eq!(is.as_deref(), Some(shown), "{formula}");
        }
        let cells = [("D1", "1"), ("D2", "2"), ("E2", "=NA()"), ("H1", "4")];
        let (book, s) = with(&[&cells[..], &[("E1", "=MMULT(D1:E2,H1:H1)")]].concat());
        assert_eq!(book.circular_references(), [(s, at("E1"))]);
    }

    /// As Excel 365 has them (over COM, 2026-12-27): what is wrong with a
    /// matrix of one cell comes first, of either argument.
    #[test]
    fn mmult_gives_the_error_of_a_cell_before_that_of_a_matrix() {
        let cells = [
            ("A1", "x"),
            ("B1", "1"),
            ("A2", "2"),
            ("B2", "3"),
            ("C1", "x"),
            ("C2", "=NA()"),
            ("D1", "=\"x\"+1"),
            ("F1", "=1/0"),
            ("F2", "1"),
            ("H1", "=NA()"),
            ("I1", "=1/0"),
            ("J1", "5"),
        ];
        for (formula, shown) in [
            ("=MMULT(A1:B2,H1:H1)", "#N/A"),
            ("=MMULT(H1:H1,A1:B2)", "#N/A"),
            ("=MMULT(A1:B2,J1:J1)", "#VALUE!"),
            ("=MMULT(C1:C2,I1)", "#DIV/0!"),
            ("=MMULT(D1,H1)", "#VALUE!"),
            ("=MMULT(H1,D1)", "#N/A"),
            ("=MMULT(A1:B2,F1:F2)", "#VALUE!"),
            ("=MMULT(B1:B2,H1:I1)", "#N/A"),
            ("=MMULT(G1,H1)", "#VALUE!"),
            ("=MMULT({\"a\",1},{#N/A})", "#VALUE!"),
        ] {
            let (book, s) = with(&[&cells[..], &[("L1", formula)]].concat());
            let is = book.display(s, at("L1"));
            assert_eq!(is.as_deref(), Some(shown), "{formula}");
        }
    }

    /// A column that sums itself by a key, row upon row, has every row
    /// waiting on every other by its references. Each is run about once.
    #[test]
    fn a_long_column_that_sums_itself_by_a_key_settles() {
        const ROWS: u32 = 1000;
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut edits = Vec::new();
        for r in 0..ROWS {
            // The keys run down, so each row waits for the one below it.
            edits.push((s, CellRef::new(r, 0), (ROWS - r).to_string()));
            let n = r + 1;
            edits.push((s, CellRef::new(r, 1), format!("=SUMIFS(B:B,A:A,A{n}-1)+1")));
        }
        let started = std::time::Instant::now();
        book.apply(&edits);
        assert_eq!(book.display(s, at("B1")).as_deref(), Some("1000"));
        assert!(book.circular_references().is_empty());
        assert!(started.elapsed().as_secs() < 120, "{:?}", started.elapsed());
    }

    #[test]
    fn rows_fill_the_rows_they_name() {
        let shown = |book: &Book, s| ["C1", "C2", "C3"].map(|c| book.display(s, at(c)).unwrap());
        // Spilled, and as a Ctrl+Shift+Enter array.
        let (book, s) = with(&[("C1", "=ROW(1:3)")]);
        assert_eq!(shown(&book, s), ["1", "2", "3"]);
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_array_formula(s, CellRange::new(at("C1"), at("C3")), "=ROW(1:3)")
            .unwrap();
        assert_eq!(shown(&book, s), ["1", "2", "3"]);
        assert!(book.circular_references().is_empty());
    }

    #[test]
    fn cells_that_ask_about_one_another_settle_in_any_order() {
        let (mut book, s) = with(&[
            ("A1", "=ROW(B1)+C1"),
            ("B1", "=A1*2"),
            ("C1", "5"),
            ("D1", "=ISFORMULA(D2)"),
            ("D2", "=D1"),
        ]);
        assert_eq!(book.display(s, at("B1")).as_deref(), Some("12"));
        assert_eq!(book.display(s, at("D2")).as_deref(), Some("TRUE"));
        book.apply(&[(s, at("C1"), "6".to_owned())]);
        assert_eq!(book.display(s, at("B1")).as_deref(), Some("14"));
        assert!(book.circular_references().is_empty());
        // A true cycle beside such a link is still found, and only it.
        book.apply(&[(s, at("C1"), "=B1".to_owned())]);
        assert_eq!(book.circular_references().len(), 3);
        // Names go through to what they stand for.
        book.define_name("Rows", None, "Sheet1!$A$5:$A$9").unwrap();
        book.apply(&[(s, at("A5"), "=ROWS(Rows)".to_owned())]);
        assert_eq!(book.display(s, at("A5")).as_deref(), Some("5"));
    }
}
