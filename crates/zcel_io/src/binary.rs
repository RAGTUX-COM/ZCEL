//! The workbooks Excel stores in binary formats, .xlsb and .xls, and those
//! of OpenDocument, .ods, read by turning them into the .xlsx package that
//! says the same, which the package readers then read. So formats, widths,
//! notes, rules and the rest go one way into the book whatever the file, and
//! saving such a book as .xlsx has a package to save into, with the file's
//! charts and pictures.

mod extended;
mod filters;
mod formula;
mod functions;
mod model;
mod ods;
mod older;
mod reader;
mod source;
mod summary;
mod xls;
mod xlsb;
mod xml;

pub(crate) use ods::write as write_ods;
pub(crate) use xls::has_project as xls_has_macros;
pub(crate) use xls::write as write_xls;
pub(crate) use xlsb::write as write_xlsb;

use std::io::Write;

use crate::Error;

/// A workbook of another format as an .xlsx package.
pub(crate) struct Converted {
    pub bytes: Vec<u8>,
    /// What of the file could not be read, as the load report says it.
    pub lost: Vec<&'static str>,
    /// The parts of the file that are damaged, by name: what comes after
    /// the damage is not in the package.
    pub damaged: Vec<String>,
    /// Form controls that are in the package but not as .xlsx has them, so
    /// that they are kept and not drawn.
    pub controls: usize,
}

