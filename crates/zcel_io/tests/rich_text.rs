//! Text in formatting runs is read with its runs and written back with
//! them: a load and save keeps every run as Excel wrote it.

use std::io::Read;
use std::path::Path;

use zcel_core::{Book, CellRef, Color, RichText, RunFont, TextRun, VertAlign};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn corpus() -> std::path::PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus/rich-text.xlsx"
    ))
    .to_path_buf()
}

/// The `<si>` items of a shared strings part.
fn items(xml: &str) -> Vec<String> {
    xml.split("<si>")
        .skip(1)
        .map(|s| format!("<si>{}", &s[..s.find("</si>").unwrap() + 5]))
        .collect()
}

#[test]
fn excels_runs_survive_a_load_and_save_unchanged() {
    let source = corpus();
    let loaded = zcel_io::load(&source).unwrap();
    assert!(
        loaded.report.warnings().is_empty(),
        "{:?}",
        loaded.report.warnings()
    );
    let book = loaded.book;
    let s = book.first_sheet();
    let rich = book.rich_text(s, at("A2")).unwrap();
    assert_eq!(rich.text(), "Bold then red italic");
    let red = rich.runs[2].font.as_ref().unwrap();
    assert!(red.italic && !red.bold);
    assert_eq!(red.color.map(|c| c.to_rgb()), Some(0xFF0000));
    assert!(book.rich_text(s, at("A3")).unwrap().runs[0].font.is_none());
    assert!(book.rich_text(s, at("A4")).is_none());

    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("rich.xlsx");
    zcel_io::save_as(&book, s, &saved, Some(&source)).unwrap();
    let before = items(&part(&source, "xl/sharedStrings.xml"));
    let after = items(&part(&saved, "xl/sharedStrings.xml"));
    for item in before.iter().filter(|i| i.contains("<r>")) {
        assert!(after.contains(item), "{item} in {after:?}");
    }
    let again = zcel_io::load(&saved).unwrap().book;
    for cell in ["A1", "A2", "A3", "A4"] {
        assert_eq!(
            again.rich_text(s, at(cell)),
            book.rich_text(s, at(cell)),
            "{cell}"
        );
    }
}

#[test]
fn rich_text_made_in_a_book_is_written_from_scratch() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let rich = RichText {
        runs: vec![
            TextRun {
                text: "H".into(),
                font: None,
            },
            TextRun {
                text: "2".into(),
                font: Some(RunFont {
                    vert_align: VertAlign::Subscript,
                    color: Some(Color::rgb(0x0070C0)),
                    ..RunFont::default()
                }),
            },
            TextRun {
                text: "O".into(),
                font: None,
            },
        ],
        phonetic: String::new(),
    };
    book.load_rich(s, at("B2"), &rich);
    book.set_input(s, at("B3"), "plain").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let strings = part(&path, "xl/sharedStrings.xml");
    assert!(
        strings.contains(r#"<vertAlign val="subscript"/>"#),
        "{strings}"
    );
    assert!(!strings.contains('\u{F8FF}'), "no placeholder is left");
    let loaded = zcel_io::load(&path).unwrap().book;
    assert_eq!(loaded.rich_text(s, at("B2")), Some(&rich));
    assert_eq!(loaded.display(s, at("B3")).as_deref(), Some("plain"));
}

/// Rich text with a run in the theme's body font and a theme colour, one
/// in its heading font and one in a font of its own.
fn themed_runs() -> RichText {
    use zcel_core::{FontFamily, ThemeFont};
    let run = |text: &str, family, color| TextRun {
        text: text.into(),
        font: Some(RunFont {
            family: Some(family),
            color,
            ..RunFont::default()
        }),
    };
    RichText {
        runs: vec![
            run(
                "body ",
                FontFamily::themed(ThemeFont::Minor, "Calibri"),
                Some(Color::themed(4, 0., 0x4472C4)),
            ),
            run(
                "heading ",
                FontFamily::themed(ThemeFont::Major, "Calibri Light"),
                None,
            ),
            run("own", FontFamily::named("Calibri"), None),
        ],
        phonetic: String::new(),
    }
}

#[test]
fn runs_in_the_themes_fonts_say_so_in_a_new_file_and_follow_a_theme() {
    use zcel_core::ThemeFont;
    let mut book = Book::new();
    let s = book.first_sheet();
    book.load_rich(s, at("A1"), &themed_runs());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("themed-runs.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let strings = part(&path, "xl/sharedStrings.xml");
    for run in [
        r#"<color theme="4"/><rFont val="Calibri"/><scheme val="minor"/></rPr>"#,
        r#"<rFont val="Calibri Light"/><scheme val="major"/></rPr>"#,
        r#"<rFont val="Calibri"/></rPr>"#,
    ] {
        assert!(strings.contains(run), "{run} in {strings}");
    }
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(again.rich_text(s, at("A1")), book.rich_text(s, at("A1")));

    // Another theme moves the runs that name it, in the book as read.
    let mut again = again;
    let facet = zcel_core::theme::THEMES.iter().find(|t| t.label == "Facet");
    again.apply_theme(facet.unwrap().into());
    zcel_io::save_as(&again, s, &path, Some(&path)).unwrap();
    let strings = part(&path, "xl/sharedStrings.xml");
    for run in [
        r#"<color theme="4"/><rFont val="Trebuchet MS"/><scheme val="minor"/></rPr>"#,
        r#"<rFont val="Trebuchet MS"/><scheme val="major"/></rPr>"#,
        r#"<rFont val="Calibri"/></rPr>"#,
    ] {
        assert!(strings.contains(run), "{run} in {strings}");
    }
    let last = zcel_io::load(&path).unwrap().book;
    let rich = last.rich_text(s, at("A1")).unwrap();
    assert_eq!(rich, again.rich_text(s, at("A1")).unwrap());
    let family = |i: usize| rich.runs[i].font.as_ref().unwrap().family.unwrap();
    assert_eq!(family(0).theme(), Some(ThemeFont::Minor));
    assert_eq!(family(1).theme(), Some(ThemeFont::Major));
    assert_eq!(family(2).theme(), None);
    assert_eq!(last.theme().name, "Facet");
}
