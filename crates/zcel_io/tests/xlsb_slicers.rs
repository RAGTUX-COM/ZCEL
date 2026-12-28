//! Slicers and timelines of .xlsb files: what Excel saved in both formats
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

const NAMES: [&str; 6] = [
    "slicers-pivot",
    "slicers-settings",
    "slicers-styles",
    "slicers-table",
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

/// An element with its attributes in order, without names of namespaces,
/// the ids of revisions and what is usual.
fn plain(element: &str) -> String {
    let element = element.split('>').next().unwrap().trim_end_matches('/');
    let name = element.split([' ', '\n']).next().unwrap();
    let name = name.rsplit(':').next().unwrap();
    let mut attrs = Vec::new();
    let mut rest = element.split_once(' ').map_or("", |(_, rest)| rest);
    while let Some((key, after)) = rest.split_once("=\"") {
        let (value, after) = after.split_once('"').unwrap();
        rest = after;
        let key = key.trim();
        let usual = [
            ("sortOrder", "ascending"),
            ("crossFilter", "showItemsWithDataAtTop"),
            ("customListSort", "1"),
            ("showMissing", "1"),
        ];
        if key.starts_with("xmlns")
            || key.starts_with("xr")
            || key == "mc:Ignorable"
            || usual.contains(&(key, value))
        {
            continue;
        }
        // One writes more digits of a number than the other needs.
        let value = if key == "tint" {
            &value[..value.len().min(14)]
        } else {
            value
        };
        attrs.push(format!("{key}={value}"));
    }
    attrs.sort();
    format!("{name} {}", attrs.join(" "))
}

fn elements(xml: &str) -> Vec<String> {
    xml.split('<')
        .skip(1)
        .filter(|e| !e.starts_with(['?', '/']))
        .map(plain)
        .collect()
}

/// All a file has of slicers and timelines: their parts, the styles for
/// them, what names the parts, and their places in the drawings.
fn slicers(path: &Path) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for (name, data) in parts(path) {
        let text = String::from_utf8_lossy(&data).into_owned();
        let own = ["slicer", "timeline"].iter().any(|s| {
            name.starts_with(&format!("xl/{s}s/")) || name.starts_with(&format!("xl/{s}Caches/"))
        });
        let list = if own {
            elements(&text)
        } else if name == "xl/styles.xml" {
            let (_, rest) = text.split_once("<extLst>").unwrap_or_default();
            elements(rest)
        } else if name == "xl/workbook.xml" || name.starts_with("xl/worksheets/sheet") {
            let all = elements(&text).into_iter();
            all.filter(|e| {
                let name = e.split(' ').next().unwrap();
                ["slicer", "slicerCache", "timelineRef", "timelineCacheRef"].contains(&name)
            })
            // The ids are those of a list of its own.
            .map(|e| e.split(' ').next().unwrap().to_owned())
            .collect()
        } else if name.starts_with("xl/drawings/drawing") {
            let all = elements(&text).into_iter();
            all.filter(|e| e.starts_with("slicer ") || e.starts_with("timeslicer "))
                .collect()
        } else if name == "[Content_Types].xml" {
            let mut all: Vec<String> = elements(&text);
            all.retain(|e| e.contains("licer") || e.contains("imeline"));
            all.sort();
            all
        } else {
            continue;
        };
        out.push((name, list));
    }
    out
}

fn assert_alike(ours: &Path, theirs: &Path, what: &str) {
    let (ours, theirs) = (slicers(ours), slicers(theirs));
    let shown = theirs
        .iter()
        .filter(|(name, _)| name.starts_with("xl/slicers/") || name.starts_with("xl/timelines/"));
    assert!(shown.count() > 0, "{what}");
    for (ours, theirs) in ours.iter().zip(&theirs) {
        assert_eq!(ours, theirs, "{what}");
    }
    assert_eq!(ours.len(), theirs.len(), "{what}");
}

