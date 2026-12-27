//! Print settings through a file: read from the corpus, edited, saved
//! into the file and from scratch, and read back the same; what the book
//! does not model (the printer settings part) stays bound in.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::print::{Orientation, PageSetup, parse_range};

fn print_xlsx() -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus/print.xlsx"
    ))
    .to_path_buf()
}

fn entry(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).ok()?;
    Some(text)
}

#[test]
fn the_corpus_file_reads_as_excel_saved_it() {
    let loaded = zcel_io::load(&print_xlsx()).unwrap();
    let book = &loaded.book;
    let setup = book.page_setup(book.first_sheet());
    assert_eq!(setup.orientation, Orientation::Landscape);
    assert_eq!(setup.header_footer.odd_header, "&CReport &P of &N");
    assert_eq!(setup.header_footer.odd_footer, "&L&D&RConfidential");
    assert_eq!(setup.print_area, vec![parse_range("A1:B21").unwrap()]);
    assert_eq!(setup.title_rows, Some((0, 0)));
    assert_eq!(setup.margins.left, 0.7);
    let report = loaded.report.summary().unwrap_or_default();
    assert!(!report.contains("print"), "{report}");
}

#[test]
fn an_edited_setup_saves_into_the_file_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&print_xlsx()).unwrap().book;
    let sheet = book.first_sheet();
    book.rename_sheet(sheet, "Q1 Print").unwrap();
    let mut setup = book.page_setup(sheet).clone();
    setup.paper = 9;
    setup.orientation = Orientation::Portrait;
    setup.fit_to_page = true;
    setup.fit_width = 1;
    setup.fit_height = 0;
    setup.margins.left = 0.25;
    setup.gridlines = true;
    setup.center_horizontally = true;
    setup.print_area = vec![
        parse_range("A1:B10").unwrap(),
        parse_range("A12:B21").unwrap(),
    ];
    setup.title_cols = Some((0, 0));
    setup.row_breaks = [5].into();
    setup.header_footer.odd_footer = "&LPage &P & more".into();
    setup.first_page_number = Some(3);
    book.set_page_setup(sheet, setup.clone());
    let saved = dir.path().join("edited.xlsx");
    zcel_io::save_as(&book, sheet, &saved, Some(&print_xlsx())).unwrap();

    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.page_setup(again.first_sheet()), &setup);
    let workbook = entry(&saved, "xl/workbook.xml").unwrap();
    assert_eq!(
        workbook.matches("_xlnm.Print_Area").count(),
        1,
        "{workbook}"
    );
    assert!(
        workbook.contains("'Q1 Print'!$A$1:$B$10,'Q1 Print'!$A$12:$B$21"),
        "{workbook}"
    );
    assert!(
        workbook.contains("'Q1 Print'!$A:$A,'Q1 Print'!$1:$1"),
        "{workbook}"
    );
    let sheet_xml = entry(&saved, "xl/worksheets/sheet1.xml").unwrap();
    assert!(
        sheet_xml.contains(r#"<pageSetUpPr fitToPage="1"/>"#),
        "{sheet_xml}"
    );
    // The printer resolution Excel stored stays.
    assert!(sheet_xml.contains(r#"horizontalDpi="200""#), "{sheet_xml}");
    assert!(sheet_xml.contains(r#"<brk id="5" max="16383" man="1"/>"#));
    assert!(sheet_xml.contains("&amp;LPage &amp;P &amp; more"));
}

#[test]
fn clearing_the_setup_drops_what_the_file_had() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&print_xlsx()).unwrap().book;
    let sheet = book.first_sheet();
    book.set_page_setup(sheet, PageSetup::default());
    let saved = dir.path().join("cleared.xlsx");
    zcel_io::save_as(&book, sheet, &saved, Some(&print_xlsx())).unwrap();
    let workbook = entry(&saved, "xl/workbook.xml").unwrap();
    assert!(!workbook.contains("_xlnm.Print"), "{workbook}");
    let sheet_xml = entry(&saved, "xl/worksheets/sheet1.xml").unwrap();
    assert!(!sheet_xml.contains("headerFooter"), "{sheet_xml}");
    assert!(!sheet_xml.contains("landscape"), "{sheet_xml}");
    let again = zcel_io::load(&saved).unwrap().book;
    assert!(again.page_setup(again.first_sheet()).is_default());
}

#[test]
fn a_new_book_writes_its_setup_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_core::Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, "A1".parse().unwrap(), "x").unwrap();
    book.add_sheet(Some("Plain"), None).unwrap();
    let setup = PageSetup {
        orientation: Orientation::Landscape,
        scale: 75,
        headings: true,
        title_rows: Some((0, 1)),
        col_breaks: [3].into(),
        ..PageSetup::default()
    };
    book.set_page_setup(sheet, setup.clone());
    let saved = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &saved).unwrap();
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.page_setup(again.first_sheet()), &setup);
    let plain = again.sheet_by_name("Plain").unwrap();
    assert!(again.page_setup(plain).is_default());
}

