//! Protection read from files and written back, password hashes as the
//! file had them; encrypted workbooks refused with their own message.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Book, CellRange, PasswordHash, ProtectedRange, SheetProtection, WorkbookProtection,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/other")).join(name)
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Excel 16.114 protected this file's sheet with "zcel" (formatting
/// cells and inserting rows allowed) and its structure with "book".
#[test]
fn excels_protection_is_read_checked_and_kept() {
    let source = fixture("protected.xlsx");
    let loaded = zcel_io::load(&source).unwrap();
    assert!(
        loaded.report.warnings().is_empty(),
        "{:?}",
        loaded.report.warnings()
    );
    let book = loaded.book;
    let s = book.first_sheet();
    let p = book.active_protection(s).unwrap();
    assert!(p.format_cells && p.insert_rows && !p.delete_rows && !p.edit_objects);
    assert!(p.select_locked_cells);
    let hash = p.password.as_ref().unwrap();
    assert_eq!(hash.verify("zcel"), Some(true), "Excel's SHA-512 hash");
    assert_eq!(hash.verify("Zcel"), Some(false));
    let w = book.workbook_protection().unwrap();
    assert!(w.structure && !w.windows);
    assert_eq!(w.password.as_ref().unwrap().verify("book"), Some(true));

    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("protected.xlsx");
    zcel_io::save_as(&book, s, &saved, Some(&source)).unwrap();
    let element = |xml: &str, name: &str| {
        let start = xml.find(&format!("<{name}")).unwrap();
        xml[start..start + xml[start..].find("/>").unwrap()].to_owned()
    };
    let (before, after) = (
        part(&source, "xl/worksheets/sheet1.xml"),
        part(&saved, "xl/worksheets/sheet1.xml"),
    );
    for attr in [
        "hashValue",
        "saltValue",
        "spinCount=\"100000\"",
        "formatCells=\"0\"",
    ] {
        assert!(element(&after, "sheetProtection").contains(attr), "{attr}");
    }
    let hash_of = |xml: &str| {
        let e = element(xml, "sheetProtection");
        e[e.find("hashValue").unwrap()..]
            .split('"')
            .nth(1)
            .unwrap()
            .to_owned()
    };
    assert_eq!(hash_of(&before), hash_of(&after));
    assert!(part(&saved, "xl/workbook.xml").contains("workbookHashValue=\"KpS4X8Rv"));
    let again = zcel_io::load(&saved).unwrap().book;
    assert_eq!(again.sheet_protection(s), book.sheet_protection(s));
    assert_eq!(again.workbook_protection(), book.workbook_protection());
}

#[test]
fn protection_made_in_a_book_round_trips() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let protection = SheetProtection {
        password: Some(PasswordHash::legacy("test")),
        sort: true,
        auto_filter: true,
        ..SheetProtection::default()
    };
    book.set_sheet_protection(s, Some(protection.clone()));
    let at = |c: &str| c.parse().unwrap();
    let ranges = vec![ProtectedRange {
        name: "Inputs".into(),
        ranges: vec![
            CellRange::new(at("B2"), at("C9")),
            CellRange::single(at("E1")),
        ],
        password: None,
        file_extras: Vec::new(),
        unlocked: false,
    }];
    book.set_protected_ranges(s, ranges.clone());
    let workbook = WorkbookProtection {
        structure: true,
        windows: false,
        password: None,
    };
    book.set_workbook_protection(Some(workbook.clone()));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let sheet = part(&path, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<sheetProtection password="CBEB" sheet="1" objects="1" scenarios="1" sort="0" autoFilter="0"/>"#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<protectedRange sqref="B2:C9 E1" name="Inputs"/>"#));
    let loaded = zcel_io::load(&path).unwrap().book;
    assert_eq!(loaded.sheet_protection(s), Some(&protection));
    assert_eq!(loaded.protected_ranges(s), ranges.as_slice());
    assert_eq!(loaded.workbook_protection(), Some(&workbook));
}

#[test]
fn encrypted_old_and_damaged_files_each_say_what_they_are() {
    // Encrypted with msoffcrypto-tool, password "zcel".
    let encrypted = zcel_io::load(&fixture("encrypted.xlsx")).unwrap_err();
    assert!(
        matches!(encrypted, zcel_io::Error::Encrypted),
        "{encrypted}"
    );
    assert!(encrypted.to_string().contains("password"), "{encrypted}");
    let dir = tempfile::tempdir().unwrap();
    let renamed = dir.path().join("old.xlsx");
    std::fs::copy(fixture("values.xls"), &renamed).unwrap();
    let old = zcel_io::load(&renamed).unwrap_err();
    assert!(matches!(old, zcel_io::Error::LegacyWorkbook), "{old}");
    let damaged = dir.path().join("damaged.xlsx");
    std::fs::write(&damaged, b"not a workbook at all").unwrap();
    let bad = zcel_io::load(&damaged).unwrap_err();
    assert!(matches!(bad, zcel_io::Error::Corrupt(_)), "{bad}");
    // The real .xls still opens.
    assert!(zcel_io::load(&fixture("values.xls")).is_ok());
}
