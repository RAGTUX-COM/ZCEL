//! Lookups and criteria with indexes kept between evaluations: the same
//! answers as searching cell by cell, however the cells change.

use std::borrow::Cow;

use super::super::{CellSource, Expr, evaluate_cell};
use crate::formula::{StructuredRef, parse};
use crate::style::HAlign;
use crate::{
    Axis, Book, CellError, CellRange, CellRef, CellValue, DateSystem, LineEdit, SheetId, SortKey,
};

/// A book seen without its lookup cache, so every range is searched cell
/// by cell.
struct Uncached<'a>(&'a Book);

impl CellSource for Uncached<'_> {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.0.value(sheet, at)
    }
    fn for_each_cell(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    ) {
        self.0.for_each_cell(sheet, range, f);
    }
    fn name(&self, sheet: SheetId, name: &str, origin: Option<CellRef>) -> Option<Cow<'_, Expr>> {
        CellSource::name(self.0, sheet, name, origin)
    }
    fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        CellSource::sheet_by_name(self.0, name)
    }
    fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        CellSource::is_formula(self.0, sheet, at)
    }
    fn formula_text(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        CellSource::formula_text(self.0, sheet, at)
    }
    fn sheet_index(&self, sheet: SheetId) -> Option<u32> {
        CellSource::sheet_index(self.0, sheet)
    }
    fn sheet_count(&self) -> u32 {
        CellSource::sheet_count(self.0)
    }
    fn number_format_code(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        CellSource::number_format_code(self.0, sheet, at)
    }
    fn h_align(&self, sheet: SheetId, at: CellRef) -> HAlign {
        CellSource::h_align(self.0, sheet, at)
    }
    fn is_unlocked(&self, sheet: SheetId, at: CellRef) -> bool {
        CellSource::is_unlocked(self.0, sheet, at)
    }
    fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        CellSource::col_width(self.0, sheet, col)
    }
    fn sheet_name(&self, sheet: SheetId) -> Option<String> {
        CellSource::sheet_name(self.0, sheet)
    }
    fn calc_automatic(&self) -> bool {
        CellSource::calc_automatic(self.0)
    }
    fn external_sheet(&self, book: &str, sheet: &str) -> Option<&crate::ExternalSheet> {
        CellSource::external_sheet(self.0, book, sheet)
    }
    fn external_name(&self, book: &str, name: &str) -> Option<crate::ExternalTarget> {
        CellSource::external_name(self.0, book, name)
    }
    fn table_range(
        &self,
        sref: &StructuredRef,
        sheet: SheetId,
        origin: Option<CellRef>,
    ) -> Result<(SheetId, CellRange), CellError> {
        CellSource::table_range(self.0, sref, sheet, origin)
    }
    fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        CellSource::is_row_hidden(self.0, sheet, row)
    }
    fn spill_range(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        CellSource::spill_range(self.0, sheet, at)
    }
    fn date_system(&self) -> DateSystem {
        CellSource::date_system(self.0)
    }
    fn sheets_between(&self, first: SheetId, last: SheetId) -> Vec<SheetId> {
        CellSource::sheets_between(self.0, first, last)
    }
}

/// A small fixed-seed generator, so failures repeat.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Inputs for key cells: numbers (some equal only to 15 digits), text in
/// mixed case and scripts, text that reads as numbers or holds wildcard
/// characters, booleans, errors, empty text, and blanks.
const KEYS: &[&str] = &[
    "1",
    "2",
    "3",
    "0.3",
    "=0.1+0.2",
    "-0",
    "0",
    "1E+20",
    "100000000000000000001",
    "=1/3",
    "0.333333333333333",
    "5",
    "apple",
    "APPLE",
    "Apple",
    "apple pie",
    "banana",
    "Banana",
    "k1",
    "K1",
    "k10",
    "ΣΑ",
    "σα",
    "ΟΔΟΣ",
    "οδος",
    "straße",
    "a*",
    "a?c",
    "abc",
    "~",
    "'5",
    "'$1,000",
    "'0.3",
    "TRUE",
    "FALSE",
    "#N/A",
    "#DIV/0!",
    "=\"\"",
    "",
    "",
    "",
];