#[test]
fn printer_settings_stay_bound_to_the_page_setup() {
    // print.xlsx with a printer settings part, bound in as Excel does.
    let dir = tempfile::tempdir().unwrap();
    let source = print_xlsx();
    let with_printer = dir.path().join("printer.xlsx");
    {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&source).unwrap()).unwrap();
        let mut out = zip::ZipWriter::new(std::fs::File::create(&with_printer).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).unwrap();
            let name = e.name().unwrap().into_owned();
            let mut text = String::new();
            e.read_to_string(&mut text).unwrap();
            if name == "xl/worksheets/sheet1.xml" {
                text = text.replace(
                    r#"verticalDpi="200"/>"#,
                    r#"verticalDpi="200" r:id="rId1"/>"#,
                );
            }
            if name == "[Content_Types].xml" {
                text = text.replace(
                    "<Default Extension=\"xml\"",
                    "<Default Extension=\"bin\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings\"/><Default Extension=\"xml\"",
                );
            }
            out.start_file(name, options).unwrap();
            out.write_all(text.as_bytes()).unwrap();
        }
        out.start_file("xl/worksheets/_rels/sheet1.xml.rels", options)
            .unwrap();
        out.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/printerSettings" Target="../printerSettings/printerSettings1.bin"/></Relationships>"#)
            .unwrap();
        out.start_file("xl/printerSettings/printerSettings1.bin", options)
            .unwrap();
        out.write_all(&[1, 2, 3, 4]).unwrap();
        out.finish().unwrap();
    }
    let mut book = zcel_io::load(&with_printer).unwrap().book;
    let sheet = book.first_sheet();
    let mut setup = book.page_setup(sheet).clone();
    setup.orientation = Orientation::Portrait;
    book.set_page_setup(sheet, setup);
    let saved = dir.path().join("saved.xlsx");
    zcel_io::save_as(&book, sheet, &saved, Some(&with_printer)).unwrap();
    let sheet_xml = entry(&saved, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet_xml.contains(r#"r:id="rId1""#), "{sheet_xml}");
    assert!(!sheet_xml.contains("landscape"));
    let rels = entry(&saved, "xl/worksheets/_rels/sheet1.xml.rels").unwrap();
    assert!(rels.contains("printerSettings1.bin"), "{rels}");
    assert!(entry(&saved, "xl/worksheets/_rels/sheet1.xml.rels").is_some());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&saved).unwrap()).unwrap();
    let mut bin = Vec::new();
    zip.by_name("xl/printerSettings/printerSettings1.bin")
        .unwrap()
        .read_to_end(&mut bin)
        .unwrap();
    assert_eq!(bin, [1, 2, 3, 4]);
}

