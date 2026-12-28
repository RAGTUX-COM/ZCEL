//! Formulas come back from a save as their file wrote them, in every
//! fixture: the text, and whether it is entered over a block. Whether a
//! formula is marked as a dynamic array is not compared: other programs mark
//! ones that Excel, and zcel, write plainly, and what the mark means is in
//! what zcel reads, which is.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_io::SaveOptions;

/// The formula cells of one worksheet part, `t="shared"` ones as plain
/// where the text stands and not at all where it does not.
fn formulas(xml: &str) -> BTreeMap<String, String> {
    let mut reader = Reader::from_str(xml);
    let (mut out, mut cell, mut dynamic) = (BTreeMap::new(), String::new(), false);
    let mut text: Option<String> = None;
    let mut kind = "";
    let mut in_cell = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "c" => {
                let get = |key| e.try_get_attribute(key).unwrap();
                cell = get("r").map_or_else(String::new, |r| r.value.to_string());
                dynamic = get("cm").is_some();
                in_cell = true;
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "c" => in_cell = false,
            Ok(Event::Start(e)) if in_cell && e.local_name().as_ref() == "f" => {
                let t = e.try_get_attribute("t").unwrap();
                kind = match t.as_ref().map(|t| t.value.as_ref()) {
                    Some("array") if dynamic => "dynamic ",
                    Some("array") => "block ",
                    Some("dataTable") => "table ",
                    _ => "",
                };
                text = Some(String::new());
            }
            Ok(Event::Text(t)) => {
                if let Some(text) = &mut text {
                    text.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(text) = &mut text {
                    text.push_str(&format!("&{};", &*r));
                }
            }
            Ok(Event::End(e)) if in_cell && e.local_name().as_ref() == "f" => {
                let text = text.take().unwrap_or_default();
                if !text.is_empty() {
                    out.insert(cell.clone(), format!("{kind}{text}"));
                }
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// The formulas of each worksheet of a package, by the sheet's place.
fn package(bytes: &[u8]) -> Vec<BTreeMap<String, String>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut part = |name: &str| {
        let mut xml = String::new();
        let read = zip.by_name(name).ok()?.read_to_string(&mut xml);
        read.ok().map(|_| xml)
    };
    (1..200)
        .map_while(|n| part(&format!("xl/worksheets/sheet{n}.xml")))
        .map(|xml| formulas(&xml))
        .collect()
}

/// Formula text without what may be written either way: brackets round an
/// array constant, quotes round a workbook's number, and an `@` over the
/// whole of a formula that Excel puts there itself.
fn plain(text: &str) -> String {
    let text = text.trim_start_matches("dynamic ");
    let text = text.replace("({", "{").replace("})", "}");
    let text = match text.strip_prefix("_xlfn.SINGLE(INDEX(") {
        Some(rest) if rest.ends_with(",0))") => format!("INDEX({}", &rest[..rest.len() - 1]),
        _ => text,
    };
    let quoted = text.replace('\'', "");
    if text.contains("'[") { quoted } else { text }
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "xlsx" || e == "xlsm") {
            out.push(path);
        }
    }
}

#[test]
fn a_save_writes_formulas_as_the_file_had_them() {
    let mut all = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut all,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut changed = Vec::new();
    let mut compared = 0;
    for path in all {
        let source = std::fs::read(&path).unwrap();
        let (true, Ok(loaded)) = (source.starts_with(b"PK"), zcel_io::load(&path)) else {
            continue;
        };
        let to = dir.path().join("saved.xlsx");
        let first = loaded.book.first_sheet();
        zcel_io::save_from(&loaded.book, first, &to, &source, SaveOptions::default()).unwrap();
        let after = package(&std::fs::read(&to).unwrap());
        for (n, (before, after)) in package(&source).iter().zip(&after).enumerate() {
            for (at, was) in before {
                // A formula now shared with its neighbours has no text.
                let Some(is) = after.get(at) else {
                    continue;
                };
                compared += 1;
                let file = path.file_name().unwrap().to_string_lossy();
                // A name spelt like a variable beside it is written with a
                // sheet, `Sheet1!Neu`, which Excel reads as the same name.
                let is = &match &*file {
                    "variables.xlsx" => is.replace(&format!("Sheet{}!", n + 1), ""),
                    _ => is.clone(),
                };
                let was = &match &*file {
                    "variables.xlsx" => was.replace(&format!("Sheet{}!", n + 1), ""),
                    _ => was.clone(),
                };
                if plain(is) != plain(was) {
                    changed.push(format!("{file} {} {at}\n  {was}\n  {is}", n + 1));
                }
            }
        }
    }
    assert!(compared > 2000, "{compared}");
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// Formulas from before dynamic arrays, with what Excel 365 shows for them:
/// the `@` is shown and not written, and one in the operand of another does
/// not spoil the file.
#[test]
fn formulas_from_before_dynamic_arrays_go_back_as_they_were() {
    let formulas = [
        (
            "INDEX(A1:A5,MATCH(2,A1:A5,0))",
            "=INDEX(A1:A5,MATCH(2,A1:A5,0))",
        ),
        ("INDEX(A1:A5,B1)", "=@INDEX(A1:A5,B1)"),
        ("ROW()*2", "=ROW()*2"),
        ("DATE(2026,1,2)", "=DATE(2026,1,2)"),
        ("TRANSPOSE(A1:A3)", "=@TRANSPOSE(@A1:A3)"),
        ("IF(A1:A3&gt;1,A1:A3,2)", "=@IF(@A1:A3>1,A1:A3,2)"),
        ("_xlfn.SEQUENCE(3)", "=@SEQUENCE(3)"),
        ("_xlfn.IFS(A1&gt;5,1,TRUE,2)", "=@IFS(A1>5,1,TRUE,2)"),
        ("A1:A3 1:1", "=@(A1:A3 1:1)"),
    ];
    let dir = tempfile::tempdir().unwrap();
    let book = zcel_core::Book::new();
    let s = book.first_sheet();
    let from = dir.path().join("from.xlsx");
    zcel_io::save(&book, s, &from).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(bytes).unwrap();
            let rows: String = (1..)
                .zip(formulas)
                .map(|(r, (f, _))| {
                    format!(r#"<row r="{r}"><c r="E{r}"><f>{f}</f><v>1</v></c></row>"#)
                })
                .collect();
            let (start, end) = xml.split_once("<sheetData/>").unwrap();
            bytes = format!("{start}<sheetData>{rows}</sheetData>{end}").into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    std::fs::write(&from, out.finish().unwrap().into_inner()).unwrap();

    let source = std::fs::read(&from).unwrap();
    // The cells say no format, so theirs is General, also for a date.
    let book = zcel_io::load(&from).unwrap().book;
    let s = book.first_sheet();
    for (r, (_, shown)) in (0..).zip(formulas) {
        let input = book.input(s, zcel_core::CellRef::new(r, 4));
        assert_eq!(input.as_deref(), Some(shown));
        assert_eq!(book.format_at(s, zcel_core::CellRef::new(r, 4)), None);
    }
    let to = dir.path().join("to.xlsx");
    zcel_io::save_from(&book, s, &to, &source, SaveOptions::default()).unwrap();
    assert_eq!(package(&std::fs::read(&to).unwrap()), package(&source));
}
