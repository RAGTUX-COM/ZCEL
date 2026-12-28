//! Parts of a package that are damaged so that their XML cannot be read:
//! loading says which, by name, and a save that does not change what they
//! hold leaves them in the file byte for byte, with what points at them.

use std::path::{Path, PathBuf};

use zcel_core::CellRef;
use zcel_io::Warning;

type Parts = Vec<(String, Vec<u8>)>;

fn fixture(name: &str) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fixtures.join(name)
}

/// The parts of a package, in order, by name.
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

fn part<'a>(parts: &'a Parts, name: &str) -> Option<&'a [u8]> {
    let found = parts.iter().find(|(n, _)| n == name);
    found.map(|(_, bytes)| &bytes[..])
}

/// A copy of each kind of part, by a fixture that has it.
const PARTS: &[(&str, &str)] = &[
    ("xl/_rels/workbook.xml.rels", "excel-oracle/views-src.xlsx"),
    ("[Content_Types].xml", "excel-oracle/views-src.xlsx"),
    ("_rels/.rels", "excel-oracle/views-src.xlsx"),
    ("docProps/app.xml", "excel-oracle/views-src.xlsx"),
    ("docProps/core.xml", "excel-oracle/views-src.xlsx"),
    (
        "xl/activeX/_rels/activeX1.xml.rels",
        "metafiles/objects.xlsx",
    ),
    ("xl/activeX/activeX1.xml", "metafiles/objects.xlsx"),
    (
        "xl/charts/_rels/chart1.xml.rels",
        "excel-oracle/chart-styles-gallery-src.xlsx",
    ),
    (
        "xl/charts/_rels/chartEx1.xml.rels",
        "excel-oracle/chart-ex.xlsx",
    ),
    (
        "xl/charts/chart1.xml",
        "excel-oracle/chart-styles-gallery-src.xlsx",
    ),
    ("xl/charts/chartEx1.xml", "excel-oracle/chart-ex.xlsx"),
    (
        "xl/charts/colors1.xml",
        "excel-oracle/chart-styles-gallery-src.xlsx",
    ),
    (
        "xl/charts/style1.xml",
        "excel-oracle/chart-styles-gallery-src.xlsx",
    ),
    (
        "xl/chartsheets/_rels/sheet1.xml.rels",
        "excel-oracle/chart-sheets.xlsx",
    ),
    (
        "xl/chartsheets/sheet1.xml",
        "excel-oracle/chart-sheets.xlsx",
    ),
    ("xl/comments1.xml", "excel-oracle/notes-src.xlsx"),
    ("xl/ctrlProps/ctrlProp1.xml", "metafiles/objects.xlsx"),
    ("xl/diagrams/colors1.xml", "excel-oracle/smartart.xlsx"),
    ("xl/diagrams/data4.xml", "excel-oracle/smartart.xlsx"),
    ("xl/diagrams/drawing1.xml", "excel-oracle/smartart.xlsx"),
    ("xl/diagrams/layout2.xml", "excel-oracle/smartart.xlsx"),
    ("xl/diagrams/quickStyle1.xml", "excel-oracle/smartart.xlsx"),
    ("xl/drawings/_rels/drawing1.xml.rels", "corpus/images.xlsx"),
    (
        "xl/drawings/_rels/vmlDrawing2.vml.rels",
        "excel-oracle/header-picture.xlsx",
    ),
    ("xl/drawings/drawing1.xml", "corpus/images.xlsx"),
    ("xl/drawings/vmlDrawing1.vml", "excel-oracle/notes-src.xlsx"),
    (
        "xl/externalLinks/_rels/externalLink1.xml.rels",
        "corpus/external.xlsx",
    ),
    ("xl/externalLinks/externalLink1.xml", "corpus/external.xlsx"),
    (
        "xl/featurePropertyBag/featurePropertyBag.xml",
        "excel-oracle/cell-formats.xlsx",
    ),
    ("xl/metadata.xml", "excel-oracle/forecast-ets.xlsx"),
    ("xl/persons/person.xml", "excel-oracle/notes-src.xlsx"),
    (
        "xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels",
        "excel-oracle/pivot-classic-empty.xlsx",
    ),
    (
        "xl/pivotCache/pivotCacheDefinition1.xml",
        "excel-oracle/pivot-classic-empty.xlsx",
    ),
    (
        "xl/pivotCache/pivotCacheRecords1.xml",
        "excel-oracle/pivot-classic-empty.xlsx",
    ),
    (
        "xl/pivotTables/_rels/pivotTable1.xml.rels",
        "excel-oracle/pivot-classic-empty.xlsx",
    ),
    (
        "xl/pivotTables/pivotTable1.xml",
        "excel-oracle/pivot-classic-empty.xlsx",
    ),
    (
        "xl/richData/_rels/richValueRel.xml.rels",
        "excel-oracle/pictures-in-cells.xlsx",
    ),
    ("xl/richData/rdRichValueTypes.xml", "corpus/values.xlsx"),
    ("xl/richData/rdrichvalue.xml", "corpus/values.xlsx"),
    ("xl/richData/rdrichvaluestructure.xml", "corpus/values.xlsx"),
    (
        "xl/richData/richValueRel.xml",
        "excel-oracle/pictures-in-cells.xlsx",
    ),
    (
        "xl/sharedStrings.xml",
        "excel-oracle/theme-office-2013.xlsx",
    ),
    (
        "xl/slicerCaches/slicerCache1.xml",
        "excel-oracle/slicers-table.xlsx",
    ),
    ("xl/slicers/slicer1.xml", "excel-oracle/slicers-table.xlsx"),
    ("xl/styles.xml", "excel-oracle/views-src.xlsx"),
    ("xl/tables/table1.xml", "excel-oracle/theme-parts.xlsx"),
    ("xl/theme/theme1.xml", "excel-oracle/views-src.xlsx"),
    (
        "xl/threadedComments/threadedComment1.xml",
        "excel-oracle/notes-src.xlsx",
    ),
    (
        "xl/timelineCaches/timelineCache1.xml",
        "excel-oracle/slicers-timeline.xlsx",
    ),
    (
        "xl/timelines/timeline1.xml",
        "excel-oracle/slicers-timeline.xlsx",
    ),
    ("xl/workbook.xml", "excel-oracle/views-src.xlsx"),
    (
        "xl/worksheets/_rels/sheet1.xml.rels",
        "excel-oracle/links-src.xlsx",
    ),
    ("xl/worksheets/sheet1.xml", "excel-oracle/views-src.xlsx"),
];

