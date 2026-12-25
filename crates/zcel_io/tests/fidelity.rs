//! Opening a file and saving it must keep what the user did not touch:
//! hidden sheets, macros, and a file Excel wrote with cached values the
//! reader library does not know. The fixtures are the Excel-made workbook
//! with parts patched the way Excel would have written them.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::{Axis, Book, CellError, CellRef, CellValue, LineEdit, SheetVisibility};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

/// The fixture written to `dir/name`, with every XML entry passed through
/// `edit`, and `extra` entries added.
fn patched(
    dir: &Path,
    name: &str,
    extra: &[(&str, &[u8])],
    mut edit: impl FnMut(&str, &mut String),
) -> PathBuf {
    let mut source = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let path = dir.join(name);
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if let Ok(mut xml) = String::from_utf8(bytes.clone()) {
            edit(&name, &mut xml);
            bytes = xml.into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    for (name, bytes) in extra {
        out.start_file(*name, options).unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap();
    path
}

fn entry(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).unwrap();
    Some(bytes)
}

fn xml(path: &Path, name: &str) -> String {
    String::from_utf8(entry(path, name).unwrap()).unwrap()
}

#[test]
fn hidden_sheets_stay_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "hidden.xlsx", &[], |name, xml| {
        if name == "xl/workbook.xml" {
            *xml = xml.replace(
                "<sheet name=\"Budget\" sheetId=\"1\"",
                "<sheet name=\"Budget\" sheetId=\"1\" state=\"hidden\"",
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let data = book.sheet_by_name("Q1 Data").unwrap();
    assert_eq!(book.sheet_visibility(budget), SheetVisibility::Hidden);
    assert_eq!(book.sheet_visibility(data), SheetVisibility::Visible);
    assert_eq!(book.visible_sheet_ids(), vec![data]);
    assert_eq!(book.first_visible_sheet(), data);
    // The hidden sheet is still there, formulas and all.
    assert_eq!(book.get(budget, at("D1")), Some(&CellValue::Number(42.)));

    let saved = dir.path().join("hidden-again.xlsx");
    zcel_io::save(&book, data, &saved).unwrap();
    let again = zcel_io::load(&saved).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.sheet_visibility(budget), SheetVisibility::Hidden);
    assert_eq!(again.visible_sheet_ids().len(), 1);
    let workbook = xml(&saved, "xl/workbook.xml");
    assert!(workbook.contains("state=\"hidden\""), "{workbook}");
    // The visible sheet is the active one, since a hidden sheet cannot be.
    assert!(workbook.contains("activeTab=\"1\""), "{workbook}");
}

#[test]
fn very_hidden_sheets_stay_very_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "very-hidden.xlsx", &[], |name, xml| {
        if name == "xl/workbook.xml" {
            *xml = xml.replace(
                "<sheet name=\"Q1 Data\" sheetId=\"2\"",
                "<sheet name=\"Q1 Data\" sheetId=\"2\" state=\"veryHidden\"",
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let data = book.sheet_by_name("Q1 Data").unwrap();
    assert_eq!(book.sheet_visibility(data), SheetVisibility::VeryHidden);
    let saved = dir.path().join("very-hidden-again.xlsx");
    zcel_io::save(&book, book.first_sheet(), &saved).unwrap();
    let again = zcel_io::load(&saved).unwrap().book;
    let data = again.sheet_by_name("Q1 Data").unwrap();
    assert_eq!(again.sheet_visibility(data), SheetVisibility::VeryHidden);
}

#[test]
fn a_file_hiding_every_sheet_keeps_one_visible() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "all-hidden.xlsx", &[], |name, xml| {
        if name == "xl/workbook.xml" {
            *xml = xml
                .replace("sheetId=\"1\"", "sheetId=\"1\" state=\"hidden\"")
                .replace("sheetId=\"2\"", "sheetId=\"2\" state=\"hidden\"");
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    assert_eq!(book.visible_sheet_ids().len(), 1);
}

#[test]
fn cached_errors_the_reader_library_does_not_know_do_not_stop_loading() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "spill.xlsx", &[], |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            *xml = xml.replace(
                "<c r=\"A5\"><v>7</v></c>",
                "<c r=\"A5\"><v>7</v></c>\
                 <c r=\"B5\" t=\"e\"><f>SORT(C1:C3)</f><v>#SPILL!</v></c>\
                 <c r=\"C5\" t=\"e\"><v>#N/A</v></c>\
                 <c r=\"D5\" t=\"inlineStr\"><is><t>inline</t></is></c>",
            );
        }
    });
    // calamine 0.38 refused this sheet and 0.39 reads it; zcel reads a
    // package's cells itself (cells.rs), so loading does not depend on
    // either.

    let book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Budget").unwrap();
    // Shared strings, numbers, formulas and cross-sheet references all read.
    assert_eq!(book.get(s, at("A1")), Some(&CellValue::Text("Item".into())));
    assert_eq!(book.get(s, at("A5")), Some(&CellValue::Number(7.)));
    assert_eq!(book.get(s, at("B2")), Some(&CellValue::Number(1200.5)));
    assert_eq!(book.get(s, at("B4")), Some(&CellValue::Number(1545.75)));
    assert_eq!(book.get(s, at("D1")), Some(&CellValue::Number(42.)));
    assert_eq!(
        book.get(s, at("D2")),
        Some(&CellValue::Text("Rent!".into()))
    );
    // Number formats and widths still come from the layout reader.
    assert!(book.format_at(s, at("B2")).is_some());
    assert!(book.col_width(s, 0).is_some());
    // The new cells.
    assert!(book.is_formula(s, at("B5")));
    assert_eq!(
        book.get(s, at("C5")),
        Some(&CellValue::Error(CellError::NA))
    );
    assert_eq!(
        book.get(s, at("D5")),
        Some(&CellValue::Text("inline".into()))
    );
}

#[test]
fn a_failed_save_leaves_the_file_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    let mut book = Book::new();
    let s = book.first_sheet();
    book.apply(&[(s, at("A1"), "kept".to_owned())]);
    zcel_io::save(&book, s, &path).unwrap();
    let before = std::fs::read(&path).unwrap();

    // Excel limits cell text to 32,767 characters, and the writer refuses more.
    book.apply(&[(s, at("A2"), "x".repeat(40_000))]);
    assert!(zcel_io::save(&book, s, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "no temporary file is left behind");
}

#[test]
fn saving_an_xlsm_keeps_its_macros() {
    let dir = tempfile::tempdir().unwrap();
    let vba = b"not a real VBA project, but every byte must survive".to_vec();
    let path = patched(
        dir.path(),
        "macros.xlsm",
        &[("xl/vbaProject.bin", &vba)],
        |name, xml| match name {
            "[Content_Types].xml" => {
                *xml = xml
                    .replace(
                        "<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
                        "<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
                         <Default Extension=\"bin\" ContentType=\"application/vnd.ms-office.vbaProject\"/>",
                    )
                    .replace(
                        "spreadsheetml.sheet.main+xml",
                        "ms-excel.sheet.macroEnabled.main+xml",
                    );
            }
            "xl/_rels/workbook.xml.rels" => {
                *xml = xml.replace(
                    "</Relationships>",
                    "<Relationship Id=\"rId9\" \
                     Type=\"http://schemas.microsoft.com/office/2006/relationships/vbaProject\" \
                     Target=\"vbaProject.bin\"/></Relationships>",
                );
            }
            "xl/workbook.xml" => {
                *xml = xml.replace(
                    "<workbookPr defaultThemeVersion=\"202300\"/>",
                    "<workbookPr codeName=\"ThisWorkbook\" defaultThemeVersion=\"202300\"/>",
                );
            }
            "xl/worksheets/sheet1.xml" => {
                *xml = xml.replace(
                    "<dimension ref=\"A1:D5\"/>",
                    "<sheetPr codeName=\"BudgetSheet\"/><dimension ref=\"A1:D5\"/>",
                );
            }
            _ => {}
        },
    );
    let book = zcel_io::load(&path).unwrap().book;

    // Saved in place, the file keeps its project and code names.
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    assert_eq!(entry(&path, "xl/vbaProject.bin"), Some(vba.clone()));
    let types = xml(&path, "[Content_Types].xml");
    assert!(types.contains("macroEnabled.main+xml"), "{types}");
    assert!(types.contains("vbaProject"), "{types}");
    let workbook = xml(&path, "xl/workbook.xml");
    assert!(workbook.contains("codeName=\"ThisWorkbook\""), "{workbook}");
    let sheet1 = xml(&path, "xl/worksheets/sheet1.xml");
    assert!(sheet1.contains("codeName=\"BudgetSheet\""), "{sheet1}");

    // Saved as another file, the project comes from the file that was open.
    let copy = dir.path().join("copy.xlsm");
    zcel_io::save_as(&book, book.first_sheet(), &copy, Some(&path)).unwrap();
    assert_eq!(entry(&copy, "xl/vbaProject.bin"), Some(vba));
    assert!(zcel_io::load(&copy).is_ok());
}

#[test]
fn a_book_without_macros_is_saved_as_xlsm_as_excel_saves_it() {
    // Excel writes such a file with the macro-enabled content type and no
    // project, and opens zcel's (tools/oracle/windows/open-check.ps1).
    let dir = tempfile::tempdir().unwrap();
    let book = Book::new();
    let sheet = book.first_sheet();
    let source = dir.path().join("plain.xlsx");
    zcel_io::save(&book, sheet, &source).unwrap();
    let new = dir.path().join("new.xlsm");
    zcel_io::save(&book, sheet, &new).unwrap();
    // From an .xlsx that was open, too.
    let from = dir.path().join("from.xlsm");
    zcel_io::save_as(&book, sheet, &from, Some(&source)).unwrap();
    for path in [new, from] {
        let types = xml(&path, "[Content_Types].xml");
        assert!(
            types.contains("application/vnd.ms-excel.sheet.macroEnabled.main+xml"),
            "{types}"
        );
        assert!(!types.contains("vbaProject"), "{types}");
        assert_eq!(entry(&path, "xl/vbaProject.bin"), None);
        assert!(!zcel_io::has_macros(&std::fs::read(&path).unwrap(), None));
        let book = zcel_io::load(&path).unwrap().book;
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();
        if let Ok(folder) = std::env::var("ZCEL_KEEP_TEMPLATES") {
            std::fs::copy(&path, Path::new(&folder).join(path.file_name().unwrap())).unwrap();
        }
    }
}

#[test]
fn formulas_zcel_cannot_parse_are_kept_and_written_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "kept.xlsx", &[], |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            *xml = xml.replace(
                "<c r=\"A5\"><v>7</v></c></row>",
                "<c r=\"A5\"><v>7</v></c>\
                 <c r=\"E5\"><f>SUM(Table1[Amount])</f><v>1234.5</v></c>\
                 <c r=\"F5\" t=\"str\"><f>_xlfn.INDEX(Table1[Item],2)</f><v>Rent</v></c>\
                 <c r=\"G5\"><f t=\"array\" ref=\"G5:G6\">Table1[Item]</f><v>1</v></c>\
                 <c r=\"H5\" cm=\"1\"><f t=\"array\" ref=\"H5:H6\">Table1[Item]</f><v>3</v></c></row>\
                 <row r=\"6\"><c r=\"G6\"><v>2</v></c><c r=\"H6\"><v>4</v></c></row>",
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Budget").unwrap();
    // The test holds while structured references are not understood.
    // Once they are, it needs a formula zcel still cannot parse.
    assert!(book.check_formula("SUM(Table1[Amount])").is_err());

    // Each shows the value Excel stored and its formula text, but is not a
    // formula zcel evaluates.
    assert_eq!(
        book.input(s, at("E5")).as_deref(),
        Some("=SUM(Table1[Amount])")
    );
    assert_eq!(book.get(s, at("E5")), Some(&CellValue::Number(1234.5)));
    assert!(!book.is_formula(s, at("E5")));
    let kept = book.kept_formula(s, at("E5")).unwrap();
    assert_eq!(kept.formula, "SUM(Table1[Amount])");
    assert_eq!(kept.array, None);
    assert_eq!(
        book.input(s, at("F5")).as_deref(),
        Some("=INDEX(Table1[Item],2)")
    );
    assert_eq!(book.get(s, at("F5")), Some(&CellValue::Text("Rent".into())));
    // An array formula keeps its range and kind, and the cells it covered
    // their values.
    let kept = book.kept_formula(s, at("G5")).unwrap();
    assert_eq!(kept.array.map(|r| r.to_string()).as_deref(), Some("G5:G6"));
    assert!(!kept.dynamic);
    assert_eq!(book.get(s, at("G5")), Some(&CellValue::Number(1.)));
    assert_eq!(book.get(s, at("G6")), Some(&CellValue::Number(2.)));
    assert_eq!(book.input(s, at("G6")).as_deref(), Some("2"));
    let kept = book.kept_formula(s, at("H5")).unwrap();
    assert_eq!(kept.array.map(|r| r.to_string()).as_deref(), Some("H5:H6"));
    assert!(kept.dynamic);
    assert_eq!(book.get(s, at("H6")), Some(&CellValue::Number(4.)));
    // Formulas zcel does evaluate still are.
    assert!(book.is_formula(s, at("B4")));

    // Other formulas read the stored value.
    let mut book = book;
    book.set_input(s, at("I5"), "=E5*2").unwrap();
    assert_eq!(book.get(s, at("I5")), Some(&CellValue::Number(2469.)));

    let saved = dir.path().join("kept-again.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("<f>SUM(Table1[Amount])</f><v>1234.5</v>"),
        "{sheet}"
    );
    assert!(sheet.contains("INDEX(Table1[Item],2)</f>"), "{sheet}");
    // The fixed array formula is written without cell metadata, the dynamic
    // one with it.
    assert!(
        sheet.contains("<c r=\"G5\"><f t=\"array\" ref=\"G5:G6\">Table1[Item]</f>"),
        "{sheet}"
    );
    assert!(
        sheet.contains("<c r=\"H5\" cm=\"1\"><f t=\"array\" ref=\"H5:H6\">Table1[Item]</f>"),
        "{sheet}"
    );

    let again = zcel_io::load(&saved).unwrap().book;
    let s = again.sheet_by_name("Budget").unwrap();
    assert_eq!(
        again.input(s, at("E5")).as_deref(),
        Some("=SUM(Table1[Amount])")
    );
    assert_eq!(again.get(s, at("E5")), Some(&CellValue::Number(1234.5)));
    assert_eq!(
        again.get(s, at("F5")),
        Some(&CellValue::Text("Rent".into()))
    );
    assert_eq!(
        again
            .kept_formula(s, at("G5"))
            .unwrap()
            .array
            .map(|r| r.to_string()),
        Some("G5:G6".to_owned())
    );
    assert_eq!(again.get(s, at("G6")), Some(&CellValue::Number(2.)));
    assert!(!again.kept_formula(s, at("G5")).unwrap().dynamic);
    assert!(again.kept_formula(s, at("H5")).unwrap().dynamic);
    assert_eq!(again.get(s, at("H6")), Some(&CellValue::Number(4.)));
    assert_eq!(again.get(s, at("I5")), Some(&CellValue::Number(2469.)));
}

#[test]
fn kept_formulas_follow_inserted_rows_and_a_renamed_sheet_through_a_save() {
    let dir = tempfile::tempdir().unwrap();
    // A range chain and a range with a sheet prefix on both ends, which
    // zcel's parser reads, and beside a table the workbook has not, which
    // it rejects.
    let path = patched(dir.path(), "kept-moves.xlsx", &[], |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            *xml = xml.replace(
                "<c r=\"A5\"><v>7</v></c></row>",
                "<c r=\"A5\"><v>7</v></c>\
                 <c r=\"E5\"><f>SUM(Table1[Amount],A2:B3:C4)</f><v>12</v></c>\
                 <c r=\"F5\"><f>SUM(Table1[Amount],Budget!A2:'Budget'!B3)</f><v>3</v></c>\
                 <c r=\"G5\"><f>COUNT(A2:B3:C4)</f><v>99</v></c>\
                 <c r=\"H5\"><f>COUNT(Budget!A2:'Budget'!B3)</f><v>99</v></c></row>",
            );
        }
    });
    let mut book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Budget").unwrap();
    assert!(book.kept_formula(s, at("E5")).is_some());
    assert!(book.kept_formula(s, at("F5")).is_some());
    assert!(book.is_formula(s, at("G5")) && book.is_formula(s, at("H5")));
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
        .unwrap();
    book.rename_sheet(s, "Plan 2026").unwrap();
    assert_eq!(
        book.input(s, at("E6")).as_deref(),
        Some("=SUM(Table1[Amount],A3:B4:C5)")
    );
    assert_eq!(
        book.input(s, at("F6")).as_deref(),
        Some("=SUM(Table1[Amount],'Plan 2026'!A3:'Plan 2026'!B4)")
    );
    assert_eq!(book.input(s, at("G6")).as_deref(), Some("=COUNT(A3:B4:C5)"));
    assert_eq!(
        book.input(s, at("H6")).as_deref(),
        Some("=COUNT('Plan 2026'!A3:'Plan 2026'!B4)")
    );

    let saved = dir.path().join("kept-moved.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("<f>SUM(Table1[Amount],A3:B4:C5)</f><v>12</v>"),
        "{sheet}"
    );
    let again = zcel_io::load(&saved).unwrap().book;
    let s = again.sheet_by_name("Plan 2026").unwrap();
    assert_eq!(
        again.kept_formula(s, at("F6")).map(|k| k.formula.as_str()),
        Some("SUM(Table1[Amount],'Plan 2026'!A3:'Plan 2026'!B4)")
    );
    assert_eq!(again.get(s, at("E6")), Some(&CellValue::Number(12.)));
    assert_eq!(again.get(s, at("F6")), Some(&CellValue::Number(3.)));
}

