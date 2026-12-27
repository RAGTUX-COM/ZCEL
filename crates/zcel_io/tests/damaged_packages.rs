//! Packages whose list of parts is damaged or missing: the package's
//! relationships, the workbook's, and the content types. The sheets are
//! found all the same, loading says what was worked out, and a save writes
//! a package that is whole. Also those made to be hostile that way.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zcel_core::{Book, SheetVisibility};
use zcel_io::{Error, Loaded, SaveOptions, Warning};

type Parts = Vec<(String, Vec<u8>)>;

const TYPES: &str = "[Content_Types].xml";
const ROOT: &str = "_rels/.rels";
const RELS: &str = "xl/_rels/workbook.xml.rels";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn parts(file: &Path) -> Parts {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn package(parts: &Parts, to: &Path) {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for (name, bytes) in parts {
        out.start_file(&**name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap();
}

fn text(parts: &Parts, name: &str) -> String {
    let (_, bytes) = parts.iter().find(|(n, _)| n == name).unwrap();
    String::from_utf8(bytes.clone()).unwrap()
}

fn set(parts: &mut Parts, name: &str, xml: &str) {
    parts.retain(|(n, _)| n != name);
    parts.push((name.to_owned(), xml.as_bytes().to_vec()));
}

/// What each sheet is called, whether it is shown and what its first cells
/// show.
fn shown(book: &Book) -> Vec<(String, SheetVisibility, Vec<Option<String>>)> {
    let ids = book.sheet_ids().into_iter();
    ids.map(|sheet| {
        let cells = (0..400).map(|i| {
            let at = zcel_core::CellRef::new(i / 10, i % 10);
            book.display(sheet, at)
        });
        let name = book.sheet_name(sheet).to_owned();
        (name, book.sheet_visibility(sheet), cells.collect())
    })
    .collect()
}

/// The relationships in `xml`: where each kind leads.
fn leads(xml: &str) -> BTreeSet<(String, String)> {
    let attribute = |tag: &str, name: &str| {
        let rest = tag.split_once(&format!(" {name}=\""))?.1;
        Some(rest.split_once('"')?.0.to_owned())
    };
    xml.split("<Relationship ")
        .skip(1)
        .map(|tag| {
            let tag = format!(" {tag}");
            let target = attribute(&tag, "Target").unwrap();
            let target = target.trim_start_matches("/xl/").replace("../", "/");
            (attribute(&tag, "Type").unwrap(), target)
        })
        .collect()
}

/// Which part each id that the workbook part uses leads to.
fn used(all: &Parts) -> BTreeMap<String, String> {
    let workbook = text(all, "xl/workbook.xml");
    let rels = text(all, RELS);
    let mut out = BTreeMap::new();
    for tag in rels.split("<Relationship ").skip(1) {
        let of = |name: &str| {
            let tag = format!(" {tag}");
            let rest = tag.split_once(&format!(" {name}=\"")).unwrap().1.to_owned();
            rest.split_once('"').unwrap().0.to_owned()
        };
        if workbook.contains(&format!(":id=\"{}\"", of("Id"))) {
            out.insert(of("Id"), of("Target").trim_start_matches("/xl/").to_owned());
        }
    }
    out
}

fn save(book: &Book, from: &Path, to: &Path) {
    let options = SaveOptions::default();
    let file = zcel_io::prepare_with(book, book.first_sheet(), to, Some(from), options).unwrap();
    assert!(file.damaged().is_empty(), "{}", from.display());
    file.write(to).unwrap();
}

fn names_the_part(loaded: &Loaded, name: &str) -> bool {
    let said = [
        Warning::PartUnreadable(name.into()),
        Warning::PartDamaged(name.into()),
    ];
    let warnings = loaded.report.warnings();
    warnings.iter().filter(|w| said.contains(w)).count() == 1
}

/// Every workbook of the fixtures that has more in it than one sheet and
/// its texts, without each of the three parts: it reads as it did, each
/// sheet under its own name, and what is saved has what a save of the whole
/// file has.
#[test]
fn a_package_without_its_lists_reads_and_saves_as_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut tried = 0;
    for file in [
        "corpus/hidden-sheets.xlsx",
        "corpus/references.xlsx",
        "corpus/macros.xlsm",
        "excel-oracle/chart-sheets.xlsx",
        "excel-oracle/pivot-charts.xlsx",
        "excel-oracle/pivot-manage-moved.xlsx",
        "excel-oracle/cell-formats.xlsx",
        "twins/formulas.xlsx",
        "twins/links95.xls.xlsx",
        "other/splits.xlsx",
    ] {
        let whole = parts(&fixtures().join(file));
        let extension = Path::new(file).extension().unwrap().to_str().unwrap();
        let path = |name: &str| dir.path().join(format!("{name}.{extension}"));
        let (kept, odd) = (path("kept"), path("odd"));
        package(&whole, &kept);
        let before = zcel_io::load(&kept).unwrap();
        save(&before.book, &kept, &path("whole"));
        let saved = parts(&path("whole"));
        for name in [TYPES, ROOT, RELS] {
            let mut all = whole.clone();
            all.retain(|(n, _)| n != name);
            package(&all, &odd);
            let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{file}, {name}: {e}"));
            assert!(names_the_part(&loaded, name), "{file}, {name}");
            assert!(
                shown(&loaded.book) == shown(&before.book),
                "{file} without {name}"
            );
            save(&loaded.book, &odd, &path("out"));
            let after = parts(&path("out"));
            for list in [ROOT, RELS] {
                assert_eq!(
                    leads(&text(&after, list)),
                    leads(&text(&saved, list)),
                    "{list} of {file} without {name}"
                );
            }
            assert_eq!(used(&after), used(&saved), "{file} without {name}");
            let entries =
                |all: &Parts| -> BTreeSet<String> { all.iter().map(|(n, _)| n.clone()).collect() };
            assert_eq!(entries(&after), entries(&saved), "{file} without {name}");
            let back = zcel_io::load(&path("out")).unwrap();
            let damaged =
                |w: &Warning| matches!(w, Warning::PartUnreadable(_) | Warning::PartDamaged(_));
            assert!(!back.report.warnings().iter().any(damaged), "{file}");
            tried += 1;
        }
    }
    assert_eq!(tried, 30);
}

/// Loading says that the sheets were told by their order, where they could
/// have been others.
#[test]
fn sheets_told_by_their_order_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let by_order = |loaded: &Loaded| {
        let named = loaded.report.warnings().iter().find_map(|w| match w {
            Warning::SheetsByOrder(names) => Some(names.clone()),
            _ => None,
        });
        named.unwrap_or_default()
    };
    let whole = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let rels = text(&whole, RELS);
    let mut all = whole.clone();
    all.retain(|(n, _)| n != RELS);
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let names = ["Visible", "Hidden", "VeryHidden", "Also visible"];
    assert_eq!(by_order(&loaded), names);
    let said = loaded.report.summary().unwrap();
    assert!(
        said.starts_with(
            "The part xl/_rels/workbook.xml.rels of the file is damaged or missing, so what it \
             says was worked out from the other parts. Which cells belong to the sheets \
             \u{201c}Visible\u{201d},"
        ),
        "{said}"
    );
    // One that is left over has one part left over: its own, unless the
    // list, which is there, says it has another.
    let mut all = whole.clone();
    let less = rels.replace("worksheets/sheet3.xml", "worksheets/none.xml");
    assert_ne!(less, rels);
    set(&mut all, RELS, &less);
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    assert!(names_the_part(&loaded, RELS));
    assert_eq!(by_order(&loaded), ["VeryHidden"]);
    let entry = rels
        .split_inclusive("/>")
        .find(|r| r.contains("sheet3.xml"));
    set(&mut all, RELS, &rels.replace(entry.unwrap(), ""));
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    assert!(names_the_part(&loaded, RELS));
    assert!(by_order(&loaded).is_empty());
    let before = zcel_io::load(&fixtures().join("corpus/hidden-sheets.xlsx")).unwrap();
    assert!(shown(&loaded.book) == shown(&before.book));
}

/// A program that moves a sheet leaves its id and part with it, so the ids
/// go before the order of the tabs.
#[test]
fn a_sheet_that_was_moved_keeps_its_cells() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let mut all = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let workbook = text(&all, "xl/workbook.xml");
    let first = r#"<sheet name="Visible" sheetId="1" r:id="rId1"/>"#;
    let last = r#"<sheet name="Also visible" sheetId="4" r:id="rId4"/>"#;
    assert!(workbook.contains(first) && workbook.contains(last));
    let moved = workbook.replace(first, "<x/>").replace(last, first);
    set(&mut all, "xl/workbook.xml", &moved.replace("<x/>", last));
    all.retain(|(n, _)| n != RELS);
    package(&all, &odd);
    let book = zcel_io::load(&odd).unwrap().book;
    let first = shown(&book).remove(0);
    assert_eq!(first.0, "Also visible");
    assert_eq!(first.2[0].as_deref(), Some("the second visible sheet"));
}

