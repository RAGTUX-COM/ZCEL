//! Workbooks saved as .xls and read again are the same workbooks, but for
//! what the format has no room for.

mod saved;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use saved::{Alike, fixture, part};
use zcel_core::{Book, CellRange, CellRef};

const ALIKE: Alike = Alike {
    input: str::to_owned,
    look: saved::without_font_numbers,
    code: str::to_owned,
};

#[test]
#[ignore = "reads what Excel made of the files"]
fn what_excel_reads() {
    saved::print_what_came_back("xls", &ALIKE);
}

#[test]
fn values_and_formulas_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (found, all) = saved::all_differences(&saved::folder(&dir), "xls", &ALIKE);
    assert_eq!(found, saved::listed(LOSSES), "\n{}", all.join("\n"));
}

/// What is not the same, by kind and workbook.
#[rustfmt::skip]
const LOSSES: &[(&str, &[(&str, usize)])] = &[
    // What of data bars came after Excel 2007, and rules that read other sheets.
    ("condition", &[
        ("corpus-conditional.xlsx", 10),
        ("twins-rules.ods.xlsx", 7),
    ]),
    // LET, LAMBDA and what else has no older form is `=#VALUE!`; names of
    // tables are their cells.
    ("input", &[
        ("corpus-functions2.xlsx", 6),
        ("corpus-lambda.xlsx", 55),
        ("corpus-structured.xlsx", 29),
        ("corpus-tables.xlsx", 7),
        ("twins-formulas.ods.xlsx", 1),
        ("twins-formulas.xlsx", 10),
    ]),
    // A theme's color in part of a cell's text is the color itself.
    ("runs", &[
        ("corpus-rich-text.xlsx", 2),
        ("twins-looks.ods.xlsx", 1),
        ("twins-looks.xlsx", 1),
    ]),
    // As their values.
    ("shows", &[
        ("corpus-external.xlsx", 1),
        ("corpus-functions2.xlsx", 8),
        ("corpus-functions3.xlsx", 3),
        ("corpus-lambda.xlsx", 51),
        ("corpus-references.xlsx", 1),
        ("corpus-structured.xlsx", 3),
        ("corpus-values.xlsx", 1),
        ("twins-formulas.ods.xlsx", 1),
        ("twins-formulas.xlsx", 1),
    ]),
    // A list on another sheet, which Excel leaves out too.
    ("validation", &[
        ("corpus-validation.xlsx", 1),
        ("twins-rules.ods.xlsx", 1),
    ]),
    // A blocked spill has the one value that an older Excel shows; a missing
    // workbook's cell has no value to keep.
    ("value", &[
        ("corpus-external.xlsx", 1),
        ("corpus-functions2.xlsx", 8),
        ("corpus-functions3.xlsx", 3),
        ("corpus-lambda.xlsx", 51),
        ("corpus-references.xlsx", 1),
        ("corpus-structured.xlsx", 3),
        ("corpus-values.xlsx", 1),
        ("twins-formulas.ods.xlsx", 1),
        ("twins-formulas.xlsx", 1),
    ]),
];

fn left_out(from: &Path) -> Vec<&'static str> {
    let book = zcel_io::load(from).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &path, Some(from), options);
    let all = made.unwrap().left_out().to_vec();
    assert!(!path.exists());
    all
}

/// `from` saved as .xls, and that as .xlsx, to look into.
fn there_and_back(from: &Path, dir: &Path) -> PathBuf {
    let book = zcel_io::load(from).unwrap().book;
    let path = dir.join("a.xls");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(from)).unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let back = dir.join("back.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &back, Some(&path)).unwrap();
    back
}

/// A copy of a fixture with other text in one of its parts.
fn changed(fixture_name: &str, to: &Path, part: &str, change: impl Fn(String) -> String) {
    let from = std::fs::File::open(fixture(fixture_name)).unwrap();
    let mut from = zip::ZipArchive::new(from).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let mut found = false;
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == part {
            found = true;
            data = change(String::from_utf8(data).unwrap()).into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&data).unwrap();
    }
    assert!(found, "{part}");
    out.finish().unwrap();
}

