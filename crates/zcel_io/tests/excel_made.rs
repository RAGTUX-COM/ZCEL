//! Reads a workbook saved by Microsoft Excel (16.114, macOS), so interop is
//! checked against Excel's own output rather than only our writer's.
//!
//! The fixture has a "Budget" sheet (currency and date formats, SUM, a
//! formula reading the "Q1 Data" sheet, CONCAT stored as `_xlfn.CONCAT`,
//! and column A widened) and a "Q1 Data" sheet with two numbers.

use std::path::Path;

use zcel_core::{CellRef, CellValue};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

#[test]
fn reads_an_excel_workbook() {
    let book = zcel_io::load(fixture()).unwrap().book;
    let names: Vec<&str> = book
        .sheet_ids()
        .iter()
        .map(|s| book.sheet_name(*s))
        .collect();
    assert_eq!(names, ["Budget", "Q1 Data"]);

    let budget = book.first_sheet();
    let shown = |cell: &str| book.display(budget, at(cell)).unwrap_or_default();
    assert_eq!(shown("A1"), "Item");
    assert_eq!(book.get(budget, at("B2")), Some(&CellValue::Number(1200.5)));
    // Number formats come from the file's styles.
    assert_eq!(shown("B2"), "$1,200.50");
    assert_eq!(shown("B4"), "$1,545.75");
    // Excel turns the typed "007" into the number 7.
    assert_eq!(book.get(budget, at("A5")), Some(&CellValue::Number(7.0)));

    // Formulas are re-parsed and recalculated, including across sheets and
    // functions Excel stores with a `_xlfn.` prefix.
    assert_eq!(book.input(budget, at("B4")).as_deref(), Some("=SUM(B2:B3)"));
    assert_eq!(
        book.get(budget, at("B4")),
        Some(&CellValue::Number(1545.75))
    );
    assert_eq!(
        book.input(budget, at("D1")).as_deref(),
        Some("='Q1 Data'!A1+'Q1 Data'!A2")
    );
    assert_eq!(shown("D1"), "42");
    assert_eq!(
        book.input(budget, at("D2")).as_deref(),
        Some("=CONCAT(A2,\"!\")")
    );
    assert_eq!(shown("D2"), "Rent!");
    assert_eq!(shown("C2"), "2026-12-01");

    // Nothing in the fixture is styled, and the default font's theme colour
    // does not count as a colour of its own.
    assert!(book.styled_cells(budget).is_empty());

    // Column A was set to 25 characters in Excel on macOS, which stores it
    // with that platform's 6-pixel digit and padding.
    assert_eq!(
        book.col_widths(budget).collect::<Vec<_>>(),
        [(0, 25.832_031)]
    );
}

#[test]
fn excel_workbook_survives_a_round_trip_through_zcel() {
    let book = zcel_io::load(fixture()).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;

    for sheet in book.sheet_ids() {
        let name = book.sheet_name(sheet);
        let other = again.sheet_by_name(name).expect("sheet kept");
        let used = book.used_range(sheet).unwrap();
        for (cell, input) in book.inputs_in(sheet, used) {
            assert_eq!(again.input(other, cell), Some(input), "{name}!{cell}");
            assert_eq!(
                again.display(other, cell),
                book.display(sheet, cell),
                "{name}!{cell}"
            );
            assert_eq!(
                again.style_at(other, cell),
                book.style_at(sheet, cell),
                "{name}!{cell}"
            );
        }
        // Widths are written in whole sevenths of a character, so Excel's
        // own widths may move by up to a fourteenth.
        let widths = |b: &zcel_core::Book, s| b.col_widths(s).collect::<Vec<_>>();
        let (before, after) = (widths(&book, sheet), widths(&again, other));
        assert_eq!(before.len(), after.len());
        for ((c1, w1), (c2, w2)) in before.iter().zip(&after) {
            assert_eq!(c1, c2);
            assert!((w1 - w2).abs() <= 1. / 14. + 1e-4, "{w1} vs {w2}");
        }
    }
}

/// The fixture with `<mergeCells>` added to its "Budget" sheet, after the
/// sheet data, as Excel writes them.
fn fixture_with_merges(dir: &Path) -> std::path::PathBuf {
    use std::io::{Read, Write};
    let mut source = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let path = dir.join("merged.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(bytes).unwrap().replace(
                "</sheetData>",
                "</sheetData><mergeCells count=\"2\"><mergeCell ref=\"B4:C5\"/>\
                 <mergeCell ref=\"A7:D7\"/></mergeCells>",
            );
            bytes = xml.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    path
}

fn merges(book: &zcel_core::Book) -> Vec<String> {
    let mut out: Vec<String> = book
        .merges(book.first_sheet())
        .iter()
        .map(ToString::to_string)
        .collect();
    out.sort();
    out
}

