//! What tests of saving in other formats share: the workbooks, and what
//! differs between one and what it is after it was saved.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::Source;
use zcel_core::{Axis, Book, CellRef, DrawingKind, SheetId, SheetVisibility};

/// What of a workbook is alike to a format: each makes the same of what
/// the format does not tell apart.
pub struct Alike {
    /// A cell's input.
    pub input: fn(&str) -> String,
    /// How something looks, as Rust writes it.
    pub look: fn(&str) -> String,
    /// A number format.
    pub code: fn(&str) -> String,
}

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// `text` without the numbers fonts have only while the program runs; their
/// names are compared apart.
pub fn without_font_numbers(text: &str) -> String {
    let mut out = text.to_owned();
    let mut rest = 0;
    while let Some(at) = out[rest..].find("family: ").map(|at| at + rest) {
        let end = at + out[at..].find(',').unwrap();
        out.replace_range(at..end, "font");
        rest = at;
    }
    out
}

/// Every workbook of the corpus and the twins.
pub fn workbooks() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["corpus", "twins"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(fixture(dir)).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "xlsx" || e == "xlsm")
                && p.file_name() != Some("rules.xlsx".as_ref())
        })
        .collect();
    out.sort();
    out
}

/// The name of a workbook with its folder's, for two of one name.
pub fn name_of(path: &Path) -> String {
    let folder = path.parent().unwrap().file_name().unwrap();
    let name = path.file_name().unwrap();
    format!("{}-{}", folder.to_str().unwrap(), name.to_str().unwrap())
}

pub fn saved(book: &Book, dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    zcel_io::save(book, book.first_sheet(), &path).unwrap();
    path
}

/// Saves every workbook as `kind` files into `dir` and reads them again:
/// what differs, by kind of difference and workbook, and each in words.
pub fn all_differences(
    dir: &Path,
    kind: &str,
    alike: &Alike,
) -> (BTreeMap<(String, String), usize>, Vec<String>) {
    let mut all = Vec::new();
    for path in workbooks() {
        let name = name_of(&path);
        // What saving as .xlsx changes is not this format's.
        let book = zcel_io::load(&path).unwrap().book;
        let book = zcel_io::load(&saved(&book, dir, &name)).unwrap().book;
        let again = zcel_io::load(&saved(&book, dir, &format!("{name}.{kind}")))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .book;
        let names = |b: &Book| -> Vec<String> {
            b.sheet_ids()
                .iter()
                .map(|s| b.sheet_name(*s).to_owned())
                .collect()
        };
        assert_eq!(names(&book), names(&again), "{name}");
        for (s, t) in book.sheet_ids().into_iter().zip(again.sheet_ids()) {
            all.extend(differences(&name, &book, s, &again, t, alike));
        }
    }
    // How many there are of each kind in each workbook.
    let mut found: BTreeMap<(String, String), usize> = BTreeMap::new();
    for line in &all {
        *found.entry(kind_of(line)).or_default() += 1;
    }
    (found, all)
}

/// The same of a list of kinds, each with workbooks and numbers.
pub fn listed(losses: &[(&str, &[(&str, usize)])]) -> BTreeMap<(String, String), usize> {
    losses
        .iter()
        .flat_map(|(kind, books)| {
            books
                .iter()
                .map(|(book, n)| ((kind.to_string(), book.to_string()), *n))
        })
        .collect()
}

/// What another program reads of the files `ZCEL_SAVE_OUT` got, which it
/// saved as .xlsx again into `ZCEL_SAVE_BACK`: to look at, not to pass.
pub fn print_what_came_back(kind: &str, alike: &Alike) {
    let from = PathBuf::from(std::env::var_os("ZCEL_SAVE_OUT").unwrap());
    let back = PathBuf::from(std::env::var_os("ZCEL_SAVE_BACK").unwrap());
    for path in workbooks() {
        let name = name_of(&path);
        let book = zcel_io::load(&from.join(&name)).unwrap().book;
        let Ok(again) = zcel_io::load(&back.join(format!("{name}.{kind}.xlsx"))) else {
            println!("{name} did not come back");
            continue;
        };
        let again = again.book;
        for (s, t) in book.sheet_ids().into_iter().zip(again.sheet_ids()) {
            for line in differences(&name, &book, s, &again, t, alike) {
                println!("{line}");
            }
        }
    }
}

