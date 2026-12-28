//! The formats formulas give their cells when entered, in the grid: the
//! engine works them out (`zcel_core::book::formula_format`), and what the
//! cell had before may outlast them.

use zcel_core::{Book, CellRange, CellRef, NumberFormat};

use super::{GridState, PasteSpecial, PasteWhat};

const CASES: &str = "../../tools/oracle/windows/formula-format-cases/book.txt";
const CORPUS: [&str; 2] = [
    "../zcel_core/tests/oracle/formula-formats/entered-over.txt",
    "../zcel_core/tests/oracle/formula-formats/typed-over.txt",
];

fn file(path: &str) -> String {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// The first sheet of the workbook the formulas were typed in.
fn workbook() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for line in file(CASES).lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [cell, format, input] = fields[..] else {
            continue;
        };
        if let Some(cell) = cell.strip_prefix("Sheet1!") {
            book.set_input(sheet, at(cell), input).unwrap();
            book.set_format(
                sheet,
                CellRange::single(at(cell)),
                NumberFormat::new(format),
            );
        }
    }
    book
}

fn enter(s: &mut GridState, cell: &str, text: &str) {
    s.select(at(cell), false);
    s.type_text(text);
    assert!(s.commit(), "{text}: {:?}", s.error);
}

fn code(s: &GridState, cell: &str) -> String {
    let format = s.format_at(at(cell));
    format.map_or("General", NumberFormat::code).to_owned()
}