/// What the file will not hold is said before it is written: none of it
/// goes without a word.
#[test]
fn each_thing_left_out_has_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=1+1").unwrap();
    let plain = saved::saved(&book, dir.path(), "plain.xlsx");
    assert_eq!(left_out(&plain), Vec::<&str>::new());
    for (name, what) in [
        // Those of Excel 2016 and later: treemaps, funnels and their like.
        ("excel-oracle/chart-ex.xlsx", "charts"),
        (
            "excel-oracle/secondary-axes.xlsx",
            "axes of charts that cross at the least value",
        ),
        ("excel-oracle/smartart.xlsx", "SmartArt and slicers"),
        ("excel-oracle/pictures.xlsx", "the picture behind a sheet"),
        (
            "excel-oracle/threads-src.xlsx",
            "threads of comments, which become notes",
        ),
        (
            "excel-oracle/cell-formats.xlsx",
            "checkboxes, which become TRUE and FALSE",
        ),
        (
            "excel-oracle/pivot-show-rank-desc.xlsx",
            "calculations of PivotTables newer than Excel 2007, such as ranks and percentages of a parent",
        ),
        ("excel-oracle/slicers-table.xlsx", "slicers"),
        (
            "excel-oracle/header-picture.xlsx",
            "pictures in headers and footers",
        ),
        ("excel-oracle/phonetic.xlsx", "phonetic guides"),
        ("excel-oracle/views.xlsx", "custom views"),
        (
            "excel-oracle/outline-ops.xlsx",
            "the sorting a table or a sheet remembers",
        ),
        ("metafiles/objects.xlsx", "embedded objects"),
        (
            "corpus/conditional.xlsx",
            "the borders, axes and negative values of data bars",
        ),
        ("corpus/validation.xlsx", "some of the rules for input"),
        (
            "excel-oracle/rich-edit.xlsx",
            "the exact colors of some text within cells",
        ),
    ] {
        let all = left_out(&fixture(name));
        assert!(all.contains(&what), "{name}: {all:?}");
    }
    for name in [
        "corpus/charts.xlsx",
        "corpus/tables.xlsx",
        "excel-oracle/chart-extras.xlsx",
        "excel-oracle/chart-sheets.xlsx",
        "twins/objects.xls",
    ] {
        assert_eq!(left_out(&fixture(name)), Vec::<&str>::new(), "{name}");
    }
}

/// The same of what a chart has.
#[test]
fn what_charts_lose_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let long = format!(
        "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx></c:title>",
        "long ".repeat(60)
    );
    let picture = "</c:valAx><c:spPr><a:blipFill/>";
    let round = r#"<c:roundedCorners val="1"/><c:chart>"#;
    for (from, to, what) in [
        ("<c:chart>", round, "rounded corners of charts"),
        (
            "<c:chart>",
            &format!("<c:chart>{long}"),
            "the ends of long titles in charts",
        ),
        (
            "</c:valAx><c:spPr><a:noFill/>",
            picture,
            "pictures charts are filled with",
        ),
    ] {
        changed(
            "excel-oracle/charts-src.xlsx",
            &path,
            "xl/charts/chart1.xml",
            |text| {
                let text = cut(&text, "<c:roundedCorners", "/>");
                let text = cut(&text, "<c:title>", "</c:title>");
                assert!(text.contains(from), "{from}");
                text.replacen(from, to, 1)
            },
        );
        let all = left_out(&path);
        assert!(all.contains(&what), "{what}: {all:?}");
    }
}

/// `text` without its first piece from `start` to `end`.
fn cut(text: &str, start: &str, end: &str) -> String {
    let Some(from) = text.find(start) else {
        return text.to_owned();
    };
    let to = from + text[from..].find(end).unwrap() + end.len();
    text[..from].to_owned() + &text[to..]
}

