//! Formulas a calculation did not finish, as they wanted more than it may
//! cost (see [`super::budget`]). Such a formula goes on showing what it
//! showed before, or what its file has for it, and is listed until a
//! calculation finishes it, which one that is asked for (F9) mostly does,
//! having far more to spend. An error in its place would be a false value,
//! that the next save would write over the right one. Excel does the same
//! with formulas it has not come to when Esc ends a calculation.

use super::deps::FastMap;
use super::{Addr, Book, Cell, CellInput};
use crate::formula::{Evaluation, Spilled};
use crate::{CellError, CellRef, CellValue, LinesMap, SheetId};

/// The value a file has for a formula, or for a cell its array spills to.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredValue {
    pub sheet: SheetId,
    pub at: CellRef,
    pub value: CellValue,
    /// For a formula whose array fills more than its cell, the rows and
    /// columns it fills.
    pub block: Option<(u32, u32)>,
}

/// The most values an array has, as `formula` makes them.
const MOST_VALUES: u64 = 1 << 22;

/// What formulas written since the last calculation showed before.
#[derive(Debug, Clone, Default)]
pub(super) struct Earlier {
    /// Formulas written, which show no value of their own yet.
    written: Vec<Addr>,
    given: Vec<StoredValue>,
    /// The arrays of formulas that move, where they come to be.
    arrays: Vec<(Addr, Spilled)>,
    /// Where each cell is in `given`, if there, once one is looked for.
    places: Option<FastMap<Addr, Option<usize>>>,
}

impl Earlier {
    pub fn wrote(&mut self, formula: Addr) {
        self.written.push(formula);
        self.places = None;
    }

    pub fn give(&mut self, value: StoredValue) {
        self.given.push(value);
        self.places = None;
    }

    pub fn is_empty(&self) -> bool {
        self.written.is_empty() && self.given.is_empty() && self.arrays.is_empty()
    }

    /// `None` for a formula that has been worked out before.
    fn find(&mut self, cell: Addr) -> Option<Option<usize>> {
        let (written, given) = (&self.written, &self.given);
        let places = self.places.get_or_insert_with(|| {
            let mut places: FastMap<_, _> = written.iter().map(|&a| (a, None)).collect();
            let given = given.iter().enumerate();
            places.extend(given.map(|(i, v)| {
                let (sheet, at) = (v.sheet, v.at);
                (Addr { sheet, at }, Some(i))
            }));
            places
        });
        places.get(&cell).copied()
    }

    /// The value given for `cell`, with those of its array.
    fn value(&mut self, cell: Addr) -> Option<(CellValue, Option<Spilled>)> {
        let first = self.find(cell)??;
        let first = self.given[first].clone();
        let some = |(rows, cols): &(u32, u32)| u64::from(*rows) * u64::from(*cols) <= MOST_VALUES;
        let spill = first.block.filter(some).map(|(rows, cols)| {
            let mut values = Vec::with_capacity(rows as usize * cols as usize);
            for row in 0..rows {
                for col in 0..cols {
                    let at = CellRef::new(cell.at.row + row, cell.at.col + col);
                    let sheet = cell.sheet;
                    let found = self.find(Addr { sheet, at }).flatten();
                    let found = found.map(|i| self.given[i].value.clone());
                    values.push(found.unwrap_or_else(|| CellValue::Text(String::new())));
                }
            }
            Spilled { rows, cols, values }
        });
        Some((first.value, spill))
    }
}

impl Book {
    /// How many formulas and data tables the last calculations did not
    /// finish. They show what they did before, or `#NUM!` when there is
    /// nothing before, and are calculated by [`Book::calculate_now`].
    pub fn unfinished_formulas(&self) -> usize {
        self.calc.unfinished.len()
    }

    /// Whether the formula in `at`, or the data table that starts there,
    /// is among [`Book::unfinished_formulas`].
    pub fn is_unfinished(&self, sheet: SheetId, at: CellRef) -> bool {
        self.calc.unfinished.contains(&Addr { sheet, at })
    }

    /// [`Book::apply_inputs`] of what a file holds, `stored` being the
    /// values it has for its formulas, which those that calculating them
    /// does not finish show.
    pub fn apply_stored(
        &mut self,
        edits: &[(SheetId, CellRef, CellInput)],
        stored: Vec<StoredValue>,
    ) {
        self.earlier.given.extend(stored);
        self.earlier.places = None;
        self.apply_inputs(edits);
    }

    /// Records what evaluating `cell` found (see `Calc::record`). One that
    /// was not finished gets the value it had.
    pub(super) fn record(&mut self, cell: Addr, result: &mut Evaluation) -> bool {
        if result.unfinished {
            (result.value, result.spill) = self.value_before(cell);
        }
        if !result.unfinished && self.settings.automatic {
            // It may be one that a stopped calculation left.
            self.calc.pending.remove(&cell);
        }
        self.calc.record(cell, result)
    }