/// Excel keeps a sheet whose part is gone, empty; so does zcel, and says
/// so. A part no sheet is left for is named too.
#[test]
fn sheets_and_parts_left_over_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let whole = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let mut all = whole.clone();
    all.retain(|(n, _)| n != "xl/worksheets/sheet4.xml");
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let missing = Warning::SheetsMissing(vec!["Also visible".into()]);
    assert!(loaded.report.warnings().contains(&missing));
    assert_eq!(loaded.book.sheet_count(), 4);
    save(&loaded.book, &odd, &out);
    let back = zcel_io::load(&out).unwrap();
    assert!(back.report.is_empty(), "{:?}", back.report);
    assert!(shown(&back.book) == shown(&loaded.book));

    let mut all = whole.clone();
    let sheet = text(&whole, "xl/worksheets/sheet4.xml");
    set(&mut all, "xl/worksheets/sheet5.xml", &sheet);
    all.retain(|(n, _)| n != RELS && n != TYPES);
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let unnamed = Warning::SheetsUnnamed(vec!["xl/worksheets/sheet5.xml".into()]);
    assert!(loaded.report.warnings().contains(&unnamed));
    save(&loaded.book, &odd, &out);
    assert_eq!(text(&parts(&out), "xl/worksheets/sheet5.xml"), sheet);

    // With no sheet at all there is no workbook to show.
    let mut all = whole;
    all.retain(|(n, _)| !n.starts_with("xl/worksheets/"));
    package(&all, &odd);
    let refused = zcel_io::load(&odd).err().unwrap();
    assert!(matches!(refused, Error::Corrupt(_)), "{refused}");
}