/// Opening a file tells the user, once, what it holds that zcel does not
/// keep and what the readers did not understand, so nothing is lost in
/// silence.
#[test]
fn loading_reports_what_is_not_kept_or_understood() {
    use zcel_io::{Unsupported, Warning};
    let dir = tempfile::tempdir().unwrap();
    let comments = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
        <comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>A</author></authors>
        <commentList><comment ref="A1" authorId="0"><text><t>first</t></text></comment>
        <comment ref="B2" authorId="0"><text><t>second</t></text></comment></commentList></comments>"#;
    let chart = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#;
    let path = patched(
        dir.path(),
        "busy.xlsx",
        &[
            ("xl/comments1.xml", comments),
            ("xl/charts/chart1.xml", chart),
        ],
        |name, xml| match name {
            "[Content_Types].xml" => {
                *xml = xml.replace(
                    "</Types>",
                    "<Override PartName=\"/xl/comments1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
                     <Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/></Types>",
                );
            }
            "xl/workbook.xml" => {
                *xml = xml.replace(
                    "<calcPr",
                    "<definedNames><definedName name=\"Elsewhere\">[1]Sheet1!$A$1</definedName>\
                     <definedName name=\"Here\">Budget!$B$2</definedName></definedNames><calcPr",
                );
            }
            "xl/worksheets/sheet1.xml" => {
                *xml = xml.replace(
                    "</sheetData>",
                    "</sheetData><autoFilter ref=\"A1:B5\"><filterColumn colId=\"1\"><customFilters>\
                     <customFilter operator=\"greaterThan\" val=\"100\"/></customFilters></filterColumn></autoFilter>\
                     <conditionalFormatting sqref=\"B2:B4\"><cfRule type=\"cellIs\" dxfId=\"0\" priority=\"1\" operator=\"greaterThan\"><formula>1000</formula></cfRule>\
                     <cfRule type=\"someFutureKind\" priority=\"2\"/></conditionalFormatting>\
                     <hyperlinks><hyperlink ref=\"A2\" location=\"'Q1 Data'!A1\" display=\"Rent\"/></hyperlinks>",
                );
            }
            _ => {}
        },
    );
    let loaded = zcel_io::load(&path).unwrap();
    let report = &loaded.report;
    let budget = loaded.book.first_sheet();
    // What could be read was: the known rule, the unknown one kept as
    // written, the hidden rows' filter range and the names.
    let rules = loaded.book.conditional_rules(budget);
    assert_eq!(rules.len(), 2);
    assert!(
        matches!(&rules[1].rule, zcel_core::Rule::Foreign { kind, .. } if kind == "someFutureKind")
    );
    assert!(loaded.book.auto_filter(budget).is_some());
    // The name that refers to another workbook is read as an external
    // reference, and keeps its book number (the file links no book).
    assert_eq!(loaded.book.names().len(), 2);
    let elsewhere = loaded
        .book
        .names()
        .iter()
        .find(|n| n.name() == "Elsewhere")
        .unwrap();
    assert!(!elsewhere.is_opaque());
    assert_eq!(elsewhere.formula(), "[1]Sheet1!$A$1");

    let unsupported = |what| {
        report.warnings().iter().find_map(|w| match w {
            Warning::Unsupported { what: w, count } if *w == what => Some(*count),
            _ => None,
        })
    };
    assert_eq!(unsupported(Unsupported::Charts), Some(1));
    // The hyperlink is read, not merely counted.
    assert_eq!(
        loaded
            .book
            .hyperlink_at(budget, at("A2"))
            .map(|l| l.target.address()),
        Some("#'Q1 Data'!A1".to_owned())
    );
    assert_eq!(unsupported(Unsupported::Pictures), None);
    assert_eq!(
        report.summary().as_deref(),
        Some("1 chart is kept in the file but not shown.")
    );

    // Files zcel wrote itself, and the plain Excel fixture, have nothing to
    // report.
    assert!(zcel_io::load(fixture()).unwrap().report.is_empty());
    let saved = dir.path().join("plain.xlsx");
    zcel_io::save(&loaded.book, budget, &saved).unwrap();
    assert!(zcel_io::load(&saved).unwrap().report.is_empty());
}