    /// Whether `cell` shows no value of its own yet, or not its array.
    pub(super) fn has_earlier(&mut self, cell: Addr) -> bool {
        self.earlier.find(cell).is_some() || self.earlier.arrays.iter().any(|(at, _)| *at == cell)
    }

    pub(super) fn value_before(&mut self, cell: Addr) -> (CellValue, Option<Spilled>) {
        let (value, spill) = match self.earlier.value(cell) {
            Some(given) => given,
            None if self.earlier.find(cell).is_some() => {
                return (CellValue::Error(CellError::Num), None);
            }
            None => self.shows(cell),
        };
        let mut arrays = self.earlier.arrays.iter();
        let moved = arrays.find(|(at, _)| *at == cell).map(|(_, array)| array);
        (value, spill.or_else(|| moved.cloned()))
    }

    /// Notes the arrays that inserting or deleting lines of `sheet` takes
    /// off it until they are worked out again: those that move as `moves`
    /// says, and those of the formulas in `rewritten`, which stay.
    pub(super) fn keep_arrays(
        &mut self,
        sheet: SheetId,
        rewritten: &[Addr],
        moves: &impl LinesMap,
    ) {
        let mut arrays = Vec::new();
        for from in self.calc.spills.anchors_on(sheet) {
            if let Some(at) = moves.cell(from)
                && let Some(array) = self.calc.spills.array(Addr { sheet, at: from })
            {
                arrays.push((Addr { sheet, at }, array));
            }
        }
        for &cell in rewritten.iter().filter(|cell| cell.sheet != sheet) {
            arrays.extend(self.calc.spills.array(cell).map(|array| (cell, array)));
        }
        self.earlier.arrays.extend(arrays);
    }

    /// What `cell` shows now, with its array.
    fn shows(&self, cell: Addr) -> (CellValue, Option<Spilled>) {
        let value = self.cell(cell).map(Cell::value).cloned();
        let value = value.unwrap_or(CellValue::Number(0.));
        (value, self.calc.spills.array(cell))
    }

    /// What the cells of a circle show before going round it.
    pub(super) fn circle_before(&self, cells: &[Addr]) -> Vec<(Addr, CellValue, Option<Spilled>)> {
        let shown = cells.iter().map(|&cell| {
            let (value, spill) = self.shows(cell);
            (cell, value, spill)
        });
        shown.collect()
    }

    /// Gives up going round a circle: a part of the rounds is no result.
    /// Its cells are as they were `before`, or as their file has them. An
    /// error among those would never leave the circle again.
    pub(super) fn leave_circle(&mut self, before: Vec<(Addr, CellValue, Option<Spilled>)>) {
        for (cell, mut value, mut spill) in before {
            if let Some((given, array)) = self.earlier.value(cell)
                && !matches!(given, CellValue::Error(_))
            {
                (value, spill) = (given, array);
            }
            let shown = self.place(cell, value, spill);
            self.set_result(cell, shown);
            self.calc.unfinished.insert(cell);
        }
    }

    /// Lists every formula downstream of `cells` as not finished.
    pub(super) fn leave_unfinished(&mut self, cells: &[Addr]) {
        let mut seen: super::deps::FastSet<Addr> = cells.iter().copied().collect();
        self.see_the_rest(&mut seen, cells.iter().copied().collect());
        let formulas = seen.into_iter().filter(|c| self.is_calculated(*c));
        let formulas: Vec<Addr> = formulas.collect();
        self.calc.unfinished.extend(formulas);
    }

    /// Whether `cell` holds a formula or stands for a data table.
    pub(super) fn is_calculated(&self, cell: Addr) -> bool {
        self.cell(cell).and_then(Cell::formula).is_some() || self.is_data_table_anchor(cell)
    }
}

#[cfg(test)]
mod tests {
    use super::super::budget::tests::STEPS;
    use super::StoredValue;
    use crate::{
        Axis, Book, CalcSettings, CellInput, CellRange, CellRef, CellValue, LineEdit, SheetId,
    };

    /// As deep as Excel 365 goes with it, and what goes round is an error
    /// that is Excel's too, not a formula left out (over COM, 2026-12-27).
    #[test]
    fn a_lambda_may_call_itself_thousands_deep() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let deep = "=LAMBDA(n,IF(n=0,0,1+deep(n-1)))";
        book.define_name("deep", None, deep).unwrap();
        for (n, shown) in [(4000, "4000"), (6000, "#NUM!")] {
            let formula = format!("=deep({n})");
            book.set_input(s, at("A1"), &formula).unwrap();
            assert_eq!(book.display(s, at("A1")).as_deref(), Some(shown));
            assert!(!book.is_unfinished(s, at("A1")));
        }
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn show(book: &Book, s: SheetId, cells: &str) -> String {
        let shown = cells
            .split(' ')
            .map(|c| book.display(s, at(c)).unwrap_or("_".into()));
        shown.collect::<Vec<_>>().join(" ")
    }