/// Values to look for and criteria to test with, the keys among them.
const NEEDLES: &[&str] = &[
    "a*", "?pple", "*e", "~*", "a~?c", "b*a", ">2", "<=k1", "<>apple", "=", "<>", ">=0.3", "=5",
    "=apple", "<b", "1000", "k1*", "K1?", "ΣΑ*", "οδο?", "straß*", "ap*e", "<>5", "<>a*", "<>*e",
    ">=FALSE", "<TRUE", ">k1", "<>TRUE", "<=0.3", "<-0", ">1E+20", "<ΣΑ", ">=Apple", "<>ΣΑ", "=a*",
    "a",
];

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// The formulas checked, for a needle in `E{row}` and keys in `A1:A{n}`,
/// sums in `B`, a second criteria column in `C`, a row of keys in row
/// `h` from column `K`.
fn formulas(row: u32, n: u32, h: u32) -> Vec<String> {
    let e = format!("E{row}");
    let a = format!("A$1:A${n}");
    let b = format!("B$1:B${n}");
    let c = format!("C$1:C${n}");
    let top = criteria_row(row);
    let d = format!("$DQ${}:$DR${}", top + 1, top + 3);
    [
        format!("VLOOKUP({e},A$1:B${n},2,FALSE)"),
        format!("VLOOKUP({e},A:B,2,FALSE)"),
        format!("VLOOKUP({e},A$1:B${n},2,TRUE)"),
        format!("HLOOKUP({e},$K${h}:$DF${},2,FALSE)", h + 1),
        format!("MATCH({e},{a},0)"),
        format!("MATCH({e},A:A,0)"),
        format!("MATCH({e},{a},1)"),
        format!("MATCH({e},{a},-1)"),
        format!("INDEX({b},MATCH({e},{a},0))"),
        format!("XMATCH({e},{a})"),
        format!("XMATCH({e},{a},0,-1)"),
        format!("XMATCH({e},{a},2)"),
        format!("XMATCH({e},{a},2,-1)"),
        format!("XMATCH({e},{a},-1)"),
        format!("XMATCH({e},{a},1,-1)"),
        format!("XMATCH({e},{a},0,2)"),
        format!("XLOOKUP({e},{a},{b},\"none\")"),
        format!("XLOOKUP({e},A:A,B:B,\"none\",0,-1)"),
        format!("XLOOKUP({e},{a},{b},\"none\",2,-1)"),
        format!("LOOKUP({e},{a},{b})"),
        format!("COUNTIF({a},{e})"),
        format!("COUNTIF(A:A,{e})"),
        format!("SUMIF({a},{e},{b})"),
        format!("SUMIF({a},{e})"),
        format!("AVERAGEIF({a},{e},{b})"),
        format!("COUNTIFS({a},{e},{c},\"<>x\")"),
        format!("COUNTIFS({c},\">0\",A:A,{e})"),
        format!("SUMIFS({b},{a},{e},{c},\">0\")"),
        format!("AVERAGEIFS({b},{a},{e})"),
        format!("MAXIFS({b},{a},{e})"),
        format!("MINIFS(B:B,A:A,{e},C:C,\"<5\")"),
        // Below the top rows, where spills from above reach.
        format!("MATCH({e},A$9:A${n},0)"),
        format!("COUNTIF(A$9:A${n},{e})"),
        format!("COUNTIF($K${h}:$DF${h},{e})"),
        // Nearest matches that are not binary searches.
        format!("XLOOKUP({e},{a},{b},\"none\",-1)"),
        format!("XLOOKUP({e},A:A,B:B,\"none\",1)"),
        format!("XLOOKUP({e},{a},{b},\"none\",-1,-1)"),
        format!("XMATCH({e},{a},1)"),
        format!("XMATCH({e},$K${h}:$DF${h},-1)"),
        // Criteria built around the needle, and several to choose from.
        format!("COUNTIF({a},\"<>\"&{e})"),
        format!("COUNTIF({a},\">\"&{e})"),
        format!("COUNTIF({a},\"<=\"&{e})"),
        format!("COUNTIF({a},{e}&\"*\")"),
        format!("SUMIF({a},\">=\"&{e},{b})"),
        format!("SUMIFS({b},{a},{e},{b},\">0\")"),
        format!("COUNTIFS({a},\"<>\"&{e},{c},\"<>x\")"),
        format!("MAXIFS({b},{a},\"<\"&{e},{c},\">=1\")"),
        format!("AVERAGEIFS({b},{a},{e}&\"*\",{a},\"<>apple\")"),
        // Database functions with a criteria block of their own.
        format!("DSUM($A$1:$C${n},2,{d})"),
        format!("DCOUNT($A$1:$C${n},,{d})"),
        format!("DCOUNTA($A$1:$C${n},1,{d})"),
        format!("DGET($A$1:$C${n},2,{d})"),
        format!("DMAX($A$1:$C${n},3,{d})"),
        format!("DAVERAGE(A1:C{n},\"x\",{d})"),
    ]
    .into_iter()
    .map(|f| format!("={f}"))
    .collect()
}