/// The bytes of a package with those of the entry `name` changed in the
/// middle, so that they do not unpack, or with its header overwritten.
fn broken(file: &Path, name: &str, header: bool) -> Vec<u8> {
    let mut bytes = std::fs::read(file).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let entry = zip.by_name(name).unwrap();
    let (start, data) = (entry.header_start(), entry.data_start().unwrap());
    let middle = data + entry.compressed_size() / 2;
    drop(entry);
    drop(zip);
    let at = if header { start } else { middle } as usize;
    for byte in &mut bytes[at..at + 8] {
        *byte ^= 0xff;
    }
    bytes
}

/// A part whose packed bytes are damaged is one part less, and no reason to
/// refuse the file or to fail its save.
#[test]
fn a_part_that_does_not_unpack_is_named_and_the_file_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let whole = fixtures().join("excel-oracle/views-src.xlsx");
    let sheets = zcel_io::load(&whole).unwrap().book.sheet_count();
    for name in [
        TYPES,
        ROOT,
        RELS,
        "docProps/app.xml",
        "docProps/core.xml",
        "xl/styles.xml",
        "xl/theme/theme1.xml",
        "xl/worksheets/sheet1.xml",
    ] {
        for header in [false, true] {
            let at = format!("{name}, header: {header}");
            std::fs::write(&odd, broken(&whole, name, header)).unwrap();
            let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert!(names_the_part(&loaded, name), "{at}: {:?}", loaded.report);
            let book = loaded.book;
            let options = SaveOptions::default();
            let first = book.first_sheet();
            zcel_io::prepare_with(&book, first, &out, Some(&odd), options)
                .and_then(|file| file.write(&out))
                .unwrap_or_else(|e| panic!("{at}: {e}"));
            let back = zcel_io::load(&out).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(back.book.sheet_count(), sheets, "{at}");
        }
    }
    std::fs::write(&odd, broken(&whole, "xl/workbook.xml", false)).unwrap();
    let refused = zcel_io::load(&odd).err().unwrap().to_string();
    assert!(refused.contains("xl/workbook.xml"), "{refused}");
}