/// A sheet larger than the format's 65,536 rows and 256 columns loses
/// what is past them, and says so.
#[test]
fn what_is_past_the_last_row_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let last = CellRef::new(65_535, 255);
    book.set_input(sheet, last, "in").unwrap();
    book.set_input(sheet, CellRef::new(0, 0), "=A65536&A65537")
        .unwrap();
    let path = saved::saved(&book, dir.path(), "a.xlsx");
    let all = left_out(&path);
    assert!(
        all.iter().any(|w| w.starts_with("references past")),
        "{all:?}"
    );
    book.set_input(sheet, CellRef::new(0, 0), "=A65536")
        .unwrap();
    assert_eq!(
        left_out(&saved::saved(&book, dir.path(), "a.xlsx")),
        Vec::<&str>::new()
    );
    for far in [CellRef::new(65_536, 0), CellRef::new(0, 256)] {
        let mut book = book.clone();
        book.set_input(sheet, far, "out").unwrap();
        let path = saved::saved(&book, dir.path(), "a.xlsx");
        assert_eq!(left_out(&path), ["what is past row 65,536 or column IV"]);
        let again = zcel_io::load(&saved::saved(&book, dir.path(), "a.xls"));
        let again = again.unwrap().book;
        let sheet = again.first_sheet();
        assert_eq!(again.input(sheet, last).as_deref(), Some("in"));
        assert_eq!(again.len(sheet), 2);
    }
}

/// A workbook opened from an .xls goes back into it.
#[test]
fn a_file_is_saved_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    std::fs::copy(fixture("twins/formulas.xls"), &path).unwrap();
    let mut loaded = zcel_io::load(&path).unwrap();
    let summary = loaded.report.summary().unwrap_or_default();
    assert!(!summary.contains("read only"), "{summary}");
    let sheet = loaded.book.first_sheet();
    let far = CellRef::new(500, 20);
    loaded.book.set_input(sheet, far, "=SUM(1,2)").unwrap();
    zcel_io::save(&loaded.book, sheet, &path).unwrap();
    // A compound file, not a package with another name.
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(
        again.input(again.first_sheet(), far).as_deref(),
        Some("=SUM(1,2)")
    );
}

/// Excel encrypts an .xls in ways of its own, which zcel does not write:
/// it says so, and does not leave the password out.
#[test]
fn a_password_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.xls");
    let options = zcel_io::SaveOptions {
        password: zcel_io::Password::new("secret".to_owned()),
        ..zcel_io::SaveOptions::default()
    };
    let book = Book::new();
    let refused = zcel_io::save_with(&book, book.first_sheet(), &path, None, options).unwrap_err();
    assert!(
        matches!(refused, zcel_io::Error::PasswordInLegacyWorkbook),
        "{refused}"
    );
    assert!(!path.exists());
}

