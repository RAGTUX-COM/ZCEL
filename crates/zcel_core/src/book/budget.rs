//! What a whole calculation may cost. A formula has its own room
//! ([`formula::within`]), but a file may hold many of them, go round a
//! circle of them, or have a data table work them out again for each of
//! its results; so all that one calculation evaluates also comes out of
//! one budget.
//!
//! When it is used up, a formula still has a [`FLOOR`] to itself, more for
//! a book with more in it, so that however many ordinary formulas a book
//! has none of them goes without; but one that wants more is left as it
//! was and listed as not finished (see `unfinished.rs`), and nothing is
//! worked out over and over any longer.
//!
//! A calculation that comes by itself, with opening a file or an edit,
//! ends in some minutes at the worst, for not every one can be stopped (see
//! `put_off.rs`). One that is asked for (F9) may take hours, so that a book
//! Excel works at for ten minutes is far from the end.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::formula::{Evaluation, Room, Spent};
use crate::{CellError, CellValue};

/// Steps for one calculation, each some nanoseconds.
const WHOLE: u64 = 1 << 36;
/// Steps for one that somebody asked for.
const WHOLE_ASKED: u64 = 1 << 41;

/// The steps every formula may take whatever the others took, and more
/// for each cell of the book.
const FLOOR: u64 = 1 << 18;
const FLOOR_PER_CELL: u64 = 16;

/// Steps for starting to evaluate a formula and keeping its result.
const EVALUATION: u64 = 256;

/// Bytes of text the formulas of one calculation may give, together. A
/// cell holds 32,767 characters and a few letters ask for them (`REPT`).
const MOST_TEXT: u64 = 1 << 30;

fn whole(asked: bool) -> u64 {
    #[cfg(test)]
    if let Some(steps) = tests::STEPS.get() {
        return if asked { steps << 6 } else { steps };
    }
    if asked { WHOLE_ASKED } else { WHOLE }
}

fn most_text() -> u64 {
    #[cfg(test)]
    if let Some(bytes) = tests::TEXT.get() {
        return bytes;
    }
    MOST_TEXT
}

/// The budget of the calculation that is running, if one is. A copy of the
/// book made while it runs, as data tables are worked out in, draws on the
/// same one.
#[derive(Debug, Clone, Default)]
pub(super) struct Budget {
    left: Option<Arc<Left>>,
    floor: u64,
    /// The book is a copy a data table is worked out in.
    part: bool,
}

#[derive(Debug)]
struct Left {
    steps: AtomicU64,
    text: AtomicU64,
}

/// The bytes of text that `result` holds.
pub(super) fn text_in(result: &Evaluation) -> u64 {
    let spilled = result.spill.iter().flat_map(|s| &s.values);
    spilled.chain([&result.value]).map(text_of).sum()
}

fn text_of(value: &CellValue) -> u64 {
    match value {
        CellValue::Text(text) => text.len() as u64,
        _ => 0,
    }
}

impl Budget {
    /// Starts a calculation of a book of `cells` cells, which somebody may
    /// have `asked` for; `false` when it is part of one that is running.
    pub fn open(&mut self, cells: usize, asked: bool) -> bool {
        if self.left.is_some() {
            return false;
        }
        self.left = Some(Arc::new(Left {
            steps: AtomicU64::new(whole(asked)),
            text: AtomicU64::new(most_text()),
        }));
        self.floor = FLOOR + FLOOR_PER_CELL * cells as u64;
        true
    }

    pub fn close(&mut self) {
        self.left = None;
    }

    /// Makes this that of a copy for data tables: how many formulas it
    /// works out is not shown to anybody.
    pub fn be_part(&mut self) {
        self.part = true;
    }

    pub fn is_part(&self) -> bool {
        self.part
    }

    pub fn left(&self) -> u64 {
        match &self.left {
            Some(left) => left.steps.load(Ordering::Relaxed),
            None => WHOLE,
        }
    }

    /// What the next formula may take: a quarter of what is left.
    pub fn room(&self) -> Room {
        Room {
            steps: (self.left() / 4).max(self.floor),
            bytes: Room::BYTES,
        }
    }

    pub fn charge(&self, steps: u64) {
        if let Some(left) = &self.left {
            let now = left.steps.load(Ordering::Relaxed);
            let now = now.saturating_sub(steps);
            left.steps.store(now, Ordering::Relaxed);
        }
    }

    /// Counts a formula that was evaluated and gave `result`, in place of
    /// the value `before`; with more text than there is room for it is not
    /// finished.
    pub fn evaluated(&self, spent: Spent, result: &mut Evaluation, before: Option<&CellValue>) {
        self.charge(EVALUATION + spent.steps);
        let Some(left) = &self.left else { return };
        let room = left.text.load(Ordering::Relaxed) + before.map_or(0, text_of);
        let room = match room.checked_sub(text_in(result)) {
            Some(room) => room,
            None => {
                result.value = CellValue::Error(CellError::Num);
                result.spill = None;
                result.unfinished = true;
                room
            }
        };
        left.text.store(room.min(most_text()), Ordering::Relaxed);
    }

