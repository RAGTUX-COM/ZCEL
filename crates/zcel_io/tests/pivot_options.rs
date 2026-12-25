//! What PivotTable Options sets, against tables Excel 365 made with each
//! setting (`tools/oracle/windows/make-pivot-options.ps1`): the labels it
//! merges, and how it writes each setting into the file. That the cells
//! are Excel's is held by `pivot_layouts_match_excel` in `excel_oracle.rs`.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use zcel_core::{Book, PivotOptions};

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle");
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("pivot-options-") && name.ends_with(".xlsx")
        })
        .collect();
    out.sort();
    assert_eq!(out.len(), 51);
    out
}

fn named(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}

fn merges(book: &Book) -> Vec<String> {
    let sheet = book.pivot_tables()[0].sheet;
    let mut out: Vec<String> = book.merges(sheet).iter().map(ToString::to_string).collect();
    out.sort();
    out
}

fn part(bytes: &[u8], start: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    names.sort();
    let name = names.iter().find(|n| n.starts_with(start)).unwrap();
    let mut out = String::new();
    let mut file = zip.by_name(name).unwrap();
    file.read_to_string(&mut out).unwrap();
    out
}

fn has_records(bytes: &[u8]) -> bool {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    zip.file_names()
        .any(|n| n.unwrap().contains("pivotCacheRecords"))
}

/// The attributes of the first `tag` in `xml`.
fn attrs(xml: &str, tag: &str) -> BTreeMap<String, String> {
    let Some(from) = xml.find(&format!("<{tag} ")) else {
        return BTreeMap::new();
    };
    let rest = &xml[from + tag.len() + 1..];
    let mut out = BTreeMap::new();
    let end = rest.find('>').unwrap();
    for piece in rest[..end].trim_end_matches('/').split("\" ") {
        if let Some((key, value)) = piece.trim().split_once("=\"") {
            out.insert(key.to_owned(), value.trim_end_matches('"').to_owned());
        }
    }
    out
}

/// What of a saved file the options are written as.
fn written(bytes: &[u8]) -> Vec<(String, String)> {
    let table = part(bytes, "xl/pivotTables/pivotTable");
    let cache = part(bytes, "xl/pivotCache/pivotCacheDefinition");
    let mut out = Vec::new();
    let mut take = |of: BTreeMap<String, String>, keys: &[&str]| {
        for key in keys {
            // Excel writes its own escapes in small letters, reading both.
            let value = of
                .get(*key)
                .map(|v| v.replace("_x000D__x000A_", "_x000d__x000a_"));
            out.push(((*key).to_owned(), value.unwrap_or_default()));
        }
    };
    take(
        attrs(&table, "pivotTableDefinition"),
        &[
            "mergeItem",
            "indent",
            "pageOverThenDown",
            "pageWrap",
            "showError",
            "errorCaption",
            "showMissing",
            "missingCaption",
            "preserveFormatting",
            "customListSort",
            "showDataTips",
            "printDrill",
            "itemPrintTitles",
            "fieldPrintTitles",
            "enableDrill",
        ],
    );
    take(
        attrs(&table, "location"),
        &["ref", "rowPageCount", "colPageCount"],
    );
    take(
        attrs(&table, "x14:pivotTableDefinition"),
        &["altText", "altTextSummary"],
    );
    take(
        attrs(&cache, "pivotCacheDefinition"),
        &["saveData", "missingItemsLimit"],
    );
    out
}

/// The tables saved by zcel with their options put back, for
/// `read-pivot-options.ps1` to open in Excel: into `zcel/` of the folder
/// `ZCEL_ORACLE_DIR` names. `plain-` files have the options of a new table
/// and are only opened, `new-` files the table made afresh.
#[test]
#[ignore = "writes files for Excel to check"]
fn write_pivot_options_for_excel() {
    let dir = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let out = dir.join("zcel");
    std::fs::create_dir_all(&out).unwrap();
    for path in fixtures() {
        let mut book = zcel_io::load(&path).unwrap().book;
        let options = book.pivot_tables()[0].options.clone();
        for now in [PivotOptions::default(), options] {
            let plain = now == PivotOptions::default();
            book.arrange_pivot(0, |p| p.options = now);
            book.refresh_pivot(0).unwrap();
            if plain {
                // With a new table's options over Excel's file: a cache
                // that left its records out is to save them again.
                let to = out.join(format!("plain-{}.xlsx", named(&path)));
                zcel_io::save_as(&book, book.first_sheet(), &to, Some(&path)).unwrap();
            }
        }
        let to = out.join(path.file_name().unwrap());
        zcel_io::save_as(&book, book.first_sheet(), &to, Some(&path)).unwrap();
        // And as a table made in zcel, with a cache of its own.
        let mut new = book.remove_pivot_table(0).unwrap();
        (new.part, new.cache_part) = (None, None);
        let index = book.add_pivot_table(new);
        book.refresh_pivot(index).unwrap();
        let to = out.join(format!("new-{}.xlsx", named(&path)));
        zcel_io::save_as(&book, book.first_sheet(), &to, None).unwrap();
    }
}

/// Each table refreshed by zcel has the labels merged that Excel merged.
#[test]
fn labels_are_merged_as_excel_merges_them() {
    let (mut failed, mut merged) = (Vec::new(), 0);
    for path in fixtures() {
        let mut book = zcel_io::load(&path).unwrap().book;
        let excel = merges(&book);
        merged += excel.len();
        book.refresh_pivot(0).unwrap();
        let ours = merges(&book);
        if ours != excel {
            println!("{}:\n  excel {excel:?}\n  zcel  {ours:?}", named(&path));
            failed.push(named(&path));
        }
    }
    assert!(merged > 60, "{merged}");
    assert!(failed.is_empty(), "{failed:?}");
}

/// Each table with its options taken back to a new one's and saved, then
/// given Excel's again: the file says what Excel's said, and opens so.
#[test]
fn options_are_written_as_excel_writes_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for path in fixtures() {
        let name = named(&path);
        let excel = written(&std::fs::read(&path).unwrap());
        let mut book = zcel_io::load(&path).unwrap().book;
        let mut from = path.clone();
        let (options, labels) = {
            let pivot = &book.pivot_tables()[0];
            (pivot.options.clone(), merges(&book))
        };
        let mut put = |book: &mut Book, options: PivotOptions, to: &str| {
            let out = dir.path().join(format!("{name}-{to}.xlsx"));
            book.arrange_pivot(0, |p| p.options = options);
            book.refresh_pivot(0).unwrap();
            zcel_io::save_as(book, book.first_sheet(), &out, Some(&from)).unwrap();
            *book = zcel_io::load(&out).unwrap().book;
            from = out;
            std::fs::read(&from).unwrap()
        };
        let plain = put(&mut book, PivotOptions::default(), "plain");
        assert_eq!(
            book.pivot_tables()[0].options,
            PivotOptions::default(),
            "{name}"
        );
        assert!(merges(&book).is_empty(), "{name}");
        let table = part(&plain, "xl/pivotTables/pivotTable");
        assert!(!table.contains("altText"), "{name}");
        let ours = put(&mut book, options.clone(), "back");
        assert_eq!(book.pivot_tables()[0].options, options, "{name}");
        assert_eq!(merges(&book), labels, "{name}");
        assert!(options.save_data || !has_records(&ours), "{name}");
        let ours = written(&ours);
        for (e, z) in excel.iter().zip(&ours) {
            if e != z {
                println!("{name}: excel {e:?}, zcel {z:?}");
                failed.push(name.clone());
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