/// The first row (0-based) of the criteria block of the database
/// functions on `row` (1-based): headings, then two rows of conditions.
fn criteria_row(row: u32) -> u32 {
    H + 10 + 3 * (row - 1)
}

/// Rows of keys, and of needles and formulas.
const N: u32 = 200;
const NEEDLE_ROWS: u32 = 16;
/// The row holding keys across, for HLOOKUP.
const H: u32 = 300;

fn key(rng: &mut Rng) -> String {
    // Now and then a formula, whose result is what lookups see.
    match rng.below(20) {
        0 => format!("=E{}", rng.below(NEEDLE_ROWS as usize) + 1),
        1 => format!("=\"K\"&{}", rng.below(12)),
        _ => rng.pick(KEYS).to_owned(),
    }
}

fn number(rng: &mut Rng) -> String {
    match rng.below(8) {
        0 => String::new(),
        1 => "x".to_owned(),
        2 => "#N/A".to_owned(),
        _ => (rng.below(9) as f64 - 2.).to_string(),
    }
}

fn random_book(rng: &mut Rng) -> (Book, SheetId, Vec<CellRef>) {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut edits = Vec::new();
    for r in 0..N {
        edits.push((s, CellRef::new(r, 0), key(rng)));
        edits.push((s, CellRef::new(r, 1), number(rng)));
        edits.push((s, CellRef::new(r, 2), number(rng)));
    }
    for c in 10..110 {
        edits.push((s, CellRef::new(H - 1, c), key(rng)));
        edits.push((s, CellRef::new(H, c), number(rng)));
    }
    let mut checked = Vec::new();
    for r in 0..NEEDLE_ROWS {
        let needle = if rng.below(3) == 0 {
            rng.pick(NEEDLES).to_owned()
        } else {
            rng.pick(KEYS).to_owned()
        };
        edits.push((s, CellRef::new(r, 4), needle));
        // Headings from the table's, the needle as a condition (bare text
        // matching as a prefix), and conditions beside and below it.
        let top = criteria_row(r + 1);
        let mut put = |dr: u32, dc: u32, input: &str| {
            edits.push((s, CellRef::new(top + dr, 120 + dc), input.to_owned()));
        };
        put(0, 0, "=$A$1");
        put(0, 1, if rng.below(2) == 0 { "=$B$1" } else { "=$C$1" });
        put(1, 0, &format!("=E{}", r + 1));
        put(1, 1, rng.pick(&["", ">0", "<5", "x*", "<>2"]));
        put(2, 0, rng.pick(&["", "k*", ">=2", "apple", "<>"]));
        put(2, 1, rng.pick(&["", "", ">=1"]));
        for (i, f) in formulas(r + 1, N, H).into_iter().enumerate() {
            let at = CellRef::new(r, 6 + i as u32);
            edits.push((s, at, f));
            checked.push(at);
        }
    }
    book.apply(&edits);
    (book, s, checked)
}