/// A file that is no workbook any more when it is saved over holds nothing
/// to carry over, and the save says so before it is written.
#[test]
fn a_file_cut_short_after_it_was_read_is_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("book.xlsm");
    std::fs::copy(fixtures().join("corpus/macros.xlsm"), &file).unwrap();
    let book = zcel_io::load(&file).unwrap().book;
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    let options = SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &file, None, options).unwrap();
    assert!(made.damaged()[0].contains("macros"), "{:?}", made.damaged());
    made.write(&file).unwrap();
    let back = zcel_io::load(&file).unwrap().book;
    assert!(shown(&back) == shown(&book));
}

/// A name that says a sheet is somewhere it is not: outside the package, on
/// the web, in the workbook part itself or in its relationships.
#[test]
fn relationships_that_lead_elsewhere_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let from = fixtures().join("corpus/hidden-sheets.xlsx");
    let whole = parts(&from);
    let before = shown(&zcel_io::load(&from).unwrap().book);
    let rels = text(&whole, RELS);
    let sheet = r#"Target="worksheets/sheet2.xml""#;
    assert!(rels.contains(sheet));
    let outside = dir.path().join("secret.xml");
    std::fs::write(&outside, "<worksheet/>").unwrap();
    let outside = format!(r#"Target="file:///{}""#, outside.display());
    for to in [
        r#"Target="../../../../worksheets/sheet2.xml""#,
        r#"Target="C:\Windows\win.ini""#,
        &outside,
        r#"Target="https://example.org/sheet2.xml" TargetMode="External""#,
        r#"Target="workbook.xml""#,
        r#"Target="_rels/workbook.xml.rels""#,
        r#"Target="../[Content_Types].xml""#,
        r#"Target="styles.xml""#,
        r#"Target="""#,
        r#"Target="..""#,
        r#"Target="/""#,
    ] {
        let mut all = whole.clone();
        set(&mut all, RELS, &rels.replace(sheet, to));
        package(&all, &odd);
        let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{to}: {e}"));
        assert!(names_the_part(&loaded, RELS), "{to}: {:?}", loaded.report);
        assert!(shown(&loaded.book) == before, "{to}");
        save(&loaded.book, &odd, &out);
        let back = zcel_io::load(&out).unwrap();
        assert!(back.report.is_empty(), "{to}: {:?}", back.report);
        assert!(shown(&back.book) == before, "{to}");
    }
    // The package's own that go round in a circle.
    for to in ["_rels/.rels", "../xl/workbook.xml/..", "docProps/app.xml/"] {
        let mut all = whole.clone();
        let root = text(&whole, ROOT);
        let root = root.replace(r#"Target="xl/workbook.xml""#, &format!(r#"Target="{to}""#));
        set(&mut all, ROOT, &root);
        package(&all, &odd);
        let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{to}: {e}"));
        assert!(names_the_part(&loaded, ROOT), "{to}");
        assert!(shown(&loaded.book) == before, "{to}");
    }
}

/// Two sheets that name one part, which Excel opens as two alike, and two
/// relationships of one id, of which the first counts.
#[test]
fn one_part_or_one_id_for_two_sheets_opens_and_saves() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let whole = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let rels = text(&whole, RELS);
    let mut all = whole.clone();
    set(&mut all, RELS, &rels.replace("sheet2.xml", "sheet1.xml"));
    package(&all, &odd);
    let mut loaded = zcel_io::load(&odd).unwrap();
    let before = shown(&loaded.book);
    assert_eq!(before[0].2[0], before[1].2[0]);
    save(&loaded.book, &odd, &out);
    let back = zcel_io::load(&out).unwrap();
    assert!(back.report.is_empty(), "{:?}", back.report);
    assert!(shown(&back.book) == before);
    // Without the one, the other keeps the part.
    let second = loaded.book.sheet_ids()[1];
    loaded.book.remove_sheet(second).unwrap();
    save(&loaded.book, &odd, &out);
    let after = shown(&zcel_io::load(&out).unwrap().book);
    assert_eq!(after[0].2[0], before[0].2[0]);
    assert_eq!(after.len(), 3);

    let mut all = whole;
    set(
        &mut all,
        RELS,
        &rels.replace(r#"Id="rId2""#, r#"Id="rId1""#),
    );
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    assert!(names_the_part(&loaded, RELS));
    let before = shown(&loaded.book);
    save(&loaded.book, &odd, &out);
    let back = zcel_io::load(&out).unwrap();
    assert!(back.report.is_empty(), "{:?}", back.report);
    assert!(shown(&back.book) == before);
}

/// Very many sheets, relationships and parts, with the lists that say which
/// are whose gone or naming each part again and again.
#[test]
fn very_many_parts_without_their_lists_take_no_time_out_of_proportion() {
    const MANY: usize = 1_000;
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let mut all: Parts = Vec::new();
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let sheets: String = (1..=MANY)
        .map(|n| format!(r#"<sheet name="S{n}" sheetId="{n}" r:id="rId{n}"/>"#))
        .collect();
    let caches: String = (1..=MANY)
        .map(|n| format!(r#"<pivotCache cacheId="{n}" r:id="rId{}"/>"#, n + MANY))
        .collect();
    let workbook = format!(
        r#"<workbook xmlns="{main}" xmlns:r="{r}"><sheets>{sheets}</sheets><pivotCaches>{caches}</pivotCaches></workbook>"#
    );
    set(&mut all, "xl/workbook.xml", &workbook);
    for n in 1..=MANY {
        let sheet = format!(
            r#"<worksheet xmlns="{main}"><sheetData><row r="1"><c r="A1"><v>{n}</v></c></row></sheetData></worksheet>"#
        );
        all.push((format!("xl/worksheets/sheet{n}.xml"), sheet.into_bytes()));
        // Damaged each of them, and none a pivot cache.
        let cache = format!("xl/pivotCache/pivotCacheDefinition{n}.xml");
        all.push((cache, b"<pivotCacheDefinition".to_vec()));
    }
    // One id, and one part, again and again.
    let rel =
        format!(r#"<Relationship Id="rId1" Type="{r}/worksheet" Target="worksheets/sheet1.xml"/>"#);
    let again = format!("<Relationships>{}</Relationships>", rel.repeat(MANY * 10));
    // Each sheet and cache the same part.
    let alike: String = (1..=MANY * 2)
        .map(|n| rel.replace("rId1", &format!("rId{n}")))
        .collect();
    let alike = format!("<Relationships>{alike}</Relationships>");
    for (how, rels) in [
        ("none", None),
        ("one id", Some(again)),
        ("one part", Some(alike)),
    ] {
        let mut all = all.clone();
        if let Some(rels) = rels {
            set(&mut all, RELS, &rels);
        }
        package(&all, &odd);
        let started = Instant::now();
        let loaded = zcel_io::load(&odd).unwrap();
        assert_eq!(loaded.book.sheet_count(), MANY, "{how}");
        let last = *loaded.book.sheet_ids().last().unwrap();
        let shown = loaded.book.display(last, zcel_core::CellRef::new(0, 0));
        let expected = if how == "one part" { 1 } else { MANY };
        assert_eq!(shown, Some(expected.to_string()), "{how}");
        // A warning stays one that can be read.
        let said = loaded.report.warnings().iter();
        assert!(said.map(|w| w.to_string().len()).all(|l| l < 500), "{how}");
        let options = SaveOptions::default();
        let sheet = loaded.book.first_sheet();
        zcel_io::prepare_with(&loaded.book, sheet, &out, Some(&odd), options)
            .unwrap()
            .write(&out)
            .unwrap();
        println!("{how}: {:?}", started.elapsed());
        assert!(started.elapsed() < Duration::from_secs(120), "{how}");
    }
}

/// `corpus/hidden-sheets.xlsx` with its sheets' parts numbered against the
/// order of the tabs, as programs that move and delete sheets leave them:
/// told by their order the sheets would have each other's cells.
fn numbered_backwards() -> Parts {
    let all = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let turned = |text: &str| {
        let mut out = text.to_owned();
        for n in 1..=4 {
            out = out.replace(&format!("worksheets/sheet{n}.xml"), &format!("<{n}>"));
        }
        for n in 1..=4 {
            let other = format!("worksheets/sheet{}.xml", 5 - n);
            out = out.replace(&format!("<{n}>"), &other);
        }
        out
    };
    let lists = [RELS, TYPES];
    all.into_iter()
        .map(|(name, bytes)| {
            let bytes = match lists.contains(&&*name) {
                true => turned(std::str::from_utf8(&bytes).unwrap()).into_bytes(),
                false => bytes,
            };
            (turned(&name), bytes)
        })
        .collect()
}

/// Files other programs write otherwise than Excel, which are not damaged,
/// and which Excel opens: nothing is worked out, and each sheet has its own
/// cells.
#[test]
fn a_sound_file_of_another_program_is_not_mended() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let whole = numbered_backwards();
    package(&whole, &odd);
    let before = shown(&zcel_io::load(&odd).unwrap().book);
    assert_eq!(
        before[3].2[0].as_deref(),
        Some("the second visible sheet"),
        "the sheets are as in the file they are made from"
    );
    let marked = |all: &mut Parts| {
        for (_, bytes) in all.iter_mut() {
            bytes.splice(..0, [0xEF, 0xBB, 0xBF]);
        }
    };
    let targets = |all: &mut Parts, from: &str, to: &str| {
        let rels = text(all, RELS).replace(from, to);
        set(all, RELS, &rels);
    };
    type Change<'a> = (&'a str, &'a dyn Fn(&mut Parts));
    let wide = |all: &mut Parts| {
        for (_, bytes) in all.iter_mut().filter(|(n, _)| n.ends_with(".rels")) {
            let xml = String::from_utf8(bytes.clone()).unwrap();
            let xml = format!("\u{feff}{}", xml.replace("UTF-8", "UTF-16"));
            *bytes = xml.encode_utf16().flat_map(u16::to_le_bytes).collect();
        }
    };
    let changes: [Change; 6] = [
        ("UTF-16", &wide),
        ("a byte order mark", &marked),
        ("backslashes", &|all| {
            targets(all, "worksheets/", "worksheets\\");
        }),
        ("dots", &|all| {
            targets(all, "worksheets/", "./worksheets/../worksheets/");
            let root = text(all, ROOT).replace("\"xl/", "\"./xl/");
            set(all, ROOT, &root);
        }),
        ("from the root", &|all| {
            targets(all, "worksheets/", "/xl/worksheets/");
        }),
        ("escapes", &|all| {
            targets(all, "worksheets/sheet", "worksheets/my%20sheet");
            for (name, _) in all.iter_mut() {
                *name = name.replace("worksheets/sheet", "worksheets/my%20sheet");
            }
            let types = text(all, TYPES).replace("worksheets/sheet", "worksheets/my%20sheet");
            set(all, TYPES, &types);
        }),
    ];
    for (how, change) in changes {
        let mut all = whole.clone();
        change(&mut all);
        package(&all, &odd);
        let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{how}: {e}"));
        assert!(loaded.report.is_empty(), "{how}: {:?}", loaded.report);
        assert!(shown(&loaded.book) == before, "{how}");
        save(&loaded.book, &odd, &out);
        let back = zcel_io::load(&out).unwrap();
        assert!(back.report.is_empty(), "{how}: {:?}", back.report);
        assert!(shown(&back.book) == before, "{how}");
    }
}

/// Names of parts with backslashes, which some programs that pack files on
/// Windows write.
#[test]
fn sheets_under_names_with_backslashes_are_there() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let mut all = numbered_backwards();
    package(&all, &odd);
    let before = shown(&zcel_io::load(&odd).unwrap().book);
    for (name, _) in &mut all {
        *name = name.replace("worksheets/", "worksheets\\");
    }
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report);
    assert!(shown(&loaded.book) == before);
}

/// A name with an escape in the relationships that the part itself is
/// without says which part it is all the same.
#[test]
fn escaped_targets_lead_to_parts_named_plainly() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let mut all = numbered_backwards();
    package(&all, &odd);
    let before = shown(&zcel_io::load(&odd).unwrap().book);
    let rels = text(&all, RELS).replace("worksheets/sheet", "worksheets/my%20sheet");
    set(&mut all, RELS, &rels);
    for (name, _) in &mut all {
        *name = name.replace("worksheets/sheet", "worksheets/my sheet");
    }
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let by_order = |w: &Warning| matches!(w, Warning::SheetsByOrder(_));
    assert!(!loaded.report.warnings().iter().any(by_order));
    assert!(shown(&loaded.book) == before);
    save(&loaded.book, &odd, &out);
    assert!(shown(&zcel_io::load(&out).unwrap().book) == before);
}

/// A sheet whose part is gone, beside a part left over from a sheet that was
/// deleted: whose cells those are is not known, so it is said.
#[test]
fn a_sheet_given_the_one_part_left_over_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let mut all = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let sheet = text(&all, "xl/worksheets/sheet4.xml");
    all.retain(|(n, _)| n != "xl/worksheets/sheet4.xml");
    set(&mut all, "xl/worksheets/sheet9.xml", &sheet);
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let told = Warning::SheetsByOrder(vec!["Also visible".into()]);
    assert!(
        loaded.report.warnings().contains(&told),
        "{:?}",
        loaded.report
    );
}

/// A sheet whose entry in the zip is overwritten is found by loading and by
/// saving alike to be there and unreadable, and does not take another part.
#[test]
fn a_sheet_whose_entry_is_lost_takes_no_other_part() {
    let dir = tempfile::tempdir().unwrap();
    let (whole, odd) = (dir.path().join("whole.xlsx"), dir.path().join("odd.xlsx"));
    let out = dir.path().join("out.xlsx");
    let mut all = parts(&fixtures().join("corpus/hidden-sheets.xlsx"));
    let sheet = text(&all, "xl/worksheets/sheet4.xml");
    set(&mut all, "xl/worksheets/sheet9.xml", &sheet);
    package(&all, &whole);
    let name = "xl/worksheets/sheet2.xml";
    std::fs::write(&odd, broken(&whole, name, true)).unwrap();
    let book = zcel_io::load(&odd).unwrap().book;
    let options = SaveOptions::default();
    zcel_io::prepare_with(&book, book.first_sheet(), &out, Some(&odd), options)
        .and_then(|file| file.write(&out))
        .unwrap();
    assert_eq!(text(&parts(&out), "xl/worksheets/sheet9.xml"), sheet);
    assert!(shown(&zcel_io::load(&out).unwrap().book) == shown(&book));
}

/// Loading and saving work out the same of a file whose titles, by which
/// chart sheets are told from worksheets, are in a damaged part.
#[test]
fn damaged_titles_tell_loading_and_saving_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let mut all = parts(&fixtures().join("excel-oracle/chart-sheets.xlsx"));
    all.retain(|(n, _)| n != RELS);
    let app = text(&all, "docProps/app.xml");
    let end = app.find("</TitlesOfParts>").unwrap() + "</TitlesOfParts>".len();
    set(&mut all, "docProps/app.xml", &app[..end]);
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap();
    let before = shown(&loaded.book);
    let options = SaveOptions::default();
    let first = loaded.book.first_sheet();
    zcel_io::prepare_with(&loaded.book, first, &out, Some(&odd), options)
        .and_then(|file| file.write(&out))
        .unwrap();
    let back = zcel_io::load(&out).unwrap();
    assert!(shown(&back.book) == before, "{:?}", back.report);
}

