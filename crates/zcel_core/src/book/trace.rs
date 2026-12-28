//! Precedents and dependents: the cells a formula reads and the formulas
//! that read a cell, as Trace Precedents, Trace Dependents and Go To
//! Special show them in Excel.
//!
//! These are queries; nothing here changes the book. They follow what a
//! formula's text says, as Excel's arrows do, not what it happened to
//! read when it last ran:
//!
//! - cells and ranges, on any sheet, and every sheet of a run of sheets;
//! - a defined name stands for what its definition reads, and a
//!   structured reference for the cells of its table it covers now;
//! - `A1#` stands for the cells the array spills into; written with its
//!   sheet, as it always is in a name, for A1 alone, as Excel has it;
//! - two references with a space between them stand for the cells they
//!   share, so `SUM(A1:B3 B2:B5)` reads `B2:B3` alone, but when one of
//!   them is a name or a spill, Excel takes both to be read whole;
//! - two references with a colon between them, one of them
//!   a name, stand for the cells from the one to the other;
//! - OFFSET and INDEX read the references written in their arguments and
//!   INDIRECT reads nothing, whatever cells they land on.
//!
//! A cell an array spills into has no formula of its own; it reads what
//! the formula that spills there reads, and a formula that reads another
//! is listed with all the cells it spills into. Excel does the same
//! (`Range.DirectPrecedents`, `Range.DirectDependents`).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::{Addr, Book, Cell, cells_of};
use crate::formula::Expr;
use crate::{CellRange, CellRef, CellValue, SheetId};

/// The most areas followed for a formula. Names of unions of names, and
/// unions with only a space between them, stand for any number.
const MOST_TRACED: usize = 1 << 16;
/// How deep references are followed inside one another, names that stand
/// for names among them. It takes stack, of which a thread working in the
/// background has little.
const MOST_NESTED: u16 = 256;

/// Cells of several sheets.
type Areas = Vec<(SheetId, CellRange)>;

/// What tracing one formula has found of the names it uses, each of which
/// is followed once however often it is used: a name may use another
/// twice, that one a third twice, and so on.
#[derive(Default)]
struct Followed {
    /// The names whose definitions were read, by the sheet they are read
    /// on and in lower case.
    read: HashSet<(SheetId, String)>,
    /// The cells names stand for; `None` for one that stands for something
    /// else, or is still being followed.
    areas: HashMap<(SheetId, String), Option<Areas>>,
}

impl Book {
    /// The cells the formula in `at` reads directly, as ranges, sorted and
    /// without repeats (ranges may overlap). Empty for a cell without a
    /// formula. For a cell an array spills into, what the spilling
    /// formula reads.
    pub fn direct_precedents(&self, sheet: SheetId, at: CellRef) -> Vec<(SheetId, CellRange)> {
        let anchor = self.formula_cell_of(Addr { sheet, at });
        let Some(formula) = self.cell(anchor).and_then(Cell::formula) else {
            return Vec::new();
        };
        let expr = formula.expr();
        let mut out = Vec::new();
        let mut followed = Followed::default();
        let mut waiting = vec![(anchor.sheet, Cow::Borrowed(&*expr))];
        while let Some((on, expr)) = waiting.pop() {
            let mut names = Vec::new();
            self.collect_read(
                on,
                Some(anchor.at),
                &expr,
                &mut followed,
                &mut names,
                &mut out,
            );
            for (on, name) in names {
                if followed.read.insert((on, name.to_lowercase()))
                    && let Some(definition) = self.name_expr_at(on, &name, Some(anchor.at))
                {
                    waiting.push((on, definition));
                }
            }
        }
        out.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        out
    }