/// Every checked formula shows what searching cell by cell gives.
fn assert_same(book: &Book, sheet: SheetId, checked: &[CellRef], when: &str) {
    for &at in checked {
        let Some(input) = book.input(sheet, at) else {
            continue;
        };
        let expr = parse(&input[1..]).unwrap();
        let want = evaluate_cell(&expr, &Uncached(book), sheet, at).value;
        let got = book
            .get(sheet, at)
            .cloned()
            .unwrap_or(CellValue::Number(0.));
        assert_eq!(got, want, "{when}: {at} {input}");
    }
}

fn indexes(book: &Book) -> usize {
    CellSource::lookup_cache(book).map_or(0, |c| c.indexes())
}

#[test]
fn indexed_lookups_agree_with_searching_every_cell() {
    let mut rng = Rng(0x2026_1109);
    for round in 0..3 {
        let (mut book, s, checked) = random_book(&mut rng);
        assert!(indexes(&book) > 0, "the lookups built indexes");
        assert_same(&book, s, &checked, &format!("round {round}"));
        for step in 0..30 {
            let what = match rng.below(10) {
                0..=3 => {
                    let at = CellRef::new(rng.below(N as usize) as u32, 0);
                    let input = key(&mut rng);
                    book.set_input(s, at, &input).unwrap();
                    format!("{at} = {input}")
                }
                4 => {
                    let at = CellRef::new(rng.below(N as usize) as u32, 1);
                    let input = number(&mut rng);
                    book.set_input(s, at, &input).unwrap();
                    format!("{at} = {input}")
                }
                5 => {
                    let at = CellRef::new(rng.below(NEEDLE_ROWS as usize) as u32, 4);
                    let input = rng.pick(KEYS).to_owned();
                    book.set_input(s, at, &input).unwrap();
                    format!("{at} = {input}")
                }
                6 => {
                    // Often from the top rows, into ranges that start below.
                    let rows = if rng.below(2) == 0 { 8 } else { N as usize };
                    let row = rng.below(rows) as u32;
                    let input = format!(
                        "=SEQUENCE({},1,{},B{})",
                        rng.below(6) + 1,
                        rng.below(5),
                        rng.below(N as usize) + 1
                    );
                    book.set_input(s, CellRef::new(row, 0), &input).unwrap();
                    format!("A{} = {input}", row + 1)
                }
                7 => {
                    let row = rng.below(N as usize - 10) as u32 + NEEDLE_ROWS;
                    let edit = if rng.below(2) == 0 {
                        LineEdit::insert(Axis::Rows, row, 1)
                    } else {
                        LineEdit::delete(Axis::Rows, row, 1)
                    };
                    book.edit_lines(s, edit).unwrap();
                    format!("{edit:?}")
                }
                8 => {
                    let from = rng.below(N as usize / 2) as u32;
                    let range = CellRange::new(CellRef::new(from, 0), CellRef::new(N - 1, 2));
                    book.sort(s, range, &[SortKey::ascending(0)]).unwrap();
                    format!("sort {range}")
                }
                _ => {
                    let row = rng.below(N as usize) as u32;
                    book.clear_range(
                        s,
                        CellRange::new(CellRef::new(row, 0), CellRef::new(row + 3, 2)),
                    );
                    format!("clear row {}", row + 1)
                }
            };
            assert_same(
                &book,
                s,
                &checked,
                &format!("round {round} step {step}: {what}"),
            );
        }
    }
}