/// print.xlsx at `path` with the text of one part changed.
fn with_part(path: &Path, part: &str, change: impl Fn(&str) -> String) {
    let mut from = zip::ZipArchive::new(std::fs::File::open(print_xlsx()).unwrap()).unwrap();
    let mut to = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let name = entry.name().unwrap().into_owned();
        if name == part {
            bytes = change(std::str::from_utf8(&bytes).unwrap()).into_bytes();
        }
        to.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        to.write_all(&bytes).unwrap();
    }
    to.finish().unwrap();
}

/// print.xlsx with its print area and titles made of formulas, as a print
/// area that grows with its data is.
fn growing(dir: &Path) -> PathBuf {
    let path = dir.join("growing.xlsx");
    with_part(&path, "xl/workbook.xml", |xml| {
        let start = xml.find("<definedNames>").unwrap();
        let end = xml.find("</definedNames>").unwrap();
        format!(
            r#"{}<definedNames><definedName name="_xlnm.Print_Area" localSheetId="0">{AREA}</definedName><definedName name="_xlnm.Print_Titles" localSheetId="0">{TITLES}</definedName>{}"#,
            &xml[..start],
            &xml[end..]
        )
    });
    path
}

const AREA: &str = "OFFSET(Print!$A$1,0,0,COUNTA(Print!$A:$A),2)";
const TITLES: &str = "OFFSET(Print!$1:$1,0,0)";

#[test]
fn a_new_print_area_is_saved_with_the_comment_of_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&print_xlsx()).unwrap().book;
    let sheet = book.first_sheet();
    let was = book.print_setup(sheet).into_owned();
    book.define_name("Print_Area", Some(sheet), "Print!$A$1:$B$3")
        .unwrap();
    book.set_name_details("Print_Area", Some(sheet), false, Some("for the board"));
    let mut setup = was;
    setup.print_area = vec![parse_range("A1:B10").unwrap()];
    assert!(book.change_print_setup(sheet, setup.clone()));
    let saved = dir.path().join("commented.xlsx");
    zcel_io::save_as(&book, sheet, &saved, Some(&print_xlsx())).unwrap();
    let workbook = entry(&saved, "xl/workbook.xml").unwrap();
    let whole = r#"<definedName name="_xlnm.Print_Area" comment="for the board" localSheetId="0">Print!$A$1:$B$10</definedName>"#;
    assert!(workbook.contains(whole), "{workbook}");
    let again = zcel_io::load(&saved).unwrap().book;
    let sheet = again.first_sheet();
    assert_eq!(again.print_setup(sheet).print_area, setup.print_area);
    let name = again.names().iter().find(|n| n.name() == "Print_Area");
    assert_eq!(name.and_then(|n| n.comment()), Some("for the board"));
    // One a file has keeps it too when the area changes.
    let mut book = again;
    setup.print_area = vec![parse_range("A2:B9").unwrap()];
    assert!(book.change_print_setup(sheet, setup));
    let third = dir.path().join("again.xlsx");
    zcel_io::save_as(&book, sheet, &third, Some(&saved)).unwrap();
    let workbook = entry(&third, "xl/workbook.xml").unwrap();
    let whole = r#"comment="for the board" localSheetId="0">Print!$A$2:$B$9</definedName>"#;
    assert!(workbook.contains(whole), "{workbook}");
}

