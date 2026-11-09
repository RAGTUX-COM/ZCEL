//! A sheet with merged cells, conditional formats and data validation
//! together, which Excel's schema wants in that order in the sheet XML.

use zcel_core::{
    Book, CellRange, CellRef, Color, Comparison, ConditionalRule, DataValidation, Rule, StylePatch,
    ValidationKind,
};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(a: &str, b: &str) -> CellRange {
    CellRange::new(at(a), at(b))
}

#[test]
fn merges_conditional_formats_and_validation_round_trip_together() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.apply(&[
        (sheet, at("A1"), "Title".to_string()),
        (sheet, at("A2"), "5".to_string()),
        (sheet, at("A3"), "50".to_string()),
    ]);
    book.merge(sheet, range("A1", "C1")).unwrap();
    let red = StylePatch {
        fill: Some(Some(Color::rgb(0xFFC7CE))),
        ..StylePatch::default()
    };
    book.add_conditional_rule(
        sheet,
        ConditionalRule::new(
            vec![range("A2", "A9")],
            Rule::CellIs {
                op: Comparison::Greater,
                value: "10".into(),
                second: None,
            },
            red,
        ),
    )
    .unwrap();
    book.set_validation(
        sheet,
        &[range("B2", "B9")],
        at("B2"),
        DataValidation::list(&["yes", "no"]),
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("combined.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();

    // Excel rejects a sheet whose parts are out of schema order.
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    let pos = |tag: &str| xml.find(tag).unwrap_or_else(|| panic!("no {tag}"));
    assert!(pos("<mergeCells") < pos("<conditionalFormatting"));
    assert!(pos("<conditionalFormatting") < pos("<dataValidations"));

    let again = zcel_io::load(&path).unwrap().book;
    let s = again.first_sheet();
    assert_eq!(again.merges(s), [range("A1", "C1")]);
    assert_eq!(again.conditional_rules(s), book.conditional_rules(sheet));
    assert!(again.conditional_at(s, at("A3")).is_some());
    assert!(again.conditional_at(s, at("A2")).is_none());
    let rule = again.validation_at(s, at("B5")).expect("B5 is validated");
    assert_eq!(rule.validation().kind, ValidationKind::List);
    assert_eq!(
        again.list_items(s, at("B5")),
        Some(vec!["yes".into(), "no".into()])
    );
}
