//! Links to other workbooks, against the pair Excel made, updated,
//! changed and broke (`tools/oracle/windows/make-links.ps1`), and the
//! parts zcel writes for its own.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, LinkUpdate};
use zcel_io::{load, save, save_as};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("links")
        .join(name)
}

fn open(path: &Path) -> Book {
    load(path).unwrap().book
}

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// Every cell of the first sheet of the linked workbook, as shown.
fn shown(book: &Book) -> Vec<(CellRef, String)> {
    let s = book.first_sheet();
    let mut out = Vec::new();
    for row in 0..24 {
        for col in 0..5 {
            let at = CellRef::new(row, col);
            if let Some(v) = book.get(s, at) {
                out.push((at, v.to_string()));
            }
        }
    }
    out
}

fn text(book: &Book, cell: &str) -> String {
    book.input(book.first_sheet(), at(cell))
        .unwrap_or_default()
        .into_owned()
}

fn part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut out).unwrap();
    Some(out)
}

fn link_to(book: &Book, name: &str) -> usize {
    let found = book.external_books().iter().position(|b| b.name() == name);
    found.unwrap()
}

/// Updates every link from the file it leads to.
fn update(book: &mut Book) {
    for i in 0..book.external_books().len() {
        let source = open(Path::new(&book.external_books()[i].path));
        book.update_link(i, &source);
    }
}

#[test]
fn updating_excels_pair_gives_excels_values() {
    let mut book = open(&fixture("links-src.xlsx"));
    let get = |book: &Book, cell: &str| {
        let s = book.first_sheet();
        book.get(s, at(cell)).unwrap().to_string()
    };
    assert_eq!(get(&book, "A1"), "1.5");
    assert_eq!(get(&book, "A13"), "1.5", "a name of the source");
    let source = fixture("Source.xlsx");
    assert_eq!(
        Path::new(&book.external_books()[0].path),
        source,
        "a relative link starts from the file"
    );
    update(&mut book);
    // What Excel showed after its own update.
    for (cell, value) in [
        ("A1", "3"),
        ("A2", "80"),
        ("A3", "120"),
        ("A4", "hello"),
        ("A5", "TRUE"),
        ("A6", "#DIV/0!"),
        ("A7", "#N/A"),
        ("A8", "0"),
        ("A9", "46085"),
        ("A10", "163"),
        ("A11", "60"),
        ("A12", "14"),
        ("A13", "3"),
        ("A14", "43"),
        ("A15", "#VALUE!"),
        ("A16", "200"),
        ("A17", "4.5"),
        ("A18", "8"),
        ("A19", "9"),
        ("A20", "63"),
        ("D4", "80"),
    ] {
        assert_eq!(get(&book, cell), value, "{cell}: {}", text(&book, cell));
    }
    // Its file caches the same cells, but for what it keeps of cells no
    // formula reads any more.
    let excels = open(&fixture("links-updated.xlsx"));
    assert_eq!(shown(&book), shown(&excels));
    assert_eq!(
        book.external_books()[0].sheets[0].cells,
        excels.external_books()[0].sheets[0].cells
    );
}