/// Every kind of filter comes back, the ones Excel 2007 added in the
/// records it added for them.
#[test]
fn filters_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from.xlsx");
    let columns = [
        r#"<filterColumn colId="0"><filters blank="1"><filter val="3"/><filter val="t1"/><filter val="t2"/></filters></filterColumn>"#,
        r#"<filterColumn colId="1"><top10 val="3" filterVal="4"/></filterColumn>"#,
        r#"<filterColumn colId="2"><top10 top="0" percent="1" val="20" filterVal="1"/></filterColumn>"#,
        r#"<filterColumn colId="3"><filters blank="1"/></filterColumn>"#,
        r#"<filterColumn colId="4"><customFilters><customFilter operator="notEqual" val=" "/></customFilters></filterColumn>"#,
        r#"<filterColumn colId="5"><dynamicFilter type="aboveAverage" val="3"/></filterColumn>"#,
        r#"<filterColumn colId="6"><iconFilter iconSet="3Arrows" iconId="1"/></filterColumn>"#,
        r#"<filterColumn colId="7"><customFilters and="1"><customFilter operator="notEqual" val="t*"/><customFilter operator="lessThan" val="5"/></customFilters></filterColumn>"#,
    ]
    .concat();
    let filter = format!(r#"<autoFilter ref="A1:H9">{columns}</autoFilter>"#);
    changed(
        "excel-oracle/watches.xlsx",
        &from,
        "xl/worksheets/sheet1.xml",
        |xml| xml.replace("</sheetData>", &format!("</sheetData>{filter}")),
    );
    let book = zcel_io::load(&from).unwrap().book;
    let as_xlsx = dir.path().join("as.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &as_xlsx, Some(&from)).unwrap();
    let filters = |path: &Path| -> Vec<String> {
        let xml = part(path, "xl/worksheets/sheet1.xml");
        let at = xml.find("<autoFilter").unwrap();
        let end = xml.find("</autoFilter>").unwrap();
        xml[at..end]
            .split("<filterColumn")
            .map(str::to_owned)
            .collect()
    };
    let expected = filters(&as_xlsx);
    assert_eq!(expected.len(), 9);
    assert_eq!(filters(&there_and_back(&from, dir.path())), expected);
}

/// A thread of comments becomes a note that has all of it.
#[test]
fn threads_become_notes() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/threads-src.xlsx");
    assert_eq!(left_out(&from), ["threads of comments, which become notes"]);
    let back = zcel_io::load(&there_and_back(&from, dir.path()))
        .unwrap()
        .book;
    let note = back
        .note_at(back.first_sheet(), "B2".parse().unwrap())
        .unwrap();
    assert_eq!(note.text, "Is this right?\nExcel User:\nYes, checked.");
}

/// A line break in a header is the one character Excel has for it.
#[test]
fn headers_keep_their_lines() {
    let dir = tempfile::tempdir().unwrap();
    let back = there_and_back(&fixture("excel-oracle/header-pictures.xlsx"), dir.path());
    let xml = part(&back, "xl/worksheets/sheet2.xml");
    assert!(xml.contains("&amp;G\nBelow&amp;RPlain"), "{xml}");
}

/// An array of more numbers than a record holds is in the one after it.
#[test]
fn long_arrays_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let numbers: Vec<String> = (0..2000).map(|n| (n % 10).to_string()).collect();
    let formula = format!("=SUM({{{}}})", numbers.join(";"));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), &formula).unwrap();
    let again = zcel_io::load(&saved::saved(&book, dir.path(), "a.xls"))
        .unwrap()
        .book;
    let sheet = again.first_sheet();
    assert_eq!(
        again.input(sheet, CellRef::new(0, 0)).as_deref(),
        Some(&*formula)
    );
}

/// The author, the title and the rest of what a workbook says of itself.
#[test]
fn properties_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from.xlsx");
    changed(
        "excel-oracle/watches.xlsx",
        &from,
        "docProps/core.xml",
        |xml| {
            let end = xml.find("</cp:coreProperties>").unwrap();
            let start = xml.find("<cp:coreProperties").unwrap();
            let open = start + xml[start..].find('>').unwrap() + 1;
            format!(
                "{}<dc:title>Žluté a 日本</dc:title><dc:subject>Of it</dc:subject><cp:keywords>one two</cp:keywords>{}",
                &xml[..open],
                &xml[end..]
            )
        },
    );
    let core = part(&there_and_back(&from, dir.path()), "docProps/core.xml");
    for said in ["Žluté a 日本", "Of it", "one two"] {
        assert!(core.contains(said), "{core}");
    }
}

