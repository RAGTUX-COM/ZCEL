//! Workbooks saved as .ods and read again are the same workbooks, but for
//! what the format has no place for.

mod saved;

use saved::{Alike, fixture, part, saved};
use zcel_core::{Book, CellRange, CellRef, Hyperlink, StylePatch};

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
    out = saved::without_font_numbers(&out);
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

const ALIKE: Alike = Alike {
    input: plain,
    look: alike,
    code: plain_code,
};

#[test]
#[ignore = "reads what Excel made of the files"]
fn what_excel_reads() {
    saved::print_what_came_back("ods", &ALIKE);
}

/// A line break inside a formula's text is one in the file too: written
/// as it is, an attribute's reads as a space.
#[test]
fn a_line_break_in_a_formula_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    let formula = "=\"one\ntwo\"&\"\tthree\"";
    book.set_input(s, CellRef::new(0, 0), formula).unwrap();
    let again = zcel_io::load(&saved(&book, dir.path(), "a.ods"))
        .unwrap()
        .book;
    let t = again.first_sheet();
    assert_eq!(again.input(t, CellRef::new(0, 0)).as_deref(), Some(formula));
    assert_eq!(
        again.display(t, CellRef::new(0, 0)).as_deref(),
        book.display(s, CellRef::new(0, 0)).as_deref()
    );
}

#[test]
fn values_and_formulas_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (found, all) = saved::all_differences(&saved::folder(&dir), "ods", &ALIKE);
    assert_eq!(found, saved::listed(LOSSES), "\n{}", all.join("\n"));
}

