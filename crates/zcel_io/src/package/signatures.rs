//! Digital signatures over a file. They are over the bytes of its parts,
//! so that no file zcel writes can still have them: a save into a signed
//! package takes them out, since a file that claims signatures it broke is
//! one Excel warns of. Whoever opens a signed workbook is told (see
//! `Book::is_signed`), and the application asks before it changes one.
//! zcel does not say whether the signatures are good.
//!
//! The signature of a VBA project is over the project alone, which zcel
//! keeps byte for byte, and stays.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use zip::ZipArchive;

use super::{CONTENT_TYPES, Rels, Tag, Types, local, malformed, rels_part, rewrite_zip};
use super::{Zip, drawings::dir_of, text, zip_error};
use crate::Error;
use crate::encryption::COMPOUND_FILE;

const ROOT_RELS: &str = "_rels/.rels";
/// What every relationship to do with signatures has in its type.
const RELATIONSHIP: &str = "/package/2006/relationships/digital-signature/";
/// And every content type of their parts.
const TYPE: &str = "application/vnd.openxmlformats-package.digital-signature-";
/// The folder Office keeps them in.
const FOLDER: &str = "_xmlsignatures/";
/// Those of an OpenDocument file.
const OPEN_DOCUMENT: &str = "META-INF/documentsignatures.xml";
/// Those of an .xls file: a stream, and since Office 2007 a storage.
const COMPOUND: [&str; 2] = ["/_signatures", "/_xmlsignatures"];

/// Whether the file in `bytes`, not encrypted any more, carries digital
/// signatures.
pub(crate) fn are_in(bytes: &[u8]) -> bool {
    if bytes.starts_with(&COMPOUND_FILE) {
        return cfb::CompoundFile::open(Cursor::new(bytes))
            .is_ok_and(|file| COMPOUND.iter().any(|name| file.exists(name)));
    }
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    let is_theirs = |n: &str| n == OPEN_DOCUMENT || in_folder(n);
    if zip
        .file_names()
        .filter_map(Result::ok)
        .any(|n| is_theirs(&n))
    {
        return true;
    }
    // Another program may keep them anywhere. The list is short, and what
    // is not read whole here is refused where the package is read.
    let mut root = String::new();
    zip.by_name(ROOT_RELS).is_ok_and(|entry| {
        entry.take(1 << 20).read_to_string(&mut root).is_ok() && root.contains(RELATIONSHIP)
    })
}

/// Whether the workbook at `path` carries digital signatures. An
/// encrypted one takes its `password`.
pub fn is_signed(path: &std::path::Path, password: Option<&crate::Password>) -> bool {
    std::fs::read(path).is_ok_and(|bytes| are_in(&crate::encryption::package_of(&bytes, password)))
}

fn in_folder(name: &str) -> bool {
    name.get(..FOLDER.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(FOLDER))
}

/// `package` without the signatures over it; as it is when it has none.
pub(crate) fn without(package: Vec<u8>) -> Result<Vec<u8>, Error> {
    if !are_in(&package) {
        return Ok(package);
    }
    let mut zip: Zip<'_> = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let mut replaced = HashMap::new();
    let mut gone: HashSet<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| in_folder(n))
        .map(|n| n.into_owned())
        .collect();
    let types = text(&mut zip, CONTENT_TYPES)
        .map(|xml| Types::parse(&xml).ok_or_else(|| malformed(CONTENT_TYPES)))
        .transpose()?;
    if let Some(xml) = text(&mut zip, ROOT_RELS) {
        let mut root = Rels::parse(&xml).ok_or_else(|| malformed(ROOT_RELS))?;
        let named = |rels: &Rels, folder: &str| named(rels, folder, types.as_ref());
        // The origin, the signatures it names, and their certificates.
        let mut next = named(&root, "");
        while let Some(part) = next.pop() {
            let rels = text(&mut zip, &rels_part(&part)).and_then(|xml| Rels::parse(&xml));
            if gone.insert(part.clone()) || in_folder(&part) {
                gone.insert(rels_part(&part));
                let new = rels.map(|r| named(&r, dir_of(&part))).unwrap_or_default();
                next.extend(new.into_iter().filter(|n| !gone.contains(n)));
            }
        }
        root.remove(|r| r.kind.contains(RELATIONSHIP));
        replaced.insert(ROOT_RELS.to_owned(), root.to_xml().into_bytes());
    }
    if let Some(mut types) = types {
        types.doc.children.retain(|child| {
            let Some(tag) = Tag::parse(&child.xml) else {
                return true;
            };
            let part = tag.get("PartName").unwrap_or_default();
            let kind = tag.get("ContentType").unwrap_or_default();
            if local(&tag.name) == "Override" && kind.starts_with(TYPE) {
                gone.insert(part.trim_start_matches('/').to_owned());
            }
            !kind.starts_with(TYPE) && !gone.contains(part.trim_start_matches('/'))
        });
        replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    }
    gone.retain(|n| n != CONTENT_TYPES && n != ROOT_RELS);
    replaced.retain(|name, _| !gone.contains(name));
    rewrite_zip(&mut zip, replaced, &gone, Vec::new())
}