#[test]
fn legacy_formulas_keep_their_meaning_and_array_blocks_their_shape() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "legacy.xlsx", &[], |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            *xml = xml.replace(
                "<c r=\"A5\"><v>7</v></c></row>",
                "<c r=\"A5\"><v>7</v></c>\
                 <c r=\"E5\"><f>A2:A5*2</f><v>14</v></c>\
                 <c r=\"F5\"><f>SUM(A2:A5)</f><v>14</v></c>\
                 <c r=\"G5\"><f t=\"array\" ref=\"G5:G7\">A2:A3*2</f><v>2</v></c>\
                 <c r=\"H5\" cm=\"1\"><f t=\"array\" ref=\"H5:H6\">A2:A3*2</f><v>2</v></c></row>\
                 <row r=\"6\"><c r=\"G6\"><v>4</v></c><c r=\"H6\"><v>4</v></c></row>\
                 <row r=\"7\"><c r=\"G7\" t=\"e\"><v>#N/A</v></c></row>",
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Budget").unwrap();
    // A formula from before dynamic arrays reads its own row, marked `@`.
    assert_eq!(book.input(s, at("E5")).as_deref(), Some("=@A2:A5*2"));
    assert_eq!(book.get(s, at("E5")), Some(&CellValue::Number(14.)));
    assert_eq!(book.input(s, at("F5")).as_deref(), Some("=SUM(A2:A5)"));
    // A Ctrl+Shift+Enter block keeps its size, a dynamic one spills.
    assert_eq!(
        book.fixed_array(s, at("G6"))
            .map(|r| r.to_string())
            .as_deref(),
        Some("G5:G7")
    );
    assert_eq!(
        book.get(s, at("G7")),
        Some(&CellValue::Error(zcel_core::CellError::NA))
    );
    assert_eq!(book.fixed_array(s, at("H5")), None);
    assert_eq!(
        book.spill_range(s, at("H5"))
            .map(|r| r.to_string())
            .as_deref(),
        Some("H5:H6")
    );

    let saved = dir.path().join("legacy-again.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    // The writer marks any formula with SINGLE in it dynamic; Excel reads
    // `@` either way.
    assert!(sheet.contains("_xlfn.SINGLE(A2:A5)*2</f>"), "{sheet}");
    // The fixed block is written without cell metadata, the dynamic one
    // with it (the cells hold errors here, A2:A3 being text).
    assert!(
        sheet.contains("<c r=\"G5\" t=\"e\"><f t=\"array\" ref=\"G5:G7\">A2:A3*2</f>"),
        "{sheet}"
    );
    assert!(
        sheet.contains("<c r=\"H5\" cm=\"1\" t=\"e\"><f t=\"array\" ref=\"H5:H6\">A2:A3*2</f>"),
        "{sheet}"
    );
    let again = zcel_io::load(&saved).unwrap().book;
    let s = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.input(s, at("E5")).as_deref(), Some("=@A2:A5*2"));
    assert_eq!(
        again
            .fixed_array(s, at("G7"))
            .map(|r| r.to_string())
            .as_deref(),
        Some("G5:G7")
    );
}