/// Files whose numbers are out of all bounds are refused or saved, and
/// nothing stops.
#[test]
fn odd_workbooks_do_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from.xlsx");
    let to = dir.path().join("a.xls");
    for (old, new) in [
        (
            "<sheetData",
            r#"<cols><col min="1" max="4294967295" width="1e300"/></cols><sheetData"#,
        ),
        (
            "<sheetData",
            r#"<cols><col min="9" max="2" width="-5" style="99999"/></cols><sheetData"#,
        ),
        (
            "</sheetData>",
            r#"</sheetData><mergeCells><mergeCell ref="A1:XFD1048576"/></mergeCells>"#,
        ),
        (
            "</sheetData>",
            r#"</sheetData><autoFilter ref="IU1:XFD9"><filterColumn colId="4294967295"><filters/></filterColumn></autoFilter>"#,
        ),
        (
            "</sheetData>",
            r#"</sheetData><conditionalFormatting sqref="A1:XFD1048576 B2"><cfRule type="top10" priority="-1" dxfId="70000" rank="4000000000"/></conditionalFormatting>"#,
        ),
        (
            "</sheetData>",
            r#"</sheetData><dataValidations><dataValidation type="list" sqref="XFD1048576"><formula1>"a,b"</formula1></dataValidation></dataValidations>"#,
        ),
        (
            "</sheetData>",
            r#"</sheetData><rowBreaks count="1"><brk id="4294967295" man="1"/></rowBreaks>"#,
        ),
        (
            "</sheetData>",
            r#"<row r="1048576" ht="1e9" s="70000" customHeight="1"><c r="XFD1048576" s="70000" t="s"><v>70000</v></c></row></sheetData>"#,
        ),
    ] {
        changed(
            "excel-oracle/watches.xlsx",
            &from,
            "xl/worksheets/sheet1.xml",
            |xml| xml.replacen(old, new, 1),
        );
        let Ok(loaded) = zcel_io::load(&from) else {
            continue;
        };
        let sheet = loaded.book.first_sheet();
        if zcel_io::save_as(&loaded.book, sheet, &to, Some(&from)).is_ok() {
            zcel_io::load(&to).unwrap_or_else(|e| panic!("{new}: {e}"));
        }
    }
}

/// The records of an .xls file.
fn records(path: &Path) -> Vec<(u16, Vec<u8>)> {
    let mut stream = Vec::new();
    let mut file = cfb::open(path).unwrap();
    let mut book = file.open_stream("/Workbook").unwrap();
    book.read_to_end(&mut stream).unwrap();
    let mut rest = &stream[..];
    let mut out = Vec::new();
    while let Some((head, data)) = rest.split_first_chunk::<4>() {
        let [a, b, c, d] = *head;
        let (data, after) = data.split_at(usize::from(u16::from_le_bytes([c, d])));
        out.push((u16::from_le_bytes([a, b]), data.to_vec()));
        rest = after;
    }
    out
}

/// What a file has beside the workbook is gone from it once it is saved
/// over, and is named before.
#[test]
fn what_is_beside_the_workbook_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    let path = saved::saved(&book, dir.path(), "a.xls");
    assert_eq!(left_out(&path), Vec::<&str>::new());
    let mut file = cfb::open_rw(&path).unwrap();
    for storage in ["/_VBA_PROJECT_CUR", "/MBD0001A2B3", "/MsoDataStore"] {
        file.create_storage(storage).unwrap();
    }
    for stream in ["/Ctls", "/Revision Log", "/XML", "/XCB"] {
        file.create_stream(stream).unwrap();
    }
    file.flush().unwrap();
    drop(file);
    let mut found = left_out(&path);
    assert_eq!(found[0], "macros");
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "ActiveX controls",
            "XML maps",
            "custom XML data",
            "embedded objects",
            "macros",
            "the history of changes",
            "toolbars",
        ]
    );
}

/// Cells merged over the last column are merged as far as there are any,
/// and one cell is none.
#[test]
fn merges_end_at_the_last_column() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    for (from, to) in [("IU1", "IX1"), ("IV3", "IX3"), ("B65536", "B65540")] {
        let cells = CellRange::new(from.parse().unwrap(), to.parse().unwrap());
        book.merge(sheet, cells).unwrap();
    }
    let records = records(&saved::saved(&book, dir.path(), "a.xls"));
    let merged: Vec<_> = records.iter().filter(|(kind, _)| *kind == 0xE5).collect();
    // How many there are, and the rows and columns of the one.
    let one = [1, 0, 0, 0, 0, 0, 254, 0, 255, 0].to_vec();
    assert_eq!(merged, [&(0xE5, one)]);
}

