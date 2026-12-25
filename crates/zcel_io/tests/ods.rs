//! OpenDocument spreadsheets: files made here to say one thing each, or to
//! ask for more than there is, and files LibreOffice wrote. What Excel
//! makes of its own .ods files is in `twins.rs`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zcel_core::{Book, CellRef, CellValue};
use zcel_io::{Error, Loaded};

const SPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#;

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// A package of the parts, beside the one that says what it is.
fn package(parts: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.ods");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    out.start_file(
        "mimetype",
        options.compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    out.write_all(b"application/vnd.oasis.opendocument.spreadsheet")
        .unwrap();
    for (name, xml) in parts {
        out.start_file(*name, options).unwrap();
        out.write_all(xml.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    (dir, path)
}

fn content(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {SPACES}><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"#
    )
}

fn load_parts(parts: &[(&str, &str)]) -> Result<Loaded, Error> {
    let (_dir, path) = package(parts);
    zcel_io::load(&path)
}

/// The book of sheets, and what was said on opening it.
fn load(body: &str) -> (Book, String) {
    let loaded = load_parts(&[("content.xml", &content(body))]).unwrap();
    let said = loaded.report.summary().unwrap_or_default();
    (loaded.book, said)
}

fn sheet(rows: &str) -> String {
    format!(r#"<table:table table:name="S">{rows}</table:table>"#)
}

fn number(n: f64) -> String {
    format!(
        r#"<table:table-cell office:value-type="float" office:value="{n}"><text:p>{n}</text:p></table:table-cell>"#
    )
}

fn row(cells: &str) -> String {
    format!("<table:table-row>{cells}</table:table-row>")
}

fn twin(name: &str) -> Loaded {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/twins")
        .join(name);
    zcel_io::load(&path).unwrap()
}

#[test]
fn every_kind_of_value_is_read() {
    let cells = [
        r#"office:value-type="float" office:value="-1.5E3""#,
        r#"office:value-type="percentage" office:value="0.25""#,
        r#"office:value-type="date" office:date-value="2024-02-29T12:00:00""#,
        r#"office:value-type="date" office:date-value="1900-01-01""#,
        r#"office:value-type="time" office:time-value="PT36H30M00S""#,
        r#"office:value-type="boolean" office:boolean-value="true""#,
        r##"office:value-type="error" office:string-value="#N/A""##,
        r#"office:value-type="string" office:string-value="said""#,
        r#"office:value-type="date" office:date-value="1066-10-14""#,
    ];
    let cells: String = cells
        .iter()
        .map(|c| format!("<table:table-cell {c}><text:p>shown</text:p></table:table-cell>"))
        .collect();
    let (book, _) = load(&sheet(&row(&cells)));
    let s = book.first_sheet();
    let is =
        |cell: &str, value: CellValue| assert_eq!(book.get(s, at(cell)), Some(&value), "{cell}");
    is("A1", CellValue::Number(-1500.));
    is("B1", CellValue::Number(0.25));
    is("C1", CellValue::Number(45351.5));
    is("D1", CellValue::Number(1.));
    let Some(CellValue::Number(time)) = book.get(s, at("E1")) else {
        panic!()
    };
    assert!((time - 36.5 / 24.).abs() < 1e-12);
    is("F1", CellValue::Bool(true));
    assert!(matches!(book.get(s, at("G1")), Some(CellValue::Error(_))));
    is("H1", CellValue::Text("shown".into()));
    // Before Excel's first day only the text is left.
    is("I1", CellValue::Text("shown".into()));
}

#[test]
fn a_file_counting_from_1904_does_so_here() {
    let (book, _) = load(&format!(
        r#"<table:calculation-settings><table:null-date table:date-value="1904-01-01"/></table:calculation-settings>{}"#,
        sheet(&row(
            r#"<table:table-cell office:value-type="date" office:date-value="1904-01-02"/>"#
        ))
    ));
    assert_eq!(
        book.get(book.first_sheet(), at("A1")),
        Some(&CellValue::Number(1.))
    );
}

/// The settings LibreOffice writes; Excel looks at none of them.
#[test]
fn views_are_as_they_were_left() {
    let item = |name: &str, value: &str| {
        format!(r#"<config:config-item config:name="{name}">{value}</config:config-item>"#)
    };
    let settings = format!(
        r#"<office:document-settings {SPACES}><office:settings><config:config-item-set config:name="ooo:view-settings"><config:config-item-map-indexed config:name="Views"><config:config-item-map-entry><config:config-item-map-named config:name="Tables"><config:config-item-map-entry config:name="Two">{}</config:config-item-map-entry></config:config-item-map-named>{}</config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>"#,
        [
            ("HorizontalSplitMode", "2"),
            ("VerticalSplitMode", "2"),
            ("HorizontalSplitPosition", "1"),
            ("VerticalSplitPosition", "3"),
            ("PositionRight", "1"),
            ("PositionBottom", "9"),
            ("ZoomValue", "150"),
            ("ShowGrid", "false"),
            ("CursorPositionX", "4000000000"),
            ("CursorPositionY", "x"),
        ]
        .map(|(name, value)| item(name, value))
        .concat(),
        item("ActiveTable", "Two"),
    );
    let tables = r#"<table:table table:name="One"/><table:table table:name="Two"/>"#;
    let loaded = load_parts(&[
        ("content.xml", &content(tables)),
        ("settings.xml", &settings),
    ])
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    let book = loaded.book;
    let active = book.active_sheet().unwrap();
    assert_eq!(book.sheet_name(active), "Two");
    zcel_io::save(&book, active, &path).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let xml = std::io::read_to_string(zip.by_name("xl/worksheets/sheet2.xml").unwrap()).unwrap();
    for part in [
        r#"showGridLines="0""#,
        r#"zoomScale="150""#,
        r#"xSplit="1" ySplit="3" topLeftCell="B10""#,
        r#"state="frozen""#,
    ] {
        assert!(xml.contains(part), "{part} in {xml}");
    }
}

/// Runs that go past the grid end with it, as they do not in Excel, which
/// calls such a file damaged.
#[test]
fn what_is_past_the_last_row_and_column_is_left_out_and_said() {
    let huge = "4000000000";
    let started = Instant::now();
    let (book, said) = load(&sheet(&format!(
        r#"<table:table-column table:number-columns-repeated="{huge}"/><table:table-row table:number-rows-repeated="{huge}"><table:table-cell table:number-columns-repeated="{huge}"/></table:table-row>"#
    )));
    assert_eq!(book.len(book.first_sheet()), 0);
    assert!(!said.contains("last row"), "{said}");

    let past = format!(
        r#"<table:table-cell table:number-columns-repeated="16383"/>{}{}"#,
        number(1.),
        number(2.)
    );
    let (book, said) = load(&sheet(&format!(
        r#"<table:table-row table:number-rows-repeated="1048575"/>{}{}"#,
        row(&past),
        row(&number(3.))
    )));
    let s = book.first_sheet();
    assert_eq!(book.len(s), 1);
    assert_eq!(book.get(s, at("XFD1048576")), Some(&CellValue::Number(1.)));
    assert!(said.contains("past the last row or column"), "{said}");
    assert!(started.elapsed() < Duration::from_secs(30));
}

/// A few bytes that ask for every cell there is.
#[test]
fn cells_repeated_without_end_are_as_many_as_there_is_room_for() {
    let started = Instant::now();
    let (book, said) = load(&sheet(
        r#"<table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384" office:value-type="float" office:value="7"/></table:table-row>"#,
    ));
    let s = book.first_sheet();
    assert_eq!(book.get(s, at("XFD1")), Some(&CellValue::Number(7.)));
    assert!(book.len(s) > 1_000_000, "{}", book.len(s));
    assert!(said.contains("cells that repeat others"), "{said}");
    println!("{:?}", started.elapsed());
}

/// Styles, conditions, merges and validations that go with the cells.
#[test]
fn what_goes_with_repeated_cells_is_bounded_too() {
    let mut columns = String::new();
    for i in 0..2000 {
        columns += &format!(
            r#"<table:table-column table:default-cell-style-name="{}"/>"#,
            ["a", "b"][i % 2]
        );
    }
    let styles = r##"<office:automatic-styles><style:style style:name="a" style:family="table-cell"><style:map style:condition="cell-content()&gt;1" style:apply-style-name="b"/></style:style><style:style style:name="b" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/><style:map style:condition="cell-content()&gt;2" style:apply-style-name="a"/></style:style></office:automatic-styles><office:body>"##;
    let rows: String = (0..3000)
        .map(|i| {
            format!(
                r#"<table:table-row table:number-rows-repeated="{}"><table:table-cell table:content-validation-name="v" table:number-columns-repeated="{}" table:number-columns-spanned="99999" table:number-rows-spanned="99999"/><table:table-cell table:number-columns-repeated="9999"/></table:table-row>"#,
                1 + i % 300,
                1 + i % 7
            )
        })
        .collect();
    let xml = content(&sheet(&(columns + &rows))).replace("<office:body>", styles);
    let started = Instant::now();
    let book = load_parts(&[("content.xml", &xml)]).unwrap().book;
    assert_eq!(book.len(book.first_sheet()), 0);
    println!("{:?}", started.elapsed());
    assert!(started.elapsed() < Duration::from_secs(60));
}

/// A name of a million characters, for a sheet and in a formula.
#[test]
fn a_sheets_name_of_any_length_is_cut_at_once() {
    let long = "a".repeat(1_000_000);
    let started = Instant::now();
    let (book, _) = load(&format!(
        r#"<table:table table:name="{long}">{}</table:table><table:table table:name="é{}"/>"#,
        row(&format!(
            r#"<table:table-cell table:formula="of:=['{long}'.A2]+1" office:value-type="float" office:value="1"/>"#
        )),
        "\u{1F600}".repeat(40),
    ));
    assert!(started.elapsed() < Duration::from_secs(20));
    let sheets = book.sheet_ids();
    assert_eq!(book.sheet_name(sheets[0]), "a".repeat(31));
    // Fifteen of these are thirty of the units Excel counts.
    assert_eq!(
        book.sheet_name(sheets[1]),
        format!("é{}", "\u{1F600}".repeat(15))
    );
}

/// Thousands of sheets and of styles that are all called the same.
#[test]
fn many_of_one_name_are_told_apart_by_numbers() {
    let sheets = r#"<table:table table:name="a"/>"#.repeat(6000);
    let styles: String = (0..20_000)
        .map(|i| {
            format!(
                r#"<style:style style:name="s{i}" style:family="table-cell" style:display-name="x"/>"#
            )
        })
        .collect();
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {SPACES}><office:styles>{styles}</office:styles></office:document-styles>"#
    );
    let started = Instant::now();
    let loaded =
        load_parts(&[("styles.xml", &styles), ("content.xml", &content(&sheets))]).unwrap();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(60), "{took:?}");
    let book = loaded.book;
    let ids = book.sheet_ids();
    let names: Vec<&str> = ids.iter().map(|s| book.sheet_name(*s)).collect();
    assert_eq!(names[..3], ["a", "a_2", "a_3"]);
    assert_eq!(names[5999], "a_6000");
}

/// Rules for many ranges each, functions inside one another without end
/// and a chart whose every series names all of its own data.
#[test]
fn what_a_file_multiplies_is_bounded() {
    let rules = format!(
        r#"<calcext:conditional-formats><calcext:conditional-format calcext:target-range-address="{}">{}</calcext:conditional-format></calcext:conditional-formats>"#,
        "S.A1:S.A1 ".repeat(6000),
        r#"<calcext:condition calcext:value="unique" calcext:apply-style-name="x" calcext:base-cell-address="S.A1"/>"#.repeat(6000)
    );
    let deep = format!(
        r#"<table:table-cell table:formula="of:={}1{}" office:value-type="float" office:value="1"/>"#,
        "BETADIST(".repeat(50_000),
        ")".repeat(50_000)
    );
    let frame = r#"<table:shapes><draw:frame svg:width="3in" svg:height="2in"><draw:object xlink:href="./Object 1"/></draw:frame></table:shapes>"#;
    let body = format!(
        r#"<table:table table:name="S">{frame}{}{rules}</table:table>"#,
        row(&deep.repeat(4))
    );
    let series = format!(
        r#"<chart:series chart:values-cell-range-address="local-table.A1:.A3000">{}</chart:series>"#,
        r#"<chart:domain table:cell-range-address="local-table.A1:.A3000"/>"#.repeat(3000)
    );
    let chart = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {SPACES}><office:body><office:chart><chart:chart chart:class="chart:scatter"><chart:plot-area><chart:axis chart:dimension="x"><chart:categories table:cell-range-address="local-table.A1:.A3000"/></chart:axis>{}</chart:plot-area><table:table table:name="local-table">{}</table:table></chart:chart></office:chart></office:body></office:document-content>"#,
        series.repeat(40),
        r#"<table:table-row><table:table-cell office:value="1"/></table:table-row>"#.repeat(3000)
    );
    let started = Instant::now();
    let loaded = load_parts(&[
        ("content.xml", &content(&body)),
        ("Object 1/content.xml", &chart),
    ])
    .unwrap();
    let took = started.elapsed();
    println!("{took:?}");
    assert!(took < Duration::from_secs(120), "{took:?}");
    let said = loaded.report.summary().unwrap_or_default();
    assert!(said.contains("onditional format"), "{said}");
}

