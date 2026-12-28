//! Phonetic guides, custom views, what a sheet remembers of Consolidate and
//! connections to outside data in .xlsb files: what Excel saved in both
//! formats (`tools/oracle/windows/make-xlsb-sheets.ps1` and
//! `make-xlsb-connections.ps1`) is read alike from both, and what zcel
//! writes as .xlsb is read again as it was.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/xlsb")
        .join(name)
}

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

/// The elements named here with all in them, in the order of their parts:
/// each with its attributes in order, but those that only lead to another
/// part, and with its text.
const WANTED: [&str; 10] = [
    "rPh",
    "phoneticPr",
    "customWorkbookViews",
    "customSheetViews",
    "dataConsolidate",
    "definedNames",
    "connections",
    "queryTable",
    "table",
    "cacheSource",
];

fn wanted(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for (part, data) in parts(path) {
        let Ok(text) = String::from_utf8(data) else {
            continue;
        };
        let mut within: Option<&str> = None;
        for piece in text.split('<').skip(1) {
            let (element, text) = piece.split_once('>').unwrap();
            if let Some(end) = element.strip_prefix('/') {
                within = within.filter(|name| *name != end);
                continue;
            }
            let (tag, mut rest) = element.split_once(' ').unwrap_or((element, ""));
            let tag = tag.trim_end_matches('/');
            if within.is_none() {
                let Some(name) = WANTED.iter().find(|name| **name == tag) else {
                    continue;
                };
                if !element.ends_with('/') {
                    within = Some(name);
                }
            }
            let mut attrs = Vec::new();
            while let Some((key, after)) = rest.split_once("=\"") {
                let (value, after) = after.split_once('"').unwrap();
                let value = value.replace("&apos;", "'");
                rest = after;
                if !key.contains(':') {
                    attrs.push(format!("{}={value}", key.trim()));
                }
            }
            attrs.sort();
            out.push(format!("{part}: {tag} {} {text}", attrs.join(" ")));
        }
    }
    out
}

/// Each file with how many of the elements it has at least.
const FILES: [(&str, usize); 5] = [
    ("guides", 14),
    ("views", 200),
    ("consolidated", 30),
    ("connections", 80),
    ("connection-pivot", 4),
];

#[test]
fn what_sheets_and_connections_say_is_read_as_from_the_other_format() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for (name, least) in FILES {
        let from = fixture(&format!("{name}.xlsb"));
        let loaded = zcel_io::load(&from).unwrap();
        assert_eq!(loaded.report.summary(), None, "{name}");
        assert_eq!(save_as(&from, &ours), Vec::<&str>::new(), "{name}");
        save_as(&fixture(&format!("{name}.xlsx")), &theirs);
        let there = wanted(&theirs);
        assert!(there.len() >= least, "{name}: {}", there.len());
        assert_eq!(wanted(&ours), there, "{name}");
    }
}

#[test]
fn what_sheets_and_connections_say_comes_back_from_a_file_of_this_format() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsb");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for (name, _) in FILES {
        let from = fixture(&format!("{name}.xlsx"));
        assert_eq!(save_as(&from, &made), Vec::<&str>::new(), "{name}");
        assert_eq!(zcel_io::load(&made).unwrap().report.summary(), None);
        save_as(&made, &ours);
        save_as(&from, &theirs);
        assert_eq!(wanted(&ours), wanted(&theirs), "{name}");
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

/// Guides that say again what one before them did cannot be said in this
/// format: their text is kept, and that they are not is named.
#[test]
fn guides_out_of_their_order_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, made) = (dir.path().join("odd.xlsx"), dir.path().join("a.xlsb"));
    let cells = |path: &Path| {
        let book = zcel_io::load(path).unwrap().book;
        let sheet = book.first_sheet();
        let at = |row| book.display(sheet, zcel_core::CellRef::new(row, 0));
        (0..3).map(at).collect::<Vec<_>>()
    };
    changed(&fixture("guides.xlsx"), &odd, |_, text| {
        text.replacen(r#"<rPh sb="0" eb="2">"#, r#"<rPh sb="2" eb="1">"#, 1)
    });
    assert_eq!(save_as(&odd, &made), ["phonetic guides"]);
    assert_eq!(cells(&made), cells(&fixture("guides.xlsx")));
}

/// A connection that says what no record does is left out, by name, and
/// what hangs on it goes too: Excel does not open a file where a query
/// table or a PivotTable names one that is not there.
#[test]
fn what_hangs_on_a_connection_goes_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, made) = (dir.path().join("odd.xlsx"), dir.path().join("a.xlsb"));
    let back = dir.path().join("a.xlsx");
    let odd_store = |from: &str| {
        changed(&fixture(from), &odd, |_, text| {
            text.replace(
                r#"name="store" description"#,
                r#"name="store" odd="1" description"#,
            )
            .replace(r#"name="store" type"#, r#"name="store" odd="1" type"#)
        });
    };
    odd_store("connections.xlsx");
    assert_eq!(save_as(&odd, &made), ["data connections"]);
    assert_eq!(save_as(&made, &back), Vec::<&str>::new());
    let there = wanted(&back);
    let count = |start: &str| there.iter().filter(|w| w.contains(start)).count();
    assert_eq!(count(": connection "), 9);
    assert_eq!(count(": queryTable "), 2);
    assert_eq!(count(": table "), 1);
    assert!(
        !there
            .iter()
            .any(|w| w.contains("tableType") || w.contains("queryTableFieldId"))
    );

    odd_store("connection-pivot.xlsx");
    assert_eq!(
        save_as(&odd, &made),
        [
            "PivotTables, whose cells become plain values",
            "data connections"
        ]
    );
    save_as(&made, &back);
    assert_eq!(wanted(&back), Vec::<String>::new());
}

/// A parameter from a cell that cannot be said is asked for, and named.
#[test]
fn a_parameter_without_its_cell_is_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, made) = (dir.path().join("odd.xlsx"), dir.path().join("a.xlsb"));
    let back = dir.path().join("a.xlsx");
    changed(&fixture("connections.xlsx"), &odd, |_, text| {
        text.replace(r#"cell="Page!$B$2""#, r#"cell="Page!$B$2+(""#)
    });
    assert_eq!(
        save_as(&odd, &made),
        ["some parameters of data connections"]
    );
    save_as(&made, &back);
    let there = wanted(&back);
    let mut asked = there.iter().filter(|w| w.contains("name=where"));
    assert!(asked.next().is_some_and(|w| !w.contains("parameterType")));
}