/// Slicers and timelines are read from an .xlsb as from the .xlsx Excel
/// made of the same workbook.
#[test]
fn slicers_are_read_as_from_the_other_format() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let from = fixture(&format!("xlsb/{name}.xlsb"));
        let loaded = zcel_io::load(&from).unwrap();
        let said = loaded.report.summary().unwrap_or_default();
        assert!(!said.contains("slicer"), "{name}: {said}");
        assert!(!said.contains("timeline"), "{name}: {said}");
        save_as(&from, &ours);
        save_as(&twin(name), &theirs);
        assert_alike(&ours, &theirs, name);
    }
}

/// And those written into an .xlsb are there when that is read again, with
/// nothing named in the question before the save.
#[test]
fn slicers_come_back_from_a_file_of_this_format() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsb");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        assert_eq!(save_as(&twin(name), &made), Vec::<&str>::new(), "{name}");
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

/// What is in the file `path` of slicers and timelines, by the start of
/// their parts' names, and how many places in its drawings show one.
fn count(path: &Path) -> [usize; 5] {
    let parts = parts(path);
    let of = |start: &str| parts.keys().filter(|n| n.starts_with(start)).count();
    let shown = parts
        .iter()
        .filter(|(name, _)| name.starts_with("xl/drawings/drawing"))
        .map(|(_, data)| {
            let text = String::from_utf8_lossy(data).into_owned();
            elements(&text)
                .iter()
                .filter(|e| e.starts_with("slicer ") || e.starts_with("timeslicer "))
                .count()
        })
        .sum();
    [
        of("xl/slicers/"),
        of("xl/slicerCaches/"),
        of("xl/timelines/"),
        of("xl/timelineCaches/"),
        shown,
    ]
}

/// Slicers and timelines go with the PivotTable they filter when that is
/// left out, and with a cache that is not understood: nothing that led to
/// them stays, and the question names them.
#[test]
fn slicers_go_with_what_they_hang_on() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let made = dir.path().join("a.xlsb");
    changed(&twin("slicers-timelines"), &odd, |name, text| {
        if name.starts_with("xl/pivotTables/pivotTable") {
            return text.replacen("<location ", r#"<location unheardOf="1" "#, 1);
        }
        text
    });
    let left_out = save_as(&odd, &made);
    for what in ["slicers", "timelines"] {
        assert!(left_out.contains(&what), "{left_out:?}");
    }
    assert_eq!(count(&made), [0; 5]);
    assert_eq!(zcel_io::load(&made).unwrap().report.summary(), None);

    // One whose slicers alone are not understood takes its cache along.
    changed(&twin("slicers-table"), &odd, |name, text| {
        if name.starts_with("xl/slicers/") {
            return text.replacen("<slicer ", r#"<slicer unheardOf="1" "#, 1);
        }
        text
    });
    let left_out = save_as(&odd, &made);
    assert_eq!(left_out, ["slicers"]);
    assert_eq!(count(&made), [0; 5]);
    let again = dir.path().join("b.xlsx");
    save_as(&made, &again);
    let workbook = &parts(&again)["xl/workbook.xml"];
    assert!(!String::from_utf8_lossy(workbook).contains("slicerCache"));
}

/// A cache that is not understood takes its slicers, and the others stay.
#[test]
fn other_slicers_stay() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let made = dir.path().join("a.xlsb");
    let from = twin("slicers-settings");
    let before = count(&from);
    assert!(before[1] > 1, "{before:?}");
    changed(&from, &odd, |name, text| {
        if name == "xl/slicerCaches/slicerCache1.xml" {
            return text.replacen("<tabular ", r#"<tabular unheardOf="1" "#, 1);
        }
        text
    });
    assert_eq!(save_as(&odd, &made), ["slicers"]);
    let after = count(&made);
    assert_eq!(after[1], before[1] - 1);
    assert!(after[4] > 0 && after[4] < before[4], "{after:?}");
    assert_eq!(zcel_io::load(&made).unwrap().report.summary(), None);
}
