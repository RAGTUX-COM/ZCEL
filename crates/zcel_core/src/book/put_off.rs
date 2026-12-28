//! What a calculation that was stopped (see [`crate::CalcRun`]) leaves.
//!
//! The formulas it worked out have their new values. Those it had not come
//! to, and what reads them, show what they did before, or what their file
//! has for them, and wait, as formulas do while calculation is manual: they
//! are `Calc.pending`, for F9 to calculate. A formula cut short is among
//! them, as nothing it gave is used. A data table or a circle is worked out
//! whole or not at all.
//!
//! They are also `Calc.left`, what somebody is to go on with
//! ([`Book::go_on_calculating`]). Going on calculates those alone, so that
//! however often a calculation is stopped and gone on with, the end is that
//! of one nobody stopped. The window does so with a copy of the book on
//! another thread, and puts what that found into its own
//! ([`Book::take_results`]).

use super::{Addr, Book, Cell};

impl Book {
    /// Ends a calculation with `cells` not worked out. The `first` time
    /// round, those written since the last one get the value they had.
    pub(super) fn put_off(&mut self, cells: impl IntoIterator<Item = Addr>, first: bool) {
        let earlier = first && !self.earlier.is_empty();
        for cell in cells {
            if earlier && self.has_earlier(cell) && self.is_calculated(cell) {
                let (value, spill) = self.value_before(cell);
                let shown = self.place(cell, value, spill);
                self.set_result(cell, shown);
            }
            self.calc.pending.insert(cell);
            self.calc.left.insert(cell);
        }
        // Cells arrays have come to show in or left are changes too, whose
        // readers wait with the rest.
        for cell in self.calc.spills.take_moved() {
            self.calc.pending.insert(cell);
            self.calc.left.insert(cell);
        }
        self.calc.left_asked |= self.calc.tables_now;
    }

    /// Whether `cell` holds a formula that waits to be calculated.
    pub(super) fn is_put_off(&self, cell: Addr) -> bool {
        self.calc.is_pending(cell) && self.cell(cell).and_then(Cell::formula).is_some()
    }

    /// Whether a calculation was stopped that [`Book::go_on_calculating`]
    /// goes on with. Until then some formulas show earlier values.
    pub fn has_calculation_left(&self) -> bool {
        let Some(one) = self.calc.left.first() else {
            return false;
        };
        // Whatever calculates one takes it off those that wait alone.
        self.calc.is_pending(*one) || self.calc.left.iter().any(|c| self.calc.is_pending(*c))
    }

    /// Works out what calculations that were stopped left.
    pub fn go_on_calculating(&mut self) {
        let left = std::mem::take(&mut self.calc.left).into_iter();
        let left: Vec<Addr> = left.filter(|c| self.calc.pending.remove(c)).collect();
        let asked = std::mem::take(&mut self.calc.left_asked);
        if left.is_empty() {
            return;
        }
        if self.settings.automatic || asked {
            self.recalculate_left(&left, asked);
        } else {
            // An entry made while calculation is manual: what reads it
            // waits.
            self.recalculate(&left);
        }
    }

    /// Has what was left wait until somebody asks for it (F9), or
    /// [`Book::take_up_calculation`].
    pub fn leave_calculation(&mut self) {
        self.calc.left.clear();
        self.calc.left_asked = false;
    }

    /// With automatic calculation, goes on after all with what waits since
    /// [`Book::leave_calculation`], as with the next change to the book.
    pub fn take_up_calculation(&mut self) {
        if !self.settings.automatic {
            return;
        }
        // Unless it was, and that is still being gone on with.
        let asked = |c: &Addr| self.calc.left_asked && self.calc.left.contains(c);
        let waits_for_request = |c: &Addr| {
            self.settings.tables_on_request && self.is_data_table_anchor(*c) && !asked(c)
        };
        let waiting = self.calc.pending.iter().copied();
        self.calc.left = waiting.filter(|c| !waits_for_request(c)).collect();
    }

