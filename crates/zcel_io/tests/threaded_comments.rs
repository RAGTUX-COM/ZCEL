//! Threaded comments and notes on the same sheet: both are read, and a
//! save writes both afresh from the book, the threads with the legacy
//! placeholder notes Excel pairs them with, keeping what zcel does not
//! model of each comment (mentions, extensions).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, Note, SheetId};

fn excel_made() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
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
            .unwrap_or_else(|| panic!("{name} in {:?}", entries.keys()))
            .clone(),
    )
    .unwrap()
}

/// The one part whose name starts with `prefix`.
fn part_named(entries: &HashMap<String, Vec<u8>>, prefix: &str) -> String {
    let names: Vec<&String> = entries.keys().filter(|n| n.starts_with(prefix)).collect();
    assert_eq!(names.len(), 1, "{prefix}: {names:?}");
    xml(entries, names[0])
}

const THREAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><threadedComment ref="B2" dT="2026-11-09T09:00:00.00" personId="{P1}" id="{C1}"><text>@Bob is this right?</text><mentions><mention mentionpersonId="{P2}" mentionId="{M1}" startIndex="0" length="4"/></mentions></threadedComment><threadedComment ref="B2" dT="2026-11-09T09:05:00.00" personId="{P2}" id="{C2}" parentId="{C1}"><text>Yes, checked.</text><extLst><ext uri="{0E5C3D7A-0000-4000-8000-000000000001}"/></extLst></threadedComment></ThreadedComments>"#;
const PERSONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><person displayName="Ada" id="{P1}" userId="ada@example.com" providerId="AD"/><person displayName="Bob" id="{P2}" userId="bob" providerId="None"/></personList>"#;
/// Excel's placeholder for the thread on B2, and a plain note on D4.
const LEGACY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>tc={C1}</author><author>Cy</author></authors><commentList><comment ref="B2" authorId="0"><text><t>[Threaded comment]

Your version of Excel allows you to read this threaded comment; however, any edits to it will get removed if the file is opened in a newer version of Excel. Learn more: https://go.microsoft.com/fwlink/?linkid=870924

Comment:
    @Bob is this right?
Reply:
    Yes, checked.</t></text></comment><comment ref="D4" authorId="1"><text><r><rPr><b/></rPr><t>Cy:</t></r><r><t xml:space="preserve">
Old note</t></r></text></comment></commentList></comments>"#;
const VML: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml"><v:shape id="_x0000_s1025" type="#_x0000_t202"/></xml>"##;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments1.xml"/><Relationship Id="rId3" Type="http://schemas.microsoft.com/office/2017/10/relationships/threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>"#;

/// The Excel-made workbook with a thread on Budget!B2 and a plain note on
/// Budget!D4, the way Excel writes them.
fn fixture(dir: &Path) -> PathBuf {
    fixture_with(dir, VML)
}

/// The fixture with `vml` as the notes' drawing of Budget.
fn fixture_with(dir: &Path, vml: &str) -> PathBuf {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(excel_made()).unwrap()).unwrap();
    let path = dir.join("threaded.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let mut text = String::from_utf8(bytes.clone()).unwrap_or_default();
        match name.as_str() {
            "[Content_Types].xml" => {
                text = text.replace(
                    "</Types>",
                    "<Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>\
                     <Override PartName=\"/xl/comments1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
                     <Override PartName=\"/xl/threadedComments/threadedComment1.xml\" ContentType=\"application/vnd.ms-excel.threadedcomments+xml\"/>\
                     <Override PartName=\"/xl/persons/person.xml\" ContentType=\"application/vnd.ms-excel.person+xml\"/></Types>",
                );
            }
            "xl/_rels/workbook.xml.rels" => {
                text = text.replace(
                    "</Relationships>",
                    "<Relationship Id=\"rId9\" Type=\"http://schemas.microsoft.com/office/2017/10/relationships/person\" Target=\"persons/person.xml\"/></Relationships>",
                );
            }
            "xl/worksheets/sheet1.xml" => {
                text = text.replace("</worksheet>", "<legacyDrawing r:id=\"rId1\"/></worksheet>");
            }
            _ => {}
        }
        if !text.is_empty() {
            bytes = text.into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    for (name, text) in [
        ("xl/threadedComments/threadedComment1.xml", THREAD),
        ("xl/persons/person.xml", PERSONS),
        ("xl/comments1.xml", LEGACY),
        ("xl/drawings/vmlDrawing1.vml", vml),
        ("xl/worksheets/_rels/sheet1.xml.rels", RELS),
    ] {
        out.start_file(name, options).unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    path
}

fn texts(book: &Book, sheet: SheetId) -> Vec<(String, String)> {
    book.notes(sheet)
        .unwrap()
        .iter()
        .map(|(at, n)| (at.to_string(), n.text.clone()))
        .collect()
}

/// The thread Ada started on B2 and Bob answered, as the fixture has it.
fn assert_fixture_thread(book: &Book, sheet: SheetId) {
    let thread = book.note_at(sheet, at("B2")).unwrap();
    assert!(thread.threaded);
    assert_eq!(thread.author.as_deref(), Some("Ada"));
    assert_eq!(thread.text, "@Bob is this right?");
    assert_eq!(thread.replies.len(), 1);
    assert_eq!(thread.replies[0].author.as_deref(), Some("Bob"));
    assert_eq!(thread.replies[0].text, "Yes, checked.");
}

#[test]
fn threads_and_notes_on_one_sheet_are_both_read() {
    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&fixture(dir.path())).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    assert_fixture_thread(&book, budget);
    let note = book.note_at(budget, at("D4")).unwrap();
    assert!(!note.threaded);
    assert_eq!(note.author.as_deref(), Some("Cy"));
    assert_eq!(note.text, "Old note");
    // The placeholder is not a note of its own.
    assert_eq!(book.notes(budget).unwrap().len(), 2);
}

/// The data-loss bug: notes added, changed or removed on a sheet with
/// threaded comments were not saved, as the sheet's comment parts were
/// kept as the file had them.
#[test]
fn notes_on_a_sheet_with_threads_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("C3"), Some(Note::new("Added", Some("zcel"))));
    book.set_note(budget, at("D4"), Some(Note::new("Changed", Some("Cy"))));
    zcel_io::save(&book, budget, &path).unwrap();

    let mut again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_fixture_thread(&again, budget);
    assert_eq!(
        texts(&again, budget),
        [
            ("B2".to_owned(), "@Bob is this right?".to_owned()),
            ("C3".to_owned(), "Added".to_owned()),
            ("D4".to_owned(), "Changed".to_owned()),
        ]
    );
    assert_eq!(
        again
            .note_at(budget, at("C3"))
            .and_then(|n| n.author.as_deref()),
        Some("zcel")
    );

    // Taking the notes off saves too, and the thread stays.
    again.set_note(budget, at("C3"), None);
    again.set_note(budget, at("D4"), None);
    zcel_io::save(&again, budget, &path).unwrap();
    let last = zcel_io::load(&path).unwrap().book;
    let budget = last.sheet_by_name("Budget").unwrap();
    assert_fixture_thread(&last, budget);
    assert_eq!(last.notes(budget).unwrap().len(), 1);
}