/// A part packed in a way zcel does not unpack is not damaged: it is kept as
/// it is packed.
#[test]
fn a_part_packed_in_an_unknown_way_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsm"), dir.path().join("out.xlsm"));
    let whole = fixtures().join("corpus/macros.xlsm");
    let name = "xl/vbaProject.bin";
    let mut bytes = std::fs::read(&whole).unwrap();
    // Deflate64, which Windows packs large parts with, for deflate: in the
    // part's own header and in the list at the end.
    let mut changed = 0;
    for i in 0..bytes.len() - 46 {
        let (method, named) = match bytes[i..i + 4] {
            [0x50, 0x4b, 3, 4] => (i + 8, i + 30),
            [0x50, 0x4b, 1, 2] => (i + 10, i + 46),
            _ => continue,
        };
        if bytes[named..].starts_with(name.as_bytes()) {
            assert_eq!(bytes[method], 8);
            bytes[method] = 9;
            changed += 1;
        }
    }
    assert_eq!(changed, 2);
    std::fs::write(&odd, &bytes).unwrap();
    let packed = |file: &Path| {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
        let at = zip.index_for_name(name)?;
        let entry = zip.by_index_raw(at).ok()?;
        Some((entry.compressed_size(), entry.crc32()))
    };
    let loaded = zcel_io::load(&odd).unwrap();
    assert!(names_the_part(&loaded, name), "{:?}", loaded.report);
    let options = SaveOptions::default();
    let first = loaded.book.first_sheet();
    let made = zcel_io::prepare_with(&loaded.book, first, &out, Some(&odd), options).unwrap();
    assert!(made.damaged().is_empty(), "{:?}", made.damaged());
    made.write(&out).unwrap();
    assert!(packed(&out).is_some());
    assert_eq!(packed(&out), packed(&odd));
}

