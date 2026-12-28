//! Saving into the file a book came from keeps every part zcel does not
//! model, byte for byte, and every worksheet element it does not own.
//! The fixtures are the Excel-saved corpus and the Excel-made workbook with
//! parts added the way Excel writes them.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::Book;

fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus"
    ));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xlsx" || e == "xlsm"))
        .collect();
    files.sort();
    files
}

fn corpus_file(name: &str) -> PathBuf {
    corpus()
        .into_iter()
        .find(|p| p.file_name().unwrap() == name)
        .unwrap_or_else(|| panic!("{name} in the corpus"))
}

fn excel_made() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

/// Every entry of the package at `path`, by name.
fn entries(path: &Path) -> HashMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = HashMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        out.insert(entry.name().unwrap().into_owned(), bytes);
    }
    out
}

fn xml(entries: &HashMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(
        entries
            .get(name)
            .unwrap_or_else(|| panic!("{name}"))
            .clone(),
    )
    .unwrap()
}

/// The root's children of an XML part: each one's local name and its text
/// as written.
fn children(xml: &str) -> Vec<(String, String)> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0;
    let mut out = Vec::new();
    let (mut start, mut name) = (0, String::new());
    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event().unwrap();
        let after = reader.buffer_position() as usize;
        match event {
            Event::Eof => return out,
            Event::Start(e) => {
                if depth == 1 {
                    start = before;
                    name = e.local_name().as_ref().to_owned();
                }
                depth += 1;
            }
            Event::Empty(e) if depth == 1 => {
                out.push((
                    e.local_name().as_ref().to_owned(),
                    xml[before..after].to_owned(),
                ));
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 1 {
                    out.push((std::mem::take(&mut name), xml[start..after].to_owned()));
                }
            }
            _ => {}
        }
    }
}