/// Every formula and entry typed over a format, or one after another, that
/// was watched in Excel.
#[test]
fn what_is_entered_over_a_format_leaves_the_one_excel_leaves() {
    let book = workbook();
    let sheet = book.first_sheet();
    let mut wrong = Vec::new();
    let mut count = 0;
    let corpus = CORPUS.map(file).concat();
    // A format may begin with # too.
    for line in corpus.lines().filter(|l| l.contains('\t')) {
        let fields: Vec<&str> = line.split('\t').collect();
        // Excel has a name of its own for the euro's format.
        let format = &fields[0].replace("-x-euro2", "-2");
        let (entries, wanted) = (fields[1], fields[2]);
        // What is typed into a cell of text is text.
        if format == "@" {
            continue;
        }
        let mut s = GridState::new(book.clone());
        if format != "General" {
            let cell = CellRange::single(at("H20"));
            s.book.set_format(sheet, cell, NumberFormat::new(format));
        }
        for entry in entries.split(" | ") {
            enter(&mut s, "H20", entry);
        }
        count += 1;
        let got = code(&s, "H20");
        if got != wanted {
            wrong.push(format!("{format}, {entries}: {got}, not {wanted}"));
        }
    }
    assert!(count > 1_000, "{count}");
    assert!(
        wrong.is_empty(),
        "{} of {count}\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Only entering a formula gives a format: undo, redo, a paste of formulas
/// and a calculation leave the cells what they had.
#[test]
fn only_entering_a_formula_gives_its_cell_a_format() {
    let mut s = GridState::new(workbook());
    let sheet = s.sheet();
    // As a file has it: a formula of a date shown as a number.
    let plain = [(sheet, at("H1"), zcel_core::CellInput::from("=A1+1"))];
    s.book.apply_inputs(&plain);
    assert_eq!(code(&s, "H1"), "General");
    s.book.calculate_all();
    assert_eq!(code(&s, "H1"), "General");
    // Typed over and undone, it is a number again.
    enter(&mut s, "H1", "=A1+2");
    assert_eq!(code(&s, "H1"), "m/d/yyyy");
    s.undo();
    assert_eq!(s.input(at("H1")).as_deref(), Some("=A1+1"));
    assert_eq!(code(&s, "H1"), "General");
    s.redo();
    assert_eq!(code(&s, "H1"), "m/d/yyyy");
    // What a formula reads may get another format; its own cell does not.
    enter(&mut s, "H2", "=A5*2");
    let format = code(&s, "H2");
    assert_eq!(format, "$#,##0.00_);[Red]($#,##0.00)");
    s.select(at("A5"), false);
    s.set_number_format(NumberFormat::new("0%"));
    s.book.calculate_all();
    assert_eq!(code(&s, "H2"), format);
    // Emptied and undone, it has its format back, though A5 has another.
    s.select(at("H2"), false);
    s.clear_contents();
    s.undo();
    assert_eq!(s.input(at("H2")).as_deref(), Some("=A5*2"));
    assert_eq!(code(&s, "H2"), format);
    // Its references moved, it still has it.
    s.book.rename_sheet(sheet, "Moved").unwrap();
    assert_eq!(code(&s, "H2"), format);
}

/// A formula entered over several cells and with Ctrl+Shift+Enter gives its
/// format too.
#[test]
fn a_formula_entered_over_a_selection_gives_its_format() {
    let mut s = GridState::new(workbook());
    s.select(at("H1"), false);
    s.select(at("H3"), true);
    s.type_text("=C1*2");
    s.confirm_all();
    for cell in ["H1", "H2", "H3"] {
        assert_eq!(code(&s, cell), "$#,##0.00_);[Red]($#,##0.00)", "{cell}");
    }
}

/// A paste of formulas alone gives no format, and one of everything brings
/// the format of the cell copied.
#[test]
fn a_paste_brings_the_copied_format_or_none() {
    let mut s = GridState::new(workbook());
    enter(&mut s, "H1", "=$A$5*2");
    let money = code(&s, "H1");
    s.select(at("H1"), false);
    let _ = s.copy(false);
    // The cell read is no longer money, which the copied formula is.
    s.book.set_format(
        s.sheet,
        CellRange::single(at("A5")),
        NumberFormat::new("0%"),
    );
    for (to, what, wanted) in [
        ("J1", PasteWhat::Formulas, "General"),
        ("K1", PasteWhat::All, money.as_str()),
    ] {
        s.select(at(to), false);
        let special = PasteSpecial {
            what,
            ..PasteSpecial::default()
        };
        s.try_paste_from(s.clip().cloned(), None, &special).unwrap();
        assert_eq!(s.input(at(to)).as_deref(), Some("=$A$5*2"), "{to}");
        assert_eq!(code(&s, to), wanted, "{to}");
    }
}

/// Filling copies the format of the formula filled, and merging cells
/// takes it along with the formula.
#[test]
fn a_fill_and_a_merge_take_the_format_along() {
    let mut s = GridState::new(workbook());
    enter(&mut s, "H1", "=$A$5*2");
    let money = code(&s, "H1");
    s.select(at("H1"), false);
    s.fill_to(CellRange::new(at("H1"), at("H3")));
    assert_eq!(s.input(at("H3")).as_deref(), Some("=$A$5*2"));
    assert_eq!(code(&s, "H3"), money);
    s.undo();
    assert_eq!(code(&s, "H3"), "General");
    s.select(at("G1"), false);
    s.select(at("H1"), true);
    s.merge_cells(super::MergeKind::Merge).unwrap();
    assert_eq!(s.input(at("G1")).as_deref(), Some("=$A$5*2"));
    assert_eq!(code(&s, "G1"), money);
}

/// Ends an entry that left the cell as it was, as F2 and Enter do.
fn enter_again(s: &mut GridState, cell: &str) {
    s.select(at(cell), false);
    s.begin_edit();
    assert!(s.commit(), "{:?}", s.error);
}

/// F2 and Enter enter a formula anew, as in Excel: one whose cell shows
/// General, after opening a file or by choice, gives its format, and any
/// other format gives way or stays as when the formula is typed. A step of
/// its own, taken only where the format changes.
#[test]
fn a_formula_entered_again_gives_its_format() {
    let mut s = GridState::new(workbook());
    let sheet = s.sheet();
    s.book
        .apply_inputs(&[(sheet, at("H1"), zcel_core::CellInput::from("=A1+1"))]);
    assert_eq!(code(&s, "H1"), "General");
    enter_again(&mut s, "H1");
    assert_eq!(code(&s, "H1"), "m/d/yyyy");
    s.undo();
    assert_eq!(code(&s, "H1"), "General");
    s.redo();
    assert_eq!(code(&s, "H1"), "m/d/yyyy");
    let steps = s.undo.len();
    enter_again(&mut s, "H1");
    assert_eq!(s.undo.len(), steps, "nothing changed");
    // Chosen, General gives way too, and 0.00 does not.
    for (chosen, after) in [
        ("General", "m/d/yyyy"),
        ("0.00", "0.00"),
        ("0%", "m/d/yyyy"),
    ] {
        s.select(at("H1"), false);
        s.set_number_format(NumberFormat::new(chosen));
        enter_again(&mut s, "H1");
        assert_eq!(code(&s, "H1"), after, "{chosen}");
    }
    // Esc enters nothing, and a number gives none.
    s.select(at("H1"), false);
    s.set_number_format(NumberFormat::general());
    s.begin_edit();
    s.cancel();
    assert_eq!(code(&s, "H1"), "General");
    s.select(at("A1"), false);
    s.set_number_format(NumberFormat::general());
    enter_again(&mut s, "A1");
    assert_eq!(code(&s, "A1"), "General");
}

/// The formulas a list carries on look as those above them do, whatever
/// typing them would give (seen in Excel).
#[test]
fn a_formula_carried_on_has_the_format_of_the_one_above() {
    for (typed, wanted) in [(false, "General"), (true, "$#,##0.00_);[Red]($#,##0.00)")] {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let money = NumberFormat::new("$#,##0.00_);[Red]($#,##0.00)");
        let list = CellRange::new(at("A1"), at("A6"));
        for row in 1..=6 {
            enter(&mut s, &format!("A{row}"), &row.to_string());
        }
        s.book.set_format(sheet, list, money);
        for row in 1..=6 {
            let cell = format!("C{row}");
            let formula = format!("=A{row}*2");
            if typed {
                enter(&mut s, &cell, &formula);
            } else {
                let input = zcel_core::CellInput::from(formula.as_str());
                s.book.apply_inputs(&[(sheet, at(&cell), input)]);
            }
        }
        enter(&mut s, "A7", "9");
        assert_eq!(s.input(at("C7")).as_deref(), Some("=A7*2"));
        assert_eq!(code(&s, "C7"), wanted, "{typed}");
        s.undo();
        assert_eq!(s.input(at("C7")), None);
        assert_eq!(code(&s, "C7"), "General");
    }
}

/// What changes where formulas stand or what they read, and what works
/// them out again, leaves them the formats they have: those of a file,
/// where a formula of dates is a number, and those they gave.
#[test]
fn what_nobody_enters_leaves_formats_alone() {
    type Command = fn(&mut GridState);
    fn select(s: &mut GridState, from: &str, to: &str) {
        s.select(at(from), false);
        s.select(at(to), true);
    }
    // Each with where the cells H2 (of a file) and I2 (typed) are after it.
    let cases: &[(&str, &str, &str, Command)] = &[
        ("insert rows", "H3", "I3", |s| {
            s.select(at("A1"), false);
            s.insert_lines(zcel_core::Axis::Rows).unwrap();
        }),
        ("delete columns", "G2", "H2", |s| {
            s.select(at("G1"), false);
            s.delete_lines(zcel_core::Axis::Cols).unwrap();
        }),
        ("insert cells", "H3", "I3", |s| {
            select(s, "H1", "I1");
            s.shift_cells(true, zcel_core::Axis::Rows).unwrap();
        }),
        ("move", "P4", "Q4", |s| {
            select(s, "H2", "I2");
            s.move_selection(at("P4"), false).unwrap();
        }),
        ("copy", "P4", "Q4", |s| {
            select(s, "H2", "I2");
            s.move_selection(at("P4"), true).unwrap();
        }),
        ("fill", "H4", "I4", |s| {
            select(s, "H2", "I2");
            s.fill_to(CellRange::new(at("H2"), at("I4")));
        }),
        ("sort", "H3", "I3", |s| {
            select(s, "H2", "I3");
            s.sort_by_active(true, false).unwrap();
        }),
        ("goal seek", "H2", "I2", |s| {
            let _ = s.goal_seek("I2", 50000., "A1").unwrap();
        }),
        ("calculate", "H2", "I2", |s| s.calculate_all()),
        ("rename", "H2", "I2", |s| {
            let sheet = s.sheet();
            s.book.rename_sheet(sheet, "Other name").unwrap();
        }),
    ];
    let date = "m/d/yyyy";
    for (name, file_at, typed_at, command) in cases {
        let mut s = GridState::new(workbook());
        s.set_viewport(1000., 2000.);
        let sheet = s.sheet();
        let inputs = [("H2", "=$A$1+1"), ("H3", "=$A$1+2")];
        let inputs = inputs.map(|(c, i)| (sheet, at(c), zcel_core::CellInput::from(i)));
        s.book.apply_inputs(&inputs);
        enter(&mut s, "I2", "=$A$1+3");
        enter(&mut s, "I3", "=$A$1+3");
        assert_eq!(code(&s, "I2"), date);
        command(&mut s);
        for turn in ["done", "redone"] {
            assert!(s.input(at(file_at)).is_some_and(|i| i.starts_with('=')));
            assert_eq!(code(&s, file_at), "General", "{name}, {turn}");
            assert_eq!(code(&s, typed_at), date, "{name}, {turn}");
            if !matches!(*name, "calculate" | "rename") {
                s.undo();
            }
            assert_eq!(code(&s, "H2"), "General", "{name}, undone");
            assert_eq!(code(&s, "I2"), date, "{name}, undone");
            s.redo();
        }
    }
}

/// Formulas typed one under another each give their format, also where a
/// list hands its look on to the next cell.
#[test]
fn formulas_typed_down_a_list_all_give_their_formats() {
    let mut s = GridState::new(workbook());
    for row in 1..=8 {
        let cell = format!("H{row}");
        enter(&mut s, &cell, "=$C$1*2");
        let wanted = "$#,##0.00_);[Red]($#,##0.00)";
        assert_eq!(code(&s, &cell), wanted, "{cell}");
    }
    s.undo();
    assert_eq!(code(&s, "H8"), "General");
}

/// The language formulas are typed in, R1C1 references and dates counted
/// from 1904 change nothing of it.
#[test]
fn the_ways_to_write_formulas_and_dates_change_no_format() {
    use zcel_core::formula::FormulaLocale;
    for (locale, date, rate) in [
        (FormulaLocale::EnUs, "=DATE(2026,1,2)", "=A8*1.5"),
        (FormulaLocale::DeDe, "=DATUM(2026;1;2)", "=A8*1,5"),
        (FormulaLocale::FrFr, "=DATE(2026;1;2)", "=A8*1,5"),
    ] {
        let mut book = workbook();
        book.set_date_system(zcel_core::DateSystem::From1904);
        let mut s = GridState::new(book);
        s.set_formula_locale(locale);
        enter(&mut s, "H1", date);
        assert_eq!(code(&s, "H1"), "m/d/yyyy", "{locale:?}");
        assert_eq!(s.display(at("H1")).as_deref(), Some("1/2/2026"));
        enter(&mut s, "H2", rate);
        assert_eq!(code(&s, "H2"), "General", "{locale:?}");
        enter(&mut s, "H3", "=A5+1");
        assert_eq!(code(&s, "H3"), "$#,##0.00_);[Red]($#,##0.00)", "{locale:?}");
        s.select(at("H4"), false);
        s.insert_now(false);
        assert!(s.commit());
        assert_eq!(code(&s, "H4"), "m/d/yyyy", "{locale:?}");
        let today = s.display(at("H4")).unwrap();
        assert_eq!(today.split('/').count(), 3, "{today}");
    }
    let mut s = GridState::new(workbook());
    s.set_book_settings(crate::state::BookSettings {
        style: zcel_core::formula::RefStyle::R1C1,
        ..s.book_settings()
    });
    enter(&mut s, "H1", "=R1C1+7");
    assert_eq!(s.input(at("H1")).as_deref(), Some("=$A$1+7"));
    assert_eq!(code(&s, "H1"), "m/d/yyyy");
}

/// A formula that fills a table's column gives each cell its format, but
/// where the cell has one of its own; General gives way, and a new row's
/// formula gives it anew (each watched in Excel).
#[test]
fn a_tables_column_takes_the_format_of_its_formula() {
    const MONEY: &str = "$#,##0.00_);[Red]($#,##0.00)";
    let table = |formats: [&str; 3]| {
        let mut s = GridState::new(Book::new());
        for (cell, text) in [("A1", "a"), ("B1", "b"), ("C1", "c")] {
            enter(&mut s, cell, text);
        }
        for row in 2..=4 {
            enter(&mut s, &format!("A{row}"), "1");
            enter(&mut s, &format!("B{row}"), "$1.50");
        }
        s.select(at("A1"), false);
        s.select(at("C4"), true);
        let range = CellRange::new(at("A1"), at("C4"));
        s.insert_table(range, true).unwrap();
        for (row, format) in (2..).zip(formats) {
            s.select(at(&format!("C{row}")), false);
            if !format.is_empty() {
                s.set_number_format(NumberFormat::new(format));
            }
        }
        s
    };
    let codes = |s: &GridState| ["C2", "C3", "C4"].map(|cell| code(s, cell));
    let mut s = table(["", "0.00", "m/d/yyyy"]);
    let before = codes(&s);
    enter(&mut s, "C2", "=B2*2");
    assert_eq!(s.input(at("C4")).as_deref(), Some("=B4*2"));
    assert_eq!(codes(&s), [MONEY, "0.00", "m/d/yyyy"]);
    s.undo();
    s.undo();
    assert_eq!(codes(&s), before);
    let mut s = table(["General", "General", "General"]);
    enter(&mut s, "C3", "=B3*2");
    assert_eq!(codes(&s), [MONEY, MONEY, MONEY]);
    s.undo();
    s.undo();
    assert_eq!(codes(&s), ["General", "General", "General"]);
    s.redo();
    s.redo();
    assert_eq!(codes(&s), [MONEY, MONEY, MONEY]);
    // Made General again, the column's next row is not.
    s.select(at("C2"), false);
    s.select(at("C4"), true);
    s.set_number_format(NumberFormat::general());
    enter(&mut s, "B5", "$9.50");
    assert_eq!(s.input(at("C5")).as_deref(), Some("=B5*2"));
    assert_eq!(code(&s, "C4"), "General");
    assert_eq!(code(&s, "C5"), MONEY);
}

/// A number or a date typed as a table's heading becomes the text its
/// cell's format shows, and the formulas naming the column follow, as was
/// watched in Excel; a name that is taken gets a number.
#[test]
fn a_heading_is_the_text_its_format_shows() {
    let table = || {
        let mut s = GridState::new(Book::new());
        for (cell, text) in [("A1", "a"), ("B1", "b"), ("A2", "1"), ("B2", "4.5")] {
            enter(&mut s, cell, text);
        }
        s.select(at("A1"), false);
        let range = CellRange::new(at("A1"), at("B2"));
        s.insert_table(range, true).unwrap();
        enter(&mut s, "H1", "=SUM(Table1[b])");
        s
    };
    for (format, typed, shown) in [
        ("dd/mm/yyyy", "1/2/2026", "02/01/2026"),
        ("d-mmm-yy", "1/2/2026", "2-Jan-26"),
        ("dddd", "1/2/2026", "Friday"),
        ("0%", "2024.5", "2025%"),
        ("#,##0.00", "1/2/2026", "46,024.00"),
        ("#,##0.00", "2024.5", "2,024.50"),
    ] {
        let mut s = table();
        s.select(at("B1"), false);
        s.set_number_format(NumberFormat::new(format));
        enter(&mut s, "B1", typed);
        let value = s.value(at("B1")).cloned();
        assert_eq!(value, Some(zcel_core::CellValue::Text(shown.into())));
        // A name with a comma has brackets of its own.
        let formula = s.input(at("H1")).unwrap().replace("[[", "[");
        let formula = formula.replace("]]", "]");
        assert_eq!(formula, format!("=SUM(Table1[{shown}])"), "{format}");
        assert_eq!(code(&s, "B1"), format);
        s.undo();
        assert_eq!(s.input(at("H1")).as_deref(), Some("=SUM(Table1[b])"));
        assert_eq!(s.input(at("B1")).as_deref(), Some("b"));
    }
    let mut s = table();
    enter(&mut s, "A1", "2026");
    enter(&mut s, "B1", "2026");
    let taken = s.display(at("B1"));
    assert_eq!(taken.as_deref(), Some("20262"));
    assert_eq!(s.input(at("H1")).as_deref(), Some("=SUM(Table1[20262])"));
}