/// A book of keys `k1`... in `A1:A200` with values in `B`, and many
/// lookups of the key in `D1` so the column gets an index.
fn keyed() -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut edits = Vec::new();
    for r in 0..200u32 {
        edits.push((s, CellRef::new(r, 0), format!("k{}", r + 1)));
        edits.push((s, CellRef::new(r, 1), format!("{}", (r + 1) * 10)));
    }
    edits.push((s, at("D1"), "k50".to_owned()));
    for r in 0..20u32 {
        let f = match r % 4 {
            0 => "=MATCH($D$1,$A$1:$A$200,0)",
            1 => "=VLOOKUP($D$1,$A$1:$B$200,2,FALSE)",
            2 => "=COUNTIF($A$1:$A$200,$D$1)",
            _ => "=XLOOKUP($D$1,$A:$A,$B:$B,\"none\",0,-1)",
        };
        edits.push((s, CellRef::new(r, 5), f.to_owned()));
    }
    book.apply(&edits);
    assert!(indexes(&book) > 0);
    (book, s)
}

fn shown(book: &Book, s: SheetId) -> [String; 4] {
    ["F1", "F2", "F3", "F4"].map(|c| book.display(s, at(c)).unwrap_or_default())
}

#[test]
fn typing_over_a_key_updates_lookups() {
    let (mut book, s) = keyed();
    assert_eq!(shown(&book, s), ["50", "500", "1", "500"]);
    book.set_input(s, at("A50"), "zz").unwrap();
    assert_eq!(shown(&book, s), ["#N/A", "#N/A", "0", "none"]);
    book.set_input(s, at("A120"), "K50").unwrap();
    assert_eq!(shown(&book, s), ["120", "1200", "1", "1200"]);
    book.set_input(s, at("A10"), "k50").unwrap();
    assert_eq!(shown(&book, s), ["10", "100", "2", "1200"]);
    book.set_input(s, at("A120"), "").unwrap();
    assert_eq!(shown(&book, s), ["10", "100", "1", "100"]);
    // A key typed below the range is found by the whole-column lookup only.
    book.set_input(s, at("A300"), "k50").unwrap();
    book.set_input(s, at("B300"), "7").unwrap();
    assert_eq!(shown(&book, s), ["10", "100", "1", "7"]);
}

#[test]
fn a_formula_key_that_changes_updates_lookups() {
    let (mut book, s) = keyed();
    book.set_input(s, at("H1"), "nothing").unwrap();
    book.set_input(s, at("A70"), "=H1").unwrap();
    book.set_input(s, at("D1"), "k70").unwrap();
    assert_eq!(shown(&book, s), ["#N/A", "#N/A", "0", "none"]);
    book.set_input(s, at("H1"), "k70").unwrap();
    assert_eq!(shown(&book, s), ["70", "700", "1", "700"]);
    // Now A70 and A71 both hold k71: the first and the last differ.
    book.set_input(s, at("H1"), "k71").unwrap();
    assert_eq!(shown(&book, s), ["#N/A", "#N/A", "0", "none"]);
    book.set_input(s, at("D1"), "k71").unwrap();
    assert_eq!(shown(&book, s), ["70", "700", "2", "710"]);
}

