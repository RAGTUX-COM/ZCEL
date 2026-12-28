//! PivotTables and their caches as the elements of a file's parts, to
//! compare one file's with another's.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

/// The parts of a package by their names.
pub fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.insert(name, data);
    }
    out
}

/// Saves `from` as `to` the way the application does, and says what was
/// left out.
pub fn save_as(from: &Path, to: &Path) -> Vec<&'static str> {
    let book = zcel_io::load(from).unwrap().book;
    let sheet = book.first_sheet();
    let made = zcel_io::prepare_with(&book, sheet, to, Some(from), Default::default()).unwrap();
    let left_out = made.left_out().to_vec();
    made.write(to).unwrap();
    left_out
}

/// An element with its attributes in order and without those that say
/// nothing: their usual value, who refreshed the table and when, and the
/// numbers under which one file has what another has under others.
fn plain(node: &str) -> String {
    let name = node.split([' ', '/', '>']).next().unwrap();
    let end = node.trim_end_matches('>');
    let mut attrs = Vec::new();
    let mut rest = &end[name.len()..];
    while let Some((key, after)) = rest.split_once("=\"") {
        let (value, after) = after.split_once('"').unwrap();
        rest = after;
        let key = key.trim();
        let nothing = [
            "refreshedBy",
            "refreshedDate",
            "cacheId",
            "pivotCacheId",
            "dxfId",
            "priority",
            "r:id",
            "mc:Ignorable",
            "altTextSummary",
        ];
        let usual = [("indent", "1"), ("autoFormatId", "1")];
        if nothing.contains(&key)
            || key.starts_with("xmlns")
            || key.starts_with("xr")
            || key.starts_with("apply") && value == "0"
            || usual.contains(&(key, value))
        {
            continue;
        }
        attrs.push(format!("{key}={value}"));
    }
    attrs.sort();
    format!("{name} {}", attrs.join(" "))
}

/// The elements of a part, with what Excel notes for itself left out.
pub fn elements(xml: &[u8]) -> Vec<String> {
    let mut xml = String::from_utf8(xml.to_vec()).unwrap();
    for note in [
        "{9F748A41-CAEA-4470-BF7A-CE61E8FFA7F9}",
        "{F4336242-56EE-4DD3-A5F7-E900642BF6E9}",
        "{747A6164-185A-40DC-8AA5-F01512510D54}",
    ] {
        while let Some(at) = xml.find(note) {
            let start = xml[..at].rfind("<ext ").unwrap();
            let end = at + xml[at..].find("</ext>").unwrap() + 6;
            xml.replace_range(start..end, "");
        }
    }
    let xml = xml
        .replace("<extLst></extLst>", "")
        .replace("_x000d_", "_x000D_")
        .replace("&apos;", "'");
    let mut out: Vec<String> = xml
        .split('<')
        .skip(1)
        .filter(|e| !e.starts_with(['?', '/']))
        .map(plain)
        // What holds the newer settings says nothing itself.
        .filter(|e| !e.starts_with("extLst ") && !e.starts_with("ext "))
        .filter(|e| e != "x14:pivotCacheDefinition " && e != "x14:pivotTableDefinition ")
        .collect();
    // Excel writes the conditional formats of a table in any order.
    let rules: Vec<_> = out
        .split(|e| e.starts_with("conditionalFormat "))
        .map(<[String]>::to_vec)
        .collect();
    if let [first, rest @ ..] = &rules[..]
        && rest.len() > 1
    {
        let mut rest: Vec<String> = rest.concat();
        rest.sort();
        out = first.clone();
        out.extend(rest);
    }
    out
}

/// The PivotTables of a file and their caches, in the order of the tables'
/// names and places.
pub fn pivots(path: &Path) -> Vec<Vec<String>> {
    let parts = parts(path);
    let near = |name: &str, kind: &str| -> Option<String> {
        let (folder, file) = name.rsplit_once('/').unwrap();
        let links = parts.get(&format!("{folder}/_rels/{file}.rels"))?;
        let links = String::from_utf8_lossy(links).into_owned();
        let link = links
            .split("<Relationship ")
            .find(|l| l.contains(&format!("/{kind}\"")))?;
        let target = link.split("Target=\"").nth(1)?.split('"').next()?;
        let file = target.rsplit('/').next()?;
        let folder = "xl/pivotCache";
        Some(format!("{folder}/{file}"))
    };
    let mut out = Vec::new();
    for (name, xml) in &parts {
        if !name.starts_with("xl/pivotTables/pivotTable") {
            continue;
        }
        let cache = near(name, "pivotCacheDefinition").unwrap();
        let mut all = elements(xml);
        all.extend(elements(&parts[&cache]));
        if let Some(records) = near(&cache, "pivotCacheRecords") {
            all.extend(elements(&parts[&records]));
        }
        out.push(all);
    }
    out.sort();
    out
}

pub fn assert_alike(ours: &Path, theirs: &Path, what: &str) {
    let (ours, theirs) = (pivots(ours), pivots(theirs));
    assert!(!theirs.is_empty(), "{what}");
    assert_eq!(ours.len(), theirs.len(), "{what}");
    for (ours, theirs) in ours.iter().zip(&theirs) {
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_eq!(ours, theirs, "{what}");
        }
        assert_eq!(ours.len(), theirs.len(), "{what}");
    }
}

/// `from` with the `change`s made to its parts.
pub fn changed(from: &Path, to: &Path, change: impl Fn(&str, String) -> String) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for (name, data) in parts(from) {
        let data = match String::from_utf8(data) {
            Ok(text) => change(&name, text).into_bytes(),
            Err(kept) => kept.into_bytes(),
        };
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap();
}