    /// Whether the cells are those of `was`, a copy made before, untouched
    /// since. Quick, as copies share what neither changed.
    fn has_cells_of(&self, was: &Self) -> bool {
        self.sheets.len() == was.sheets.len()
            && self.sheets.iter().zip(&was.sheets).all(|(now, was)| {
                now.id == was.id && now.grid.cells.is_shared_with(&was.grid.cells)
            })
    }

    /// Takes over what calculating changed in `calculated`, a copy of this
    /// book as it `was`, and nothing else, as the look of the cells may
    /// have changed since; `false`, and nothing, when the cells did. What
    /// was here is in `calculated` then.
    pub fn take_results(&mut self, was: &Self, calculated: &mut Self) -> bool {
        if !self.has_cells_of(was) || self.sheets.len() != calculated.sheets.len() {
            return false;
        }
        for (to, from) in self.sheets.iter_mut().zip(&mut calculated.sheets) {
            std::mem::swap(&mut to.grid.cells, &mut from.grid.cells);
        }
        std::mem::swap(&mut self.dependents, &mut calculated.dependents);
        std::mem::swap(&mut self.runs, &mut calculated.runs);
        std::mem::swap(&mut self.calc, &mut calculated.calc);
        std::mem::swap(&mut self.lookups, &mut calculated.lookups);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::calc::tests::FORCED;
    use crate::calc_run::CalcRun;
    use crate::formula::METER_SLICE;
    use crate::{
        Axis, Book, CalcSettings, CellInput, CellRange, CellRef, CellValue, LineEdit, SheetId,
        SortKey, StoredValue,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Small numbers that differ from seed to seed.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 20) as u32 % sides
        }
    }

    const ROWS: u32 = 24;
    const COLS: u32 = 8;

    fn cell(dice: &mut Dice) -> String {
        CellRef::new(dice.roll(ROWS), dice.roll(COLS)).to_string()
    }

    fn input(dice: &mut Dice) -> String {
        let (a, b, c) = (cell(dice), cell(dice), cell(dice));
        let n = dice.roll(9) + 1;
        match dice.roll(16) {
            0..=3 => n.to_string(),
            4 => format!("={a}+{b}*2"),
            5 => format!("=SUM({a}:{b})"),
            6 => format!("=IF({a}>3,{b},{c})"),
            7 => format!("=SUM(SEQUENCE({n}00))*0+{a}"),
            8 => format!("=SEQUENCE({n})+{a}"),
            9 => format!("=SUM(INDIRECT(\"{a}:{b}\"))"),
            10 => format!("=OFFSET({a},1,1)+{b}"),
            11 => format!("=IFERROR(MATCH({n},{a}:{b},0),{c})"),
            12 => format!("=COUNTIF({a}:{b},\">{n}\")"),
            13 => format!("=IFERROR(SUM({a}#),{b})"),
            14 => format!("=twice({a})"),
            _ => format!("=REDUCE({a},SEQUENCE({n}),LAMBDA(x,y,x+y))"),
        }
    }

    fn book(dice: &mut Dice) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.define_name("twice", None, "=LAMBDA(x,x*2)").unwrap();
        let count = 20 + dice.roll(80);
        let edits: Vec<_> = (0..count)
            .map(|_| {
                let at = CellRef::new(dice.roll(ROWS), dice.roll(COLS));
                (s, at, input(dice))
            })
            .collect();
        book.apply(&edits);
        (book, s)
    }

    /// Everything the cells show, and which are circular.
    fn all(book: &Book, s: SheetId) -> Vec<String> {
        let mut out = Vec::new();
        for row in 0..ROWS + 12 {
            for col in 0..COLS + 8 {
                let at = CellRef::new(row, col);
                if let Some(text) = book.display(s, at) {
                    out.push(format!("{at}={text}"));
                }
            }
        }
        out.push(format!("{:?}", book.circular_references()));
        out.push(format!("{}", book.unfinished_formulas()));
        out
    }

    /// A book of the same cells, all written at once.
    fn afresh(book: &Book, s: SheetId) -> Book {
        let mut fresh = Book::new();
        fresh.define_name("twice", None, "=LAMBDA(x,x*2)").unwrap();
        let everything = book.used_range(s).unwrap();
        let inputs = book.inputs_in(s, everything).into_iter();
        let edits: Vec<_> = inputs.map(|(at, i)| (s, at, i.into_owned())).collect();
        fresh.apply(&edits);
        fresh
    }

    /// Does `work` to a copy of `book`, stopped the `asks`th time it asks;
    /// `None` when it came to its end before.
    fn stopped(book: &Book, asks: u64, work: impl FnOnce(&mut Book)) -> Option<Book> {
        let mut book = book.clone();
        let run = CalcRun::asked(asks);
        run.watch(|| work(&mut book));
        book.has_calculation_left().then_some(book)
    }

    #[test]
    fn a_calculation_stopped_anywhere_and_gone_on_with_ends_as_any_other() {
        METER_SLICE.set(Some(50));
        let seeds = std::env::var("ZCEL_STOP_SEEDS").ok();
        let seeds = seeds.and_then(|n| n.parse().ok()).unwrap_or(8u64);
        let (mut stops, mut passed_over) = (0, 0);
        for seed in 1..=seeds {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            // Half of them on several threads, whatever the size.
            FORCED.set((seed % 2 == 0).then_some((3, 2, 1)));
            let (book, s) = book(&mut dice);
            let edits: Vec<_> = (0..1 + dice.roll(4))
                .map(|_| {
                    let at = CellRef::new(dice.roll(ROWS), dice.roll(COLS));
                    (s, at, input(&mut dice))
                })
                .collect();
            let line = LineEdit::insert(Axis::Rows, dice.roll(ROWS), 1);
            let kind = dice.roll(4);
            let work = |book: &mut Book| match kind {
                0 => book.calculate_all(),
                1 => drop(book.edit_lines(s, line)),
                _ => drop(book.apply(&edits)),
            };
            let mut whole = book.clone();
            work(&mut whole);
            let want = all(&whole, s);
            // Arrays on circles of their own making are where they were
            // first, or not at all: what they show depends on the edits
            // made before, stopped or not.
            if all(&afresh(&whole, s), s) != want {
                passed_over += 1;
                continue;
            }
            for asks in (1..).map(|n| n * n / 3 + 1) {
                let Some(half) = stopped(&book, asks, work) else {
                    break;
                };
                stops += 1;
                let told = format!("seed {seed}, work {kind}, asked {asks} times");
                assert!(half.has_pending_calculation(), "{told}");
                // F9 ends it.
                let mut now = half.clone();
                now.calculate_now();
                assert_eq!(all(&now, s), want, "F9: {told}");
                assert!(!now.has_pending_calculation(), "{told}");
                // So does going on, stopped now and then again.
                let mut on = half.clone();
                for n in 1u64.. {
                    if !on.has_calculation_left() {
                        break;
                    }
                    CalcRun::asked(1 + n * n / 4).watch(|| on.go_on_calculating());
                }
                assert_eq!(all(&on, s), want, "going on: {told}");
                assert!(!on.has_pending_calculation(), "{told}");
                // On a copy, taken over.
                let (was, mut copy, mut here) = (half.clone(), half.clone(), half.clone());
                copy.go_on_calculating();
                assert!(here.take_results(&was, &mut copy), "{told}");
                assert_eq!(all(&here, s), want, "taken over: {told}");
                // Lines inserted in between move what waits along.
                let mut moved = half.clone();
                moved.edit_lines(s, line).unwrap();
                moved.go_on_calculating();
                let mut plain = whole.clone();
                plain.edit_lines(s, line).unwrap();
                assert_eq!(all(&moved, s), all(&plain, s), "moved: {told}");
                // An edit in between is made of what there is, and the end
                // is as if nothing had been stopped.
                let extra = [(s, at("B3"), "=SUM(A1:A9)+4".to_owned())];
                let mut later = half;
                let undo = later.apply(&extra);
                later.go_on_calculating();
                let mut plain = whole.clone();
                plain.apply(&extra);
                assert_eq!(all(&later, s), all(&plain, s), "edited: {told}");
                later.apply_inputs(&undo);
                assert_eq!(all(&later, s), want, "undone: {told}");
            }
        }
        assert!(stops > 5 * seeds, "{stops}");
        assert!(passed_over * 4 < seeds, "{passed_over}");
        METER_SLICE.set(None);
        FORCED.set(None);
    }

    /// Circles gone round are not gone round again by going on.
    #[test]
    fn iterations_are_as_many_as_without_a_stop() {
        METER_SLICE.set(Some(50));
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_calc_settings(CalcSettings {
            iterative: true,
            max_iterations: 10,
            max_change: 0.,
            ..CalcSettings::default()
        });
        let cells = [
            ("A1", "=A1+1"),
            ("A2", "=SUM(SEQUENCE(500))*0+A1+B1"),
            ("A3", "=A3+A2"),
            ("A4", "=C4+1"),
            ("C4", "=A4+A2"),
        ];
        let edits = cells.map(|(cell, input)| (s, at(cell), input.to_owned()));
        book.apply(&edits);
        let edit = [(s, at("B1"), "7".to_owned())];
        let mut whole = book.clone();
        whole.apply(&edit);
        let mut stops = 0;
        for asks in 1.. {
            let Some(mut half) = stopped(&book, asks, |b| drop(b.apply(&edit))) else {
                break;
            };
            stops += 1;
            for n in 1..200 {
                CalcRun::asked(n).watch(|| half.go_on_calculating());
            }
            half.go_on_calculating();
            assert_eq!(all(&half, s), all(&whole, s), "asked {asks} times");
        }
        assert!(stops > 20, "{stops}");
        METER_SLICE.set(None);
    }

    /// The format an entered formula gives its cell is chosen when it is
    /// entered, worked out or not, and never from what the cell showed
    /// before; going on, or a stop later, leaves it what it is.
    #[test]
    fn a_formula_put_off_gives_a_format_that_stays() {
        METER_SLICE.set(Some(50));
        let mut book = Book::new();
        let s = book.first_sheet();
        book.apply(&[
            (s, at("A1"), "50%".to_owned()),
            (s, at("A2"), "$5.00".to_owned()),
            // An error and decimals, for the formulas below to replace.
            (s, at("B1"), "=0.123456".to_owned()),
            (s, at("B2"), "=1/0".to_owned()),
        ]);
        let slow = "SUM(SEQUENCE(500))*0";
        let entered = [
            ("B1", format!("=A1+{slow}+0.005"), "0%"),
            (
                "B2",
                format!("=A2*({slow}+2)"),
                "$#,##0.00_);[Red]($#,##0.00)",
            ),
        ];
        let code = |book: &Book, cell: &str| {
            let format = book.format_at(s, at(cell));
            format
                .map_or("General", crate::NumberFormat::code)
                .to_owned()
        };
        let edits = entered.clone().map(|(cell, input, _)| (s, at(cell), input));
        let cells = entered.clone().map(|(cell, ..)| (s, at(cell)));
        let mut half = stopped(&book, 1, |b| {
            b.apply(&edits);
            b.imply_formats(&cells);
        })
        .unwrap();
        assert!(half.is_put_off(super::Addr {
            sheet: s,
            at: at("B1")
        }));
        for (cell, _, format) in &entered {
            assert_eq!(code(&half, cell), *format, "{cell} put off");
        }
        half.go_on_calculating();
        assert_eq!(half.get(s, at("B1")), Some(&CellValue::Number(0.505)));
        for (cell, _, format) in &entered {
            assert_eq!(code(&half, cell), *format, "{cell} worked out");
        }
        let change = [(s, at("A1"), "7".to_owned())];
        let mut later = stopped(&half, 1, |b| drop(b.apply(&change))).unwrap();
        later.go_on_calculating();
        assert_eq!(code(&later, "B1"), "0%");
        METER_SLICE.set(None);
    }

    #[test]
    fn a_data_table_is_worked_out_whole_or_not_at_all() {
        METER_SLICE.set(Some(50));
        let mut book = Book::new();
        let s = book.first_sheet();
        let cells = [
            ("A1", "1"),
            ("A2", "1"),
            ("D4", "=SUM(SEQUENCE(300))*0+A1*A2"),
            ("C5", "2"),
            ("C6", "3"),
            ("C7", "4"),
            ("E1", "=SUM(D5:D7)"),
        ];
        book.apply(&cells.map(|(cell, input)| (s, at(cell), input.to_owned())));
        let table = CellRange::new(at("C4"), at("D7"));
        book.make_data_table(s, table, None, Some(at("A1")))
            .unwrap();
        let results = |book: &Book| ["D5", "D6", "D7"].map(|c| book.display(s, at(c)).unwrap());
        assert_eq!(results(&book), ["2", "3", "4"]);
        for asks in 1.. {
            let edit = [(s, at("A2"), "10".to_owned())];
            let Some(mut half) = stopped(&book, asks, |b| drop(b.apply(&edit))) else {
                assert!(asks > 10);
                break;
            };
            let shown = results(&half);
            assert!(shown == ["2", "3", "4"] || shown == ["20", "30", "40"]);
            half.go_on_calculating();
            assert_eq!(results(&half), ["20", "30", "40"]);
            assert_eq!(half.display(s, at("E1")).as_deref(), Some("90"));
            assert!(!half.has_pending_calculation());
        }
        METER_SLICE.set(None);
    }

    /// As with one that would cost too much (see `unfinished.rs`).
    #[test]
    fn what_a_file_has_stands_in_for_what_was_stopped() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let typed = |cell: &str, input: &str| (s, at(cell), CellInput::from(input));
        let edits = [
            typed("A1", "5"),
            typed("A2", "=A1*2"),
            typed("C1", "=SEQUENCE(2)"),
            typed("D1", "=A2"),
        ];
        let stored = |cell: &str, n: f64, block| StoredValue {
            sheet: s,
            at: at(cell),
            value: CellValue::Number(n),
            block,
        };
        let values = vec![
            stored("A2", 70., None),
            stored("C1", 8., Some((2, 1))),
            stored("C2", 9., None),
        ];
        let run = CalcRun::new();
        run.stop();
        run.watch(|| book.apply_stored(&edits, values));
        let show = |book: &Book| {
            let cells = ["A1", "A2", "C1", "C2", "D1"];
            cells.map(|c| book.display(s, at(c)).unwrap()).join(" ")
        };
        assert_eq!(show(&book), "5 70 8 9 #NUM!");
        // Left until it is asked for, or something is changed.
        book.leave_calculation();
        assert!(!book.has_calculation_left() && book.has_pending_calculation());
        book.set_input(s, at("F1"), "1").unwrap();
        assert_eq!(show(&book), "5 70 8 9 #NUM!");
        book.take_up_calculation();
        assert!(book.has_calculation_left());
        book.go_on_calculating();
        assert_eq!(show(&book), "5 10 1 2 10");
        assert!(!book.has_pending_calculation());
    }

    /// Commands that go through another way than an edit, on a book that a
    /// stopped calculation left behind.
    #[test]
    fn whatever_is_done_meanwhile_the_end_has_every_value() {
        type Work = fn(&mut Book, SheetId, SheetId);
        let works: [(&str, Work); 12] = [
            ("a sheet taken out and put back", |b, _, two| {
                let taken = b.take_sheet(two).unwrap();
                b.restore_sheet(taken);
            }),
            ("the sheet others read taken out", |b, one, _| {
                b.remove_sheet(one).unwrap();
            }),
            ("a sheet copied", |b, one, _| {
                b.duplicate_sheet(one).unwrap();
            }),
            ("a name changed", |b, _, _| {
                b.define_name("twice", None, "=LAMBDA(x,x*3)").unwrap();
            }),
            ("a sheet renamed", |b, one, _| {
                b.rename_sheet(one, "Other").unwrap();
            }),
            ("rows deleted", |b, one, _| {
                b.edit_lines(one, LineEdit::delete(Axis::Rows, 3, 2))
                    .unwrap();
            }),
            ("columns deleted and put back", |b, one, _| {
                let undo = b.edit_lines(one, LineEdit::delete(Axis::Cols, 1, 2));
                b.undo_lines(undo.unwrap());
            }),
            ("a sort", |b, one, _| {
                let _ = b.sort(
                    one,
                    CellRange::new(at("A1"), at("C24")),
                    &[SortKey::ascending(0)],
                );
            }),
            ("a sort undone", |b, one, _| {
                let range = CellRange::new(at("A1"), at("C24"));
                if let Ok(undo) = b.sort(one, range, &[SortKey::descending(1)]) {
                    b.undo_sort(undo);
                }
            }),
            ("calculation made manual and back", |b, one, _| {
                let was = b.calc_settings();
                b.set_calc_settings(CalcSettings {
                    automatic: false,
                    ..was
                });
                b.set_input(one, at("B2"), "=A1+4").unwrap();
                b.set_calc_settings(was);
            }),
            ("cells cleared", |b, one, _| {
                b.clear_range(one, CellRange::new(at("B2"), at("D9")));
            }),
            ("a sheet calculated", |b, _, two| b.calculate_sheet(two)),
        ];
        let show = |book: &Book| -> Vec<String> {
            let sheets = book.sheet_ids().into_iter();
            sheets.flat_map(|s| all(book, s)).collect()
        };
        let finish = |book: &mut Book| {
            book.take_up_calculation();
            while book.has_calculation_left() {
                book.go_on_calculating();
            }
        };
        METER_SLICE.set(Some(50));
        let (mut tried, mut passed_over) = (0, 0);
        for seed in 1..=6u64 {
            let mut dice = Dice(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
            let (mut book, one) = book(&mut dice);
            let two = book.add_sheet(None, None).unwrap();
            let far: Vec<_> = (0..20)
                .map(|row| {
                    let text = match row % 3 {
                        0 => format!("=Sheet1!{}+1", cell(&mut dice)),
                        1 => "=SUM(Sheet1!A:C)".to_owned(),
                        _ => format!("=SUM(SEQUENCE(90))*0+A{row}"),
                    };
                    (two, CellRef::new(row, 0), text)
                })
                .collect();
            book.apply(&far);
            let edits: Vec<_> = (0..3)
                .map(|_| {
                    let at = CellRef::new(dice.roll(ROWS), dice.roll(COLS));
                    (one, at, input(&mut dice))
                })
                .collect();
            for (told, work) in &works {
                let mut whole = book.clone();
                whole.apply(&edits);
                work(&mut whole, one, two);
                let shown = show(&whole);
                whole.calculate_all();
                // What arrays on circles of their own show is a matter of
                // the way there, stopped or not.
                if show(&whole) != shown {
                    passed_over += 1;
                    continue;
                }
                for asks in (1..).map(|n| n * n * 2 + 1) {
                    let Some(half) = stopped(&book, asks, |b| drop(b.apply(&edits))) else {
                        break;
                    };
                    for ended in [false, true] {
                        let mut half = half.clone();
                        if ended {
                            half.leave_calculation();
                        }
                        work(&mut half, one, two);
                        finish(&mut half);
                        let shown = show(&half);
                        assert!(!half.has_pending_calculation(), "{told}, seed {seed}");
                        half.calculate_all();
                        assert_eq!(shown, show(&half), "{told}, seed {seed}, asked {asks}");
                        tried += 1;
                    }
                }
            }
        }
        METER_SLICE.set(None);
        assert!(tried > 300, "{tried}");
        assert!(passed_over < 24, "{passed_over}");
    }

    /// With manual calculation what reads an entry waits for F9, however
    /// long the entry takes.
    #[test]
    fn a_long_entry_under_manual_calculation_is_calculated_alone() {
        METER_SLICE.set(Some(50));
        let mut book = Book::new();
        let s = book.first_sheet();
        let cells = [("A1", "1"), ("A2", "=A1+1"), ("A3", "=A2+1")];
        book.apply(&cells.map(|(cell, input)| (s, at(cell), input.to_owned())));
        book.set_calc_settings(CalcSettings {
            automatic: false,
            ..CalcSettings::default()
        });
        let edit = [(s, at("A1"), "=SUM(SEQUENCE(500))".to_owned())];
        let mut half = stopped(&book, 3, |b| drop(b.apply(&edit))).unwrap();
        half.go_on_calculating();
        let show = |book: &Book| ["A1", "A2", "A3"].map(|c| book.display(s, at(c)).unwrap());
        assert_eq!(show(&half), ["125250", "2", "3"]);
        assert!(half.has_pending_calculation() && !half.has_calculation_left());
        // F9 is for all of them, stopped or not.
        let mut half = stopped(&half, 3, Book::calculate_now).unwrap();
        half.go_on_calculating();
        assert_eq!(show(&half), ["125250", "125251", "125252"]);
        assert!(!half.has_pending_calculation());
        METER_SLICE.set(None);
    }

    /// Data tables left out of automatic calculation, which F9 is for.
    #[test]
    fn a_change_meanwhile_leaves_f9_its_data_tables() {
        METER_SLICE.set(Some(50));
        let mut book = Book::new();
        let s = book.first_sheet();
        let cells = [
            ("A1", "1"),
            ("D4", "=SUM(SEQUENCE(300))*0+A1*B1"),
            ("C5", "2"),
        ];
        book.apply(&cells.map(|(cell, input)| (s, at(cell), input.to_owned())));
        book.set_calc_settings(CalcSettings {
            tables_on_request: true,
            ..CalcSettings::default()
        });
        let table = CellRange::new(at("C4"), at("D5"));
        book.make_data_table(s, table, None, Some(at("A1")))
            .unwrap();
        book.set_input(s, at("B1"), "3").unwrap();
        let mut half = stopped(&book, 4, Book::calculate_now).unwrap();
        half.set_input(s, at("F1"), "1").unwrap();
        half.take_up_calculation();
        half.go_on_calculating();
        assert_eq!(half.display(s, at("D5")).as_deref(), Some("6"));
        assert!(!half.has_pending_calculation());
        METER_SLICE.set(None);
    }

    /// A rule for entries, say, that is asked after the moment a
    /// calculation may take has passed.
    #[test]
    fn a_formula_worked_out_by_itself_is_not_stopped() {
        METER_SLICE.set(Some(50));
        let book = Book::new();
        let s = book.first_sheet();
        let run = CalcRun::new();
        run.stop();
        let rule = crate::formula::parse_with("SUM(SEQUENCE(500))", &|_| None).unwrap();
        let value = run.watch(|| crate::formula::evaluate(&rule, &book, s));
        assert_eq!(value, CellValue::Number(125_250.));
        METER_SLICE.set(None);
    }

    #[test]
    fn results_are_not_taken_over_once_a_cell_changed() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "=1+1").unwrap();
        let was = book.clone();
        let mut copy = book.clone();
        book.set_input(s, at("A2"), "5").unwrap();
        assert!(!book.take_results(&was, &mut copy));
        assert_eq!(book.display(s, at("A2")).as_deref(), Some("5"));
    }
}
