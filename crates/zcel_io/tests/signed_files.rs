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
    sign_in(path, "_xmlsignatures/");
}

/// With them in `folder`, which ends with a slash if it is not the root.
fn sign_in(path: &Path, folder: &str) {
    let mut all = parts(&std::fs::read(path).unwrap());
    put_in(
        &mut all,
        "_rels/.rels",
        "</Relationships>",
        &format!(
            r#"<Relationship Id="rIdSig" Type="{KIND}/origin" Target="{folder}origin.sigs"/>"#
        ),
    );
    let mut types = format!(r#"<Default Extension="sigs" ContentType="{TYPE}-origin"/>"#);
    let mut rels = String::new();
    for n in 1..=2 {
        types += &format!(
            r#"<Override PartName="/{folder}sig{n}.xml" ContentType="{TYPE}-xmlsignature+xml"/>"#
        );
        rels +=
            &format!(r#"<Relationship Id="rId{n}" Type="{KIND}/signature" Target="sig{n}.xml"/>"#);
        all.insert(
            format!("{folder}sig{n}.xml"),
            b"<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"/>".to_vec(),
        );
    }
    put_in(&mut all, "[Content_Types].xml", "</Types>", &types);
    all.insert(format!("{folder}origin.sigs"), Vec::new());
    all.insert(
        format!("{folder}_rels/origin.sigs.rels"),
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

/// An .xls file has them beside its workbook, those of Office 2003 in a
/// stream and later ones in a storage.
#[test]
fn an_older_one_is_seen_and_saved_without() {
    let folder = tempfile::tempdir().unwrap();
    let mut book = book();
    let sheet = book.first_sheet();
    let path = folder.path().join("signed.xls");
    for kept in ["/_signatures", "/_xmlsignatures"] {
        zcel_io::save(&book, sheet, &path).unwrap();
        let mut file = cfb::open_rw(&path).unwrap();
        if kept == "/_signatures" {
            file.create_stream(kept).unwrap();
        } else {
            file.create_storage(kept).unwrap();
            file.create_stream("/_xmlsignatures/1").unwrap();
        }
        file.flush().unwrap();
        drop(file);
        let loaded = zcel_io::load(&path).unwrap();
        assert!(loaded.book.is_signed(), "{kept}");
        assert_eq!(loaded.report.warnings(), [Warning::Signed]);
        book = loaded.book;
        // Whether to go on is asked for the signatures alone.
        let options = zcel_io::SaveOptions::default();
        let made = zcel_io::prepare_with(&book, sheet, &path, Some(&path), options).unwrap();
        assert!(made.left_out().is_empty() && made.damaged().is_empty());
        made.write(&path).unwrap();
        let file = cfb::open(&path).unwrap();
        assert!(!file.exists(kept) && !zcel_io::is_signed(&path, None));
        assert!(!zcel_io::load(&path).unwrap().book.is_signed());
    }
}

/// Another program may keep them anywhere, among the parts of the
/// workbook too. A save takes them, leaves no other part without its
/// type and loses none of the workbook's.
#[test]
fn signatures_go_wherever_they_are_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("signed.xlsx");
    for kept in ["signed/", "docProps/", "", "xl/", "xl/_xmlsignatures/"] {
        let book = book();
        let sheet = book.first_sheet();
        zcel_io::save(&book, sheet, &path).unwrap();
        let had = parts(&std::fs::read(&path).unwrap());
        sign_in(&path, kept);
        let signed = zcel_io::load(&path).unwrap().book;
        assert!(signed.is_signed(), "{kept}");
        zcel_io::save(&signed, sheet, &path).unwrap();
        assert_unsigned(&path);
        let has = parts(&std::fs::read(&path).unwrap());
        assert!(has.keys().eq(had.keys()), "{kept}: {:?}", has.keys());
    }
}

/// A file that names its workbook as a signature loses the claim and not
/// the workbook.
#[test]
fn a_part_of_the_workbook_named_as_a_signature_stays() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("signed.xlsx");
    let book = book();
    let sheet = book.first_sheet();
    zcel_io::save(&book, sheet, &path).unwrap();
    let mut all = parts(&std::fs::read(&path).unwrap());
    let had: Vec<String> = all.keys().cloned().collect();
    let named: String = ["xl/workbook.xml", "docProps/core.xml", "xl/none.xml"]
        .iter()
        .enumerate()
        .map(|(n, part)| {
            format!(r#"<Relationship Id="s{n}" Type="{KIND}/origin" Target="{part}"/>"#)
        })
        .collect();
    put_in(&mut all, "_rels/.rels", "</Relationships>", &named);
    std::fs::write(&path, package(&all)).unwrap();
    let signed = zcel_io::load(&path).unwrap().book;
    zcel_io::save(&signed, sheet, &path).unwrap();
    assert_unsigned(&path);
    let has = parts(&std::fs::read(&path).unwrap());
    assert!(has.keys().eq(&had), "{:?}", has.keys());
    assert!(!zcel_io::load(&path).unwrap().book.is_signed());
}

/// The signature of a VBA project is over the project alone, which is
/// kept as it is.
#[test]
fn macros_keep_their_signature() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("signed.xlsm");
    let book = book();
    let sheet = book.first_sheet();
    zcel_io::save(&book, sheet, &path).unwrap();
    let mut all = parts(&std::fs::read(&path).unwrap());
    let office = "http://schemas.microsoft.com/office/2006/relationships";
    put_in(
        &mut all,
        "[Content_Types].xml",
        "</Types>",
        r#"<Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/><Override PartName="/xl/vbaProjectSignature.bin" ContentType="application/vnd.ms-office.vbaProjectSignature"/>"#,
    );
    put_in(
        &mut all,
        "xl/_rels/workbook.xml.rels",
        "</Relationships>",
        &format!(r#"<Relationship Id="rIdV" Type="{office}/vbaProject" Target="vbaProject.bin"/>"#),
    );
    all.insert("xl/vbaProject.bin".to_owned(), b"macros".to_vec());
    all.insert("xl/vbaProjectSignature.bin".to_owned(), b"theirs".to_vec());
    all.insert(
        "xl/_rels/vbaProject.bin.rels".to_owned(),
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{office}/vbaProjectSignature" Target="vbaProjectSignature.bin"/></Relationships>"#
        )
        .into_bytes(),
    );
    std::fs::write(&path, package(&all)).unwrap();
    sign(&path);
    let signed = zcel_io::load(&path).unwrap().book;
    assert!(signed.is_signed());
    for (extension, keeps) in [("xlsm", true), ("xlsb", true), ("xlsx", false)] {
        let out = folder.path().join(format!("saved.{extension}"));
        zcel_io::save_as(&signed, sheet, &out, Some(&path)).unwrap();
        assert_unsigned(&out);
        let has = parts(&std::fs::read(&out).unwrap());
        let signature = has.get("xl/vbaProjectSignature.bin");
        assert_eq!(
            signature.is_some_and(|s| s == b"theirs"),
            keeps,
            "{extension}"
        );
    }
}
