//! PivotTables of .xls files: what Excel saved in the format and what it
//! reads of it again (`tools/oracle/windows/make-xls-pivots.ps1`) are read
//! alike, and what zcel writes is read again as it was.

mod alike;

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use alike::{assert_alike, changed, parts, pivots, save_as};
use zcel_core::chart::Chart;
use zcel_core::{Book, CellRef, DrawingKind};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// What Excel saved, and what it read of that.
fn both(name: &str) -> [PathBuf; 2] {
    ["xls", "xls.xlsx"].map(|end| fixture(&format!("xls-pivots/{name}.{end}")))
}

const NAMES: [&str; 10] = [
    "formatted-pivot",
    "pivot-calc-item-formula",
    "pivot-charts",
    "pivot-filter2-two-raw",
    "pivot-group-months",
    "pivot-shared-calcitem",
    "pivots-odd",
    "pivots-protected",
    "pivots-ranges",
    "pivots-sources",
];

/// `from` without the formats of charts' series in its tables: Excel makes
/// those once a chart is changed, and zcel when it reads the file. Nor is
/// there what only zcel sees, that a row for "Values" is left out.
fn bare(from: &Path, to: &Path) {
    changed(from, to, |name, mut text| {
        if name.starts_with("xl/pivotTables/pivotTable") {
            if let Some((before, after)) = text.split_once("<chartFormats") {
                let after = after.split_once("</chartFormats>").unwrap().1;
                text = format!("{before}{after}");
            }
            text = text.replace(r#" chartFormat="1""#, "");
            text = text.replace(r#" hideValuesRow="1""#, "");
            text = text.replace(r#" hier="0""#, r#" hier="-1""#);
        }
        text
    });
}

/// The streams of the caches in an .xls.
fn caches(path: &Path) -> Vec<Vec<u8>> {
    let mut file = cfb::CompoundFile::open(Cursor::new(std::fs::read(path).unwrap())).unwrap();
    let Ok(entries) = file.read_storage("/_SX_DB_CUR") else {
        return Vec::new();
    };
    let names: Vec<_> = entries.map(|e| e.path().to_owned()).collect();
    let mut read = |name: &PathBuf| {
        let mut out = Vec::new();
        file.open_stream(name)
            .unwrap()
            .read_to_end(&mut out)
            .unwrap();
        out
    };
    names.iter().map(&mut read).collect()
}

#[test]
fn tables_are_read_as_excel_reads_them() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        let [old, new] = both(name);
        let said = zcel_io::load(&old).unwrap().report.summary();
        assert!(!said.unwrap_or_default().contains("Pivot"), "{name}");
        save_as(&old, &odd);
        bare(&odd, &ours);
        save_as(&new, &odd);
        bare(&odd, &theirs);
        assert_alike(&ours, &theirs, name);
    }
}

/// And written into an .xls they are there when that is read again, with
/// nothing of them in the question before the save.
#[test]
fn tables_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xls");
    let odd = dir.path().join("odd.xlsx");
    let (ours, theirs) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in NAMES {
        for from in both(name) {
            let lost = save_as(&from, &made);
            let of_tables = lost.iter().find(|what| what.contains("Pivot"));
            assert_eq!(of_tables, None, "{name}");
            save_as(&made, &odd);
            bare(&odd, &ours);
            save_as(&from, &odd);
            bare(&odd, &theirs);
            assert_alike(&ours, &theirs, name);
        }
    }
}

/// One cell changed and the file saved in its place.
#[test]
fn tables_stay_through_a_save_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    let (before, after) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    for name in ["pivot-charts", "pivot-shared-calcitem", "pivots-sources"] {
        std::fs::copy(&both(name)[0], &path).unwrap();
        save_as(&path, &before);
        let count = caches(&path).len();
        for turn in 0..2 {
            let mut book = zcel_io::load(&path).unwrap().book;
            let sheet = book.first_sheet();
            book.set_input(sheet, CellRef::new(90, 20), &format!("{turn}"))
                .unwrap();
            let made = zcel_io::prepare_with(&book, sheet, &path, Some(&path), Default::default())
                .unwrap();
            let lost = made.left_out();
            assert!(!lost.iter().any(|what| what.contains("Pivot")), "{lost:?}");
            made.write(&path).unwrap();
            save_as(&path, &after);
            assert_alike(&after, &before, name);
            // Tables that share a cache go on sharing it.
            assert_eq!(caches(&path).len(), count, "{name}");
        }
    }
    let shared = &both("pivot-shared-calcitem")[1];
    save_as(shared, &path);
    assert_eq!(pivots(shared).len(), 2);
    assert_eq!(caches(&path).len(), 1);
}

