//! The cell formats a load and save used to drop (ROADMAP.md, 0.4-B),
//! through Excel's own file: `cell-formats.xlsx`, made by
//! `tools/oracle/windows/make-cell-formats.ps1`. Each is read into the
//! book, written back into the file and read again.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Book, CellRange, CellRef, CellStyle, GradientKind, HAlign, ReadingOrder, Script, SheetId,
    StyleName, StylePatch, Underline,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn entry(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
    Some(text)
}

/// The elements directly inside the first `<list>` of `xml`, each as
/// written: `<xf .../>` or `<xf ...>...</xf>`.
fn items(xml: &str, list: &str, item: &str) -> Vec<String> {
    let open = format!("<{list}");
    let start = xml.find(&open).unwrap_or_else(|| panic!("no {list}"));
    let end = xml[start..]
        .find(&format!("</{list}>"))
        .map_or(xml.len(), |e| start + e);
    let mut rest = &xml[xml[start..].find('>').unwrap() + start + 1..end];
    let mut out = Vec::new();
    let (tag, close) = (format!("<{item}"), format!("</{item}>"));
    while let Some(i) = rest.find(&tag) {
        let head_end = rest[i..].find('>').unwrap() + i;
        let stop = if rest[..head_end].ends_with('/') {
            head_end + 1
        } else {
            rest[i..].find(&close).unwrap() + i + close.len()
        };
        out.push(rest[i..stop].to_owned());
        rest = &rest[stop..];
    }
    out
}

fn attr(element: &str, name: &str) -> Option<String> {
    let head = &element[..element.find('>').unwrap()];
    let key = format!(" {name}=\"");
    let start = head.find(&key)? + key.len();
    Some(head[start..start + head[start..].find('"')?].to_owned())
}

/// The cell format (`cellXfs` entry) of a cell of the package at `path`,
/// by the sheet's part and the cell's address.
fn xf_of(path: &Path, sheet: &str, cell: &str) -> String {
    let xml = entry(path, sheet).unwrap();
    let key = format!("<c r=\"{cell}\"");
    let start = xml.find(&key).unwrap_or_else(|| panic!("no {cell}"));
    let s: usize = attr(&xml[start..], "s").map_or(0, |s| s.parse().unwrap());
    items(&entry(path, "xl/styles.xml").unwrap(), "cellXfs", "xf")[s].clone()
}

/// The name of the style a cell format is in.
fn style_name(path: &Path, xf: &str) -> String {
    let styles = entry(path, "xl/styles.xml").unwrap();
    let id = attr(xf, "xfId").unwrap();
    items(&styles, "cellStyles", "cellStyle")
        .iter()
        .find(|s| attr(s, "xfId").as_deref() == Some(&id))
        .and_then(|s| attr(s, "name"))
        .unwrap()
}