    /// Whether there is nothing left but for formulas not yet evaluated.
    pub fn is_spent(&self) -> bool {
        self.left() == 0
    }
}

#[cfg(test)]
pub(super) mod tests {
    use crate::{Book, CalcSettings, CellRange, CellRef, SheetId};

    thread_local! {
        /// The steps of a calculation, in place of the usual ones, for the
        /// calculations this test thread starts.
        pub(in crate::book) static STEPS: std::cell::Cell<Option<u64>> =
            const { std::cell::Cell::new(None) };
    }

    thread_local! {
        /// The bytes of text of a calculation, likewise.
        pub(in crate::book) static TEXT: std::cell::Cell<Option<u64>> =
            const { std::cell::Cell::new(None) };
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn show(book: &Book, s: SheetId, cell: &str) -> String {
        book.display(s, at(cell)).unwrap_or_default()
    }

    const ENDLESS: &str = "LAMBDA(n,IF(n=0,1,twice(n-1)+twice(n-1)))";

    #[test]
    fn a_formula_that_takes_too_much_is_an_error_and_the_others_are_not() {
        STEPS.set(Some(1 << 24));
        let mut book = Book::new();
        let s = book.first_sheet();
        book.define_name("twice", None, ENDLESS).unwrap();
        let mut edits = vec![(s, at("A1"), "=twice(100)".to_owned())];
        // Nothing made of the error takes its place.
        edits.push((s, at("A2"), "=IFERROR(twice(100),7)".to_owned()));
        edits.push((s, at("A3"), "=twice(5)".to_owned()));
        for row in 10..3000 {
            edits.push((s, CellRef::new(row, 0), "=twice(100)".to_owned()));
            edits.push((s, CellRef::new(row, 1), format!("=SUM(SEQUENCE({row}))")));
        }
        book.apply(&edits);
        for cell in ["A1", "A2", "A100", "A3000"] {
            assert_eq!(show(&book, s, cell), "#NUM!", "{cell}");
        }
        assert_eq!(show(&book, s, "A3"), "32");
        assert_eq!(show(&book, s, "B11"), "55");
        assert_eq!(show(&book, s, "B3000"), "4498500");
        STEPS.set(None);
    }

    #[test]
    fn text_past_what_there_is_room_for_is_an_error() {
        TEXT.set(Some(5000));
        let mut book = Book::new();
        let s = book.first_sheet();
        for cell in ["A1", "A2", "A3"] {
            book.set_input(s, at(cell), "=REPT(\"a\",2000)").unwrap();
        }
        let shown = |book: &Book| {
            let cells = ["A1", "A2", "A3"].map(|cell| show(book, s, cell));
            cells.iter().filter(|text| text.len() == 2000).count()
        };
        // Each was a calculation of its own; together there is too much.
        assert_eq!(shown(&book), 3);
        let mut book = Book::new();
        let edits = ["A1", "A2", "A3"].map(|c| (s, at(c), "=REPT(\"a\",2000)".to_owned()));
        book.apply(&edits);
        assert_eq!(shown(&book), 2);
        // What takes the place of as much is no more than there was.
        book.set_input(s, at("A3"), "").unwrap();
        book.calculate_all();
        assert_eq!(shown(&book), 2);
        TEXT.set(None);
    }

    #[test]
    fn going_round_and_round_ends() {
        STEPS.set(Some(1 << 24));
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_calc_settings(CalcSettings {
            iterative: true,
            max_iterations: u32::MAX,
            max_change: 0.,
            ..Default::default()
        });
        let edits: Vec<_> = (0..500)
            .map(|r| {
                let before = if r == 0 { 500 } else { r };
                (s, CellRef::new(r, 0), format!("=A{before}+1"))
            })
            .collect();
        // It was not to end, so it is as it was.
        book.apply(&edits);
        assert_eq!(show(&book, s, "A1"), "0");
        assert_eq!(book.unfinished_formulas(), 500);
        STEPS.set(None);
        // As many times as Excel goes at most.
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_calc_settings(CalcSettings {
            iterative: true,
            max_iterations: u32::MAX,
            max_change: 0.,
            ..Default::default()
        });
        book.set_input(s, at("A1"), "=A1+1").unwrap();
        assert_eq!(show(&book, s, "A1"), "32767");
    }

    #[test]
    fn a_data_table_that_takes_too_much_ends_in_errors() {
        STEPS.set(Some(1 << 24));
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "1").unwrap();
        book.set_input(s, at("D4"), "=SUM(SEQUENCE(A1))").unwrap();
        for i in 1..=1500 {
            let value = (i * 10).to_string();
            book.set_input(s, CellRef::new(3 + i, 2), &value).unwrap();
        }
        let table = CellRange::new(at("C4"), CellRef::new(1503, 3));
        book.make_data_table(s, table, None, Some(at("A1")))
            .unwrap();
        assert_eq!(show(&book, s, "D5"), "55");
        // One that shows nothing yet is an error, and is known not to be
        // its result.
        assert_eq!(show(&book, s, "D1504"), "#NUM!");
        assert!(book.is_unfinished(s, at("D5")));
        STEPS.set(None);
    }
}