#[test]
fn spills_over_the_keys_update_lookups() {
    let (mut book, s) = keyed();
    book.set_input(s, at("D1"), "1001").unwrap();
    for r in 70..73 {
        book.set_input(s, CellRef::new(r, 0), "").unwrap();
    }
    assert_eq!(shown(&book, s)[0], "#N/A");
    book.set_input(s, at("A71"), "=SEQUENCE(3,1,1000)").unwrap();
    assert_eq!(shown(&book, s), ["72", "720", "1", "720"]);
    book.set_input(s, at("H1"), "2000").unwrap();
    book.set_input(s, at("A71"), "=SEQUENCE(3,1,H1)").unwrap();
    assert_eq!(shown(&book, s)[0], "#N/A");
    book.set_input(s, at("H1"), "1000").unwrap();
    assert_eq!(shown(&book, s)[0], "72");
    // Something in the way blocks the spill, and its values go.
    book.set_input(s, at("A73"), "x").unwrap();
    assert_eq!(shown(&book, s), ["#N/A", "#N/A", "0", "none"]);
    book.set_input(s, at("A73"), "").unwrap();
    assert_eq!(shown(&book, s)[0], "72");
    // The spill goes with its formula.
    book.set_input(s, at("A71"), "").unwrap();
    assert_eq!(shown(&book, s)[0], "#N/A");

    // A spill from outside the range searched, whose first value stays.
    for r in 0..10 {
        let f = "=MATCH($D$1,$A$72:$A$200,0)";
        book.set_input(s, CellRef::new(r, 6), f).unwrap();
    }
    book.set_input(s, at("H2"), "1").unwrap();
    book.set_input(s, at("A71"), "=SEQUENCE(3,1,1000,H2)")
        .unwrap();
    assert_eq!(book.display(s, at("G1")).as_deref(), Some("1"));
    book.set_input(s, at("H2"), "2").unwrap();
    assert_eq!(book.display(s, at("A71")).as_deref(), Some("1000"));
    assert_eq!(book.display(s, at("G1")).as_deref(), Some("#N/A"));
    book.set_input(s, at("D1"), "1004").unwrap();
    assert_eq!(book.display(s, at("G1")).as_deref(), Some("2"));
}

#[test]
fn inserting_deleting_and_sorting_rows_updates_lookups() {
    let (mut book, s) = keyed();
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 30, 2))
        .unwrap();
    assert_eq!(shown(&book, s), ["52", "500", "1", "500"]);
    book.edit_lines(s, LineEdit::delete(Axis::Rows, 25, 5))
        .unwrap();
    assert_eq!(shown(&book, s), ["47", "500", "1", "500"]);
    let undo = book
        .edit_lines(s, LineEdit::delete(Axis::Rows, 46, 1))
        .unwrap();
    assert_eq!(shown(&book, s), ["#N/A", "#N/A", "0", "none"]);
    book.undo_lines(undo);
    assert_eq!(shown(&book, s), ["47", "500", "1", "500"]);

    let (mut book, s) = keyed();
    let by_value_down = [SortKey {
        descending: true,
        ..SortKey::ascending(1)
    }];
    let undo = book
        .sort(s, CellRange::new(at("A1"), at("B200")), &by_value_down)
        .unwrap();
    assert_eq!(book.display(s, at("A1")).as_deref(), Some("k200"));
    assert_eq!(shown(&book, s), ["151", "500", "1", "500"]);
    book.undo_sort(undo);
    assert_eq!(shown(&book, s), ["50", "500", "1", "500"]);
}

#[test]
fn removing_and_restoring_a_sheet_updates_lookups() {
    let (mut book, s) = keyed();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    let mut edits = Vec::new();
    for r in 0..100u32 {
        edits.push((other, CellRef::new(r, 0), format!("k{}", 100 - r)));
    }
    for r in 0..10u32 {
        edits.push((
            s,
            CellRef::new(r, 7),
            "=MATCH($D$1,Other!$A$1:$A$100,0)".to_owned(),
        ));
    }
    book.apply(&edits);
    assert_eq!(book.display(s, at("H1")).as_deref(), Some("51"));
    let taken = book.take_sheet(other).unwrap();
    assert_eq!(book.display(s, at("H1")).as_deref(), Some("#REF!"));
    book.restore_sheet(taken);
    assert_eq!(book.display(s, at("H1")).as_deref(), Some("51"));
    book.set_input(other, at("A1"), "k50").unwrap();
    assert_eq!(book.display(s, at("H1")).as_deref(), Some("1"));
}

