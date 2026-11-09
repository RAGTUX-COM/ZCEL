//! What recalculation learns by evaluating formulas, beyond their text:
//! which formulas are volatile (NOW, RAND, OFFSET, INDIRECT) and so
//! recalculate on every change, which cells OFFSET, INDIRECT and `A1#`
//! actually read, so formulas run after the cells they read, and where
//! array results spill.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::spill::{Spills, intersection};
use super::{Addr, Book, Cell, Content, INDEXED_RANGE_CELLS, area, cells_of};
use crate::formula;
use crate::{CellRange, CellRef, CellValue, SheetId};

/// When and how formulas are recalculated: Excel's calculation options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalcSettings {
    /// Recalculate on every change; otherwise only on request, with the
    /// cell just entered computed on its own.
    pub automatic: bool,
    /// Resolve circular references by going round them, up to
    /// `max_iterations` times or until no value changes by more than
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
            iterative: false,
            max_iterations: 100,
            max_change: 0.001,
        }
    }
}

/// How many times one recalculation puts off a formula that turned out to
/// read cells not yet recalculated, before it settles for what it has.
const MAX_DEFERRALS: u8 = 4;

/// How many times one recalculation goes round again for cells that
/// started or stopped showing spilled values.
const MAX_SPILL_ROUNDS: usize = 8;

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

    /// Manual mode: computes the changed cells themselves and puts off
    /// what depends on them.
    fn recalculate_manually(&mut self, changed: &[Addr]) {
        for &cell in changed {
            if let Some(f) = self.cell(cell).and_then(Cell::formula) {
                let result = formula::evaluate_cell(&f.expr, self, cell.sheet, cell.at);
                self.calc.record(cell, &result);
                let shown = self.place(cell, result.value, result.spill);
                self.set_result(cell, shown);
            }
            let readers = self.readers_of(cell);
            self.calc.pending.extend(readers);
        }
    }

    /// Computes everything that waited while calculation was manual, and
    /// every volatile formula.
    pub fn calculate_now(&mut self) {
        let pending: Vec<Addr> = std::mem::take(&mut self.calc.pending).into_iter().collect();
        self.recalculate_now(&pending);
    }

    /// Like [`Book::calculate_now`], for the formulas on one sheet only.
    pub fn calculate_sheet(&mut self, sheet: SheetId) {
        let (on_sheet, elsewhere): (Vec<Addr>, Vec<Addr>) = std::mem::take(&mut self.calc.pending)
            .into_iter()
            .partition(|a| a.sheet == sheet);
        self.calc.pending.extend(elsewhere);
        self.recalculate_now(&on_sheet);
    }

    /// Recomputes every formula in the book.
    pub fn calculate_all(&mut self) {
        self.calc.pending.clear();
        let formulas: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|s| {
                s.grid
                    .cells
                    .iter()
                    .filter(|(_, c)| c.formula().is_some())
                    .map(move |(at, _)| Addr {
                        sheet: s.id,
                        at: *at,
                    })
            })
            .collect();
        self.recalculate_now(&formulas);
    }

    /// Whether formulas wait to be calculated (manual mode).
    pub fn has_pending_calculation(&self) -> bool {
        !self.calc.pending.is_empty()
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
        if settings.automatic && !before.automatic {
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

    fn recalculate_now(&mut self, changed: &[Addr]) {
        let mut seeds: Vec<Addr> = changed.to_vec();
        seeds.extend(self.calc.volatile());
        for _ in 0..MAX_SPILL_ROUNDS {
            seeds.extend(self.calc.spills.take_moved());
            if seeds.is_empty() {
                return;
            }
            // Writing in a spill's way blocks it, and clearing one frees it.
            let anchors: Vec<Addr> = seeds
                .iter()
                .flat_map(|c| self.calc.spills.anchors_covering(*c))
                .collect();
            seeds.extend(anchors);
            self.recalculate_once(&seeds);
            seeds.clear();
        }
    }

    /// Formulas that read `cell`, and for the anchor of a spill, the
    /// formulas reading the cells it spills into.
    fn readers_of(&self, cell: Addr) -> Vec<Addr> {
        let mut out = self.dependents_of(cell);
        if let Some(area) = self.calc.spills.active_area(cell) {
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

    fn recalculate_once(&mut self, changed: &[Addr]) {
        // Walk the dependents, recording edges and how many affected cells each
        // formula waits on.
        let mut edges: HashMap<Addr, Vec<Addr>> = HashMap::new();
        let mut waiting: HashMap<Addr, usize> = HashMap::new();
        let mut seen: HashSet<Addr> = changed.iter().copied().collect();
        let mut queue: VecDeque<Addr> = seen.iter().copied().collect();
        while let Some(cell) = queue.pop_front() {
            let deps = self.readers_of(cell);
            for &f in &deps {
                *waiting.entry(f).or_default() += 1;
                if seen.insert(f) {
                    queue.push_back(f);
                }
            }
            edges.insert(cell, deps);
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
        let mut done: HashSet<Addr> = HashSet::with_capacity(seen.len());
        let mut deferrals: HashMap<Addr, u8> = HashMap::new();
        loop {
            while let Some(cell) = ready.pop() {
                if let Some(f) = self.cell(cell).and_then(Cell::formula) {
                    let result = formula::evaluate_cell(&f.expr, self, cell.sheet, cell.at);
                    let changed_reads = self.calc.record(cell, &result);
                    let shown = self.place(cell, result.value, result.spill);
                    self.set_result(cell, shown);
                    let reads_itself = self
                        .calc
                        .reads_of(cell)
                        .iter()
                        .any(|(s, r)| *s == cell.sheet && r.contains(cell.at));
                    if reads_itself && !self.settings.iterative {
                        // A reference it built points back at itself: a cycle
                        // of one, shown as 0 like any other.
                        self.calc.spills.clear(cell);
                        self.set_result(cell, CellValue::Number(0.));
                        self.calc.circular.insert(cell);
                    }
                    if changed_reads {
                        let reads = self.calc.reads_of(cell);
                        // It now reads cells this recalculation has yet to reach,
                        // or cells spilled by formulas it has yet to reach: run
                        // it again once they are done.
                        let spills = &self.calc.spills;
                        let pending: Vec<Addr> = seen
                            .iter()
                            .filter(|c| **c != cell && !done.contains(*c))
                            .filter(|c| {
                                let spilled = spills.active_area(**c);
                                reads.iter().any(|(s, r)| {
                                    *s == c.sheet
                                        && (r.contains(c.at)
                                            || spilled
                                                .is_some_and(|a| intersection(a, *r).is_some()))
                                })
                            })
                            .copied()
                            .collect();
                        let tries = deferrals.entry(cell).or_default();
                        if !pending.is_empty() && *tries < MAX_DEFERRALS {
                            *tries += 1;
                            waiting.insert(cell, pending.len());
                            for p in pending {
                                edges.entry(p).or_default().push(cell);
                            }
                            continue;
                        }
                    }
                }
                done.insert(cell);
                for f in edges.remove(&cell).unwrap_or_default() {
                    let n = waiting.get_mut(&f).expect("every edge target is counted");
                    *n -= 1;
                    if *n == 0 {
                        waiting.remove(&f);
                        ready.push(f);
                    }
                }
            }
            if waiting.is_empty() {
                break;
            }
            // What still waits sits on a reference cycle, or downstream of one.
            // Settle the cycles nothing else feeds, then carry on from them.
            let cycles = source_cycles(&waiting, &edges);
            for cycle in cycles {
                if self.settings.iterative {
                    self.iterate_cycle(&cycle);
                } else {
                    for &cell in &cycle {
                        self.calc.spills.clear(cell);
                        self.set_result(cell, CellValue::Number(0.));
                        self.calc.circular.insert(cell);
                    }
                }
                // Every member settles before any reader is released, so no
                // member is computed again from the others' new values.
                for cell in &cycle {
                    waiting.remove(cell);
                    done.insert(*cell);
                }
                for cell in &cycle {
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
    }

    /// Computes the formulas of a cycle round and round, in cell order,
    /// until no value moves by more than the allowed change or the
    /// iterations run out, as Excel's iterative calculation does.
    fn iterate_cycle(&mut self, cycle: &[Addr]) {
        let mut cells: Vec<Addr> = cycle.to_vec();
        cells.sort_unstable();
        // Remembered as a cycle, to be recomputed if iteration is turned off.
        self.calc.circular.extend(cells.iter().copied());
        let CalcSettings {
            max_iterations,
            max_change,
            ..
        } = self.settings;
        for _ in 0..max_iterations.max(1) {
            let mut biggest = 0f64;
            for &cell in &cells {
                let Some(f) = self.cell(cell).and_then(Cell::formula) else {
                    continue;
                };
                let before = f.value.clone();
                let result = formula::evaluate_cell(&f.expr, self, cell.sheet, cell.at);
                self.calc.record(cell, &result);
                let shown = self.place(cell, result.value, result.spill);
                let change = match (&before, &shown) {
                    (CellValue::Number(a), CellValue::Number(b)) => (a - b).abs(),
                    (a, b) if a == b => 0.,
                    _ => f64::INFINITY,
                };
                biggest = biggest.max(change);
                self.set_result(cell, shown);
            }
            if biggest <= max_change {
                break;
            }
        }
    }

    fn set_result(&mut self, addr: Addr, value: CellValue) {
        if let Some(Cell {
            content: Content::Formula(f),
            ..
        }) = self.cell_mut(addr)
            && f.value != value
        {
            f.value = value;
            self.lookups.invalidate(addr.sheet, addr.at);
        }
        // Placing the result may have spilled it, or ended a spill.
        self.forget_spilled_lookups();
    }
}

/// Among cells still waiting on one another, the groups that form cycles
/// and are not fed by any other waiting cell: `edges` maps a cell to the
/// formulas reading it. Each group is one strongly connected part of the
/// graph.
fn source_cycles(
    waiting: &HashMap<Addr, usize>,
    edges: &HashMap<Addr, Vec<Addr>>,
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

#[derive(Debug, Clone, Default)]
pub(super) struct Calc {
    /// Formulas whose last evaluation was volatile.
    volatile: BTreeSet<Addr>,
    /// Formulas waiting to be calculated while calculation is manual.
    pending: BTreeSet<Addr>,
    /// Formulas found on a reference cycle by the last calculation.
    circular: BTreeSet<Addr>,
    /// Formula → the references it resolved at run time.
    reads: HashMap<Addr, Vec<(SheetId, CellRange)>>,
    /// Cell → formulas reading it through a resolved reference, counted
    /// per reference so overlapping ones unlink cleanly.
    readers: HashMap<Addr, HashMap<Addr, u32>>,
    /// Large resolved references, as `(sheet, range, formula)`.
    wide: Vec<(SheetId, CellRange, Addr)>,
    /// Formulas whose last evaluation made arrays.
    arrays: HashSet<Addr>,
    /// Where array results spill.
    pub spills: Spills,
}

impl Calc {
    pub fn volatile(&self) -> impl Iterator<Item = Addr> + '_ {
        self.volatile.iter().copied()
    }

    pub fn is_array(&self, formula: Addr) -> bool {
        self.arrays.contains(&formula)
    }

    /// Records what evaluating `formula` found; returns whether the
    /// references it resolved changed.
    pub fn record(&mut self, formula: Addr, result: &formula::Evaluation) -> bool {
        if result.volatile {
            self.volatile.insert(formula);
        } else {
            self.volatile.remove(&formula);
        }
        if result.arrays {
            self.arrays.insert(formula);
        } else {
            self.arrays.remove(&formula);
        }
        let reads = &result.reads;
        let old = self.reads.get(&formula).map_or(&[][..], Vec::as_slice);
        if old == reads.as_slice() {
            return false;
        }
        self.unlink(formula);
        for &(sheet, range) in reads {
            if area(&range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(&range) {
                    let cell = Addr { sheet, at };
                    *self
                        .readers
                        .entry(cell)
                        .or_default()
                        .entry(formula)
                        .or_default() += 1;
                }
            } else {
                self.wide.push((sheet, range, formula));
            }
        }
        if !reads.is_empty() {
            self.reads.insert(formula, reads.clone());
        }
        true
    }

    /// The references `formula` resolved when it last ran.
    pub fn reads_of(&self, formula: Addr) -> &[(SheetId, CellRange)] {
        self.reads.get(&formula).map_or(&[], Vec::as_slice)
    }

    fn unlink(&mut self, formula: Addr) {
        let Some(old) = self.reads.remove(&formula) else {
            return;
        };
        for (sheet, range) in old {
            if area(&range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(&range) {
                    let cell = Addr { sheet, at };
                    let Some(counts) = self.readers.get_mut(&cell) else {
                        continue;
                    };
                    if let Some(n) = counts.get_mut(&formula) {
                        *n -= 1;
                        if *n == 0 {
                            counts.remove(&formula);
                        }
                    }
                    if counts.is_empty() {
                        self.readers.remove(&cell);
                    }
                }
            } else if let Some(i) = self.wide.iter().position(|e| *e == (sheet, range, formula)) {
                self.wide.swap_remove(i);
            }
        }
    }

    /// Formulas that read `cell` through a resolved reference.
    pub fn readers_of(&self, cell: Addr, out: &mut Vec<Addr>) {
        out.extend(self.readers.get(&cell).into_iter().flat_map(|m| m.keys()));
        out.extend(
            self.wide
                .iter()
                .filter(|(sheet, range, _)| *sheet == cell.sheet && range.contains(cell.at))
                .map(|(_, _, f)| *f),
        );
    }

    /// Forgets a formula that was removed or moved.
    pub fn forget(&mut self, formula: Addr) {
        self.volatile.remove(&formula);
        self.pending.remove(&formula);
        self.circular.remove(&formula);
        self.arrays.remove(&formula);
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
        self.volatile.retain(|f| f.sheet != sheet);
        self.pending.retain(|f| f.sheet != sheet);
        self.circular.retain(|f| f.sheet != sheet);
        self.arrays.retain(|f| f.sheet != sheet);
        self.spills.forget_sheet(sheet);
    }
}

#[cfg(test)]
mod tests {
    use super::CalcSettings;
    use crate::{Book, CellRef, SheetId};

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
        assert_eq!(show(&book, s, "D1"), "1", "nothing it reads changed");
        book.calculate_all();
        assert_eq!(show(&book, s, "D1"), "2");
        // Turning iteration off puts the cycles back to 0.
        book.set_calc_settings(CalcSettings::default());
        assert_eq!(show(&book, s, "D1"), "0");
        assert_eq!(show(&book, s, "A1"), "0");
        assert_eq!(book.circular_references().len(), 3);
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
}