#[test]
fn changing_and_breaking_give_excels_workbooks() {
    let mut book = open(&fixture("links-updated.xlsx"));
    let path = fixture("Changed.xlsx");
    let source = open(&path);
    let index = link_to(&book, "Source.xlsx");
    let edits = book.change_link(index, path.to_str().unwrap(), &source);
    book.apply_inputs(&edits.cells);
    for (name, scope, formula) in &edits.names {
        book.define_name(name, *scope, formula).unwrap();
    }
    book.update_link(index, &source);
    let excels = open(&fixture("links-changed.xlsx"));
    assert_eq!(shown(&book), shown(&excels));
    let formulas = |b: &Book| {
        (1..21)
            .map(|r| text(b, &format!("A{r}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(formulas(&book), formulas(&excels));
    assert_eq!(book.names()[0].formula(), excels.names()[0].formula());

    let edits = book.break_link(link_to(&book, "Changed.xlsx"));
    book.apply_inputs(&edits.cells);
    let excels = open(&fixture("links-broken.xlsx"));
    assert_eq!(shown(&book), shown(&excels));
    assert_eq!(formulas(&book), formulas(&excels));
    assert_eq!(book.names()[0].formula(), excels.names()[0].formula());
}

#[test]
fn an_unchanged_link_is_saved_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("links-src.xlsx");
    std::fs::copy(fixture("links-src.xlsx"), &src).unwrap();
    let book = open(&src);
    save(&book, book.first_sheet(), &src).unwrap();
    let one = "xl/externalLinks/externalLink1.xml";
    let original = fixture("links-src.xlsx");
    assert_eq!(part(&src, one), part(&original, one));
    let again = open(&src);
    assert_eq!(shown(&again), shown(&book));
    for r in 1..21 {
        let cell = format!("A{r}");
        assert_eq!(text(&again, &cell), text(&book, &cell));
    }
    // Saved in another folder, it still leads to the same files.
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let moved = sub.join("moved.xlsx");
    save_as(&book, book.first_sheet(), &moved, Some(&src)).unwrap();
    let paths =
        |b: &Book| -> Vec<String> { b.external_books().iter().map(|l| l.path.clone()).collect() };
    assert_eq!(paths(&open(&moved)), paths(&book));
    assert_eq!(part(&moved, one), part(&original, one));
}

#[test]
fn a_link_made_in_zcel_is_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("Source.xlsx");
    std::fs::copy(fixture("Source.xlsx"), &source_path).unwrap();
    let folder = dir.path().to_str().unwrap().to_owned();
    let sep = std::path::MAIN_SEPARATOR;
    let mut book = Book::new();
    let s = book.first_sheet();
    let link = book.add_external(source_path.to_str().unwrap());
    // One nothing reads is not written.
    book.add_external(dir.path().join("Unused.xlsx").to_str().unwrap());
    for (cell, formula) in [
        ("A1", format!("='{folder}{sep}[Source.xlsx]Sheet1'!A2")),
        (
            "A2",
            format!("=SUM('{folder}{sep}[Source.xlsx]Sheet1'!D1:D4)"),
        ),
        ("A3", format!("='{folder}{sep}Source.xlsx'!Rate")),
    ] {
        book.set_input(s, at(cell), &formula).unwrap();
    }
    book.update_link(link, &open(&source_path));
    book.set_link_update(LinkUpdate::Never);
    let out = dir.path().join("Book.xlsx");
    save(&book, s, &out).unwrap();

    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    for f in ["[1]Sheet1!A2", "SUM([1]Sheet1!D1:D4)", "[1]!Rate"] {
        assert!(sheet.contains(f), "{f} in {sheet}");
    }
    let link = part(&out, "xl/externalLinks/externalLink1.xml").unwrap();
    for piece in [
        r#"<sheetName val="Sheet1"/><sheetName val="My Data's"/>"#,
        r#"<definedName name="Rate" refersTo="="#,
        r#"<sheetData sheetId="0"><row r="1"><cell r="A1"><v>3</v></cell><cell r="D1"><v>20</v></cell></row>"#,
        r#"<sheetData sheetId="1"/>"#,
    ] {
        let link = link.replace("&apos;", "'");
        assert!(link.contains(piece), "{piece} in {link}");
    }
    let rels = part(&out, "xl/externalLinks/_rels/externalLink1.xml.rels").unwrap();
    assert!(
        rels.contains(r#"Target="Source.xlsx" TargetMode="External""#),
        "{rels}"
    );
    assert!(part(&out, "xl/externalLinks/externalLink2.xml").is_none());
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert!(workbook.contains(r#"updateLinks="never""#), "{workbook}");
    assert_eq!(workbook.matches("<externalReference ").count(), 1);

    let again = open(&out);
    assert_eq!(again.link_update(), LinkUpdate::Never);
    for (cell, value) in [("A1", "40"), ("A2", "200"), ("A3", "3")] {
        assert_eq!(text(&again, cell), text(&book, cell));
        let shown = again.get(again.first_sheet(), at(cell)).unwrap();
        assert_eq!(shown.to_string(), value);
    }
}

#[test]
fn a_broken_link_leaves_the_file_and_the_others_close_ranks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("links-src.xlsx");
    std::fs::copy(fixture("links-src.xlsx"), &path).unwrap();
    let mut book = open(&path);
    book.remove_name("FarAway", None);
    let edits = book.break_link(0);
    book.apply_inputs(&edits.cells);
    // Twice, the second save going into the first one's file.
    for _ in 0..2 {
        save(&book, book.first_sheet(), &path).unwrap();
        let sheet = part(&path, "xl/worksheets/sheet1.xml").unwrap();
        assert!(sheet.contains("<f>[1]Sheet1!A1</f>"), "{sheet}");
        assert!(!sheet.contains("[2]"), "{sheet}");
        let again = open(&path);
        assert_eq!(again.external_books().len(), 1);
        assert_eq!(again.external_books()[0].name(), "Other one.xlsx");
        assert_eq!(shown(&again), shown(&book));
        assert_eq!(text(&again, "A17"), text(&book, "A17"));
    }
}

#[test]
fn reading_a_link_opens_no_other_file() {
    // A path on another computer comes back as text, at once.
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    let path = r"\\no-such-computer\share\Budget.xlsx";
    book.add_external(path);
    book.set_input(
        s,
        at("A1"),
        r"='\\no-such-computer\share\[Budget.xlsx]S'!A1",
    )
    .unwrap();
    let out = dir.path().join("Book.xlsx");
    save(&book, s, &out).unwrap();
    let started = std::time::Instant::now();
    let again = open(&out);
    assert!(started.elapsed().as_secs() < 2);
    assert_eq!(again.external_books()[0].path, path);
}

/// Writes a workbook with links made in zcel beside a source of Excel's,
/// for `tools/oracle/windows/check-links.ps1` to open and update in Excel.
/// Run with `ZCEL_ORACLE_DIR` set and `--ignored`.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_links_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let sub = out.join("sub dir");
    std::fs::create_dir_all(&sub).unwrap();
    for to in [out.join("Source.xlsx"), sub.join("Far #1.xlsx")] {
        std::fs::copy(fixture("Source.xlsx"), to).unwrap();
    }
    let mut book = Book::new();
    let s = book.first_sheet();
    let near = format!("{}\\[Source.xlsx]", out.display());
    let far = format!("{}\\[Far #1.xlsx]", sub.display());
    let formulas = [
        format!("='{near}Sheet1'!A1"),
        format!("=SUM('{near}Sheet1'!D:D)"),
        format!("=VLOOKUP(\"k3\",'{near}Sheet1'!$C$1:$D$4,2,FALSE)"),
        format!("='{near}My Data''s'!B2"),
        format!("='{}\\Source.xlsx'!Rate*2", out.display()),
        format!("=SUM('{}\\Source.xlsx'!Pair)", out.display()),
        format!("='{far}Sheet1'!A4"),
        format!("=COUNTA('{far}Sheet1'!A1:A9)+'{near}Sheet1'!A2"),
        format!("='{far}Sheet1'!A6"),
        format!("='{far}Sheet1'!A5"),
        "=Afar+1".to_owned(),
        format!("='{near}Sheet1'!A1:A3"),
    ];
    for path in [out.join("Source.xlsx"), sub.join("Far #1.xlsx")] {
        book.add_external(path.to_str().unwrap());
    }
    book.define_name("Afar", None, &format!("'{far}Sheet1'!$A$2"))
        .unwrap();
    for (row, formula) in formulas.iter().enumerate() {
        book.set_input(s, CellRef::new(row as u32, 0), formula)
            .unwrap();
    }
    update(&mut book);
    save(&book, s, &out.join("made.xlsx")).unwrap();
    // Excel's own, with a link broken and the other led elsewhere.
    let mut book = open(&fixture("links-updated.xlsx"));
    let changed = open(&fixture("Changed.xlsx"));
    let to = out.join("Changed.xlsx");
    std::fs::copy(fixture("Changed.xlsx"), &to).unwrap();
    let edits = book.break_link(link_to(&book, "Other one.xlsx"));
    book.apply_inputs(&edits.cells);
    let index = link_to(&book, "Source.xlsx");
    let edits = book.change_link(index, to.to_str().unwrap(), &changed);
    book.apply_inputs(&edits.cells);
    for (name, scope, formula) in &edits.names {
        book.define_name(name, *scope, formula).unwrap();
    }
    book.update_link(index, &changed);
    let source = fixture("links-updated.xlsx");
    save_as(&book, s, &out.join("worked.xlsx"), Some(&source)).unwrap();
}

/// Excel's workbook with the definitions of the source's names taken out
/// of its link, as Excel itself writes one it could not update.
fn without_definitions(dir: &Path) -> PathBuf {
    let source = std::fs::File::open(fixture("links-src.xlsx")).unwrap();
    let mut zip = zip::ZipArchive::new(source).unwrap();
    let path = dir.join("unread.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let mut cut = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name.starts_with("xl/externalLinks/externalLink") {
            let mut text = String::from_utf8(bytes).unwrap();
            while let Some(start) = text.find(" refersTo=\"") {
                let value = start + " refersTo=\"".len();
                let end = value + text[value..].find('"').unwrap() + 1;
                text.replace_range(start..end, "");
                cut += 1;
            }
            bytes = text.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut out, &bytes).unwrap();
    }
    out.finish().unwrap();
    assert!(cut > 0);
    path
}

/// Measured in Excel 365 on 2026-12-24: the formulas show what the file
/// has for them, and `#NAME?` once they are worked out again or entered
/// anew.
#[test]
fn a_name_the_file_does_not_define_shows_the_value_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = without_definitions(dir.path());
    let excel = shown(&open(&fixture("links-src.xlsx")));
    let mut book = open(&path);
    assert_eq!(shown(&book), excel);
    let s = book.first_sheet();
    let get = |book: &Book, cell: &str| book.get(s, at(cell)).unwrap().to_string();
    assert_eq!(get(&book, "A13"), "1.5");

    // Saved, it is as it was, and so is a link written anew.
    let saved = dir.path().join("saved.xlsx");
    save_as(&book, s, &saved, Some(&path)).unwrap();
    assert_eq!(shown(&open(&saved)), excel);
    save(&book, s, &saved).unwrap();
    let link = part(&saved, "xl/externalLinks/externalLink1.xml").unwrap();
    assert!(link.contains("<definedName name="), "{link}");
    assert!(!link.contains("refersTo"), "{link}");

    // A formula that reads it takes the value it shows.
    book.set_input(s, at("H1"), "=A13*2").unwrap();
    assert_eq!(get(&book, "H1"), "3");
    let formula = text(&book, "A13");
    book.set_input(s, at("H2"), &formula).unwrap();
    assert_eq!(get(&book, "H2"), "#NAME?");
    book.calculate_all();
    assert_eq!(get(&book, "A13"), "#NAME?");

    // Updating the link reads the name.
    let source = open(&fixture("Source.xlsx"));
    let link = link_to(&book, "Source.xlsx");
    book.update_link(link, &source);
    assert_ne!(get(&book, "A13"), "#NAME?");
    assert_eq!(get(&book, "A13"), get(&book, "H2"));
}
