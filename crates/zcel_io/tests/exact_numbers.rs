//! A number a file holds is read and written to its last bit. Typing keeps
//! fifteen digits, and so does reading a text file, but Excel gives back
//! what its files hold (measured in Excel 365, 2026-12-24, with
//! `tools/oracle/windows/make-digits.ps1`, which made the fixtures).

use std::path::{Path, PathBuf};

use zcel_core::{Book, CellInput, CellRef, CellValue};

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/other")).join(name)
}

fn bits(book: &Book, cell: &str) -> u64 {
    match book.get(book.first_sheet(), cell.parse().unwrap()) {
        Some(CellValue::Number(n)) => n.to_bits(),
        other => panic!("{cell}: {other:?}"),
    }
}

/// `book` saved as .xlsx and loaded again.
fn saved(book: &Book) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    zcel_io::save(book, book.first_sheet(), &path).unwrap();
    zcel_io::load(&path).unwrap().book
}

/// What Excel's `Range.Value2` gives for column B of each file.
const EXCEL: [u64; 7] = [
    0x3FF0888888888888,
    0x3FD3333333333334,
    0x3FF6A09E667F3BCD,
    0x96833CE50895F104,
    0x43B0000000000030,
    0x7E1FDAFB60009CD0,
    0x421950E38FB25C9F,
];

#[test]
fn numbers_excel_saved_are_read_as_excel_reads_them() {
    for name in ["digits.xlsx", "digits.xlsb", "digits.xls", "digits.ods"] {
        let book = zcel_io::load(&fixture(name)).unwrap().book;
        for book in [&book, &saved(&book), &saved(&saved(&book))] {
            for (row, excel) in EXCEL.iter().enumerate() {
                let cell = format!("B{}", row + 1);
                assert_eq!(bits(book, &cell), *excel, "{name} {cell}");
            }
            // This one was typed, with a digit more.
            assert_eq!(bits(book, "C1"), 0.639590040778869_f64.to_bits(), "{name}");
        }
    }
}

#[test]
fn every_double_survives_saving() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    // Doubles of every size, from a fixed sequence.
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut numbers = vec![f64::MIN_POSITIVE, f64::MAX, f64::MIN, f64::EPSILON, 1. / 3.];
    while numbers.len() < 5000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let n = f64::from_bits(state);
        if n.is_normal() {
            numbers.push(n);
            // Most numbers in a workbook are of ordinary size.
            numbers.push((state >> 11) as f64 / 1e9);
        }
    }
    let inputs: Vec<_> = (0..)
        .zip(&numbers)
        .map(|(row, &value)| {
            let number = CellInput::Number {
                value,
                format: None,
            };
            (sheet, CellRef::new(row, 0), number)
        })
        .collect();
    book.apply_inputs(&inputs);
    let twice = saved(&saved(&book));
    for (row, n) in numbers.iter().enumerate() {
        assert_eq!(bits(&twice, &format!("A{}", row + 1)), n.to_bits(), "{n:e}");
    }
}

#[test]
fn a_text_file_keeps_fifteen_digits_as_excel_does() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("digits.csv");
    std::fs::write(&path, "0.6395900407788697\n0.30000000000000004\n").unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    assert_eq!(bits(&book, "A1"), 0x3FE47785887FC2F6);
    assert_eq!(bits(&book, "A2"), 0x3FD3333333333333);
}

#[test]
fn text_that_reads_like_a_number_stays_text() {
    let texts = [
        "1.79E308",
        "1.7976931348623157E308",
        "-1E999",
        "1E-400",
        "1e5",
        "12%",
        "$5",
        "1/2/2026",
        "1/1/1900",
        "0:00",
        "2 1/2",
        "'1",
        "=1",
        "TRUE",
        "#N/A",
        "1,000",
        "(5)",
        "+",
        " 7 ",
    ];
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let edits: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(row, text)| {
            let typed = CellInput::Typed(format!("'{text}"));
            (sheet, CellRef::new(row as u32, 0), typed)
        })
        .collect();
    book.apply_inputs(&edits);
    let again = saved(&saved(&book));
    let sheet = again.first_sheet();
    for (row, text) in texts.iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        assert_eq!(again.get(sheet, at), Some(&CellValue::Text((*text).into())));
        assert_eq!(
            again.style_at(sheet, at),
            book.style_at(sheet, at),
            "{text}"
        );
    }
}
