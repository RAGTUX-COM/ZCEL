//! What recalculation learns by evaluating formulas, beyond their text:
//! which formulas are volatile (NOW, RAND, OFFSET, INDIRECT) and so
//! recalculate on every change, which cells OFFSET, INDIRECT and `A1#`
//! actually read, so formulas run after the cells they read, and where
//! array results spill.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::spill::{Spills, intersection};
use super::{Addr, Book, Cell, Content, INDEXED_RANGE_CELLS, area, cells_of};
use crate::formula;
use crate::{CellError, CellRange, CellValue, SheetId};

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
    /// Formulas that cannot be ordered because they sit on, or downstream of,
    /// a reference cycle get `#CIRC!`.
    pub(super) fn recalculate(&mut self, changed: &[Addr]) {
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

        // Kahn's algorithm: evaluate each formula once all its inputs are done.
        let mut ready: Vec<Addr> = seen
            .iter()
            .filter(|c| !waiting.contains_key(c))
            .copied()
            .collect();
        let mut done: HashSet<Addr> = HashSet::with_capacity(seen.len());
        let mut deferrals: HashMap<Addr, u8> = HashMap::new();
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
                if reads_itself {
                    self.calc.spills.clear(cell);
                    self.set_result(cell, CellValue::Error(CellError::Circular));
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
                                        || spilled.is_some_and(|a| intersection(a, *r).is_some()))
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

        for cell in waiting.into_keys() {
            self.calc.spills.clear(cell);
            self.set_result(cell, CellValue::Error(CellError::Circular));
        }
    }

    fn set_result(&mut self, addr: Addr, value: CellValue) {
        if let Some(Cell {
            content: Content::Formula(f),
            ..
        }) = self.cell_mut(addr)
        {
            f.value = value;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Calc {
    /// Formulas whose last evaluation was volatile.
    volatile: BTreeSet<Addr>,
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
        self.arrays.retain(|f| f.sheet != sheet);
        self.spills.forget_sheet(sheet);
    }
}

#[cfg(test)]
mod tests {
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
        book.define_name("Total", None, "Data!A1:A2").unwrap();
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
        assert_eq!(show(&book, s, "C1"), "#CIRC!");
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
        assert_eq!(show(&book, s, "A1"), "#CIRC!");
    }
}
