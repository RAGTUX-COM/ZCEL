//! Workbooks saved as .ods and read again are the same workbooks, but for
//! what the format has no place for.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::Source;
use zcel_core::{
    Axis, Book, CellRange, CellRef, DrawingKind, SheetId, SheetVisibility, StylePatch,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Every workbook of the corpus and the twins.
fn workbooks() -> Vec<PathBuf> {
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
fn name_of(path: &Path) -> String {
    let folder = path.parent().unwrap().file_name().unwrap();
    let name = path.file_name().unwrap();
    format!("{}-{}", folder.to_str().unwrap(), name.to_str().unwrap())
}

fn saved(book: &Book, dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    zcel_io::save(book, book.first_sheet(), &path).unwrap();
    path
}

/// A formula without the quotes sheets' names may do without, and with the
/// newer names of functions, which Excel reads their older ones as.
fn plain(input: &str) -> String {
    let mut out = input.to_owned();
    if !out.starts_with('=') {
        return out;
    }
    out = out.replace('\'', "");
    for (old, new) in [
        ("STDEV(", "STDEV.S("),
        ("STDEVP(", "STDEV.P("),
        ("VAR(", "VAR.S("),
        ("VARP(", "VAR.P("),
        ("PERCENTRANK(", "PERCENTRANK.INC("),
        ("PERCENTILE(", "PERCENTILE.INC("),
        ("QUARTILE(", "QUARTILE.INC("),
        ("RANK(", "RANK.EQ("),
        ("MODE(", "MODE.SNGL("),
        ("COVAR(", "COVARIANCE.P("),
        ("ERFC(", "ERFC.PRECISE("),
        ("NORMDIST(", "NORM.DIST("),
        ("NORMINV(", "NORM.INV("),
        ("NORMSINV(", "NORM.S.INV("),
        ("LOGINV(", "LOGNORM.INV("),
        ("TINV(", "T.INV.2T("),
        ("TDIST(", "T.DIST.2T("),
        ("CHIDIST(", "CHISQ.DIST.RT("),
        ("CHIINV(", "CHISQ.INV.RT("),
        ("CHITEST(", "CHISQ.TEST("),
        ("FDIST(", "F.DIST.RT("),
        ("FINV(", "F.INV.RT("),
        ("ZTEST(", "Z.TEST("),
        ("BINOMDIST(", "BINOM.DIST("),
        ("CRITBINOM(", "BINOM.INV("),
        ("CONFIDENCE(", "CONFIDENCE.NORM("),
        ("EXPONDIST(", "EXPON.DIST("),
        ("GAMMADIST(", "GAMMA.DIST("),
        ("GAMMAINV(", "GAMMA.INV("),
        ("GAMMALN(", "GAMMALN.PRECISE("),
        ("BETAINV(", "BETA.INV("),
        ("POISSON(", "POISSON.DIST("),
        ("WEIBULL(", "WEIBULL.DIST("),
    ] {
        out = renamed(&out, old, new);
    }
    out
}

/// `text` with the function `old` called `new`; both end in a bracket.
/// A longer name that ends in the old one is another function.
fn renamed(text: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(old) {
        let (before, after) = rest.split_at(at);
        out += before;
        let inside = before.ends_with(|c: char| c.is_alphanumeric() || c == '.' || c == '_');
        out += if inside { old } else { new };
        rest = &after[old.len()..];
    }
    out + rest
}

/// What differs between a sheet and what it is after it was saved.
fn differences(name: &str, book: &Book, s: SheetId, again: &Book, t: SheetId) -> Vec<String> {
    let mut out = Vec::new();
    let Some(used) = book.used_range(s) else {
        return out;
    };
    for (cell, input) in book.inputs_in(s, used) {
        let at = format!("{name} {}!{cell}", book.sheet_name(s));
        let found = again.input(t, cell);
        if found.as_deref().map(plain) != Some(plain(&input)) {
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
    out.extend(looks(name, book, s, again, t));
    out
}

/// `text` without what the format has no words for: colors of the theme,
/// which are plain ones in it, black that is not said to be a choice,
/// accounting underlines, and how to fit pages that are not to be fitted.
/// Font names, which have their numbers only while the program runs, are
/// compared apart.
fn alike(text: &str) -> String {
    let mut out = text.to_owned();
    let mut rest = 0;
    while let Some(at) = out[rest..].find("theme: Some(").map(|at| at + rest) {
        let end = at + out[at..].find("))").unwrap() + 2;
        out.replace_range(at..end, "theme: None");
        rest = at;
    }
    out = out
        .replace("Some(Color { rgb: 0, theme: None })", "None")
        .replace("SingleAccounting", "Single")
        .replace("DoubleAccounting", "Double");
    let mut rest = 0;
    while let Some(at) = out[rest..].find("family: ").map(|at| at + rest) {
        let end = at + out[at..].find(',').unwrap();
        out.replace_range(at..end, "font");
        rest = at;
    }
    if out.contains("fit_to_page: false")
        && let Some(at) = out.find("fit_width")
    {
        let end = at + out[at..].find("first_page").unwrap();
        out.replace_range(at..end, "");
    }
    out
}

/// A number format without the ways to say that letters stand for
/// themselves.
fn plain_code(code: &str) -> String {
    let mut out = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' | '"' => {}
            // As wide as the next letter: a blank.
            '_' => {
                chars.next();
                out.push(' ');
            }
            c => out.push(c),
        }
    }
    out
}

/// What differs between a sheet and what it is after it was saved, beside
/// what is in its cells.
fn looks(name: &str, book: &Book, s: SheetId, again: &Book, t: SheetId) -> Vec<String> {
    let mut out = Vec::new();
    let mut check = |what: String, a: String, b: String| {
        let (a, b) = (alike(&a), alike(&b));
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
            let code = |b: &Book, s| b.format_at(s, at).map(|f| plain_code(f.code()));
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
            let width = b.col_width(s, col).map(|w| format!("{w:.0}"));
            format!("{width:?} {}", b.is_col_hidden(s, col))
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

/// What Excel reads of the files `ZCEL_ODS_OUT` got, which it saved as
/// .xlsx again into `ZCEL_ODS_BACK`: to look at, not to pass.
#[test]
#[ignore = "reads what Excel made of the files"]
fn what_excel_reads() {
    let from = PathBuf::from(std::env::var_os("ZCEL_ODS_OUT").unwrap());
    let back = PathBuf::from(std::env::var_os("ZCEL_ODS_BACK").unwrap());
    for path in workbooks() {
        let name = name_of(&path);
        let book = zcel_io::load(&from.join(&name)).unwrap().book;
        let again = zcel_io::load(&back.join(format!("{name}.ods.xlsx")))
            .unwrap()
            .book;
        for (s, t) in book.sheet_ids().into_iter().zip(again.sheet_ids()) {
            for line in differences(&name, &book, s, &again, t) {
                println!("{line}");
            }
        }
    }
}

/// Where the files go: with `ZCEL_ODS_OUT` a folder to look at them in,
/// with other programs too.
fn folder(temporary: &tempfile::TempDir) -> PathBuf {
    std::env::var_os("ZCEL_ODS_OUT").map_or_else(|| temporary.path().to_owned(), PathBuf::from)
}

#[test]
fn values_and_formulas_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let dir = folder(&dir);
    let mut all = Vec::new();
    for path in workbooks() {
        let name = name_of(&path);
        // What saving as .xlsx changes is not this format's.
        let book = zcel_io::load(&path).unwrap().book;
        let book = zcel_io::load(&saved(&book, &dir, &name)).unwrap().book;
        let again = zcel_io::load(&saved(&book, &dir, &format!("{name}.ods")))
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
            all.extend(differences(&name, &book, s, &again, t));
        }
    }
    // How many there are of each kind in each workbook.
    let mut found: BTreeMap<(String, String), usize> = BTreeMap::new();
    for line in &all {
        *found.entry(kind_of(line)).or_default() += 1;
    }
    let expected: BTreeMap<(String, String), usize> = LOSSES
        .iter()
        .flat_map(|(kind, books)| {
            books
                .iter()
                .map(|(book, n)| ((kind.to_string(), book.to_string()), *n))
        })
        .collect();
    assert_eq!(found, expected, "\n{}", all.join("\n"));
}

/// The kind of a difference and the workbook it is in.
fn kind_of(line: &str) -> (String, String) {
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

/// What the format has no words for, by kind and workbook. Excel's own
/// .ods files lose the same.
const LOSSES: &[(&str, &[(&str, usize)])] = &[
    // What a protected sheet lets people do: the sorting and formatting.
    ("protection", &[("twins-rules.xls.xlsx", 1)]),
    // A rule stops the ones after it, always.
    (
        "condition",
        &[
            ("corpus-conditional.xlsx", 31),
            ("twins-rules.xls.xlsx", 16),
        ],
    ),
    // A chart of one series has the name of that as its title unasked;
    // here it is written.
    ("drawings", &[("corpus-charts.xlsx", 1)]),
    // Links to other files, LAMBDA called where it is written, and tables' names in formulas, which become cells.
    (
        "input",
        &[
            ("corpus-external.xlsx", 6),
            ("corpus-functions5.xlsx", 2),
            ("corpus-lambda.xlsx", 16),
            ("corpus-structured.xlsx", 29),
            ("corpus-tables.xlsx", 7),
            ("twins-formulas.xlsx", 9),
        ],
    ),
    // Patterns, and two ways to align.
    (
        "style",
        &[("twins-looks.xls.xlsx", 3), ("twins-looks.xlsx", 3)],
    ),
    // Printing in black and white.
    ("page", &[("twins-rules.xls.xlsx", 1)]),
    // Hours past a day, beside a letter.
    (
        "format",
        &[("twins-looks.xls.xlsx", 1), ("twins-looks.xlsx", 1)],
    ),
    // The numbers a top ten filter was worked out to.
    (
        "filter",
        &[("twins-rules.ods.xlsx", 1), ("twins-rules.xls.xlsx", 1)],
    ),
    // A formula that could not spill, which becomes an array that fits.
    (
        "value",
        &[
            ("corpus-external.xlsx", 1),
            ("corpus-functions2.xlsx", 2),
            ("corpus-functions3.xlsx", 3),
            ("corpus-lambda.xlsx", 10),
            ("corpus-references.xlsx", 1),
            ("corpus-structured.xlsx", 1),
            ("corpus-values.xlsx", 1),
        ],
    ),
    // The same.
    (
        "shows",
        &[
            ("corpus-functions2.xlsx", 2),
            ("corpus-functions3.xlsx", 3),
            ("corpus-lambda.xlsx", 7),
            ("corpus-references.xlsx", 1),
            ("corpus-structured.xlsx", 1),
            ("corpus-values.xlsx", 1),
        ],
    ),
];

/// The first bytes of the file say what it is: programs look there.
#[test]
fn the_kind_of_file_is_its_first_entry_and_not_compressed() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(saved(&Book::default(), dir.path(), "new.ods")).unwrap();
    let kind = b"application/vnd.oasis.opendocument.spreadsheet";
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + kind.len()], kind);
}