/// They are tables as zcel has them, which show the same after they are
/// worked out anew.
#[test]
fn tables_can_be_refreshed() {
    let cells = |book: &Book, i: usize| -> Vec<Option<String>> {
        let table = &book.pivot_tables()[i];
        let (start, end) = (table.range.start, table.range.end);
        (start.row..=end.row)
            .flat_map(|row| (start.col..=end.col).map(move |col| CellRef::new(row, col)))
            .map(|at| book.display(table.sheet, at))
            .collect()
    };
    for name in ["formatted-pivot", "pivot-group-months", "pivots-sources"] {
        let mut book = zcel_io::load(&both(name)[0]).unwrap().book;
        assert!(!book.pivot_tables().is_empty(), "{name}");
        for i in 0..book.pivot_tables().len() {
            // Whole columns have a row of blanks for Excel, and names of a
            // sheet's own are not looked up; so with .xlsx.
            if ["ByColumns", "ByOwn"].contains(&&*book.pivot_tables()[i].name) {
                continue;
            }
            let before = cells(&book, i);
            book.refresh_pivot(i).unwrap();
            assert_eq!(cells(&book, i), before, "{name} {i}");
        }
    }
}

fn charts(book: &Book) -> Vec<Chart> {
    let sheets = book.sheet_ids();
    sheets
        .into_iter()
        .flat_map(|sheet| book.drawings(sheet))
        .filter_map(|drawing| match &drawing.kind {
            DrawingKind::Chart(chart) => Some(Chart::clone(chart)),
            _ => None,
        })
        .collect()
}

/// The charts of PivotTables stay so, and draw the lines of the table and
/// not its totals and headings, which the file keeps as well.
#[test]
fn charts_stay_with_their_tables() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xls");
    let [old, new] = both("pivot-charts");
    save_as(&new, &made);
    let theirs = charts(&zcel_io::load(&new).unwrap().book);
    assert_eq!(theirs.len(), 9);
    for path in [&old, &made] {
        let ours = charts(&zcel_io::load(path).unwrap().book);
        assert_eq!(ours.len(), theirs.len());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            let (a, b) = (ours.pivot.as_ref().unwrap(), theirs.pivot.as_ref().unwrap());
            assert_eq!(a.table, b.table);
            assert_eq!(a.levels, b.levels, "{:?}", a.table);
            assert_eq!(a.buttons.shown, b.buttons.shown);
            let values = |chart: &Chart| -> Vec<_> {
                let series = chart.plots.iter().flat_map(|plot| &plot.series);
                series
                    .map(|s| s.values.as_ref().unwrap().cached.clone())
                    .collect()
            };
            assert_eq!(values(ours), values(theirs), "{:?}", a.table);
        }
    }
}

/// A series keeps its look when what the table shows has changed: the file
/// says it of the series, and the table's own formats are made of that.
#[test]
fn series_of_pivot_charts_have_formats() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xlsx");
    save_as(&both("pivot-charts")[0], &made);
    let book = zcel_io::load(&made).unwrap().book;
    for chart in charts(&book) {
        let link = chart.pivot.unwrap();
        assert!(!link.worn.is_empty());
        assert!(link.worn.iter().all(Option::is_some), "{:?}", link.table);
    }
}

/// What the format has no place for is named, and nothing else.
#[test]
fn what_is_lost_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a.xls");
    let lost = |name: &str| -> Vec<&'static str> { save_as(&fixture(name), &made) };
    assert_eq!(
        lost("excel-oracle/pivot-show-rank-desc.xlsx"),
        [
            "calculations of PivotTables newer than Excel 2007, such as ranks and percentages of a parent"
        ]
    );
    let of_tables = |lost: Vec<&'static str>| -> Vec<&'static str> {
        lost.into_iter().filter(|w| w.contains("Pivot")).collect()
    };
    for name in ["slicers-pivot", "slicers-timeline"] {
        let lost = lost(&format!("excel-oracle/{name}.xlsx"));
        assert!(!lost.is_empty());
        assert_eq!(of_tables(lost), Vec::<&str>::new(), "{name}");
        assert!(!caches(&made).is_empty());
    }
    let gone = "PivotTables, whose cells become plain values";
    let lost = of_tables(lost("xlsb/connection-pivot.xlsx"));
    assert_eq!(lost, [gone]);
    assert!(caches(&made).is_empty());
}