#[test]
fn a_file_cut_short_is_read_as_far_as_it_goes() {
    let rows: String = (0..100).map(|i| row(&number(f64::from(i)))).collect();
    let whole = content(&sheet(&rows));
    let loaded = load_parts(&[("content.xml", &whole[..whole.len() / 2])]).unwrap();
    let book = &loaded.book;
    assert!(book.len(book.first_sheet()) > 30);
    let said = loaded.report.summary().unwrap();
    assert!(
        said.contains("content.xml of the file is damaged"),
        "{said}"
    );
}

/// Entities a file declares itself are not looked at, however deep.
#[test]
fn entities_are_not_expanded() {
    let xml = content(&sheet(&row(
        r#"<table:table-cell office:value-type="string"><text:p>a&b;c&amp;d</text:p></table:table-cell>"#,
    )));
    let declared = r#"<!DOCTYPE x [<!ENTITY a "0123456789"><!ENTITY b "&a;&a;&a;"><!ENTITY f SYSTEM "file:///c:/windows/win.ini">]><office:document-content"#;
    let xml = xml.replace("<office:document-content", declared);
    let loaded = load_parts(&[("content.xml", &xml)]).unwrap();
    let book = loaded.book;
    assert_eq!(
        book.get(book.first_sheet(), at("A1")),
        Some(&CellValue::Text("ac&d".into()))
    );
}

