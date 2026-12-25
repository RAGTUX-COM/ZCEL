//! Formats that are not .xlsx: Excel 97-2003 and binary workbooks saved by
//! Excel from the values corpus file, and an OpenDocument spreadsheet.
//! Cells and formulas come through; saving the first asks for .xlsx.

use std::io::Write;
use std::path::{Path, PathBuf};

use zcel_core::{CellRef, CellValue};

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/other")).join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

#[test]
fn xls_and_xlsb_files_read_like_the_xlsx_they_were_saved_from() {
    let reference = zcel_io::load(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus/values.xlsx"
    )))
    .unwrap()
    .book;
    let sheet = reference.first_sheet();
    let used = reference.used_range(sheet).unwrap();
    for name in ["values.xls", "values.xlsb"] {
        let loaded = zcel_io::load(&fixture(name)).unwrap();
        let ext = name.rsplit('.').next().unwrap();
        let summary = loaded.report.summary().unwrap_or_default();
        assert_eq!(
            summary.contains(&format!(".{ext} format is read only")),
            ext == "xls",
            "{summary}"
        );
        let book = loaded.book;
        let s = book.first_sheet();
        assert_eq!(book.sheet_name(s), reference.sheet_name(sheet), "{name}");
        for (cell, input) in reference.inputs_in(sheet, used) {
            let found = book.input(s, cell);
            // Excel itself drops formulas the old formats cannot hold; only
            // those that came through are compared.
            if input.starts_with('=') && !found.as_ref().is_some_and(|f| f.starts_with('=')) {
                continue;
            }
            assert_eq!(found, Some(input), "{name} {cell}");
            // An .xls file does not say that an array spills, so Excel reads
            // SEQUENCE there as an array of the one cell, with its first
            // value.
            if name == "values.xls" && cell == at("C21") {
                assert_eq!(book.get(s, cell), Some(&CellValue::Number(1.0)));
                continue;
            }
            assert_eq!(
                book.get(s, cell),
                reference.get(sheet, cell),
                "{name} {cell}"
            );
        }
        assert!(book.len(s) <= reference.len(sheet), "{name}");
        assert!(book.len(s) > 10, "{name}");
        // SEQUENCE and FILTER are newer than both formats, which name them
        // as .xlsx does; Excel saved `#VALUE!` for them.
        for cell in ["C21", "C22"] {
            assert_eq!(
                book.is_formula(s, at(cell)),
                reference.is_formula(sheet, at(cell)),
                "{name} {cell}"
            );
        }
        // Saving an .xls is refused; .xlsx and .xlsb work.
        let dir = tempfile::tempdir().unwrap();
        let same = dir.path().join(name);
        let done = zcel_io::save(&book, s, &same);
        if ext == "xls" {
            let err = done.unwrap_err();
            assert!(
                matches!(&err, zcel_io::Error::ReadOnlyFormat(e) if e == ext),
                "{err}"
            );
            assert!(!same.exists());
        } else {
            done.unwrap();
            assert!(zcel_io::load(&same).is_ok());
        }
        zcel_io::save(&book, s, &dir.path().join("copy.xlsx")).unwrap();
    }
}

#[test]
fn an_ods_file_reads_its_cells_and_formulas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("small.ods");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    out.start_file("mimetype", stored).unwrap();
    out.write_all(b"application/vnd.oasis.opendocument.spreadsheet")
        .unwrap();
    let options = zip::write::SimpleFileOptions::default();
    out.start_file("META-INF/manifest.xml", options).unwrap();
    out.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#).unwrap();
    out.start_file("content.xml", options).unwrap();
    out.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="Data"><table:table-row><table:table-cell office:value-type="string"><text:p>Item</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="5"><text:p>5</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>Total</text:p></table:table-cell><table:table-cell table:formula="of:=[.B1]*2" office:value-type="float" office:value="10"><text:p>10</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#).unwrap();
    out.finish().unwrap();

    let loaded = zcel_io::load(&path).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let book = loaded.book;
    let s = book.first_sheet();
    assert_eq!(book.sheet_name(s), "Data");
    assert_eq!(book.get(s, at("A1")), Some(&CellValue::Text("Item".into())));
    assert_eq!(book.get(s, at("B1")), Some(&CellValue::Number(5.)));
    assert_eq!(book.get(s, at("B2")), Some(&CellValue::Number(10.)));
    assert_eq!(book.input(s, at("B2")).as_deref(), Some("=B1*2"));
}