/// What the printer says of itself goes through, as it is.
#[test]
fn printer_settings_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    let path = saved::saved(&book, dir.path(), "a.xls");
    // Before the page's settings, longer than a record.
    let settings: Vec<u8> = (0..9000_u32).map(|n| (n % 251) as u8).collect();
    let whole = [&[0, 0], &settings[..]].concat();
    let (first, rest) = whole.split_at(8224);
    let printer = [(0x4D, first.to_vec()), (0x3C, rest.to_vec())];
    let mut all = records(&path);
    let at = all.iter().position(|(kind, _)| *kind == 0xA1).unwrap();
    all.splice(at..at, printer.clone());
    let stream: Vec<u8> = all
        .iter()
        .flat_map(|(kind, data)| {
            let size = data.len() as u16;
            [&kind.to_le_bytes(), &size.to_le_bytes(), &data[..]].concat()
        })
        .collect();
    let mut file = cfb::open_rw(&path).unwrap();
    let mut book = file.create_stream("/Workbook").unwrap();
    book.write_all(&stream).unwrap();
    drop(book);
    file.flush().unwrap();
    drop(file);

    let mut book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(1, 0), "2").unwrap();
    zcel_io::save(&book, sheet, &path).unwrap();
    let all = records(&path);
    let at = all.iter().position(|(kind, _)| *kind == 0xA1).unwrap();
    assert_eq!(all[at - 2..at], printer);
}

/// The colour of a note's box, which Excel writes with one digit for two
/// where it can.
#[test]
fn notes_keep_their_colors() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from.xlsx");
    for (said, back) in [("#af0", "#aaff00"), ("#12a4fe [40]", "#12a4fe")] {
        let looks = "xl/drawings/vmlDrawing1.vml";
        changed("excel-oracle/old-shapes.xlsx", &from, looks, |xml| {
            let (before, after) = xml.split_once("fillcolor=\"").unwrap();
            let (_, after) = after.split_once('"').unwrap();
            format!("{before}fillcolor=\"{said}\"{after}")
        });
        assert_eq!(left_out(&from), Vec::<&str>::new(), "{said}");
        let there = there_and_back(&from, dir.path());
        let xml = part(&there, looks).to_ascii_lowercase();
        assert!(xml.contains(&format!("fillcolor=\"{back}")), "{xml}");
    }
}

/// Excel works out which rows a text filter shows by a byte that says
/// whether the text is itself or a pattern: 1 or 0 for each comparison,
/// as in the files it writes.
#[test]
fn texts_of_filters_say_what_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from.xlsx");
    let to = dir.path().join("a.xls");
    for (operator, sign) in [
        ("lessThan", 1),
        ("equal", 2),
        ("lessThanOrEqual", 3),
        ("greaterThan", 4),
        ("notEqual", 5),
        ("greaterThanOrEqual", 6),
    ] {
        for (text, itself) in [("mango", 1), ("m*", 0)] {
            let filter = format!(
                r#"</sheetData><autoFilter ref="A1:B9"><filterColumn colId="0"><customFilters><customFilter operator="{operator}" val="{text}"/></customFilters></filterColumn></autoFilter>"#
            );
            changed(
                "excel-oracle/watches.xlsx",
                &from,
                "xl/worksheets/sheet1.xml",
                |xml| xml.replace("</sheetData>", &filter),
            );
            let book = zcel_io::load(&from).unwrap().book;
            zcel_io::save_as(&book, book.first_sheet(), &to, Some(&from)).unwrap();
            let all = records(&to);
            let (_, data) = all.iter().find(|(kind, _)| *kind == 0x009E).unwrap();
            // After the column and its flags.
            let condition = &data[4..14];
            assert_eq!(condition[..2], [6, sign], "{operator} {text}");
            assert_eq!(condition[6], text.len() as u8, "{operator} {text}");
            assert_eq!(condition[7], itself, "{operator} {text}");
        }
    }
}

