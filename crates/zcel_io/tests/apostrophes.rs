//! The mark of an entry typed after an apostrophe (`quotePrefix`): each cell
//! keeps the one its file gave it, or none, and only typing gives a new one.

use std::io::{Read, Write};
use std::path::Path;

use zcel_core::{Book, CellRange, CellRef, CellValue, NumberFormat, SheetId};
use zcel_io::SaveOptions;

/// Cells with every mix of a mark, a text format and a content: the style,
/// the text, and whether the file marks it.
const CELLS: &[(&str, &str, bool)] = &[
    (
        "A1",
        r#"<c r="A1" s="0" t="inlineStr"><is><t>007</t></is></c>"#,
        false,
    ),
    (
        "A2",
        r#"<c r="A2" s="1" t="inlineStr"><is><t>007</t></is></c>"#,
        true,
    ),
    (
        "A3",
        r#"<c r="A3" s="2" t="inlineStr"><is><t>007</t></is></c>"#,
        false,
    ),
    (
        "A4",
        r#"<c r="A4" s="3" t="inlineStr"><is><t>007</t></is></c>"#,
        true,
    ),
    (
        "A5",
        r#"<c r="A5" s="0" t="inlineStr"><is><t>plain</t></is></c>"#,
        false,
    ),
    (
        "A6",
        r#"<c r="A6" s="1" t="inlineStr"><is><t>plain</t></is></c>"#,
        true,
    ),
    (
        "A7",
        r#"<c r="A7" s="0" t="inlineStr"><is><t>=1+1</t></is></c>"#,
        false,
    ),
    (
        "A8",
        r#"<c r="A8" s="0" t="inlineStr"><is><t>'tis</t></is></c>"#,
        false,
    ),
    (
        "A9",
        r#"<c r="A9" s="1" t="inlineStr"><is><t>'tis</t></is></c>"#,
        true,
    ),
    (
        "A10",
        r#"<c r="A10" s="1" t="inlineStr"><is><r><t>12</t></r><r><rPr><b/></rPr><t>3</t></r></is></c>"#,
        true,
    ),
    (
        "A11",
        r#"<c r="A11" s="0" t="inlineStr"><is><r><t>12</t></r><r><rPr><b/></rPr><t>3</t></r></is></c>"#,
        false,
    ),
    ("A12", r#"<c r="A12" s="1"><v>7</v></c>"#, true),
    ("A13", r#"<c r="A13" s="1"><f>1+1</f><v>2</v></c>"#, true),
    (
        "A14",
        r#"<c r="A14" s="1" t="inlineStr"><is><t></t></is></c>"#,
        true,
    ),
    ("A15", r#"<c r="A15" s="0"><f>1+1</f><v>2</v></c>"#, false),
];

const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1" applyNumberFormat="1"/></cellXfs></styleSheet>"#;

fn write(path: &Path) {
    let rows: String = CELLS
        .iter()
        .enumerate()
        .map(|(i, (_, cell, _))| format!(r#"<row r="{}">{cell}</row>"#, i + 1))
        .collect();
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let package = "http://schemas.openxmlformats.org/package/2006";
    let kinds = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                r#"<Types xmlns="{package}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kinds}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{kinds}.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="{kinds}.styles+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="{package}/relationships"><Relationship Id="rId1" Type="{office}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<workbook xmlns="{main}" xmlns:r="{office}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships xmlns="{package}/relationships"><Relationship Id="rId1" Type="{office}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{office}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        ("xl/styles.xml", STYLES.to_owned()),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"<worksheet xmlns="{main}"><sheetData>{rows}</sheetData></worksheet>"#),
        ),
    ];
    let mut out = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, xml) in parts {
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(xml.as_bytes()).unwrap();
    }
    out.finish().unwrap();
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml
}

/// Whether the cell formats of the file at `path` carry the mark.
fn formats(path: &Path) -> Vec<bool> {
    let styles = part(path, "xl/styles.xml");
    let xfs = styles.split_once("<cellXfs").unwrap().1;
    let xfs = xfs.split_once("</cellXfs>").unwrap().0;
    xfs.split("<xf ")
        .skip(1)
        .map(|xf| xf.contains("quotePrefix=\"1\""))
        .collect()
}

/// Whether the file at `path` marks the cell.
fn marked(path: &Path, cell: &str) -> bool {
    let sheet = part(path, "xl/worksheets/sheet1.xml");
    let Some((_, tag)) = sheet.split_once(&format!("<c r=\"{cell}\"")) else {
        panic!("no {cell} in {sheet}");
    };
    let tag = &tag[..tag.find('>').unwrap()];
    tag.split_once("s=\"").is_some_and(|(_, s)| {
        let xf: usize = s[..s.find('"').unwrap()].parse().unwrap();
        formats(path)[xf]
    })
}

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// A folder, and the file of [`CELLS`] in it, read.
fn opened() -> (tempfile::TempDir, Book, SheetId) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("own.xlsx");
    write(&path);
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    (dir, book, sheet)
}

#[test]
fn a_cells_apostrophe_comes_back_as_the_file_had_it() {
    let (dir, book, sheet) = opened();
    let (own, saved) = (dir.path().join("own.xlsx"), dir.path().join("saved.xlsx"));
    let source = std::fs::read(&own).unwrap();
    let mut wrong = Vec::new();
    for (how, source) in [("into its package", &source[..]), ("fresh", &[])] {
        zcel_io::save_from(&book, sheet, &saved, source, SaveOptions::default()).unwrap();
        for (cell, _, mark) in CELLS {
            if marked(&saved, cell) != *mark {
                wrong.push(format!("{cell} {how}"));
            }
        }
        // Read again it is the same book, which saves the same.
        let again = zcel_io::load(&saved).unwrap().book;
        for (cell, _, mark) in CELLS {
            assert_eq!(again.is_quoted(sheet, at(cell)), *mark, "{cell} {how}");
            assert_eq!(again.get(sheet, at(cell)), book.get(sheet, at(cell)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn saving_again_and_again_adds_no_cell_formats() {
    let (dir, mut book, sheet) = opened();
    let path = dir.path().join("own.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let first = formats(&path).len();
    assert!(first <= 4, "{first} formats of 4");
    for n in 0..4 {
        book.set_input(sheet, at("C1"), &n.to_string()).unwrap();
        zcel_io::save(&book, sheet, &path).unwrap();
        assert_eq!(formats(&path).len(), first, "save {n}");
        book = zcel_io::load(&path).unwrap().book;
    }
}

#[test]
fn an_apostrophe_shows_only_where_there_is_one() {
    let (_dir, book, sheet) = opened();
    let shown = |cell| book.edit_text(sheet, at(cell)).unwrap().into_owned();
    assert_eq!(shown("A1"), "007");
    assert_eq!(shown("A2"), "'007");
    assert_eq!(shown("A3"), "007");
    assert_eq!(shown("A4"), "'007");
    assert_eq!(shown("A6"), "'plain");
    assert_eq!(shown("A7"), "=1+1");
    assert_eq!(shown("A8"), "'tis");
    assert_eq!(shown("A9"), "''tis");
}

#[test]
fn only_an_entry_typed_with_an_apostrophe_gets_the_mark() {
    let (dir, mut book, sheet) = opened();
    book.set_format(
        sheet,
        CellRange::new(at("B4"), at("B5")),
        NumberFormat::new("@"),
    );
    for (cell, input, mark) in [
        ("A1", "'008", true),
        ("A2", "008", false),
        ("A6", "word", false),
        ("B1", "'word", true),
        ("B2", "word", false),
        ("B4", "'007", true),
        ("B6", "'", true),
    ] {
        book.set_input(sheet, at(cell), input).unwrap();
        assert_eq!(book.is_quoted(sheet, at(cell)), mark, "{cell}");
    }
    assert_eq!(
        book.get(sheet, at("B4")),
        Some(&CellValue::Text("007".into()))
    );
    let path = dir.path().join("own.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    for (cell, mark) in [("A1", true), ("A6", false), ("B1", true), ("B4", true)] {
        assert_eq!(marked(&path, cell), mark, "{cell} in the file");
    }
}

#[test]
fn an_undone_edit_brings_back_the_mark_or_its_absence() {
    let (_dir, mut book, sheet) = opened();
    for (cell, _, mark) in CELLS {
        let was = book.get(sheet, at(cell)).cloned();
        let text = book.edit_text(sheet, at(cell)).unwrap().into_owned();
        let undo = book.apply(&[(sheet, at(cell), "other".to_owned())]);
        assert!(!book.is_quoted(sheet, at(cell)));
        book.apply_inputs(&undo);
        assert_eq!(book.is_quoted(sheet, at(cell)), *mark, "{cell}");
        assert_eq!(book.get(sheet, at(cell)), was.as_ref(), "{cell}");
        assert_eq!(book.edit_text(sheet, at(cell)).unwrap(), text, "{cell}");
    }
}