/// Those a save writes anew whatever changed, or that hold what the cells
/// show: what could not be read in them is lost, and the caller is told
/// before the file is written.
const WRITTEN_ANEW: &[&str] = &[
    "xl/charts/_rels/chartEx1.xml.rels",
    "xl/metadata.xml",
    "xl/richData/_rels/richValueRel.xml.rels",
    "xl/richData/rdrichvalue.xml",
    "xl/richData/rdrichvaluestructure.xml",
    "xl/richData/richValueRel.xml",
    "xl/sharedStrings.xml",
    "xl/styles.xml",
    "xl/workbook.xml",
    "xl/worksheets/_rels/sheet1.xml.rels",
    "xl/worksheets/sheet1.xml",
];

/// Those without which the package is no package: written anew with what
/// they said of its parts, and nothing of the workbook is lost.
const OF_THE_PACKAGE: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "xl/_rels/workbook.xml.rels",
];

fn prepared(at: &str, book: &zcel_core::Book, odd: &Path, out: &Path) -> zcel_io::Prepared {
    let options = zcel_io::SaveOptions::default();
    zcel_io::prepare_with(book, book.first_sheet(), out, Some(odd), options)
        .unwrap_or_else(|e| panic!("{at}: {e}"))
}

/// Damages the part `name` of `file` and looks at what loading says and a
/// save leaves.
fn check(file: &str, name: &str, what: &str, damage: &dyn Fn(&mut Vec<u8>)) {
    let at = format!("{name} of {file} {what}");
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let mut all = parts(&fixture(file));
    let of = all.iter_mut().find(|(n, _)| n == name);
    let of = of.unwrap_or_else(|| panic!("no {at}"));
    damage(&mut of.1);
    let bytes = of.1.clone();
    package(&all, &odd);
    let loaded = zcel_io::load(&odd).unwrap_or_else(|e| panic!("{at}: {e}"));
    let said = [
        Warning::PartUnreadable(name.into()),
        Warning::PartDamaged(name.into()),
    ];
    let warnings = loaded.report.warnings();
    assert!(
        warnings.iter().any(|w| said.contains(w)),
        "{at}: {warnings:?}"
    );
    let named = warnings.iter().filter(|w| said.contains(w)).count();
    assert_eq!(named, 1, "{at}: {warnings:?}");

    let mut book = loaded.book;
    for changed in [false, true] {
        if changed {
            let cell: CellRef = "Z60".parse().unwrap();
            let _ = book.set_input(book.first_sheet(), cell, "1");
        }
        let file = prepared(&at, &book, &odd, &out);
        file.write(&out).unwrap();
        let told = file.damaged().iter().any(|d| d.contains(name));
        let after = parts(&out);
        let kept = part(&after, name) == Some(&bytes[..]);
        if WRITTEN_ANEW.contains(&name) {
            assert!(told || kept, "{at}: lost, and nothing said");
        } else if OF_THE_PACKAGE.contains(&name) {
            // Damaged still, it would keep Excel from opening the file.
            assert!(!told && !kept, "{at}");
        } else {
            // A workbook that names each part again names it by what it is.
            assert!(kept, "{at}: not kept (changed: {changed})");
            assert!(!told, "{at}: {:?}", file.damaged());
            for (other, _) in &all {
                let there = part(&after, other).is_some();
                assert!(
                    there || other == "xl/calcChain.xml",
                    "{at}: {other} is gone"
                );
            }
        }
        // What was saved opens again as it was.
        let back = zcel_io::load(&out).unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(back.book.sheet_count(), book.sheet_count(), "{at}");
    }
}