/// What a save writes for a thread: the threaded comments part with the
/// unmodelled mention and extension kept, the persons part, and a
/// placeholder note signed `tc={id}` that Excel pairs the thread with.
#[test]
fn a_saved_thread_keeps_its_parts_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("C3"), Some(Note::new("Added", Some("zcel"))));
    let saved = dir.path().join("saved.xlsx");
    zcel_io::save_as(&book, budget, &saved, Some(&path)).unwrap();
    let after = entries(&saved);

    let threads = part_named(&after, "xl/threadedComments/");
    assert!(threads.contains(r#"ref="B2""#), "{threads}");
    assert!(threads.contains(r#"id="{C1}""#), "{threads}");
    assert!(threads.contains(r#"parentId="{C1}""#), "{threads}");
    assert!(threads.contains(r#"personId="{P2}""#), "{threads}");
    assert!(
        threads.contains(r#"dT="2026-11-09T09:05:00.00""#),
        "{threads}"
    );
    assert!(threads.contains(r#"mentionId="{M1}""#), "{threads}");
    assert!(
        threads.contains("{0E5C3D7A-0000-4000-8000-000000000001}"),
        "{threads}"
    );
    let persons = part_named(&after, "xl/persons/");
    assert!(
        persons.contains(r#"userId="ada@example.com" providerId="AD""#),
        "{persons}"
    );
    let comments = part_named(&after, "xl/comments");
    assert!(comments.contains("<author>tc={C1}</author>"), "{comments}");
    assert!(comments.contains("[Threaded comment]"), "{comments}");
    assert!(comments.contains("Reply:"), "{comments}");
    assert!(comments.contains(r#"xr:uid="{C1}""#), "{comments}");
    assert!(comments.contains("Added"), "{comments}");

    let types = xml(&after, "[Content_Types].xml");
    assert_eq!(types.matches("threadedcomments+xml").count(), 1, "{types}");
    assert_eq!(types.matches("person+xml").count(), 1, "{types}");
    let rels = xml(&after, "xl/_rels/workbook.xml.rels");
    assert_eq!(rels.matches("relationships/person\"").count(), 1, "{rels}");
    let sheet_rels = xml(&after, "xl/worksheets/_rels/sheet1.xml.rels");
    assert_eq!(sheet_rels.matches("/threadedComment\"").count(), 1);
    assert_eq!(sheet_rels.matches("/comments\"").count(), 1);
    assert_eq!(sheet_rels.matches("/vmlDrawing\"").count(), 1);
    let sheet = xml(&after, "xl/worksheets/sheet1.xml");
    assert_eq!(sheet.matches("<legacyDrawing ").count(), 1, "{sheet}");
    // Nothing points at a part the package no longer has.
    for target in [&threads, &persons, &comments] {
        assert!(!target.is_empty());
    }
    for name in after.keys() {
        if name.ends_with(".rels") {
            let rels = xml(&after, name);
            for part in ["threadedComment", "comments", "vmlDrawing"] {
                for target in rels
                    .split("Target=\"")
                    .skip(1)
                    .map(|t| &t[..t.find('"').unwrap()])
                    .filter(|t| t.contains(part))
                {
                    let file = target.rsplit('/').next().unwrap();
                    assert!(
                        after.keys().any(|k| k.ends_with(file)),
                        "{name} points at {target}"
                    );
                }
            }
        }
    }
}

/// A plain note on another sheet goes into parts of its own, beside the
/// thread's sheet.
#[test]
fn a_note_on_another_sheet_gets_parts_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let data = book.sheet_by_name("Q1 Data").unwrap();
    book.set_note(data, at("A1"), Some(Note::new("Plain note", Some("zcel"))));
    let saved = dir.path().join("again.xlsx");
    zcel_io::save_as(&book, budget, &saved, Some(&path)).unwrap();
    let after = entries(&saved);
    let types = xml(&after, "[Content_Types].xml");
    assert_eq!(types.matches("Extension=\"vml\"").count(), 1, "{types}");
    assert!(xml(&after, "xl/worksheets/_rels/sheet2.xml.rels").contains("comments"));

    let again = zcel_io::load(&saved).unwrap().book;
    assert_fixture_thread(&again, again.sheet_by_name("Budget").unwrap());
    let data = again.sheet_by_name("Q1 Data").unwrap();
    assert_eq!(
        again.note_at(data, at("A1")).map(|n| n.text.as_str()),
        Some("Plain note")
    );
}

/// Opening a file, editing its thread and saving: the reply, the new text
/// and the resolved flag are saved; the mention goes with the text it
/// pointed into, while the reply's extension stays.
#[test]
fn a_thread_edited_after_opening_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let date = "2026-11-13T10:00:00.00";
    assert!(book.edit_thread_comment(budget, at("B2"), 0, "Is this right?"));
    assert!(book.reply_to_thread(budget, at("B2"), "Cy", "Fixed it.", date));
    assert!(book.set_thread_done(budget, at("B2"), true));
    assert!(book.start_thread(budget, at("E5"), "Cy", "New thread", date));
    zcel_io::save(&book, budget, &path).unwrap();

    let after = entries(&path);
    let threads = part_named(&after, "xl/threadedComments/");
    assert!(!threads.contains("mentionId"), "{threads}");
    assert!(
        threads.contains("{0E5C3D7A-0000-4000-8000-000000000001}"),
        "{threads}"
    );
    assert!(threads.contains(r#"id="{C1}" done="1""#), "{threads}");
    let persons = part_named(&after, "xl/persons/");
    assert_eq!(persons.matches("<person ").count(), 3, "{persons}");
    assert!(
        persons.contains(r#"displayName="Cy" id="{"#)
            && persons.contains(r#"userId="Cy" providerId="None""#),
        "{persons}"
    );
    let comments = part_named(&after, "xl/comments");
    assert_eq!(comments.matches("[Threaded comment]").count(), 2);

    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    let thread = again.note_at(budget, at("B2")).unwrap();
    assert_eq!(thread.text, "Is this right?");
    assert!(thread.done);
    assert_eq!(thread.meta.id.as_deref(), Some("{C1}"));
    let replies: Vec<(&str, &str)> = thread
        .replies
        .iter()
        .map(|r| (r.author.as_deref().unwrap(), r.text.as_str()))
        .collect();
    assert_eq!(replies, [("Bob", "Yes, checked."), ("Cy", "Fixed it.")]);
    let new = again.note_at(budget, at("E5")).unwrap();
    assert!(new.threaded && !new.done);
    assert_eq!(new.author.as_deref(), Some("Cy"));
    assert_eq!(new.date.as_deref(), Some(date));
    assert_eq!(again.note_at(budget, at("D4")).unwrap().text, "Old note");
    assert_eq!(again.notes(budget).unwrap().len(), 3);
}

/// Deleting the only thread takes its parts and the persons with it,
/// leaving the sheet's plain note.
#[test]
fn deleting_every_thread_drops_the_thread_parts() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("B2"), None);
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    assert!(!after.keys().any(|k| k.starts_with("xl/threadedComments/")));
    let types = xml(&after, "[Content_Types].xml");
    assert!(!types.contains("threadedcomments"), "{types}");
    assert!(!xml(&after, "xl/worksheets/_rels/sheet1.xml.rels").contains("threadedComment"));
    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert!(!again.has_threaded_comments(budget));
    assert_eq!(again.note_at(budget, at("D4")).unwrap().text, "Old note");
}

/// A book made in zcel, with a note and a thread on one sheet, saved
/// from scratch.
#[test]
fn notes_and_threads_made_in_zcel_are_saved_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    let mut book = Book::new();
    let s = book.first_sheet();
    let date = "2026-11-13T10:00:00.00";
    book.set_note(s, at("A1"), Some(Note::new("A note", Some("Ada"))));
    assert!(book.start_thread(s, at("B2"), "Ada", "First & <second>", date));
    assert!(book.reply_to_thread(s, at("B2"), "Bob", "Line one\nline two", date));
    zcel_io::save(&book, s, &path).unwrap();

    let after = entries(&path);
    let rels = xml(&after, "xl/_rels/workbook.xml.rels");
    assert!(rels.contains("persons/person.xml"), "{rels}");
    let sheet_rels = xml(&after, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(sheet_rels.contains("threadedComment1.xml"), "{sheet_rels}");

    let again = zcel_io::load(&path).unwrap().book;
    let s = again.first_sheet();
    assert_eq!(again.note_at(s, at("A1")).unwrap().text, "A note");
    let thread = again.note_at(s, at("B2")).unwrap();
    assert!(thread.threaded);
    assert_eq!(thread.text, "First & <second>");
    assert_eq!(thread.replies[0].text, "Line one\nline two");
    assert_eq!(thread.replies[0].author.as_deref(), Some("Bob"));
    assert_eq!(again.persons().len(), 2);
}

/// The drawing of Budget's notes with a button beside the two notes'
/// shapes, as Excel writes a form control.
const VML_WITH_BUTTON: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype><v:shape id="_x0000_s1025" type="#_x0000_t202" style="visibility:hidden"><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>1</x:Column></x:ClientData></v:shape><v:shape id="_x0000_s1026" type="#_x0000_t202" style="visibility:hidden"><x:ClientData ObjectType="Note"><x:Row>3</x:Row><x:Column>3</x:Column></x:ClientData></v:shape><v:shapetype id="_x0000_t201" coordsize="21600,21600" o:spt="201" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/></v:shapetype><v:shape id="_x0000_s1027" type="#_x0000_t201" style="position:absolute;margin-left:300pt;margin-top:20pt;width:60pt;height:20pt"><v:textbox><div>Run</div></v:textbox><x:ClientData ObjectType="Button"><x:Anchor>6, 0, 1, 0, 7, 0, 2, 0</x:Anchor><x:FmlaMacro>[0]!Run</x:FmlaMacro></x:ClientData></v:shape></xml>"##;

/// A sheet untouched since it was opened keeps its notes' drawing, form
/// control and all, byte for byte.
#[test]
fn an_untouched_sheet_keeps_a_form_control_in_its_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_with(dir.path(), VML_WITH_BUTTON);
    let before = entries(&path);
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_input(budget, at("A1"), "changed cell").unwrap();
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    for part in [
        "xl/drawings/vmlDrawing1.vml",
        "xl/comments1.xml",
        "xl/threadedComments/threadedComment1.xml",
        "xl/persons/person.xml",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert_eq!(before[part], after[part], "{part}");
    }
}

/// Changing the notes of a sheet whose drawing holds a form control
/// writes the notes afresh and keeps the control, with its id.
#[test]
fn changed_notes_keep_a_form_control_in_their_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_with(dir.path(), VML_WITH_BUTTON);
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("C3"), Some(Note::new("Added", Some("zcel"))));
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    let vml = part_named(&after, "xl/drawings/vmlDrawing");
    assert!(vml.contains(r#"ObjectType="Button""#), "{vml}");
    assert!(
        vml.contains(r##"<v:shape id="_x0000_s1027" type="#_x0000_t201""##),
        "{vml}"
    );
    assert!(vml.contains("[0]!Run"), "{vml}");
    // Three notes now (the thread's placeholder, D4 and C3), numbered
    // after the button.
    assert_eq!(vml.matches(r#"ObjectType="Note""#).count(), 3, "{vml}");
    for id in ["_x0000_s1028", "_x0000_s1029", "_x0000_s1030"] {
        assert!(vml.contains(id), "{id}: {vml}");
    }
    assert_eq!(vml.matches("<v:shapetype ").count(), 2, "{vml}");
    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.notes(budget).unwrap().len(), 3);
    assert_fixture_thread(&again, budget);

    // With every note and thread taken off, the drawing stays for the
    // button alone.
    let mut book = again;
    for cell in ["B2", "C3", "D4"] {
        book.set_note(budget, at(cell), None);
    }
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    let vml = xml(&after, "xl/drawings/vmlDrawing1.vml");
    assert!(vml.contains(r#"ObjectType="Button""#), "{vml}");
    assert!(!vml.contains(r#"ObjectType="Note""#), "{vml}");
    let sheet = xml(&after, "xl/worksheets/sheet1.xml");
    assert_eq!(sheet.matches("<legacyDrawing ").count(), 1, "{sheet}");
    let rels = xml(&after, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(rels.contains("vmlDrawing1.vml"), "{rels}");
    assert!(!rels.contains("/comments\""), "{rels}");
    assert!(!rels.contains("threadedComment"), "{rels}");
    let again = zcel_io::load(&path).unwrap().book;
    assert!(again.notes(budget).is_none_or(|n| n.is_empty()));
}

/// A notes' drawing as Excel 2007 and 2010 write it, which is not
/// well-formed XML: a line break in a control's text is an unclosed `<br>`.
/// Excel opens it as it is.
const VML_LOOSE: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>1</x:Column></x:ClientData></v:shape><v:shape id="_x0000_s1026" type="#_x0000_t201"><v:textbox><div style='text-align:left'><font face="Segoe UI" size="160" color="auto">Tick<br>
   me</font></div></v:textbox><x:ClientData ObjectType="Checkbox"><x:Checked>1</x:Checked></x:ClientData></v:shape></xml>"##;

/// The checkbox of [`VML_LOOSE`], as the drawing has it.
const LOOSE_CHECKBOX: &str = r##"<v:shape id="_x0000_s1026" type="#_x0000_t201"><v:textbox><div style='text-align:left'><font face="Segoe UI" size="160" color="auto">Tick<br>
   me</font></div></v:textbox><x:ClientData ObjectType="Checkbox"><x:Checked>1</x:Checked></x:ClientData></v:shape>"##;

/// Changing the notes of a sheet whose drawing Excel wrote loosely keeps
/// its form control, byte for byte, beside the notes written afresh.
#[test]
fn form_controls_survive_notes_edits_in_vml_excel_writes_loosely() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_with(dir.path(), VML_LOOSE);
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("C3"), Some(Note::new("Added", Some("zcel"))));
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    let vml = part_named(&after, "xl/drawings/vmlDrawing");
    assert!(vml.contains(LOOSE_CHECKBOX), "{vml}");
    assert_eq!(vml.matches(r#"ObjectType="Note""#).count(), 3, "{vml}");
    for id in ["_x0000_s1027", "_x0000_s1028", "_x0000_s1029"] {
        assert!(vml.contains(id), "{id}: {vml}");
    }
    let sheet = xml(&after, "xl/worksheets/sheet1.xml");
    assert_eq!(sheet.matches("<legacyDrawing ").count(), 1, "{sheet}");
    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.notes(budget).unwrap().len(), 3);
    assert_eq!(again.note_at(budget, at("C3")).unwrap().text, "Added");
    assert_fixture_thread(&again, budget);

    // With every note and thread taken off, the drawing stays for the
    // checkbox alone, still as written.
    let mut book = again;
    for cell in ["B2", "C3", "D4"] {
        book.set_note(budget, at(cell), None);
    }
    zcel_io::save(&book, budget, &path).unwrap();
    let after = entries(&path);
    let vml = part_named(&after, "xl/drawings/vmlDrawing");
    assert!(vml.contains(LOOSE_CHECKBOX), "{vml}");
    assert!(!vml.contains(r#"ObjectType="Note""#), "{vml}");
}

/// A notes' drawing that cannot be read even loosely: a shape is never
/// closed, so where the checkbox ends is not known.
const VML_UNREADABLE: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>1</x:Column></x:ClientData></v:shape><v:shape id="_x0000_s1026" type="#_x0000_t201"><x:ClientData ObjectType="Checkbox"><x:Checked>1</x:Checked></xml>"##;

/// Before the notes of a sheet whose drawing cannot be read are written
/// afresh, the one who saves is told that what else the drawing holds is
/// lost.
#[test]
fn changed_notes_replace_a_drawing_that_cannot_be_read_only_when_told() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_with(dir.path(), VML_UNREADABLE);
    let before = std::fs::read(&path).unwrap();
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(budget, at("C3"), Some(Note::new("Added", Some("zcel"))));
    let options = zcel_io::SaveOptions::default();
    let file = zcel_io::prepare_with(&book, budget, &path, Some(&path), options).unwrap();
    let [lost] = file.damaged() else {
        panic!("{:?}", file.damaged());
    };
    assert!(lost.contains("xl/drawings/vmlDrawing"), "{lost}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let out = dir.path().join("out.xlsx");
    file.write(&out).unwrap();
    let again = zcel_io::load(&out).unwrap();
    assert!(again.report.is_empty(), "{:?}", again.report);
    assert_eq!(again.book.note_at(budget, at("C3")).unwrap().text, "Added");

    // A sheet whose notes did not change still saves, its drawing kept.
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_input(budget, at("A1"), "changed cell").unwrap();
    zcel_io::save(&book, budget, &path).unwrap();
    let vml = part_named(&entries(&path), "xl/drawings/vmlDrawing");
    assert_eq!(vml, VML_UNREADABLE);
}

/// After a save, the file holds the saved notes: putting a note or a
/// thread back as it was when the file was opened is a change to save,
/// not a reason to keep the file's comment parts.
#[test]
fn notes_put_back_after_a_save_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let loaded = book.note_at(budget, at("D4")).unwrap().clone();
    book.set_note(budget, at("D4"), Some(Note::new("Changed", Some("Cy"))));
    assert!(book.set_thread_done(budget, at("B2"), true));
    zcel_io::save(&book, budget, &path).unwrap();
    // What the app does once a save into the file worked.
    book.remember_saved_notes(book.note_snapshot());

    book.set_note(budget, at("D4"), Some(loaded));
    assert!(book.set_thread_done(budget, at("B2"), false));
    assert!(book.notes_changed(budget));
    zcel_io::save(&book, budget, &path).unwrap();

    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.note_at(budget, at("D4")).unwrap().text, "Old note");
    assert!(!again.note_at(budget, at("B2")).unwrap().done);
    assert_fixture_thread(&again, budget);
}

/// The `<comment>` element on `cell` in whichever comments part has it.
fn comment_on(entries: &HashMap<String, Vec<u8>>, cell: &str) -> String {
    let start = format!("<comment ref=\"{cell}\"");
    let found: Vec<String> = entries
        .keys()
        .filter(|n| n.starts_with("xl/comments"))
        .filter_map(|n| {
            let part = xml(entries, n);
            let from = part.find(&start)?;
            let len = part[from..].find("</comment>")? + "</comment>".len();
            Some(part[from..from + len].to_owned())
        })
        .collect();
    assert_eq!(found.len(), 1, "{cell}: {found:?}");
    found[0].clone()
}

/// Excel's own file, with a thread on Budget!B2 and notes on Budget!D4
/// and Other!A1 that Excel wrote with no author line, in a copy to save
/// over.
fn excel_threads(dir: &Path) -> PathBuf {
    let path = dir.join("threads.xlsx");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/threads-src.xlsx"),
        &path,
    )
    .unwrap();
    path
}

/// A note nobody touched keeps its text as Excel wrote it when its
/// sheet's comment parts are written again: no author line is added to
/// one that had none, and its runs keep their fonts. A note made or
/// changed in zcel gets the author line, as Excel's window gives one.
#[test]
fn untouched_notes_keep_their_runs_when_their_sheet_is_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_threads(dir.path());
    let before = entries(&path);
    let d4 = comment_on(&before, "D4");
    let a1 = comment_on(&before, "A1");
    assert!(!d4.contains("Excel User:") && d4.contains("Tahoma"), "{d4}");

    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    let other = book.sheet_by_name("Other").unwrap();
    assert_eq!(book.note_at(budget, at("D4")).unwrap().text, "Old note");
    let date = "2026-11-13T19:30:00.00";
    assert!(book.reply_to_thread(budget, at("B2"), "Excel User", "Agreed.", date));
    // A new note on Other has its comment parts written too.
    book.set_note(
        other,
        at("B1"),
        Some(Note::new("Made in zcel", Some("Excel User"))),
    );
    zcel_io::save(&book, budget, &path).unwrap();

    let after = entries(&path);
    let text_of = |comment: &str| {
        let from = comment.find("<text>").unwrap();
        comment[from..].to_owned()
    };
    let saved_d4 = comment_on(&after, "D4");
    assert_eq!(text_of(&saved_d4), text_of(&d4), "{saved_d4}");
    let saved_a1 = comment_on(&after, "A1");
    assert_eq!(text_of(&saved_a1), text_of(&a1), "{saved_a1}");
    let b1 = comment_on(&after, "B1");
    assert!(b1.contains("Excel User:"), "a new note is signed: {b1}");

    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    let other = again.sheet_by_name("Other").unwrap();
    assert_eq!(again.note_at(budget, at("B2")).unwrap().replies.len(), 2);
    assert_eq!(again.note_at(budget, at("D4")).unwrap().text, "Old note");
    assert_eq!(again.note_at(other, at("A1")).unwrap().text, "Plain note");
    assert_eq!(again.note_at(other, at("B1")).unwrap().text, "Made in zcel");
}

/// A note changed in zcel is written afresh with the author line, and
/// reads back as it was typed.
#[test]
fn a_note_changed_in_zcel_gets_the_author_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_threads(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let budget = book.sheet_by_name("Budget").unwrap();
    book.set_note(
        budget,
        at("D4"),
        Some(Note::new("Newer note", Some("Excel User"))),
    );
    zcel_io::save(&book, budget, &path).unwrap();

    let d4 = comment_on(&entries(&path), "D4");
    assert!(d4.contains("Excel User:"), "{d4}");
    assert!(!d4.contains("Old note"), "{d4}");
    let again = zcel_io::load(&path).unwrap().book;
    let budget = again.sheet_by_name("Budget").unwrap();
    assert_eq!(again.note_at(budget, at("D4")).unwrap().text, "Newer note");
}

/// Excel's own file of notes in boxes it placed (Notes!B2 moved and
/// resized, C5 shown all the time, E3 where Excel puts a note) and a
/// thread on D8 over two lines with two replies, in a copy to save over.
fn excel_notes(dir: &Path) -> PathBuf {
    let path = dir.join("notes.xlsx");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/notes-src.xlsx"),
        &path,
    )
    .unwrap();
    path
}

/// Line breaks in notes and threads are read as Excel wrote them, and a
/// note or comment edited over several lines is saved and read back with
/// its breaks, in the placeholder note too.
#[test]
fn notes_and_comments_keep_their_line_breaks() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_notes(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Notes").unwrap();
    assert_eq!(
        book.note_at(s, at("B2")).unwrap().text,
        "First line\nSecond line"
    );
    let thread = book.note_at(s, at("D8")).unwrap();
    assert_eq!(thread.text, "First line\nsecond line");
    assert_eq!(thread.replies.len(), 2);

    book.set_note(
        s,
        at("E3"),
        Some(Note::new("One\nTwo\n\nFour", Some("Excel User"))),
    );
    assert!(book.edit_thread_comment(s, at("D8"), 1, "Reply one\nnow two lines"));
    let date = "2026-11-15T10:00:00.00";
    assert!(book.start_thread(s, at("F9"), "Excel User", "New\nthread", date));
    zcel_io::save(&book, s, &path).unwrap();

    let after = entries(&path);
    let threads = part_named(&after, "xl/threadedComments/");
    assert!(
        threads.contains("<text>Reply one\nnow two lines</text>"),
        "{threads}"
    );
    let placeholder = comment_on(&after, "D8");
    assert!(
        placeholder.contains("Reply:\n    Reply one\nnow two lines\nReply:\n    Reply two"),
        "{placeholder}"
    );
    let again = zcel_io::load(&path).unwrap().book;
    let s = again.sheet_by_name("Notes").unwrap();
    assert_eq!(again.note_at(s, at("E3")).unwrap().text, "One\nTwo\n\nFour");
    assert_eq!(
        again.note_at(s, at("D8")).unwrap().replies[0].text,
        "Reply one\nnow two lines"
    );
    assert_eq!(again.note_at(s, at("F9")).unwrap().text, "New\nthread");
    assert_eq!(
        again.note_at(s, at("B2")).unwrap().text,
        "First line\nSecond line"
    );
}

/// An earlier reply edited keeps its id, author and time, as Excel keeps
/// them: Excel writes no mark of an edit in the file (an edit through its
/// object model leaves `dT` as it was), and the reply after it stays.
#[test]
fn an_earlier_reply_edited_keeps_its_id_and_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_notes(dir.path());
    let before = part_named(&entries(&path), "xl/threadedComments/");
    let mut book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Notes").unwrap();
    let thread = book.note_at(s, at("D8")).unwrap().clone();
    let first = thread.replies[0].clone();
    assert_eq!(first.text, "Reply one");
    assert!(book.edit_thread_comment(s, at("D8"), 1, "Reply one, edited"));
    zcel_io::save(&book, s, &path).unwrap();

    let after = part_named(&entries(&path), "xl/threadedComments/");
    assert_eq!(after.matches("<threadedComment ").count(), 3, "{after}");
    let tag = |xml: &str, id: &str| {
        let from = xml.find(&format!("id=\"{id}\"")).unwrap();
        let start = xml[..from].rfind("<threadedComment ").unwrap();
        xml[start..from].to_owned()
    };
    let id = first.meta.id.as_deref().unwrap();
    assert_eq!(tag(&after, id), tag(&before, id), "{after}");
    assert!(after.contains("<text>Reply one, edited</text>"));
    assert!(after.contains("<text>Reply two</text>"));
    let again = zcel_io::load(&path).unwrap().book;
    let s = again.sheet_by_name("Notes").unwrap();
    let thread = again.note_at(s, at("D8")).unwrap();
    assert_eq!(thread.replies[0].text, "Reply one, edited");
    assert_eq!(thread.replies[0].date, first.date);
    assert_eq!(thread.replies[1].text, "Reply two");
}

/// The VML note shape on `cell` (row and column from 0) in the sheet's
/// drawing: its `x:Anchor` numbers and whether it has `x:Visible`.
fn note_shape(entries: &HashMap<String, Vec<u8>>, row: u32, col: u32) -> (String, bool) {
    let vml = part_named(entries, "xl/drawings/vmlDrawing");
    let key = format!("<x:Row>{row}</x:Row>");
    let shapes: Vec<&str> = vml
        .split("<v:shape ")
        .filter(|s| s.contains(&key) && s.contains(&format!("<x:Column>{col}</x:Column>")))
        .collect();
    assert_eq!(shapes.len(), 1, "{row},{col}: {vml}");
    let shape = shapes[0];
    let from = shape.find("<x:Anchor>").unwrap() + "<x:Anchor>".len();
    let to = shape.find("</x:Anchor>").unwrap();
    let anchor: Vec<&str> = shape[from..to].split(',').map(str::trim).collect();
    (anchor.join(", "), shape.contains("<x:Visible/>"))
}

/// A note's box stays where the file placed it: moved and resized, or
/// shown all the time, it is anchored and shown as it was when its sheet's
/// notes are written again, its text edited, and rows inserted above it
/// move it down with its cell. A note made in zcel goes where Excel puts
/// a new one.
#[test]
fn note_boxes_stay_where_the_file_placed_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_notes(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Notes").unwrap();
    let b2 = book.note_at(s, at("B2")).unwrap().shape.unwrap();
    assert_eq!(b2.anchor(), "6, 16, 6, 17, 10, 26, 13, 2");
    assert!(!b2.visible);
    assert!(book.note_at(s, at("C5")).unwrap().shape.unwrap().visible);

    // B2's text changes, keeping its box (as the note bar keeps it), and
    // a row goes in above everything.
    let mut edited = book.note_at(s, at("B2")).unwrap().clone();
    edited.text = "Edited".into();
    book.set_note(s, at("B2"), Some(edited));
    book.edit_lines(s, zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1))
        .unwrap();
    book.set_note(s, at("H20"), Some(Note::new("New", Some("Excel User"))));
    zcel_io::save(&book, s, &path).unwrap();

    let after = entries(&path);
    assert_eq!(
        note_shape(&after, 2, 1),
        ("6, 16, 7, 17, 10, 26, 14, 2".to_owned(), false)
    );
    assert_eq!(
        note_shape(&after, 5, 2),
        ("3, 10, 4, 12, 5, 20, 8, 17".to_owned(), true)
    );
    assert_eq!(note_shape(&after, 3, 4).0, "5, 10, 2, 12, 7, 20, 6, 17");
    // The thread's placeholder keeps its box too.
    assert_eq!(note_shape(&after, 8, 3).0, "4, 10, 7, 12, 6, 20, 11, 17");
    // The new note is put beside its cell by the writer.
    let (new, shown) = note_shape(&after, 19, 7);
    assert!(new.starts_with("8, 15, 18, "), "{new}");
    assert!(!shown);

    let again = zcel_io::load(&path).unwrap().book;
    let s = again.sheet_by_name("Notes").unwrap();
    let b3 = again.note_at(s, at("B3")).unwrap();
    assert_eq!(b3.text, "Edited");
    assert_eq!(b3.shape.unwrap().anchor(), "6, 16, 7, 17, 10, 26, 14, 2");
    assert!(again.note_at(s, at("C6")).unwrap().shape.unwrap().visible);
}

/// A box moved, sized and shown in zcel is written with the corners it
/// was given, from scratch and over Excel's file. With `ZCEL_KEEP_NOTES`
/// the two files are left there for Excel to open.
#[test]
fn a_box_moved_in_zcel_is_written_where_it_was_put() {
    let dir = tempfile::tempdir().unwrap();
    let placed = zcel_core::NoteBox::from_anchor("3, 5, 6, 10, 6, 40, 12, 0", true);
    let source = excel_notes(dir.path());
    let mut edited = zcel_io::load(&source).unwrap().book;
    let sheet = edited.sheet_by_name("Notes").unwrap();
    let mut fresh = Book::new();
    let first = fresh.first_sheet();
    for (book, sheet, name, from) in [
        (&mut edited, sheet, "edited.xlsx", Some(&source)),
        (&mut fresh, first, "fresh.xlsx", None),
    ] {
        let note = Note {
            shape: placed,
            ..Note::new("Moved", Some("Ann"))
        };
        book.set_note(sheet, at("B2"), Some(note));
        let path = dir.path().join(name);
        zcel_io::save_as(book, sheet, &path, from.map(|p| p.as_path())).unwrap();
        assert_eq!(
            note_shape(&entries(&path), 1, 1),
            ("3, 5, 6, 10, 6, 40, 12, 0".to_owned(), true)
        );
        let again = zcel_io::load(&path).unwrap().book;
        assert_eq!(again.note_at(sheet, at("B2")).unwrap().shape, placed);
        if let Ok(keep) = std::env::var("ZCEL_KEEP_NOTES") {
            std::fs::copy(&path, Path::new(&keep).join(name)).unwrap();
        }
    }
}

/// A mention made in zcel is written as Excel writes one, after the
/// comment's text, naming a person of the persons part picked from a list
/// (`PeoplePicker`, as Excel rewrites the people its mentions name); read
/// back, it is where it was, and it follows its name when the text is
/// edited.
#[test]
fn mentions_are_written_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = excel_notes(dir.path());
    let mut book = zcel_io::load(&path).unwrap().book;
    let s = book.sheet_by_name("Notes").unwrap();
    let excel_user = book.persons()[0].id.clone();
    let ada = book.person_for("Ada");
    let date = "2026-11-16T10:00:00.00";
    assert!(book.reply_to_thread(s, at("D8"), "Ada", "@Excel User and @Ada, see", date));
    assert!(book.mention_in_comment(s, at("D8"), 3, &[excel_user.clone(), ada.clone()]));
    zcel_io::save(&book, s, &path).unwrap();

    let after = entries(&path);
    let threads = part_named(&after, "xl/threadedComments/");
    let start = threads.find("@Excel User and").unwrap();
    let reply = &threads[start..];
    let mentions = &reply[reply.find("<mentions>").unwrap()..reply.find("</mentions>").unwrap()];
    let persons = xml(&after, "xl/persons/person.xml");
    let saved = zcel_io::load(&path).unwrap().book;
    for name in ["Excel User", "Ada"] {
        let picked = saved
            .persons()
            .iter()
            .find(|p| p.display_name == name && p.provider_id.as_deref() == Some("PeoplePicker"))
            .map(|p| p.id.clone())
            .unwrap_or_else(|| panic!("{name}: {persons}"));
        assert!(
            mentions.contains(&format!(r#"mentionpersonId="{picked}""#)),
            "{mentions}"
        );
    }
    assert!(
        !mentions.contains(&excel_user),
        "the author is not the one named"
    );
    assert!(
        mentions.contains(r#"startIndex="0" length="11""#),
        "{mentions}"
    );
    assert!(
        mentions.contains(r#"startIndex="16" length="4""#),
        "{mentions}"
    );
    assert!(
        persons.contains(&format!(r#"displayName="Ada" id="{ada}""#)),
        "{persons}"
    );

    let mut again = zcel_io::load(&path).unwrap().book;
    let s = again.sheet_by_name("Notes").unwrap();
    let reply = &again.note_at(s, at("D8")).unwrap().replies[2];
    assert_eq!(reply.meta.mentions.len(), 2);
    let named = |id: &str| {
        again
            .persons()
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.display_name.clone())
    };
    assert_eq!(
        named(&reply.meta.mentions[1].person_id).as_deref(),
        Some("Ada")
    );
    assert!(again.edit_thread_comment(s, at("D8"), 3, "Thanks @Ada"));
    let reply = &again.note_at(s, at("D8")).unwrap().replies[2];
    assert_eq!(reply.meta.mentions.len(), 1, "@Excel User is gone");
    assert_eq!(
        (reply.meta.mentions[0].start, reply.meta.mentions[0].len),
        (7, 4)
    );
}
