//! What recalculation learns by evaluating formulas, beyond their text:
//! which formulas are volatile (NOW, RAND, OFFSET, INDIRECT) and so
//! recalculate on every change, which cells OFFSET, INDIRECT and `A1#`
//! actually read, so formulas run after the cells they read, and where
//! array results spill.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use super::budget::{Budget, text_in};
use super::deps::{FastMap, FastSet, Readers};
use super::spill::Spills;
use super::value_reads::Unsettled;
use super::{Addr, Book, Cell, Content, area as area_of, cells_of};
use crate::calc_run::{self, stopped};
use crate::formula;
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// When and how formulas are recalculated: Excel's calculation options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalcSettings {
    /// Recalculate on every change; otherwise only on request, with the
    /// cell just entered computed on its own.
    pub automatic: bool,
    /// With `automatic`, leave data tables for a request: Excel's
    /// "Automatic except for data tables", which are computed by
    /// [`Book::calculate_now`] and the like.
    pub tables_on_request: bool,
    /// Resolve circular references by going round them, up to
    /// `max_iterations` times or until every number changes by less than
    /// `max_change`. Otherwise the cells on a cycle show 0 and are listed
    /// as circular references.
    pub iterative: bool,
    pub max_iterations: u32,
    pub max_change: f64,
}

impl Default for CalcSettings {
    fn default() -> Self {
        Self {
            automatic: true,
            tables_on_request: false,
            iterative: false,
            max_iterations: 100,
            max_change: 0.001,
        }
    }
}

/// Batches of fewer formulas than this are evaluated where they are:
/// starting threads costs more than it saves.
const PARALLEL_MIN: usize = 2048;

/// How many formulas a thread takes at a time.
const PARALLEL_CHUNK: usize = 256;

/// How many changed cells without a formula it takes to look for their
/// readers all at once.
const MANY_CHANGED: usize = 1000;

fn most_edges() -> usize {
    #[cfg(test)]
    if let Some(most) = tests::MOST_EDGES.get() {
        return most;
    }
    MOST_EDGES
}

/// How many threads evaluate a large batch: one per processor up to
/// eight, or what `ZCEL_CALC_THREADS` says (1 turns the threads off).
pub fn calc_threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        std::env::var("ZCEL_CALC_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)))
            .max(1)
    })
}

/// The most memory a formula may hold while others are evaluated beside
/// it. One that wants more is evaluated again when they are done.
const BYTES_BESIDE_OTHERS: u64 = formula::Room::BYTES / 8;

/// The most bytes of arrays and text kept while a batch is evaluated,
/// before they are put on the sheet. Those after them are evaluated again.
const MOST_BESIDE_OTHERS: u64 = 1 << 28;

/// The most iterations Excel's options and files allow.
const MOST_ITERATIONS: u32 = 32_767;

/// Steps for finding who reads one cell that shows part of an array.
const SPILLED: u64 = 128;

/// The most a recalculation writes down of which formula reads which cell.
/// A column of running totals (`SUM(A$1:A9)`) reads every cell above each,
/// so a few thousand of them come to more than there is memory for. Past
/// this each formula waits for one cell at a time (see [`Parked`]).
const MOST_EDGES: usize = 1 << 23;

/// A formula that waits for one of the cells it reads, and once that is
/// worked out looks for another to wait for.
#[derive(Default)]
struct Parked {
    /// How often it has looked.
    looked: u32,
    /// It does not wait for itself: it found that it reads its own cell as
    /// it ran, which is seen to when it has run.
    not_itself: bool,
}

/// How many times one recalculation puts off a formula that turned out to
/// read cells not yet recalculated, before it settles for what it has.
const MAX_DEFERRALS: u8 = 4;

/// How many times one recalculation goes round again for a cell that
/// started or stopped showing a spilled value. One that still comes and
/// goes then does so for ever.
const MAX_SPILL_MOVES: usize = 8;

/// How many times it goes round again at all. An array sized by what
/// another spills waits a round for it, so a chain of them takes as many
/// rounds as it is long.
const MAX_SPILL_ROUNDS: usize = 1000;

/// After how many cells whose readers were found a calculation asks
/// whether to stop.
const LOOKS: u32 = 256;

impl Book {
    /// Re-evaluates every formula downstream of `changed`, and every volatile
    /// formula and what depends on it, in dependency order. Spills that
    /// grow, shrink or get out of the way go round again for the cells they
    /// reach or leave.
    ///
    /// Formulas on a reference cycle show 0 and are listed as circular
    /// references, unless iterative calculation is on, in which case they
    /// are computed round and round until they settle.
    ///
    /// With automatic calculation off, only the changed cells' own formulas
    /// are computed; what reads them waits for [`Book::calculate_now`].
    pub(super) fn recalculate(&mut self, changed: &[Addr]) {
        if !self.settings.automatic {
            self.recalculate_manually(changed);
            return;
        }
        self.recalculate_now(changed);
    }

    /// [`Book::recalculate`] after cells were written. A data table one of
    /// whose results was written is left alone this once: whoever wrote
    /// there either ends the table or puts the cells back, and finds what
    /// was written still there.
    pub(super) fn recalculate_written(&mut self, changed: &[Addr]) {
        self.calc.tables_written = self.data_tables_holding(changed);
        self.recalculate(changed);
        self.calc.tables_written.clear();
    }

    /// Manual mode: computes the changed cells themselves, each after
    /// those of them it reads, and puts off what else depends on them.
    fn recalculate_manually(&mut self, changed: &[Addr]) {
        let opened = self.open_budget();
        for cell in self.in_reading_order(changed) {
            self.calc.circular.remove(&cell);
            if let Some(mut result) = self.work_out(self, cell) {
                if result.unfinished && stopped() {
                    self.put_off([cell], true);
                    continue;
                }
                self.record(cell, &mut result);
                if self.calc.shown.contains(&cell) {
                    // It shows what it was copied with, and waits.
                    self.calc.pending.insert(cell);
                } else {
                    let shown = self.place(cell, result.value, result.spill);
                    self.set_result(cell, shown);
                }
            } else if self.is_data_table_anchor(cell) {
                // A data table waits like anything else that is not typed.
                self.calc.pending.insert(cell);
            }
            let readers = self.readers_of(cell);
            self.calc.pending.extend(readers);
        }
        if opened {
            self.close_budget(changed);
        }
    }

    /// Starts what a calculation may cost, unless this is part of one that
    /// is running, which then goes on paying.
    fn open_budget(&mut self) -> bool {
        let cells = self.sheets.iter().map(|s| s.grid.cells.len()).sum();
        self.calc.budget.open(cells, self.calc.tables_now)
    }

    /// Ends the calculation of what `changed`. One of nothing but volatile
    /// formulas may come in the middle of an edit, whose own is to follow.
    fn close_budget(&mut self, changed: &[Addr]) {
        self.calc.budget.close();
        if !self.earlier.is_empty() && !changed.is_empty() {
            self.earlier = super::unfinished::Earlier::default();
        }
    }

    /// What the formula in `cell` gives, with `cells` for the book it
    /// reads, out of the calculation's budget; `None` without a formula.
    pub(super) fn work_out(
        &self,
        cells: &dyn formula::CellSource,
        cell: Addr,
    ) -> Option<formula::Evaluation> {
        let f = self.cell(cell).and_then(Cell::formula)?;
        let budget = &self.calc.budget;
        let evaluate = || f.evaluate(cells, cell.sheet, cell.at);
        let (mut result, spent) = formula::within(budget.room(), evaluate);
        budget.evaluated(spent, &mut result, self.shown_by(cell));
        Some(result)
    }

    /// What the formula in `cell` gave last.
    fn shown_by(&self, cell: Addr) -> Option<&CellValue> {
        self.cell(cell).map(Cell::value)
    }

    /// `cells` once each, a formula after those it reads. Those that read
    /// each other in a circle come last, as they were.
    fn in_reading_order(&self, cells: &[Addr]) -> Vec<Addr> {
        let mut left: FastMap<Addr, usize> = cells.iter().map(|&a| (a, 0)).collect();
        // Only what a formula shows has yet to be computed.
        let is_formula = |a: Addr| self.cell(a).and_then(Cell::formula).is_some();
        for &cell in left.clone().keys().filter(|a| is_formula(**a)) {
            for reader in self.readers_of(cell) {
                if let Some(n) = left.get_mut(&reader) {
                    *n += 1;
                }
            }
        }
        let mut order = Vec::with_capacity(left.len());
        let mut ready: Vec<Addr> = (cells.iter().rev().copied())
            .filter(|a| left[a] == 0)
            .collect();
        while let Some(cell) = ready.pop() {
            // A cell named twice was ready twice.
            if left.remove(&cell).is_none() {
                continue;
            }
            order.push(cell);
            if is_formula(cell) {
                for reader in self.readers_of(cell) {
                    if let Some(n) = left.get_mut(&reader) {
                        *n -= 1;
                        if *n == 0 {
                            ready.push(reader);
                        }
                    }
                }
            }
        }
        order.extend(cells.iter().filter(|a| left.remove(a).is_some()));
        order
    }

    /// Computes everything that waited while calculation was manual or was
    /// not finished, and every volatile formula and data table, as Excel's
    /// F9 does.
    pub fn calculate_now(&mut self) {
        self.calc.left.clear();
        let mut pending: Vec<Addr> = std::mem::take(&mut self.calc.pending).into_iter().collect();
        pending.extend(std::mem::take(&mut self.calc.unfinished));
        pending.extend(self.data_table_anchors());
        self.recalculate_on_request(&pending);
    }