#[test]
fn reads_and_keeps_merged_cells() {
    // Nothing is merged in the fixture itself.
    let plain = zcel_io::load(fixture()).unwrap().book;
    assert!(
        plain
            .sheet_ids()
            .iter()
            .all(|s| plain.merges(*s).is_empty())
    );

    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&fixture_with_merges(dir.path()))
        .unwrap()
        .book;
    let budget = book.first_sheet();
    assert_eq!(merges(&book), ["A7:D7", "B4:C5"]);
    assert_eq!(book.merge_anchor(budget, at("C5")), at("B4"));
    // A merged cell shows its anchor's value.
    assert_eq!(book.display(budget, at("B4")).as_deref(), Some("$1,545.75"));

    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, budget, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(merges(&again), ["A7:D7", "B4:C5"]);
    let first = again.first_sheet();
    assert_eq!(again.input(first, at("B4")).as_deref(), Some("=SUM(B2:B3)"));
    assert_eq!(again.display(first, at("B4")).as_deref(), Some("$1,545.75"));
}

/// The fixture with conditional formatting added the way Excel saves it:
/// rules in the Budget sheet (one reading the other sheet, a colour scale
/// in theme colours and an Excel 2010 data bar with its `extLst` part),
/// and their formats in `styles.xml`.
fn with_conditional_formats(dir: &Path) -> std::path::PathBuf {
    use std::io::{Read, Write};
    const RULES: &str = r#"<conditionalFormatting sqref="B2:B4"><cfRule type="top10" dxfId="1" priority="1" rank="1"/><cfRule type="cellIs" dxfId="0" priority="2" operator="greaterThan"><formula>1000</formula></cfRule><cfRule type="colorScale" priority="4"><colorScale><cfvo type="min"/><cfvo type="max"/><color theme="0"/><color theme="9" tint="-0.249977111117893"/></colorScale></cfRule></conditionalFormatting><conditionalFormatting sqref="A2:A5"><cfRule type="expression" dxfId="1" priority="3"><formula>$B2&gt;'Q1 Data'!$A$1*100</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="C2:C3"><cfRule type="dataBar" priority="5"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{B9F8A0A0-1F9B-4A4C-9F0C-1C2A3B4C5D6E}</x14:id></ext></extLst></cfRule></conditionalFormatting>"#;
    const EXT: &str = r#"<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{B9F8A0A0-1F9B-4A4C-9F0C-1C2A3B4C5D6E}"><x14:dataBar minLength="0" maxLength="100" gradient="0"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:negativeFillColor rgb="FFFF0000"/><x14:axisColor rgb="FF000000"/></x14:dataBar></x14:cfRule><xm:sqref>C2:C3</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>"#;
    const DXFS: &str = r#"<dxfs count="2"><dxf><font><color rgb="FF9C0006"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf><dxf><font><b/><i/></font></dxf></dxfs>"#;

    let mut zip = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let path = dir.join("excel-cf.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut xml = String::new();
        entry.read_to_string(&mut xml).unwrap();
        let xml = match name.as_str() {
            "xl/worksheets/sheet1.xml" => xml
                .replace("</sheetData>", &format!("</sheetData>{RULES}"))
                .replace("</worksheet>", &format!("{EXT}</worksheet>")),
            "xl/styles.xml" => xml.replace(r#"<dxfs count="0"/>"#, DXFS),
            _ => xml,
        };
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(xml.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    path
}

#[test]
fn reads_and_keeps_excel_conditional_formatting() {
    use zcel_core::{Color, Comparison, Rule};
    let dir = tempfile::tempdir().unwrap();
    let source = with_conditional_formats(dir.path());
    let book = zcel_io::load(&source).unwrap().book;
    let budget = book.first_sheet();
    let rules = book.conditional_rules(budget);
    let kinds: Vec<String> = rules.iter().map(|r| r.rule.to_string()).collect();
    assert_eq!(
        kinds,
        [
            "Top 1",
            "Cell value > 1000",
            "Formula: =$B2>'Q1 Data'!$A$1*100",
            "2-color scale",
            "Data bar",
        ]
    );
    assert_eq!(
        rules[1].rule,
        Rule::CellIs {
            op: Comparison::Greater,
            value: "1000".into(),
            second: None
        }
    );

    let look = |cell: &str| book.conditional_at(budget, at(cell));
    let rgb = |c: Option<Option<Color>>| c.flatten().map(|c| c.to_rgb());
    let red = Some(0xFFC7CE);
    // B4 is the top value and over 1000: bold and italic from the first
    // rule, the fill of the second, which beats the colour scale.
    let b4 = look("B4").unwrap().style;
    assert_eq!(
        (b4.bold, b4.italic, rgb(b4.fill)),
        (Some(true), Some(true), red)
    );
    assert_eq!(rgb(look("B2").unwrap().style.fill), red);
    assert_eq!(
        rgb(look("B3").unwrap().style.fill),
        Some(0xFFFFFF),
        "the lowest value gets the scale's first colour"
    );
    // The formula reads each row's B against the other sheet.
    let bold = |cell: &str| look(cell).is_some_and(|l| l.style.bold == Some(true));
    assert_eq!(
        ["A2", "A3", "A4", "A5"].map(bold),
        [true, false, true, false]
    );
    assert!(look("C2").unwrap().bar.is_some(), "a date is a number too");

    // Saving keeps the rules, Excel's formats for them and, with the file
    // it came from, the theme its colours are named by.
    let path = dir.path().join("resaved.xlsx");
    zcel_io::save_as(&book, budget, &path, Some(&source)).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(again.conditional_rules(again.first_sheet()), rules);
}