/// Parts nothing asks for on load are named too when they do not unpack:
/// XML zcel does not read, and pictures.
#[test]
fn every_part_that_does_not_unpack_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let (whole, odd) = (dir.path().join("whole.xlsx"), dir.path().join("odd.xlsx"));
    let out = dir.path().join("out.xlsx");
    let mut all = parts(&fixtures().join("corpus/images.xlsx"));
    set(
        &mut all,
        "customXml/item1.xml",
        &format!("<a>{}</a>", "some text ".repeat(50)),
    );
    package(&all, &whole);
    assert!(zcel_io::load(&whole).unwrap().report.is_empty());
    for name in ["customXml/item1.xml", "xl/media/image1.png"] {
        for header in [false, true] {
            std::fs::write(&odd, broken(&whole, name, header)).unwrap();
            let loaded = zcel_io::load(&odd).unwrap();
            assert!(
                names_the_part(&loaded, name),
                "{name}, header: {header}: {:?}",
                loaded.report
            );
            let options = SaveOptions::default();
            let first = loaded.book.first_sheet();
            let made = zcel_io::prepare_with(&loaded.book, first, &out, Some(&odd), options);
            let made = made.unwrap_or_else(|e| panic!("{name}, header: {header}: {e}"));
            assert_eq!(made.damaged().is_empty(), !header, "{name}");
        }
    }
}

