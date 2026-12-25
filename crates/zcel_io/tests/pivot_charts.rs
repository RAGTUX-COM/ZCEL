//! PivotCharts: those Excel made read, followed through refreshes and
//! rearrangements of their tables, and written back; and those made in
//! zcel. The files are `tools/oracle/windows/make-pivot-charts.ps1`'s.
//! With `ZCEL_KEEP_PIVOTS` set to a folder the files saved are left there,
//! for `tools/oracle/windows/open-check.ps1` to open.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{Chart, ChartForm, Datum, Source};
use zcel_core::{Anchor, Book, DrawingId, DrawingKind, Follows, Marker, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    let mut file = zip.by_name(name).unwrap();
    file.read_to_string(&mut out).unwrap();
    out
}

fn charts(book: &Book) -> Vec<(SheetId, DrawingId, Arc<Chart>)> {
    book.sheet_ids()
        .into_iter()
        .flat_map(|s| book.drawings(s).map(move |d| (s, d)))
        .filter_map(|(s, d)| match &d.kind {
            DrawingKind::Chart(c) => Some((s, d.id, c.clone())),
            _ => None,
        })
        .collect()
}

fn chart_on(book: &Book, sheet: &str) -> Arc<Chart> {
    let sheet = book.sheet_by_name(sheet).unwrap();
    let mut all = charts(book).into_iter();
    all.find(|c| c.0 == sheet).unwrap().2
}

fn table(book: &Book, name: &str) -> usize {
    let mut all = book.pivot_tables().iter();
    all.position(|p| p.name == name).unwrap()
}

/// What the series of a chart read, a line each, and their colours.
fn said(chart: &Chart) -> Vec<String> {
    let source = |s: &Option<Source>| -> String {
        let Some(s) = s else {
            return "nothing".to_owned();
        };
        let items: Vec<String> = s
            .cached
            .iter()
            .map(|d| match d {
                Some(Datum::Text(t)) => t.clone(),
                Some(Datum::Number(n)) => n.to_string(),
                None => String::new(),
            })
            .collect();
        format!(
            "{} [{}]",
            s.formula.as_deref().unwrap_or("-"),
            items.join(",")
        )
    };
    let mut out: Vec<String> = chart
        .plots
        .iter()
        .flat_map(|p| p.series.iter().map(move |s| (p, s)))
        .map(|(p, s)| {
            format!(
                "{} {} | {} | {} | {:06X}",
                s.index,
                source(&s.name),
                source(&s.categories),
                source(&s.values),
                chart.drawn_color(p, s)
            )
        })
        .collect();
    if let Some(link) = chart.pivot.as_ref().filter(|l| l.levels.len() > 1) {
        out.push(format!("{:?}", link.levels));
    }
    out
}

fn saved(book: &Book, source: Option<&Path>, name: &str) -> (tempfile::TempDir, PathBuf, Book) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join(name);
    zcel_io::save_as(book, book.first_sheet(), &out, source).unwrap();
    if let Some(keep) = std::env::var_os("ZCEL_KEEP_PIVOTS") {
        std::fs::copy(&out, Path::new(&keep).join(name)).unwrap();
    }
    let again = zcel_io::load(&out).unwrap().book;
    (dir, out, again)
}

const FILES: [&str; 3] = [
    "pivot-charts.xlsx",
    "pivot-charts-changed.xlsx",
    "pivot-charts-collapsed.xlsx",
];

#[test]
fn excels_pivot_charts_are_found_with_their_tables_and_buttons() {
    let book = zcel_io::load(&fixture(FILES[0])).unwrap().book;
    let all = charts(&book);
    assert_eq!(all.len(), 9);
    for (sheet, _, chart) in &all {
        let of = book.pivot_of_chart(chart).expect("its table");
        let of = &book.pivot_tables()[of];
        assert_eq!(of.sheet, *sheet);
        assert_eq!(of.name, format!("T{}", book.sheet_name(*sheet)));
        let link = chart.pivot.as_ref().unwrap();
        let series: usize = chart.plots.iter().map(|p| p.series.len()).sum();
        assert_eq!(link.worn.len(), series, "{}", of.name);
        assert!(link.worn.iter().all(Option::is_some), "{}", of.name);
    }
    let buttons = |sheet| chart_on(&book, sheet).pivot.as_ref().unwrap().buttons;
    assert!(buttons("Column").shown && buttons("Column").filters);
    assert!(!buttons("None").shown);
    assert!(!buttons("Some").filters && !buttons("Some").values && buttons("Some").axis);
    // One whose sheet's and table's names have what formulas quote.
    let book = zcel_io::load(&fixture(FILES[2])).unwrap().book;
    let all = charts(&book);
    assert!(all.iter().all(|c| book.pivot_of_chart(&c.2).is_some()));
}

