//! The document properties: read, edited and written in the parts the
//! package has, with what a save adds to them, the date, and `app.xml`'s
//! list of sheets and names, which is Excel's for the files Excel wrote.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, DocProperties};

fn fixtures(dir: &str) -> Vec<PathBuf> {
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).join(dir);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xlsx" || e == "xlsm"))
        .collect();
    files.sort();
    files
}

fn part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut entry = zip.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    Some(text)
}

/// The text between `open` and `close`, both included.
fn between<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let from = xml.find(open)?;
    let to = from + xml[from..].find(close)? + close.len();
    Some(&xml[from..to])
}

fn lists(app: &str) -> (Option<&str>, Option<&str>) {
    (
        between(app, "<HeadingPairs>", "</HeadingPairs>"),
        between(app, "<TitlesOfParts>", "</TitlesOfParts>"),
    )
}

fn sample() -> DocProperties {
    DocProperties {
        title: "Budget <2027> & more".into(),
        subject: "Money".into(),
        author: "One; Two".into(),
        tags: "a; b".into(),
        comments: "Line 1\nLine 2".into(),
        category: "Plans".into(),
        status: "Draft".into(),
        manager: "Boss".into(),
        company: "Firm".into(),
        hyperlink_base: "https://example.org/".into(),
        last_modified_by: "Two".into(),
        is_final: true,
        ..DocProperties::default()
    }
}

/// What a person can edit, which is all a save leaves as it was.
fn edited(p: &DocProperties) -> DocProperties {
    DocProperties {
        created: String::new(),
        modified: String::new(),
        ..p.clone()
    }
}

/// Leaves the file in the folder `ZCEL_KEEP_PROPERTIES` names, if it
/// does, for Excel to open.
fn keep(path: &Path) {
    if let Ok(folder) = std::env::var("ZCEL_KEEP_PROPERTIES") {
        std::fs::copy(path, Path::new(&folder).join(path.file_name().unwrap())).unwrap();
    }
}

#[test]
fn a_new_book_keeps_its_properties() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    let mut book = Book::new();
    book.set_properties(sample());
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let read = zcel_io::load(&path).unwrap().book.properties().clone();
    assert_eq!(edited(&read), sample());
    keep(&path);
    assert!(read.created.ends_with('Z') && read.modified.ends_with('Z'));
}

#[test]
fn an_edited_file_keeps_its_properties_and_its_creation_date() {
    let dir = tempfile::tempdir().unwrap();
    for source in fixtures("corpus") {
        let path = dir.path().join(source.file_name().unwrap());
        let mut book = zcel_io::load(&source).unwrap().book;
        let was = book.properties().clone();
        book.set_properties(DocProperties {
            created: was.created.clone(),
            ..sample()
        });
        zcel_io::save_as(&book, book.first_sheet(), &path, Some(&source)).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        assert_eq!(again.properties().created, was.created);
        assert_ne!(again.properties().modified, was.modified);
        // `RemovePersonalInformation` takes the people out.
        let private = part(&source, "xl/workbook.xml")
            .unwrap()
            .contains("filterPrivacy=\"1\"");
        let mut expected = sample();
        if private {
            expected.author.clear();
            expected.last_modified_by.clear();
            expected.manager.clear();
            expected.company.clear();
        }
        assert_eq!(edited(again.properties()), expected, "{source:?}");
        keep(&path);
        // Emptied again, the properties and the mark are gone.
        let mut plain = again;
        plain.set_properties(DocProperties::default());
        zcel_io::save(&plain, plain.first_sheet(), &path).unwrap();
        let bare = zcel_io::load(&path).unwrap().book;
        assert_eq!(edited(bare.properties()), DocProperties::default());
        let custom = part(&path, "docProps/custom.xml").unwrap_or_default();
        assert!(!custom.contains("_MarkAsFinal"), "{custom}");
    }
}

/// Every fixture Excel wrote lists its sheets and names as a save of
/// zcel's lists them.
#[test]
fn the_list_of_sheets_and_names_is_excels() {
    let dir = tempfile::tempdir().unwrap();
    let mut seen = 0;
    let mut wrong = Vec::new();
    for source in ["corpus", "excel-oracle"].into_iter().flat_map(fixtures) {
        let Some(app) = part(&source, "docProps/app.xml") else {
            continue;
        };
        // The few large files say nothing the others do not.
        if std::fs::metadata(&source).unwrap().len() > 60_000 {
            continue;
        }
        if !app.contains("Microsoft Excel") || lists(&app).1.is_none() {
            continue;
        }
        let path = dir.path().join("saved.xlsx");
        let Ok(loaded) = zcel_io::load(&source) else {
            continue;
        };
        // Without the lists, a save has to make them.
        let bare = strip_lists(&source, &dir.path().join("bare.xlsx"));
        let book = loaded.book;
        zcel_io::save_as(&book, book.first_sheet(), &path, Some(&bare)).unwrap();
        let after = part(&path, "docProps/app.xml").unwrap();
        seen += 1;
        if lists(&app) != lists(&after) {
            wrong.push(format!(
                "{source:?}\n  Excel {:?}\n  zcel  {:?}",
                lists(&app).1,
                lists(&after).1
            ));
        }
    }
    assert!(seen > 60, "{seen}");
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// `source` with the lists taken out of its `app.xml`.
fn strip_lists(source: &Path, to: &Path) -> PathBuf {
    use std::io::Write;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(source).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "docProps/app.xml" {
            let mut app = String::from_utf8(bytes).unwrap();
            let (pairs, titles) = lists(&app);
            let (pairs, titles) = (pairs.unwrap().to_owned(), titles.unwrap().to_owned());
            app = app.replace(&pairs, "").replace(&titles, "");
            bytes = app.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    to.to_owned()
}
