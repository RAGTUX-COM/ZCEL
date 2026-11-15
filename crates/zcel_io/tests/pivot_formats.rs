//! Formatting Excel applied to parts of a pivot table (`formats`,
//! `conditionalFormats` and `chartFormats`) through zcel rearranging and
//! refreshing the table, against what Excel for Windows made of the same
//! moves (`tools/oracle/windows/make-pivot-formats.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, Color, DataField, PivotLayout, PivotTable};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle")
}

fn part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
    Some(text)
}

/// Every element `name` in `xml`, as written (none nested in another).
fn elements<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        if !after.starts_with([' ', '>', '/']) {
            rest = after;
            continue;
        }
        let tag_end = start + rest[start..].find('>').unwrap() + 1;
        let end = if rest[..tag_end].ends_with("/>") {
            tag_end
        } else {
            tag_end + rest[tag_end..].find(&close).unwrap() + close.len()
        };
        out.push(&rest[start..end]);
        rest = &rest[end..];
    }
    out
}

/// The value of attribute `key` on the first tag of `xml`.
fn attr(xml: &str, key: &str) -> Option<String> {
    let tag = &xml[..xml.find('>')?];
    let pattern = format!(" {key}=\"");
    let at = tag.find(&pattern)? + pattern.len();
    Some(tag[at..at + tag[at..].find('"')?].to_owned())
}

/// `xml` without attribute `key` on its first tag.
fn without(xml: &str, key: &str) -> String {
    match attr(xml, key) {
        Some(value) => xml.replacen(&format!(" {key}=\"{value}\""), "", 1),
        None => xml.to_owned(),
    }
}

