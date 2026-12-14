//! Named cell styles, against the book Excel writes with every built-in
//! one in use (`tools/oracle/windows/make-cell-styles.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Book, CellRange, CellRef, CellStyle, Color, FontSize, HAlign, NamedStyle, NumberFormat,
    SheetId, StylePart,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn loaded(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn styles_xml(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name("xl/styles.xml").unwrap();
    part.read_to_string(&mut xml).unwrap();
    xml
}

/// The tags `name` inside the element `list`.
fn tags(xml: &str, list: &str, name: &str) -> Vec<String> {
    let start = xml.find(&format!("<{list} ")).expect(list);
    let end = xml.find(&format!("</{list}>")).expect(list);
    xml[start..end]
        .split(&format!("<{name} "))
        .skip(1)
        .map(|t| t[..t.find('>').unwrap()].to_owned())
        .collect()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    Some(tag[start..].split('"').next()?.to_owned())
}

fn give(book: &mut Book, sheet: SheetId, at: CellRef, style: &NamedStyle) {
    let range = CellRange::single(at);
    book.add_named_style(style);
    book.set_style(sheet, range, style.patch());
    if style.parts.has(StylePart::Number) {
        book.set_format(sheet, range, style.format.clone());
    }
}

/// What a stylesheet's record of a style says, but for where its font,
/// fill and border are.
fn record(xml: &str, name: &str) -> Vec<Option<String>> {
    let styles = tags(xml, "cellStyles", "cellStyle");
    let named = |t: &&String| attr(t, "name").as_deref() == Some(name);
    let style = styles.iter().find(named).expect(name);
    let id: usize = attr(style, "xfId").unwrap().parse().unwrap();
    let xf = &tags(xml, "cellStyleXfs", "xf")[id];
    let keys = [
        "numFmtId",
        "applyNumberFormat",
        "applyAlignment",
        "applyFont",
        "applyBorder",
        "applyFill",
        "applyProtection",
    ];
    let mut out = vec![attr(style, "builtinId"), attr(style, "customBuiltin")];
    out.extend(keys.map(|key| attr(xf, key)));
    out
}

#[test]
fn the_built_in_styles_are_excels() {
    let book = loaded(&fixture("cell-styles.xlsx"));
    let builtin = book.named_styles().iter().filter(|s| s.builtin.is_some());
    let mut count = 0;
    for style in builtin {
        let ours = book.builtin_style(style.builtin.unwrap()).unwrap();
        let code = |s: &NamedStyle| s.format.code().to_owned();
        assert_eq!((ours.name, code(&ours)), (style.name, code(style)));
        assert_eq!(ours.parts, style.parts, "{}", style.name.name());
        for part in StylePart::ALL.iter().filter(|p| ours.parts.has(**p)) {
            let same = ours.look.same_part(&style.look, *part);
            assert!(same, "{} {part:?}: {style:?}", style.name.name());
        }
        count += 1;
    }
    assert_eq!(count, 46);
}

#[test]
fn a_built_in_style_is_written_as_excel_writes_it() {
    let excel = styles_xml(&fixture("cell-styles.xlsx"));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let all = book.all_named_styles();
    for (row, style) in all.iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        book.set_input(sheet, at, "1").unwrap();
        give(&mut book, sheet, at, style);
    }
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("styled.xlsx");
    zcel_io::save(&book, sheet, &out).unwrap();
    let ours = styles_xml(&out);
    let cells = tags(&ours, "cellXfs", "xf");
    for style in &all {
        let name = style.name.name();
        assert_eq!(record(&ours, name), record(&excel, name), "{name}");
    }
    // Every cell is in a style, with nothing said to be its own.
    let own = cells.iter().filter(|xf| xf.contains("apply")).count();
    assert_eq!(own, 0, "{cells:?}");
    let again = loaded(&out);
    let t = again.first_sheet();
    for row in 0..all.len() as u32 {
        let at = CellRef::new(row, 0);
        assert_eq!(again.style_at(t, at), book.style_at(sheet, at));
    }
}

#[test]
fn changed_new_and_deleted_styles_are_saved_into_their_file() {
    let source = fixture("cell-styles.xlsx");
    let mut book = loaded(&source);
    let front = book.first_sheet();
    let applied = book.sheet_by_name("Applied").unwrap();
    // Untouched, the styles are the file's to the letter.
    let dir = tempfile::tempdir().unwrap();
    let same = dir.path().join("same.xlsx");
    zcel_io::save_as(&book, front, &same, Some(&source)).unwrap();
    let names = |path: &Path| tags(&styles_xml(path), "cellStyles", "cellStyle");
    assert_eq!(names(&same), names(&source));

    let mine = book.named_style("Mine").unwrap();
    let mut new = mine.clone();
    new.look.font_size = Some(FontSize::from_points(20.));
    new.look.h_align = HAlign::Center;
    new.look.wrap = true;
    book.change_named_style(Some(&mine), new.clone());
    let good = book.named_style("Good").unwrap();
    book.delete_named_style(&good);
    let look = CellStyle {
        fill: Some(Color::rgb(0x123456)),
        unlocked: true,
        ..CellStyle::default()
    };
    let other = NamedStyle::new("A & B", look, NumberFormat::new("0.0 \"kg\""));
    book.change_named_style(None, other.clone());
    let d1 = CellRef::new(0, 3);
    give(&mut book, applied, d1, &other);
    // A built-in one changed says so.
    let bad = book.named_style("Bad").unwrap();
    let mut worse = bad.clone();
    worse.look.bold = true;
    book.change_named_style(Some(&bad), worse);
    let out = dir.path().join("changed.xlsx");
    zcel_io::save_as(&book, front, &out, Some(&source)).unwrap();
    let again = loaded(&out);
    assert!(!again.named_styles().contains(&good));
    for name in ["Mine", "A & B", "Bad", "Heading 1", "Number only"] {
        assert_eq!(again.named_style(name), book.named_style(name), "{name}");
    }
    let xml = styles_xml(&out);
    assert_eq!(record(&xml, "Bad")[1].as_deref(), Some("1"));
    assert_eq!(record(&xml, "Neutral")[1], None);
    for sheet in [front, applied] {
        let name = book.sheet_name(sheet).to_owned();
        let there = again.sheet_by_name(&name).unwrap();
        for at in book.styled_cells(sheet) {
            let is = again.style_at(there, at);
            assert_eq!(is, book.style_at(sheet, at), "{name} {at:?}");
        }
    }
}

/// Files for Excel to open (`tools/oracle/windows/open-check.ps1`), with
/// `ZCEL_ORACLE_DIR` set and `--ignored`.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, style) in book.all_named_styles().iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        book.set_input(sheet, at, style.name.name()).unwrap();
        give(&mut book, sheet, at, style);
    }
    zcel_io::save(&book, sheet, &out.join("cell-styles-scratch.xlsx")).unwrap();
    let source = fixture("cell-styles.xlsx");
    let mut book = loaded(&source);
    let mine = book.named_style("Mine").unwrap();
    let mut new = mine.clone();
    new.look.font_size = Some(FontSize::from_points(20.));
    book.change_named_style(Some(&mine), new);
    let good = book.named_style("Good").unwrap();
    book.delete_named_style(&good);
    let front = book.first_sheet();
    let path = out.join("cell-styles-changed.xlsx");
    zcel_io::save_as(&book, front, &path, Some(&source)).unwrap();
}