#[test]
fn a_file_that_inflates_without_end_is_refused() {
    let xml = content(&sheet(&" ".repeat(64 << 20)));
    assert!(matches!(
        load_parts(&[("content.xml", &xml)]),
        Err(Error::PackageTooLarge(_))
    ));
}

#[test]
fn a_file_with_a_password_says_so() {
    let manifest = format!(
        r#"<manifest:manifest {SPACES}><manifest:file-entry manifest:full-path="content.xml"><manifest:encryption-data/></manifest:file-entry></manifest:manifest>"#
    );
    assert!(matches!(
        load_parts(&[
            ("META-INF/manifest.xml", &manifest),
            ("content.xml", "\u{1}\u{2}")
        ]),
        Err(Error::UnsupportedEncryption(_))
    ));
}

/// A text document, or nothing, under the name of a spreadsheet.
#[test]
fn what_is_no_spreadsheet_is_refused() {
    let text = content("").replace("office:spreadsheet", "office:text");
    for parts in [&[("content.xml", text.as_str())][..], &[]] {
        assert!(matches!(load_parts(parts), Err(Error::Corrupt(_))));
    }
    assert!(matches!(
        load_parts(&[("content.xml", &content(""))]),
        Err(Error::NoWorksheet)
    ));
}

#[test]
fn what_is_not_read_is_said() {
    let xml = content(&format!(
        r#"{}<table:data-pilot-tables><table:data-pilot-table/></table:data-pilot-tables>"#,
        sheet(&row(concat!(
            r#"<table:table-cell table:formula="of:=['file:///c:/b.ods'#$S.A1]" office:value-type="float" office:value="3"/>"#,
            r#"<table:table-cell xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"><draw:custom-shape/></table:table-cell>"#
        )))
    ));
    let loaded = load_parts(&[("content.xml", &xml), ("Basic/script-lc.xml", "<a/>")]).unwrap();
    let said = loaded.report.summary().unwrap().to_lowercase();
    for what in [
        "links to other files",
        "shapes and text boxes",
        "pivottables",
        "macros",
    ] {
        assert!(said.contains(what), "{what} in {said}");
    }
    let book = loaded.book;
    assert_eq!(
        book.input(book.first_sheet(), at("A1")).as_deref(),
        Some("3")
    );
}

