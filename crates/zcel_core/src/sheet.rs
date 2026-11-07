use std::collections::{HashMap, HashSet, VecDeque};

use crate::NumberFormat;
use crate::formula::{self, BinaryOp, CellSource, Expr, FormulaError, UnaryOp};
use crate::{CellError, CellRange, CellRef, CellValue, Direction, MAX_COLS, MAX_ROWS};

/// Ranges up to this many cells are expanded into the per-cell dependency
/// index; larger ones are kept in a list that is scanned on each change.
const INDEXED_RANGE_CELLS: u64 = 64;

#[derive(Debug, Clone)]
struct Formula {
    expr: Expr,
    /// Everything the formula reads, deduplicated.
    deps: Vec<CellRange>,
    /// The last computed result.
    value: CellValue,
}

#[derive(Debug, Clone)]
enum Content {
    Value(CellValue),
    Formula(Box<Formula>),
}

#[derive(Debug, Clone)]
struct Cell {
    /// Exactly what the user typed, shown when the cell is edited.
    input: String,
    content: Content,
    /// The format implied by the input (`12%`, `2026-11-07`), or for a
    /// formula, by what it refers to when entered. Derived from the input,
    /// so undoing an edit restores it too.
    implicit: Option<NumberFormat>,
}

impl Cell {
    fn value(&self) -> &CellValue {
        match &self.content {
            Content::Value(v) => v,
            Content::Formula(f) => &f.value,
        }
    }

    fn formula(&self) -> Option<&Formula> {
        match &self.content {
            Content::Formula(f) => Some(f),
            Content::Value(_) => None,
        }
    }
}

/// A sparse grid of cells that keeps formula results up to date.
///
/// Empty cells take no memory. Every edit recalculates only the formulas
/// that (transitively) read the changed cells.
#[derive(Debug, Default, Clone)]
pub struct Sheet {
    cells: HashMap<CellRef, Cell>,
    /// Cell → formulas reading it through a reference or a small range.
    dependents: HashMap<CellRef, HashSet<CellRef>>,
    /// Large ranges read by formulas, as `(range, formula cell)`.
    wide: Vec<(CellRange, CellRef)>,
    /// Number formats applied to ranges, later layers on top.
    formats: Vec<(CellRange, NumberFormat)>,
}

impl Sheet {
    pub fn new() -> Self {
        Self::default()
    }

    /// The displayed value: a constant, or a formula's current result.
    pub fn get(&self, at: CellRef) -> Option<&CellValue> {
        self.cells.get(&at).map(Cell::value)
    }

    /// The raw text the user entered in a cell, including any leading `=`.
    pub fn input(&self, at: CellRef) -> Option<&str> {
        self.cells.get(&at).map(|c| c.input.as_str())
    }

    pub fn is_occupied(&self, at: CellRef) -> bool {
        self.cells.contains_key(&at)
    }

    pub fn has_formulas(&self) -> bool {
        self.cells.values().any(|c| c.formula().is_some())
    }

    pub fn is_formula(&self, at: CellRef) -> bool {
        self.cells.get(&at).is_some_and(|c| c.formula().is_some())
    }

    /// Sets a cell from raw user input and recalculates what depends on it.
    ///
    /// Input starting with `=` is a formula; a syntax error leaves the sheet
    /// unchanged. Empty input clears the cell.
    pub fn set_input(&mut self, at: CellRef, input: &str) -> Result<(), FormulaError> {
        let content = Self::content_of(input)?;
        self.write(at, input, content);
        self.recalculate(&[at]);
        Ok(())
    }

    /// Writes many cells at once, recalculating once at the end, and returns
    /// what each cell held before (`""` for empty) so the batch can be undone.
    ///
    /// Unlike [`Sheet::set_input`] this never fails: a formula with a syntax
    /// error is stored as text, which is what pasted data needs.
    pub fn apply(&mut self, edits: &[(CellRef, String)]) -> Vec<(CellRef, String)> {
        let mut previous = Vec::with_capacity(edits.len());
        for (at, input) in edits {
            let old = self.input(*at).unwrap_or_default().to_owned();
            previous.push((*at, old));
            let content = Self::content_of(input)
                .unwrap_or_else(|_| Some((Content::Value(CellValue::Text(input.clone())), None)));
            self.write(*at, input, content);
        }
        let changed: Vec<CellRef> = edits.iter().map(|(at, _)| *at).collect();
        self.recalculate(&changed);
        // Undo must restore in reverse so repeated cells end at their oldest value.
        previous.reverse();
        previous
    }

