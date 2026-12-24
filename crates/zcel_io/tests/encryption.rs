//! Workbooks under a password to open: Excel's open in zcel, and zcel's
//! keep what they hold. That Excel opens zcel's is checked by
//! `write_files_for_excel` and `tools/oracle/windows/make-encrypted.ps1
//! -Check` over what it writes.

use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, CellValue};
use zcel_io::{Error, Password, SaveOptions, load, load_with_password, save_with};

/// Excel's fixtures and their passwords, all made up for them.
fn fixtures() -> Vec<(&'static str, String)> {
    vec![
        ("ascii.xlsx", "zcel-test-1".to_owned()),
        ("one-character.xlsx", "z".to_owned()),
        (
            "non-ascii.xlsx",
            "z\u{e7}el-\u{30c6}\u{30b9}\u{30c8}-\u{1f511}".to_owned(),
        ),
        ("longest.xlsx", "zcel-".repeat(51)),
        ("many-segments.xlsx", "zcel-test-1".to_owned()),
        ("binary.xlsb", "zcel-test-1".to_owned()),
    ]
}

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).join(name)
}

fn password(text: &str) -> Password {
    Password::new(text.to_owned()).unwrap()
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn encrypted_with(text: &str) -> SaveOptions {
    SaveOptions {
        password: Some(password(text)),
        ..Default::default()
    }
}

#[test]
fn excels_encrypted_workbooks_open_with_their_passwords() {
    for (name, key) in fixtures() {
        let path = fixture("encrypted").join(name);
        assert!(matches!(load(&path), Err(Error::Encrypted)), "{name}");
        let wrong = load_with_password(&path, Some(&password("zcel-wrong"))).unwrap_err();
        assert!(matches!(wrong, Error::WrongPassword), "{name}: {wrong}");
        let loaded = load_with_password(&path, Some(&password(&key))).unwrap();
        assert!(loaded.encrypted, "{name}");
        let book = loaded.book;
        let s = book.first_sheet();
        assert_eq!(book.sheet_name(s), "Secret", "{name}");
        assert_eq!(
            book.get(s, at("A1")),
            Some(&CellValue::Text("locked away".into())),
            "{name}"
        );
        assert_eq!(book.get(s, at("B1")), Some(&CellValue::Number(42.)));
        if name == "many-segments.xlsx" {
            assert_eq!(
                book.get(s, at("C6000")),
                Some(&CellValue::Number(18_000.123456789))
            );
        }
    }
    // Written by msoffcrypto-tool.
    let other = fixture("other/encrypted.xlsx");
    assert!(load_with_password(&other, Some(&password("zcel"))).is_ok());
}

/// As Excel does with the same file: it reads what is there, though zcel
/// says it was changed.
#[test]
fn a_workbook_whose_check_fails_opens_with_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("changed.xlsx");
    let key = password("zcel-test-1");
    let mut bytes = std::fs::read(fixture("encrypted/ascii.xlsx")).unwrap();
    let name = b"encryptedHmacValue=\"";
    let at = bytes.windows(name.len()).position(|w| w == name).unwrap() + name.len() + 5;
    bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
    std::fs::write(&path, bytes).unwrap();
    let loaded = load_with_password(&path, Some(&key)).unwrap();
    assert_eq!(loaded.report.warnings(), [zcel_io::Warning::Changed]);
    let book = loaded.book;
    let sheet = book.first_sheet();
    assert_eq!(
        book.get(sheet, CellRef::new(0, 0)),
        Some(&CellValue::Text("locked away".into()))
    );
    // Saved again, it is whole.
    save_with(&book, sheet, &path, None, encrypted_with("zcel-test-1")).unwrap();
    let again = load_with_password(&path, Some(&key)).unwrap();
    assert!(again.report.is_empty());
}