/// A date a filter shows is written as Excel writes it: it refuses the
/// whole workbook for a record that is four bytes shorter.
#[test]
fn dates_of_filters_are_as_long_as_excel_wants() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/date-filters.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let to = dir.path().join("a.xls");
    zcel_io::save_as(&book, book.first_sheet(), &to, Some(&from)).unwrap();
    let dates: Vec<Vec<u8>> = records(&to)
        .into_iter()
        .filter(|(kind, data)| *kind == 0x087F && data[12] != 6)
        .map(|(_, data)| data[12..].to_vec())
        .collect();
    // All of 2024, a day of it and one second of a day.
    for date in [
        [
            0xE8, 7, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            0xE8, 7, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0,
        ],
        [
            0xE8, 7, 1, 0, 2, 0, 0, 0, 12, 0, 30, 0, 30, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0,
        ],
    ] {
        assert!(dates.contains(&date.to_vec()), "{date:?} in {dates:?}");
    }
    let shown = |path: &Path| {
        let sheet = part(path, "xl/worksheets/sheet6.xml");
        let at = sheet.find("<filters").unwrap();
        sheet[at..sheet.find("</filters>").unwrap()].to_owned()
    };
    let as_xlsx = dir.path().join("as.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &as_xlsx, Some(&from)).unwrap();
    assert_eq!(shown(&there_and_back(&from, dir.path())), shown(&as_xlsx));
}

/// The streams and storages of a VBA project with their bytes: what is in a
/// package's part, or in the storage of an .xls.
fn project(path: &Path) -> Vec<(String, Vec<u8>)> {
    let xls = path.extension().is_some_and(|e| e == "xls");
    let whole = if xls {
        std::fs::read(path).unwrap()
    } else {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut out = Vec::new();
        let mut entry = zip.by_name("xl/vbaProject.bin").unwrap();
        entry.read_to_end(&mut out).unwrap();
        out
    };
    let storage = if xls { "/_VBA_PROJECT_CUR" } else { "/" };
    let mut file = cfb::CompoundFile::open(std::io::Cursor::new(whole)).unwrap();
    let entries: Vec<_> = file.walk_storage(storage).unwrap().skip(1).collect();
    let mut out = Vec::new();
    for entry in entries {
        let mut data = Vec::new();
        if entry.is_stream() {
            let mut stream = file.open_stream(entry.path()).unwrap();
            stream.read_to_end(&mut data).unwrap();
        }
        let name = entry.path().strip_prefix(storage).unwrap();
        out.push((name.to_string_lossy().replace('\\', "/"), data));
    }
    out
}

/// `from` saved as `to`, with a cell of its own changed.
fn edited(from: &Path, to: &Path) {
    let mut book = zcel_io::load(from).unwrap().book;
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(40, 9), "edited")
        .unwrap();
    zcel_io::save_as(&book, sheet, to, Some(from)).unwrap();
}

/// The macros go from .xlsm to .xls and back byte by byte, and stay through
/// a save in place.
#[test]
fn macros_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("corpus/macros.xlsm");
    let macros = project(&from);
    assert!(macros.iter().any(|(name, _)| name == "VBA/dir"));
    assert_eq!(left_out(&from), Vec::<&str>::new());
    let (old, new) = (dir.path().join("a.xls"), dir.path().join("a.xlsm"));
    edited(&from, &old);
    assert_eq!(project(&old), macros);
    assert!(zcel_io::file_has_macros(&old, None));
    // What says that there are some, for Excel.
    assert_eq!(records(&old).iter().filter(|r| r.0 == 0x00D3).count(), 1);
    edited(&old, &old);
    assert_eq!(project(&old), macros);
    edited(&old, &new);
    assert_eq!(project(&new), macros);
    assert!(
        !parts_of(&new)
            .iter()
            .any(|(name, _)| name.contains("Signature"))
    );
    // And what has no room for them leaves them behind.
    let plain = dir.path().join("a.xlsx");
    edited(&old, &plain);
    assert!(!zcel_io::file_has_macros(&plain, None));
    edited(&plain, &old);
    assert!(!zcel_io::file_has_macros(&old, None));
    assert!(records(&old).iter().all(|r| r.0 != 0x00D3));
}

