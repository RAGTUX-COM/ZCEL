//! The workbooks Excel stores in binary formats, .xlsb and .xls, read by
//! turning them into the .xlsx package that says the same, which the
//! package readers then read. So formats, widths, notes, rules and the
//! rest go one way into the book whatever the file, and saving such a
//! book as .xlsx has a package to save into, with the file's charts and
//! pictures.

mod extended;
mod filters;
mod formula;
mod functions;
mod model;
mod reader;
mod summary;
mod xls;
mod xlsb;

use std::io::Write;

use crate::Error;

/// A binary workbook as an .xlsx package.
pub(crate) struct Converted {
    pub bytes: Vec<u8>,
    /// What of the file could not be read, as the load report says it.
    pub lost: Vec<&'static str>,
    /// Form controls that are in the package but not as .xlsx has them, so
    /// that they are kept and not drawn.
    pub controls: usize,
}

/// The package that says what the binary workbook `bytes` does; `None`
/// when they are not one.
pub(crate) fn convert(bytes: &[u8]) -> Result<Option<Converted>, Error> {
    match xls::convert(bytes)? {
        Some(converted) => Ok(Some(converted)),
        None => xlsb::convert(bytes),
    }
}

/// Metadata whose first entry marks a cell's formula as one that spills.
const DYNAMIC_ARRAYS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#;

/// A zip package of the parts, in their order.
fn zip_parts(parts: impl Iterator<Item = (String, Vec<u8>)>) -> Result<Vec<u8>, Error> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // Read again at once and thrown away: speed before size.
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let failed = |e: zip::result::ZipError| Error::from(std::io::Error::other(e));
    for (name, data) in parts {
        out.start_file(name, options).map_err(failed)?;
        out.write_all(&data)?;
    }
    Ok(out.finish().map_err(failed)?.into_inner())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                (entry.name().unwrap().into_owned(), data)
            })
            .collect()
    }

    /// Numbers that look random and are the same each time.
    fn randoms() -> impl FnMut(usize) -> usize {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        move |below| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below.max(1) as u64) as usize
        }
    }

    /// Bytes changed and cut anywhere give another workbook, or an error,
    /// and never a panic.
    #[test]
    fn damaged_binary_parts_are_read_as_far_as_they_go() {
        let mut random = randoms();
        for name in ["looks", "rules", "formulas"] {
            let path = format!(
                "{}/tests/fixtures/twins/{name}.xlsb",
                env!("CARGO_MANIFEST_DIR")
            );
            let whole = parts(&std::fs::read(path).unwrap());
            for round in 0..150 {
                let mut parts = whole.clone();
                for (name, data) in &mut parts {
                    if !name.ends_with(".bin") || data.is_empty() {
                        continue;
                    }
                    for _ in 0..=random(4) {
                        let at = random(data.len());
                        data[at] = [0, 0xFF, 0x80, random(256) as u8][random(4)];
                    }
                    if round % 5 == 0 {
                        data.truncate(random(data.len()));
                    }
                }
                let bytes = zip_parts(parts.into_iter()).unwrap();
                if let Ok(Some(package)) = convert(&bytes) {
                    let _ = crate::read_package(package.bytes);
                }
            }
        }
    }

    #[test]
    fn form_controls_of_an_xlsb_workbook_are_reported() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/twins/rules.xlsb"
        );
        let mut parts = parts(&std::fs::read(path).unwrap());
        let controls = |parts: &[(String, Vec<u8>)]| {
            let bytes = zip_parts(parts.iter().cloned()).unwrap();
            convert(&bytes).unwrap().unwrap().controls
        };
        assert_eq!(controls(&parts), 0);
        let vml = parts.iter_mut().find(|(n, _)| n.ends_with(".vml")).unwrap();
        let xml = String::from_utf8(vml.1.clone()).unwrap();
        vml.1 = xml
            .replacen("ObjectType=\"Note\"", "ObjectType=\"Checkbox\"", 1)
            .into_bytes();
        assert_eq!(controls(&parts), 1);
    }

    /// Without its relationships the usual part is the workbook, and
    /// without that there is none: calamine, which reads other files, is
    /// not asked, and would panic on this one.
    #[test]
    fn a_workbook_whose_relationships_are_lost_is_still_read_here() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/twins/looks.xlsb"
        );
        let mut parts = parts(&std::fs::read(path).unwrap());
        parts.retain(|(name, _)| name != "_rels/.rels");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lost.xlsb");
        let load = |parts: &[(String, Vec<u8>)]| {
            std::fs::write(&path, zip_parts(parts.iter().cloned()).unwrap()).unwrap();
            crate::load(&path)
        };
        assert!(load(&parts).is_ok());
        for (name, data) in &mut parts {
            if name == "xl/sharedStrings.bin" {
                *data = vec![0x9F, 0x01, 0];
            }
        }
        parts.retain(|(name, _)| name != "xl/workbook.bin");
        assert!(matches!(load(&parts), Err(Error::Corrupt(_))));
    }

    /// The same for the one stream of an .xls workbook.
    #[test]
    fn damaged_xls_records_are_read_as_far_as_they_go() {
        let mut random = randoms();
        for name in ["looks", "rules", "formulas", "objects"] {
            let path = format!(
                "{}/tests/fixtures/twins/{name}.xls",
                env!("CARGO_MANIFEST_DIR")
            );
            let whole = std::fs::read(path).unwrap();
            let open = || cfb::CompoundFile::open(std::io::Cursor::new(whole.clone())).unwrap();
            let mut stream = Vec::new();
            let mut file = open();
            let mut workbook = file.open_stream("/Workbook").unwrap();
            workbook.read_to_end(&mut stream).unwrap();
            for round in 0..300 {
                let mut stream = stream.clone();
                for _ in 0..=random(12) {
                    let at = 24 + random(stream.len() - 24);
                    stream[at] = [0, 0xFF, 0x80, random(256) as u8][random(4)];
                }
                if round % 5 == 0 {
                    stream.truncate(24 + random(stream.len() - 24));
                }
                let mut file = open();
                let mut workbook = file.create_stream("/Workbook").unwrap();
                workbook.write_all(&stream).unwrap();
                drop(workbook);
                file.flush().unwrap();
                if let Ok(Some(package)) = convert(&file.into_inner().into_inner()) {
                    let _ = crate::read_package(package.bytes);
                }
            }
        }
    }
}