/// Where the files go: with `ZCEL_SAVE_OUT` a folder to look at them in,
/// with other programs too.
pub fn folder(temporary: &tempfile::TempDir) -> PathBuf {
    std::env::var_os("ZCEL_SAVE_OUT").map_or_else(|| temporary.path().to_owned(), PathBuf::from)
}

/// What differs between a sheet and what it is after it was saved.
pub fn differences(
    name: &str,
    book: &Book,
    s: SheetId,
    again: &Book,
    t: SheetId,
    alike: &Alike,
) -> Vec<String> {
    let mut out = Vec::new();
    let Some(used) = book.used_range(s) else {
        return out;
    };
    for (cell, input) in book.inputs_in(s, used) {
        let at = format!("{name} {}!{cell}", book.sheet_name(s));
        let found = again.input(t, cell);
        if found.as_deref().map(alike.input) != Some((alike.input)(&input)) {
            out.push(format!("{at} input: {input:?} is {found:?}"));
        }
        let (value, found) = (book.get(s, cell), again.get(t, cell));
        if value != found {
            out.push(format!("{at} value: {value:?} is {found:?}"));
        }
        let (value, found) = (book.display(s, cell), again.display(t, cell));
        if value != found {
            out.push(format!("{at} shows: {value:?} is {found:?}"));
        }
    }
    out.extend(looks(name, book, s, again, t, alike));
    out
}