/// `source` written to `dir/name` with every XML entry passed through
/// `edit` and `extra` entries added.
fn patched(
    source: &Path,
    dir: &Path,
    name: &str,
    extra: &[(&str, &str)],
    mut edit: impl FnMut(&str, &mut String),
) -> PathBuf {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(source).unwrap()).unwrap();
    let path = dir.join(name);
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if let Ok(mut text) = String::from_utf8(bytes.clone()) {
            edit(&name, &mut text);
            bytes = text.into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    for (name, text) in extra {
        out.start_file(*name, options).unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    path
}

/// Parts zcel writes itself, whose bytes change on every save.
const OWNED_PARTS: &[&str] = &[
    "[Content_Types].xml",
    "xl/workbook.xml",
    "xl/_rels/workbook.xml.rels",
    "xl/styles.xml",
    "xl/sharedStrings.xml",
    "xl/metadata.xml",
    "xl/calcChain.xml",
];

/// Worksheet elements zcel writes itself, or merges.
const OWNED_ELEMENTS: &[&str] = &[
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "autoFilter",
    "mergeCells",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "legacyDrawing",
    "extLst",
];

/// `core.xml` without the date it was last saved.
fn undated(core: &[u8]) -> String {
    let core = String::from_utf8(core.to_vec()).unwrap();
    let from = core.find("<dcterms:modified").unwrap();
    let to = core.find("</dcterms:modified>").unwrap();
    format!("{}{}", &core[..from], &core[to..])
}

#[test]
fn every_corpus_file_keeps_the_parts_zcel_does_not_model() {
    let dir = tempfile::tempdir().unwrap();
    for path in corpus() {
        let file = path.file_name().unwrap().to_str().unwrap();
        // Saved from a copy beside it: a link without a drive is written with
        // the one it was on when the file is saved to another.
        let copy = dir.path().join(format!("from-{file}"));
        std::fs::copy(&path, &copy).unwrap();
        let path = copy;
        let book = zcel_io::load(&path).unwrap().book;
        let saved = dir.path().join(file);
        zcel_io::save_as(&book, book.first_sheet(), &saved, Some(&path)).unwrap();
        let (before, after) = (entries(&path), entries(&saved));

        for (name, bytes) in &before {
            // Sheet relationships are checked below, hyperlinks aside. Notes
            // (comments and their drawing) are the book's and written afresh.
            if OWNED_PARTS.contains(&name.as_str())
                || name.starts_with("xl/worksheets/_rels/")
                || name.starts_with("xl/comments")
                || name.contains("/vmlDrawing")
            {
                continue;
            }
            let Some(now) = after.get(name) else {
                panic!("{file}: {name} was dropped");
            };
            if name.starts_with("xl/worksheets/") && name.ends_with(".xml") {
                // Elements zcel does not own survive as written.
                let kept = children(&String::from_utf8(now.clone()).unwrap());
                for (element, text) in children(&String::from_utf8(bytes.clone()).unwrap()) {
                    if OWNED_ELEMENTS.contains(&element.as_str()) {
                        continue;
                    }
                    assert!(
                        kept.iter().any(|(_, t)| *t == text),
                        "{file}: {name} lost <{element}>: {text}"
                    );
                }
            } else if name == "docProps/core.xml" {
                // A save puts its date in, and changes nothing else.
                assert_eq!(undated(now), undated(bytes), "{file}: {name} changed");
            } else {
                assert_eq!(now, bytes, "{file}: {name} changed");
            }
        }
        // The calculation chain is Excel's to rebuild; the rest of the
        // package is still bound in.
        assert!(!after.contains_key("xl/calcChain.xml"), "{file}");
        let rels = xml(&after, "xl/_rels/workbook.xml.rels");
        assert!(!rels.contains("calcChain"), "{file}: {rels}");
        let types = xml(&after, "[Content_Types].xml");
        assert!(!types.contains("calcChain"), "{file}: {types}");
        for name in after.keys() {
            if name.ends_with(".xml") && !name.ends_with(".rels") && name != "[Content_Types].xml" {
                assert!(
                    types.contains(&format!("PartName=\"/{name}\"")),
                    "{file}: {name} has no content type"
                );
            }
        }
        // A sheet's relationships other than its hyperlinks (which zcel
        // writes afresh) survive as written.
        for (name, bytes) in &before {
            if !name.starts_with("xl/worksheets/_rels/") {
                continue;
            }
            let kept: Vec<(String, String)> = after
                .get(name)
                .map(|b| children(&String::from_utf8(b.clone()).unwrap()))
                .unwrap_or_default();
            for (_, rel) in children(&String::from_utf8(bytes.clone()).unwrap()) {
                if rel.contains("relationships/hyperlink\"")
                    || rel.contains("relationships/comments\"")
                    || rel.contains("relationships/vmlDrawing\"")
                {
                    continue;
                }
                assert!(
                    kept.iter().any(|(_, k)| *k == rel),
                    "{file}: {name} lost {rel}"
                );
            }
        }
        // The workbook keeps what Excel put around the sheets.
        let workbook = xml(&after, "xl/workbook.xml");
        assert!(workbook.contains("<fileVersion"), "{file}");
        assert!(workbook.contains(r#"fullCalcOnLoad="1""#), "{file}");
        if file == "macros.xlsm" {
            assert!(types.contains("macroEnabled.main+xml"), "{types}");
            assert_eq!(before["xl/vbaProject.bin"], after["xl/vbaProject.bin"]);
        }
    }
}

#[test]
fn renamed_added_and_deleted_sheets_each_keep_or_lose_their_own_parts() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus_file("tables.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let tables = book.first_sheet();
    book.rename_sheet(tables, "Renamed").unwrap();
    let extra = book.add_sheet(Some("Extra"), None).unwrap();
    book.set_input(extra, "A1".parse().unwrap(), "new").unwrap();
    let saved = dir.path().join("renamed.xlsx");
    zcel_io::save_as(&book, tables, &saved, Some(&source)).unwrap();

    let (before, after) = (entries(&source), entries(&saved));
    // The renamed sheet keeps its part, its table and its relationships.
    assert_eq!(
        before["xl/tables/table1.xml"],
        after["xl/tables/table1.xml"]
    );
    assert_eq!(
        before["xl/worksheets/_rels/sheet1.xml.rels"],
        after["xl/worksheets/_rels/sheet1.xml.rels"]
    );
    let sheet1 = xml(&after, "xl/worksheets/sheet1.xml");
    assert!(sheet1.contains(r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#));
    let workbook = xml(&after, "xl/workbook.xml");
    assert!(
        workbook.contains(r#"<sheet name="Renamed" sheetId="1" r:id="rId1"/>"#),
        "{workbook}"
    );
    // The new sheet gets a part, a relationship and a content type of its
    // own.
    assert!(
        workbook.contains(r#"<sheet name="Extra" sheetId="2" r:id="rId6"/>"#),
        "{workbook}"
    );
    let rels = xml(&after, "xl/_rels/workbook.xml.rels");
    assert!(rels.contains(r#"Id="rId6" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml""#), "{rels}");
    assert!(xml(&after, "xl/worksheets/sheet2.xml").contains("<sheetData>"));
    assert!(xml(&after, "[Content_Types].xml").contains(r#"PartName="/xl/worksheets/sheet2.xml""#));
    let again = zcel_io::load(&saved).unwrap().book;
    let names: Vec<&str> = again
        .sheet_ids()
        .iter()
        .map(|s| again.sheet_name(*s))
        .collect();
    assert_eq!(names, ["Renamed", "Extra"]);
    assert_eq!(
        again
            .display(again.sheet_ids()[1], "A1".parse().unwrap())
            .as_deref(),
        Some("new")
    );

    // Deleting the original sheet drops its part and relationships; the
    // sheet made in zcel is still there, and the file still opens.
    let mut book = again;
    let renamed = book.sheet_by_name("Renamed").unwrap();
    book.remove_sheet(renamed).unwrap();
    let deleted = dir.path().join("deleted.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &deleted, Some(&saved)).unwrap();
    let after = entries(&deleted);
    assert!(!after.contains_key("xl/worksheets/sheet1.xml"));
    assert!(!after.contains_key("xl/worksheets/_rels/sheet1.xml.rels"));
    let workbook = xml(&after, "xl/workbook.xml");
    assert!(
        workbook.contains(r#"<sheets><sheet name="Extra" sheetId="2" r:id="rId6"/></sheets>"#),
        "{workbook}"
    );
    assert!(!xml(&after, "xl/_rels/workbook.xml.rels").contains("sheet1.xml"));
    assert!(!xml(&after, "[Content_Types].xml").contains("sheet1.xml"));
    let again = zcel_io::load(&deleted).unwrap().book;
    assert_eq!(again.sheet_count(), 1);
}

#[test]
fn table_formats_stay_valid_while_conditional_formats_are_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    const TABLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Items" displayName="Items" ref="A1:B4" headerRowDxfId="1" dataDxfId="2"><autoFilter ref="A1:B4"/><tableColumns count="2"><tableColumn id="1" name="Item" dataDxfId="2"/><tableColumn id="2" name="Amount"/></tableColumns><tableStyleInfo name="TableStyleMedium2" showRowStripes="1"/></table>"#;
    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
    let path = patched(
        excel_made(),
        dir.path(),
        "table.xlsx",
        &[
            ("xl/tables/table1.xml", TABLE),
            ("xl/worksheets/_rels/sheet1.xml.rels", RELS),
        ],
        |name, xml| match name {
            "[Content_Types].xml" => {
                *xml = xml.replace(
                    "</Types>",
                    "<Override PartName=\"/xl/tables/table1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml\"/></Types>",
                );
            }
            "xl/styles.xml" => {
                // Three formats: one for a conditional rule, two for the
                // table.
                let dxfs = "<dxfs count=\"3\">\
                    <dxf><font><color rgb=\"FF9C0006\"/></font><fill><patternFill><bgColor rgb=\"FFFFC7CE\"/></patternFill></fill></dxf>\
                    <dxf><font><b/></font></dxf>\
                    <dxf><fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF00FF00\"/></patternFill></fill></dxf>\
                    </dxfs>";
                assert!(xml.contains("<dxfs count=\"0\"/>"), "{xml}");
                *xml = xml.replace("<dxfs count=\"0\"/>", dxfs);
            }
            "xl/worksheets/sheet1.xml" => {
                *xml = xml.replace(
                    "</sheetData>",
                    "</sheetData><conditionalFormatting sqref=\"B2:B3\"><cfRule type=\"cellIs\" dxfId=\"0\" priority=\"1\" operator=\"greaterThan\"><formula>1000</formula></cfRule></conditionalFormatting>",
                );
                *xml = xml.replace(
                    "</worksheet>",
                    "<tableParts count=\"1\"><tablePart r:id=\"rId1\"/></tableParts></worksheet>",
                );
            }
            _ => {}
        },
    );
    let book = zcel_io::load(&path).unwrap().book;
    assert_eq!(book.conditional_rules(book.first_sheet()).len(), 1);
    let saved = dir.path().join("table-again.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &saved, Some(&path)).unwrap();

    let after = entries(&saved);
    // The table's two formats come first, renumbered; the rule's follows.
    let table = xml(&after, "xl/tables/table1.xml");
    assert!(
        table.contains(r#"headerRowDxfId="0" dataDxfId="1""#),
        "{table}"
    );
    assert!(
        table.contains(r#"<tableColumn id="1" name="Item" dataDxfId="1"/>"#),
        "{table}"
    );
    let styles = xml(&after, "xl/styles.xml");
    let dxfs = children(&styles)
        .into_iter()
        .find(|(name, _)| name == "dxfs")
        .map(|(_, xml)| xml)
        .unwrap();
    assert!(dxfs.starts_with(r#"<dxfs count="3">"#), "{dxfs}");
    let formats: Vec<String> = children(&dxfs).into_iter().map(|(_, xml)| xml).collect();
    assert!(formats[0].contains("<b/>"), "{dxfs}");
    assert!(formats[1].contains("FF00FF00"), "{dxfs}");
    assert!(formats[2].contains("FFC7CE"), "{dxfs}");
    let sheet = xml(&after, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"dxfId="2""#), "{sheet}");
    assert!(sheet.contains("<tableParts"), "{sheet}");
}

#[test]
fn saving_an_xlsm_as_xlsx_drops_the_macros_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus_file("macros.xlsm");
    let book = zcel_io::load(&source).unwrap().book;
    let saved = dir.path().join("plain.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &saved, Some(&source)).unwrap();
    let after = entries(&saved);
    assert!(!after.contains_key("xl/vbaProject.bin"));
    let types = xml(&after, "[Content_Types].xml");
    assert!(types.contains("spreadsheetml.sheet.main+xml"), "{types}");
    assert!(!types.contains("macroEnabled"), "{types}");
    assert!(!xml(&after, "xl/_rels/workbook.xml.rels").contains("vbaProject"));
    // The document properties stay, but for the date of the save.
    let core = |path: &Path| zcel_io::load(path).unwrap().book.properties().clone();
    let (was, now) = (core(&source), core(&saved));
    assert_eq!((was.author, was.created), (now.author, now.created));
    assert!(zcel_io::load(&saved).unwrap().report.is_empty());
}

#[test]
fn a_book_not_loaded_from_a_package_is_written_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fresh.xlsx");
    std::fs::copy(corpus_file("charts.xlsx"), &path).unwrap();
    let mut book = Book::new();
    book.set_input(book.first_sheet(), "A1".parse().unwrap(), "1")
        .unwrap();
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let after = entries(&path);
    assert!(!after.contains_key("xl/charts/chart1.xml"));
    assert_eq!(zcel_io::load(&path).unwrap().book.sheet_count(), 1);
}

/// Threaded comments are read with their replies and, on a sheet whose
/// notes and threads did not change, carried through a save untouched,
/// with the drawing they share with anything else; a plain note on
/// another sheet is written afresh.
#[test]
fn threaded_comments_are_shown_and_kept_while_notes_are_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    const THREAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><threadedComment ref="B2" dT="2026-11-09T09:00:00.00" personId="{P1}" id="{C1}"><text>Is this right?</text></threadedComment><threadedComment ref="B2" dT="2026-11-09T09:05:00.00" personId="{P2}" id="{C2}" parentId="{C1}"><text>Yes, checked.</text></threadedComment></ThreadedComments>"#;
    const PERSONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><person displayName="Ada" id="{P1}" userId="ada" providerId="None"/><person displayName="Bob" id="{P2}" userId="bob" providerId="None"/></personList>"#;
    const LEGACY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>tc=Ada</author></authors><commentList><comment ref="B2" authorId="0"><text><t>[Threaded comment] Is this right?</t></text></comment></commentList></comments>"#;
    const VML: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml"><v:shape id="_x0000_s1025" type="#_x0000_t202"/></xml>"##;
    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments1.xml"/><Relationship Id="rId3" Type="http://schemas.microsoft.com/office/2017/10/relationships/threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>"#;
    let path = patched(
        excel_made(),
        dir.path(),
        "threaded.xlsx",
        &[
            ("xl/threadedComments/threadedComment1.xml", THREAD),
            ("xl/persons/person.xml", PERSONS),
            ("xl/comments1.xml", LEGACY),
            ("xl/drawings/vmlDrawing1.vml", VML),
            ("xl/worksheets/_rels/sheet1.xml.rels", RELS),
        ],
        |name, xml| match name {
            "[Content_Types].xml" => {
                *xml = xml.replace(
                    "</Types>",
                    "<Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>\
                     <Override PartName=\"/xl/comments1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
                     <Override PartName=\"/xl/threadedComments/threadedComment1.xml\" ContentType=\"application/vnd.ms-excel.threadedcomments+xml\"/>\
                     <Override PartName=\"/xl/persons/person.xml\" ContentType=\"application/vnd.ms-excel.person+xml\"/></Types>",
                );
            }
            "xl/_rels/workbook.xml.rels" => {
                *xml = xml.replace(
                    "</Relationships>",
                    "<Relationship Id=\"rId9\" Type=\"http://schemas.microsoft.com/office/2017/10/relationships/person\" Target=\"persons/person.xml\"/></Relationships>",
                );
            }
            "xl/worksheets/sheet1.xml" => {
                *xml = xml.replace("</worksheet>", "<legacyDrawing r:id=\"rId1\"/></worksheet>");
            }
            _ => {}
        },
    );
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let thread = book.note_at(budget, "B2".parse().unwrap()).unwrap();
    assert!(thread.threaded);
    assert_eq!(thread.author.as_deref(), Some("Ada"));
    assert_eq!(thread.text, "Is this right?");
    assert_eq!(thread.replies.len(), 1);
    assert_eq!(thread.replies[0].author.as_deref(), Some("Bob"));
    assert_eq!(thread.replies[0].text, "Yes, checked.");
    assert!(book.has_threaded_comments(budget));

    let data = book.sheet_by_name("Q1 Data").unwrap();
    book.set_note(
        data,
        "A1".parse().unwrap(),
        Some(zcel_core::Note::new("Plain note", Some("zcel"))),
    );
    let saved = dir.path().join("threaded-again.xlsx");
    zcel_io::save_as(&book, budget, &saved, Some(&path)).unwrap();
    let (before, after) = (entries(&path), entries(&saved));
    for part in [
        "xl/threadedComments/threadedComment1.xml",
        "xl/persons/person.xml",
        "xl/comments1.xml",
        "xl/drawings/vmlDrawing1.vml",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert_eq!(before[part], after[part], "{part}");
    }
    assert!(xml(&after, "xl/worksheets/sheet1.xml").contains("<legacyDrawing r:id=\"rId1\"/>"));
    // The plain note went into parts of its own, beside the kept ones.
    let sheet2_rels = xml(&after, "xl/worksheets/_rels/sheet2.xml.rels");
    assert!(sheet2_rels.contains("comments2.xml"), "{sheet2_rels}");
    assert!(after.contains_key("xl/comments2.xml"));
    let types = xml(&after, "[Content_Types].xml");
    assert!(types.contains("/xl/comments2.xml"), "{types}");
    assert_eq!(types.matches("Extension=\"vml\"").count(), 1, "{types}");

    let again = zcel_io::load(&saved).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert!(
        again
            .note_at(budget, "B2".parse().unwrap())
            .unwrap()
            .threaded
    );
    let data = again.sheet_by_name("Q1 Data").unwrap();
    assert_eq!(
        again
            .note_at(data, "A1".parse().unwrap())
            .map(|n| n.text.as_str()),
        Some("Plain note")
    );
}

/// Header and footer pictures live in a VML drawing of their own, bound in
/// by `<legacyDrawingHF>` through a relationship of the same type as the
/// notes' drawing. Changing the sheet's notes rewrites the notes' drawing
/// and leaves the header's alone, with what it refers to.
#[test]
fn header_pictures_survive_a_change_to_the_notes() {
    let dir = tempfile::tempdir().unwrap();
    const COMMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>Ada</author></authors><commentList><comment ref="B2" authorId="0"><text><t>Old note</t></text></comment></commentList></comments>"#;
    const NOTES_VML: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>1</x:Column></x:ClientData></v:shape></xml>"##;
    const HF_VML: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape id="CH" o:spid="_x0000_s2049" type="#_x0000_t75" style="position:absolute;width:48pt;height:24pt"><v:imagedata o:relid="rId1" o:title="logo"/></v:shape></xml>"##;
    const HF_VML_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image9.png"/></Relationships>"#;
    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawing2.vml"/></Relationships>"#;
    let path = patched(
        excel_made(),
        dir.path(),
        "header-picture.xlsx",
        &[
            ("xl/comments1.xml", COMMENTS),
            ("xl/drawings/vmlDrawing1.vml", NOTES_VML),
            ("xl/drawings/vmlDrawing2.vml", HF_VML),
            ("xl/drawings/_rels/vmlDrawing2.vml.rels", HF_VML_RELS),
            ("xl/media/image9.png", "not really a png"),
            ("xl/worksheets/_rels/sheet1.xml.rels", RELS),
        ],
        |name, xml| match name {
            "[Content_Types].xml" => {
                *xml = xml.replace(
                    "</Types>",
                    "<Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>\
                     <Default Extension=\"png\" ContentType=\"image/png\"/>\
                     <Override PartName=\"/xl/comments1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/></Types>",
                );
            }
            "xl/worksheets/sheet1.xml" => {
                *xml = xml.replace(
                    "</worksheet>",
                    "<legacyDrawing r:id=\"rId1\"/><legacyDrawingHF r:id=\"rId3\"/></worksheet>",
                );
            }
            _ => {}
        },
    );
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    assert_eq!(
        book.note_at(budget, "B2".parse().unwrap())
            .map(|n| n.text.as_str()),
        Some("Old note")
    );
    book.set_note(
        budget,
        "B2".parse().unwrap(),
        Some(zcel_core::Note::new("New note", Some("zcel"))),
    );
    let saved = dir.path().join("header-picture-again.xlsx");
    zcel_io::save_as(&book, budget, &saved, Some(&path)).unwrap();
    let (before, after) = (entries(&path), entries(&saved));
    for part in [
        "xl/drawings/vmlDrawing2.vml",
        "xl/drawings/_rels/vmlDrawing2.vml.rels",
        "xl/media/image9.png",
    ] {
        assert_eq!(before.get(part), after.get(part), "{part}");
    }
    // The sheet still binds the header drawing in, through a relationship
    // that still points at it.
    let sheet = xml(&after, "xl/worksheets/sheet1.xml");
    let rels = xml(&after, "xl/worksheets/_rels/sheet1.xml.rels");
    let hf = sheet
        .split("<legacyDrawingHF r:id=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no legacyDrawingHF in {sheet}"));
    assert!(
        rels.contains(&format!(
            "Id=\"{hf}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing\" Target=\"../drawings/vmlDrawing2.vml\""
        )),
        "{hf} in {rels}"
    );
    // The notes' drawing is the one that was rewritten.
    let notes = sheet
        .split("<legacyDrawing r:id=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no legacyDrawing in {sheet}"));
    assert_ne!(notes, hf);
    let types = xml(&after, "[Content_Types].xml");
    assert_eq!(types.matches("Extension=\"vml\"").count(), 1, "{types}");

    let again = zcel_io::load(&saved).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(
        again
            .note_at(budget, "B2".parse().unwrap())
            .map(|n| n.text.as_str()),
        Some("New note")
    );
}

/// Named cell styles the file defines survive a save into it, with the
/// fonts and formats they refer to.
#[test]
fn named_cell_styles_are_kept_with_what_they_refer_to() {
    let dir = tempfile::tempdir().unwrap();
    let path = patched(excel_made(), dir.path(), "named.xlsx", &[], |name, xml| {
        if name == "xl/styles.xml" {
            // A second font, a custom number format, and a "Heading 1" style
            // using both.
            *xml = xml.replace("<fonts count=\"1\"", "<fonts count=\"2\"");
            *xml = xml.replacen(
                "</fonts>",
                "<font><b/><sz val=\"15\"/><color theme=\"3\"/><name val=\"Calibri\"/></font></fonts>",
                1,
            );
            if xml.contains("<numFmts") {
                *xml = xml.replacen(
                    "</numFmts>",
                    "<numFmt numFmtId=\"190\" formatCode=\"0.0&quot; kg&quot;\"/></numFmts>",
                    1,
                );
            } else {
                *xml = xml.replacen("<fonts", "<numFmts count=\"1\"><numFmt numFmtId=\"190\" formatCode=\"0.0&quot; kg&quot;\"/></numFmts><fonts", 1);
            }
            let start = xml.find("<cellStyleXfs").unwrap();
            let end = xml.find("</cellStyleXfs>").unwrap() + "</cellStyleXfs>".len();
            xml.replace_range(start..end, "<cellStyleXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/><xf numFmtId=\"190\" fontId=\"1\" fillId=\"0\" borderId=\"0\" applyNumberFormat=\"0\"/></cellStyleXfs>");
            let start = xml.find("<cellStyles").unwrap();
            let end = xml
                .find("</cellStyles>")
                .map(|e| e + "</cellStyles>".len())
                .unwrap_or_else(|| xml[start..].find("/>").unwrap() + start + 2);
            xml.replace_range(start..end, "<cellStyles count=\"2\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/><cellStyle name=\"Heading 1\" xfId=\"1\" builtinId=\"16\"/></cellStyles>");
        }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let saved = dir.path().join("named-again.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &saved, Some(&path)).unwrap();
    let styles = xml(&entries(&saved), "xl/styles.xml");
    assert!(
        styles.contains(r#"<cellStyle name="Heading 1" xfId="1" builtinId="16"/>"#),
        "{styles}"
    );
    assert!(styles.contains(r#"<cellStyleXfs count="2">"#), "{styles}");
    // The heading's font was appended after the generated ones and the
    // style points at it; its number format came along.
    let fonts = children(&styles)
        .into_iter()
        .find(|(n, _)| n == "fonts")
        .unwrap()
        .1;
    let font_count: usize = children(&fonts).len();
    assert!(
        styles.contains(&format!(
            r#"<xf numFmtId="190" fontId="{}""#,
            font_count - 1
        )),
        "{styles}"
    );
    assert!(fonts.contains(r#"<sz val="15"/>"#), "{fonts}");
    assert!(
        styles.contains(r#"<numFmt numFmtId="190" formatCode="0.0&quot; kg&quot;"/>"#),
        "{styles}"
    );
    assert!(zcel_io::load(&saved).is_ok());
}
