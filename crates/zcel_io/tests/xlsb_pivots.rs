//! PivotTables of .xlsb files: what Excel saved in both formats
//! (`tools/oracle/windows/make-xlsb-pivots.ps1`) is read alike from both,
//! and what zcel writes as .xlsb is read again as it was.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The .xlsx twin of a file in the folder `xlsb`.
fn twin(name: &str) -> PathBuf {
    let own = fixture(&format!("xlsb/{name}.xlsx"));
    if own.exists() {
        own
    } else {
        fixture(&format!("excel-oracle/{name}.xlsx"))
    }
}

const NAMES: [&str; 14] = [
    "formatted-pivot",
    "pivot-calc-item-formula",
    "pivot-charts",
    "pivot-filter2-two-raw",
    "pivot-group-months",
    "pivot-options-auto-refresh",
    "pivot-shared-calcitem",
    "pivot-show-rank-desc",
    "pivots-odd",
    "pivots-ranges",
    "slicers-pivot",
    "slicers-settings",
    "slicers-timeline",
    "slicers-timelines",
];

fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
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
fn save_as(from: &Path, to: &Path) -> Vec<&'static str> {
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
fn elements(xml: &[u8]) -> Vec<String> {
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
        .filter(|e| e != "x14:pivotCacheDefinition ")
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
fn pivots(path: &Path) -> Vec<Vec<String>> {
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

fn assert_alike(ours: &Path, theirs: &Path, what: &str) {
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

/// A PivotTable is read from an .xlsb as it is from the .xlsx Excel made
/// of the same workbook, with its cache and the records in it.
#[test]
fn tables_are_read_as_from_the_other_format() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let from = fixture(&format!("xlsb/{name}.xlsb"));
        let loaded = zcel_io::load(&from).unwrap();
        let said = loaded.report.summary().unwrap_or_default();
        assert!(!said.contains("PivotTable"), "{name}: {said}");
        save_as(&from, &ours);
        save_as(&twin(name), &theirs);
        assert_alike(&ours, &theirs, name);
    }
}

/// And one written into an .xlsb is there when that is read again, with
/// nothing of it in the question before the save.
#[test]
fn tables_come_back_from_a_file_of_this_format() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsb");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let left_out = save_as(&twin(name), &made);
        let of_tables = left_out.iter().find(|what| what.contains("PivotTable"));
        assert_eq!(of_tables, None, "{name}");
        save_as(&made, &ours);
        save_as(&twin(name), &theirs);
        assert_alike(&ours, &theirs, name);
    }
}

/// `from` with the `change`s made to its parts.
fn changed(from: &Path, to: &Path, change: impl Fn(&str, String) -> String) {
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

/// A table with something this format's writer does not know is left out
/// whole, as is one whose cache has it, and the question names them.
/// Nothing that led to them is left in the file.
#[test]
fn a_table_that_is_not_understood_is_left_out_whole() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let made = dir.path().join("a.xlsb");
    let changes: [(&str, &str, &str); 6] = [
        (
            "xl/pivotTables/pivotTable",
            "<location ",
            r#"<location unheardOf="1" "#,
        ),
        (
            "xl/pivotTables/pivotTable",
            "<rowFields",
            "<newFields/><rowFields",
        ),
        (
            "xl/pivotCache/pivotCacheDefinition",
            "</cacheFields>",
            r#"</cacheFields><cacheHierarchies count="0"/>"#,
        ),
        ("xl/pivotCache/pivotCacheRecords", "<r>", r#"<r><x v="0"/>"#),
        // One that breaks off, or is longer than what is read at once.
        ("xl/pivotTables/pivotTable", "</pivotTableDefinition>", ""),
        (
            "xl/pivotCache/pivotCacheDefinition",
            "</pivotCacheDefinition>",
            "",
        ),
    ];
    for (part, old, new) in changes {
        changed(&twin("pivot-group-months"), &odd, |name, text| {
            if name.starts_with(part) {
                assert!(text.contains(old), "{name}: {old}");
                return text.replacen(old, new, 1);
            }
            text
        });
        let left_out = save_as(&odd, &made);
        assert!(
            left_out.contains(&"PivotTables, whose cells become plain values"),
            "{new}: {left_out:?}"
        );
        let parts = parts(&made);
        assert!(!parts.keys().any(|n| n.starts_with("xl/pivotTables/")));
        for (name, data) in &parts {
            if name.ends_with(".rels") {
                let text = String::from_utf8_lossy(data);
                assert!(!text.contains("pivotTable"), "{name}: {text}");
            }
        }
        let loaded = zcel_io::load(&made).unwrap();
        assert_eq!(loaded.report.summary(), None, "{new}");
    }
}

/// A setting of a version still to come is named, and the table kept.
#[test]
fn settings_that_are_not_known_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let made = dir.path().join("a.xlsb");
    changed(&twin("pivot-group-months"), &odd, |name, text| {
        if name.starts_with("xl/pivotTables/pivotTable") {
            let new = r#"<ext uri="{00000000-0000-0000-0000-000000000001}"/></extLst>"#;
            assert!(text.contains("</extLst>"));
            return text.replacen("</extLst>", new, 1);
        }
        text
    });
    assert_eq!(save_as(&odd, &made), ["some settings of PivotTables"]);
    assert_eq!(pivots(&twin("pivot-group-months")).len(), 1);
    let again = dir.path().join("b.xlsx");
    save_as(&made, &again);
    assert_eq!(pivots(&again).len(), 1);
}

/// A chart of a PivotTable stays one.
#[test]
fn charts_stay_with_their_tables() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsb");
    let charts = |path: &Path| {
        let of_table = |(name, data): &(String, Vec<u8>)| {
            name.starts_with("xl/charts/chart")
                && String::from_utf8_lossy(data).contains("pivotSource>")
        };
        parts(path).into_iter().filter(of_table).count()
    };
    save_as(&twin("pivot-charts"), &made);
    assert!(charts(&made) > 0);
    assert_eq!(charts(&made), charts(&twin("pivot-charts")));

    // The name comes after a `!`, and may have one itself.
    let odd = dir.path().join("odd.xlsx");
    changed(&twin("pivot-charts"), &odd, |name, text| {
        let text = if name.starts_with("xl/pivotTables/pivotTable") {
            text.replacen(" name=\"", " name=\"Sales!", 1)
        } else {
            text
        };
        let Some(at) = text.find("<c:pivotSource>") else {
            return text;
        };
        let at = at + text[at..].find('!').unwrap();
        format!("{}!Sales{}", &text[..at], &text[at..])
    });
    save_as(&odd, &made);
    assert_eq!(charts(&made), charts(&twin("pivot-charts")));
}