fn loaded(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn sheet(book: &Book, name: &str) -> SheetId {
    book.sheet_by_name(name).unwrap()
}

/// The fixture saved into a copy of itself, untouched.
fn resaved(dir: &Path) -> PathBuf {
    let source = fixture("cell-formats.xlsx");
    let book = loaded(&source);
    let out = dir.join("resaved.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&source)).unwrap();
    out
}

#[test]
fn cells_come_back_in_their_named_styles() {
    let dir = tempfile::tempdir().unwrap();
    let out = resaved(dir.path());
    let names = |path: &Path| {
        let book = loaded(path);
        let s = sheet(&book, "Styles");
        ["A1", "A2", "A3", "A4", "A5", "A6", "B1"]
            .map(|c| book.style_at(s, at(c)).named_style.map(StyleName::name))
    };
    let want = [
        Some("Good"),
        Some("Heading 1"),
        Some("MyStyle"),
        Some("Good"),
        None,
        Some("Tally"),
        None,
    ];
    assert_eq!(names(&fixture("cell-formats.xlsx")), want);
    assert_eq!(names(&out), want);

    // In the file: each cell's format names its style, and says which
    // parts are the cell's own as Excel said it.
    let sheet = "xl/worksheets/sheet1.xml";
    for (cell, name) in [
        ("A1", "Good"),
        ("A2", "Heading 1"),
        ("A3", "MyStyle"),
        ("A4", "Good"),
        ("A5", "Normal"),
        ("A6", "Tally"),
        ("B1", "Normal"),
    ] {
        assert_eq!(style_name(&out, &xf_of(&out, sheet, cell)), name, "{cell}");
    }
    let own = |cell: &str| {
        let xf = xf_of(&out, sheet, cell);
        [
            "applyNumberFormat",
            "applyFont",
            "applyFill",
            "applyBorder",
            "applyAlignment",
            "applyProtection",
        ]
        .into_iter()
        .filter(|a| attr(&xf, a).as_deref() == Some("1"))
        .collect::<Vec<_>>()
    };
    for cell in ["A1", "A2", "A3", "A6"] {
        assert!(
            own(cell).is_empty(),
            "{cell} is all its style's: {:?}",
            own(cell)
        );
    }
    assert_eq!(own("A4"), ["applyFont"], "Good made italic by hand");

    // The styles themselves are as Excel wrote them, Tally's number
    // format included though the cells' formats are numbered anew.
    let styles = entry(&out, "xl/styles.xml").unwrap();
    let original = entry(&fixture("cell-formats.xlsx"), "xl/styles.xml").unwrap();
    assert_eq!(
        items(&styles, "cellStyles", "cellStyle"),
        items(&original, "cellStyles", "cellStyle")
    );
    let code_of = |styles: &str, xf: &str| {
        let id = attr(xf, "numFmtId").unwrap();
        items(styles, "numFmts", "numFmt")
            .iter()
            .find(|f| attr(f, "numFmtId").as_deref() == Some(&id))
            .and_then(|f| attr(f, "formatCode"))
    };
    let tally = items(&styles, "cellStyles", "cellStyle")
        .iter()
        .find(|s| attr(s, "name").as_deref() == Some("Tally"))
        .and_then(|s| attr(s, "xfId"))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let tally_xf = &items(&styles, "cellStyleXfs", "xf")[tally];
    assert_eq!(code_of(&styles, tally_xf).as_deref(), Some("0.000"));
    assert_eq!(
        code_of(&styles, &xf_of(&out, sheet, "A6")).as_deref(),
        Some("0.000")
    );
    assert_eq!(
        code_of(&styles, &xf_of(&out, sheet, "B1")).as_deref(),
        Some("0.0000")
    );
    // No mark the writer was given is left behind.
    assert!(!styles.contains("<charset"), "{styles}");
}

#[test]
fn formatting_a_styled_cell_keeps_its_style_and_overrides_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let mut book = loaded(&source);
    let s = sheet(&book, "Styles");
    // Bold over Good, a fill over Heading 1, and Good copied to a new cell.
    book.set_style(
        s,
        CellRange::new(at("A1"), at("A1")),
        StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        },
    );
    book.set_style(
        s,
        CellRange::new(at("A2"), at("A2")),
        StylePatch {
            fill: Some(Some(zcel_core::Color::rgb(0xFFFF00))),
            ..StylePatch::default()
        },
    );
    let good = book.style_at(s, at("A4"));
    book.set_style(
        s,
        CellRange::new(at("C3"), at("C3")),
        StylePatch::from_style(good),
    );
    book.set_input(s, at("C3"), "copied").unwrap();
    // Clearing formats puts a cell back in Normal.
    book.set_style(s, CellRange::new(at("A3"), at("A3")), StylePatch::clear());
    let out = dir.path().join("edited.xlsx");
    zcel_io::save_as(&book, s, &out, Some(&source)).unwrap();

    let sheet_part = "xl/worksheets/sheet1.xml";
    let a1 = xf_of(&out, sheet_part, "A1");
    assert_eq!(style_name(&out, &a1), "Good");
    assert_eq!(attr(&a1, "applyFont").as_deref(), Some("1"));
    assert_eq!(attr(&a1, "applyFill"), None, "the fill is still Good's");
    let a2 = xf_of(&out, sheet_part, "A2");
    assert_eq!(style_name(&out, &a2), "Heading 1");
    assert_eq!(attr(&a2, "applyFill").as_deref(), Some("1"));
    assert_eq!(attr(&a2, "applyFont"), None);
    let c3 = xf_of(&out, sheet_part, "C3");
    assert_eq!(style_name(&out, &c3), "Good");
    assert_eq!(attr(&c3, "applyFont").as_deref(), Some("1"), "italic");
    assert_eq!(style_name(&out, &xf_of(&out, sheet_part, "A3")), "Normal");

    let again = loaded(&out);
    let s = sheet(&again, "Styles");
    let a1 = again.style_at(s, at("A1"));
    assert!(a1.bold && a1.named_style == Some(StyleName::named("Good")));
    assert_eq!(again.style_at(s, at("A3")), CellStyle::default());
}