/// Lookups and criteria as Excel computed them (`lookups_excel.txt`):
/// nearest matches across kinds of value, numbers equal only to 15 digits,
/// wildcards, comparisons and database criteria. Each formula is entered
/// three times, so the later ones use the indexes the first made.
#[test]
fn lookups_and_criteria_agree_with_excel() {
    for block in include_str!("lookups_excel.txt").split("=== ").skip(1) {
        let mut lines = block.lines();
        let name = lines.next().unwrap_or_default();
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut edits = vec![
            (s, at("F1"), "key".to_owned()),
            (s, at("G1"), "row".to_owned()),
        ];
        let (mut row, mut formulas) = (0u32, Vec::new());
        for line in lines {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["D", input] => {
                    edits.push((s, CellRef::new(row, 0), input.to_owned()));
                    edits.push((s, CellRef::new(row + 1, 5), input.to_owned()));
                    edits.push((s, CellRef::new(row, 1), (row + 1).to_string()));
                    edits.push((s, CellRef::new(row + 1, 6), (row + 1).to_string()));
                    row += 1;
                }
                ["C", cell, input] => edits.push((s, at(cell), input.to_owned())),
                ["F", formula, want] => formulas.push((formula, want)),
                _ => {}
            }
        }
        const COPIES: u32 = 3;
        for (i, (formula, _)) in formulas.iter().enumerate() {
            for k in 0..COPIES {
                edits.push((s, CellRef::new(i as u32, 11 + k), format!("={formula}")));
            }
        }
        book.apply(&edits);
        assert!(indexes(&book) > 0, "{name}: the lookups built indexes");
        let mut wrong = Vec::new();
        for (i, (formula, want)) in formulas.iter().enumerate() {
            for k in 0..COPIES {
                let got = book
                    .display(s, CellRef::new(i as u32, 11 + k))
                    .unwrap_or_default();
                if got != *want {
                    wrong.push(format!(
                        "{name}: {formula} (copy {k}) gave {got}, Excel {want}"
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

/// A nearest match with nothing of its own kind on the near side goes on
/// to the closest value of the next kind: numbers, then text, then
/// booleans, as Excel orders them.
#[test]
fn nearest_matches_cross_into_other_kinds() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut edits = Vec::new();
    for r in 0..50u32 {
        edits.push((s, CellRef::new(r, 0), (r + 1).to_string()));
        edits.push((s, CellRef::new(r + 50, 0), format!("t{:02}", r + 1)));
    }
    let cases = [
        ("XMATCH(FALSE,A1:A100,-1)", "100"),
        ("XMATCH(TRUE,A1:A100,-1,-1)", "100"),
        ("XMATCH(\"a\",A1:A100,-1)", "50"),
        ("XMATCH(100,A1:A100,1)", "51"),
        ("XMATCH(\"u\",A1:A100,1)", "#N/A"),
        ("XMATCH(0,A1:A100,-1)", "#N/A"),
        ("XMATCH(25.5,A1:A100,1,-1)", "26"),
        ("XMATCH(\"T25\",A1:A100,-1)", "75"),
    ];
    for (i, (f, _)) in cases.iter().enumerate() {
        for k in 0..3 {
            edits.push((s, CellRef::new(i as u32, 2 + k), format!("={f}")));
        }
    }
    book.apply(&edits);
    assert!(indexes(&book) > 0);
    for (i, (f, want)) in cases.iter().enumerate() {
        for k in 0..3 {
            let got = book.display(s, CellRef::new(i as u32, 2 + k));
            assert_eq!(got.as_deref(), Some(*want), "{f} (copy {k})");
        }
    }
    let checked: Vec<CellRef> = (0..cases.len() as u32)
        .map(|r| CellRef::new(r, 2))
        .collect();
    assert_same(&book, s, &checked, "across kinds");
}