/// A project that is damaged is not half written, and is named.
#[test]
fn damaged_macros_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let from = with_signatures(dir.path(), &[]);
    let path = dir.path().join("damaged.xlsm");
    let mut entries = parts_of(&from);
    entries.retain(|(name, _)| name != "xl/vbaProject.bin");
    entries.push(("xl/vbaProject.bin".to_owned(), b"no compound file".to_vec()));
    zipped(&path, &entries);
    assert_eq!(left_out(&path), ["macros"]);
}

fn parts_of(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().into_owned(), data)
        })
        .collect()
}

fn zipped(path: &Path, entries: &[(String, Vec<u8>)]) {
    let mut out = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in entries {
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(name.as_str(), options).unwrap();
        out.write_all(data).unwrap();
    }
    out.finish().unwrap();
}

/// The bytes of a signature as a package has it: nine numbers, what is
/// signed, a certificate and two empty texts.
fn signature() -> Vec<u8> {
    let mut out = Vec::new();
    for value in [4_u32, 44, 4, 48, 0, 52, 0, 0, 54] {
        out.extend(value.to_le_bytes());
    }
    out.extend(b"signcert\0\0\0\0");
    out
}

/// A workbook with macros signed in the ways named: "", "Agile", "V3".
fn with_signatures(dir: &Path, ways: &[&str]) -> PathBuf {
    let path = dir.join("signed.xlsm");
    let mut entries = parts_of(&fixture("corpus/macros.xlsm"));
    let of = "http://schemas.microsoft.com/office/";
    let years = |way: &str| match way {
        "" => "2006",
        "Agile" => "2014",
        _ => "2020/07",
    };
    let mut links = String::new();
    let mut kinds = String::new();
    for way in ways {
        let year = years(way);
        links += &format!(
            r#"<Relationship Id="r{way}" Type="{of}{year}/relationships/vbaProjectSignature{way}" Target="vbaProjectSignature{way}.bin"/>"#
        );
        kinds += &format!(
            r#"<Override PartName="/xl/vbaProjectSignature{way}.bin" ContentType="application/vnd.ms-office.vbaProjectSignature{way}"/>"#
        );
        entries.push((format!("xl/vbaProjectSignature{way}.bin"), signature()));
    }
    let types = &mut entries[0];
    assert_eq!(types.0, "[Content_Types].xml");
    let text = String::from_utf8(std::mem::take(&mut types.1)).unwrap();
    types.1 = text.replace("</Types>", &(kinds + "</Types>")).into_bytes();
    entries.push((
        "xl/_rels/vbaProject.bin.rels".to_owned(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>"#)
            .into_bytes(),
    ));
    zipped(&path, &entries);
    path
}

/// The signature is over the macros alone, so it holds as long as they are
/// the same; the ways of signing newer than the format are named.
#[test]
fn the_signature_of_macros_goes_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let from = with_signatures(dir.path(), &[""]);
    assert_eq!(left_out(&from), Vec::<&str>::new());
    let (old, new) = (dir.path().join("a.xls"), dir.path().join("a.xlsm"));
    edited(&from, &old);
    edited(&old, &old);
    edited(&old, &new);
    let kept = parts_of(&new);
    let kept = kept.iter().find(|p| p.0 == "xl/vbaProjectSignature.bin");
    assert_eq!(kept.unwrap().1, signature());
    let types = part(&new, "[Content_Types].xml");
    assert!(types.contains("application/vnd.ms-office.vbaProjectSignature"));

    let all = with_signatures(dir.path(), &["", "Agile", "V3"]);
    assert_eq!(left_out(&all), ["the newer signatures of the macros"]);
}