/// What differs between a sheet and what it is after it was saved, beside
/// what is in its cells.
pub fn looks(
    name: &str,
    book: &Book,
    s: SheetId,
    again: &Book,
    t: SheetId,
    like: &Alike,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut check = |what: String, a: String, b: String| {
        let (a, b) = ((like.look)(&a), (like.look)(&b));
        if a != b {
            let at = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
            let part = |s: &str| -> String {
                let s =
                    String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(60).min(s.len())..])
                        .into_owned();
                s.chars().take(200).collect()
            };
            let (a, b) = (part(&a), part(&b));
            out.push(format!(
                "{name} {} more: {what}: {a}  IS  {b}",
                book.sheet_name(s)
            ));
        }
    };
    let used = book
        .used_range(s)
        .map_or((0, 0), |r| (r.end.row, r.end.col));
    let rows = used.0.min(300) + 3;
    let cols = used.1.min(60) + 3;
    for row in 0..rows {
        for col in 0..cols {
            let at = CellRef::new(row, col);
            check(
                format!("style {at}"),
                format!("{:?}", book.style_at(s, at)),
                format!("{:?}", again.style_at(t, at)),
            );
            let font = |b: &Book, s| {
                let family = b.style_at(s, at).font_family;
                family.unwrap_or(b.default_font().family).name().to_owned()
            };
            check(format!("font {at}"), font(book, s), font(again, t));
            let code = |b: &Book, s| b.format_at(s, at).map(|f| (like.code)(f.code()));
            check(
                format!("format {at}"),
                format!("{:?}", code(book, s)),
                format!("{:?}", code(again, t)),
            );
            let runs = |b: &Book, s| format!("{:?}", b.rich_text(s, at).map(|r| r.runs.clone()));
            check(format!("runs {at}"), runs(book, s), runs(again, t));
            let link =
                |b: &Book, s| format!("{:?}", b.hyperlink_at(s, at).map(|l| l.target.clone()));
            check(format!("link {at}"), link(book, s), link(again, t));
            let validation = |b: &Book, s| {
                format!(
                    "{:?}",
                    b.validation_at(s, at).map(|v| v.validation().clone())
                )
            };
            check(
                format!("validation {at}"),
                validation(book, s),
                validation(again, t),
            );
            let look = |b: &Book, s| format!("{:?}", b.conditional_at(s, at));
            check(format!("condition {at}"), look(book, s), look(again, t));
            let note = |b: &Book, s| {
                format!(
                    "{:?}",
                    b.note_at(s, at).map(|n| (n.author.clone(), n.text.clone()))
                )
            };
            check(format!("note {at}"), note(book, s), note(again, t));
        }
        let height = |b: &Book, s| {
            let points = b
                .row_height(s, row)
                .map_or(b.default_row_height(s), |h| h.points);
            format!("{points:.0} {}", b.is_row_hidden(s, row))
        };
        check(
            format!("row {}", row + 1),
            height(book, s),
            height(again, t),
        );
    }
    for col in 0..cols {
        let width = |b: &Book, s| {
            // As wide as it is, whoever says so: .ods has no default.
            let width = b.col_width(s, col).or(b.default_col_width(s).width);
            let width = width.unwrap_or(zcel_core::print::DEFAULT_COL_CHARS);
            format!("{width:.0} {}", b.is_col_hidden(s, col))
        };
        check(
            format!("column {}", col + 1),
            width(book, s),
            width(again, t),
        );
    }
    // The cells, or the text; not the values the file has beside cells,
    // which a book read from .ods takes from the cells.
    fn said(source: &Option<Source>) -> String {
        source.as_ref().map_or_else(String::new, |s| {
            s.formula
                .clone()
                .unwrap_or_else(|| format!("{:?}", s.cached))
        })
    }
    // Of a chart what is in it, of the rest that it is there.
    let drawings = |b: &Book, s| -> String {
        let shown = b.drawings(s).map(|d| match &d.kind {
            DrawingKind::Chart(chart) => {
                let series: Vec<_> = chart
                    .plots
                    .iter()
                    .flat_map(|p| p.series.iter().map(move |s| (&p.kind, s)))
                    .map(|(kind, s)| (kind, said(&s.name), said(&s.values), said(&s.categories)))
                    .collect();
                format!("{} {:?} {:?} {series:?}", d.name, chart.title, chart.legend)
            }
            kind => {
                let kind = format!("{kind:?}");
                format!("{} {}", d.name, kind.split('(').next().unwrap())
            }
        });
        shown.collect::<Vec<_>>().join("\n")
    };
    check("drawings".into(), drawings(book, s), drawings(again, t));
    for (what, a, b) in [
        (
            "merges",
            format!("{:?}", book.merges(s)),
            format!("{:?}", again.merges(t)),
        ),
        (
            "tab",
            format!("{:?}", book.tab_color(s)),
            format!("{:?}", again.tab_color(t)),
        ),
        (
            "page",
            format!("{:?}", book.page_setup(s)),
            format!("{:?}", again.page_setup(t)),
        ),
        (
            "protection",
            format!("{:?}", book.active_protection(s)),
            format!("{:?}", again.active_protection(t)),
        ),
        (
            "shown",
            format!("{}", book.sheet_visibility(s) == SheetVisibility::Visible),
            format!("{}", again.sheet_visibility(t) == SheetVisibility::Visible),
        ),
        (
            "row groups",
            format!("{:?}", book.outline_groups(s, Axis::Rows)),
            format!("{:?}", again.outline_groups(t, Axis::Rows)),
        ),
        (
            "column groups",
            format!("{:?}", book.outline_groups(s, Axis::Cols)),
            format!("{:?}", again.outline_groups(t, Axis::Cols)),
        ),
        (
            "split",
            format!("{:?}", book.sheet_split(s)),
            format!("{:?}", again.sheet_split(t)),
        ),
        (
            "filter",
            format!("{:?}", book.auto_filter(s)),
            format!("{:?}", again.auto_filter(t)),
        ),
    ] {
        check(what.to_owned(), a, b);
    }
    out
}

/// The kind of a difference and the workbook it is in.
pub fn kind_of(line: &str) -> (String, String) {
    let book = line.split(' ').next().unwrap();
    let kind = match line.split_once(" more: ") {
        Some((_, what)) => what.split([' ', ':']).next().unwrap(),
        None => ["input", "value", "shows"]
            .into_iter()
            .find(|kind| line.contains(&format!(" {kind}: ")))
            .unwrap(),
    };
    (kind.to_owned(), book.to_owned())
}

/// Reads one part of a saved file.
pub fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// A part of a workbook that is a ZIP archive, as its bytes.
#[allow(dead_code)]
pub fn bytes(path: &Path, name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}