    /// The formulas that read the cell `at` directly, each as the cells
    /// it shows in: one cell, or for an array that spills, its whole
    /// area, the formula's own cell first. Sorted by sheet and cell.
    pub fn direct_dependents(&self, sheet: SheetId, at: CellRef) -> Vec<(SheetId, CellRange)> {
        let cell = Addr { sheet, at };
        // Whatever is linked to the cell, by its text or by what it read
        // when it ran, is looked at; what its text reads decides.
        self.dependents_of(cell)
            .into_iter()
            .filter(|reader| {
                self.direct_precedents(reader.sheet, reader.at)
                    .iter()
                    .any(|(s, r)| *s == sheet && r.contains(at))
            })
            .map(|reader| (reader.sheet, self.shown_area(reader)))
            .collect()
    }

    /// The cells of the formulas that show in `range`: those in it, and
    /// those of the arrays that spill into it.
    pub fn formulas_shown_in(&self, sheet: SheetId, range: CellRange) -> Vec<CellRef> {
        let formulas = self.formula_cells_in(sheet, range);
        formulas.into_iter().map(|formula| formula.at).collect()
    }

    /// The cells of `range` that show an error, in order.
    pub fn error_cells_in(&self, sheet: SheetId, range: CellRange) -> Vec<CellRef> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        grid.cells
            .range(range)
            .filter(|(_, cell)| matches!(cell.value(), CellValue::Error(_)))
            .map(|(at, _)| at)
            .collect()
    }

    /// The precedents of `at` level by level: first what its formula
    /// reads, then what the formulas among those cells read that was not
    /// reached before, and so on, on every sheet. Trace Precedents draws
    /// a level at each press.
    pub fn precedent_levels(&self, sheet: SheetId, at: CellRef) -> Vec<Vec<(SheetId, CellRange)>> {
        let mut levels = Vec::new();
        let mut seen: BTreeSet<Addr> = BTreeSet::new();
        let start = self.formula_cell_of(Addr { sheet, at });
        seen.insert(start);
        let mut formulas = vec![start];
        let mut listed: BTreeSet<(SheetId, CellRef, CellRef)> = BTreeSet::new();
        while !formulas.is_empty() {
            let mut level: Vec<(SheetId, CellRange)> = Vec::new();
            for formula in std::mem::take(&mut formulas) {
                for area in self.direct_precedents(formula.sheet, formula.at) {
                    if listed.insert((area.0, area.1.start, area.1.end)) {
                        level.push(area);
                    }
                }
            }
            if level.is_empty() {
                break;
            }
            for (on, range) in &level {
                for cell in self.formula_cells_in(*on, *range) {
                    if seen.insert(cell) {
                        formulas.push(cell);
                    }
                }
            }
            level.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
            levels.push(level);
        }
        levels
    }

    /// The dependents of `at` level by level: first the formulas that
    /// read it, then the formulas that read those (or a cell they spill
    /// into) and were not reached before, and so on, on every sheet.
    pub fn dependent_levels(&self, sheet: SheetId, at: CellRef) -> Vec<Vec<(SheetId, CellRange)>> {
        let mut levels = Vec::new();
        let mut seen: BTreeSet<Addr> = BTreeSet::new();
        let mut cells = vec![Addr { sheet, at }];
        while !cells.is_empty() {
            let mut level: Vec<(SheetId, CellRange)> = Vec::new();
            for cell in std::mem::take(&mut cells) {
                for (on, area) in self.direct_dependents(cell.sheet, cell.at) {
                    let formula = Addr {
                        sheet: on,
                        at: area.start,
                    };
                    if seen.insert(formula) {
                        level.push((on, area));
                    }
                }
            }
            if level.is_empty() {
                break;
            }
            level.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
            for (on, area) in &level {
                cells.extend(cells_of(area).map(|at| Addr { sheet: *on, at }));
            }
            levels.push(level);
        }
        levels
    }

    /// The cell holding the formula that shows in `cell`: itself, or the
    /// cell of the array spilling into it.
    fn formula_cell_of(&self, cell: Addr) -> Addr {
        self.calc.spills.anchor_of(cell).unwrap_or(cell)
    }

    /// The cells a formula shows in: its own, or all it spills into.
    fn shown_area(&self, formula: Addr) -> CellRange {
        self.calc
            .spills
            .active_area(formula)
            .unwrap_or(CellRange::single(formula.at))
    }

    /// The cells holding the formulas that show in `range`.
    fn formula_cells_in(&self, sheet: SheetId, range: CellRange) -> Vec<Addr> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let mut out: Vec<Addr> = grid
            .cells
            .range(range)
            .filter(|(_, cell)| cell.formula().is_some())
            .map(|(at, _)| Addr { sheet, at })
            .collect();
        for (at, _) in self.calc.spills.covered_in(sheet, range) {
            if let Some(anchor) = self.calc.spills.anchor_of(Addr { sheet, at }) {
                out.push(anchor);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Adds what `expr`, in a formula in `origin` on `sheet`, reads, and
    /// to `names` those in it that do not stand for a reference alone
    /// (see [`Book::reference_areas`]), whose definitions it reads too.
    fn collect_read(
        &self,
        sheet: SheetId,
        origin: Option<CellRef>,
        expr: &Expr,
        followed: &mut Followed,
        names: &mut Vec<(SheetId, String)>,
        out: &mut Vec<(SheetId, CellRange)>,
    ) {
        if out.len() > MOST_TRACED {
            return;
        }
        if let Some(areas) = self.reference_areas(sheet, origin, expr, 0, followed) {
            out.extend(areas);
            return;
        }
        let mut each = |e: &Expr| self.collect_read(sheet, origin, e, followed, names, out);
        match expr {
            Expr::Unary(_, e) => each(e),
            Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                each(l);
                each(r);
            }
            Expr::Call(_, args) | Expr::Union(args) => args.iter().for_each(each),
            Expr::Apply(callee, args) => {
                each(callee);
                args.iter().for_each(each);
            }
            Expr::Array(rows) => rows.iter().flatten().for_each(each),
            Expr::Name(name) => names.push((sheet, name.to_string())),
            Expr::SheetName(on, name) => names.push((*on, name.to_string())),
            _ => {}
        }
    }

    /// The cells `name` stands for when it is defined as a reference.
    fn name_areas(
        &self,
        sheet: SheetId,
        origin: Option<CellRef>,
        name: &str,
        depth: u16,
        followed: &mut Followed,
    ) -> Option<Vec<(SheetId, CellRange)>> {
        let key = (sheet, name.to_lowercase());
        if let Some(known) = followed.areas.get(&key) {
            return known.clone();
        }
        followed.areas.insert(key.clone(), None);
        let definition = self.name_expr_at(sheet, name, origin)?;
        let areas = self.reference_areas(sheet, origin, &definition, depth + 1, followed);
        followed.areas.insert(key, areas.clone());
        areas
    }

    /// The cells `expr` stands for when it is a reference written out: a
    /// cell, a range, a spill, a structured reference, a name defined as
    /// one, or a union or intersection of such. `None` for anything
    /// computed.
    fn reference_areas(
        &self,
        sheet: SheetId,
        origin: Option<CellRef>,
        expr: &Expr,
        depth: u16,
        followed: &mut Followed,
    ) -> Option<Vec<(SheetId, CellRange)>> {
        if depth >= MOST_NESTED {
            return None;
        }
        let depth = depth + 1;
        Some(match expr {
            Expr::Ref(at) => vec![(sheet, CellRange::single(*at))],
            Expr::Range(r) => vec![(sheet, *r)],
            Expr::SheetRef(on, r) => vec![(*on, *r)],
            Expr::SheetSpan(first, last, r) => self
                .sheets_between(*first, *last)
                .into_iter()
                .map(|s| (s, *r))
                .collect(),
            // Excel draws the arrow of `Sheet2!A1#` to A1 alone, and does
            // not count the formula among the dependents of the other
            // cells of the array, on the array's own sheet too; without a
            // sheet the whole array is read.
            Expr::Spill(Some(on), at) => vec![(*on, CellRange::single(*at))],
            Expr::Spill(None, at) => {
                let area = self
                    .calc
                    .spills
                    .active_area(Addr { sheet, at: *at })
                    .unwrap_or(CellRange::single(*at));
                vec![(sheet, area)]
            }
            Expr::Structured(sref) => self
                .resolve_structured(sref, sheet, origin)
                .ok()
                .into_iter()
                .collect(),
            Expr::Name(name) => return self.name_areas(sheet, origin, name, depth, followed),
            Expr::SheetName(on, name) => {
                return self.name_areas(*on, origin, name, depth, followed);
            }
            Expr::Union(parts) => {
                let mut all = Vec::new();
                for part in parts.iter() {
                    all.extend(self.reference_areas(sheet, origin, part, depth, followed)?);
                    if all.len() > MOST_TRACED {
                        return None;
                    }
                }
                all
            }
            Expr::Intersect(l, r) => {
                let l_areas = self.reference_areas(sheet, origin, l, depth, followed)?;
                let r_areas = self.reference_areas(sheet, origin, r, depth, followed)?;
                if known_only_when_run(l) || known_only_when_run(r) {
                    return Some(l_areas.into_iter().chain(r_areas).collect());
                }
                if l_areas.len().saturating_mul(r_areas.len()) > MOST_TRACED {
                    return None;
                }
                l_areas
                    .iter()
                    .flat_map(|(s, a)| {
                        r_areas
                            .iter()
                            .filter(move |(t, _)| t == s)
                            .filter_map(move |(_, b)| a.intersection(b).map(|shared| (*s, shared)))
                    })
                    .collect()
            }
            Expr::RangeOf(l, r) => {
                let l = self.reference_areas(sheet, origin, l, depth, followed)?;
                let r = self.reference_areas(sheet, origin, r, depth, followed)?;
                let mut areas = l.into_iter().chain(r);
                let (s, first) = areas.next()?;
                let whole = areas.try_fold(first, |whole, (t, area)| {
                    (t == s).then(|| whole.union(&area))
                })?;
                vec![(s, whole)]
            }
            _ => return None,
        })
    }
}

