//! Charts in three dimensions: how Excel's are turned, seen and walled is
//! read (`chart-3d-views.xlsx`, from `make-chart-3d.ps1`), each setting
//! changed is written where the file has it, and nothing else.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::solid::{BarShape, View3d};
use zcel_core::chart::{Chart, ChartForm};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-3d-views.xlsx")
}

fn text(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// The chart on the sheet `name`, and its part's place.
fn chart(book: &Book, name: &str) -> (SheetId, DrawingId, Chart, String) {
    let sheet = book.sheet_by_name(name).unwrap();
    let place = book.sheet_ids().iter().position(|s| *s == sheet).unwrap() + 1;
    let (id, chart) = book
        .drawings(sheet)
        .find_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, Chart::clone(c))),
            _ => None,
        })
        .unwrap();
    (sheet, id, chart, format!("xl/charts/chart{place}.xml"))
}

/// What of an element the part holds, its opening to its closing tag.
fn element<'a>(xml: &'a str, name: &str) -> &'a str {
    let from = xml.find(&format!("<c:{name}>")).unwrap();
    let close = format!("</c:{name}>");
    let to = xml[from..].find(&close).unwrap() + from + close.len();
    &xml[from..to]
}

#[test]
fn excels_views_are_read() {
    let book = zcel_io::load(&fixture()).unwrap().book;
    let of = |name: &str| chart(&book, name).2;
    let view = |name: &str| of(name).view.unwrap();
    let columns = View3d {
        right_angle: true,
        ..View3d::default()
    };
    let turned = View3d {
        tip: 35.,
        turn: 200.,
        right_angle: false,
        perspective: 60.,
        ..columns
    };
    assert_eq!(view("Turned"), turned);
    let flat = View3d {
        tip: 10.,
        turn: 45.,
        height: Some(60.),
        depth: 250.,
        ..columns
    };
    assert_eq!(view("Flat"), flat);
    let cylinder = View3d {
        shape: BarShape::Cylinder,
        gap_depth: 50.,
        ..columns
    };
    assert_eq!(view("Cylinder"), cylinder);
    assert_eq!(view("Cone").shape, BarShape::Cone);
    assert_eq!(view("PyramidToMax").shape, BarShape::PyramidToMax);
    assert_eq!(of("PyramidToMax").form(), Some(ChartForm::Clustered3dBar));
    let below = view("Below");
    assert_eq!((below.tip, below.names), (-20., false));
    let surface = view("Surface");
    assert_eq!(
        (surface.tip, surface.turn, surface.perspective),
        (40., 130., 0.)
    );

    let walls = of("Walls");
    assert_eq!(walls.form(), Some(ChartForm::Deep3dColumn));
    let fills = walls
        .painted
        .look()
        .walls
        .clone()
        .map(|w| w.fill.color(0xFFFFFF));
    assert_eq!(fills, [Some(0x808080), Some(0xD0D0D0), Some(0xF0F0F0)]);

    let pie = of("Exploded");
    assert_eq!(pie.form(), Some(ChartForm::Pie3d));
    let series = pie.all_series().next().unwrap();
    assert_eq!(
        (0..4).map(|p| series.detail.pulled(p)).collect::<Vec<_>>(),
        [20, 60, 20, 20]
    );
}