/// The package that says what the workbook `bytes` does; `None` when they
/// are none of these formats'.
pub(crate) fn convert(bytes: &[u8]) -> Result<Option<Converted>, Error> {
    if let Some(converted) = xls::convert(bytes)? {
        return Ok(Some(converted));
    }
    match xlsb::convert(bytes)? {
        Some(converted) => Ok(Some(converted)),
        None => ods::convert(bytes),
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

    /// Each .xls workbook of the twins, those of Excel 5.0/95 too, with the
    /// name of its stream and what is in it.
    fn old_workbooks() -> impl Iterator<Item = (Vec<u8>, &'static str, Vec<u8>)> {
        let names = [
            "looks", "rules", "formulas", "objects", "controls", "tables",
        ];
        let older = ["looks95", "rules95", "formulas95", "objects95"];
        let older = older.into_iter().chain(["links95", "gone95", "texts95"]);
        let names = names.map(|name| ("twins", name, "/Workbook")).into_iter();
        let pivots = ["pivot-calc-item-formula", "pivot-charts", "pivots-odd"];
        let pivots = pivots.into_iter().chain(["pivots-sources"]);
        names
            .chain(pivots.map(|name| ("xls-pivots", name, "/Workbook")))
            .chain(older.map(|name| ("twins", name, "/Book")))
            .map(|(folder, name, stream)| {
                let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
                let whole = std::fs::read(format!("{fixtures}/{folder}/{name}.xls")).unwrap();
                let mut file = cfb::CompoundFile::open(std::io::Cursor::new(&whole[..])).unwrap();
                let mut data = Vec::new();
                let mut workbook = file.open_stream(stream).unwrap();
                workbook.read_to_end(&mut data).unwrap();
                drop(workbook);
                (whole, stream, data)
            })
    }

    /// The workbook `whole` with `data` for what is in its stream.
    fn with_stream(whole: &[u8], stream: &str, data: &[u8]) -> Vec<u8> {
        let whole = std::io::Cursor::new(whole.to_vec());
        let mut file = cfb::CompoundFile::open(whole).unwrap();
        let mut workbook = file.create_stream(stream).unwrap();
        workbook.write_all(data).unwrap();
        drop(workbook);
        file.flush().unwrap();
        file.into_inner().into_inner()
    }

    /// Those with PivotTables, slicers and timelines, in their own folder.
    const EXCELS: [&str; 7] = [
        "formatted-pivot",
        "pivot-filter2-two-raw",
        "pivots-odd",
        "pivots-ranges",
        "scenarios",
        "slicers-timelines",
        "sorts",
    ];

    fn folder_of(name: &str) -> &'static str {
        if EXCELS.contains(&name) {
            "xlsb"
        } else {
            "twins"
        }
    }

    fn try_it(bytes: &[u8]) {
        if let Ok(Some(package)) = convert(bytes) {
            let _ = crate::read_package(package.bytes, None);
        }
    }

    /// Bytes changed and cut anywhere give another workbook, or an error,
    /// and never a panic.
    #[test]
    fn damaged_binary_parts_are_read_as_far_as_they_go() {
        let mut random = randoms();
        for name in ["looks", "rules", "formulas"].into_iter().chain(EXCELS) {
            let path = format!(
                "{}/tests/fixtures/{}/{name}.xlsb",
                env!("CARGO_MANIFEST_DIR"),
                folder_of(name)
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
                    let _ = crate::read_package(package.bytes, None);
                }
            }
        }
    }

    /// The same of the text in an .ods file, with a word of it put
    /// somewhere else now and then.
    #[test]
    fn damaged_ods_parts_are_read_as_far_as_they_go() {
        let mut random = randoms();
        for name in [
            "looks",
            "rules",
            "formulas",
            "objects",
            "rules-libreoffice",
            "objects-libreoffice",
        ] {
            let path = format!(
                "{}/tests/fixtures/twins/{name}.ods",
                env!("CARGO_MANIFEST_DIR")
            );
            let whole = parts(&std::fs::read(path).unwrap());
            let mut read = 0;
            for round in 0..80 {
                let mut parts = whole.clone();
                for (name, data) in &mut parts {
                    if !name.ends_with(".xml") || data.is_empty() {
                        continue;
                    }
                    for _ in 0..=random(6) {
                        let at = random(data.len());
                        match random(4) {
                            0 => data[at] = b"<>\"'&;:.[]09-"[random(13)],
                            1 => data[at] = random(256) as u8,
                            2 => {
                                let end = (at + random(40)).min(data.len());
                                data.drain(at..end);
                            }
                            _ => {
                                let end = (at + random(200)).min(data.len());
                                let piece = data[at..end].to_vec();
                                let to = random(data.len());
                                data.splice(to..to, piece);
                            }
                        }
                        if data.is_empty() {
                            break;
                        }
                    }
                    if round % 5 == 0 {
                        data.truncate(random(data.len()));
                    }
                }
                let bytes = zip_parts(parts.into_iter()).unwrap();
                if let Ok(Some(package)) = convert(&bytes) {
                    // What is made of it is always a workbook.
                    crate::read_package(package.bytes, None).unwrap();
                    read += 1;
                }
            }
            assert!(read > 25, "{name}: {read}");
        }
    }

    /// A record: its kind and what it holds.
    type Record = (u16, Vec<u8>);

    /// The records of an .xls stream, or with `wide` of an .xlsb part.
    fn records(bytes: &[u8], wide: bool) -> Vec<Record> {
        let mut r = reader::Bytes(bytes);
        let mut next = || {
            let (kind, size) = if wide {
                let mut kind = u16::from(r.u8()?);
                if kind & 0x80 != 0 {
                    kind = kind & 0x7F | u16::from(r.u8()?) << 7;
                }
                let mut size = 0;
                for i in 0..4 {
                    let byte = r.u8()?;
                    size |= usize::from(byte & 0x7F) << (7 * i);
                    if byte & 0x80 == 0 {
                        break;
                    }
                }
                (kind, size)
            } else {
                (r.u16()?, r.u16()?.into())
            };
            Some((kind, r.take(size.min(r.0.len()))?.to_vec()))
        };
        std::iter::from_fn(&mut next).collect()
    }

    /// The bytes of `records`. Those that say where an .xls workbook's
    /// sheets start say where they do now.
    fn put_together(records: &[Record], wide: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let (mut tabs, mut starts, mut depth) = (Vec::new(), Vec::new(), 0);
        for (kind, data) in records {
            if wide {
                if *kind < 0x80 {
                    out.push(*kind as u8);
                } else {
                    out.extend([(kind & 0x7F) as u8 | 0x80, (kind >> 7) as u8]);
                }
                let mut size = data.len();
                while size >= 0x80 {
                    out.push(size as u8 | 0x80);
                    size >>= 7;
                }
                out.push(size as u8);
                out.extend(data);
                continue;
            }
            match kind {
                0x0809 => {
                    if depth == 0 {
                        starts.push(out.len() as u32);
                    }
                    depth += 1;
                }
                0x000A => depth = (depth - 1).max(0),
                0x0085 if data.len() >= 4 => tabs.push(out.len() + 4),
                _ => {}
            }
            let size = data.len().min(8224);
            out.extend(kind.to_le_bytes());
            out.extend((size as u16).to_le_bytes());
            out.extend(&data[..size]);
        }
        for (tab, start) in tabs.into_iter().zip(starts.into_iter().skip(1)) {
            out[tab..tab + 4].copy_from_slice(&start.to_le_bytes());
        }
        out
    }

    /// Records left out, repeated, swapped, cut, made longer or given
    /// another's contents or a number at the edge of what one can be.
    fn rearrange(records: &mut Vec<Record>, random: &mut impl FnMut(usize) -> usize) {
        for _ in 0..=random(8) {
            // Each kind as often as another, however many there are of it.
            let mut kinds: Vec<u16> = records.iter().skip(1).map(|r| r.0).collect();
            kinds.sort_unstable();
            kinds.dedup();
            if kinds.is_empty() {
                return;
            }
            let kind = kinds[random(kinds.len())];
            let places: Vec<usize> = (1..records.len())
                .filter(|&i| records[i].0 == kind)
                .collect();
            let i = places[random(places.len())];
            let other = 1 + random(records.len() - 1);
            match random(8) {
                0 => drop(records.remove(i)),
                1 => {
                    let copies = vec![records[i].clone(); [1, 3, 30][random(3)]];
                    records.splice(i..i, copies);
                }
                2 => records.swap(i, other),
                3 => {
                    let size = random(records[i].1.len() + 1);
                    records[i].1.truncate(size);
                }
                4 => {
                    let more = records[i].1.repeat(random(4));
                    records[i].1.extend(more);
                }
                5 => records[i].1 = records[other].1.clone(),
                _ => {
                    const EDGES: [u32; 7] =
                        [u32::MAX, i32::MAX as u32, 1 << 31, 0xFFFF, 0, 1, 0xF_FFFF];
                    let data = &mut records[i].1;
                    if let Some(last) = data.len().checked_sub(4) {
                        let at = random(last + 1);
                        data[at..at + 4].copy_from_slice(&EDGES[random(7)].to_le_bytes());
                    }
                }
            }
        }
    }

    /// Whole records in an order or with contents Excel does not write are
    /// read, or are an error, and never a panic or a long wait.
    #[test]
    fn rearranged_records_are_read_as_far_as_they_go() {
        let mut random = randoms();
        let started = std::time::Instant::now();
        let names = ["looks", "rules", "formulas", "objects"];
        for name in names.into_iter().chain(EXCELS) {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
            let path = format!("{folder}/{}/{name}.xlsb", folder_of(name));
            let whole = parts(&std::fs::read(path).unwrap());
            for _ in 0..60 {
                let mut parts = whole.clone();
                for (name, data) in &mut parts {
                    if name.ends_with(".bin") && random(2) == 0 {
                        let mut list = records(data, true);
                        rearrange(&mut list, &mut random);
                        *data = put_together(&list, true);
                    }
                }
                try_it(&zip_parts(parts.into_iter()).unwrap());
            }
        }
        for (whole, stream, data) in old_workbooks() {
            let of_stream = records(&data, false);
            assert_eq!(put_together(&of_stream, false), data);
            for _ in 0..60 {
                let mut list = of_stream.clone();
                rearrange(&mut list, &mut random);
                try_it(&with_stream(&whole, stream, &put_together(&list, false)));
            }
        }
        assert!(started.elapsed().as_secs() < 300);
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
    /// without that there is none.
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
        for (whole, stream, data) in old_workbooks() {
            for round in 0..120 {
                let mut data = data.clone();
                for _ in 0..=random(12) {
                    let at = 24 + random(data.len() - 24);
                    data[at] = [0, 0xFF, 0x80, random(256) as u8][random(4)];
                }
                if round % 5 == 0 {
                    data.truncate(24 + random(data.len() - 24));
                }
                try_it(&with_stream(&whole, stream, &data));
            }
        }
    }

    /// Every byte of the records of PivotTables and of their cache turned
    /// around, one at a time, in a small workbook: each `part` of four
    /// takes its share, to run beside the others.
    fn turn_pivot_bytes(part: usize) {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/xls-pivots/pivot-calc-item-formula.xls"
        );
        let whole = std::fs::read(path).unwrap();
        let of_pivots = |kind: u16| {
            matches!(kind, 0x0051 | 0x0052 | 0x00B0..=0x00B6 | 0x00C5..=0x00DC | 0x00E3
                | 0x00F0..=0x00FB | 0x0100 | 0x0122 | 0x01B5 | 0x0802..=0x0810 | 0x0864)
        };
        let mut count = 0;
        for stream in ["/Workbook", "/_SX_DB_CUR/0001"] {
            let mut data = Vec::new();
            let mut file = cfb::CompoundFile::open(std::io::Cursor::new(&whole[..])).unwrap();
            let mut from = file.open_stream(stream).unwrap();
            from.read_to_end(&mut data).unwrap();
            let mut start = 0;
            while let Some(head) = data.get(start..start + 4) {
                let kind = u16::from_le_bytes([head[0], head[1]]);
                let end = start + 4 + usize::from(u16::from_le_bytes([head[2], head[3]]));
                for at in start..end.min(data.len()) {
                    if stream == "/Workbook" && !of_pivots(kind) {
                        break;
                    }
                    count += 1;
                    if count % 4 == part {
                        let mut data = data.clone();
                        data[at] ^= 0xFF;
                        try_it(&with_stream(&whole, stream, &data));
                    }
                }
                start = end;
            }
        }
        assert!(count > 1000, "{count}");
    }

    #[test]
    fn turned_pivot_bytes_are_read_as_far_as_they_go_0() {
        turn_pivot_bytes(0);
    }

    #[test]
    fn turned_pivot_bytes_are_read_as_far_as_they_go_1() {
        turn_pivot_bytes(1);
    }

    #[test]
    fn turned_pivot_bytes_are_read_as_far_as_they_go_2() {
        turn_pivot_bytes(2);
    }

    #[test]
    fn turned_pivot_bytes_are_read_as_far_as_they_go_3() {
        turn_pivot_bytes(3);
    }

    /// Whatever is left of an .xls file is read here or refused.
    #[test]
    fn compound_files_without_a_workbook_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("damaged.xls");
        for (whole, stream, data) in old_workbooks() {
            for data in [&data[..0], &data[..3], &data[2..], &[9; 40]] {
                std::fs::write(&path, with_stream(&whole, stream, data)).unwrap();
                assert!(matches!(crate::load(&path), Err(Error::Corrupt(_))));
            }
            std::fs::write(&path, &whole[..600]).unwrap();
            assert!(matches!(crate::load(&path), Err(Error::Corrupt(_))));
        }
        std::fs::write(&path, "neither the one nor the other").unwrap();
        assert!(matches!(crate::load(&path), Err(Error::Corrupt(_))));
    }
}
