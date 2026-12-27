//! Drawings in files made to take more memory or time than their size
//! tells: parts that very many others name. What such a file asks for is
//! made once and shared, or the file is refused.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::{Book, DrawingKind};
use zcel_io::Error;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A part's relationships: each an id, the end of its type and its target.
fn rels(of: impl IntoIterator<Item = (String, &'static str, String)>) -> String {
    let all: String = of
        .into_iter()
        .map(|(id, kind, to)| {
            format!(r#"<Relationship Id="{id}" Type="{OFFICE}/{kind}" Target="{to}"/>"#)
        })
        .collect();
    format!(r#"<Relationships xmlns="{RELS}">{all}</Relationships>"#)
}

/// A workbook of `sheets` sheets with `parts` besides.
fn file(name: &str, sheets: usize, parts: Vec<(String, Vec<u8>)>) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let mut put = |name: &str, bytes: &[u8]| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    };
    let listed: String = (1..=sheets)
        .map(|n| format!(r#"<sheet name="S{n}" sheetId="{n}" r:id="rId{n}"/>"#))
        .collect();
    put(
        "[Content_Types].xml",
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#,
    );
    let book = ("rId1".into(), "officeDocument", "xl/workbook.xml".into());
    put("_rels/.rels", rels([book]).as_bytes());
    let own = |name: &str| parts.iter().any(|(part, _)| part == name);
    if !own("xl/workbook.xml") {
        put(
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{listed}</sheets></workbook>"#)
                .as_bytes(),
        );
        put(
            "xl/_rels/workbook.xml.rels",
            rels((1..=sheets).map(|n| {
                let to = format!("worksheets/sheet{n}.xml");
                (format!("rId{n}"), "worksheet", to)
            }))
            .as_bytes(),
        );
    }
    for n in 1..=sheets {
        let name = format!("xl/worksheets/sheet{n}.xml");
        if !own(&name) {
            put(
                &name,
                format!(r#"<worksheet xmlns="{MAIN}"><sheetData/></worksheet>"#).as_bytes(),
            );
        }
    }
    for (name, bytes) in &parts {
        put(name, bytes);
    }
    zip.finish().unwrap();
    path
}

fn drawing(anchors: &str) -> Vec<u8> {
    format!(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{OFFICE}">{anchors}</xdr:wsDr>"#
    )
    .into_bytes()
}

fn anchor(object: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{object}<xdr:clientData/></xdr:twoCellAnchor>"
    )
}

fn frame(inner: &str) -> String {
    anchor(&format!(
        r#"<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="One"/></xdr:nvGraphicFramePr><a:graphic><a:graphicData>{inner}</a:graphicData></a:graphic></xdr:graphicFrame>"#
    ))
}

fn sheet_rels(sheet: usize, drawing: &str) -> (String, Vec<u8>) {
    (
        format!("xl/worksheets/_rels/sheet{sheet}.xml.rels"),
        rels([("rId1".into(), "drawing", format!("../drawings/{drawing}"))]).into_bytes(),
    )
}

fn load(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn kinds(book: &Book) -> Vec<DrawingKind> {
    let sheets = book.sheet_ids();
    let all = sheets.iter().flat_map(|&s| book.drawings(s));
    all.map(|d| d.kind.clone()).collect()
}

#[test]
fn a_chart_that_many_anchors_name_is_held_once() {
    let chart = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>S1!$A$1:$A$3</c:f></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
    // By two relationships, two ways of writing its name and two sheets.
    let anchors = ["rId1", "rId1", "rId2"]
        .map(|id| frame(&format!(r#"<c:chart xmlns:c="x" r:id="{id}"/>"#)))
        .concat();
    let named = || {
        rels([
            ("rId1".into(), "chart", "../charts/chart1.xml".into()),
            ("rId2".into(), "chart", "../charts/CHART1.xml".into()),
        ])
        .into_bytes()
    };
    let path = file(
        "chart-shared.xlsx",
        2,
        vec![
            sheet_rels(1, "drawing1.xml"),
            sheet_rels(2, "drawing2.xml"),
            ("xl/drawings/drawing1.xml".into(), drawing(&anchors)),
            ("xl/drawings/drawing2.xml".into(), drawing(&anchors)),
            ("xl/drawings/_rels/drawing1.xml.rels".into(), named()),
            ("xl/drawings/_rels/drawing2.xml.rels".into(), named()),
            ("xl/charts/chart1.xml".into(), chart.into()),
        ],
    );
    let charts: Vec<_> = kinds(&load(&path))
        .into_iter()
        .map(|kind| match kind {
            DrawingKind::Chart(chart) => chart,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(charts.len(), 6);
    assert!(charts.iter().all(|c| Arc::ptr_eq(c, &charts[0])));
}

#[test]
fn a_diagram_that_many_anchors_name_is_held_once() {
    let anchors = frame(r#"<dgm:relIds xmlns:dgm="x" r:dm="rId1" r:lo="rId3"/>"#).repeat(3);
    let data = r#"<dgm:dataModel xmlns:dgm="x"><dgm:extLst><a:ext xmlns:a="y"><dsp:dataModelExt xmlns:dsp="z" relId="rId2"/></a:ext></dgm:extLst></dgm:dataModel>"#;
    let drawn = r#"<dsp:drawing xmlns:dsp="z" xmlns:a="y"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
    let path = file(
        "diagram-shared.xlsx",
        1,
        vec![
            sheet_rels(1, "drawing1.xml"),
            ("xl/drawings/drawing1.xml".into(), drawing(&anchors)),
            (
                "xl/drawings/_rels/drawing1.xml.rels".into(),
                rels([
                    ("rId1".into(), "diagramData", "../diagrams/data1.xml".into()),
                    (
                        "rId2".into(),
                        "diagramDrawing",
                        "../diagrams/drawing1.xml".into(),
                    ),
                ])
                .into_bytes(),
            ),
            ("xl/diagrams/data1.xml".into(), data.into()),
            ("xl/diagrams/drawing1.xml".into(), drawn.into()),
        ],
    );
    let diagrams: Vec<_> = kinds(&load(&path))
        .into_iter()
        .map(|kind| match kind {
            DrawingKind::Diagram(diagram) => diagram,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(diagrams.len(), 3);
    assert!(diagrams.iter().all(|d| Arc::ptr_eq(d, &diagrams[0])));
}

#[test]
fn diagrams_that_share_a_web_of_parts_are_bounded() {
    const DIAGRAMS: usize = 3_000;
    const PARTS: usize = 3_000;
    let data = r#"<dgm:dataModel xmlns:dgm="x"><dgm:ptLst><dgm:pt modelId="0" type="doc"/></dgm:ptLst><dgm:extLst><a:ext xmlns:a="y"><dsp:dataModelExt xmlns:dsp="z" relId="d"/></a:ext></dgm:extLst></dgm:dataModel>"#;
    let drawn = r#"<dsp:drawing xmlns:dsp="z" xmlns:a="y"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
    let anchors: String = (0..DIAGRAMS)
        .map(|n| frame(&format!(r#"<dgm:relIds xmlns:dgm="x" r:dm="m{n}"/>"#)))
        .collect();
    let mut names: Vec<_> = (0..DIAGRAMS)
        .map(|n| {
            (
                format!("m{n}"),
                "diagramData",
                "../diagrams/data1.xml".to_owned(),
            )
        })
        .collect();
    let drawing_rel = "../diagrams/drawing1.xml".to_owned();
    names.push(("d".into(), "diagramDrawing", drawing_rel));
    let web = (0..PARTS).map(|n| (format!("p{n}"), "image", format!("p{n}.bin")));
    let mut parts = vec![
        sheet_rels(1, "drawing1.xml"),
        ("xl/drawings/drawing1.xml".into(), drawing(&anchors)),
        (
            "xl/drawings/_rels/drawing1.xml.rels".into(),
            rels(names).into_bytes(),
        ),
        ("xl/diagrams/data1.xml".into(), data.into()),
        ("xl/diagrams/drawing1.xml".into(), drawn.into()),
        (
            "xl/diagrams/_rels/data1.xml.rels".into(),
            rels(web).into_bytes(),
        ),
    ];
    parts.extend((0..PARTS).map(|n| (format!("xl/diagrams/p{n}.bin"), b"x".to_vec())));
    let path = file("diagram-web.xlsx", 1, parts);
    let started = std::time::Instant::now();
    is_refused(&path);
    assert!(started.elapsed().as_secs() < 60);
}

#[track_caller]
fn is_refused(path: &Path) {
    let refused = zcel_io::load(path).err();
    assert!(
        matches!(refused, Some(Error::PackageTooLarge(_))),
        "{refused:?}"
    );
}

#[test]
fn a_drawing_of_very_many_sheets_is_refused() {
    let shape =
        anchor(r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="2" name="One"/></xdr:nvSpPr></xdr:sp>"#);
    let mut parts = vec![(
        "xl/drawings/drawing1.xml".into(),
        drawing(&shape.repeat(4000)),
    )];
    // About a megabyte and a half for each sheet.
    parts.extend((1..=60).map(|n| sheet_rels(n, "drawing1.xml")));
    is_refused(&file("drawing-shared.xlsx", 60, parts));
}

/// `sheets` sheets with a control each, which all name one legacy drawing
/// of `shapes` hidden shapes, the first of them the control's.
fn legacy(name: &str, sheets: usize, shapes: usize) -> PathBuf {
    let shape = |n: usize| {
        format!(
            r##"<v:shape id="_x0000_s{}" type="#_x0000_t201" style="position:absolute;visibility:hidden"/>"##,
            1025 + n
        )
    };
    let vml: String = (0..shapes).map(shape).collect();
    let stand_in = anchor(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="1025" name="c"><a:ext><a14:compatExt spid="_x0000_s1025"/></a:ext></xdr:cNvPr></xdr:nvSpPr></xdr:sp>"#,
    );
    let mut parts = vec![
        (
            "xl/drawings/vmlDrawing1.vml".into(),
            format!(r#"<xml xmlns:v="urn:schemas-microsoft-com:vml">{vml}</xml>"#).into_bytes(),
        ),
        ("xl/drawings/drawing1.xml".into(), drawing(&stand_in)),
        (
            "xl/ctrlProps/ctrlProp1.xml".into(),
            br#"<formControlPr objectType="CheckBox"/>"#.to_vec(),
        ),
    ];
    for n in 1..=sheets {
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(
                r#"<worksheet xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheetData/><legacyDrawing r:id="rId2"/><controls><control shapeId="1025" r:id="rId3" name="c"/></controls></worksheet>"#
            )
            .into_bytes(),
        ));
        parts.push((
            format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
            rels([
                ("rId1".into(), "drawing", "../drawings/drawing1.xml".into()),
                (
                    "rId2".into(),
                    "vmlDrawing",
                    "../drawings/vmlDrawing1.vml".into(),
                ),
                (
                    "rId3".into(),
                    "ctrlProp",
                    "../ctrlProps/ctrlProp1.xml".into(),
                ),
            ])
            .into_bytes(),
        ));
    }
    file(name, sheets, parts)
}

/// Whether a control is hidden is said by the legacy drawing alone, which
/// is looked through for each sheet that names it.
#[test]
fn a_legacy_drawing_of_very_many_sheets_is_refused() {
    let book = load(&legacy("legacy-few.xlsx", 3, 10));
    for sheet in book.sheet_ids() {
        let hidden: Vec<bool> = book.drawings(sheet).map(|d| d.hidden).collect();
        assert_eq!(hidden, [true]);
    }
    // Two megabytes for each sheet, of a file of some kilobytes.
    is_refused(&legacy("legacy-many.xlsx", 60, 20_000));
}

/// `objects` objects on one sheet, each naming the first of a run of
/// `parts` parts that name all the others.
fn objects(name: &str, objects: usize, parts: usize) -> PathBuf {
    let elements: String = (0..objects)
        .map(|n| {
            format!(
                r#"<oleObject progId="x" shapeId="{}" r:id="rId2"/>"#,
                1025 + n
            )
        })
        .collect();
    let stand_ins: String = (0..objects)
        .map(|n| {
            anchor(&format!(
                r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="{0}" name="o"><a:ext><a14:compatExt spid="_x0000_s{0}"/></a:ext></xdr:cNvPr></xdr:nvSpPr></xdr:sp>"#,
                1025 + n
            ))
        })
        .collect();
    let sheet = format!(
        r#"<worksheet xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheetData/><oleObjects>{elements}</oleObjects></worksheet>"#
    );
    let mut all = vec![
        ("xl/worksheets/sheet1.xml".into(), sheet.into_bytes()),
        (
            "xl/worksheets/_rels/sheet1.xml.rels".into(),
            rels([
                ("rId1".into(), "drawing", "../drawings/drawing1.xml".into()),
                ("rId2".into(), "oleObject", "../embeddings/p0.bin".into()),
            ])
            .into_bytes(),
        ),
        ("xl/drawings/drawing1.xml".into(), drawing(&stand_ins)),
        (
            "xl/embeddings/_rels/p0.bin.rels".into(),
            rels((1..parts).map(|n| (format!("r{n}"), "image", format!("p{n}.bin")))).into_bytes(),
        ),
    ];
    all.extend((0..parts).map(|n| (format!("xl/embeddings/p{n}.bin"), b"x".to_vec())));
    file(name, 1, all)
}

#[test]
fn objects_that_all_name_very_many_parts_are_refused() {
    let book = load(&objects("objects-few.xlsx", 3, 20));
    for kind in kinds(&book) {
        let DrawingKind::Embedded(object) = kind else {
            panic!("{kind:?}");
        };
        assert_eq!(object.carried.parts.len(), 20);
    }
    // Two million parts to hold, of a file of half a megabyte.
    is_refused(&objects("objects-many.xlsx", 1000, 2000));
}

/// The greatest numbers a file can have are numbers as good as others: a
/// new sheet, a new object and a new table's column beside them have free
/// ones, and a place no sheet has is the last one.
#[test]
fn the_greatest_numbers_leave_room_for_more() {
    const MOST: u32 = u32::MAX;
    let shape = format!(
        r#"<xdr:oneCellAnchor><xdr:from><xdr:col>{MOST}</xdr:col><xdr:colOff>{0}</xdr:colOff><xdr:row>{MOST}</xdr:row><xdr:rowOff>{0}</xdr:rowOff></xdr:from><xdr:ext cx="{0}" cy="{0}"/><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="{MOST}" name="One"/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"/><a:pattFill prst="pct{MOST}"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr></a:pattFill></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:pPr lvl="{MOST}"><a:buAutoNum type="arabicPeriod" startAt="{MOST}"/></a:pPr><a:r><a:t>a</a:t></a:r></a:p><a:p><a:pPr><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>b</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:oneCellAnchor>"#,
        i64::MAX
    );
    let workbook = format!(
        r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets><sheet name="S1" sheetId="{MOST}" r:id="rId{MOST}"/></sheets></workbook>"#
    );
    let path = file(
        "greatest-numbers.xlsx",
        1,
        vec![
            sheet_rels(1, "drawing1.xml"),
            ("xl/drawings/drawing1.xml".into(), drawing(&shape)),
            ("xl/workbook.xml".into(), workbook.into_bytes()),
            (
                "xl/_rels/workbook.xml.rels".into(),
                rels([(
                    format!("rId{MOST}"),
                    "worksheet",
                    "worksheets/sheet1.xml".into(),
                )])
                .into_bytes(),
            ),
        ],
    );
    let mut book = load(&path);
    let sheet = book.sheet_ids()[0];
    let old = book.drawings(sheet).next().unwrap().clone();
    let zcel_core::Anchor::OneCell { from, .. } = old.anchor else {
        panic!("{:?}", old.anchor);
    };
    assert_eq!(
        (from.col, from.row),
        (zcel_core::MAX_COLS - 1, zcel_core::MAX_ROWS - 1)
    );
    book.paste_drawing(sheet, old).unwrap();
    book.add_sheet(Some("S2"), None).unwrap();
    let saved = path.with_file_name("greatest-numbers-saved.xlsx");
    zcel_io::save_as(&book, sheet, &saved, Some(&path)).unwrap();
    let again = load(&saved);
    assert_eq!(again.sheet_ids().len(), 2);
    assert_eq!(kinds(&again).len(), 2);
}

/// A chart can say of any number of lists that they have a million points
/// and give none.
#[test]
fn points_that_are_only_said_to_be_there_take_little_room() {
    let series = r#"<c:ser><c:val><c:numLit><c:ptCount val="1048576"/></c:numLit></c:val></c:ser>"#;
    let chart = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/>{}</c:barChart></c:plotArea></c:chart></c:chartSpace>"#,
        series.repeat(200)
    );
    let path = file(
        "chart-blanks.xlsx",
        1,
        vec![
            sheet_rels(1, "drawing1.xml"),
            (
                "xl/drawings/drawing1.xml".into(),
                drawing(&frame(r#"<c:chart xmlns:c="x" r:id="rId1"/>"#)),
            ),
            (
                "xl/drawings/_rels/drawing1.xml.rels".into(),
                rels([("rId1".into(), "chart", "../charts/chart1.xml".into())]).into_bytes(),
            ),
            ("xl/charts/chart1.xml".into(), chart.into_bytes()),
        ],
    );
    let DrawingKind::Chart(chart) = kinds(&load(&path)).remove(0) else {
        panic!("no chart");
    };
    let points = |s: &zcel_core::chart::Series| s.values.as_ref().map_or(0, |v| v.cached.len());
    let held: usize = chart.plots[0].series.iter().map(points).sum();
    assert_eq!(chart.plots[0].series.len(), 200);
    assert!(held <= 4 << 20, "{held} points");
}