    /// The block from `A1` to the last occupied row and column, or `None`
    /// for an empty sheet.
    pub fn used_range(&self) -> Option<CellRange> {
        let last_row = self.cells.keys().map(|at| at.row).max()?;
        let last_col = self.cells.keys().map(|at| at.col).max()?;
        Some(CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(last_row, last_col),
        ))
    }

    /// The raw inputs of occupied cells in `range`, in row-major order.
    pub fn inputs_in(&self, range: CellRange) -> Vec<(CellRef, &str)> {
        let mut out: Vec<(CellRef, &str)> = self
            .cells
            .iter()
            .filter(|(at, _)| range.contains(**at))
            .map(|(at, c)| (*at, c.input.as_str()))
            .collect();
        out.sort_unstable_by_key(|(at, _)| *at);
        out
    }

    fn content_of(input: &str) -> Result<Option<(Content, Option<NumberFormat>)>, FormulaError> {
        Ok(match input.strip_prefix('=') {
            Some(src) => {
                let expr = formula::parse(src)?;
                let formula = Formula {
                    deps: expr.references(),
                    expr,
                    value: CellValue::Number(0.),
                };
                Some((Content::Formula(Box::new(formula)), None))
            }
            None => CellValue::parse_input_with_format(input)
                .map(|(value, format)| (Content::Value(value), format)),
        })
    }

    /// Replaces a cell's content and dependency links, without recalculating.
    fn write(
        &mut self,
        at: CellRef,
        input: &str,
        content: Option<(Content, Option<NumberFormat>)>,
    ) {
        self.remove(at);
        if let Some((content, mut implicit)) = content {
            if let Content::Formula(f) = &content {
                self.link(at, &f.deps);
                implicit = self.infer_format(&f.expr);
            }
            let input = input.to_owned();
            self.cells.insert(
                at,
                Cell {
                    input,
                    content,
                    implicit,
                },
            );
        }
    }

    // ---- Number formats --------------------------------------------------

    /// The format a cell displays numbers with; `None` means General.
    ///
    /// A format applied to the cell's range wins; otherwise the format its
    /// input implied.
    pub fn format_at(&self, at: CellRef) -> Option<&NumberFormat> {
        match self.applied_format(at) {
            Some(f) if f.is_general() => None,
            Some(f) => Some(f),
            None => self.cells.get(&at)?.implicit.as_ref(),
        }
    }

    fn applied_format(&self, at: CellRef) -> Option<&NumberFormat> {
        self.formats
            .iter()
            .rev()
            .find(|(range, _)| range.contains(at))
            .map(|(_, f)| f)
    }

    /// What a cell shows: its value, with numbers in the cell's format.
    pub fn display(&self, at: CellRef) -> Option<String> {
        Some(match self.get(at)? {
            CellValue::Number(n) => match self.format_at(at) {
                Some(format) => format.format(*n),
                None => crate::format_general(*n),
            },
            other => other.to_string(),
        })
    }

    /// Applies `format` to every cell in `range`, including empty cells and
    /// cells filled later. Applying General shows plain numbers, even in
    /// cells typed as `12%`.
    pub fn set_format(&mut self, range: CellRange, format: NumberFormat) {
        // Layers this one hides completely are no longer needed.
        self.formats
            .retain(|(r, _)| !(range.contains(r.start) && range.contains(r.end)));
        self.formats.push((range, format));
    }

    /// All applied format layers, for saving or undo.
    pub fn format_layers(&self) -> &[(CellRange, NumberFormat)] {
        &self.formats
    }

    pub fn set_format_layers(&mut self, layers: Vec<(CellRange, NumberFormat)>) {
        self.formats = layers;
    }

    /// The format a new formula takes from what it computes: a date from
    /// `=A1+7` when A1 is a date, a currency from `=SUM(B1:B9)` over currency.
    fn infer_format(&self, expr: &Expr) -> Option<NumberFormat> {
        match expr {
            Expr::Ref(at) => self.format_at(*at).cloned(),
            Expr::Range(r) => self.format_at(r.start).cloned(),
            Expr::Unary(UnaryOp::Neg | UnaryOp::Plus, e) => self.infer_format(e),
            Expr::Binary(op @ (BinaryOp::Add | BinaryOp::Sub), l, r) => {
                let (l, r) = (self.infer_format(l), self.infer_format(r));
                // The difference of two dates is a number of days.
                let both_dates = l
                    .as_ref()
                    .zip(r.as_ref())
                    .is_some_and(|(l, r)| l.is_date() && r.is_date());
                if *op == BinaryOp::Sub && both_dates {
                    None
                } else {
                    l.or(r)
                }
            }
            Expr::Call(name, args) => match name.as_str() {
                "SUM" | "MIN" | "MAX" | "AVERAGE" => self.infer_format(args.first()?),
                "DATE" | "TODAY" => Some(NumberFormat::new("yyyy-mm-dd")),
                "NOW" => Some(NumberFormat::new("yyyy-mm-dd h:mm")),
                _ => None,
            },
            _ => None,
        }
    }

    /// Clears every cell in `range`.
    pub fn clear_range(&mut self, range: CellRange) {
        let cleared: Vec<CellRef> = self
            .cells
            .keys()
            .filter(|at| range.contains(**at))
            .copied()
            .collect();
        for at in &cleared {
            self.remove(*at);
        }
        self.recalculate(&cleared);
    }

    /// Occupied cells inside `range`, in no particular order.
    pub fn values_in(&self, range: CellRange) -> impl Iterator<Item = (CellRef, &CellValue)> {
        self.cells
            .iter()
            .filter(move |(at, _)| range.contains(**at))
            .map(|(at, c)| (*at, c.value()))
    }

    /// Where a data-edge jump (Ctrl/Cmd + arrow) from `from` lands.
    ///
    /// Inside a run of filled cells it stops at the last filled cell of the run;
    /// otherwise it stops at the next filled cell, or the sheet edge if none.
    pub fn jump(&self, from: CellRef, dir: Direction) -> CellRef {
        let Some(next) = from.step(dir) else {
            return from;
        };
        if self.is_occupied(from) && self.is_occupied(next) {
            let mut at = next;
            while let Some(n) = at.step(dir).filter(|n| self.is_occupied(*n)) {
                at = n;
            }
            return at;
        }

        // Nearest occupied cell beyond `from` on the same line, without
        // walking up to a million empty cells.
        let ahead = |at: &CellRef| match dir {
            Direction::Up => at.col == from.col && at.row < from.row,
            Direction::Down => at.col == from.col && at.row > from.row,
            Direction::Left => at.row == from.row && at.col < from.col,
            Direction::Right => at.row == from.row && at.col > from.col,
        };
        let distance = |at: &CellRef| from.row.abs_diff(at.row) + from.col.abs_diff(at.col);
        self.cells
            .keys()
            .filter(|at| ahead(at))
            .min_by_key(|at| distance(at))
            .copied()
            .unwrap_or_else(|| {
                let (dr, dc) = dir.delta();
                let far = i64::from(MAX_ROWS.max(MAX_COLS));
                from.offset(dr * far, dc * far)
            })
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    // ---- Dependency graph ------------------------------------------------

    /// Removes a cell and its formula's dependency links, without recalculating.
    fn remove(&mut self, at: CellRef) {
        if let Some(cell) = self.cells.remove(&at)
            && let Content::Formula(f) = cell.content
        {
            self.unlink(at, &f.deps);
        }
    }

    fn link(&mut self, formula: CellRef, deps: &[CellRange]) {
        for range in deps {
            if area(range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(range) {
                    self.dependents.entry(at).or_default().insert(formula);
                }
            } else {
                self.wide.push((*range, formula));
            }
        }
    }

    fn unlink(&mut self, formula: CellRef, deps: &[CellRange]) {
        for range in deps {
            if area(range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(range) {
                    if let Some(set) = self.dependents.get_mut(&at) {
                        set.remove(&formula);
                        if set.is_empty() {
                            self.dependents.remove(&at);
                        }
                    }
                }
            } else if let Some(i) = self.wide.iter().position(|e| *e == (*range, formula)) {
                self.wide.swap_remove(i);
            }
        }
    }

    /// Formula cells that read `at` directly.
    fn dependents_of(&self, at: CellRef) -> Vec<CellRef> {
        let mut out: Vec<CellRef> = self
            .dependents
            .get(&at)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        out.extend(
            self.wide
                .iter()
                .filter(|(range, _)| range.contains(at))
                .map(|(_, f)| *f),
        );
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Re-evaluates every formula downstream of `changed`, in dependency order.
    ///
    /// Formulas that cannot be ordered because they sit on, or downstream of,
    /// a reference cycle get `#CIRC!`.
    fn recalculate(&mut self, changed: &[CellRef]) {
        // Walk the dependents, recording edges and how many affected cells each
        // formula waits on.
        let mut edges: HashMap<CellRef, Vec<CellRef>> = HashMap::new();
        let mut waiting: HashMap<CellRef, usize> = HashMap::new();
        let mut seen: HashSet<CellRef> = changed.iter().copied().collect();
        let mut queue: VecDeque<CellRef> = seen.iter().copied().collect();
        while let Some(cell) = queue.pop_front() {
            let deps = self.dependents_of(cell);
            for &f in &deps {
                *waiting.entry(f).or_default() += 1;
                if seen.insert(f) {
                    queue.push_back(f);
                }
            }
            edges.insert(cell, deps);
        }

        // Kahn's algorithm: evaluate each formula once all its inputs are done.
        let mut ready: Vec<CellRef> = seen
            .iter()
            .filter(|c| !waiting.contains_key(c))
            .copied()
            .collect();
        while let Some(cell) = ready.pop() {
            if let Some(f) = self.cells.get(&cell).and_then(Cell::formula) {
                let value = formula::evaluate(&f.expr, self);
                self.set_result(cell, value);
            }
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
            self.set_result(cell, CellValue::Error(CellError::Circular));
        }
    }

    fn set_result(&mut self, at: CellRef, value: CellValue) {
        if let Some(Cell {
            content: Content::Formula(f),
            ..
        }) = self.cells.get_mut(&at)
        {
            f.value = value;
        }
    }
}

impl CellSource for Sheet {
    fn value(&self, at: CellRef) -> Option<&CellValue> {
        self.get(at)
    }

    fn for_each_in(&self, range: CellRange, f: &mut dyn FnMut(&CellValue)) {
        // Probe each coordinate for small ranges; filter stored cells for big ones.
        if area(&range) <= self.cells.len() as u64 {
            for at in cells_of(&range) {
                if let Some(cell) = self.cells.get(&at) {
                    f(cell.value());
                }
            }
        } else {
            let mut hits: Vec<(&CellRef, &Cell)> = self
                .cells
                .iter()
                .filter(|(at, _)| range.contains(**at))
                .collect();
            hits.sort_unstable_by_key(|(at, _)| **at);
            hits.into_iter().for_each(|(_, cell)| f(cell.value()));
        }
    }
}

fn area(range: &CellRange) -> u64 {
    u64::from(range.rows()) * u64::from(range.cols())
}

/// Every coordinate of `range`, row by row.
fn cells_of(range: &CellRange) -> impl Iterator<Item = CellRef> {
    let r = *range;
    (r.start.row..=r.end.row)
        .flat_map(move |row| (r.start.col..=r.end.col).map(move |col| CellRef::new(row, col)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn sheet(inputs: &[(&str, &str)]) -> Sheet {
        let mut sheet = Sheet::new();
        for (cell, input) in inputs {
            sheet.set_input(at(cell), input).unwrap();
        }
        sheet
    }

    fn show(sheet: &Sheet, cell: &str) -> String {
        sheet
            .get(at(cell))
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    #[test]
    fn set_and_clear() {
        let mut sheet = Sheet::new();
        let a1 = at("A1");
        sheet.set_input(a1, "3.5").unwrap();
        assert_eq!(sheet.get(a1), Some(&CellValue::Number(3.5)));
        assert_eq!(sheet.input(a1), Some("3.5"));
        sheet.set_input(a1, "").unwrap();
        assert!(sheet.is_empty());
    }

    #[test]
    fn keeps_raw_input() {
        let sheet = sheet(&[("A1", "3.50"), ("B1", "=A1*2")]);
        assert_eq!(sheet.input(at("A1")), Some("3.50"));
        assert_eq!(sheet.input(at("B1")), Some("=A1*2"));
        assert!(sheet.is_formula(at("B1")));
        assert_eq!(show(&sheet, "B1"), "7");
    }

    #[test]
    fn syntax_error_leaves_cell_untouched() {
        let mut sheet = sheet(&[("A1", "5")]);
        let err = sheet.set_input(at("A1"), "=1+").unwrap_err();
        assert_eq!(err.message, "Formula is incomplete");
        assert_eq!(show(&sheet, "A1"), "5");
    }

    #[test]
    fn apply_batches_and_returns_previous_inputs() {
        let mut sheet = sheet(&[("A1", "1"), ("B1", "=A1+A2")]);
        let edits = vec![
            (at("A1"), "5".to_owned()),
            (at("A2"), "=1+".to_owned()), // invalid formula: kept as text
            (at("A1"), "7".to_owned()),
        ];
        let previous = sheet.apply(&edits);
        assert_eq!(show(&sheet, "A2"), "=1+");
        assert_eq!(show(&sheet, "B1"), "#VALUE!");
        // Undoing restores the original values, even for repeated cells.
        sheet.apply(&previous);
        assert_eq!(sheet.input(at("A1")), Some("1"));
        assert_eq!(sheet.input(at("A2")), None);
        assert_eq!(show(&sheet, "B1"), "1");
        assert_eq!(
            sheet.inputs_in(CellRange::new(at("A1"), at("B9"))),
            [(at("A1"), "1"), (at("B1"), "=A1+A2")]
        );
    }

    #[test]
    fn used_range_spans_from_a1() {
        assert_eq!(Sheet::new().used_range(), None);
        let sheet = sheet(&[("C2", "x"), ("B5", "y")]);
        assert_eq!(sheet.used_range().unwrap().to_string(), "A1:C5");
    }

    #[test]
    fn typed_and_applied_formats() {
        let mut sheet = sheet(&[
            ("A1", "2026-11-07"),
            ("A2", "=A1+7"),
            ("A3", "=A2-A1"),
            ("B1", "12.5%"),
            ("B2", "0.5"),
            ("C1", "$1,200"),
            ("C2", "=SUM(C1:C1)*2"),
            ("C3", "=SUM(C1:C1)"),
        ]);
        let shown = |s: &Sheet, c: &str| s.display(at(c)).unwrap_or_default();
        assert_eq!(shown(&sheet, "A1"), "2026-11-07");
        assert_eq!(shown(&sheet, "A2"), "2026-11-14");
        assert_eq!(shown(&sheet, "A3"), "7");
        assert_eq!(shown(&sheet, "B1"), "12.50%");
        assert_eq!(
            shown(&sheet, "C2"),
            "2400",
            "only + - and aggregates inherit"
        );
        assert_eq!(shown(&sheet, "C3"), "$1,200");

        // Applied formats cover empty cells and beat typed ones, and later
        // layers win; General removes the typed format.
        let column_b = CellRange::new(at("B1"), at("B1048576"));
        sheet.set_format(column_b, NumberFormat::new("0.0"));
        assert_eq!(shown(&sheet, "B2"), "0.5");
        assert_eq!(shown(&sheet, "B1"), "0.1");
        sheet.set_format(CellRange::single(at("B1")), NumberFormat::general());
        assert_eq!(shown(&sheet, "B1"), "0.125");
        sheet.set_input(at("B9"), "2").unwrap();
        assert_eq!(shown(&sheet, "B9"), "2.0");
        // A layer covering an older one replaces it.
        sheet.set_format(column_b, NumberFormat::new("0%"));
        assert_eq!(sheet.format_layers().len(), 1);
    }

    #[test]
    fn recalculates_dependents_in_order() {
        // Diamond: D1 reads B1 and C1, which both read A1.
        let mut sheet = sheet(&[
            ("D1", "=B1+C1"),
            ("B1", "=A1*10"),
            ("C1", "=A1+1"),
            ("A1", "1"),
        ]);
        assert_eq!(show(&sheet, "D1"), "12");
        sheet.set_input(at("A1"), "2").unwrap();
        assert_eq!(show(&sheet, "D1"), "23");
        // Rewriting a formula relinks its dependencies.
        sheet.set_input(at("B1"), "=C1").unwrap();
        sheet.set_input(at("A1"), "0").unwrap();
        assert_eq!(show(&sheet, "D1"), "2");
    }

    #[test]
    fn ranges_track_changes_inside_them() {
        let mut sheet = sheet(&[
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "=SUM(A1:A3)"),
            ("B2", "=SUM(A1:A100000)"),
        ]);
        assert_eq!(
            (show(&sheet, "B1"), show(&sheet, "B2")),
            ("3".into(), "3".into())
        );
        sheet.set_input(at("A3"), "4").unwrap();
        sheet.set_input(at("A99999"), "10").unwrap();
        assert_eq!(
            (show(&sheet, "B1"), show(&sheet, "B2")),
            ("7".into(), "17".into())
        );
        sheet.clear_range(CellRange::new(at("A1"), at("A2")));
        assert_eq!(
            (show(&sheet, "B1"), show(&sheet, "B2")),
            ("4".into(), "14".into())
        );
        // Removing the wide formula stops tracking its range.
        sheet.set_input(at("B2"), "").unwrap();
        assert!(sheet.wide.is_empty());
    }

    #[test]
    fn cycles_become_errors_and_recover() {
        let mut sheet = sheet(&[("A1", "=B1+1"), ("B1", "=A1+1"), ("C1", "=A1")]);
        for cell in ["A1", "B1", "C1"] {
            assert_eq!(show(&sheet, cell), "#CIRC!", "{cell}");
        }
        // Breaking the cycle recalculates everything that was stuck on it.
        sheet.set_input(at("B1"), "5").unwrap();
        assert_eq!(show(&sheet, "A1"), "6");
        assert_eq!(show(&sheet, "C1"), "6");

        sheet.set_input(at("D1"), "=D1").unwrap();
        assert_eq!(show(&sheet, "D1"), "#CIRC!");
    }

    #[test]
    fn long_chains_do_not_overflow_the_stack() {
        let mut sheet = sheet(&[("A1", "1")]);
        for row in 2..=20_000 {
            let cell = CellRef::new(row - 1, 0);
            sheet.set_input(cell, &format!("=A{}+1", row - 1)).unwrap();
        }
        assert_eq!(show(&sheet, "A20000"), "20000");
        sheet.set_input(at("A1"), "101").unwrap();
        assert_eq!(show(&sheet, "A20000"), "20100");
    }

    #[test]
    fn clear_range_only_touches_range() {
        let mut sheet = sheet(&[("A1", "x"), ("B2", "x"), ("C3", "x")]);
        let range = CellRange::new(at("A1"), at("B2"));
        assert_eq!(sheet.values_in(range).count(), 2);
        sheet.clear_range(range);
        assert_eq!(sheet.len(), 1);
        assert!(sheet.is_occupied(at("C3")));
    }

    #[test]
    fn for_each_in_is_row_major_for_any_range_size() {
        let sheet = sheet(&[("B2", "d"), ("A2", "c"), ("B1", "b"), ("A1", "a")]);
        for range in [
            CellRange::new(at("A1"), at("B2")),
            CellRange::new(at("A1"), at("Z1000")),
        ] {
            let mut seen = String::new();
            sheet.for_each_in(range, &mut |v| seen += &v.to_string());
            assert_eq!(seen, "abcd");
        }
    }

    #[test]
    fn data_edge_jumps() {
        // Column A: rows 1-3 filled, gap, row 7 filled.
        let sheet = sheet(&[("A1", "x"), ("A2", "x"), ("A3", "x"), ("A7", "x")]);
        // Inside a run: go to its end.
        assert_eq!(sheet.jump(at("A1"), Direction::Down), at("A3"));
        // At the end of a run: go to the next filled cell.
        assert_eq!(sheet.jump(at("A3"), Direction::Down), at("A7"));
        // Nothing beyond: go to the sheet edge.
        assert_eq!(
            sheet.jump(at("A7"), Direction::Down),
            CellRef::new(MAX_ROWS - 1, 0)
        );
        assert_eq!(sheet.jump(at("A7"), Direction::Up), at("A3"));
        assert_eq!(sheet.jump(at("A1"), Direction::Up), at("A1"));
        // Empty cell on an empty row: go to the right edge.
        assert_eq!(
            sheet.jump(at("C5"), Direction::Right),
            CellRef::new(4, MAX_COLS - 1)
        );
        assert_eq!(sheet.jump(at("C2"), Direction::Left), at("A2"));
    }
}