    /// [`Book::recalculate_now`] for a calculation somebody asked for,
    /// which computes data tables even when they are left out of
    /// automatic calculation.
    fn recalculate_on_request(&mut self, changed: &[Addr]) {
        let before = std::mem::replace(&mut self.calc.tables_now, true);
        self.recalculate_now(changed);
        self.calc.tables_now = before;
    }

    /// Works out what a calculation that was stopped left, and nothing
    /// else: volatile formulas and circles it came to are not gone through
    /// once more, so the end is that of a calculation nobody stopped.
    pub(super) fn recalculate_left(&mut self, left: &[Addr], asked: bool) {
        let before = std::mem::replace(&mut self.calc.tables_now, asked);
        self.recalculate_as(left, false);
        self.calc.tables_now = before;
    }

    /// Like [`Book::calculate_now`], for the formulas on one sheet only.
    pub fn calculate_sheet(&mut self, sheet: SheetId) {
        let (mut on_sheet, elsewhere): (Vec<Addr>, Vec<Addr>) =
            std::mem::take(&mut self.calc.pending)
                .into_iter()
                .partition(|a| a.sheet == sheet);
        self.calc.pending.extend(elsewhere);
        let unfinished = self.calc.unfinished.iter().copied();
        on_sheet.extend(unfinished.filter(|a| a.sheet == sheet));
        self.calc.unfinished.retain(|a| a.sheet != sheet);
        let tables = self.data_table_anchors();
        on_sheet.extend(tables.into_iter().filter(|a| a.sheet == sheet));
        self.recalculate_on_request(&on_sheet);
    }