#[test]
fn a_print_area_made_of_a_formula_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let source = growing(dir.path());
    let loaded = zcel_io::load(&source).unwrap();
    let mut book = loaded.book;
    let sheet = book.first_sheet();
    assert!(book.page_setup(sheet).print_area.is_empty());
    assert!(loaded.report.summary().is_none(), "all of it is read");
    let area = book.print_setup(sheet).print_area.clone();
    assert_eq!(area, [parse_range("A1:B22").unwrap()]);
    let workbook = |book: &zcel_core::Book, name: &str| {
        let saved = dir.path().join(name);
        zcel_io::save_as(book, sheet, &saved, Some(&source)).unwrap();
        entry(&saved, "xl/workbook.xml").unwrap()
    };
    // A sheet put before it changes the place its names go by.
    let first = book.add_sheet(Some("First"), None).unwrap();
    book.move_sheet(first, 0);
    let kept = workbook(&book, "kept.xlsx");
    for (name, formula) in [("Print_Area", AREA), ("Print_Titles", TITLES)] {
        let whole =
            format!(r#"<definedName name="_xlnm.{name}" localSheetId="1">{formula}</definedName>"#);
        assert!(kept.contains(&whole), "{kept}");
    }
    // They follow their cells and their sheet.
    let mut moved = book.clone();
    moved
        .edit_lines(
            sheet,
            zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1),
        )
        .unwrap();
    moved.rename_sheet(sheet, "Paper").unwrap();
    let moved = workbook(&moved, "moved.xlsx");
    assert!(
        moved.contains(">OFFSET(Paper!$A$2,0,0,COUNTA(Paper!$A:$A),2)<"),
        "{moved}"
    );
    // One chosen since takes its place, and only its.
    let mut setup = book.print_setup(sheet).into_owned();
    setup.print_area = vec![parse_range("A1:B2").unwrap()];
    book.change_print_setup(sheet, setup);
    let chosen = workbook(&book, "chosen.xlsx");
    assert_eq!(chosen.matches("_xlnm.Print_Area").count(), 1, "{chosen}");
    assert!(!chosen.contains("COUNTA"), "{chosen}");
    assert!(chosen.contains(TITLES), "{chosen}");
    // None at all is none in the file.
    let mut setup = book.print_setup(sheet).into_owned();
    setup.print_area.clear();
    setup.title_rows = None;
    book.change_print_setup(sheet, setup);
    let cleared = workbook(&book, "cleared.xlsx");
    assert!(!cleared.contains("_xlnm.Print"), "{cleared}");
}

#[test]
fn a_print_area_made_of_a_formula_goes_into_a_new_file_of_each_kind() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_core::Book::new();
    let sheet = book.first_sheet();
    for row in 0..9 {
        book.set_input(sheet, zcel_core::CellRef::new(row, 0), "1")
            .unwrap();
    }
    let area = "OFFSET(Sheet1!$A$1,0,0,COUNTA(Sheet1!$A:$A),2)";
    let titles = "OFFSET(Sheet1!$1:$1,0,0,2),Sheet1!$A:$A";
    for (name, formula) in [
        (zcel_core::PRINT_AREA_NAME, area),
        (zcel_core::PRINT_TITLES_NAME, titles),
    ] {
        book.define_name(name, Some(sheet), formula).unwrap();
    }
    for ext in ["xlsx", "xlsb", "ods"] {
        let to = dir.path().join(format!("new.{ext}"));
        zcel_io::save(&book, sheet, &to).unwrap();
        let mut again = zcel_io::load(&to).unwrap().book;
        let sheet = again.first_sheet();
        again
            .set_input(sheet, zcel_core::CellRef::new(9, 0), "1")
            .unwrap();
        let setup = again.print_setup(sheet);
        assert_eq!(setup.print_area, [parse_range("A1:B10").unwrap()], "{ext}");
        assert_eq!(setup.title_rows, Some((0, 1)), "{ext}");
        assert_eq!(setup.title_cols, Some((0, 0)), "{ext}");
    }
}

/// print.xlsx at `path` with `breaks` as the row breaks of its sheet.
fn with_row_breaks(path: &Path, breaks: &str) {
    with_part(path, "xl/worksheets/sheet1.xml", |xml| {
        assert!(!xml.contains("<rowBreaks"));
        let end = "</headerFooter>";
        xml.replace(end, &format!("{end}<rowBreaks>{breaks}</rowBreaks>"))
    });
}

