//! The formats formulas give their cells when entered, in the grid: the
//! engine works them out (`zcel_core::book::formula_format`), and what the
//! cell had before may outlast them.

use zcel_core::{Book, CellRange, CellRef, NumberFormat};

use super::{GridState, PasteSpecial, PasteWhat};

const CASES: &str = "../../tools/oracle/windows/formula-format-cases/book.txt";
const CORPUS: &str = "../zcel_core/tests/oracle/formula-formats/entered-over.txt";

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
    for line in file(CORPUS).lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (format, entries, wanted) = (fields[0], fields[1], fields[2]);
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
    assert!(count > 450, "{count}");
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