/// Every setting of 3-D Rotation, and each of the others a view has,
/// changed on Excel's charts: the part differs from Excel's in that
/// alone, and reads back as it was set.
#[test]
fn a_changed_view_is_written_in_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.xlsx");
    type Change = fn(&mut View3d);
    // The sheet, the change, and what of the part is written so.
    let cases: [(&str, Change, &str, &str); 9] = [
        (
            "Cone",
            |v| (v.tip, v.turn) = (-10., 300.),
            "view3D",
            r#"<c:rotX val="-10"/><c:rotY val="300"/><c:depthPercent val="100"/><c:rAngAx val="1"/>"#,
        ),
        (
            "Cone",
            |v| v.height = Some(70.),
            "view3D",
            r#"<c:rotX val="15"/><c:hPercent val="70"/><c:rotY val="20"/><c:depthPercent val="100"/><c:rAngAx val="1"/>"#,
        ),
        (
            "Flat",
            |v| v.height = None,
            "view3D",
            r#"<c:rotX val="10"/><c:rotY val="45"/><c:depthPercent val="250"/><c:rAngAx val="1"/>"#,
        ),
        (
            "Cone",
            |v| (v.right_angle, v.perspective) = (false, 80.),
            "view3D",
            r#"<c:rotX val="15"/><c:rotY val="20"/><c:depthPercent val="100"/><c:rAngAx val="0"/><c:perspective val="80"/>"#,
        ),
        // Said even when it is what a file means that does not.
        (
            "Turned",
            |v| v.perspective = 30.,
            "view3D",
            r#"<c:rotX val="35"/><c:rotY val="200"/><c:depthPercent val="100"/><c:rAngAx val="0"/><c:perspective val="30"/>"#,
        ),
        (
            "Below",
            |v| v.depth = 180.,
            "view3D",
            r#"<c:rotX val="-20"/><c:rotY val="20"/><c:depthPercent val="180"/><c:rAngAx val="0"/>"#,
        ),
        (
            "Cone",
            |v| v.gap_depth = 20.,
            "bar3DChart",
            r#"<c:gapWidth val="150"/><c:gapDepth val="20"/><c:shape val="cone"/>"#,
        ),
        (
            "PyramidToMax",
            |v| v.shape = BarShape::Box,
            "bar3DChart",
            r#"<c:gapWidth val="150"/><c:shape val="box"/>"#,
        ),
        (
            "Below",
            |v| v.names = true,
            "serAx",
            r#"<c:delete val="0"/>"#,
        ),
    ];
    for (name, change, holder, want) in cases {
        let mut book = zcel_io::load(&fixture()).unwrap().book;
        let (sheet, id, mut new, part) = chart(&book, name);
        change(new.view.as_mut().unwrap());
        assert!(book.set_chart(sheet, id, new.clone()));
        zcel_io::save_as(&book, sheet, &out, Some(&fixture())).unwrap();
        let (was, now) = (text(&fixture(), &part), text(&out, &part));
        assert!(element(&now, holder).contains(want), "{name}: {now}");
        assert_eq!(
            was.replacen(element(&was, holder), "", 1),
            now.replacen(element(&now, holder), "", 1),
            "{name}"
        );
        let again = zcel_io::load(&out).unwrap().book;
        assert_eq!(chart(&again, name).2.view, new.view, "{name}");
        if new.view.unwrap().shape == BarShape::Box {
            assert!(!now.contains("pyramid"), "{name}");
        }
    }
}

/// A chart given depth, or made flat again, has its part's plot area
/// written for it: the view and the walls come and go, and the walls of a
/// chart that keeps its depth stay as they were painted.
#[test]
fn depth_comes_and_goes_with_the_kind() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.xlsx");
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let mut parts = Vec::new();
    for (name, form) in [
        ("Walls", ChartForm::Clustered3dColumn),
        ("Turned", ChartForm::ClusteredColumn),
        ("Exploded", ChartForm::Line3d),
        ("Surface", ChartForm::Contour),
        ("Below", ChartForm::Pie3d),
    ] {
        let (sheet, id, mut new, part) = chart(&book, name);
        new.set_form(form);
        let new = zcel_io::chart_in_its_style(&new, &book, sheet);
        assert!(book.set_chart(sheet, id, new));
        parts.push((name, form, part));
    }
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&fixture())).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    for (name, form, part) in &parts {
        let read = chart(&again, name).2;
        assert_eq!(read.form(), Some(*form), "{name}");
        assert_eq!(read.view.is_some(), form.is_solid(), "{name}");
        let xml = text(&out, part);
        let walled = form.is_solid() || *form == ChartForm::Contour;
        assert_eq!(xml.contains("<c:view3D>"), walled, "{name}");
        assert_eq!(xml.contains("<c:backWall>"), walled, "{name}");
    }
    let xml = |n: usize| text(&out, &parts[n].2);
    assert!(element(&xml(3), "view3D").contains(r#"<c:rotX val="90"/>"#));
    assert!(xml(1).contains("<c:barChart>") && !xml(1).contains("3DChart"));
}

/// Files for Excel to open (`open-check.ps1`), in `ZCEL_ORACLE_DIR`: a
/// chart of each kind, and Excel's with every one of them turned.
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let source = zcel_io::load(&fixture()).unwrap().book;
    for form in ChartForm::ALL.into_iter().filter(|f| f.is_solid()) {
        let mut book = source.clone();
        let (sheet, id, mut new, _) = chart(&book, "Turned");
        new.set_form(form);
        let view = new.view.as_mut().unwrap();
        (view.turn, view.height, view.gap_depth) = (40., Some(80.), 60.);
        let new = zcel_io::chart_in_its_style(&new, &book, sheet);
        let anchor = book.drawing(sheet, id).unwrap().anchor;
        // One written afresh, and one patched.
        let other = book.sheet_by_name("Flat").unwrap();
        let kind = DrawingKind::Chart(Arc::new(new.clone()));
        book.add_drawing(other, anchor, kind, None).unwrap();
        assert!(book.set_chart(sheet, id, new));
        let path = out.join(format!(
            "chart-{}.xlsx",
            form.name().replace([' ', '%'], "-")
        ));
        zcel_io::save_as(&book, sheet, &path, Some(&fixture())).unwrap();
    }
}