#[test]
fn a_book_written_from_scratch_keeps_the_looks_of_styled_cells() {
    // There is no file to take the style's record from, so the cells are
    // written in Normal with the look they had.
    let dir = tempfile::tempdir().unwrap();
    let book = loaded(&fixture("cell-formats.xlsx"));
    let s = sheet(&book, "Styles");
    let out = dir.path().join("scratch.xlsx");
    zcel_io::save(&book, s, &out).unwrap();
    let styles = entry(&out, "xl/styles.xml").unwrap();
    assert!(!styles.contains("<charset"), "{styles}");
    assert_eq!(items(&styles, "cellStyles", "cellStyle").len(), 1);
    for xf in items(&styles, "cellXfs", "xf") {
        assert_eq!(attr(&xf, "xfId").as_deref(), Some("0"));
    }
    let again = loaded(&out);
    let t = sheet(&again, "Styles");
    // (Heading 1's colours are the theme's, and a book written from
    // scratch is in zcel's theme, not the file's.)
    for cell in ["A1", "A3", "A4", "A6"] {
        let (was, is) = (book.style_at(s, at(cell)), again.style_at(t, at(cell)));
        assert_eq!(is.named_style, None, "{cell}");
        assert_eq!(
            is,
            CellStyle {
                named_style: None,
                ..was
            },
            "{cell}"
        );
    }
    // Gradients need no file: they are written whole.
    let (f, g) = (sheet(&book, "Formats"), sheet(&again, "Formats"));
    for cell in ["A9", "A11", "A12"] {
        assert!(book.style_at(f, at(cell)).gradient.is_some());
        assert_eq!(
            again.style_at(g, at(cell)).gradient,
            book.style_at(f, at(cell)).gradient,
            "{cell}"
        );
    }
}