    fn with(cells: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        let edits: Vec<_> = (cells.iter())
            .map(|(cell, input)| (s, at(cell), (*input).to_owned()))
            .collect();
        book.apply(&edits);
        (book, s)
    }

    /// More than a calculation that comes by itself may take here, and
    /// less than one asked for.
    const SLOW: &str = "=SUM(SEQUENCE(1000000))*0+A1";
    const LITTLE: Option<u64> = Some(1 << 24);

    #[test]
    fn a_formula_not_finished_shows_what_it_did_until_f9() {
        let (mut book, s) = with(&[("A1", "1"), ("A2", SLOW), ("A3", "=A2*10")]);
        assert_eq!(show(&book, s, "A2 A3"), "1 10");
        STEPS.set(LITTLE);
        book.set_input(s, at("A1"), "2").unwrap();
        assert_eq!(show(&book, s, "A2 A3"), "1 10");
        assert!(book.is_unfinished(s, at("A2")));
        assert_eq!(book.unfinished_formulas(), 1);
        assert!(book.has_pending_calculation());
        // It goes where its cell goes, and back.
        let undo = book
            .edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(show(&book, s, "A3 A4"), "1 10");
        assert!(book.is_unfinished(s, at("A3")));
        assert_eq!(book.unfinished_formulas(), 1);
        book.undo_lines(undo);
        assert_eq!(show(&book, s, "A2 A3"), "1 10");
        // Written over and put back.
        let undo = book.apply(&[(s, at("A2"), "7".to_owned())]);
        assert_eq!(show(&book, s, "A2 A3"), "7 70");
        assert_eq!(book.unfinished_formulas(), 0);
        book.apply_inputs(&undo);
        assert_eq!(show(&book, s, "A2 A3"), "1 10");
        assert_eq!(book.unfinished_formulas(), 1);
        book.calculate_now();
        assert_eq!(show(&book, s, "A2 A3"), "2 20");
        assert_eq!(book.unfinished_formulas(), 0);
        assert!(!book.has_pending_calculation());
        // A new one has nothing to show.
        book.set_input(s, at("B1"), SLOW).unwrap();
        assert_eq!(show(&book, s, "B1"), "#NUM!");
        assert_eq!(book.unfinished_formulas(), 1);
        book.calculate_sheet(s);
        assert_eq!(show(&book, s, "B1"), "2");
        STEPS.set(None);
    }

    #[test]
    fn an_array_not_finished_stays() {
        let slow = "=SEQUENCE(3)*A1+0*SUM(SEQUENCE(1000000))";
        let (mut book, s) = with(&[("A1", "1"), ("B1", slow), ("C1", "=SUM(B1#)")]);
        STEPS.set(LITTLE);
        book.set_input(s, at("A1"), "2").unwrap();
        assert_eq!(show(&book, s, "B1 B2 B3 C1"), "1 2 3 6");
        let line = LineEdit::insert(Axis::Rows, 0, 1);
        let undo = book.edit_lines(s, line).unwrap();
        assert_eq!(show(&book, s, "B1 B2 B3 B4 C2"), "_ 1 2 3 6");
        book.undo_lines(undo);
        assert_eq!(show(&book, s, "B1 B2 B3 B4 C1"), "1 2 3 _ 6");
        assert_eq!(book.unfinished_formulas(), 1);
        book.calculate_now();
        assert_eq!(show(&book, s, "B1 B2 B3 C1"), "2 4 6 12");
        STEPS.set(None);
    }

    #[test]
    fn what_a_file_has_stands_in_for_what_is_not_finished() {
        STEPS.set(LITTLE);
        let mut book = Book::new();
        let s = book.first_sheet();
        let typed = |cell: &str, input: &str| (s, at(cell), CellInput::from(input));
        let edits = [
            typed("A1", "5"),
            typed("A2", SLOW),
            typed("A3", "=A2+1"),
            typed("C1", "=SEQUENCE(2)+0*SUM(SEQUENCE(1000000))"),
        ];
        let stored = |cell: &str, n: f64, block| StoredValue {
            sheet: s,
            at: at(cell),
            value: CellValue::Number(n),
            block,
        };
        let values = vec![
            stored("A2", 5., None),
            // Out of date, as it can be seen to be.
            stored("A3", 70., None),
            stored("C1", 1., Some((2, 1))),
            stored("C2", 2., None),
        ];
        book.apply_stored(&edits, values);
        assert_eq!(show(&book, s, "A2 A3 C1 C2"), "5 6 1 2");
        assert_eq!(book.unfinished_formulas(), 2);
        STEPS.set(None);
    }

