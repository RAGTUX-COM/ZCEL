//! Reads data validation in the form Microsoft Excel writes it. The fixture
//! is `excel-made.xlsx` (see `excel_made.rs`) with rules added to its
//! "Budget" sheet as Excel stores them: a typed list on A2:A3, positive
//! amounts with input and error messages on B2:B3, a date range with a
//! Warning alert on C2, a custom formula (even numbers) on A5, and a list
//! read from the "Q1 Data" sheet on D5, which Excel keeps in the
//! `x14:dataValidations` extension.

use std::path::Path;

use zcel_core::{CellRange, CellRef, ErrorStyle, ValidationKind, ValidationOp};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-validation.xlsx"
    ))
}

#[test]
fn reads_excel_validation() {
    let book = zcel_io::load(fixture()).unwrap().book;
    let budget = book.first_sheet();
    assert_eq!(book.validations(budget).len(), 5);

    let rule = |cell: &str| book.validation_at(budget, at(cell)).expect(cell);
    assert_eq!(
        book.list_items(budget, at("A3")).unwrap(),
        ["Rent", "Food", "Travel"]
    );
    let amounts = rule("B3").validation();
    assert_eq!(
        (amounts.kind, amounts.op, amounts.formula1.as_str()),
        (ValidationKind::Decimal, ValidationOp::Greater, "0")
    );
    assert_eq!(
        (amounts.input_title.as_str(), amounts.error_message.as_str()),
        ("Amount", "Amounts are positive.")
    );
    let dates = rule("C2").validation();
    assert_eq!(dates.error_style, ErrorStyle::Warning);
    assert_eq!(
        rule("D5").ranges(),
        [CellRange::single(at("D5"))],
        "the x14 rule"
    );
    assert_eq!(book.list_items(budget, at("D5")).unwrap(), ["10", "32"]);

    // Existing values are checked against the rules: A5 holds 7, which is
    // odd, while "Rent" and "Food" are on the list and C2 (2026-12-01) is
    // inside the date range.
    let all = CellRange::new(at("A1"), at("Z99"));
    assert_eq!(book.invalid_cells(budget, all), [at("A5")]);
}

/// Excel keeps a message's line breaks as line feeds, which XML would
/// read as spaces if they stood in the attribute as they are.
#[test]
fn a_message_of_several_lines_keeps_them() {
    let mut book = zcel_core::Book::new();
    let sheet = book.first_sheet();
    let mut v = zcel_core::DataValidation::new(ValidationKind::Any);
    v.input_message = "one\ntwo\n\nfour".into();
    v.error_message = "a\nb".into();
    let cell = at("B2");
    book.set_validation(sheet, &[CellRange::single(cell)], cell, v.clone())
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    for name in ["lines.xlsx", "lines.xlsb"] {
        let path = dir.path().join(name);
        zcel_io::save(&book, sheet, &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let rule = again.validation_at(again.first_sheet(), cell).expect(name);
        assert_eq!(rule.validation_for(cell), v, "{name}");
    }
}

#[test]
fn excel_validation_survives_a_round_trip_through_zcel() {
    let book = zcel_io::load(fixture()).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let (s1, s2) = (book.first_sheet(), again.first_sheet());
    assert_eq!(again.validations(s2).len(), book.validations(s1).len());
    for rule in book.validations(s1) {
        let start = rule.ranges()[0].start;
        let other = again.validation_at(s2, start).expect("rule kept");
        assert_eq!(other.ranges(), rule.ranges());
        assert_eq!(other.validation_for(start), rule.validation_for(start));
    }
}
