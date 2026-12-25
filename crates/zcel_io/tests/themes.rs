//! Themes in files: the theme part zcel writes for a workbook given a
//! theme, against the one Excel writes, and theme, colour and font files
//! read back. `theme-src.xlsx` and `theme-facet.xlsx` are Excel's, from
//! `tools/oracle/windows/make-themes.ps1`.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::theme::{FONT_SETS, THEMES};
use zcel_core::{Book, Theme};
use zcel_io::themes;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn theme_part(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("xl/theme/theme1.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text.replace("\r\n", "\n")
}

fn preset(label: &str) -> Theme {
    themes::preset(THEMES.iter().position(|t| t.label == label).unwrap()).unwrap()
}

/// `book` saved over a copy of `source`, and as a new file.
fn saved(book: &Book, source: &Path, dir: &Path) -> [PathBuf; 2] {
    let into = dir.join("into.xlsx");
    std::fs::copy(source, &into).unwrap();
    zcel_io::save(book, book.first_sheet(), &into).unwrap();
    let fresh = dir.join("fresh.xlsx");
    zcel_io::save_as(book, book.first_sheet(), &fresh, None).unwrap();
    [into, fresh]
}

/// The theme part of a workbook given Facet is the one Excel writes for
/// the same: its effects, the fonts of other scripts, what a new shape
/// looks like and the family it is of included.
#[test]
fn a_theme_applied_writes_the_whole_part_excel_writes() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("theme-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    book.apply_theme(preset("Facet"));
    let excels = theme_part(&fixture("theme-facet.xlsx"));
    for path in saved(&book, &source, dir.path()) {
        assert_eq!(theme_part(&path), excels, "{}", path.display());
    }
}

/// Effects chosen change the format scheme of the part alone, and are
/// read back as the set they are.
#[test]
fn each_set_of_effects_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("theme-src.xlsx");
    let was = theme_part(&source);
    let (head, rest) = was.split_once("<a:fmtScheme").unwrap();
    let (_, tail) = rest.split_once("</a:fmtScheme>").unwrap();
    for (label, effects) in themes::EFFECT_LABELS.iter().zip(themes::effect_sets()) {
        let mut book = zcel_io::load(&source).unwrap().book;
        let mut theme = book.theme().clone();
        theme.effects = effects.clone();
        book.apply_theme(theme);
        let [into, fresh] = saved(&book, &source, dir.path());
        let part = theme_part(&into);
        assert!(part.starts_with(head) && part.ends_with(tail), "{label}");
        for path in [into, fresh] {
            let back = zcel_io::load(&path).unwrap().book;
            assert!(back.theme().effects.is_same(effects), "{label}");
            assert_eq!(back.shape_theme(), book.shape_theme(), "{label}");
        }
    }
}

/// A theme saved and applied to another workbook is the theme it was.
#[test]
fn a_theme_goes_by_file_from_one_workbook_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Mine.thmx");
    let mut theme = preset("Ion");
    theme.name = "Mine".into();
    themes::write_theme(&theme, &file).unwrap();
    let read = themes::read_theme(&file).unwrap();
    assert!(read.is_same(&theme));
    let mut book = Book::new();
    book.apply_theme(read);
    let path = dir.path().join("book.xlsx");
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    // A workbook is a file with a theme too.
    assert!(themes::read_theme(&path).unwrap().is_same(&theme));
}

/// Files for `tools/oracle/windows/make-theme-effects.ps1 -Check`, which
/// has Excel open each:
/// `ZCEL_ORACLE_DIR=... cargo test -p zcel_io --test themes -- --ignored`.
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let write = |theme: Theme, name: &str| {
        let mut book = zcel_io::load(&fixture("theme-src.xlsx")).unwrap().book;
        book.apply_theme(theme);
        let path = out.join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();
    };
    for (i, preset) in THEMES.iter().enumerate() {
        write(
            themes::preset(i).unwrap(),
            &format!("theme-{}", preset.label),
        );
    }
    let ion = preset("Ion");
    for (label, effects) in themes::EFFECT_LABELS.iter().zip(themes::effect_sets()) {
        let effects = effects.clone();
        write(
            Theme {
                effects,
                ..ion.clone()
            },
            &format!("effects-{label}"),
        );
    }
    let mut mine = ion;
    mine.name = "By zcel".into();
    mine.colors.name = "Colors by zcel".into();
    mine.colors.colors[4] = 0x112233;
    mine.fonts = themes::own_fonts("Fonts by zcel", "Georgia", "Verdana");
    themes::write_theme(&mine, &out.join("By zcel.thmx")).unwrap();
    themes::write_colors(&mine.colors, &out.join("Colors by zcel.xml")).unwrap();
    themes::write_fonts(&mine.fonts, &out.join("Fonts by zcel.xml")).unwrap();
    assert!(FONT_SETS.iter().all(|s| s.label != mine.fonts.name));
}
