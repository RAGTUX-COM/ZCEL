//! PivotTables of .xlsb files: what Excel saved in both formats
//! (`tools/oracle/windows/make-xlsb-pivots.ps1`) is read alike from both,
//! and what zcel writes as .xlsb is read again as it was.

mod alike;

use std::path::{Path, PathBuf};

use alike::{assert_alike, changed, parts, pivots, save_as};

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