#[test]
fn calculation_options_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(dir.path(), "calc.xlsx", &[], |name, xml| {
        if name == "xl/workbook.xml" {
            assert!(xml.contains("<calcPr"), "{xml}");
            *xml = xml.replacen(
                "<calcPr",
                "<calcPr calcMode=\"manual\" iterate=\"1\" iterateCount=\"50\" iterateDelta=\"0.01\"",
                1,
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let settings = book.calc_settings();
    assert!(!settings.automatic);
    assert!(settings.iterative);
    assert_eq!((settings.max_iterations, settings.max_change), (50, 0.01));
    // The file's formulas were still computed once on loading.
    let s = book.sheet_by_name("Budget").unwrap();
    assert_eq!(book.get(s, at("B4")), Some(&CellValue::Number(1545.75)));

    let saved = dir.path().join("calc-again.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let workbook = xml(&saved, "xl/workbook.xml");
    assert!(workbook.contains("calcMode=\"manual\""), "{workbook}");
    assert!(workbook.contains("iterate=\"1\""), "{workbook}");
    assert!(workbook.contains("iterateCount=\"50\""), "{workbook}");
    assert!(workbook.contains("iterateDelta=\"0.01\""), "{workbook}");
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.calc_settings(), settings);
    // Back to the defaults, the attributes go.
    let mut book = again;
    book.set_calc_settings(zcel_core::CalcSettings::default());
    zcel_io::save(&book, s, &saved).unwrap();
    let workbook = xml(&saved, "xl/workbook.xml");
    assert!(!workbook.contains("calcMode"), "{workbook}");
    assert!(!workbook.contains("iterate"), "{workbook}");
}

#[test]
fn let_parameters_carry_their_file_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_core::Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "3").unwrap();
    book.set_input(s, at("B1"), "=LET(x,A1,y,x+1,x*y)").unwrap();
    assert_eq!(book.get(s, at("B1")), Some(&CellValue::Number(12.)));
    let saved = dir.path().join("let.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("_xlfn.LET(_xlpm.x,A1,_xlpm.y,_xlpm.x+1,_xlpm.x*_xlpm.y)</f>"),
        "{sheet}"
    );
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(
        again.input(s, at("B1")).as_deref(),
        Some("=LET(x,A1,y,x+1,x*y)")
    );
    assert_eq!(again.get(s, at("B1")), Some(&CellValue::Number(12.)));
}

#[test]
fn a_sheets_default_column_width_is_read_and_kept() {
    use zcel_core::DefaultColWidth;
    let dir = tempfile::tempdir().unwrap();
    // Excel for Mac wrote the fixture's sheets with a base of ten digits;
    // the first is given a width as well, as Excel writes once someone
    // sets the Standard Width.
    let path = patched(dir.path(), "widths.xlsx", &[], |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            *xml = xml.replace(
                "baseColWidth=\"10\"",
                "baseColWidth=\"12\" defaultColWidth=\"8.83203125\"",
            );
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let s = book.first_sheet();
    let read = book.default_col_width(s);
    assert_eq!(
        read,
        DefaultColWidth {
            base: Some(12),
            width: Some(8.832_031)
        }
    );
    let other = book.sheet_ids()[1];
    let base = DefaultColWidth {
        base: Some(10),
        width: None,
    };
    assert_eq!(book.default_col_width(other), base);

    let saved = dir.path().join("widths-again.xlsx");
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("<sheetFormatPr baseColWidth=\"12\" defaultColWidth=\"8.83203125\" "),
        "{sheet}"
    );
    let second = xml(&saved, "xl/worksheets/sheet2.xml");
    assert!(
        second.contains("<sheetFormatPr baseColWidth=\"10\" "),
        "{second}"
    );
    assert!(!second.contains("defaultColWidth"), "{second}");
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.default_col_width(s), read);
    assert_eq!(again.default_col_width(other), base);

    // Neither, as a new sheet: the writer's element, untouched.
    let mut book = again;
    book.set_default_col_width(s, DefaultColWidth::default());
    zcel_io::save(&book, s, &saved).unwrap();
    let sheet = xml(&saved, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("ColWidth"), "{sheet}");
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.default_col_width(s), DefaultColWidth::default());
}