/// Whether Excel leaves the cells `expr` shares with another reference to
/// the calculation: those of a name or a spill.
fn known_only_when_run(expr: &Expr) -> bool {
    match expr {
        Expr::Spill(..) | Expr::Name(_) | Expr::SheetName(..) => true,
        Expr::Intersect(l, r) => known_only_when_run(l) || known_only_when_run(r),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellRange, CellRef, SheetId};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn areas(book: &Book, found: &[(SheetId, CellRange)]) -> Vec<String> {
        found
            .iter()
            .map(|(s, r)| format!("{}!{r}", book.sheet_name(*s)))
            .collect()
    }

    /// A range between references reads what lies between them, whatever
    /// its ends are, and follows a change there.
    #[test]
    fn a_range_between_references_reads_all_of_it() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        for (cell, input) in [("A1", "1"), ("B2", "2"), ("C3", "3")] {
            book.set_input(data, at(cell), input).unwrap();
        }
        book.define_name("Last", None, "Data!$C$3").unwrap();
        let formulas = [
            "=SUM(Data!A1:INDEX(Data!C3:C3,1))",
            "=SUM(Data!A1:Last)",
            "=SUM((Data!A1,Data!C3):Data!A1)",
        ];
        for (row, f) in formulas.iter().enumerate() {
            book.set_input(s, CellRef::new(row as u32, 0), f).unwrap();
        }
        let shown = |book: &Book| -> Vec<String> {
            (0..3)
                .map(|row| book.display(s, CellRef::new(row, 0)).unwrap())
                .collect()
        };
        assert_eq!(shown(&book), ["6", "6", "6"]);
        book.set_input(data, at("B2"), "20").unwrap();
        assert_eq!(shown(&book), ["24", "24", "24"]);
    }

    #[test]
    fn levels_go_through_other_sheets_and_spills() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        for (sheet, cell, input) in [
            (s, "A1", "1"),
            (s, "A2", "2"),
            (data, "A1", "=Sheet1!A1*2"),
            (s, "B1", "=Data!A1+A2"),
            (s, "C1", "=B1:B1*{1;2}"),
            (s, "D1", "=SUM(C1#)"),
            (s, "D2", "=C2"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        let levels: Vec<Vec<String>> = book
            .precedent_levels(s, at("D1"))
            .iter()
            .map(|l| areas(&book, l))
            .collect();
        assert_eq!(
            levels,
            [
                vec!["Sheet1!C1:C2"],
                vec!["Sheet1!B1"],
                vec!["Sheet1!A2", "Data!A1"],
                vec!["Sheet1!A1"],
            ]
        );
        let levels: Vec<Vec<String>> = book
            .dependent_levels(s, at("A1"))
            .iter()
            .map(|l| areas(&book, l))
            .collect();
        assert_eq!(
            levels,
            [
                vec!["Data!A1"],
                vec!["Sheet1!B1"],
                vec!["Sheet1!C1:C2"],
                vec!["Sheet1!D1", "Sheet1!D2"],
            ]
        );
        // A cell an array spills into reads what the array's formula reads.
        assert_eq!(
            areas(&book, &book.direct_precedents(s, at("C2"))),
            ["Sheet1!B1"]
        );
        assert!(book.direct_precedents(s, at("A1")).is_empty());
        assert!(book.direct_dependents(s, at("D1")).is_empty());
    }

    /// As `Range.DirectPrecedents` and `Range.DirectDependents` of Excel
    /// 365 answered for the same cells.
    #[test]
    fn spills_and_names_are_read_as_excel_says() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("E1"), "=SEQUENCE(3)").unwrap();
        for (name, definition) in [
            ("spl", "Sheet1!$E$1#"),
            ("two", "SUM(Sheet1!$E$1#)"),
            ("rng", "Sheet1!$E$1:$E$3"),
        ] {
            book.define_name(name, None, definition).unwrap();
        }
        let cases = [
            ("F1", "=SUM(E1#)", "E1:E3"),
            ("G1", "=SUM(Sheet1!E1#)", "E1"),
            ("H1", "=SUM(spl)", "E1"),
            ("I1", "=SUM(two)", "E1"),
            ("J1", "=SUM(rng)", "E1:E3"),
            ("K1", "=SUM(E2:E5 E1#)", "E1:E3 E2:E5"),
            ("L1", "=SUM(E2:E3 E1:E2)", "E2"),
            ("O1", "=SUM((E1#,E5))", "E1:E3 E5"),
            ("P1", "=SUM(rng E2:E6)", "E1:E3 E2:E6"),
            ("Q1", "=SUM(E1:rng)", "E1:E3"),
        ];
        for (cell, input, _) in cases {
            book.set_input(s, at(cell), input).unwrap();
        }
        let plain = |found: &[(SheetId, CellRange)]| {
            let cells: Vec<String> = found.iter().map(|(_, r)| r.to_string()).collect();
            cells.join(" ")
        };
        for (cell, input, excel) in cases {
            let read = book.direct_precedents(s, at(cell));
            assert_eq!(plain(&read), excel, "{cell} {input}");
        }
        for (cell, excel) in [
            ("E1", "F1 G1 H1 I1 J1 K1 O1 P1 Q1"),
            ("E2", "F1 J1 K1 L1 O1 P1 Q1"),
            ("E3", "F1 J1 K1 O1 P1 Q1"),
            ("E4", "K1 P1"),
        ] {
            assert_eq!(plain(&book.direct_dependents(s, at(cell))), excel, "{cell}");
        }
    }

    #[test]
    fn a_reference_loop_ends() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "=B1+1").unwrap();
        book.set_input(s, at("B1"), "=A1+1").unwrap();
        assert_eq!(book.precedent_levels(s, at("A1")).len(), 2);
        assert_eq!(book.dependent_levels(s, at("A1")).len(), 2);
    }
}
