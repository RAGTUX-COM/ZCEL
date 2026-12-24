//! Chart sheets through a load and a save. `chart-sheets.xlsx` is Excel's
//! (`tools/oracle/windows/make-chart-sheets.ps1`): Chart1 made of the
//! selection, Moved an embedded chart moved to a sheet of its own, with a
//! red tab, and Sheet1 their data.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::{Chart, ChartType, LegendPos};
use zcel_core::print::Orientation;
use zcel_core::{Book, CellRange, CellRef, Color, DrawingKind, SheetId};

fn excels() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-sheets.xlsx")
}

fn text(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap_or_else(|_| panic!("no {name}"))
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn names(path: &Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| zip.name_for_index(i).unwrap().unwrap().to_string())
        .collect()
}

fn chart(book: &Book, sheet: SheetId) -> &Chart {
    match &book.sheet_chart(sheet).expect("a chart").kind {
        DrawingKind::Chart(chart) => chart,
        _ => unreachable!(),
    }
}

#[test]
fn excels_chart_sheets_are_read_and_stay_as_they_were() {
    let loaded = zcel_io::load(&excels()).unwrap();
    let book = loaded.book;
    let ids = book.sheet_ids();
    assert_eq!(
        ids.iter()
            .map(|s| (book.sheet_name(*s), book.is_chart_sheet(*s)))
            .collect::<Vec<_>>(),
        [("Chart1", true), ("Moved", true), ("Sheet1", false)]
    );
    for sheet in &ids[..2] {
        let data = book.chart_data(*sheet, chart(&book, *sheet));
        assert_eq!(data.plots[0].len(), 2);
        assert_eq!(book.page_setup(*sheet).orientation, Orientation::Landscape);
    }
    assert_eq!(book.tab_color(ids[1]).map(|c| c.to_rgb()), Some(0xFF0000));
    assert!(book.sheet_chart(ids[2]).is_none());

    // Saved with the same sheet in front, not a byte of them changes.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("kept.xlsx");
    std::fs::copy(excels(), &out).unwrap();
    zcel_io::save(&book, ids[1], &out).unwrap();
    for name in names(&excels()) {
        if ["xl/chartsheets/", "xl/charts/", "xl/drawings/"]
            .iter()
            .any(|dir| name.starts_with(dir))
        {
            assert_eq!(text(&out, &name), text(&excels(), &name), "{name}");
        }
    }
}

