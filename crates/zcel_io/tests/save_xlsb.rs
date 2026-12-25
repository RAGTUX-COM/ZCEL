//! Workbooks saved as .xlsb and read again are the same workbooks.

mod saved;

use saved::{Alike, fixture, part};
use zcel_core::{Book, CellRef};

/// The format says all that .xlsx does.
const ALIKE: Alike = Alike {
    input: str::to_owned,
    look: saved::without_font_numbers,
    code: str::to_owned,
};

#[test]
#[ignore = "reads what Excel made of the files"]
fn what_excel_reads() {
    saved::print_what_came_back("xlsb", &ALIKE);
}

#[test]
fn values_and_formulas_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (found, all) = saved::all_differences(&saved::folder(&dir), "xlsb", &ALIKE);
    assert_eq!(found, saved::listed(LOSSES), "\n{}", all.join("\n"));
}

/// What is not the same, by kind and workbook.
const LOSSES: &[(&str, &[(&str, usize)])] = &[];

/// What is left out is said before it is written, whether the .xlsx it is
/// written from had it or the .xlsb it goes over.
#[test]
fn what_is_left_out_is_said_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsb");
    let left_out = |from: Option<&std::path::Path>, book: &Book| {
        let options = zcel_io::SaveOptions::default();
        let sheet = book.first_sheet();
        let made = zcel_io::prepare_with(book, sheet, &path, from, options).unwrap();
        made.left_out().to_vec()
    };
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=1+1").unwrap();
    assert_eq!(left_out(None, &book), Vec::<&str>::new());
    assert!(!path.exists());

    let from = fixture("excel-oracle/slicers-table.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let all = left_out(Some(&from), &book);
    assert!(all.iter().any(|what| what.contains("slicers")), "{all:?}");
    let from = fixture("excel-oracle/pivot-tabular.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let all = left_out(Some(&from), &book);
    assert!(
        all.iter().any(|what| what.contains("PivotTable")),
        "{all:?}"
    );
}

/// A workbook opened from an .xlsb goes back into it: the second file says
/// what the first did, and nobody is told that it can only be read.
#[test]
fn a_file_is_saved_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&fixture("twins/objects.xlsx")).unwrap().book;
    let path = dir.path().join("a.xlsb");
    let from = fixture("twins/objects.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let mut loaded = zcel_io::load(&path).unwrap();
    let summary = loaded.report.summary().unwrap_or_default();
    assert!(!summary.contains("read only"), "{summary}");
    let sheet = loaded.book.first_sheet();
    let far = CellRef::new(500, 20);
    loaded.book.set_input(sheet, far, "=SUM(1,2)").unwrap();
    zcel_io::save(&loaded.book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let sheet = again.first_sheet();
    assert_eq!(again.input(sheet, far).as_deref(), Some("=SUM(1,2)"));
    assert_eq!(
        again.drawings(sheet).count(),
        book.drawings(book.first_sheet()).count()
    );
}

/// The macros go into the file as they are.
#[test]
fn macros_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("corpus/macros.xlsm");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let macros = |path: &std::path::Path| {
        let file = std::fs::File::open(path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut out = Vec::new();
        let mut entry = zip.by_name("xl/vbaProject.bin").unwrap();
        std::io::Read::read_to_end(&mut entry, &mut out).unwrap();
        out
    };
    assert!(!macros(&from).is_empty());
    assert_eq!(macros(&path), macros(&from));
}

/// A password to open encrypts the file as it does an .xlsx.
#[test]
fn a_password_opens_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.xlsb");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=1+1").unwrap();
    let password = zcel_io::Password::new("secret".to_owned());
    let options = zcel_io::SaveOptions {
        password: password.clone(),
        ..zcel_io::SaveOptions::default()
    };
    zcel_io::save_with(&book, sheet, &path, None, options).unwrap();
    assert!(zcel_io::load(&path).is_err());
    let again = zcel_io::load_with_password(&path, password.as_ref())
        .unwrap()
        .book;
    let input = again.input(again.first_sheet(), CellRef::new(0, 0));
    assert_eq!(input.as_deref(), Some("=1+1"));
}

/// The names other workbooks define are written with the cells they are
/// of, without which Excel refuses the file.
#[test]
fn names_of_other_books_keep_their_cells() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("links/links-src.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let back = dir.path().join("a.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &back, Some(&path)).unwrap();
    let link = part(&back, "xl/externalLinks/externalLink1.xml");
    let pair = link.split(r#"name="Pair""#).nth(1).unwrap();
    let pair = pair.split('>').next().unwrap();
    assert!(pair.contains("!$A$1:$A$2"), "{link}");
}

/// Cells shown as checkboxes stay ones.
#[test]
fn checkboxes_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/cell-formats.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let boxes = |book: &Book| {
        let sheets = book.sheet_ids();
        let mut count = 0;
        for sheet in sheets {
            for row in 0..20 {
                for col in 0..8 {
                    let style = format!("{:?}", book.style_at(sheet, CellRef::new(row, col)));
                    count += usize::from(style.contains("checkbox: true"));
                }
            }
        }
        count
    };
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    assert!(boxes(&book) > 0);
    assert_eq!(boxes(&again), boxes(&book));
}

/// The records of a part: each a kind and how much follows, in seven bits
/// a byte.
fn records(part: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < part.len() {
        let mut kind = u16::from(part[at]);
        at += 1;
        if kind > 127 {
            kind = kind & 127 | u16::from(part[at]) << 7;
            at += 1;
        }
        let mut size = 0;
        for shift in [0, 7, 14, 21] {
            size |= usize::from(part[at] & 127) << shift;
            at += 1;
            if part[at - 1] < 128 {
                break;
            }
        }
        out.push((kind, &part[at..at + size]));
        at += size;
    }
    out
}

/// Excel closes itself over an array one of whose cells is not in the file:
/// those an .xlsx leaves out, which are empty text, are written too.
#[test]
fn every_cell_of_an_array_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("corpus/functions2.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut arrays = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        if !name.starts_with("xl/worksheets/sheet") || !name.ends_with(".bin") {
            continue;
        }
        let mut part = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut part).unwrap();
        let number = |data: &[u8], at: usize| {
            u32::from_le_bytes(data[at * 4..at * 4 + 4].try_into().unwrap())
        };
        let mut cells = std::collections::HashSet::new();
        let mut ranges = Vec::new();
        let mut row = 0;
        for (kind, data) in records(&part) {
            match kind {
                0 => row = number(data, 0),
                1..=11 => assert!(cells.insert((row, number(data, 0)))),
                426 => ranges.push([0, 1, 2, 3].map(|i| number(data, i))),
                _ => {}
            }
        }
        arrays += ranges.len();
        for [r1, r2, c1, c2] in ranges {
            for row in r1..=r2 {
                for col in c1..=c2 {
                    assert!(cells.contains(&(row, col)), "{row} {col}");
                }
            }
        }
    }
    assert!(arrays > 10, "{arrays}");
}