/// The formats of the file's pivot table, each with its differential
/// format's content for its id, and its conditional formats in priority
/// order, each with its rule on the sheet (its range, kind and format)
/// for its priority: what the formatting is whatever the numbering.
fn formatting(path: &Path) -> Vec<String> {
    let table = part(path, "xl/pivotTables/pivotTable1.xml").unwrap();
    let styles = part(path, "xl/styles.xml").unwrap();
    let dxfs: Vec<&str> = elements(&styles, "dxfs")
        .first()
        .map(|d| elements(d, "dxf"))
        .unwrap_or_default();
    // zcel writes a conditional format's "not bold" and "not italic" as
    // nothing, which its rules read as the same.
    let dxf = |xml: &str| {
        attr(xml, "dxfId")
            .and_then(|i| dxfs.get(i.parse::<usize>().ok()?).copied())
            .unwrap_or("-")
            .replace(r#"<b val="0"/>"#, "")
            .replace(r#"<i val="0"/>"#, "")
    };
    let sheet = (1..=4)
        .filter_map(|n| part(path, &format!("xl/worksheets/sheet{n}.xml")))
        .find(|s| s.contains("<pivot") || s.contains("conditionalFormatting"))
        .unwrap_or_default();
    // Each rule on the sheet by priority: its formatting's attributes but
    // the rule's own, then the rule but its format's id and priority.
    let mut rules: Vec<(String, String)> = Vec::new();
    for cf in elements(&sheet, "conditionalFormatting") {
        let head = without(&cf[..cf.find('>').unwrap() + 1], "xmlns:xm");
        for rule in elements(cf, "cfRule") {
            let priority = attr(rule, "priority").unwrap();
            let body = without(&without(rule, "dxfId"), "priority");
            rules.push((priority, format!("{head}{body}{}", dxf(rule))));
        }
    }
    let mut out = Vec::new();
    for format in elements(&table, "formats")
        .first()
        .map(|f| elements(f, "format"))
        .unwrap_or_default()
    {
        out.push(format!("{} {}", without(format, "dxfId"), dxf(format)));
    }
    let mut conditional: Vec<(u32, String)> = elements(&table, "conditionalFormats")
        .first()
        .map(|f| elements(f, "conditionalFormat"))
        .unwrap_or_default()
        .into_iter()
        .map(|cf| {
            let priority = attr(cf, "priority").unwrap();
            let rule = rules
                .iter()
                .find(|(p, _)| *p == priority)
                .map_or("no rule", |(_, r)| r.as_str());
            (
                priority.parse().unwrap(),
                format!("{} {rule}", without(cf, "priority")),
            )
        })
        .collect();
    conditional.sort();
    out.extend(conditional.into_iter().map(|(_, c)| c));
    out.extend(
        elements(&table, "chartFormats")
            .first()
            .map(|f| elements(f, "chartFormat"))
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned),
    );
    out
}

/// What `ours` and `theirs` have that the other has not, place by place.
fn differences(ours: &[String], theirs: &[String]) -> String {
    let mut out = format!("{} against {}", ours.len(), theirs.len());
    for i in 0..ours.len().max(theirs.len()) {
        let (a, b) = (ours.get(i), theirs.get(i));
        if a != b {
            out.push_str(&format!("\n  {i} zcel:  {a:?}\n  {i} Excel: {b:?}"));
        }
    }
    out
}

fn sum_of_units() -> DataField {
    DataField {
        field: 4,
        name: "Sum of Units".to_owned(),
        function: zcel_core::Aggregate::Sum,
        num_fmt: None,
        ..DataField::default()
    }
}

type Arrange = fn(&mut PivotTable);

/// Each move `make-pivot-formats.ps1` had Excel make, as zcel makes it:
/// the source, the file Excel saved after the move, and the steps (one a
/// refresh). The fields are Region, Product, Quarter, Amount and Units.
fn moves() -> Vec<(&'static str, &'static str, Vec<Arrange>)> {
    vec![
        (
            "formatted-pivot",
            "moved",
            vec![|p| {
                p.rows = vec![2, 0];
                p.cols = vec![1];
            }],
        ),
        ("formatted-pivot", "swap", vec![|p| p.rows = vec![1, 0]]),
        ("formatted-pivot", "noregion", vec![|p| p.rows = vec![1]]),
        (
            "formatted-pivot",
            "regionback",
            vec![|p| p.rows = vec![1], |p| p.rows = vec![0, 1]],
        ),
        (
            "formatted-pivot",
            "regioncols",
            vec![|p| {
                p.rows = vec![1];
                p.cols = vec![2, 0];
            }],
        ),
        (
            "formatted-pivot",
            "regionpage",
            vec![|p| {
                p.rows = vec![1];
                p.filters = vec![(0, None)];
            }],
        ),
        ("formatted-pivot", "noquarter", vec![|p| p.cols.clear()]),
        (
            "formatted-pivot",
            "hidepears",
            vec![|p| p.fields[1].hidden = vec!["Pears".to_owned()]],
        ),
        (
            "formatted-pivot",
            "tabular",
            vec![|p| p.set_layout(PivotLayout::Tabular)],
        ),
        (
            "formatted-pivot",
            "addunits",
            vec![|p| p.data.push(sum_of_units())],
        ),
        (
            "formatted-pivot-values",
            "swapdata",
            vec![|p| p.data.swap(0, 1)],
        ),
        (
            "formatted-pivot-values",
            "noamount",
            vec![|p| {
                p.data.remove(0);
            }],
        ),
        (
            "formatted-pivot-values",
            "noproduct",
            vec![|p| p.rows = vec![0]],
        ),
        (
            "formatted-pivot-buttons",
            "regioncols",
            vec![|p| {
                p.rows = vec![1];
                p.cols = vec![2, 0];
            }],
        ),
        (
            "formatted-pivot-buttons",
            "regionfirst",
            vec![|p| {
                p.rows = vec![1];
                p.cols = vec![0, 2];
            }],
        ),
        (
            "formatted-pivot-buttons",
            "noquarter",
            vec![|p| p.cols.clear()],
        ),
        (
            "formatted-pivot-buttons",
            "regionpage",
            vec![|p| {
                p.rows = vec![1];
                p.filters = vec![(0, None)];
            }],
        ),
        (
            "formatted-pivot-buttons",
            "compact",
            vec![|p| p.set_layout(PivotLayout::Compact)],
        ),
    ]
}

/// `source` loaded, arranged by `steps` (each refreshed) and saved to
/// `out`.
fn moved(source: &Path, steps: &[Arrange], out: &Path) -> Book {
    let mut book = zcel_io::load(source).unwrap().book;
    for step in steps {
        book.arrange_pivot(0, step);
        book.refresh_pivot(0).unwrap();
    }
    zcel_io::save_as(&book, book.first_sheet(), out, Some(source)).unwrap();
    book
}

/// zcel moving the fields of tables Excel formatted keeps and drops their
/// formats, conditional formats and chart formats as Excel does, each
/// area renaming the items and value fields it references by where they
/// are now and each button following its field; and puts each
/// conditional format's rule over the cells Excel puts it over, marked as
/// the table's (`pivot="1"`) with the priority the table names it by.
#[test]
fn formats_stay_and_go_with_their_fields_as_excel_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (source, name, steps) in moves() {
        let excel = fixtures().join(format!("{source}-{name}.xlsx"));
        let ours = dir.path().join(format!("{source}-{name}.xlsx"));
        moved(&fixtures().join(format!("{source}.xlsx")), &steps, &ours);
        let (ours, theirs) = (formatting(&ours), formatting(&excel));
        if ours != theirs {
            failed.push(format!("{source}-{name}: {}", differences(&ours, &theirs)));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// What a cell's own style says that pivot formats set: bold, italic, the
/// font's colour and the fill.
fn look(book: &Book, sheet: zcel_core::SheetId, at: CellRef) -> String {
    let style = book.style_at(sheet, at);
    let color =
        |c: Option<Color>| c.map_or_else(|| "-".to_owned(), |c| format!("{:06X}", c.to_rgb()));
    format!(
        "{}{} {} {}",
        if style.bold { "B" } else { "" },
        if style.italic { "I" } else { "" },
        color(style.font_color),
        color(style.fill)
    )
}

/// zcel's refresh after a move lays each format on the cells Excel lays
/// it on: Excel's file has them in its cells' styles.
#[test]
fn a_refresh_lays_each_format_on_the_cells_excel_formats() {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (source, name, steps) in moves() {
        let excel = zcel_io::load(&fixtures().join(format!("{source}-{name}.xlsx")))
            .unwrap()
            .book;
        let ours = moved(
            &fixtures().join(format!("{source}.xlsx")),
            &steps,
            &dir.path().join("out.xlsx"),
        );
        let (p, e) = (&ours.pivot_tables()[0], &excel.pivot_tables()[0]);
        assert_eq!(p.range, e.range, "{source}-{name}");
        for row in p.range.start.row..=p.range.end.row {
            for col in p.range.start.col..=p.range.end.col {
                let at = CellRef::new(row, col);
                let (a, b) = (look(&ours, p.sheet, at), look(&excel, e.sheet, at));
                if a != b {
                    failed.push(format!("{source}-{name} {at}: zcel {a}, Excel {b}"));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// A table's own captions for its grand totals and the compact form's
/// headings (`grandTotalCaption`, `rowHeaderCaption`, `colHeaderCaption`)
/// are read and shown where Excel shows them, in "Grand Total", "Row
/// Labels" and "Column Labels"'s place.
#[test]
fn a_tables_own_captions_are_shown_for_its_totals_and_headings() {
    let source = fixtures().join("formatted-pivot-buttons.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let pivot = &book.pivot_tables()[0];
    assert_eq!(
        (
            pivot.grand_total_caption.as_deref(),
            pivot.row_header_caption.as_deref(),
            pivot.col_header_caption.as_deref()
        ),
        (Some("All regions"), Some("Areas"), Some("Quarters"))
    );
    let sheet = pivot.sheet;
    let shown = |book: &Book, cell: &str| {
        book.display(sheet, cell.parse().unwrap())
            .unwrap_or_default()
    };
    // Tabular: the fields head their columns, the totals take the caption.
    book.refresh_pivot(0).unwrap();
    assert_eq!(
        ["A4", "C3", "A17", "E4"].map(|c| shown(&book, c)),
        ["Region", "Quarter", "All regions", "All regions"]
    );
    // Compact, as formatted-pivot-buttons-compact.xlsx shows it.
    book.arrange_pivot(0, |p| p.set_layout(PivotLayout::Compact));
    book.refresh_pivot(0).unwrap();
    let excel = zcel_io::load(&fixtures().join("formatted-pivot-buttons-compact.xlsx"))
        .unwrap()
        .book;
    assert_eq!(
        ["A4", "B3", "A17", "D4"].map(|c| shown(&book, c)),
        ["Areas", "Quarters", "All regions", "All regions"]
    );
    for cell in ["A3", "A4", "B3", "A17", "D4", "D17"] {
        assert_eq!(shown(&book, cell), shown(&excel, cell), "{cell}");
    }
}

/// A table zcel leaves alone keeps its conditional formats: the rules on
/// its sheet stay marked as the table's (`pivot="1"`), which Excel needs
/// to open the file, and keep their priorities.
#[test]
fn an_untouched_tables_conditional_formats_stay_its_own() {
    let source = fixtures().join("formatted-pivot.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&source)).unwrap();
    let (ours, theirs) = (formatting(&out), formatting(&source));
    assert!(ours == theirs, "{}", differences(&ours, &theirs));
    // The definition is the file's, but for the numbers of the formats a
    // save puts first in the stylesheet.
    let unnumbered = |path: &Path| {
        let xml = part(path, "xl/pivotTables/pivotTable1.xml").unwrap();
        xml.split(" dxfId=\"")
            .enumerate()
            .map(|(i, piece)| {
                if i == 0 {
                    piece
                } else {
                    &piece[piece.find('"').unwrap() + 1..]
                }
            })
            .collect::<String>()
    };
    assert_eq!(unnumbered(&out), unnumbered(&source));
}

/// Undoing a refresh puts the cells' formatting and the table's rules
/// back as they were.
#[test]
fn undoing_a_refresh_puts_the_formats_back() {
    let source = fixtures().join("formatted-pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.pivot_tables()[0].sheet;
    let before = book.pivot_snapshot();
    let looks = |book: &Book| -> Vec<String> {
        (2..20)
            .flat_map(|row| (0..6).map(move |col| CellRef::new(row, col)))
            .map(|at| look(book, sheet, at))
            .collect()
    };
    let (looks_before, rules_before) = (looks(&book), book.conditional_rules(sheet).to_vec());
    book.arrange_pivot(0, |p| {
        p.rows = vec![2, 0];
        p.cols = vec![1];
    });
    let cells = book.refresh_pivot(0).unwrap();
    assert_ne!(looks(&book), looks_before);
    book.apply_inputs(&cells);
    book.restore_pivots(before);
    assert_eq!(looks(&book), looks_before);
    assert_eq!(book.conditional_rules(sheet), rules_before);
}