/// A file that cannot be read when it is saved over, on a drive that is away
/// say, holds what the save would be without.
#[test]
fn a_file_that_cannot_be_read_when_it_is_saved_is_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("book.xlsm");
    std::fs::copy(fixtures().join("corpus/macros.xlsm"), &file).unwrap();
    let book = zcel_io::load(&file).unwrap().book;
    std::fs::remove_file(&file).unwrap();
    let options = SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &file, None, options).unwrap();
    assert!(
        made.damaged().iter().any(|what| what.contains("macros")),
        "{:?}",
        made.damaged()
    );
}

/// A book written without the file it came from keeps the numbers that file
/// gave its sheets, by which a later save into that file, of the workbook
/// read back from what was written, finds each sheet's part.
#[test]
fn sheets_written_without_their_file_find_their_parts_in_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let (copy, out) = (dir.path().join("copy.xlsx"), dir.path().join("out.xlsx"));
    for name in ["direction.xlsx", "header-pictures.xlsx"] {
        let file = fixtures().join("excel-oracle").join(name);
        let book = zcel_io::load(&file).unwrap().book;
        let ids = |book: &Book| -> Vec<Option<u32>> {
            let sheets = book.sheet_ids().into_iter();
            sheets.map(|s| book.file_sheet_id(s)).collect()
        };
        let options = SaveOptions::default();
        zcel_io::prepare_from(&book, book.first_sheet(), &copy, &[], options)
            .and_then(|made| made.write(&copy))
            .unwrap();
        let back = zcel_io::load(&copy).unwrap();
        assert!(back.report.is_empty(), "{name}: {:?}", back.report);
        assert!(shown(&back.book) == shown(&book), "{name}");
        assert_eq!(ids(&back.book), ids(&book), "{name}");
        // Each sheet's part is where it was.
        save(&back.book, &file, &out);
        assert_eq!(used(&parts(&out)), used(&parts(&file)), "{name}");
    }
}
