//! What sheets, filters and tables of .xlsb files remember of their
//! sorting, and scenarios: what Excel saved in both formats
//! (`tools/oracle/windows/make-xlsb-sorts.ps1`) is read alike from both,
//! and what zcel writes as .xlsb is read again as it was.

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

/// The elements of sorts and scenarios in a file's sheets and tables, with
/// their attributes in order and without namespaces.
fn remembered(path: &Path) -> Vec<String> {
    let names = [
        "sortState",
        "sortCondition",
        "scenarios",
        "scenario",
        "inputCells",
    ];
    let mut out = Vec::new();
    for (name, data) in parts(path) {
        if !name.starts_with("xl/worksheets/sheet") && !name.starts_with("xl/tables/") {
            continue;
        }
        let text = String::from_utf8(data).unwrap();
        for element in text.split('<') {
            let element = element.split('>').next().unwrap().trim_end_matches('/');
            let (tag, mut rest) = element.split_once(' ').unwrap_or((element, ""));
            let tag = tag.rsplit(':').next().unwrap();
            if !names.contains(&tag) {
                continue;
            }
            let mut attrs = Vec::new();
            while let Some((key, after)) = rest.split_once("=\"") {
                let (value, after) = after.split_once('"').unwrap();
                rest = after;
                if !key.trim().starts_with("xmlns") {
                    attrs.push(format!("{}={value}", key.trim()));
                }
            }
            attrs.sort();
            out.push(format!("{name}: {tag} {}", attrs.join(" ")));
        }
    }
    out
}

const NAMES: [&str; 2] = ["sorts", "scenarios"];

#[test]
fn sorts_and_scenarios_are_read_as_from_the_other_format() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let from = fixture(&format!("{name}.xlsb"));
        let loaded = zcel_io::load(&from).unwrap();
        assert_eq!(loaded.report.summary(), None, "{name}");
        save_as(&from, &ours);
        save_as(&fixture(&format!("{name}.xlsx")), &theirs);
        let there = remembered(&theirs);
        assert!(there.len() > 6, "{name}: {there:?}");
        assert_eq!(remembered(&ours), there, "{name}");
    }
}

#[test]
fn sorts_and_scenarios_come_back_from_a_file_of_this_format() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsb");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let from = fixture(&format!("{name}.xlsx"));
        assert_eq!(save_as(&from, &made), Vec::<&str>::new(), "{name}");
        save_as(&made, &ours);
        save_as(&from, &theirs);
        assert_eq!(remembered(&ours), remembered(&theirs), "{name}");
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

/// What the format cannot say is named before the save, and the rest of
/// the file is as it was.
#[test]
fn what_does_not_fit_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let made = dir.path().join("a.xlsb");
    changed(&fixture("sorts.xlsx"), &odd, |_, text| {
        text.replace(
            r#"iconSet="3TrafficLights1" iconId"#,
            r#"iconSet="9Moons" iconId"#,
        )
    });
    // Said when the file is opened: what is saved is what was read.
    let summary = zcel_io::load(&odd).unwrap().report.summary();
    assert_eq!(
        summary.as_deref(),
        Some("1 filter condition was not understood and left out.")
    );
    assert_eq!(save_as(&odd, &made), Vec::<&str>::new());
    assert_eq!(zcel_io::load(&made).unwrap().report.summary(), None);

    // A value longer than a scenario of this format may have.
    let long = format!(r#"val="{}""#, "x".repeat(300));
    changed(&fixture("scenarios.xlsx"), &odd, |_, text| {
        text.replace(r#"val="abc""#, &long)
    });
    assert_eq!(
        save_as(&odd, &made),
        ["the ends of long values in scenarios"]
    );
    let again = dir.path().join("b.xlsx");
    save_as(&made, &again);
    let left = remembered(&again);
    let scenarios = left.iter().filter(|e| e.contains(": scenario "));
    assert_eq!(scenarios.count(), 4, "{left:?}");
    let cut = format!("val={}", "x".repeat(255));
    assert!(left.iter().any(|e| e.ends_with(&cut)), "{left:?}");

    // One of more cells than Excel's 32, which refuses such a file.
    changed(&fixture("scenarios.xlsx"), &odd, |_, text| {
        let more: String = (1..=33)
            .map(|row| format!(r#"<inputCells r="F{row}" val="1"/>"#))
            .collect();
        match text.find("</scenario>") {
            Some(at) => format!("{}{more}{}", &text[..at], &text[at..]),
            None => text,
        }
    });
    assert_eq!(save_as(&odd, &made), ["some scenarios"]);
}