/// Excel 365 refuses a file with more than 1,024 manual breaks across the
/// rows or a header longer than 255 characters. zcel opens it, prints it
/// as it says and writes it back as it was.
#[test]
fn more_breaks_and_a_longer_header_than_excel_takes_are_opened() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("many.xlsx");
    let breaks: String = (1..=5000)
        .chain([5000, 0, 1_048_576, u32::MAX])
        .map(|id| format!(r#"<brk id="{id}" max="16383" man="1"/>"#))
        .collect();
    let header = format!("&amp;L{}", "wide &amp;P ".repeat(20_000));
    with_part(&from, "xl/worksheets/sheet1.xml", |xml| {
        let start = xml.find("<oddHeader>").unwrap() + "<oddHeader>".len();
        let end = xml.find("</oddHeader>").unwrap();
        let xml = format!("{}{header}{}", &xml[..start], &xml[end..]);
        let after = "</headerFooter>";
        xml.replace(after, &format!("{after}<rowBreaks>{breaks}</rowBreaks>"))
    });
    let book = zcel_io::load(&from).unwrap().book;
    let sheet = book.first_sheet();
    let setup = book.page_setup(sheet).clone();
    assert_eq!(setup.row_breaks, (1..=5000).collect());
    assert_eq!(setup.header_footer.odd_header.len(), 2 + 20_000 * 8);
    let job = zcel_core::print::print_job(&book, sheet, zcel_core::print::PrintWhat::Sheet);
    assert!(!job[0].pagination.pages.is_empty());
    for ext in ["xlsx", "xlsb"] {
        let to = dir.path().join(format!("saved.{ext}"));
        zcel_io::save_as(&book, sheet, &to, Some(&from)).unwrap();
        let again = zcel_io::load(&to).unwrap().book;
        let again = again.page_setup(again.first_sheet());
        assert_eq!(again.row_breaks, setup.row_breaks, "{ext}");
        assert_eq!(
            again.header_footer.odd_header, setup.header_footer.odd_header,
            "{ext}"
        );
    }
}

/// Excel 365 opens the breaks a file says a PivotTable made as manual
/// ones, which rows inserted move and Remove Page Break takes away, and
/// writes the mark back. One that is not manual it does not write.
#[test]
fn the_mark_of_a_pivot_tables_page_break_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("marked.xlsx");
    with_row_breaks(
        &from,
        r#"<brk id="3" max="16383" man="1" pt="1"/><brk id="6" max="16383" man="1"/><brk id="9" max="16383" pt="1"/><brk id="12" max="16383" man="1" pt="1"/>"#,
    );
    let mut book = zcel_io::load(&from).unwrap().book;
    let sheet = book.first_sheet();
    assert_eq!(book.page_setup(sheet).row_breaks, [3, 6, 12].into());
    book.edit_lines(
        sheet,
        zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 5, 2),
    )
    .unwrap();
    let mut setup = book.page_setup(sheet).clone();
    setup.row_breaks.remove(&14);
    book.set_page_setup(sheet, setup.clone());
    // A break put there since is the user's own.
    setup.row_breaks.insert(14);
    setup.pivot_row_breaks = book.page_setup(sheet).pivot_row_breaks.clone();
    book.set_page_setup(sheet, setup);
    for ext in ["xlsx", "xlsb"] {
        let to = dir.path().join(format!("saved.{ext}"));
        zcel_io::save_as(&book, sheet, &to, Some(&from)).unwrap();
        let again = zcel_io::load(&to).unwrap().book;
        let setup = again.page_setup(again.first_sheet());
        assert_eq!(setup.row_breaks, [3, 8, 14].into(), "{ext}");
        assert_eq!(setup.pivot_row_breaks, [3].into(), "{ext}");
    }
    let sheet = entry(&dir.path().join("saved.xlsx"), "xl/worksheets/sheet1.xml").unwrap();
    assert!(
        sheet.contains(r#"<rowBreaks count="3" manualBreakCount="3"><brk id="3" max="16383" man="1" pt="1"/><brk id="8" max="16383" man="1"/>"#),
        "{sheet}"
    );
}