/// Excel lets a table's name hold `]` and `!`, and a sheet's `!`, and
/// writes both as they are.
#[test]
fn a_table_named_with_what_parts_its_name_from_the_file_is_found() {
    let source = fixture(FILES[0]);
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Column").unwrap();
    book.rename_sheet(sheet, "p'q!6").unwrap();
    let index = table(&book, "TColumn");
    book.arrange_pivot(index, |p| p.name = "i]j!k]l".to_owned());
    let (_dir, out, mut again) = saved(&book, Some(&source), "names.xlsx");
    let chart = chart_on(&again, "p'q!6");
    let found = again.pivot_of_chart(&chart).expect("its table");
    assert_eq!(again.pivot_tables()[found].name, "i]j!k]l");
    // And named anew, the file's name stays and no more.
    again.arrange_pivot(found, |p| p.name = "m]n".to_owned());
    let (_dir, _, last) = saved(&again, Some(&out), "names-again.xlsx");
    let link = chart_on(&last, "p'q!6").pivot.clone().unwrap();
    assert_eq!(link.source, "[pivot-charts.xlsx]p'q!6!m]n");
    assert!(link.table.is_some());
}

#[test]
fn a_refresh_that_changes_nothing_leaves_excels_charts_as_they_are() {
    for file in FILES {
        let source = fixture(file);
        let mut book = zcel_io::load(&source).unwrap().book;
        let before: Vec<_> = charts(&book).iter().map(|c| said(&c.2)).collect();
        for index in 0..book.pivot_tables().len() {
            book.refresh_pivot(index).unwrap();
        }
        let after: Vec<_> = charts(&book).iter().map(|c| said(&c.2)).collect();
        for (after, before) in after.iter().zip(&before) {
            assert_eq!(after, before, "{file}");
        }
        let (_dir, out, _) = saved(&book, Some(&source), file);
        for n in 1..=before.len() {
            let name = format!("xl/charts/chart{n}.xml");
            let (ours, theirs) = (part(&out, &name), part(&source, &name));
            let at = ours.bytes().zip(theirs.bytes()).position(|(a, b)| a != b);
            let at = at.map(|at| (&ours[at.saturating_sub(200)..], &theirs[at..]));
            let short = at.map(|(a, b)| (&a[..a.len().min(500)], &b[..b.len().min(300)]));
            assert_eq!(short, None, "{file} {name}");
            assert_eq!(ours.len(), theirs.len(), "{file} {name}");
        }
    }
}

#[test]
fn a_chart_follows_its_table_as_excels_does() {
    let source = fixture(FILES[0]);
    let mut book = zcel_io::load(&source).unwrap().book;
    let excels = zcel_io::load(&fixture(FILES[1])).unwrap().book;
    let field = |book: &Book, table: usize, name: &str| {
        let fields = &book.pivot_tables()[table].fields;
        fields.iter().position(|f| f.name == name).unwrap()
    };
    // As the script has Excel do: items hidden, a filter set and all of it
    // taken back, then fields moved.
    let column = table(&book, "TColumn");
    let [region, product, quarter] =
        ["Region", "Product", "Quarter"].map(|f| field(&book, column, f));
    let turn = |book: &mut Book, change: &dyn Fn(&mut zcel_core::PivotTable)| {
        book.arrange_pivot(column, |p| change(p));
        book.refresh_pivot(column).unwrap();
        chart_on(book, "Column")
    };
    let chart = turn(&mut book, &|p| {
        p.fields[region].hidden = vec!["North".into()]
    });
    assert!(
        said(&chart)[0].contains("[East,South,West]"),
        "{:?}",
        said(&chart)
    );
    let chart = turn(&mut book, &|p| p.fields[quarter].hidden = vec!["Q3".into()]);
    let names: Vec<_> = said(&chart)
        .iter()
        .map(|s| s.split(" |").next().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 3);
    assert!(names[2].contains("[Q4]"), "{names:?}");
    turn(&mut book, &|p| {
        p.fields.iter_mut().for_each(|f| f.hidden.clear())
    });
    turn(&mut book, &|p| p.cols.clear());
    turn(&mut book, &|p| {
        p.filters.clear();
        p.cols = vec![product];
    });
    let chart = turn(&mut book, &|p| p.rows.clear());
    assert_eq!(said(&chart), said(&chart_on(&excels, "Column")));

    // A series given a colour of its own keeps it as the others go and
    // comes back with it; a field taken off takes it along.
    let some = table(&book, "TSome");
    let quarter = field(&book, some, "Quarter");
    let red = |chart: &Chart| -> Vec<String> {
        said(chart)
            .into_iter()
            .filter(|s| s.ends_with("FF0000"))
            .collect()
    };
    assert_eq!(red(&chart_on(&book, "Some")).len(), 1);
    for hidden in [vec!["Q1".to_owned()], Vec::new(), vec!["Q2".to_owned()]] {
        let gone = hidden == ["Q1"];
        book.arrange_pivot(some, |p| p.fields[quarter].hidden = hidden);
        book.refresh_pivot(some).unwrap();
        let red = red(&chart_on(&book, "Some"));
        assert_eq!(red.len(), usize::from(!gone));
        assert!(gone || red[0].contains("[Q1]"));
    }
    for (name, sheet) in [("TColumn", "Column"), ("TSome", "Some")] {
        if name == "TSome" {
            book.arrange_pivot(some, |p| {
                // Hidden still when the field is back.
                p.fields[quarter].hidden = vec!["Q1".to_owned()];
                p.cols.clear();
            });
            book.refresh_pivot(some).unwrap();
            book.arrange_pivot(some, |p| p.cols = vec![quarter]);
            book.refresh_pivot(some).unwrap();
        }
        assert_eq!(
            said(&chart_on(&book, sheet)),
            said(&chart_on(&excels, sheet))
        );
    }
    let levels = table(&book, "TLevels");
    book.clear_pivot(levels);
    book.refresh_pivot(levels).unwrap();
    assert_eq!(said(&chart_on(&book, "Levels")), Vec::<String>::new());

    // Saved, it is all there again, and a chart Excel has the same.
    let before: Vec<_> = charts(&book).iter().map(|c| said(&c.2)).collect();
    let (_dir, _, mut again) = saved(&book, Some(&source), "followed.xlsx");
    let read: Vec<_> = charts(&again).iter().map(|c| said(&c.2)).collect();
    for (read, before) in read.iter().zip(&before) {
        assert_eq!(read, before);
    }
    for index in 0..again.pivot_tables().len() {
        again.refresh_pivot(index).unwrap();
    }
    let after: Vec<_> = charts(&again).iter().map(|c| said(&c.2)).collect();
    assert_eq!(after, before);
}