/// A table with something that is not known is left out whole, as is one
/// whose cache has it, and a chart of it is a plain one.
#[test]
fn a_table_that_is_not_understood_is_left_out_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, made) = (dir.path().join("odd.xlsx"), dir.path().join("a.xls"));
    let changes = [
        (
            "xl/pivotTables/",
            "<location ",
            r#"<location unheardOf="1" "#,
        ),
        ("xl/pivotTables/", "</pivotTableDefinition>", ""),
        ("xl/pivotCache/pivotCacheR", "<r>", r#"<r><x v="0"/>"#),
        ("xl/pivotCache/pivotCacheD", "</pivotCacheDefinition>", ""),
    ];
    for (part, old, new) in changes {
        changed(&both("pivot-charts")[1], &odd, |name, text| {
            if name.starts_with(part) && name.ends_with(".xml") {
                return text.replacen(old, new, 1);
            }
            text
        });
        let lost = save_as(&odd, &made);
        for said in [
            "PivotTables, whose cells become plain values",
            "PivotCharts, which become plain charts",
        ] {
            assert!(lost.contains(&said), "{part} {new}: {lost:?}");
        }
        assert!(caches(&made).is_empty());
        let loaded = zcel_io::load(&made).unwrap();
        assert!(loaded.book.pivot_tables().is_empty());
        assert!(charts(&loaded.book).iter().all(|c| c.pivot.is_none()));
        assert_eq!(charts(&loaded.book).len(), 9);
        assert_eq!(loaded.report.summary(), None, "{new}");
    }
}

/// Excel does not open an .xls whose cache has a text of more than 255
/// letters; it leaves the table out, and so does zcel.
#[test]
fn a_cache_with_long_texts_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (long, made) = (dir.path().join("long.xlsx"), dir.path().join("a.xls"));
    let gone = "PivotTables, whose cells become plain values";
    for (letters, is_kept) in [(255, true), (256, false)] {
        let text = format!(r#"<s v="{}"/>"#, "x".repeat(letters));
        changed(&both("formatted-pivot")[1], &long, |name, xml| {
            if !name.starts_with("xl/pivotCache/pivotCacheDefinition") {
                return xml;
            }
            let start = xml.find("<s v=").unwrap();
            let end = start + xml[start..].find("/>").unwrap() + 2;
            format!("{}{text}{}", &xml[..start], &xml[end..])
        });
        let lost = save_as(&long, &made);
        assert_eq!(!lost.contains(&gone), is_kept, "{letters}: {lost:?}");
        assert_eq!(!caches(&made).is_empty(), is_kept);
    }
}

/// The caches of a file cut or changed anywhere: the table is there or it
/// is not, and the cells are in any case.
#[test]
fn damaged_caches_are_read_as_far_as_they_go() {
    let mut seed = 0x9E37_79B9_u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below.max(1)
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    for name in ["pivot-group-months", "pivots-odd", "pivots-ranges"] {
        let whole = std::fs::read(&both(name)[0]).unwrap();
        let caches = caches(&both(name)[0]);
        let attempt = |data: &[u8]| {
            let mut file = cfb::CompoundFile::open(Cursor::new(whole.clone())).unwrap();
            file.create_stream("/_SX_DB_CUR/0001")
                .unwrap()
                .write_all(data)
                .unwrap();
            file.flush().unwrap();
            std::fs::write(&path, file.into_inner().into_inner()).unwrap();
            let book = zcel_io::load(&path).unwrap().book;
            assert!(!book.sheet_ids().is_empty());
        };
        let cache = &caches[0];
        for part in 0..60 {
            attempt(&cache[..cache.len() * part / 60]);
        }
        for _ in 0..150 {
            let mut data = cache.clone();
            for _ in 0..=random(4) {
                let at = random(data.len());
                data[at] = [0, 0xFF, 0x80, random(256) as u8][random(4)];
            }
            attempt(&data);
        }
    }
    // Without any, the cells are left, and that is said.
    let mut file =
        cfb::CompoundFile::open(Cursor::new(std::fs::read(&both("pivots-odd")[0]).unwrap()))
            .unwrap();
    file.remove_storage_all("/_SX_DB_CUR").unwrap();
    file.flush().unwrap();
    std::fs::write(&path, file.into_inner().into_inner()).unwrap();
    let loaded = zcel_io::load(&path).unwrap();
    assert!(loaded.book.pivot_tables().is_empty());
    let said = loaded.report.summary().unwrap_or_default();
    assert!(said.contains("PivotTable"), "{said}");
    assert!(!parts(&both("pivots-odd")[1]).is_empty());
}
