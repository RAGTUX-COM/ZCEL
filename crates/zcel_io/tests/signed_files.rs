//! Workbooks whose file is digitally signed. No certificate is made or
//! looked for: the signatures here are parts put into a package where
//! Office puts its own, which is what makes a file claim to be signed.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use zcel_core::{Book, CellRef};
use zcel_io::Warning;

const KIND: &str = "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature";
const TYPE: &str = "application/vnd.openxmlformats-package.digital-signature";

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn package(parts: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Puts `new` before the last `end` of a part.
fn put_in(parts: &mut BTreeMap<String, Vec<u8>>, name: &str, end: &str, new: &str) {
    let text = String::from_utf8(parts[name].clone()).unwrap();
    let at = text.rfind(end).unwrap();
    let text = format!("{}{new}{}", &text[..at], &text[at..]);
    parts.insert(name.to_owned(), text.into_bytes());
}

/// The workbook at `path` with two signatures where Office has them.
fn sign(path: &Path) {
    let mut all = parts(&std::fs::read(path).unwrap());
    put_in(
        &mut all,
        "_rels/.rels",
        "</Relationships>",
        &format!(
            r#"<Relationship Id="rIdSig" Type="{KIND}/origin" Target="_xmlsignatures/origin.sigs"/>"#
        ),
    );
    let mut types = format!(r#"<Default Extension="sigs" ContentType="{TYPE}-origin"/>"#);
    let mut rels = String::new();
    for n in 1..=2 {
        types += &format!(
            r#"<Override PartName="/_xmlsignatures/sig{n}.xml" ContentType="{TYPE}-xmlsignature+xml"/>"#
        );
        rels +=
            &format!(r#"<Relationship Id="rId{n}" Type="{KIND}/signature" Target="sig{n}.xml"/>"#);
        all.insert(
            format!("_xmlsignatures/sig{n}.xml"),
            b"<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"/>".to_vec(),
        );
    }
    put_in(&mut all, "[Content_Types].xml", "</Types>", &types);
    all.insert("_xmlsignatures/origin.sigs".to_owned(), Vec::new());
    all.insert(
        "_xmlsignatures/_rels/origin.sigs.rels".to_owned(),
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
        )
        .into_bytes(),
    );
    std::fs::write(path, package(&all)).unwrap();
}

fn book() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    book
}

/// Nothing in the file says it is signed.
fn assert_unsigned(path: &Path) {
    for (name, bytes) in parts(&std::fs::read(path).unwrap()) {
        assert!(!name.contains("signatures"), "{name}");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("digital-signature"), "{name}: {text}");
    }
}

#[test]
fn a_signed_workbook_says_so_and_a_save_has_no_signatures() {
    let folder = tempfile::tempdir().unwrap();
    for extension in ["xlsx", "xlsm", "xlsb"] {
        let path = folder.path().join(format!("signed.{extension}"));
        let mut book = book();
        let sheet = book.first_sheet();
        zcel_io::save(&book, sheet, &path).unwrap();
        assert!(!zcel_io::load(&path).unwrap().book.is_signed());
        sign(&path);
        let signed = std::fs::read(&path).unwrap();

        let loaded = zcel_io::load(&path).unwrap();
        assert!(loaded.book.is_signed(), "{extension}");
        assert_eq!(loaded.report.warnings(), [Warning::Signed]);
        // Reading it leaves the file alone.
        assert_eq!(std::fs::read(&path).unwrap(), signed);

        // Changed or not, saved elsewhere or in place.
        book = loaded.book;
        let copy = folder.path().join(format!("copy.{extension}"));
        zcel_io::save_as(&book, sheet, &copy, Some(&path)).unwrap();
        assert_unsigned(&copy);
        book.set_input(sheet, CellRef::new(0, 0), "2").unwrap();
        zcel_io::save(&book, sheet, &path).unwrap();
        assert_unsigned(&path);
        let again = zcel_io::load(&path).unwrap();
        assert!(!again.book.is_signed() && again.report.is_empty());
        assert_eq!(
            again.book.get(sheet, CellRef::new(0, 0)),
            Some(&zcel_core::CellValue::Number(2.)),
            "{extension}"
        );
    }
}

#[test]
fn an_opendocument_one_is_seen_too() {
    let folder = tempfile::tempdir().unwrap();
    let book = book();
    let sheet = book.first_sheet();
    let path = folder.path().join("signed.ods");
    zcel_io::save(&book, sheet, &path).unwrap();
    let mut all = parts(&std::fs::read(&path).unwrap());
    all.insert(
        "META-INF/documentsignatures.xml".to_owned(),
        b"<document-signatures/>".to_vec(),
    );
    std::fs::write(&path, package(&all)).unwrap();
    let loaded = zcel_io::load(&path).unwrap();
    assert!(loaded.book.is_signed());
    zcel_io::save(&loaded.book, sheet, &path).unwrap();
    assert_unsigned(&path);
    assert!(!zcel_io::load(&path).unwrap().book.is_signed());
}