#[test]
fn a_chart_made_of_a_table_is_a_pivot_chart_once_saved() {
    let source = fixture(FILES[0]);
    let mut book = zcel_io::load(&source).unwrap().book;
    let both = table(&book, "TBoth");
    let anchor = |row| Anchor::TwoCell {
        from: Marker::new(row, 0, 8, 0),
        to: Marker::new(row + 14, 0, 15, 0),
        follows: Follows::MoveAndSize,
        size: None,
    };
    let sheet = book.pivot_tables()[both].sheet;
    for (n, form) in [ChartForm::ClusteredColumn, ChartForm::Line, ChartForm::Pie]
        .into_iter()
        .enumerate()
    {
        let chart = book.pivot_chart(both, form).unwrap();
        assert_eq!(chart.pivot.as_ref().unwrap().id, 1 + n as u32);
        let kind = DrawingKind::Chart(Arc::new(chart));
        let id = book
            .add_drawing(sheet, anchor(30 + 16 * n as u32), kind, None)
            .unwrap();
        book.settle_pivot_chart(sheet, id);
    }
    let made: Vec<_> = charts(&book).into_iter().filter(|c| c.0 == sheet).collect();
    assert_eq!(made.len(), 4);
    assert_eq!(said(&made[1].2), said(&made[0].2));
    let (_dir, out, again) = saved(&book, Some(&source), "made.xlsx");
    let read: Vec<_> = charts(&again)
        .into_iter()
        .filter(|c| c.0 == sheet)
        .collect();
    assert_eq!(read.len(), 4);
    for (read, made) in read.iter().zip(&made) {
        assert_eq!(said(&read.2), said(&made.2));
        assert_eq!(again.pivot_of_chart(&read.2), Some(table(&again, "TBoth")));
        let (read, made) = (
            read.2.pivot.as_ref().unwrap(),
            made.2.pivot.as_ref().unwrap(),
        );
        assert_eq!((read.id, read.buttons), (made.id, made.buttons));
        assert_eq!(read.worn, made.worn);
    }
    let of = again.pivot_tables()[table(&again, "TBoth")]
        .part
        .clone()
        .unwrap();
    assert!(part(&out, &of).contains(r#"chartFormat="4""#));
}

#[test]
fn a_chart_of_a_table_taken_away_keeps_its_values() {
    let source = fixture(FILES[0]);
    let mut book = zcel_io::load(&source).unwrap().book;
    let index = table(&book, "TColumn");
    let before = said(&chart_on(&book, "Column"));
    let undo = book.pivot_snapshot();
    book.remove_pivot_table(index);
    let chart = chart_on(&book, "Column");
    assert!(chart.pivot.is_none());
    assert!(said(&chart).iter().all(|s| !s.contains('$')));
    assert_eq!(said(&chart).len(), before.len());
    let (_dir, out, again) = saved(&book, Some(&source), "gone.xlsx");
    assert!(chart_on(&again, "Column").pivot.is_none());
    let xml = part(&out, "xl/charts/chart1.xml");
    assert!(
        !xml.contains("pivotSource") && !xml.contains("pivotFmt") && !xml.contains("pivotOptions")
    );
    book.restore_pivots(undo);
    assert_eq!(said(&chart_on(&book, "Column")), before);
}