/// The parts `rels`, those of a part in `folder`, name as signatures'.
fn named(rels: &Rels, folder: &str, types: Option<&Types>) -> Vec<String> {
    let theirs = |r: &super::Rel| r.kind.contains(RELATIONSHIP) && !r.external;
    let all = rels.all().into_iter().filter(theirs);
    // A part of the workbook is not theirs, whatever names it: one said to
    // be of another type, or one beside the workbook not said to be a
    // signature's.
    let is_theirs = |part: &String| {
        let kind = types.and_then(|types| types.type_of(part));
        match kind.as_deref() {
            Some(kind) if kind.starts_with(TYPE) => true,
            None | Some("application/xml") => !part.starts_with("xl/"),
            Some(_) => in_folder(part),
        }
    };
    all.map(|r| r.part(folder)).filter(is_theirs).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(*name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn rel(id: &str, kind: &str, target: &str) -> String {
        format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#)
    }

    /// Signatures in a folder of another name, one naming a part of the
    /// workbook as its certificate.
    #[test]
    fn signatures_go_wherever_they_are_kept() {
        const KIND: &str = "http://schemas.openxmlformats.org/package/2006/relationships/\
                            digital-signature";
        let root = format!(
            "<Relationships>{}{}</Relationships>",
            rel("rId1", "http://x/officeDocument", "xl/workbook.xml"),
            rel("rId2", &format!("{KIND}/origin"), "signed/origin.sigs")
        );
        let origin = format!(
            "<Relationships>{}</Relationships>",
            rel("rId1", &format!("{KIND}/signature"), "sig1.xml")
        );
        let one = format!(
            "<Relationships>{}{}</Relationships>",
            rel("rId1", &format!("{KIND}/certificate"), "cert.cer"),
            rel("rId2", &format!("{KIND}/certificate"), "../xl/workbook.xml")
        );
        let types = format!(
            r#"<Types><Default Extension="xml" ContentType="application/xml"/><Default Extension="sigs" ContentType="{TYPE}origin"/><Override PartName="/signed/sig1.xml" ContentType="{TYPE}xmlsignature+xml"/><Override PartName="/xl/workbook.xml" ContentType="w"/></Types>"#
        );
        let file = package(&[
            (CONTENT_TYPES, &types),
            (ROOT_RELS, &root),
            ("signed/origin.sigs", ""),
            ("signed/_rels/origin.sigs.rels", &origin),
            ("signed/sig1.xml", "<Signature/>"),
            ("signed/_rels/sig1.xml.rels", &one),
            ("signed/cert.cer", "c"),
            ("xl/workbook.xml", "<workbook/>"),
        ]);
        assert!(are_in(&file));
        let bare = without(file).unwrap();
        assert!(!are_in(&bare));
        let mut zip = ZipArchive::new(Cursor::new(&bare[..])).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(names, [CONTENT_TYPES, ROOT_RELS, "xl/workbook.xml"]);
        let types = text(&mut zip, CONTENT_TYPES).unwrap();
        assert!(!types.contains("digital-signature") && types.contains("/xl/workbook.xml"));
        assert!(!text(&mut zip, ROOT_RELS).unwrap().contains("signature"));
        // Without signatures it is not written again.
        assert_eq!(without(bare.clone()).unwrap(), bare);
    }

    /// Under a password too: the package in the encrypted file is the one
    /// that is signed.
    #[test]
    fn an_encrypted_workbook_is_signed_inside() {
        use crate::{Password, SaveOptions, encryption};
        let folder = tempfile::tempdir().unwrap();
        let key = || Password::new("zcel-test-1".to_owned()).unwrap();
        for extension in ["xlsx", "xlsb"] {
            let path = folder.path().join(format!("signed.{extension}"));
            let mut book = zcel_core::Book::new();
            let sheet = book.first_sheet();
            book.set_input(sheet, zcel_core::CellRef::new(0, 0), "1")
                .unwrap();
            crate::save(&book, sheet, &path).unwrap();
            let plain = std::fs::read(&path).unwrap();
            let mut zip = ZipArchive::new(Cursor::new(&plain[..])).unwrap();
            let signature = vec![("_xmlsignatures/origin.sigs".to_owned(), Vec::new())];
            let signed = rewrite_zip(&mut zip, HashMap::new(), &HashSet::new(), signature);
            let file = encryption::encrypt(&signed.unwrap(), &key()).unwrap();
            std::fs::write(&path, file).unwrap();
            let loaded = crate::load_with_password(&path, Some(&key())).unwrap();
            assert!(loaded.encrypted && loaded.book.is_signed(), "{extension}");
            // Saved with the password taken off, over itself.
            let options = SaveOptions {
                source_password: Some(key()),
                ..SaveOptions::default()
            };
            crate::save_with(&loaded.book, sheet, &path, Some(&path), options).unwrap();
            assert!(!are_in(&std::fs::read(&path).unwrap()), "{extension}");
        }
    }

    #[test]
    fn signatures_of_the_other_formats_are_seen() {
        assert!(are_in(&package(&[(
            OPEN_DOCUMENT,
            "<document-signatures/>"
        )])));
        assert!(!are_in(&package(&[("content.xml", "")])));
        assert!(!are_in(b"plain text"));
        let compound = |streams: &[&str]| {
            let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
            for name in streams {
                file.create_stream(name).unwrap();
            }
            file.into_inner().into_inner()
        };
        assert!(!are_in(&compound(&["/Workbook"])));
        for name in COMPOUND {
            assert!(are_in(&compound(&["/Workbook", name])));
        }
    }
}