    /// Recomputes every formula in the book.
    pub fn calculate_all(&mut self) {
        self.calc.pending.clear();
        self.calc.left.clear();
        self.calc.unfinished.clear();
        let mut formulas: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|s| {
                s.grid
                    .cells
                    .iter()
                    .filter(|(_, c)| c.formula().is_some())
                    .map(move |(at, _)| Addr { sheet: s.id, at })
            })
            .collect();
        formulas.extend(self.data_table_anchors());
        self.recalculate_on_request(&formulas);
    }

    /// Whether formulas wait to be calculated: those of manual mode, and
    /// [`Book::unfinished_formulas`].
    pub fn has_pending_calculation(&self) -> bool {
        !self.calc.pending.is_empty() || !self.calc.unfinished.is_empty()
    }

    /// A count that goes up with every calculation a change or a request
    /// made, to tell whether one did.
    pub fn calculations(&self) -> u64 {
        self.calc.times
    }

    pub fn calc_settings(&self) -> CalcSettings {
        self.settings
    }

    /// Changes the calculation options. Turning automatic calculation on
    /// computes what waited; changing iteration recomputes the cells on
    /// reference cycles.
    pub fn set_calc_settings(&mut self, settings: CalcSettings) {
        let before = self.settings;
        self.settings = settings;
        let tables_waited = before.tables_on_request && !settings.tables_on_request;
        if settings.automatic && (!before.automatic || tables_waited) {
            self.calculate_now();
        }
        let iteration_changed = settings.iterative != before.iterative
            || settings.max_iterations != before.max_iterations
            || settings.max_change != before.max_change;
        if iteration_changed && settings.automatic {
            let cycles: Vec<Addr> = self.calc.circular.iter().copied().collect();
            if !cycles.is_empty() {
                self.recalculate_now(&cycles);
            }
        }
    }

    /// The cells on reference cycles after the last calculation, in sheet
    /// and cell order; empty when iterative calculation resolves them.
    pub fn circular_references(&self) -> Vec<(SheetId, CellRef)> {
        if self.settings.iterative {
            return Vec::new();
        }
        self.calc.circular.iter().map(|a| (a.sheet, a.at)).collect()
    }

    pub(super) fn recalculate_now(&mut self, changed: &[Addr]) {
        self.calc.times += 1;
        self.recalculate_as(changed, true);
    }

    fn recalculate_as(&mut self, changed: &[Addr], whole: bool) {
        let opened = self.open_budget();
        self.recalculate_in_rounds(changed, whole);
        if opened {
            self.close_budget(changed);
        }
        self.tables_copy = None;
    }

    /// Calculates what `changed` until no array moves any more. A `whole`
    /// calculation goes through volatile formulas and circles too.
    fn recalculate_in_rounds(&mut self, changed: &[Addr], whole: bool) {
        let mut seeds: Vec<Addr> = changed.to_vec();
        if whole {
            seeds.extend(self.calc.volatile());
        }
        // Every calculation takes the cycles through their iterations
        // again, whatever was changed, as in Excel.
        if whole && self.settings.iterative {
            seeds.extend(self.calc.circular.iter().copied());
        }
        // Going round a cycle, arrays may grow with every round.
        let rounds = match self.settings.iterative {
            true => MAX_SPILL_MOVES,
            false => MAX_SPILL_ROUNDS,
        };
        let mut moves: FastMap<Addr, usize> = FastMap::default();
        for round in 0..rounds {
            let moving: FastSet<Addr> = self.calc.spills.moving().iter().copied().collect();
            let mut settles = true;
            for cell in moving {
                let n = moves.entry(cell).or_default();
                *n += 1;
                settles &= *n <= MAX_SPILL_MOVES;
            }
            if !settles {
                break;
            }
            seeds.extend(self.calc.spills.take_moved());
            if seeds.is_empty() {
                return;
            }
            // Writing in a spill's way blocks it, and clearing one frees it.
            if self.calc.spills.anchor_count() > 0 {
                seeds.extend(self.calc.spills.anchors_covering_any(&seeds));
            }
            if self.calc.budget.is_spent() {
                self.leave_unfinished(&seeds);
                return;
            }
            if !self.recalculate_once(&seeds, round == 0) {
                return;
            }
            seeds.clear();
        }
        // An array still coming and going reads what it spills into, by
        // way of other cells: without it, it is there, and with it, it is
        // on a circle.
        if !self.settings.iterative {
            let spills = &self.calc.spills;
            for cell in spills.moving() {
                if moves.get(cell).is_some_and(|n| *n > MAX_SPILL_MOVES) {
                    self.calc.circular.extend(spills.anchors_covering(*cell));
                }
            }
        }
    }

    /// Formulas that read `cell`, and for the anchor of a spill, the
    /// formulas reading the cells it spills into. Data tables count as
    /// formulas in their first result cell: one reads the row above and
    /// the column left of its results, and is read by whatever reads any
    /// of its result cells.
    fn readers_of(&self, cell: Addr) -> Vec<Addr> {
        let mut out = self.dependents_of(cell);
        if self
            .grid(cell.sheet)
            .is_some_and(|g| !g.data_tables.is_empty())
        {
            // What the cell shows in: itself, all the results of the
            // table it stands for, all it spills into.
            let mut areas = vec![CellRange::single(cell.at)];
            areas.extend(self.data_table_standing(cell).map(|t| t.range));
            areas.extend(self.calc.spills.active_area(cell));
            self.data_tables_reading(cell.sheet, &areas, &mut out);
            for at in self.data_table_cells(cell) {
                out.extend(self.dependents_of(Addr {
                    sheet: cell.sheet,
                    at,
                }));
            }
            out.sort_unstable();
            out.dedup();
        }
        if let Some(area) = self.calc.spills.active_area(cell) {
            self.calc.budget.charge(SPILLED * area_of(&area));
            for at in cells_of(&area).filter(|at| *at != cell.at) {
                out.extend(self.dependents_of(Addr {
                    sheet: cell.sheet,
                    at,
                }));
            }
            out.sort_unstable();
            out.dedup();
        }
        out
    }

    /// Works out `changed` and all that depends on it once. `false` when
    /// that was stopped, and what is left was put off; the `first` time,
    /// formulas not come to get the value they had.
    fn recalculate_once(&mut self, changed: &[Addr], first: bool) -> bool {
        if stopped() {
            self.put_off(changed.iter().copied(), first);
            return false;
        }
        // Walk the dependents, recording edges and how many affected cells each
        // formula waits on.
        let mut edges: FastMap<Addr, Vec<Addr>> = FastMap::default();
        let mut waiting: FastMap<Addr, usize> = FastMap::default();
        let mut seen: FastSet<Addr> = changed.iter().copied().collect();
        let mut queue: VecDeque<Addr> = seen.iter().copied().collect();
        // Of many changed cells without a formula, such as those of a list
        // that was sorted, it is not written down which formulas read
        // which: they are done at once, so a formula waits for the last.
        let plain = |c: &&Addr| !self.is_calculated(**c);
        let count = seen.iter().filter(plain).count();
        let cells: usize = self.sheets.iter().map(|s| s.grid.cells.len()).sum();
        if count > MANY_CHANGED && count > cells / 16 {
            let (cells, rest): (Vec<Addr>, Vec<Addr>) = queue.iter().partition(plain);
            queue = rest.into();
            let readers = self.formulas_reading_any(&cells);
            for &f in &readers {
                waiting.insert(f, 1);
                if seen.insert(f) {
                    queue.push_back(f);
                }
            }
            edges.insert(cells[cells.len() - 1], readers);
        }
        // Formulas waiting for one cell at a time.
        let mut parked: FastMap<Addr, Parked> = FastMap::default();
        let mut count = 0;
        let mut looks = 0u32;
        while let Some(cell) = queue.pop_front() {
            looks += 1;
            if looks.is_multiple_of(LOOKS) && stopped() {
                break;
            }
            let mut deps = self.readers_of(cell);
            deps.shrink_to_fit();
            count += deps.len();
            if count > most_edges() {
                queue.push_front(cell);
                self.see_the_rest(&mut seen, queue);
                edges.clear();
                waiting.clear();
                parked = seen.iter().map(|&c| (c, Parked::default())).collect();
                break;
            }
            for &f in &deps {
                *waiting.entry(f).or_default() += 1;
                if seen.insert(f) {
                    queue.push_back(f);
                }
            }
            if !deps.is_empty() {
                edges.insert(cell, deps);
            }
        }

        // Stopped before all that is to do is known, it is found again
        // from what changed.
        if calc_run::is_watched() && stopped() {
            self.put_off(changed.iter().copied(), first);
            return false;
        }
        if !self.calc.budget.is_part() {
            calc_run::expect(|| seen.iter().filter(|c| self.is_calculated(**c)).count());
        }

        // Cells recalculated here are no longer known to be circular; the
        // ones found on a cycle below are.
        for cell in &seen {
            self.calc.circular.remove(cell);
        }

        // Kahn's algorithm: evaluate each formula once all its inputs are done.
        let mut ready: Vec<Addr> = seen
            .iter()
            .filter(|c| !waiting.contains_key(c))
            .copied()
            .collect();
        let mut done: FastSet<Addr> =
            FastSet::with_capacity_and_hasher(seen.len(), Default::default());
        let mut deferrals: FastMap<Addr, u8> = FastMap::default();
        // The cells not yet done, once a formula has to look among them.
        let mut undone: Option<Unsettled> = None;
        loop {
            // Everything ready at once reads nothing else that is: a
            // large batch is evaluated on several threads against the
            // book as it stands, and the results are then stored one by
            // one in the batch's order, so the outcome does not depend
            // on how the threads ran.
            while !ready.is_empty() {
                let mut batch = std::mem::take(&mut ready);
                if !parked.is_empty() {
                    let undone = undone.get_or_insert_with(|| {
                        self.unsettled(seen.iter().filter(|c| !done.contains(*c)).copied())
                    });
                    batch.retain(|&cell| {
                        let Some(waits) = parked.get_mut(&cell) else {
                            return true;
                        };
                        let Some(for_cell) = self.waits_for(cell, undone, waits) else {
                            parked.remove(&cell);
                            return true;
                        };
                        waiting.insert(cell, 1);
                        edges.entry(for_cell).or_default().push(cell);
                        false
                    });
                }
                let mut computed = self.evaluate_batch(&batch);
                // Those of the batch that are done, once one looks.
                let mut beside: Option<Unsettled> = None;
                let together = computed.is_some();
                for (i, &cell) in batch.iter().enumerate() {
                    let ready_made = computed.as_mut().and_then(|results| results[i].take());
                    let waits = ready_made.is_none() && self.is_calculated(cell);
                    if waits && stopped() {
                        // It is not done, and neither is what reads it.
                        continue;
                    }
                    let result = match ready_made {
                        Some(made) => Some(self.accept(cell, made)),
                        None => self.work_out(self, cell),
                    };
                    let cut_short = |r: &formula::Evaluation| r.unfinished && stopped();
                    if result.as_ref().is_some_and(cut_short) {
                        continue;
                    }
                    if waits && !self.calc.budget.is_part() {
                        calc_run::did_one();
                    }
                    if let Some(mut result) = result {
                        if let Some(held) = self.calc.held.get(&cell) {
                            (result.value, result.spill) = held.clone();
                            result.unfinished = false;
                        }
                        let changed_reads = self.record(cell, &mut result);
                        let shown = self.place(cell, result.value, result.spill);
                        self.set_result(cell, shown);
                        let reads_itself = self
                            .calc
                            .reads_of(cell)
                            .iter()
                            .any(|(s, r)| *s == cell.sheet && r.contains(cell.at));
                        if reads_itself
                            && !self.settings.iterative
                            && self.uses_values_in(cell, CellRange::single(cell.at))
                        {
                            // A reference it built points back at itself: a cycle
                            // of one, shown as 0 like any other.
                            self.calc.spills.clear(cell);
                            self.set_result(cell, CellValue::Number(0.));
                            self.calc.circular.insert(cell);
                        } else if reads_itself && stopped() {
                            // Whether it is one was perhaps not found out.
                            continue;
                        }
                        if changed_reads {
                            let reads = self.calc.reads_of(cell);
                            // It now reads cells this recalculation has yet to reach,
                            // or cells spilled by formulas it has yet to reach: run
                            // it again once they are done. Formulas evaluated
                            // together with it did not see each other's results,
                            // so those count as not reached, done or not.
                            let undone = undone.get_or_insert_with(|| {
                                self.unsettled(seen.iter().filter(|c| !done.contains(*c)).copied())
                            });
                            let hit = |among: &Unsettled| {
                                reads.iter().any(|(s, r)| {
                                    among.one_within(*s, *r, Some(cell), true).is_some()
                                })
                            };
                            let missed = hit(undone)
                                || together
                                    && hit(beside.get_or_insert_with(|| {
                                        let before = batch[..i].iter().copied();
                                        self.unsettled(before.filter(|c| done.contains(c)))
                                    }));
                            let tries = deferrals.entry(cell).or_default();
                            if missed && *tries < MAX_DEFERRALS {
                                *tries += 1;
                                // It waits for what it missed that is not
                                // stored by now, if anything.
                                parked.insert(
                                    cell,
                                    Parked {
                                        looked: 0,
                                        not_itself: true,
                                    },
                                );
                                ready.push(cell);
                                continue;
                            }
                        }
                    } else if self.is_data_table_anchor(cell)
                        && !self.compute_data_table_when_due(cell)
                    {
                        continue;
                    }
                    done.insert(cell);
                    if let Some(undone) = &mut undone {
                        undone.settle(cell);
                    }
                    if let Some(beside) = &mut beside {
                        self.add_unsettled(cell, beside);
                    }
                    for f in edges.remove(&cell).unwrap_or_default() {
                        // Data tables taken off a cycle wait for nothing.
                        let Some(n) = waiting.get_mut(&f) else {
                            continue;
                        };
                        *n -= 1;
                        if *n == 0 {
                            waiting.remove(&f);
                            ready.push(f);
                        }
                    }
                }
            }
            if stopped() {
                let left = seen.iter().filter(|c| !done.contains(*c));
                let left: Vec<Addr> = left.copied().collect();
                let ended = left.is_empty();
                self.put_off(left, first);
                return ended;
            }
            if waiting.is_empty() {
                return true;
            }
            // What still waits sits on a circle of references, or downstream
            // of one. Settle the circles nothing else feeds, then carry on
            // from them.
            let mut unsettled = self.unsettled(waiting.keys().copied());
            let mut settled = Vec::new();
            for mut cycle in source_cycles(&waiting, &edges) {
                // One settled before may have needed cells of this one.
                cycle.retain(|c| unsettled.contains(*c));
                settled.extend(self.settle(&cycle, &mut unsettled, &edges));
            }
            for cell in &settled {
                waiting.remove(cell);
                done.insert(*cell);
                if let Some(undone) = &mut undone {
                    undone.settle(*cell);
                }
            }
            for cell in &settled {
                for f in edges.remove(cell).unwrap_or_default() {
                    if let Some(n) = waiting.get_mut(&f) {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            waiting.remove(&f);
                            ready.push(f);
                        }
                    }
                }
            }
        }
    }

    /// Adds to `seen` whatever is downstream of the cells in `queue`.
    pub(super) fn see_the_rest(&self, seen: &mut FastSet<Addr>, mut queue: VecDeque<Addr>) {
        let formulas = |s: &super::SheetData| {
            let of_cells = s.grid.cells.iter().filter(|(_, c)| c.formula().is_some());
            of_cells.count() + s.grid.data_tables.len()
        };
        let all: usize = self.sheets.iter().map(formulas).sum();
        let mut found = seen.iter().filter(|c| self.is_calculated(**c)).count();
        // Cells of a list sorted or cleared, each read by every lookup in
        // it: which formulas read any of them is asked once a formula.
        let plain = |c: &Addr| !self.is_calculated(*c);
        if found < all && queue.iter().filter(|c| plain(c)).count() > MANY_CHANGED {
            let (cells, rest): (Vec<Addr>, Vec<Addr>) = queue.into_iter().partition(plain);
            queue = rest.into();
            for f in self.formulas_reading_any(&cells) {
                if seen.insert(f) {
                    found += 1;
                    queue.push_back(f);
                }
            }
        }
        // With every formula seen there is nothing left to look for.
        let mut looks = 0u32;
        while found < all
            && let Some(cell) = queue.pop_front()
        {
            looks += 1;
            if looks.is_multiple_of(LOOKS) && stopped() {
                return;
            }
            for f in self.readers_of(cell) {
                if seen.insert(f) {
                    found += 1;
                    queue.push_back(f);
                }
            }
        }
    }

    /// The formulas and data tables that read one of `cells`.
    fn formulas_reading_any(&self, cells: &[Addr]) -> Vec<Addr> {
        let changed = Unsettled::of(cells);
        let hit = |s: SheetId, r: CellRange| changed.one_within(s, r, None, true).is_some();
        let mut out = Vec::new();
        for data in &self.sheets {
            let formulas = data.grid.cells.iter();
            for (at, f) in formulas.filter_map(|(at, c)| Some((at, c.formula()?))) {
                let cell = Addr { sheet: data.id, at };
                let written = f.deps(data.id);
                let mut reads = written.iter().chain(self.calc.reads_of(cell));
                if reads.any(|(s, r)| hit(*s, *r)) {
                    out.push(cell);
                }
            }
        }
        for table in self.data_table_anchors() {
            let frame = self.data_table_frame(table);
            if frame.into_iter().any(|r| hit(table.sheet, r)) {
                out.push(table);
            }
        }
        out
    }

    /// A cell among the `undone` that the one in `cell` reads and so has
    /// to wait for.
    fn waits_for(&self, cell: Addr, undone: &Unsettled, waits: &mut Parked) -> Option<Addr> {
        // Of a range the last cell is most often worked out last, as in a
        // column of running totals, but in some the first is.
        let last = waits.looked.is_multiple_of(2);
        waits.looked += 1;
        let besides = waits.not_itself.then_some(cell);
        let one =
            |(sheet, range): (SheetId, CellRange)| undone.one_within(sheet, range, besides, last);
        let deps = self.cell(cell).and_then(Cell::formula);
        let deps = deps.map(|f| f.deps(cell.sheet));
        let written = deps.iter().flat_map(|d| d.iter().copied());
        let frame = self.data_table_frame(cell);
        written
            .chain(self.calc.reads_of(cell).iter().copied())
            .chain(frame.into_iter().map(|r| (cell.sheet, r)))
            .find_map(one)
    }

    /// [`Book::compute_data_table`], or puts it off until a calculation is
    /// asked for when data tables wait for that. `false` when it was
    /// stopped on the way.
    pub(super) fn compute_data_table_when_due(&mut self, anchor: Addr) -> bool {
        if self.settings.tables_on_request && !self.calc.tables_now {
            self.calc.pending.insert(anchor);
            return true;
        }
        self.compute_data_table(anchor)
    }

    /// The results of the formulas among `batch`, in its order, worked
    /// out on several threads; `None` when the batch is too small to be
    /// worth the threads, or there is only one to use.
    ///
    /// A result may be missing, and has to be worked out in its turn, when
    /// evaluating side by side took more of the budget or of memory than
    /// there was.
    fn evaluate_batch(&self, batch: &[Addr]) -> Option<Vec<Option<Computed>>> {
        #[cfg(test)]
        let (most, least, chunk) =
            tests::FORCED
                .get()
                .unwrap_or((calc_threads(), PARALLEL_MIN, PARALLEL_CHUNK));
        #[cfg(not(test))]
        let (most, least, chunk) = (calc_threads(), PARALLEL_MIN, PARALLEL_CHUNK);
        let threads = most.min(batch.len() / chunk);
        if batch.len() < least || threads < 2 {
            return None;
        }
        // Cells of a list written are no work, and may be millions.
        let is_formula = |c: &&Addr| self.cell(**c).and_then(Cell::formula).is_some();
        if batch.iter().filter(is_formula).take(least).count() < least {
            return None;
        }
        let room = formula::Room {
            bytes: BYTES_BESIDE_OTHERS,
            ..self.calc.budget.room()
        };
        let left = self.calc.budget.left();
        let (taken, kept) = (AtomicU64::new(0), AtomicU64::new(0));
        let evaluate = |cell: &Addr| {
            // With the budget gone each has the little it always has.
            if left > 0 && taken.load(Ordering::Relaxed) > left || stopped() {
                return None;
            }
            let f = self.cell(*cell).and_then(Cell::formula)?;
            let (result, spent) = formula::within(room, || f.evaluate(self, cell.sheet, cell.at));
            if result.unfinished && stopped() {
                return None;
            }
            if !self.calc.budget.is_part() {
                calc_run::did_one();
            }
            taken.fetch_add(spent.steps, Ordering::Relaxed);
            if spent.is_out_of_memory(room) {
                return None;
            }
            let values = result.spill.as_ref().map_or(0, |s| s.values.len());
            let bytes = (values * size_of::<CellValue>()) as u64 + text_in(&result);
            if kept.fetch_add(bytes, Ordering::Relaxed) + bytes > MOST_BESIDE_OTHERS {
                return None;
            }
            Some(Computed { result, spent })
        };
        // Threads take the next chunk that nobody has, so a chunk of slow
        // formulas does not leave the other threads idle.
        let next = AtomicUsize::new(0);
        let work = || {
            let mut out = Vec::new();
            loop {
                let start = next.fetch_add(chunk, Ordering::Relaxed);
                if start >= batch.len() {
                    return out;
                }
                let end = (start + chunk).min(batch.len());
                out.push((
                    start,
                    batch[start..end].iter().map(evaluate).collect::<Vec<_>>(),
                ));
            }
        };
        let run = calc_run::current();
        let chunks = std::thread::scope(|scope| {
            // One that cannot be started leaves its work to the others.
            let others: Vec<_> = (1..threads)
                .filter_map(|_| {
                    let thread = std::thread::Builder::new().stack_size(formula::STACK);
                    let run = run.clone();
                    let work = || calc_run::within(run, || formula::with_stack(work));
                    thread.spawn_scoped(scope, work).ok()
                })
                .collect();
            let mut chunks = work();
            for other in others {
                match other.join() {
                    Ok(done) => chunks.extend(done),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            chunks
        });
        let mut results: Vec<Option<Computed>> = Vec::new();
        results.resize_with(batch.len(), || None);
        for (start, chunk) in chunks {
            for (i, result) in chunk.into_iter().enumerate() {
                results[start + i] = result;
            }
        }
        Some(results)
    }

    /// A result worked out beside others, or an unfinished one, as it would
    /// be in its turn, when less is left of the budget by then than it
    /// took.
    fn accept(&self, cell: Addr, computed: Computed) -> formula::Evaluation {
        let Computed {
            mut result,
            mut spent,
        } = computed;
        let budget = &self.calc.budget;
        let room = budget.room().steps;
        if spent.steps > room {
            spent.steps = room;
            result.value = CellValue::Error(CellError::Num);
            result.spill = None;
            result.unfinished = true;
        }
        budget.evaluated(spent, &mut result, self.shown_by(cell));
        result
    }

    /// Computes the formulas of a cycle round and round, in cell order,
    /// until every value moves by less than the allowed change or the
    /// iterations run out, as Excel's iterative calculation does.
    ///
    /// `false` when it was stopped, and the cells are as they were.
    pub(super) fn iterate_cycle(&mut self, cycle: &[Addr]) -> bool {
        let mut cells: Vec<Addr> = cycle.to_vec();
        cells.sort_unstable();
        // Remembered as a cycle, to be recomputed if iteration is turned off.
        self.calc.circular.extend(cells.iter().copied());
        let CalcSettings {
            max_iterations,
            max_change,
            ..
        } = self.settings;
        let before = self.circle_before(&cells);
        for _ in 0..max_iterations.clamp(1, MOST_ITERATIONS) {
            let mut finished = true;
            let mut biggest = 0f64;
            for &cell in &cells {
                let Some(f) = self.cell(cell).and_then(Cell::formula) else {
                    continue;
                };
                let before = f.value().clone();
                let Some(mut result) = self.work_out(self, cell) else {
                    continue;
                };
                finished &= !result.unfinished;
                self.record(cell, &mut result);
                let shown = self.place(cell, result.value, result.spill);
                // Only numbers count: a text, a truth value or an error is
                // no change to Excel, and what was one counts as 0.
                let change = match (&before, &shown) {
                    (CellValue::Number(a), CellValue::Number(b)) => (a - b).abs(),
                    (_, CellValue::Number(b)) => b.abs(),
                    _ => 0.,
                };
                biggest = biggest.max(change);
                self.set_result(cell, shown);
            }
            if finished && (biggest < max_change || biggest == 0.) {
                return true;
            }
            if stopped() {
                self.leave_circle(before);
                for cell in &cells {
                    self.calc.unfinished.remove(cell);
                }
                return false;
            }
            if !finished || self.calc.budget.is_spent() {
                self.leave_circle(before);
                return true;
            }
        }
        true
    }

    pub(super) fn set_result(&mut self, addr: Addr, value: CellValue) {
        // Leaving an unchanged result alone keeps a row shared with a
        // clone of the book (see `cells.rs`) from being copied.
        let same = match (self.cell(addr).and_then(Cell::formula), &value) {
            (Some(f), CellValue::Number(n)) => {
                matches!(f.value(), CellValue::Number(m) if m.to_bits() == n.to_bits())
            }
            (Some(f), v) => f.value() == v,
            _ => false,
        };
        let slot = match self.cell_mut(addr).map(|c| &mut c.content) {
            Some(Content::Formula(f)) => Some(&mut f.value),
            Some(Content::Copy(c)) => Some(&mut c.value),
            _ => None,
        };
        if !same && let Some(slot) = slot {
            *slot = value;
            self.lookups.invalidate(addr.sheet, addr.at);
        }
        // Placing the result may have spilled it, or ended a spill.
        self.forget_spilled_lookups();
    }
}

/// What a formula gave, and what it took.
struct Computed {
    result: formula::Evaluation,
    spent: formula::Spent,
}

/// Among cells still waiting on one another, the groups that form cycles
/// and are not fed by any other waiting cell: `edges` maps a cell to the
/// formulas reading it. Each group is one strongly connected part of the
/// graph.
pub(super) fn source_cycles(
    waiting: &FastMap<Addr, usize>,
    edges: &FastMap<Addr, Vec<Addr>>,
) -> Vec<Vec<Addr>> {
    // Tarjan's algorithm over the waiting cells, iteratively.
    let nodes: Vec<Addr> = {
        let mut v: Vec<Addr> = waiting.keys().copied().collect();
        v.sort_unstable();
        v
    };
    let next = |cell: Addr| -> Vec<Addr> {
        edges
            .get(&cell)
            .map(|readers| {
                readers
                    .iter()
                    .filter(|r| waiting.contains_key(*r))
                    .copied()
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut index: HashMap<Addr, usize> = HashMap::new();
    let mut low: HashMap<Addr, usize> = HashMap::new();
    let mut on_stack: HashSet<Addr> = HashSet::new();
    let mut stack: Vec<Addr> = Vec::new();
    let mut components: Vec<Vec<Addr>> = Vec::new();
    let mut counter = 0;
    for &root in &nodes {
        if index.contains_key(&root) {
            continue;
        }
        // (cell, its readers, how many of them were followed so far)
        let mut work: Vec<(Addr, Vec<Addr>, usize)> = vec![(root, next(root), 0)];
        index.insert(root, counter);
        low.insert(root, counter);
        counter += 1;
        stack.push(root);
        on_stack.insert(root);
        while let Some((cell, readers, i)) = work.last_mut() {
            if *i < readers.len() {
                let reader = readers[*i];
                *i += 1;
                if let std::collections::hash_map::Entry::Vacant(slot) = index.entry(reader) {
                    slot.insert(counter);
                    low.insert(reader, counter);
                    counter += 1;
                    stack.push(reader);
                    on_stack.insert(reader);
                    work.push((reader, next(reader), 0));
                } else if on_stack.contains(&reader) {
                    let l = low[&reader].min(low[cell]);
                    low.insert(*cell, l);
                }
                continue;
            }
            let cell = *cell;
            work.pop();
            if let Some((parent, _, _)) = work.last() {
                let l = low[&cell].min(low[parent]);
                low.insert(*parent, l);
            }
            if low[&cell] == index[&cell] {
                let mut component = Vec::new();
                while let Some(member) = stack.pop() {
                    on_stack.remove(&member);
                    component.push(member);
                    if member == cell {
                        break;
                    }
                }
                components.push(component);
            }
        }
    }
    // Keep the components no other waiting cell feeds: every cell waits on
    // something, so those must be cycles.
    let component_of: HashMap<Addr, usize> = components
        .iter()
        .enumerate()
        .flat_map(|(i, c)| c.iter().map(move |a| (*a, i)))
        .collect();
    let mut fed: HashSet<usize> = HashSet::new();
    for (cell, readers) in edges {
        if !waiting.contains_key(cell) {
            continue;
        }
        for reader in readers {
            if let (Some(from), Some(to)) = (component_of.get(cell), component_of.get(reader))
                && from != to
            {
                fed.insert(*to);
            }
        }
    }
    components
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !fed.contains(i))
        .map(|(_, c)| c)
        .collect()
}

/// Formulas of one kind, shared between clones of the book until one of
/// them changes which they are.
#[derive(Debug, Clone, Default)]
struct Marked(Arc<BTreeSet<Addr>>);

impl Marked {
    fn contains(&self, formula: Addr) -> bool {
        self.0.contains(&formula)
    }

    fn mark(&mut self, formula: Addr, on: bool) {
        if self.contains(formula) != on {
            let marked = Arc::make_mut(&mut self.0);
            if on {
                marked.insert(formula);
            } else {
                marked.remove(&formula);
            }
        }
    }

    fn forget_sheet(&mut self, sheet: SheetId) {
        Arc::make_mut(&mut self.0).retain(|f| f.sheet != sheet);
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Calc {
    /// Formulas whose last evaluation was volatile.
    volatile: Marked,
    /// Formulas whose last evaluation met a call zcel declines to answer.
    declined: Marked,
    /// Formulas waiting to be calculated: while calculation is manual, or
    /// since a calculation was stopped (see `put_off.rs`), which may leave
    /// cells whose readers are to be calculated too.
    pub(super) pending: BTreeSet<Addr>,
    /// What a calculation that was stopped left and is to go on with,
    /// all of it `pending` until something else calculates it.
    pub(super) left: BTreeSet<Addr>,
    /// See [`Book::calculations`].
    times: u64,
    /// Somebody asked for the one that left it.
    pub(super) left_asked: bool,
    /// Formulas, and data tables by first result cell, that calculating
    /// did not finish (see `unfinished.rs`).
    pub(super) unfinished: BTreeSet<Addr>,
    /// Formulas found on a reference cycle by the last calculation.
    pub(super) circular: BTreeSet<Addr>,
    /// Formula → the references it resolved at run time.
    reads: Arc<HashMap<Addr, Vec<(SheetId, CellRange)>>>,
    /// The formulas reading each cell through a resolved reference,
    /// counted per reference so overlapping ones unlink cleanly.
    readers: Readers,
    /// Formulas whose last evaluation made arrays.
    arrays: Marked,
    /// Where array results spill.
    pub spills: Spills,
    /// What the calculation that is running may still cost.
    pub budget: Budget,
    /// A calculation somebody asked for is running, which computes data
    /// tables whatever the settings' `tables_on_request` says.
    pub tables_now: bool,
    /// The data tables, by first result cell, whose results the change
    /// being recalculated wrote over (see [`Book::recalculate_written`]).
    pub tables_written: Vec<Addr>,
    /// Under manual calculation, the formulas being written that show the
    /// value they came with until they are calculated.
    pub shown: HashSet<Addr>,
    /// What a file has for formulas zcel cannot work out from it, which
    /// the calculation that loading does leaves them with (see
    /// [`Book::keep_declined`]).
    pub held: HashMap<Addr, (CellValue, Option<formula::Spilled>)>,
}

impl Calc {
    pub fn volatile(&self) -> impl Iterator<Item = Addr> + '_ {
        self.volatile.0.iter().copied()
    }

    pub fn is_declined(&self, formula: Addr) -> bool {
        self.declined.contains(formula)
    }

    /// Whether `formula` waits for a manual calculation.
    pub fn is_pending(&self, formula: Addr) -> bool {
        self.pending.contains(&formula)
    }

    /// Empties the list of formulas waiting for a manual calculation.
    pub fn take_pending(&mut self) -> BTreeSet<Addr> {
        std::mem::take(&mut self.pending)
    }

    /// Puts formulas among those that wait for a calculation.
    pub fn wait_for(&mut self, formulas: impl IntoIterator<Item = Addr>) {
        self.pending.extend(formulas);
    }

    pub fn is_array(&self, formula: Addr) -> bool {
        self.arrays.contains(formula)
    }

    /// Records what evaluating `formula` found; returns whether the
    /// references it resolved changed.
    pub fn record(&mut self, formula: Addr, result: &formula::Evaluation) -> bool {
        self.volatile.mark(formula, result.volatile);
        self.declined.mark(formula, result.declined);
        self.arrays.mark(formula, result.arrays);
        if result.unfinished {
            self.unfinished.insert(formula);
        } else {
            self.unfinished.remove(&formula);
        }
        let reads = &result.reads;
        let old = self.reads.get(&formula).map_or(&[][..], Vec::as_slice);
        if old == reads.as_slice() {
            return false;
        }
        self.unlink(formula);
        for &(sheet, range) in reads {
            self.readers.insert(sheet, range, formula);
        }
        if !reads.is_empty() {
            Arc::make_mut(&mut self.reads).insert(formula, reads.clone());
        }
        true
    }

    /// The references `formula` resolved when it last ran.
    pub fn reads_of(&self, formula: Addr) -> &[(SheetId, CellRange)] {
        self.reads.get(&formula).map_or(&[], Vec::as_slice)
    }

    fn unlink(&mut self, formula: Addr) {
        if !self.reads.contains_key(&formula) {
            return;
        }
        let old = Arc::make_mut(&mut self.reads).remove(&formula);
        for (sheet, range) in old.into_iter().flatten() {
            self.readers.remove(sheet, range, formula);
        }
    }

    /// Formulas that read `cell` through a resolved reference.
    pub fn readers_of(&self, cell: Addr, out: &mut Vec<Addr>) {
        self.readers.readers_of(cell, out);
    }

    /// Forgets a formula that was removed or moved.
    pub fn forget(&mut self, formula: Addr) {
        self.volatile.mark(formula, false);
        self.declined.mark(formula, false);
        self.pending.remove(&formula);
        self.unfinished.remove(&formula);
        self.circular.remove(&formula);
        self.arrays.mark(formula, false);
        self.spills.clear(formula);
        self.unlink(formula);
    }

    /// Forgets everything on, and every resolved reference to, a deleted
    /// sheet.
    pub fn forget_sheet(&mut self, sheet: SheetId) {
        let formulas: Vec<Addr> = self
            .reads
            .iter()
            .filter(|(f, reads)| f.sheet == sheet || reads.iter().any(|(s, _)| *s == sheet))
            .map(|(f, _)| *f)
            .collect();
        for f in formulas {
            self.unlink(f);
        }
        self.volatile.forget_sheet(sheet);
        self.declined.forget_sheet(sheet);
        self.pending.retain(|f| f.sheet != sheet);
        self.left.retain(|f| f.sheet != sheet);
        self.unfinished.retain(|f| f.sheet != sheet);
        self.circular.retain(|f| f.sheet != sheet);
        self.arrays.forget_sheet(sheet);
        self.spills.forget_sheet(sheet);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::CalcSettings;
    use crate::{Book, CellInput, CellRef, SheetId};

    thread_local! {
        /// Threads, smallest batch and chunk size for the batches this
        /// test thread evaluates, in place of the usual ones.
        pub(in crate::book) static FORCED: std::cell::Cell<Option<(usize, usize, usize)>> =
            const { std::cell::Cell::new(None) };
        /// In place of the usual one, for this test thread.
        pub(super) static MOST_EDGES: std::cell::Cell<Option<usize>> =
            const { std::cell::Cell::new(None) };
    }

    /// A book where formulas of every kind are ready together: plain
    /// ones, ones that find their cells as they run, arrays that spill,
    /// chains, and a cycle.
    fn mixed_book() -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
        for r in 0..400u32 {
            let n = r + 1;
            edits.push((s, CellRef::new(r, 0), (n * 7 % 113).to_string()));
            edits.push((s, CellRef::new(r, 1), format!("=A{n}*2+ROW()")));
            edits.push((s, CellRef::new(r, 2), format!("=SUM(A{n}:B{n})")));
            // Reads a formula two columns over that the text does not name.
            edits.push((s, CellRef::new(r, 3), format!("=OFFSET(A{n},0,2)+1")));
            edits.push((
                s,
                CellRef::new(r, 4),
                format!("=INDIRECT(\"D\"&{})", (r * 31) % 400 + 1),
            ));
            if r > 0 {
                edits.push((s, CellRef::new(r, 5), format!("=F{r}+C{n}")));
            }
            if r % 50 == 0 {
                edits.push((s, CellRef::new(r, 7), format!("=SEQUENCE(3,2,A{n})")));
                edits.push((s, CellRef::new(r, 10), format!("=SUM(H{n}#)+I{}", n + 1)));
            }
        }
        edits.push((s, CellRef::new(0, 5), "=C1".to_owned()));
        edits.push((s, CellRef::new(0, 12), "=N1+1".to_owned()));
        edits.push((s, CellRef::new(0, 13), "=M1+1".to_owned()));
        edits.push((s, CellRef::new(1, 12), "=SUM(B:B)+COUNT(E:E)".to_owned()));
        book.apply(&edits);
        (book, s)
    }

    fn everything(book: &Book, s: SheetId) -> Vec<(CellRef, String)> {
        let used = book.used_range(s).unwrap();
        let mut out = Vec::new();
        for row in used.start.row..=used.end.row {
            for col in used.start.col..=used.end.col {
                let at = CellRef::new(row, col);
                if let Some(shown) = book.display(s, at) {
                    out.push((at, shown));
                }
            }
        }
        out
    }

    /// Without writing down who reads what, each formula waits for one cell
    /// after another of those it reads.
    #[test]
    fn formulas_that_wait_for_one_cell_at_a_time_give_the_same() {
        let (usual, s) = mixed_book();
        let expected = everything(&usual, s);
        for forced in [(1, usize::MAX, 16), (4, 2, 1)] {
            for most in [0, 5000] {
                FORCED.set(Some(forced));
                MOST_EDGES.set(Some(most));
                let (mut book, t) = mixed_book();
                assert_eq!(everything(&book, t), expected);
                book.calculate_all();
                assert_eq!(everything(&book, t), expected);
                assert_eq!(book.circular_references(), usual.circular_references());
                // One change, and what is downstream of it.
                book.set_input(t, "A3".parse().unwrap(), "1000").unwrap();
                MOST_EDGES.set(None);
                FORCED.set(None);
                let (mut changed, t) = (usual.clone(), s);
                changed.set_input(t, "A3".parse().unwrap(), "1000").unwrap();
                assert_eq!(everything(&book, t), everything(&changed, t));
            }
        }
    }

    /// A list cleared and written again beside lookups over it: with who
    /// reads what written down or not, the same comes out, and formulas
    /// that read none of it are left alone.
    #[test]
    fn a_list_written_again_beside_lookups() {
        let build = || {
            let mut book = Book::new();
            let s = book.first_sheet();
            let cell = |r: u32, c: u32, input: String| (s, CellRef::new(r, c), input);
            let mut list = Vec::new();
            for r in 0..600 {
                list.push(cell(r, 0, format!("k{}", r * 7 % 600)));
                list.push(cell(r, 1, r.to_string()));
            }
            let mut rest = vec![cell(0, 9, "=1+1".into()), cell(1, 9, "=NOW()*0+5".into())];
            for r in 0..60 {
                rest.push(cell(r, 4, format!("=VLOOKUP(\"k{r}\",A$1:B$600,2,FALSE)")));
                rest.push(cell(
                    r,
                    5,
                    format!("=E{}+N(F{r})", r + 1).replace("F0", "Z9"),
                ));
                rest.push(cell(r, 6, format!("=SUM(INDIRECT(\"B1:B{}\"))", r + 1)));
            }
            rest.push(cell(0, 10, "=SORT(A1:A600)".into()));
            rest.push(cell(0, 11, "=COUNTA(K1#)+COUNTIF(K1:K600,\"k1*\")".into()));
            book.apply(&list);
            book.apply(&rest);
            (book, s, list)
        };
        let mut steps = Vec::new();
        for most in [None, Some(0), Some(10_000)] {
            let (mut book, s, list) = build();
            MOST_EDGES.set(most);
            let emptied = list.iter().map(|(s, at, _)| (*s, *at, String::new()));
            book.apply(&emptied.collect::<Vec<_>>());
            let cleared = everything(&book, s);
            let turned = |at: CellRef| CellRef::new(599 - at.row, at.col);
            let sorted = list.iter().map(|(s, at, i)| (*s, turned(*at), i.clone()));
            book.apply(&sorted.collect::<Vec<_>>());
            MOST_EDGES.set(None);
            steps.push((cleared, everything(&book, s)));
            book.calculate_all();
            assert_eq!(everything(&book, s), steps[0].1);
        }
        assert_eq!(steps[0], steps[1]);
        assert_eq!(steps[0], steps[2]);
    }

    #[test]
    fn running_totals_over_formulas() {
        for (first, last) in [(true, false), (false, true)] {
            for most in [None, Some(100)] {
                MOST_EDGES.set(most);
                let mut book = Book::new();
                let s = book.first_sheet();
                let mut edits = Vec::new();
                for row in 1..=300u32 {
                    // Each on the one above it, or on the one below.
                    let next = match (row, first) {
                        (1, true) | (300, false) => "=1".to_owned(),
                        (_, true) => format!("=A{}+1", row - 1),
                        (_, false) => format!("=A{}+1", row + 1),
                    };
                    let total = match last {
                        false => format!("=SUM(A$1:A{row})"),
                        true => format!("=SUM(A{row}:A$300)"),
                    };
                    edits.push((s, CellRef::new(row - 1, 0), next));
                    edits.push((s, CellRef::new(row - 1, 1), total));
                }
                book.apply(&edits);
                let whole = if first { "B300" } else { "B1" };
                assert_eq!(show(&book, s, whole), "45150");
                book.set_input(s, "A150".parse().unwrap(), "0").unwrap();
                let total = book.display(s, whole.parse().unwrap());
                let mut fresh = Book::new();
                let f = fresh.first_sheet();
                edits[298].2 = "0".to_owned();
                let edits: Vec<_> = edits.into_iter().map(|(_, a, i)| (f, a, i)).collect();
                fresh.apply(&edits);
                assert_eq!(total, fresh.display(f, whole.parse().unwrap()));
            }
        }
        MOST_EDGES.set(None);
    }

    #[test]
    fn threads_give_the_results_one_thread_does() {
        FORCED.set(Some((1, usize::MAX, 16)));
        let (mut alone, s) = mixed_book();
        let expected = everything(&alone, s);
        assert!(expected.len() > 2000);
        assert_eq!(
            show(&alone, s, "D7"),
            show(&alone, s, "C7")
                .parse::<f64>()
                .map(|c| (c + 1.).to_string())
                .unwrap()
        );

        // Small chunks and no lower limit, so every batch is shared out.
        FORCED.set(Some((4, 2, 1)));
        let (mut threaded, t) = mixed_book();
        assert_eq!(everything(&threaded, t), expected);
        threaded.calculate_all();
        assert_eq!(everything(&threaded, t), expected);

        // And edits recalculate to the same in both.
        for (cell, input) in [("A5", "1000"), ("A200", "=A5+1"), ("H1", ""), ("A399", "3")] {
            FORCED.set(Some((1, usize::MAX, 16)));
            alone.set_input(s, at(cell), input).unwrap();
            FORCED.set(Some((4, 2, 1)));
            threaded.set_input(t, at(cell), input).unwrap();
            assert_eq!(
                everything(&threaded, t),
                everything(&alone, s),
                "after {cell}"
            );
        }
        FORCED.set(None);
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn book(inputs: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in inputs {
            book.set_input(s, at(cell), input).unwrap();
        }
        (book, s)
    }

    fn show(book: &Book, s: SheetId, cell: &str) -> String {
        book.display(s, at(cell)).unwrap_or_default()
    }

    #[test]
    fn volatile_formulas_recalculate_on_every_change() {
        let (mut book, s) = book(&[("A1", "=RAND()"), ("A2", "=A1*0+1")]);
        let before = show(&book, s, "A1");
        book.set_input(s, at("C9"), "unrelated").unwrap();
        assert_ne!(show(&book, s, "A1"), before);
        assert_eq!(book.calc.volatile().count(), 1);
        book.set_input(s, at("A1"), "5").unwrap();
        assert_eq!(book.calc.volatile().count(), 0, "no longer volatile");
    }

    #[test]
    fn offset_follows_the_cells_it_lands_on() {
        let (mut book, s) = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "=A1*10"),
            ("B2", "=A2*10"),
            ("D1", "0"),
            ("C1", "=OFFSET(B1, D1, 0)"),
            ("C2", "=C1+1"),
        ]);
        assert_eq!(show(&book, s, "C1"), "10");
        book.set_input(s, at("D1"), "1").unwrap();
        assert_eq!(show(&book, s, "C1"), "20");
        book.set_input(s, at("A2"), "5").unwrap();
        assert_eq!(show(&book, s, "C1"), "50");
        assert_eq!(show(&book, s, "C2"), "51");
    }

    #[test]
    fn a_reference_that_moves_waits_for_the_cells_it_moves_to() {
        // When E1 changes, C1 starts reading B2, which has to be
        // recalculated first.
        let (mut book, s) = book(&[
            ("E1", "0"),
            ("D1", "=E1"),
            ("B1", "=E1+100"),
            ("B2", "=E1+200"),
            ("C1", "=OFFSET(B1, D1, 0)"),
        ]);
        assert_eq!(show(&book, s, "C1"), "100");
        book.set_input(s, at("E1"), "1").unwrap();
        assert_eq!(show(&book, s, "C1"), "201");
        book.set_input(s, at("E1"), "0").unwrap();
        assert_eq!(show(&book, s, "C1"), "100");
    }

    #[test]
    fn indirect_reads_other_sheets_and_names() {
        let (mut book, s) = book(&[("A1", "=INDIRECT(\"Data!A1\")")]);
        assert_eq!(show(&book, s, "A1"), "#REF!", "no such sheet yet");
        let data = book.add_sheet(Some("Data"), None).unwrap();
        book.set_input(data, at("A1"), "5").unwrap();
        assert_eq!(show(&book, s, "A1"), "5");
        book.set_input(data, at("A1"), "7").unwrap();
        assert_eq!(show(&book, s, "A1"), "7");

        book.set_input(data, at("A2"), "3").unwrap();
        book.define_name("Total", None, "Data!$A$1:$A$2").unwrap();
        book.set_input(s, at("B1"), "=SUM(INDIRECT(\"total\"))")
            .unwrap();
        assert_eq!(show(&book, s, "B1"), "10");
        book.set_input(s, at("B2"), "=INDIRECT(\"'Data'!R2C1\", FALSE)")
            .unwrap();
        assert_eq!(show(&book, s, "B2"), "3");

        book.remove_sheet(data).unwrap();
        assert_eq!(show(&book, s, "A1"), "#REF!");
        assert_eq!(show(&book, s, "B2"), "#REF!");
    }

    #[test]
    fn dynamic_named_ranges_grow_with_their_data() {
        let (mut book, s) = book(&[("A1", "1"), ("A2", "2"), ("A3", "3")]);
        let list = "OFFSET(Sheet1!$A$1, 0, 0, COUNTA(Sheet1!$A$1:$A$100), 1)";
        book.define_name("List", None, list).unwrap();
        book.set_input(s, at("B1"), "=SUM(List)").unwrap();
        book.set_input(s, at("B2"), "=ROWS(List)").unwrap();
        assert_eq!(show(&book, s, "B1"), "6");
        book.set_input(s, at("A4"), "4").unwrap();
        assert_eq!(show(&book, s, "B1"), "10");
        assert_eq!(show(&book, s, "B2"), "4");
    }

    #[test]
    fn row_column_and_isformula_know_their_cells() {
        let (book, s) = book(&[
            ("C5", "=ROW()*100+COLUMN()"),
            ("A1", "=1+1"),
            ("A2", "2"),
            ("B1", "=ISFORMULA(A1)"),
            ("B2", "=ISFORMULA(A2)"),
            ("B3", "=ISFORMULA(Z99)"),
        ]);
        assert_eq!(show(&book, s, "C5"), "503");
        assert_eq!(show(&book, s, "B1"), "TRUE");
        assert_eq!(show(&book, s, "B2"), "FALSE");
        assert_eq!(show(&book, s, "B3"), "FALSE");
    }

    #[test]
    fn reading_itself_stays_circular_when_put_off() {
        let (mut book, s) = book(&[
            ("E1", "0"),
            ("B1", "=E1*10"),
            (
                "C1",
                "=IFERROR(OFFSET(C2, -E1, 0), 0) + INDIRECT(IF(E1=1, \"B1\", \"Z9\"))",
            ),
        ]);
        book.set_input(s, at("E1"), "1").unwrap();
        assert_eq!(show(&book, s, "C1"), "0");
        assert_eq!(book.circular_references(), vec![(s, at("C1"))]);
    }

    #[test]
    fn sheet_spans_read_every_sheet_between() {
        let (mut book, s) = book(&[("A1", "1")]);
        let b = book.add_sheet(Some("B"), None).unwrap();
        let c = book.add_sheet(Some("C"), None).unwrap();
        let d = book.add_sheet(Some("D"), None).unwrap();
        for (sheet, n) in [(b, "2"), (c, "4"), (d, "8")] {
            book.set_input(sheet, at("A1"), n).unwrap();
        }
        book.set_input(s, at("B1"), "=SUM(B:D!A1)").unwrap();
        book.set_input(s, at("B2"), "=SUM(Sheet1:D!A1)").unwrap();
        book.set_input(s, at("B3"), "=COUNT(D:B!A1:A2)").unwrap();
        assert_eq!(show(&book, s, "B1"), "14");
        assert_eq!(show(&book, s, "B2"), "15");
        assert_eq!(show(&book, s, "B3"), "3");
        // A change on a sheet in the middle of the span is seen.
        book.set_input(c, at("A1"), "40").unwrap();
        assert_eq!(show(&book, s, "B1"), "50");
        // Reordering the tabs changes which sheets the span covers.
        book.move_sheet(c, 0);
        book.set_input(c, at("A2"), "100").unwrap();
        assert_eq!(book.sheets_between(b, d), vec![b, d]);
    }

    #[test]
    fn names_can_be_qualified_with_a_sheet() {
        let (mut book, s) = book(&[("A1", "1"), ("A2", "2")]);
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(other, at("A1"), "10").unwrap();
        book.set_input(other, at("A2"), "20").unwrap();
        // The same name on each sheet, standing for that sheet's column.
        book.define_name("Items", Some(s), "$A$1:$A$2").unwrap();
        book.define_name("Items", Some(other), "$A$1:$A$2").unwrap();
        book.define_name("Rate", None, "0.5").unwrap();
        book.set_input(s, at("B1"), "=SUM(Items)").unwrap();
        book.set_input(s, at("B2"), "=SUM(Other!Items)").unwrap();
        book.set_input(s, at("B3"), "=Other!Rate*2").unwrap();
        book.set_input(s, at("B4"), "=Other!Nope").unwrap();
        assert_eq!(show(&book, s, "B1"), "3");
        assert_eq!(show(&book, s, "B2"), "30");
        assert_eq!(show(&book, s, "B3"), "1");
        assert_eq!(show(&book, s, "B4"), "#NAME?");
        book.set_input(other, at("A2"), "25").unwrap();
        assert_eq!(show(&book, s, "B2"), "35");
    }

    #[test]
    fn names_without_dollars_read_relative_to_the_formula() {
        // Excel stores such a definition relative to A1: `Sheet1!A2` is
        // the cell below whichever cell uses the name.
        let (mut book, s) = book(&[]);
        for row in 1..=9u32 {
            for col in 0..5u32 {
                let at = CellRef::new(row - 1, col);
                book.set_input(s, at, &(row * 10 + col + 1).to_string())
                    .unwrap();
            }
        }
        book.define_name("Below", None, "Sheet1!A2").unwrap();
        book.define_name("Rightof", None, "Sheet1!B1").unwrap();
        book.define_name("MixedA", None, "Sheet1!$A2").unwrap();
        book.define_name("RangeBelow", None, "Sheet1!A2:A3")
            .unwrap();
        book.define_name("Abs", None, "Sheet1!$A$1").unwrap();
        book.define_name("Above", None, "Sheet1!A1048576").unwrap();
        book.set_input(s, at("H5"), "=Below").unwrap();
        book.set_input(s, at("I5"), "=Rightof").unwrap();
        book.set_input(s, at("J5"), "=MixedA").unwrap();
        book.set_input(s, at("K5"), "=SUM(RangeBelow)").unwrap();
        book.set_input(s, at("L5"), "=Abs").unwrap();
        book.set_input(s, at("C9"), "=Above").unwrap();
        assert_eq!(show(&book, s, "H5"), "0", "H6 is empty");
        assert_eq!(show(&book, s, "I5"), "61", "J5, which shows A6");
        assert_eq!(show(&book, s, "J5"), "61");
        assert_eq!(show(&book, s, "K5"), "0");
        assert_eq!(show(&book, s, "L5"), "11");
        assert_eq!(
            show(&book, s, "C9"),
            "83",
            "the cell above, round the sheet"
        );
        // It depends on the cells it actually reads.
        book.set_input(s, at("H6"), "7").unwrap();
        assert_eq!(show(&book, s, "H5"), "7");
        book.set_input(s, at("A6"), "100").unwrap();
        assert_eq!(show(&book, s, "J5"), "100");
        assert_eq!(show(&book, s, "I5"), "100");
    }

    #[test]
    fn whole_columns_and_unions_recalculate() {
        let (mut book, s) = book(&[("A1", "1"), ("A2", "2"), ("C1", "=SUM(A:A)+SUM((A1,B1))")]);
        assert_eq!(show(&book, s, "C1"), "4");
        book.set_input(s, at("A500"), "10").unwrap();
        book.set_input(s, at("B1"), "5").unwrap();
        assert_eq!(show(&book, s, "C1"), "19");
    }

    #[test]
    fn offset_onto_itself_is_circular() {
        let (book, s) = book(&[("A1", "=OFFSET(A2, -1, 0)+1")]);
        assert_eq!(show(&book, s, "A1"), "0");
        assert_eq!(book.circular_references(), vec![(s, at("A1"))]);
    }

    #[test]
    fn cycles_show_zero_and_are_listed_until_broken() {
        let (mut book, s) = book(&[
            ("A1", "=B1+1"),
            ("B1", "=A1*2"),
            ("C1", "=A1+B1+10"),
            ("D1", "=C1*2"),
            ("E1", "=E1+1"),
            ("F1", "=SUM(A1:F1)"),
        ]);
        // The cells on a cycle show 0; what reads them is computed from that.
        assert_eq!(show(&book, s, "A1"), "0");
        assert_eq!(show(&book, s, "B1"), "0");
        assert_eq!(show(&book, s, "C1"), "10");
        assert_eq!(show(&book, s, "D1"), "20");
        assert_eq!(show(&book, s, "E1"), "0");
        assert_eq!(show(&book, s, "F1"), "0", "a range over itself is a cycle");
        assert_eq!(
            book.circular_references(),
            vec![(s, at("A1")), (s, at("B1")), (s, at("E1")), (s, at("F1"))]
        );
        // Breaking a cycle clears its cells.
        book.set_input(s, at("B1"), "5").unwrap();
        assert_eq!(show(&book, s, "A1"), "6");
        assert_eq!(show(&book, s, "D1"), "42");
        assert_eq!(
            book.circular_references(),
            vec![(s, at("E1")), (s, at("F1"))]
        );
        book.set_input(s, at("E1"), "").unwrap();
        book.set_input(s, at("F1"), "=SUM(A1:E1)").unwrap();
        assert!(book.circular_references().is_empty());
        assert_eq!(show(&book, s, "F1"), "74");
    }

    /// Each array is as long as the last number of the one before says, a
    /// cell that shows only once that one has spilled.
    #[test]
    fn a_long_chain_of_arrays_settles_and_is_not_circular() {
        let (mut book, s) = book(&[]);
        let last = 40;
        for col in 1..=last {
            let before = CellRef::new(2, col - 1);
            let input = format!("=SEQUENCE({before})");
            book.set_input(s, CellRef::new(0, col), &input).unwrap();
        }
        for (input, shows) in [("=SEQUENCE(3)", "3"), ("=SEQUENCE(4)", "3")] {
            book.set_input(s, at("A1"), input).unwrap();
            assert_eq!(show(&book, s, &CellRef::new(2, last).to_string()), shows);
            assert!(book.circular_references().is_empty());
        }
    }

    #[test]
    fn iterative_calculation_settles_cycles() {
        let (mut book, s) = book(&[("A1", "=B1+1"), ("B1", "=A1*0.5"), ("C1", "=A1+B1")]);
        assert_eq!(show(&book, s, "A1"), "0");
        book.set_calc_settings(CalcSettings {
            iterative: true,
            max_iterations: 100,
            max_change: 0.001,
            ..CalcSettings::default()
        });
        // A1 = 0.5 A1 + 1 converges on 2, B1 on 1, within the allowed change.
        let a: f64 = show(&book, s, "A1").parse().unwrap();
        let b: f64 = show(&book, s, "B1").parse().unwrap();
        assert!((a - 2.).abs() < 0.002 && a < 2., "{a}");
        assert!((b - 1.).abs() < 0.001 && b < 1., "{b}");
        assert!(book.circular_references().is_empty());
        let c: f64 = show(&book, s, "C1").parse().unwrap();
        assert!((c - 3.).abs() < 0.003, "{c}");
        // One iteration at a time, by hand.
        let mut once = book.calc_settings();
        once.max_iterations = 1;
        book.set_calc_settings(once);
        book.set_input(s, at("D1"), "=D1+1").unwrap();
        assert_eq!(show(&book, s, "D1"), "1");
        book.set_input(s, at("E1"), "x").unwrap();
        assert_eq!(show(&book, s, "D1"), "2", "at every calculation");
        book.calculate_all();
        assert_eq!(show(&book, s, "D1"), "3");
        // Turning iteration off puts the cycles back to 0.
        book.set_calc_settings(CalcSettings::default());
        assert_eq!(show(&book, s, "D1"), "0");
        assert_eq!(show(&book, s, "A1"), "0");
        assert_eq!(book.circular_references().len(), 3);
    }

    #[test]
    fn formulas_put_in_together_with_calculation_off_read_each_other() {
        let (mut book, s) = book(&[("A1", "3")]);
        book.set_calc_settings(CalcSettings {
            automatic: false,
            ..CalcSettings::default()
        });
        let edits: Vec<_> = [
            ("D1", "=C1+1"),
            ("C1", "=B1+1"),
            ("B1", "=A1*2"),
            ("F1", "=G1"),
            ("G1", "=F1"),
        ]
        .map(|(cell, input)| (s, at(cell), input.to_owned()))
        .into();
        book.apply(&edits);
        assert_eq!(show(&book, s, "B1"), "6");
        assert_eq!(show(&book, s, "C1"), "7");
        assert_eq!(show(&book, s, "D1"), "8");
    }

    #[test]
    fn manual_calculation_waits_for_a_request() {
        let (mut book, s) = book(&[("A1", "1"), ("B1", "=A1*2"), ("C1", "=B1+1")]);
        book.set_calc_settings(CalcSettings {
            automatic: false,
            ..CalcSettings::default()
        });
        book.set_input(s, at("A1"), "10").unwrap();
        assert_eq!(show(&book, s, "B1"), "2", "not yet");
        assert!(book.has_pending_calculation());
        // A formula just entered is computed on its own.
        book.set_input(s, at("D1"), "=A1+B1").unwrap();
        assert_eq!(show(&book, s, "D1"), "12");
        book.calculate_now();
        assert_eq!(show(&book, s, "B1"), "20");
        assert_eq!(show(&book, s, "C1"), "21");
        assert_eq!(show(&book, s, "D1"), "30", "it read A1, which changed");
        assert!(!book.has_pending_calculation());
        book.set_input(s, at("E1"), "=D1").unwrap();
        assert_eq!(show(&book, s, "E1"), "30");
        book.calculate_all();
        assert_eq!(show(&book, s, "E1"), "30");
        // Calculating one sheet leaves the others waiting.
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(other, at("A1"), "=Sheet1!A1").unwrap();
        book.set_input(s, at("A1"), "100").unwrap();
        book.calculate_sheet(s);
        assert_eq!(show(&book, s, "B1"), "200");
        assert_eq!(show(&book, other, "A1"), "10");
        assert!(book.has_pending_calculation());
        // Going back to automatic computes what waited.
        book.set_calc_settings(CalcSettings::default());
        assert_eq!(show(&book, other, "A1"), "100");
        assert!(!book.has_pending_calculation());
    }

    /// As Excel has it: a copy shows its source's value until calculated.
    #[test]
    fn a_copied_formula_shows_its_sources_value_until_calculated() {
        let (mut book, s) = book(&[("A1", "1"), ("A2", "2"), ("B1", "=A1*10"), ("B2", "=A2")]);
        book.set_calc_settings(CalcSettings {
            automatic: false,
            ..CalcSettings::default()
        });
        let shown = |book: &Book, at: CellRef| book.get(s, at).cloned();
        // B2 is out of date when it is pasted over.
        book.set_input(s, at("A2"), "3").unwrap();
        let ten = shown(&book, at("B1"));
        let copy = book.copied_input("=A2*10".into(), ten.as_ref());
        let undo = book.apply_inputs(&[(s, at("B2"), "".into()), (s, at("B2"), copy)]);
        assert_eq!(show(&book, s, "B2"), "10");
        // Undone and redone, each shows what it did.
        let redo = book.apply_inputs(&undo);
        assert_eq!(show(&book, s, "B2"), "2");
        book.apply_inputs(&redo);
        assert_eq!(show(&book, s, "B2"), "10");
        book.calculate_now();
        assert_eq!(show(&book, s, "B2"), "30");
        // A copied array does not spill until then either.
        let copy = book.copied_input("=SEQUENCE(2)".into(), ten.as_ref());
        book.apply_inputs(&[(s, at("D1"), copy)]);
        assert_eq!(show(&book, s, "D1"), "10");
        assert_eq!(shown(&book, at("D2")), None);
        book.calculate_now();
        assert_eq!(show(&book, s, "D1"), "1");
        assert_eq!(show(&book, s, "D2"), "2");
        // And with automatic calculation it is computed at once.
        book.set_calc_settings(CalcSettings::default());
        assert!(matches!(
            book.copied_input("=A1".into(), ten.as_ref()),
            CellInput::Typed(_)
        ));
    }
}