#[test]
fn the_formats_the_model_lacked_survive_a_load_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let out = resaved(dir.path());
    for path in [&source, &out] {
        let book = loaded(path);
        let s = sheet(&book, "Formats");
        let style = |cell: &str| book.style_at(s, at(cell));
        for cell in ["A1", "B1", "C1"] {
            assert_eq!(style(cell).h_align, HAlign::CenterAcross, "{cell}");
        }
        assert_eq!(style("A2").h_align, HAlign::Fill);
        assert_eq!(style("A3").underline, Underline::SingleAccounting);
        assert_eq!(style("A4").underline, Underline::DoubleAccounting);
        assert_eq!(style("A5").script, Script::Superscript);
        assert_eq!(style("A6").script, Script::Subscript);
        assert_eq!(style("A7").reading_order, ReadingOrder::RightToLeft);
        assert_eq!(style("A8").reading_order, ReadingOrder::LeftToRight);
        assert_eq!(style("A2").reading_order, ReadingOrder::Context);

        let gradient = |cell: &str| style(cell).gradient.unwrap().gradient();
        let linear = gradient("A9");
        assert_eq!(linear.kind, GradientKind::Linear { degree: 0. });
        assert_eq!(
            linear
                .stops
                .iter()
                .map(|(at, c)| (*at, c.to_rgb()))
                .collect::<Vec<_>>(),
            [(0., 0xFF0000), (1., 0xFFFF00)]
        );
        let three = gradient("A10");
        assert_eq!(three.kind, GradientKind::Linear { degree: 90. });
        assert_eq!(
            three.stops.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [0., 0.5, 1.]
        );
        // Theme colours, the last one tinted, remembered as such.
        assert_eq!(three.stops[0].1.theme(), Some((4, 0.)));
        assert_eq!(three.stops[1].1.theme(), Some((0, 0.)));
        let (index, tint) = three.stops[2].1.theme().unwrap();
        assert!(index == 4 && (tint - 0.4).abs() < 1e-3);
        assert_eq!(
            gradient("A11").kind,
            GradientKind::Path {
                left: 0.5,
                right: 0.5,
                top: 0.5,
                bottom: 0.5
            }
        );
        assert_eq!(
            gradient("A12").kind,
            GradientKind::Path {
                left: 0.,
                right: 0.,
                top: 0.,
                bottom: 0.
            }
        );
        assert_eq!(style("A9").fill, None, "a gradient is not a colour");
    }

    // In the file, as Excel wrote them.
    let sheet = "xl/worksheets/sheet2.xml";
    let alignment = |cell: &str| {
        let xf = xf_of(&out, sheet, cell);
        let start = xf.find("<alignment").unwrap_or_else(|| panic!("{xf}"));
        xf[start..xf[start..].find("/>").unwrap() + start + 2].to_owned()
    };
    assert_eq!(
        alignment("A1"),
        r#"<alignment horizontal="centerContinuous"/>"#
    );
    assert_eq!(
        alignment("C1"),
        r#"<alignment horizontal="centerContinuous"/>"#
    );
    assert_eq!(alignment("A2"), r#"<alignment horizontal="fill"/>"#);
    assert_eq!(alignment("A7"), r#"<alignment readingOrder="2"/>"#);
    assert_eq!(alignment("A8"), r#"<alignment readingOrder="1"/>"#);
    let styles = entry(&out, "xl/styles.xml").unwrap();
    let original = entry(&source, "xl/styles.xml").unwrap();
    let font = |cell: &str| {
        let id: usize = attr(&xf_of(&out, sheet, cell), "fontId")
            .unwrap()
            .parse()
            .unwrap();
        items(&styles, "fonts", "font")[id].clone()
    };
    assert!(font("A3").contains(r#"<u val="singleAccounting"/>"#));
    assert!(font("A4").contains(r#"<u val="doubleAccounting"/>"#));
    assert!(font("A5").contains(r#"<vertAlign val="superscript"/>"#));
    assert!(font("A6").contains(r#"<vertAlign val="subscript"/>"#));
    let fill = |styles: &str, path: &Path, cell: &str| {
        let id: usize = attr(&xf_of(path, sheet, cell), "fillId")
            .unwrap()
            .parse()
            .unwrap();
        items(styles, "fills", "fill")[id].clone()
    };
    // Byte for byte but for a tint, which zcel keeps to a millionth.
    for cell in ["A9", "A11", "A12"] {
        assert_eq!(
            fill(&styles, &out, cell),
            fill(&original, &source, cell),
            "{cell}"
        );
        assert_eq!(
            attr(&xf_of(&out, sheet, cell), "applyFill").as_deref(),
            Some("1")
        );
    }
    assert_eq!(
        fill(&styles, &out, "A10"),
        r#"<fill><gradientFill degree="90"><stop position="0"><color theme="4"/></stop><stop position="0.5"><color theme="0"/></stop><stop position="1"><color theme="4" tint="0.399976"/></stop></gradientFill></fill>"#
    );
    assert!(!styles.contains("<charset"), "{styles}");
}

#[test]
fn a_gradient_in_a_named_style_is_written_with_both() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let mut book = loaded(&source);
    let (s, f) = (sheet(&book, "Styles"), sheet(&book, "Formats"));
    let gradient = book.style_at(f, at("A9")).gradient;
    book.set_style(
        s,
        CellRange::new(at("A1"), at("A1")),
        StylePatch {
            gradient: Some(gradient),
            ..StylePatch::default()
        },
    );
    let out = dir.path().join("both.xlsx");
    zcel_io::save_as(&book, s, &out, Some(&source)).unwrap();
    let xf = xf_of(&out, "xl/worksheets/sheet1.xml", "A1");
    assert_eq!(style_name(&out, &xf), "Good");
    assert_eq!(attr(&xf, "applyFill").as_deref(), Some("1"));
    let again = loaded(&out);
    let a1 = again.style_at(sheet(&again, "Styles"), at("A1"));
    assert_eq!(a1.gradient, gradient);
    assert_eq!(a1.named_style, Some(StyleName::named("Good")));
}

#[test]
fn dbnum_and_locale_general_number_formats_survive() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let out = resaved(dir.path());
    let want = [
        "[DBNum1][$-411]General",
        "[DBNum2][$-804]General",
        "[DBNum3][$-411]0",
        "[$-412]General",
        "[$-411]ggge\"年\"m\"月\"d\"日\"",
    ];
    for path in [&source, &out] {
        let book = loaded(path);
        let s = sheet(&book, "Numbers");
        for (row, code) in want.iter().enumerate() {
            let cell = CellRef::new(row as u32, 0);
            assert_eq!(
                book.format_at(s, cell).map(|f| f.code()),
                Some(*code),
                "A{}",
                row + 1
            );
        }
    }
    let styles = entry(&out, "xl/styles.xml").unwrap();
    for (row, code) in want.iter().enumerate() {
        let xf = xf_of(&out, "xl/worksheets/sheet3.xml", &format!("A{}", row + 1));
        let id = attr(&xf, "numFmtId").unwrap();
        let written = items(&styles, "numFmts", "numFmt")
            .iter()
            .find(|f| attr(f, "numFmtId").as_deref() == Some(&id))
            .and_then(|f| attr(f, "formatCode"))
            .unwrap();
        assert_eq!(written.replace("&quot;", "\""), *code);
    }
    // General itself is still no format at all.
    let book = loaded(&out);
    assert_eq!(book.format_at(sheet(&book, "Styles"), at("A5")), None);
}

/// Whether the package has the part cell checkboxes point into, with its
/// relationship and content type.
fn has_feature_bag(path: &Path) -> bool {
    let part = entry(path, "xl/featurePropertyBag/featurePropertyBag.xml");
    let rels = entry(path, "xl/_rels/workbook.xml.rels").unwrap();
    let types = entry(path, "[Content_Types].xml").unwrap();
    let rel = rels
        .matches("featurePropertyBag/featurePropertyBag.xml")
        .count();
    let kind = types
        .matches("/xl/featurePropertyBag/featurePropertyBag.xml")
        .count();
    assert!(rel <= 1 && kind <= 1, "named once: {rels} {types}");
    assert_eq!(part.is_some(), rel == 1, "{rels}");
    assert_eq!(part.is_some(), kind == 1, "{types}");
    part.is_some_and(|p| p.contains(r#"<bag type="Checkbox"/>"#))
}

#[test]
fn cell_checkboxes_survive_a_load_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let out = resaved(dir.path());
    for path in [&source, &out] {
        let book = loaded(path);
        let s = sheet(&book, "Checks");
        for cell in ["A1", "A2", "A3", "A4"] {
            assert!(book.style_at(s, at(cell)).checkbox, "{cell}");
        }
        assert!(!book.style_at(s, at("B1")).checkbox);
        assert!(book.style_at(s, at("A4")).bold, "a bold checkbox");
        assert_eq!(
            book.get(s, at("A1")),
            Some(&zcel_core::CellValue::Bool(true))
        );
        // Excel puts FALSE into an empty cell it makes a checkbox.
        assert_eq!(
            book.get(s, at("A3")),
            Some(&zcel_core::CellValue::Bool(false))
        );
        assert!(has_feature_bag(path));
    }
    let sheet = "xl/worksheets/sheet4.xml";
    for cell in ["A1", "A2", "A3", "A4"] {
        let xf = xf_of(&out, sheet, cell);
        assert!(
            xf.contains(r#"<xfpb:xfComplement i="0"/>"#)
                && xf.contains("{C7286773-470A-42A8-94C5-96B5CB345126}"),
            "{cell}: {xf}"
        );
    }
    assert_eq!(
        entry(&out, "xl/featurePropertyBag/featurePropertyBag.xml"),
        entry(&source, "xl/featurePropertyBag/featurePropertyBag.xml"),
        "the file's own part"
    );
}

#[test]
fn checkboxes_are_written_into_a_new_book_and_a_file_that_had_none() {
    let dir = tempfile::tempdir().unwrap();
    let tick = |book: &mut Book, s: SheetId| {
        book.set_input(s, at("B2"), "TRUE").unwrap();
        book.set_style(
            s,
            CellRange::new(at("B2"), at("B3")),
            StylePatch {
                checkbox: Some(true),
                ..StylePatch::default()
            },
        );
    };
    let check = |path: &Path| {
        assert!(has_feature_bag(path));
        let book = zcel_io::load(path).unwrap().book;
        let s = book.first_sheet();
        assert!(book.style_at(s, at("B2")).checkbox && book.style_at(s, at("B3")).checkbox);
        assert!(!book.style_at(s, at("A1")).checkbox);
    };
    // A new book, written from scratch.
    let mut book = Book::new();
    let s = book.first_sheet();
    tick(&mut book, s);
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, s, &fresh).unwrap();
    check(&fresh);
    // A file of Excel's with no checkbox in it.
    let source = fixture("default-font-arial.xlsx");
    assert!(!has_feature_bag(&source));
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    tick(&mut book, s);
    let into = dir.path().join("into.xlsx");
    zcel_io::save_as(&book, s, &into, Some(&source)).unwrap();
    check(&into);
    // And saved again into that, the part is there once.
    let book = zcel_io::load(&into).unwrap().book;
    let twice = dir.path().join("twice.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &twice, Some(&into)).unwrap();
    check(&twice);
}

/// Writes the saves Excel is asked to open (`open-check.ps1`): run with
/// `ZCEL_ORACLE_DIR` set and `--ignored`.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let source = fixture("cell-formats.xlsx");
    let book = loaded(&source);
    let s = sheet(&book, "Styles");
    zcel_io::save_as(
        &book,
        s,
        &out.join("cell-formats-resaved.xlsx"),
        Some(&source),
    )
    .unwrap();
    zcel_io::save(&book, s, &out.join("cell-formats-scratch.xlsx")).unwrap();
    // Edited: a style overridden, a gradient in a style, a checkbox added.
    let mut edited = book.clone();
    let gradient = edited
        .style_at(sheet(&edited, "Formats"), at("A9"))
        .gradient;
    edited.set_style(
        s,
        CellRange::new(at("A1"), at("A1")),
        StylePatch {
            bold: Some(true),
            gradient: Some(gradient),
            ..StylePatch::default()
        },
    );
    edited.set_style(
        s,
        CellRange::new(at("C5"), at("C6")),
        StylePatch {
            checkbox: Some(true),
            ..StylePatch::default()
        },
    );
    zcel_io::save_as(
        &edited,
        s,
        &out.join("cell-formats-edited.xlsx"),
        Some(&source),
    )
    .unwrap();
    // A checkbox put into a file that had none.
    let plain = fixture("default-font-arial.xlsx");
    let mut book = zcel_io::load(&plain).unwrap().book;
    let s = book.first_sheet();
    book.set_input(s, at("C2"), "TRUE").unwrap();
    book.set_style(
        s,
        CellRange::new(at("C2"), at("C3")),
        StylePatch {
            checkbox: Some(true),
            ..StylePatch::default()
        },
    );
    zcel_io::save_as(
        &book,
        s,
        &out.join("checkbox-into-plain.xlsx"),
        Some(&plain),
    )
    .unwrap();
}