#[test]
fn a_files_chart_sheets_take_what_is_changed_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("edited.xlsx");
    std::fs::copy(excels(), &out).unwrap();
    let mut book = zcel_io::load(&out).unwrap().book;
    let ids = book.sheet_ids();
    book.set_tab_color(ids[0], Some(Color::rgb(0x00B050)));
    book.set_tab_color(ids[1], None);
    let mut setup = book.page_setup(ids[1]).clone();
    setup.orientation = Orientation::Portrait;
    book.set_page_setup(ids[1], setup);
    let id = book.sheet_chart(ids[0]).unwrap().id;
    let mut edited = chart(&book, ids[0]).clone();
    edited.legend = Some(LegendPos::Top);
    assert!(book.set_chart(ids[0], id, edited));
    // With the worksheet in front, neither chart sheet's tab is selected.
    book.set_active_sheet(Some(ids[2]));
    zcel_io::save(&book, ids[2], &out).unwrap();
    let first = text(&out, "xl/chartsheets/sheet1.xml");
    let second = text(&out, "xl/chartsheets/sheet2.xml");
    assert!(first.contains(r#"<sheetPr><tabColor rgb="FF00B050"/></sheetPr><sheetViews>"#));
    assert!(first.contains(r#"zoomToFit="1""#));
    assert!(
        !second.contains("tabColor") && !second.contains("tabSelected"),
        "{second}"
    );
    assert!(second.contains(r#"/><pageSetup orientation="portrait"/><drawing"#));
    assert!(second.contains(r#"zoomScale="60""#));

    let again = zcel_io::load(&out).unwrap().book;
    let ids = again.sheet_ids();
    assert_eq!(chart(&again, ids[0]).legend, Some(LegendPos::Top));
    assert_eq!(again.page_setup(ids[1]).orientation, Orientation::Portrait);
    assert!(again.is_chart_sheet(ids[0]) && again.is_chart_sheet(ids[1]));
}

#[test]
fn a_chart_sheet_made_or_copied_is_written_as_excel_writes_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let data = book.first_sheet();
    for (at, input) in [("A1", "Month"), ("B1", "Sales"), ("A2", "Jan"), ("B2", "5")] {
        book.set_input(data, at.parse().unwrap(), input).unwrap();
    }
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
    let made = book
        .chart_from_range(data, range, ChartType::Column)
        .unwrap();
    let sheet = book.add_chart_sheet("Chart1", data, made).unwrap();
    let out = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &out).unwrap();
    let part = text(&out, "xl/chartsheets/sheet1.xml");
    let body = &part[part.find("<sheetPr").unwrap()..];
    assert_eq!(
        body,
        concat!(
            r#"<sheetPr/><sheetViews><sheetView tabSelected="1" workbookViewId="0" zoomToFit="1"/></sheetViews>"#,
            r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#,
            r#"<pageSetup orientation="landscape"/><drawing r:id="rId1"/></chartsheet>"#
        )
    );
    assert!(text(&out, "[Content_Types].xml").contains(
        r#"PartName="/xl/chartsheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml""#
    ));
    assert!(
        text(&out, "xl/_rels/workbook.xml.rels")
            .contains(r#"relationships/chartsheet" Target="chartsheets/sheet1.xml""#)
    );
    let drawing = text(&out, "xl/drawings/drawing1.xml");
    assert!(drawing.contains(r#"<xdr:pos x="0" y="0"/><xdr:ext cx="8664269" cy="6284601"/>"#));
    assert!(drawing.contains(r#"<a:graphicFrameLocks noGrp="1"/>"#));
    assert!(!names(&out).contains(&"xl/worksheets/sheet1.xml".to_owned()));

    // Saved over its own file, with a copy of it made since, which has a
    // part of its own; deleting the first takes its part along.
    let mut again = zcel_io::load(&out).unwrap().book;
    let first = again.sheet_ids()[0];
    let copy = again.duplicate_sheet(first).unwrap();
    zcel_io::save(&again, copy, &out).unwrap();
    let third = zcel_io::load(&out).unwrap().book;
    let kinds: Vec<bool> = third
        .sheet_ids()
        .iter()
        .map(|s| third.is_chart_sheet(*s) && third.sheet_chart(*s).is_some())
        .collect();
    assert_eq!(kinds, [true, true, false]);
    let mut last = third;
    let first = last.sheet_ids()[0];
    last.remove_sheet(first).unwrap();
    zcel_io::save(&last, last.first_sheet(), &out).unwrap();
    let left: Vec<String> = names(&out)
        .into_iter()
        .filter(|n| n.starts_with("xl/chartsheets/sheet") || n.starts_with("xl/charts/chart"))
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

/// A chart sheet has the custom views the workbook has and no others,
/// which Excel would find the file at fault for.
#[test]
fn a_chart_sheets_custom_views_are_the_books() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("views.xlsx");
    std::fs::copy(excels(), &out).unwrap();
    let mut book = zcel_io::load(&out).unwrap().book;
    let front = book.first_sheet();
    book.add_custom_view("Kept", true, true, Vec::new());
    book.add_custom_view("Deleted", true, true, Vec::new());
    zcel_io::save(&book, front, &out).unwrap();
    let ids: Vec<String> = book.custom_views().iter().map(|v| v.id.clone()).collect();
    let part = |out: &Path| text(out, "xl/chartsheets/sheet1.xml");
    let xml = part(&out);
    assert!(ids.iter().all(|id| xml.contains(id.as_str())), "{xml}");
    let view = xml.split("<customSheetView ").nth(1).unwrap();
    assert!(view.contains(r#"zoomToFit="1""#) && !view.contains("<selection"));

    let mut book = zcel_io::load(&out).unwrap().book;
    let chart = book.sheet_ids()[0];
    assert!(book.is_chart_sheet(chart));
    let mut page = book.page_setup(chart).clone();
    page.orientation = Orientation::Portrait;
    book.set_page_setup(chart, page);
    assert!(book.show_custom_view(&ids[1]));
    assert_eq!(book.page_setup(chart).orientation, Orientation::Landscape);
    // The view the file had is written word for word.
    book.delete_custom_view(&ids[0]);
    zcel_io::save(&book, front, &out).unwrap();
    let after = part(&out);
    assert!(after.contains(ids[1].as_str()) && !after.contains(ids[0].as_str()));
    let kept = xml.split("<customSheetView ").nth(2).unwrap();
    assert!(after.contains(kept.split("</customSheetViews>").next().unwrap()));
    book.delete_custom_view(&ids[1]);
    zcel_io::save(&book, front, &out).unwrap();
    assert!(!part(&out).contains("customSheetView"));
}

/// Excel leaves the orientation out of a chart sheet's view as out of the
/// sheet itself, and means landscape.
#[test]
fn a_chart_sheets_view_prints_landscape_unless_it_says_otherwise() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("views.xlsx");
    std::fs::copy(excels(), &out).unwrap();
    let mut book = zcel_io::load(&out).unwrap().book;
    let front = book.first_sheet();
    book.add_custom_view("v", true, true, Vec::new());
    zcel_io::save(&book, front, &out).unwrap();
    // The view as Excel writes one.
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let bare = dir.path().join("bare.xlsx");
    let mut made = zip::ZipWriter::new(std::fs::File::create(&bare).unwrap());
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name.starts_with("xl/chartsheets/sheet") {
            let xml = String::from_utf8(bytes).unwrap();
            bytes = xml
                .replace(r#" orientation="landscape""#, "")
                .replace(r#" orientation="portrait""#, "")
                .into_bytes();
        }
        made.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut made, &bytes).unwrap();
    }
    made.finish().unwrap();
    let book = zcel_io::load(&bare).unwrap().book;
    let view = &book.custom_views()[0];
    let shown = book.sheet_custom_view(book.sheet_ids()[0], &view.id);
    let print = shown.unwrap().print.as_ref().unwrap();
    assert_eq!(print.orientation, Orientation::Landscape);
}