/// Reads one part of a saved file.
fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// A column formatted down to the last row, and a cell in that row, are
/// runs in the file: it does not hold a million cells.
#[test]
fn whole_columns_and_distant_cells_are_runs() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let column = CellRange::new(CellRef::new(0, 1), CellRef::new(1_048_575, 1));
    let bold = StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    };
    book.set_style(s, column, bold);
    let last = CellRef::new(1_048_575, 16_383);
    book.set_input(s, last, "end").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = saved(&book, dir.path(), "runs.ods");
    let content = part(&path, "content.xml");
    assert!(content.len() < 10_000, "{}", content.len());
    let again = zcel_io::load(&path).unwrap().book;
    let t = again.first_sheet();
    assert_eq!(again.input(t, last).as_deref(), Some("end"));
    assert!(again.style_at(t, CellRef::new(700_000, 1)).bold);
    assert!(!again.style_at(t, CellRef::new(700_000, 2)).bold);
}

/// Excel refuses a password in an OpenDocument spreadsheet, for opening
/// it and for the protection in it.
#[test]
fn passwords_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.ods");
    let book = zcel_io::load(&fixture("twins/rules.xlsx")).unwrap().book;
    let refused = zcel_io::save(&book, book.first_sheet(), &path).unwrap_err();
    assert!(
        matches!(refused, zcel_io::Error::PasswordInOpenDocument),
        "{refused}"
    );
    let options = zcel_io::SaveOptions {
        password: zcel_io::Password::new("secret".to_owned()),
        ..zcel_io::SaveOptions::default()
    };
    let book = Book::new();
    let refused = zcel_io::save_with(&book, book.first_sheet(), &path, None, options).unwrap_err();
    assert!(
        matches!(refused, zcel_io::Error::PasswordInOpenDocument),
        "{refused}"
    );
    assert!(!path.exists());
}

/// What the file will not hold is said before it is written, and the file
/// opens to be saved again without a word about reading only.
#[test]
fn what_is_left_out_is_said_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ods");
    let left_out = |book: &Book| -> Vec<&'static str> {
        let options = zcel_io::SaveOptions::default();
        zcel_io::prepare_with(book, book.first_sheet(), &path, None, options)
            .unwrap()
            .left_out()
            .to_vec()
    };
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, CellRef::new(0, 0), "=1+1").unwrap();
    assert_eq!(left_out(&book), Vec::<&str>::new());
    assert!(!path.exists());
    let book = zcel_io::load(&fixture("corpus/lambda.xlsx")).unwrap().book;
    assert!(
        left_out(&book).contains(&"formulas that spill, which fill the same cells and no more")
    );
    let loaded = zcel_io::load(&saved(&book, dir.path(), "a.ods")).unwrap();
    assert!(
        !loaded
            .report
            .summary()
            .unwrap_or_default()
            .contains("read only")
    );
}