/// Each kind of part cut short.
#[test]
fn a_part_cut_short_is_told_of_and_kept() {
    for (name, file) in PARTS {
        check(file, name, "cut short", &|b| b.truncate(b.len() / 2));
    }
}

/// Each with an end tag near its end that ends nothing.
#[test]
fn a_part_with_tags_that_do_not_match_is_told_of_and_kept() {
    for (name, file) in PARTS.iter().filter(|(n, _)| !n.ends_with(".vml")) {
        check(file, name, "with a wrong tag", &|b| {
            let at = b.windows(2).rposition(|w| w == b"</");
            let at = at.unwrap_or(b.len());
            b.splice(at..at, *b"</wrong>");
        });
    }
}

/// Each with nothing in it but what a disk leaves of a lost block.
#[test]
fn a_part_of_nothing_is_told_of_and_kept() {
    // Without the workbook part, or what it names, there is no workbook.
    let needed = ["xl/workbook.xml"];
    for (name, file) in PARTS.iter().filter(|(n, _)| !needed.contains(n)) {
        check(file, name, "of nothing", &|b| b.fill(0));
    }
}

/// A value the damage cuts in two is no value: the cell is not read as a
/// number shorter than it was, nor a text half as long.
#[test]
fn a_value_cut_in_two_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let cut = |name: &str, xml: &str| {
        let mut all = parts(&fixture("corpus/values.xlsx"));
        let of = all.iter_mut().find(|(n, _)| n == name).unwrap();
        of.1 = xml.as_bytes().to_vec();
        package(&all, &odd);
        zcel_io::load(&odd).unwrap().book
    };
    let head = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1">"#;
    let book = cut(
        "xl/worksheets/sheet1.xml",
        &format!(r#"{head}<c r="A1"><v>12</v></c><c r="B1"><v>123"#),
    );
    let value = |book: &zcel_core::Book, at: &str| {
        let at: CellRef = at.parse().unwrap();
        book.display(book.first_sheet(), at)
    };
    assert_eq!(
        (value(&book, "A1"), value(&book, "B1")),
        (Some("12".to_owned()), None)
    );
}

/// What is typed where a damaged part was is written, and the question
/// before the save says what the part held is lost.
/// The properties cut inside a text can be read up to there: making them
/// anew from that much would end the list of what the file holds early.
#[test]
fn properties_cut_inside_a_text_are_left_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    for (name, cut) in [
        ("docProps/app.xml", "<TitlesOfParts>"),
        ("docProps/core.xml", "<dcterms:created"),
    ] {
        let mut parts = parts(&fixture("twins/rules.xlsx"));
        let (_, bytes) = parts.iter_mut().find(|(n, _)| n == name).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        let list = text.find(cut).unwrap();
        let first = text[list..].find("20").or(text[list..].find("<vt:lpstr>"));
        let first = first.unwrap() + if cut.starts_with("<T") { 10 } else { 0 };
        bytes.truncate(list + first + 2);
        let was = bytes.clone();
        let odd = dir.path().join("odd.xlsx");
        package(&parts, &odd);
        let book = zcel_io::load(&odd).unwrap().book;
        let out = dir.path().join("out.xlsx");
        let source = std::fs::read(&odd).unwrap();
        let options = zcel_io::SaveOptions::default();
        zcel_io::save_from(&book, book.first_sheet(), &out, &source, options).unwrap();
        let after = self::parts(&out);
        assert_eq!(part(&after, name), Some(&was[..]), "{name}");
    }
}

#[test]
fn a_note_put_where_the_damaged_ones_were_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    for name in ["xl/comments1.xml", "xl/drawings/vmlDrawing1.vml"] {
        let mut all = parts(&fixture("excel-oracle/notes-src.xlsx"));
        let of = all.iter_mut().find(|(n, _)| n == name).unwrap();
        of.1.truncate(of.1.len() / 2);
        package(&all, &odd);
        let mut book = zcel_io::load(&odd).unwrap().book;
        let sheet = book.first_sheet();
        let at: CellRef = "H9".parse().unwrap();
        book.set_note(sheet, at, Some(zcel_core::Note::new("hello", Some("me"))));
        let file = prepared(name, &book, &odd, &out);
        assert!(
            file.damaged().iter().any(|d| d.contains(name)),
            "{:?}",
            file.damaged()
        );
        file.write(&out).unwrap();
        let back = zcel_io::load(&out).unwrap();
        assert!(back.report.is_empty(), "{:?}", back.report);
        assert_eq!(back.book.notes(sheet).unwrap()[&at].text, "hello");
    }
}