    /// A part of the rounds is not what so many of them give.
    #[test]
    fn a_circle_not_finished_is_as_before() {
        let settings = CalcSettings {
            iterative: true,
            max_iterations: 30_000,
            max_change: 0.,
            ..Default::default()
        };
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_calc_settings(settings);
        STEPS.set(LITTLE);
        let circle = [("A1", "=A2+1"), ("A2", "=A1+B1")];
        let edits = circle.map(|(cell, input)| (s, at(cell), input.to_owned()));
        book.apply(&edits);
        assert_eq!(show(&book, s, "A1 A2"), "0 0");
        assert_eq!(book.unfinished_formulas(), 2);
        book.calculate_now();
        assert_eq!(show(&book, s, "A1 A2"), "30000 30000");
        assert_eq!(book.unfinished_formulas(), 0);
        STEPS.set(None);
    }

    #[test]
    fn a_data_table_not_finished_keeps_its_results() {
        let (mut book, s) = with(&[
            ("A1", "1"),
            ("A2", "1"),
            ("D4", "=SUM(SEQUENCE(A2*100000))*0+A1*A2"),
            ("C5", "2"),
            ("C6", "3"),
            ("E1", "=SUM(D5:D6)"),
        ]);
        let table = CellRange::new(at("C4"), at("D6"));
        book.make_data_table(s, table, None, Some(at("A1")))
            .unwrap();
        assert_eq!(show(&book, s, "D5 D6 E1"), "2 3 5");
        STEPS.set(Some(1 << 20));
        book.set_input(s, at("A2"), "2").unwrap();
        assert_eq!(show(&book, s, "D5 D6 E1"), "2 3 5");
        assert!(book.is_unfinished(s, at("D5")));
        book.calculate_now();
        assert_eq!(show(&book, s, "D4 D5 D6 E1"), "2 4 6 10");
        assert_eq!(book.unfinished_formulas(), 0);
        STEPS.set(None);
    }

    /// The room may end between any two reads. What was made of no cells
    /// is not kept for the formulas after.
    #[test]
    fn indexes_made_as_the_room_ends_are_not_kept() {
        let mut filled = Book::new();
        let s = filled.first_sheet();
        let rows = 0..2000u32;
        let numbers = rows.flat_map(|r| [0, 1].map(|c| (s, CellRef::new(r, c), r.to_string())));
        filled.apply(&numbers.collect::<Vec<_>>());
        // Whether a search after some work of size `n` is finished, and
        // what the next formula that searches there finds.
        let after = |n: u32| {
            let mut book = filled.clone();
            // An index is made at the second search of a column.
            for (cell, column) in [("D1", "A1:A2000"), ("D2", "B1:B2000")] {
                let search = format!("=MATCH(5,{column},0)");
                book.set_input(s, at(cell), &search).unwrap();
            }
            STEPS.set(Some(1 << 10));
            let slow = format!("=SUM(SEQUENCE({n}))+COUNTIFS(A1:A2000,5,B1:B2000,5)");
            book.set_input(s, at("C1"), &slow).unwrap();
            STEPS.set(None);
            let search = "=MATCH(1500,B1:B2000,0)";
            book.set_input(s, at("C2"), search).unwrap();
            (book.is_unfinished(s, at("C1")), show(&book, s, "C2"))
        };
        let (mut done, mut not) = (1, 1 << 20);
        assert!(!after(done).0 && after(not).0);
        while not - done > 1 {
            let n = (done + not) / 2;
            *(if after(n).0 { &mut not } else { &mut done }) = n;
        }
        // The more work, the earlier in the search the room ends.
        for n in (not..not + 20_000).step_by(100) {
            assert_eq!(after(n), (true, "1501".to_owned()), "{n}");
        }
    }

    /// A name met too deep to be worked out is not that error where the
    /// formula uses it less deep.
    #[test]
    fn a_name_met_too_deep_is_not_kept() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let down = "=LAMBDA(n,IF(n=0,IFERROR(one,0),down(n-1)))";
        book.define_name("one", None, "=LAMBDA(x,x)(1)").unwrap();
        book.define_name("down", None, down).unwrap();
        book.set_input(s, at("A1"), "=down(4999)*10+one").unwrap();
        assert_eq!(show(&book, s, "A1"), "1");
        book.set_input(s, at("A1"), "=down(4000)*10+one").unwrap();
        assert_eq!(show(&book, s, "A1"), "11");
    }
}