/// Sheets whose names Excel does not allow get others, and no two the
/// same.
#[test]
fn sheets_get_names_they_may_have() {
    let (book, _) = load(
        r#"<table:table table:name="a/b"/><table:table table:name="a:b"/><table:table table:name=""/><table:table table:name="A_B"/>"#,
    );
    let names: Vec<_> = book
        .sheet_ids()
        .iter()
        .map(|s| book.sheet_name(*s).to_owned())
        .collect();
    assert_eq!(names, ["a_b", "a_b_2", "Sheet3", "A_B_3"]);
}

#[test]
fn a_libreoffice_files_formulas_and_names_are_read() {
    let loaded = twin("formulas-libreoffice.ods");
    let book = loaded.book;
    let s = book.first_sheet();
    // Its names for Excel's functions, which Excel does not know.
    assert_eq!(
        book.input(s, at("D41")).as_deref(),
        Some("=CEILING.MATH(4.3)")
    );
    assert_eq!(book.get(s, at("D41")), Some(&CellValue::Number(5.)));
    assert_eq!(book.name_formula("Rate", None), Some("0.25"));
    let rules = twin("rules-libreoffice.ods").book;
    assert_eq!(rules.name_formula("Unseen", None), Some("Rate*2"));
    assert_eq!(
        rules.name_formula("Both", None),
        Some("Rules!$A$2,'Other sheet'!$E$2:$E$9")
    );
}

/// LibreOffice's own .ods and Excel's of the same workbook are one book
/// where it is cells.
#[test]
fn a_libreoffice_file_has_the_cells_of_excels() {
    for name in ["looks", "rules", "formulas", "objects"] {
        let excels = twin(&format!("{name}.ods")).book;
        let other = twin(&format!("{name}-libreoffice.ods")).book;
        let mut compared = 0;
        for (a, b) in excels.sheet_ids().iter().zip(other.sheet_ids().iter()) {
            for row in 0..60 {
                for col in 0..12 {
                    let cell = CellRef::new(row, col);
                    let (x, y) = (excels.get(*a, cell), other.get(*b, cell));
                    if let (Some(CellValue::Number(x)), Some(CellValue::Number(y))) = (x, y) {
                        // Excel writes whole seconds.
                        assert!((x - y).abs() < 2e-5, "{name} {cell}");
                        compared += 1;
                    }
                }
            }
        }
        assert!(compared >= 5, "{name}: {compared}");
    }
}