/// What the format has no words for, by kind and workbook. Excel's own
/// .ods files lose the same.
const LOSSES: &[(&str, &[(&str, usize)])] = &[
    // A column set to the width the sheet's others have anyway.
    ("column", &[("twins-looks.ods.xlsx", 1)]),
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
            ("twins-gone95.xls.xlsx", 1),
            ("twins-links95.xls.xlsx", 10),
        ],
    ),
    // Patterns, and two ways to align.
    (
        "style",
        &[
            ("twins-looks.xls.xlsx", 3),
            ("twins-looks.xlsx", 3),
            ("twins-looks95.xls.xlsx", 2),
        ],
    ),
    // Printing in black and white, and a header that does not keep to the
    // margins.
    (
        "page",
        &[
            ("twins-formulas95.xls.xlsx", 3),
            ("twins-gone95.xls.xlsx", 3),
            ("twins-lines95.xls.xlsx", 6),
            ("twins-links95.xls.xlsx", 4),
            ("twins-looks95.xls.xlsx", 3),
            ("twins-objects95.xls.xlsx", 1),
            ("twins-rules.xls.xlsx", 1),
            ("twins-rules95.xls.xlsx", 3),
            ("twins-texts95.xls.xlsx", 4),
        ],
    ),
    // Hours past a day, beside a letter.
    (
        "format",
        &[
            ("twins-looks.xls.xlsx", 1),
            ("twins-looks.xlsx", 1),
            ("twins-looks95.xls.xlsx", 1),
        ],
    ),
    // The numbers a top ten filter was worked out to.
    (
        "filter",
        &[
            ("twins-rules.ods.xlsx", 1),
            ("twins-rules.xls.xlsx", 1),
            ("twins-rules95.xls.xlsx", 1),
        ],
    ),
    // A formula that could not spill, which becomes an array that fits.
    (
        "value",
        &[
            ("corpus-functions2.xlsx", 2),
            ("corpus-functions3.xlsx", 3),
            ("corpus-lambda.xlsx", 10),
            ("corpus-references.xlsx", 1),
            ("corpus-structured.xlsx", 1),
            ("corpus-values.xlsx", 1),
        ],
    ),
    // The same, and `#CALC!` and `#SPILL!`, which become `#VALUE!`.
    (
        "shows",
        &[
            ("corpus-functions2.xlsx", 2),
            ("corpus-functions3.xlsx", 3),
            ("corpus-lambda.xlsx", 10),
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
    let book = zcel_io::load(&fixture("excel-oracle/pictures-in-cells.xlsx"))
        .unwrap()
        .book;
    let all = left_out(&book);
    assert!(
        all.iter().any(|what| what.starts_with("pictures")),
        "{all:?}"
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

/// What Excel's files have that the format has no place for, each named
/// in the question before the save: none goes without a word.
#[test]
fn each_thing_left_out_has_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ods");
    for (name, what) in [
        (
            "excel-oracle/picture-colors.xlsx",
            "effects of pictures, the forms they are cut to and some recoloring",
        ),
        (
            "excel-oracle/header-picture.xlsx",
            "pictures in headers and footers",
        ),
        ("metafiles/objects.xlsx", "embedded objects"),
        ("excel-oracle/phonetic.xlsx", "phonetic guides"),
        ("excel-oracle/views.xlsx", "custom views"),
        ("other/splits.xlsx", "panes that are split and not frozen"),
        (
            "excel-oracle/cell-formats.xlsx",
            "checkboxes in cells, which become TRUE and FALSE",
        ),
        (
            "corpus/structured.xlsx",
            "names of tables in formulas, which become cells",
        ),
        (
            "corpus/conditional.xlsx",
            "conditional formats after the first that holds for a cell",
        ),
        (
            "excel-oracle/outline-ops.xlsx",
            "the sorting a table or a sheet remembers",
        ),
    ] {
        let book = zcel_io::load(&fixture(name)).unwrap().book;
        let options = zcel_io::SaveOptions::default();
        let source = fixture(name);
        let prepared =
            zcel_io::prepare_with(&book, book.first_sheet(), &path, Some(&source), options);
        let left_out = prepared.unwrap().left_out().to_vec();
        assert!(left_out.contains(&what), "{name}: {left_out:?}");
    }
}

/// A chart that reads a name reads the cells the name stands for, and
/// where those have no address the values it had.
#[test]
fn a_chart_that_reads_a_name_has_its_cells() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    for (row, value) in ["3", "4", "5"].into_iter().enumerate() {
        book.set_input(s, CellRef::new(row as u32, 0), value)
            .unwrap();
    }
    book.define_name("Vals", None, "=Sheet1!$A$1:$A$3").unwrap();
    book.define_name("Moving", None, "=OFFSET(Sheet1!$A$1,0,0,3)")
        .unwrap();
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 0));
    let column = zcel_core::chart::ChartType::Column;
    let plain = book.chart_from_range(s, range, column).unwrap();
    let chart = |formula: &str| {
        let mut chart = plain.clone();
        let values = chart.plots[0].series[0].values.as_mut().unwrap();
        values.formula = Some(formula.to_owned());
        let held = [3., 4., 5.].map(|n| Some(zcel_core::chart::Datum::Number(n)));
        values.cached = held.to_vec();
        chart
    };
    for formula in ["[0]!Vals", "[0]!Moving"] {
        let anchor = zcel_core::Anchor::OneCell {
            from: zcel_core::Marker::new(3, 0, 1, 0),
            size: (3_000_000, 2_000_000),
        };
        let kind = zcel_core::DrawingKind::Chart(std::sync::Arc::new(chart(formula)));
        book.add_drawing(s, anchor, kind, None).unwrap();
    }
    let path = saved(&book, dir.path(), "a.ods");
    let first = part(&path, "Object 1/content.xml");
    assert!(
        first.contains(r#"chart:values-cell-range-address="Sheet1.$A$1:.$A$3""#),
        "{first}"
    );
    let second = part(&path, "Object 2/content.xml");
    assert!(
        second.contains(r#"chart:values-cell-range-address="local-table."#),
        "{second}"
    );
    assert!(second.contains(r#"office:value="4""#), "{second}");
}

/// The small things Excel 365 drops from an .ods file without a word are
/// named in zcel's question.
#[test]
fn small_things_left_out_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = |list: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    };
    for (name, xml) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#.to_owned(),
        ),
        (
            "_rels/.rels",
            rels(&format!(r#"<Relationship Id="r1" Type="{office}/officeDocument" Target="xl/workbook.xml"/><Relationship Id="r2" Type="{office}/extended-properties" Target="docProps/app.xml"/>"#)),
        ),
        (
            "docProps/app.xml",
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Company>Acme</Company></Properties>"#.to_owned(),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{main}" xmlns:r="{office}"><fileSharing readOnlyRecommended="1"/><sheets><sheet name="A" sheetId="1" r:id="r1"/><sheet name="B" sheetId="2" state="veryHidden" r:id="r2"/></sheets><calcPr calcMode="manual"/></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            rels(&format!(r#"<Relationship Id="r1" Type="{office}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="r2" Type="{office}/worksheet" Target="worksheets/sheet2.xml"/>"#)),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"<worksheet xmlns="{main}"><sheetPr><outlinePr summaryBelow="0"/></sheetPr><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2" outlineLevel="1"/></sheetData><hyperlinks><hyperlink ref="A1" location="A!A3" tooltip="tip"/><hyperlink ref="B2" location="A!A3"/></hyperlinks></worksheet>"#),
        ),
        (
            "xl/worksheets/sheet2.xml",
            format!(r#"<worksheet xmlns="{main}"><sheetData/></worksheet>"#),
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let to = dir.path().join("a.ods");
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &to, Some(&path), options);
    let left_out = made.unwrap().left_out().to_vec();
    for what in [
        "that Unhide does not list some hidden sheets",
        "that formulas are calculated by hand",
        "the advice to open it read-only and the password to change it",
        "the company and the manager in the properties",
        "that the summaries of an outline are above or left of it",
        "the tips of links",
    ] {
        assert!(left_out.contains(&what), "{what}: {left_out:?}");
    }
}

/// Cells that are empty have their links too, one over many as one.
#[test]
fn links_of_empty_cells_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, CellRef::new(0, 0), "words").unwrap();
    for ((from, end), to) in [
        (((0, 0), (0, 0)), "https://example.com/a"),
        (((1, 1), (1, 1)), "https://example.com/b"),
        (((3, 2), (8, 4)), "https://example.com/c"),
    ] {
        let [from, end] = [from, end].map(|(row, col)| CellRef::new(row, col));
        book.set_hyperlink(s, CellRange::new(from, end), Hyperlink::to(to));
    }
    let again = zcel_io::load(&saved(&book, dir.path(), "a.ods")).unwrap();
    assert_eq!(again.report.summary(), None);
    let links = |book: &Book| {
        let s = book.first_sheet();
        let mut all: Vec<_> = book
            .hyperlinks(s)
            .iter()
            .map(|(range, link)| (format!("{range:?}"), link.target.address()))
            .collect();
        all.sort();
        all
    };
    assert_eq!(links(&again.book), links(&book));

    // Excel would make a million links of a column's.
    let column = CellRange::new(CellRef::new(0, 6), CellRef::new(1_048_575, 6));
    book.set_hyperlink(s, column, Hyperlink::to("https://example.com/d"));
    let path = dir.path().join("b.ods");
    let made = zcel_io::prepare_with(&book, s, &path, None, zcel_io::SaveOptions::default());
    let left_out = made.unwrap().left_out().to_vec();
    assert_eq!(left_out, ["links on very many empty cells"]);
    assert_eq!(again.book.get(s, CellRef::new(1, 1)), None);
}