/// Each part of a binary or OpenDocument workbook that zcel reads: loading
/// says which is damaged, and the question before a save over it that what
/// it held is lost, since such a file is written anew.
#[test]
fn damaged_parts_of_the_other_formats_are_told_of() {
    let dir = tempfile::tempdir().unwrap();
    for (file, ending) in [
        ("other/values.xlsb", "xlsb"),
        ("twins/formulas.xlsb", "xlsb"),
        ("twins/objects.xlsb", "xlsb"),
        ("twins/rules.xlsb", "xlsb"),
        ("xlsb/pivot-filter2-two-raw.xlsb", "xlsb"),
        ("twins/objects.ods", "ods"),
        ("twins/objects-libreoffice.ods", "ods"),
    ] {
        let odd = dir.path().join(format!("odd.{ending}"));
        let out = dir.path().join(format!("out.{ending}"));
        let whole = parts(&fixture(file));
        package(&whole, &odd);
        let loaded = zcel_io::load(&odd).unwrap();
        let of_parts =
            |w: &&Warning| matches!(w, Warning::PartDamaged(_) | Warning::PartUnreadable(_));
        let warnings = loaded.report.warnings();
        assert_eq!(warnings.iter().find(of_parts), None, "{file}");
        // Those that say nothing of the workbook are not read.
        let unread = [
            "binaryIndex",
            "calcChain",
            "printerSettings",
            "Thumbnails",
            "manifest.rdf",
            "Configurations2",
            "layout-cache",
        ];
        for (name, bytes) in &whole {
            let read = [".bin", ".xml", ".rels", ".vml"]
                .iter()
                .any(|e| name.ends_with(e));
            if !read || unread.iter().any(|u| name.contains(u)) || bytes.len() < 40 {
                continue;
            }
            for (how, len) in [
                ("in the middle", bytes.len() / 2),
                ("at its end", bytes.len() - 2),
            ] {
                let at = format!("{name} of {file} cut {how}");
                let mut all = whole.clone();
                let of = all.iter_mut().find(|(n, _)| n == name).unwrap();
                of.1.truncate(len);
                package(&all, &odd);
                let loaded = match zcel_io::load(&odd) {
                    Ok(loaded) => loaded,
                    // Without these there is no workbook to show.
                    Err(e) => {
                        let main = ["workbook.bin", "content.xml", "workbook.bin.rels"];
                        assert!(main.iter().any(|m| name.ends_with(m)), "{at}: {e}");
                        continue;
                    }
                };
                let said = [
                    Warning::PartUnreadable(name.clone()),
                    Warning::PartDamaged(name.clone()),
                ];
                let warnings = loaded.report.warnings();
                assert_eq!(
                    warnings.iter().filter(|w| said.contains(w)).count(),
                    1,
                    "{at}: {warnings:?}"
                );
                let file = prepared(&at, &loaded.book, &odd, &out);
                let told = file.damaged().iter().any(|d| d.contains(&**name));
                file.write(&out).unwrap();
                let kept = part(&parts(&out), name).is_some_and(|b| b.len() == len);
                let of_the_package =
                    OF_THE_PACKAGE.contains(&&**name) || name == "META-INF/manifest.xml";
                let listed = file.damaged();
                assert!(told != (kept || of_the_package), "{at}: {listed:?}");
                zcel_io::load(&out).unwrap_or_else(|e| panic!("{at}: {e}"));
            }
        }
    }
}

/// A PivotTable that is whole XML and none zcel can read is not taken out
/// of the file for that.
#[test]
fn a_pivot_table_zcel_cannot_read_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (odd, out) = (dir.path().join("odd.xlsx"), dir.path().join("out.xlsx"));
    let name = "xl/pivotTables/pivotTable1.xml";
    let mut all = parts(&fixture("excel-oracle/pivot-classic-empty.xlsx"));
    let of = all.iter_mut().find(|(n, _)| n == name).unwrap();
    of.1 = br#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P"/>"#.to_vec();
    let bytes = of.1.clone();
    package(&all, &odd);
    let mut book = zcel_io::load(&odd).unwrap().book;
    let _ = book.set_input(book.first_sheet(), "Z60".parse().unwrap(), "1");
    prepared(name, &book, &odd, &out).write(&out).unwrap();
    let after = parts(&out);
    assert_eq!(part(&after, name), Some(&bytes[..]));
    for (other, _) in all.iter().filter(|(n, _)| n.contains("pivot")) {
        assert!(part(&after, other).is_some(), "{other}");
    }
}