#[test]
fn a_save_under_a_password_opens_with_it_and_keeps_the_files_parts() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("corpus/charts.xlsx");
    let book = load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let first = dir.path().join("first.xlsx");
    save_with(
        &book,
        sheet,
        &first,
        Some(&source),
        encrypted_with("zcel-test-1"),
    )
    .unwrap();
    let bytes = std::fs::read(&first).unwrap();
    assert!(!bytes.starts_with(b"PK"));
    assert!(matches!(load(&first), Err(Error::Encrypted)));
    let again = load_with_password(&first, Some(&password("zcel-test-1"))).unwrap();
    assert!(again.encrypted);
    assert_eq!(again.book.len(sheet), book.len(sheet));

    // Saved in place under a new password: the old one opens the file
    // the charts come from.
    let changed = SaveOptions {
        source_password: Some(password("zcel-test-1")),
        ..encrypted_with("zcel-test-2")
    };
    save_with(&again.book, sheet, &first, None, changed).unwrap();
    assert!(matches!(
        load_with_password(&first, Some(&password("zcel-test-1"))),
        Err(Error::WrongPassword)
    ));
    // And without one.
    let plain = dir.path().join("plain.xlsx");
    let options = SaveOptions {
        source_password: Some(password("zcel-test-2")),
        ..Default::default()
    };
    save_with(&again.book, sheet, &plain, Some(&first), options).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&plain).unwrap()).unwrap();
    assert!(zip.by_name("xl/charts/chart1.xml").is_ok());
    assert!(!load(&plain).unwrap().encrypted);
}

/// The charts and whatever else the book does not model are in the file
/// saved into: when it cannot be opened the save fails, and the file
/// stays as it is.
#[test]
fn a_save_into_a_file_it_cannot_open_fails_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    let source = fixture("encrypted/ascii.xlsx");
    std::fs::copy(&source, &path).unwrap();
    let book = load_with_password(&path, Some(&password("zcel-test-1")))
        .unwrap()
        .book;
    let sheet = book.first_sheet();
    let none = save_with(&book, sheet, &path, None, SaveOptions::default());
    assert!(matches!(none, Err(Error::Encrypted)));
    let wrong = save_with(&book, sheet, &path, None, encrypted_with("zcel-test-2"));
    assert!(matches!(wrong, Err(Error::WrongPassword)));
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&source).unwrap()
    );
    // The password it has opens it without being named as the source's.
    save_with(&book, sheet, &path, None, encrypted_with("zcel-test-1")).unwrap();
}

#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut list = String::new();
    let mut save = |name: &str, key: &str, book: &Book, source: Option<&Path>, options| {
        save_with(book, book.first_sheet(), &out.join(name), source, options).unwrap();
        list += &format!("{name}\t{key}\n");
    };
    // From scratch, one for each password.
    for (name, key) in fixtures() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let rows = if name == "many-segments.xlsx" {
            30_000
        } else {
            3
        };
        let mut inputs = vec![(s, at("A1"), "made by zcel".to_owned())];
        for row in 2..=rows {
            for (col, factor) in [("A", 1.1), ("B", 2.3), ("C", 3.7)] {
                inputs.push((
                    s,
                    at(&format!("{col}{row}")),
                    (row as f64 * factor).to_string(),
                ));
            }
        }
        book.apply(&inputs);
        let name = name.replace(".xlsb", ".xlsx");
        save(
            &format!("new-{name}"),
            &key,
            &book,
            None,
            encrypted_with(&key),
        );
    }
    // Excel's own, saved again into the encrypted file.
    let source = fixture("encrypted/ascii.xlsx");
    let key = password("zcel-test-1");
    let book = load_with_password(&source, Some(&key)).unwrap().book;
    save(
        "again.xlsx",
        "zcel-test-1",
        &book,
        Some(&source),
        encrypted_with("zcel-test-1"),
    );
    // Charts carried over from a plain file.
    let source = fixture("corpus/charts.xlsx");
    let book = load(&source).unwrap().book;
    save(
        "charts.xlsx",
        "zcel-test-1",
        &book,
        Some(&source),
        encrypted_with("zcel-test-1"),
    );
    std::fs::write(out.join("passwords.txt"), list).unwrap();
}

/// What the app asks of a workbook's file it can ask of an encrypted one.
#[test]
fn an_encrypted_files_parts_are_counted_with_its_password() {
    let dir = tempfile::tempdir().unwrap();
    let key = password("zcel-test-1");
    let source = fixture("corpus/macros.xlsm");
    let book = load(&source).unwrap().book;
    let path = dir.path().join("macros.xlsm");
    save_with(
        &book,
        book.first_sheet(),
        &path,
        Some(&source),
        SaveOptions {
            password: Some(key.clone()),
            ..SaveOptions::default()
        },
    )
    .unwrap();
    assert!(zcel_io::file_has_macros(&source, None));
    assert!(zcel_io::file_has_macros(&path, Some(&key)));
    assert!(!zcel_io::file_has_macros(&path, None));
    let bytes = std::fs::read(&path).unwrap();
    assert!(zcel_io::has_macros(&bytes, Some(&key)));
    assert_eq!(
        zcel_io::package_parts(&path, Some(&key)),
        zcel_io::package_parts(&source, None)
    );
}
