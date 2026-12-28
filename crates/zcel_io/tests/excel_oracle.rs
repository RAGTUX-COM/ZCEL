//! Checks against Excel itself. Files Excel made live in
//! `tests/fixtures/excel-oracle/`, written by
//! `tools/oracle/windows/make-excel-files.ps1`:
//!
//! - `groupby.xlsx`: GROUPBY and PIVOTBY formulas, one per sheet, computed
//!   by Excel; the `Formulas` sheet lists them.
//! - `pivot-*.xlsx`: the corpus pivot table rearranged and refreshed by
//!   Excel in each layout; given value fields with number formats and
//!   captions and a field and items names of their own
//!   (`pivot-captions.xlsx`), then rearranged (`pivot-captions-moved.xlsx`);
//!   filtered on a column of numbers no table had used as a field
//!   (`pivot-filter-number.xlsx`), and with that column down the rows
//!   (`pivot-units-rows.xlsx`). From `make-pivot-fields.ps1`: filters on
//!   several items (`pivot-filter-multi*.xlsx`), each "Show Values As"
//!   (`pivot-show-*.xlsx`), grouped dates, numbers and items
//!   (`pivot-group-*.xlsx`) and calculated fields and items
//!   (`pivot-calc-*.xlsx`). From `make-pivot-hand-groups.ps1`: items
//!   grouped by hand as Group Selection groups them, state by state
//!   (`pivot-hand-*.xlsx`). From `make-pivot-shared-cache.ps1`: two
//!   tables reading one cache, a field added to it or taken from it in
//!   one (`pivot-shared-*.xlsx`), and a format naming a field after the
//!   fields of grouped dates (`pivot-format-shifted.xlsx`).
//! - `threads-src.xlsx`: threaded comments and notes written by Excel.
//! - `header-picture.xlsx`: a picture in the header beside a note, each in
//!   a VML drawing of its own.
//! - `notes-src.xlsx`: notes over two lines in boxes Excel placed (moved
//!   and resized, shown all the time, by default) and a thread over two
//!   lines with two replies.
//! - `sheet-copy.xlsx`: a sheet with two charts, a shape, a picture and
//!   sparklines, one chart and one sparkline also reading another sheet.
//! - `charts-src.xlsx`: two charts, each with Excel's style and colours
//!   parts.
//! - `chart-extras.xlsx`: a column chart with data labels, a trendline,
//!   error bars read from cells and a line on a secondary axis.
//! - `chart-edited.xlsx`: the charts of `charts-src.xlsx` edited by Excel:
//!   a series deleted and series added, colours, a line's width, markers,
//!   and axis titles, bounds, a unit, a format and gridlines.
//! - `chart-style-src.xlsx` and `chart-style-edited.xlsx`: three charts
//!   (columns with a line on a secondary axis and a value axis titled
//!   from a cell, a pie, columns) before and after Excel titled an axis
//!   from a cell, coloured a column and a slice, gave the secondary axis
//!   a title, bounds, a unit and a format, and changed two charts'
//!   colours (Change Colors), adding a series to one, from
//!   `tools/oracle/windows/make-chart-style.ps1`.
//! - `bonds.xlsx`: the odd-period bond functions computed by Excel, from
//!   `tools/oracle/windows/make-bonds.ps1`.
//! - `phonetic.xlsx`: phonetic guides in the shared strings, saved by Excel.
//! - `sparkline-dates.xlsx`: sparklines spaced by date (one date range
//!   with a date missing), columns right to left with the first and last
//!   points picked out, and a group with every option set.
//! - `sparkline-groups-src.xlsx`, `sparkline-grouped.xlsx`,
//!   `sparkline-ungrouped.xlsx` and `sparkline-groups-cleared.xlsx`: three
//!   sparkline groups, then Excel's Group, Ungroup and Clear Selected
//!   Sparkline Groups on them; `sparkline-styles.xlsx`: a group given each
//!   style of the gallery, from `tools/oracle/windows/make-sparklines.ps1`.
//! - `filters.xlsx`: AutoFilter conditions of every kind Excel's Number,
//!   Text and Date Filters menus set, one per sheet, with the rows Excel
//!   hid.
//! - `table-src.xlsx` and `table-unlisted.xlsx`: a table read by structured
//!   references of every form, before and after Excel's Convert to Range;
//!   `converting_to_a_range_writes_what_excel_writes` in the app's
//!   `state/tables.rs` compares them with zcel's Convert to Range.
//! - `table-rows-src.xlsx` and `table-rows-{totals,added,header,pasted}.xlsx`:
//!   a table with cells, formulas, names, a rule and validation under it,
//!   before and after Excel showed its totals row, added a row, showed its
//!   header row with the row above taken, and grew over a paste;
//!   `table_rows_move_the_cells_below_as_excel_moves_them` in
//!   `state/tables.rs` compares them with zcel's edits, and
//!   `write_table_files_for_excel` there writes zcel's for Excel to open.
//!
//! - `chart-ranges-src.xlsx` and `chart-ranges-*.xlsx`: two charts reading
//!   cells on two sheets, and the same after Excel cut, cut over, cut to
//!   another sheet, inserted and deleted cells they read and deleted a
//!   sheet they read, from `tools/oracle/windows/make-chart-ranges.ps1`.
//! - `protection.xlsx`: editable ranges under passwords of their own and
//!   none, and a sheet where only unlocked cells may be selected, from
//!   `tools/oracle/windows/make-protection.ps1`.
//! - `dialogs.xlsx`: sheets filtered by cell colour, font colour and icon,
//!   conditional formats' among them, and by two custom conditions; rows
//!   and columns sized; editable ranges, from
//!   `tools/oracle/windows/make-dialogs.ps1`.
//!
//! - `default-font-{arial,aptos,meiryo}.xlsx`: books whose Normal style is
//!   Arial 10, Aptos Narrow 11 and Meiryo 11, with a bold cell, a Calibri
//!   11 cell and a 14-point cell, from
//!   `tools/oracle/windows/make-default-fonts.ps1`.
//! - `theme-office-2013.xlsx`: a new book given the Office 2013 - 2022
//!   theme, the theme zcel writes a new book in, from
//!   `tools/oracle/windows/make-new-book-theme.ps1`.
//! - `chart-styles-gallery-src.xlsx` and `chart-styles-gallery.xlsx`: a
//!   column chart with colours set by hand before and after Style 5 of
//!   Excel's Chart Styles gallery, from
//!   `tools/oracle/windows/make-chart-styles.ps1`, which also makes
//!   `src/package/chart_parts/chart-styles.xlsx` (every gallery's styles),
//!   built into zcel.
//! - `cf-options.xlsx`: colour scales, data bars and icon sets with every
//!   option of Excel's Edit Formatting Rule dialog set, and `cf-bars.xlsx`:
//!   data bars with every axis setting, lengths, ends and direction, whose
//!   pictures Excel drew, from `tools/oracle/windows/make-cond-formats.ps1`.
//! - `new-rules.xlsx`: the rule Excel's New Formatting Rule dialog makes
//!   for each rule type that needs nothing typed, OK pressed on it as it
//!   opens, from `tools/oracle/windows/make-new-rules.ps1`.
//! - `cf-shown.xlsx`: conditional formats whose formats and answers are
//!   easy to get wrong, and what Excel shows for each cell, from
//!   `tools/oracle/windows/make-cf-shown.ps1`.
//! - `rich-edit.xlsx`: cells before (column A) and after (column B) Excel
//!   formatted, typed into and replaced some of their characters, from
//!   `tools/oracle/windows/make-rich-edit.ps1`;
//!   `characters_edited_in_the_cell_take_the_fonts_excel_gives_them` in
//!   the app's `state/rich.rs` makes the same edits in the cell editor.
//!
//! All but the threads and tables are compared with zcel here, in every
//! test run. The last
//! test is ignored: it writes files for Excel to open into
//! `ZCEL_ORACLE_DIR/zcel`, which `open-check.ps1` and `dump-content.ps1`
//! then check (see tools/oracle/README.md):
//!
//! `ZCEL_ORACLE_DIR=dir cargo test -p zcel_io --test excel_oracle -- --ignored`

use std::path::{Path, PathBuf};
use std::sync::Arc;

#[path = "support/compare.rs"]
mod compare;

use zcel_core::chart::{
    AxisField, AxisPart, Chart, ChartChoice, ChartForm, ChartType, Combo, SeriesPart,
    automatic_color,
};
use zcel_core::{
    Anchor, Axis, Book, CellRange, CellRef, DrawingKind, Follows, LineEdit, Marker, Note,
    PasswordHash, PivotCompare, PivotLabelTest, PivotLayout, PivotSort, PivotSortBy,
    PivotSubtotals, PivotTopOf, PivotValueTest, SheetId,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle")
}

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let out = dir.join("zcel");
    std::fs::create_dir_all(&out).unwrap();
    out
}

/// zcel's values for every GROUPBY and PIVOTBY result against the values
/// Excel computed and saved.
#[test]
fn groupby_and_pivotby_match_excel() {
    let path = fixtures().join("groupby.xlsx");
    let loaded = zcel_io::load(&path).unwrap();
    let book = loaded.book;
    let list = book.sheet_by_name("Formulas").unwrap();
    let result = compare::compare_with(&path, &book).unwrap();
    println!(
        "groupby.xlsx: {} cells compared, {} formulas, {} mismatches",
        result.compared,
        result.formulas,
        result.mismatches.len()
    );
    let mut by_sheet: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for m in &result.mismatches {
        by_sheet
            .entry(m.sheet.clone())
            .or_default()
            .push(m.to_string());
    }
    for (sheet, ms) in &by_sheet {
        let formula = (0..60)
            .find(|&r| book.display(list, CellRef::new(r, 0)).as_deref() == Some(sheet.as_str()))
            .and_then(|r| book.display(list, CellRef::new(r, 1)))
            .unwrap_or_default();
        println!("\n{sheet}: {formula}");
        for m in ms.iter().take(12) {
            println!("    {m}");
        }
        if ms.len() > 12 {
            println!("    ... {} more", ms.len() - 12);
        }
    }
    assert!(result.mismatches.is_empty());
}

/// zcel's ODDFPRICE, ODDFYIELD, ODDLPRICE and ODDLYIELD against 1,928
/// results Excel computed: a grid over every frequency and basis, and
/// random dates weighted to month ends.
#[test]
fn odd_period_bonds_match_excel() {
    let path = fixtures().join("bonds.xlsx");
    let result = compare::compare_cached(&path).unwrap();
    println!(
        "bonds.xlsx: {} formulas, {} mismatches",
        result.formulas,
        result.mismatches.len()
    );
    for m in result.mismatches.iter().take(20) {
        println!("    {m}");
    }
    assert!(result.formulas >= 1900, "{} formulas", result.formulas);
    assert!(result.mismatches.is_empty());
}

/// What a pivot table shows, from the lines its filters take above it.
fn shown(book: &Book, index: usize) -> Vec<Vec<String>> {
    let pivot = &book.pivot_tables()[index];
    let top = pivot
        .range
        .start
        .row
        .saturating_sub(pivot.page_rows + u32::from(pivot.page_rows > 0));
    let filters = pivot.filter_area().map_or(0, |a| a.end.col);
    (top..=pivot.range.end.row)
        .map(|row| {
            (pivot.range.start.col..=pivot.range.end.col.max(filters))
                .map(|col| {
                    book.display(pivot.sheet, CellRef::new(row, col))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// Every pivot table Excel arranged and refreshed, refreshed again by zcel:
/// the grids must agree, filters above them too, and what each line and
/// column is (which the style goes by). Among them filters letting several
/// items through, each of "Show Values As", grouped dates, numbers and
/// items, calculated fields, and calculated items under subtotals and
/// totals, naming each other, dividing by nothing, hidden, counted, on the
/// columns and off the table (`make-pivot-fields.ps1`), and items grouped
/// by hand, once, twice, again above, renamed and ungrouped, with dates
/// and numbers grouped from a start typed in
/// (`make-pivot-hand-groups.ps1`), and both tables of each file where two
/// read one cache that one of them changed (`make-pivot-shared-cache.ps1`),
/// tables moved, cleared and given other data (`make-pivot-manage.ps1`),
/// the classic layout and the row "Values" (`make-pivot-classic.ps1`),
/// what PivotTable Options sets (`make-pivot-options.ps1`), and
/// the first of each file of PivotCharts (`make-pivot-charts.ps1`).
#[test]
fn pivot_layouts_match_excel() {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pivot-")
                && p.extension().is_some_and(|x| x == "xlsx")
        })
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 376);
    let mut failed = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut book = zcel_io::load(&path).unwrap().book;
        // Every table of the file (two read one cache in
        // `pivot-shared-*.xlsx`), each refreshed once Excel's is read.
        for index in 0..book.pivot_tables().len() {
            let file = if index == 0 {
                name.clone()
            } else {
                format!("{name} (table {})", index + 1)
            };
            let excel = shown(&book, index);
            let excel_range = book.pivot_tables()[index].range;
            let excel_kinds = (
                book.pivot_tables()[index].lines.clone(),
                book.pivot_tables()[index].columns.clone(),
            );
            let pivot = &book.pivot_tables()[index];
            let settings = format!(
                "layout {:?}, subtotals {:?}",
                pivot.layout(),
                pivot.subtotals()
            );
            if let Err(e) = book.refresh_pivot(index) {
                println!("{file}: zcel refused a refresh: {e:?} ({settings}); Excel {excel_range}");
                for line in &excel {
                    println!("    excel: {}", line.join(" | "));
                }
                failed.push(file);
                continue;
            }
            let ours = shown(&book, index);
            let range = book.pivot_tables()[index].range;
            let kinds = (
                book.pivot_tables()[index].lines.clone(),
                book.pivot_tables()[index].columns.clone(),
            );
            if kinds != excel_kinds {
                println!("{file}: lines and columns differ: Excel {excel_kinds:?}, zcel {kinds:?}");
                failed.push(file);
                continue;
            }
            if ours == excel && range == excel_range {
                println!("{file}: same ({} rows; {settings})", ours.len());
                continue;
            }
            failed.push(file.clone());
            println!("{file}: DIFFERENT ({settings}); Excel {excel_range}, zcel {range}");
            for r in 0..excel.len().max(ours.len()) {
                let e = excel.get(r).map(|v| v.join(" | ")).unwrap_or_default();
                let z = ours.get(r).map(|v| v.join(" | ")).unwrap_or_default();
                let mark = if e == z { " " } else { "*" };
                println!("  {mark} excel: {e}");
                if e != z {
                    println!("     zcel:  {z}");
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

/// Show Details on a value of the corpus table, arranged in turn as
/// `make-pivot-drill.ps1` had Excel arrange it: the sheet has Excel's
/// records in Excel's order, as a table of Excel's name and cells.
#[test]
fn details_of_a_value_are_excels() {
    type Arrange = fn(&mut zcel_core::PivotTable);
    let arranged = |name: &str| -> Arrange {
        match name {
            "cell" | "subtotal" | "row total" | "grand" | "empty" => |_| (),
            "filter" => |p| {
                p.cols = Vec::new();
                p.filters = vec![(2, Some("Q2".to_owned()))];
            },
            "hidden" => |p| p.fields[1].hidden = vec!["Figs".to_owned()],
            "three" => |p| (p.rows, p.cols) = (vec![0, 1, 2], Vec::new()),
            "turned" => |p| (p.rows, p.cols) = (vec![2, 0, 1], Vec::new()),
            "one" => |p| (p.rows, p.cols) = (vec![0], Vec::new()),
            "product" => |p| (p.rows, p.cols) = (vec![1], Vec::new()),
            "across" => |p| (p.rows, p.cols) = (vec![0], vec![2, 1]),
            "across 2" => |p| (p.rows, p.cols) = (vec![1], vec![0, 2]),
            "only cols" => |p| (p.rows, p.cols) = (Vec::new(), vec![0, 1]),
            "page" => |p| {
                (p.rows, p.cols) = (vec![0], Vec::new());
                p.filters = vec![(1, None)];
            },
            "page 2" => |p| {
                (p.rows, p.cols) = (vec![0], Vec::new());
                p.filters = vec![(1, None), (2, None)];
            },
            "nothing" => |p| (p.rows, p.cols) = (Vec::new(), Vec::new()),
            "collapsed" => |p| p.fields[0].collapsed = vec!["North".to_owned()],
            "units" => |p| p.data.push(sum_of_units()),
            other => panic!("no such case: {other}"),
        }
    };
    let text = std::fs::read_to_string(fixtures().join("pivot-details.txt")).unwrap();
    let mut failed = Vec::new();
    let mut cases = 0;
    for case in text.split("== ").skip(1) {
        let mut lines = case.lines();
        let (head, _) = lines.next().unwrap().split_once(" = ").unwrap_or_else(|| {
            let line = case.lines().next().unwrap();
            line.split_once(" =").unwrap()
        });
        let (name, cell) = head.rsplit_once(' ').unwrap();
        let mut book = zcel_io::load(&corpus("pivot.xlsx")).unwrap().book;
        book.arrange_pivot(0, arranged(name));
        // Excel sorted the regions as the script put them on an axis anew.
        let as_opened = [
            "cell",
            "subtotal",
            "row total",
            "grand",
            "empty",
            "filter",
            "hidden",
            "collapsed",
            "units",
        ];
        if !as_opened.contains(&name) {
            let regions = ["East", "North", "South"].map(str::to_owned);
            book.arrange_pivot(0, |p| p.fields[0].items = regions.to_vec());
        }
        book.refresh_pivot(0).unwrap();
        let excel: Vec<String> = lines
            .clone()
            .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
            .map(|l| l.split_once('\t').unwrap().1.trim_end().to_owned())
            .collect();
        let excel_table = lines.clone().find(|l| l.starts_with("table ")).unwrap();
        let range = excel_table.split(' ').nth(2).unwrap();
        let Some(details) = book.pivot_details(0, at(cell)) else {
            failed.push(format!("{name}: no details at {cell}"));
            continue;
        };
        let sheet = book.add_sheet(None, None).unwrap();
        let ours_range = book.write_pivot_details(&details, sheet).unwrap();
        let table = book.tables().last().unwrap();
        assert_eq!((table.name.as_str(), table.sheet), ("Table1", sheet));
        assert!(table.filter.is_some());
        let ours: Vec<String> = (0..=details.rows.len() as u32)
            .map(|row| {
                (0..ours_range.cols())
                    .map(|col| match book.get(sheet, CellRef::new(row, col)) {
                        Some(zcel_core::CellValue::Text(t)) => format!("\"{t}\""),
                        Some(v) => v.to_string(),
                        None => String::new(),
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        if ours != excel || ours_range.to_string() != range {
            failed.push(format!(
                "{name}: {ours_range}, Excel {range}\n{}\n  excel:\n{}",
                ours.join("\n"),
                excel.join("\n")
            ));
        }
        cases += 1;
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(cases, 19);
}

/// The sorting and filters of each table `make-pivot-filters.ps1` made, and
/// the field settings of `make-pivot-subtotals.ps1`'s, taken off in zcel and saved, are gone from the file; set again and
/// saved, they are written as Excel wrote them.
#[test]
fn field_settings_are_written_as_excel_writes_them() {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            ["sort-", "filter2-", "subtotal-", "newitems-", "break"]
                .iter()
                .any(|kind| name.starts_with(&format!("pivot-{kind}")))
        })
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 126);
    let dir = tempfile::tempdir().unwrap();
    let (off, on) = (dir.path().join("off.xlsx"), dir.path().join("on.xlsx"));
    let mut failed = Vec::new();
    for path in paths {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let excel = with_format_codes(&path);
        let mut book = zcel_io::load(&path).unwrap().book;
        let set = book.pivot_tables()[0].clone();
        book.arrange_pivot(0, |p| {
            for f in &mut p.fields {
                (f.sort, f.label_filter, f.value_filter) = (None, None, None);
                f.functions = Default::default();
                (f.page_break, f.new_items) = (false, false);
            }
        });
        book.refresh_pivot(0).unwrap();
        zcel_io::save_as(&book, book.first_sheet(), &off, Some(&path)).unwrap();
        let plain = with_format_codes(&off);
        for gone in [
            "sortType",
            "autoSortScope",
            "<filters",
            "measureFilter",
            "avgSubtotal",
            "t=\"sum\"",
            "insertPageBreak",
            "includeNewItems",
        ] {
            assert!(!plain.contains(gone), "{file}: {gone} is left");
        }
        let mut book = zcel_io::load(&off).unwrap().book;
        book.arrange_pivot(0, |p| {
            for (f, was) in p.fields.iter_mut().zip(&set.fields) {
                f.sort.clone_from(&was.sort);
                f.label_filter.clone_from(&was.label_filter);
                f.value_filter.clone_from(&was.value_filter);
                f.functions = was.functions;
                (f.page_break, f.new_items) = (was.page_break, was.new_items);
            }
        });
        book.refresh_pivot(0).unwrap();
        zcel_io::save_as(&book, book.first_sheet(), &on, Some(&off)).unwrap();
        let ours = with_format_codes(&on);
        for name in ["pivotFields", "filters", "rowItems", "colItems"] {
            let (o, e) = (element_of(&ours, name), element_of(&excel, name));
            if o != e {
                failed.push(format!("{file}: {name}\n  zcel:  {o:?}\n  excel: {e:?}"));
            }
        }
        let several = |xml| attribute_of(xml, "pivotTableDefinition", "multipleFieldFilters");
        assert_eq!(several(&ours), several(&excel), "{file}");
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The element `name` of an XML part, as written: the first one, from its
/// start tag to its end (or the start tag alone, when it is empty).
fn element_of(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let start = xml.match_indices(&open).map(|(at, _)| at).find(|at| {
        matches!(
            xml.as_bytes().get(at + open.len()),
            Some(b' ' | b'>' | b'/')
        )
    })?;
    let tag_end = start + xml[start..].find('>')? + 1;
    if xml[..tag_end].ends_with("/>") {
        return Some(xml[start..tag_end].to_owned());
    }
    let close = format!("</{name}>");
    let end = tag_end + xml[tag_end..].find(&close)? + close.len();
    Some(xml[start..end].to_owned())
}

/// The attribute `key` of the first `name` element in `xml`.
fn attribute_of(xml: &str, name: &str, key: &str) -> Option<String> {
    let element = element_of(xml, name)?;
    let tag = &element[..element.find('>')?];
    let pattern = format!(" {key}=\"");
    let at = tag.find(&pattern)? + pattern.len();
    Some(tag[at..at + tag[at..].find('"')?].to_owned())
}

/// A saved table definition with each value field's own number format
/// (`numFmtId` 164 up, which the stylesheet defines and a save may
/// number otherwise) named by its code in the file's stylesheet.
fn with_format_codes(path: &Path) -> String {
    let table = part_text(path, "xl/pivotTables/pivotTable1.xml");
    let styles = part_text(path, "xl/styles.xml");
    let mut out = String::new();
    let mut rest = table.as_str();
    while let Some(at) = rest.find(r#" numFmtId=""#) {
        let start = at + r#" numFmtId=""#.len();
        let end = start + rest[start..].find('"').unwrap();
        let id: u32 = rest[start..end].parse().unwrap();
        out.push_str(&rest[..at]);
        if id >= 164 {
            let code = attribute_of(
                &styles[styles.find(&format!(r#"<numFmt numFmtId="{id}""#)).unwrap()..],
                "numFmt",
                "formatCode",
            )
            .unwrap();
            out.push_str(&format!(r#" numFmt="{code}""#));
        } else {
            out.push_str(&rest[at..=end]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The parts of a table definition a save writes from zcel's layout.
const TABLE_PARTS: [&str; 7] = [
    "pivotFields",
    "rowFields",
    "rowItems",
    "colFields",
    "colItems",
    "pageFields",
    "dataFields",
];

/// The attributes of a table definition's root and location a layout
/// sets.
const LAYOUT_KEYS: [(&str, &str); 9] = [
    ("location", "ref"),
    ("location", "firstDataRow"),
    ("location", "firstDataCol"),
    ("pivotTableDefinition", "compact"),
    ("pivotTableDefinition", "compactData"),
    ("pivotTableDefinition", "outline"),
    ("pivotTableDefinition", "outlineData"),
    ("pivotTableDefinition", "dataOnRows"),
    ("pivotTableDefinition", "dataPosition"),
];

/// A saved cache: each field's definition as written, and each record's
/// values, those named by their place in a field's list given as listed.
fn cache_of(path: &Path) -> (Vec<String>, Vec<Vec<String>>) {
    let definition = part_text(path, "xl/pivotCache/pivotCacheDefinition1.xml");
    let fields: Vec<String> = definition
        .split("<cacheField ")
        .skip(1)
        .map(|f| {
            // A calculated field's has no children.
            let tag = &f[..f.find('>').unwrap()];
            let end = if tag.ends_with('/') {
                tag.len()
            } else {
                f.find("</cacheField>").unwrap()
            };
            format!("<cacheField {}", &f[..end])
        })
        .collect();
    // The values a field lists, each as written.
    let lists: Vec<Vec<String>> = fields
        .iter()
        .map(|f| {
            f.split('<')
                .skip(1)
                .filter(|v| {
                    ["s ", "n ", "d ", "b ", "e ", "m"]
                        .iter()
                        .any(|k| v.starts_with(k))
                })
                .map(|v| format!("<{v}"))
                .collect()
        })
        .collect();
    let records = part_text(path, "xl/pivotCache/pivotCacheRecords1.xml");
    let records = records
        .split("<r>")
        .skip(1)
        .map(|r| {
            r[..r.find("</r>").unwrap()]
                .split('<')
                .skip(1)
                .enumerate()
                .map(|(i, v)| match v.strip_prefix("x v=\"") {
                    Some(at) => {
                        lists[i][at[..at.find('"').unwrap()].parse::<usize>().unwrap()].clone()
                    }
                    None => format!("<{v}"),
                })
                .collect()
        })
        .collect();
    (fields, records)
}

/// A table zcel saves where Excel saved one (`excel`), compared part for
/// part: the definition's fields, lines, columns, filters and values, the
/// attributes its layout sets, and the cache's fields and records.
/// Says what differs.
fn table_differences(ours: &Path, excel: &Path) -> Vec<String> {
    let (ours_table, excel_table) = (with_format_codes(ours), with_format_codes(excel));
    let mut out = Vec::new();
    for name in TABLE_PARTS {
        let (o, e) = (
            element_of(&ours_table, name),
            element_of(&excel_table, name),
        );
        if o != e {
            out.push(format!("{name}:\n  zcel:  {o:?}\n  excel: {e:?}"));
        }
    }
    for (name, key) in LAYOUT_KEYS {
        let (o, e) = (
            attribute_of(&ours_table, name, key),
            attribute_of(&excel_table, name, key),
        );
        if o != e {
            out.push(format!("{name} {key}: zcel {o:?}, excel {e:?}"));
        }
    }
    // The cache: each field Excel lists the values of is listed alike
    // (Excel also stops listing a field no table uses, which zcel leaves
    // listed), and every record holds the same values.
    let (ours_cache, excel_cache) = (cache_of(ours), cache_of(excel));
    for (field, (o, e)) in ours_cache.0.iter().zip(&excel_cache.0).enumerate() {
        if o != e && !e.ends_with("<sharedItems/>") {
            out.push(format!("cacheField {field}:\n  zcel:  {o}\n  excel: {e}"));
        }
    }
    if ours_cache.1 != excel_cache.1 {
        out.push("the records differ".to_owned());
    }
    out
}

/// The corpus table arranged in zcel as Excel arranged it for each file:
/// value fields with number formats and captions, a field and items with
/// names of their own, moved about and laid out in the tabular form; a
/// filter set to one of a column of numbers no table had used as a field;
/// and that column down the rows. zcel's save says what Excel's does,
/// part for part: each field with its caption, its items (by their names
/// and in Excel's order) and its form, every line and column, each value
/// field's caption and number format, and the cache listing the column's
/// values with its records naming them so. Reopened, zcel shows Excel's
/// grid without refreshing.
#[test]
fn rearranged_tables_are_saved_with_their_formats_captions_and_items_as_excel_saves_them() {
    type Arrange = fn(&mut zcel_core::PivotTable);
    let cases: [(&str, PathBuf, Arrange); 3] = [
        (
            "captions-moved",
            fixtures().join("pivot-captions.xlsx"),
            |p| {
                p.rows = vec![2, 0];
                p.cols = vec![1];
                p.set_layout(PivotLayout::Tabular);
            },
        ),
        ("filter-number", corpus("pivot.xlsx"), |p| {
            p.rows = vec![0];
            p.filters = vec![(4, Some("7".to_owned()))];
        }),
        ("units-rows", corpus("pivot.xlsx"), |p| {
            p.rows = vec![4];
            p.cols = vec![0];
        }),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (name, source, arrange) in cases {
        let excel = fixtures().join(format!("pivot-{name}.xlsx"));
        let mut book = zcel_io::load(&source).unwrap().book;
        book.arrange_pivot(0, arrange);
        assert!(book.pivot_tables()[0].rearranged, "{name}");
        book.refresh_pivot(0).unwrap();
        let ours = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
        for difference in table_differences(&ours, &excel) {
            failed.push(format!("{name}: {difference}"));
        }
        // The value fields' formats are the stylesheet's, by code.
        let table = part_text(&ours, "xl/pivotTables/pivotTable1.xml");
        let styles = part_text(&ours, "xl/styles.xml");
        for (field, code) in [("Total Amount", None), ("Units sold", Some("0.0"))] {
            let Some(at) = table.find(&format!(r#"<dataField name="{field}""#)) else {
                continue;
            };
            let id = attribute_of(&table[at..], "dataField", "numFmtId").unwrap();
            if let Some(code) = code {
                let format = format!(r#"<numFmt numFmtId="{id}" formatCode="{code}"/>"#);
                assert!(styles.contains(&format), "{name}: {field} {id}: {styles}");
            } else {
                assert_eq!(id, "4", "{name}: {field}");
            }
        }
        // Reopened, the table is Excel's without a refresh.
        let again = zcel_io::load(&ours).unwrap().book;
        let excel_book = zcel_io::load(&excel).unwrap().book;
        assert_eq!(shown(&again, 0), shown(&excel_book, 0), "{name}");
        let (pivot, excel_pivot) = (&again.pivot_tables()[0], &excel_book.pivot_tables()[0]);
        assert_eq!(
            (&pivot.lines, &pivot.columns),
            (&excel_pivot.lines, &excel_pivot.columns),
            "{name}"
        );
        // The value fields' formats by code: the stylesheet zcel writes
        // may number its own formats otherwise.
        let values = |p: &zcel_core::PivotTable| -> Vec<(usize, String, Option<String>)> {
            p.data
                .iter()
                .map(|d| {
                    let code = d.num_fmt.as_ref().and_then(|f| f.code.clone());
                    (d.field, d.name.clone(), code)
                })
                .collect()
        };
        assert_eq!(values(pivot), values(excel_pivot), "{name}");
        assert_eq!(pivot.filters, excel_pivot.filters, "{name}");
        type Captions = Vec<(Option<String>, Vec<(String, String)>)>;
        let captions = |p: &zcel_core::PivotTable| -> Captions {
            p.fields
                .iter()
                .map(|f| (f.caption.clone(), f.item_names.clone()))
                .collect()
        };
        assert_eq!(captions(pivot), captions(excel_pivot), "{name}");
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The corpus table given in zcel what Excel gave it for each file: a
/// filter letting all but one item through, values shown as a share of
/// an item and of the parent row, a calculated field, one naming another,
/// calculated items
/// (one naming another, one of the column field); and Excel's grouped
/// tables ungrouped and grouped again in zcel as Excel grouped them.
/// zcel's save says what Excel's does, part for part, the cache's grouped
/// and calculated fields and its calculated items among them.
#[test]
fn filters_shown_values_groups_and_calculated_fields_are_saved_as_excel_saves_them() {
    use zcel_core::{BaseItem, DateUnit, Grouping, ShowAs};
    type Arrange = fn(&mut Book);
    let cases: [(&str, PathBuf, Arrange); 11] = [
        ("filter-multi", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| {
                p.rows = vec![0];
                p.filters = vec![(1, None)];
                p.fields[1].multiple = true;
                p.fields[1].hidden = vec!["Figs".to_owned()];
            });
        }),
        ("show-of", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| {
                p.data[0].set_show_as(ShowAs::Percent, 2, BaseItem::Item(0))
            });
        }),
        ("show-parent-row", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| {
                p.data[0].set_show_as(ShowAs::PercentOfParentRow, 0, BaseItem::default());
            });
        }),
        ("calc-field", corpus("pivot.xlsx"), |b| {
            b.add_calculated_field(0, "Profit", "=Amount-Units*5")
                .unwrap();
        }),
        ("calc-nested", corpus("pivot.xlsx"), |b| {
            let profit = b
                .add_calculated_field(0, "Profit", "=Amount-Units*5")
                .unwrap();
            b.add_calculated_field(0, "Margin", "=Profit/Amount")
                .unwrap();
            // Excel's Insert Calculated Field adds Profit to the values
            // only when asked; Margin is summed.
            b.arrange_pivot(0, |p| p.data.retain(|d| d.field != profit));
        }),
        ("calc-item", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| p.rows = vec![1]);
            b.add_calculated_item(0, 1, "Orchard", "=Apples+Pears")
                .unwrap();
        }),
        ("calc-item-formula", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| p.rows = vec![1]);
            b.add_calculated_item(0, 1, "Mix", "=Apples*2-Figs/2")
                .unwrap();
            b.add_calculated_item(0, 1, "Half", "=Mix/2").unwrap();
        }),
        ("calc-item-cols", corpus("pivot.xlsx"), |b| {
            b.arrange_pivot(0, |p| p.rows = vec![1]);
            b.add_calculated_item(0, 2, "Growth", "=Q2-Q1").unwrap();
        }),
        (
            "group-number",
            fixtures().join("pivot-group-number.xlsx"),
            |b| {
                b.ungroup_pivot_field(0, 4).unwrap();
                let grouping = Grouping::Numbers {
                    start: Some(1.),
                    end: Some(12.),
                    by: 4.,
                };
                b.group_pivot_field(0, 4, &grouping).unwrap();
            },
        ),
        (
            "group-quarters",
            fixtures().join("pivot-group-quarters.xlsx"),
            |b| {
                b.ungroup_pivot_field(0, 6).unwrap();
                let grouping = Grouping::Dates {
                    units: vec![DateUnit::Quarters, DateUnit::Years],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(0, 5, &grouping).unwrap();
            },
        ),
        (
            "group-items",
            fixtures().join("pivot-group-items.xlsx"),
            |b| {
                b.ungroup_pivot_field(0, 6).unwrap();
                let picked = vec!["Apples".to_owned(), "Pears".to_owned()];
                b.group_pivot_field(0, 1, &Grouping::Items(picked)).unwrap();
            },
        ),
    ];
    saved_as_excel_saves(&cases);
}

/// Excel's tables with their groups made by hand taken away and made
/// again in zcel from the labels Excel grouped, or made step by step on
/// the table Excel left with none: one group, a second, a name typed over
/// the first, a third; a group ungrouped; an item of a group grouped with
/// one outside it; groups grouped again; under three fields, cities and
/// then labels of the middle field each a city on its own; across the
/// top; an inner field.
/// zcel's save says what Excel's does, the cache's `fieldGroup` (`par`,
/// `discretePr`, `groupItems` in Excel's order) and the items' own names
/// among it.
#[test]
fn groups_made_by_hand_are_saved_as_excel_saves_them() {
    type Arrange = fn(&mut Book);
    fn group(b: &mut Book, field: usize, items: &[&str]) {
        let picks: Vec<(usize, String)> = items.iter().map(|i| (field, (*i).to_owned())).collect();
        b.group_pivot_items(0, &picks).unwrap();
    }
    fn ungroup(b: &mut Book, field: usize, items: &[&str]) {
        let picks: Vec<(usize, String)> = items.iter().map(|i| (field, (*i).to_owned())).collect();
        assert!(b.ungroup_pivot_items(0, &picks).unwrap());
    }
    let plain = || fixtures().join("pivot-hand-ungroup-all.xlsx");
    let levels = || fixtures().join("pivot-hand-levels.xlsx");
    let cases: [(&str, PathBuf, Arrange); 12] = [
        ("hand-one", plain(), |b| group(b, 1, &["Lyon", "Nice"])),
        ("hand-two", plain(), |b| {
            group(b, 1, &["Lyon", "Nice"]);
            group(b, 1, &["Oslo", "Bern"]);
        }),
        ("hand-rename", fixtures().join("pivot-hand-two.xlsx"), |b| {
            b.rename_pivot_item(0, 5, "Group1", "Coast").unwrap();
        }),
        (
            "hand-third",
            fixtures().join("pivot-hand-rename.xlsx"),
            |b| {
                group(b, 1, &["Kiel", "Riga"]);
            },
        ),
        (
            "hand-ungroup",
            fixtures().join("pivot-hand-two.xlsx"),
            |b| {
                ungroup(b, 5, &["Group1"]);
            },
        ),
        ("hand-partial", plain(), |b| {
            group(b, 1, &["Lyon", "Nice", "Kiel"]);
            group(b, 1, &["Nice", "Oslo"]);
        }),
        ("hand-again", fixtures().join("pivot-hand-two.xlsx"), |b| {
            group(b, 5, &["Group1", "Group2"]);
        }),
        ("hand-cols", fixtures().join("pivot-hand-cols.xlsx"), |b| {
            ungroup(b, 5, &["Group1"]);
            group(b, 1, &["Bern", "Riga"]);
        }),
        (
            "hand-inner",
            fixtures().join("pivot-hand-inner.xlsx"),
            |b| {
                ungroup(b, 5, &["Group1"]);
                group(b, 1, &["Oslo", "Kiel"]);
            },
        ),
        ("hand-levels", plain(), |b| {
            group(b, 1, &["Lyon", "Nice"]);
            group(b, 5, &["Group1", "Kiel"]);
        }),
        ("hand-levels-apart", levels(), |b| {
            group(b, 1, &["Lyon", "Oslo"]);
        }),
        ("hand-levels-singles", levels(), |b| {
            group(b, 5, &["Kiel", "Oslo"]);
        }),
    ];
    saved_as_excel_saves(&cases);
    // The last group ungrouped leaves the table Excel left.
    let mut book = zcel_io::load(&fixtures().join("pivot-hand-ungroup.xlsx"))
        .unwrap()
        .book;
    ungroup(&mut book, 5, &["Group2"]);
    book.refresh_pivot(0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ours = dir.path().join("ungroup-all.xlsx");
    let source = fixtures().join("pivot-hand-ungroup.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
    let differences = table_differences(&ours, &plain());
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    let cache = part_text(&ours, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(!cache.contains("fieldGroup"), "{cache}");
    let again = zcel_io::load(&ours).unwrap().book;
    assert_eq!(
        shown(&again, 0),
        shown(&zcel_io::load(&plain()).unwrap().book, 0)
    );
}

/// A saved table definition: its name and the parts of it compared.
type SavedTable = (String, Vec<Option<String>>);

/// The table definitions (each by its name) and the cache of a saved
/// file: each table's fields, rows, columns and values, and the cache's
/// field names.
fn shared_cache_parts(path: &Path) -> (Vec<SavedTable>, Vec<String>) {
    let file = std::fs::File::open(path).unwrap();
    let mut names: Vec<String> = zip::ZipArchive::new(file)
        .unwrap()
        .file_names()
        .filter_map(|n| Some(n.ok()?.into_owned()))
        .filter(|n| n.starts_with("xl/pivotTables/pivotTable"))
        .collect();
    names.sort();
    let mut tables: Vec<(String, Vec<Option<String>>)> = names
        .iter()
        .map(|part| {
            let xml = part_text(path, part);
            let name = attribute_of(&xml, "pivotTableDefinition", "name").unwrap();
            let count = attribute_of(&xml, "pivotFields", "count");
            let fields = xml.matches("<pivotField ").count() + xml.matches("<pivotField>").count();
            let mut parts = vec![count, Some(fields.to_string())];
            parts.extend(
                ["rowFields", "colFields", "pageFields", "dataFields"].map(|e| element_of(&xml, e)),
            );
            (name, parts)
        })
        .collect();
    tables.sort();
    let cache = part_text(path, "xl/pivotCache/pivotCacheDefinition1.xml");
    let fields = cache
        .split("<cacheField name=\"")
        .skip(1)
        .map(|f| f[..f.find('"').unwrap()].to_owned())
        .collect();
    (tables, fields)
}

/// Two tables reading one cache, as Excel makes them: a field added to
/// the cache or taken from it in one (a group made by hand and taken
/// apart, dates grouped, numbers grouped in place, a calculated field and
/// a calculated item) is every table's in zcel's save as in Excel's, each
/// definition listing a field for each of the cache's, the fields on its
/// rows where Excel put them. Reopened, both tables show Excel's grids.
#[test]
fn a_shared_cache_is_changed_for_every_table_that_reads_it() {
    use zcel_core::{DateUnit, Grouping};
    type Change = fn(&mut Book);
    let plain = fixtures().join("pivot-shared-plain.xlsx");
    let cases: [(&str, PathBuf, Change); 6] = [
        ("hand", plain.clone(), |b| {
            let picks = [(1, "Lyon".to_owned()), (1, "Nice".to_owned())];
            b.group_pivot_items(0, &picks).unwrap();
        }),
        (
            "city2-ungrouped",
            fixtures().join("pivot-shared-city2.xlsx"),
            |b| {
                assert!(
                    b.ungroup_pivot_items(0, &[(5, "Group1".to_owned())])
                        .unwrap()
                );
            },
        ),
        ("calc", plain.clone(), |b| {
            let twice = b.add_calculated_field(0, "Twice", "=Amount*2").unwrap();
            assert_eq!(twice, 5);
        }),
        ("calcitem", plain.clone(), |b| {
            b.add_calculated_item(0, 1, "Both", "=Lyon+Nice").unwrap();
        }),
        (
            "dates",
            fixtures().join("pivot-shared-dates-plain.xlsx"),
            |b| {
                let by = Grouping::Dates {
                    units: vec![DateUnit::Months, DateUnit::Years],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(0, 4, &by).unwrap();
            },
        ),
        (
            "numbers",
            fixtures().join("pivot-shared-numbers-plain.xlsx"),
            |b| {
                let by = Grouping::Numbers {
                    start: Some(0.),
                    end: None,
                    by: 5.,
                };
                b.group_pivot_field(1, 3, &by).unwrap();
            },
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (name, source, change) in cases {
        let excel = fixtures().join(format!("pivot-shared-{name}.xlsx"));
        let mut book = zcel_io::load(&source).unwrap().book;
        // Sales first, then Other.
        let tables: Vec<&str> = book
            .pivot_tables()
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(tables, ["Sales", "Other"], "{name}");
        assert_eq!(book.pivots_sharing_cache(0), [1], "{name}");
        change(&mut book);
        for index in 0..2 {
            book.refresh_pivot(index).unwrap();
        }
        let ours = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
        let (ours_tables, ours_cache) = shared_cache_parts(&ours);
        let (excel_tables, excel_cache) = shared_cache_parts(&excel);
        for (table, parts) in &ours_tables {
            // A field for each of the cache's.
            let count = ours_cache.len().to_string();
            if parts[0].as_deref() != Some(&count) || parts[1].as_deref() != Some(&count) {
                failed.push(format!("{name}: {table} lists {parts:?} of {count} fields"));
            }
        }
        if ours_tables != excel_tables || ours_cache != excel_cache {
            failed.push(format!(
                "{name}:\n  zcel:  {ours_tables:?} {ours_cache:?}\n  excel: {excel_tables:?} {excel_cache:?}"
            ));
        }
        let again = zcel_io::load(&ours).unwrap().book;
        let excel_book = zcel_io::load(&excel).unwrap().book;
        for index in 0..2 {
            if shown(&again, index) != shown(&excel_book, index) {
                failed.push(format!(
                    "{name}: table {index}\n  zcel:  {:?}\n  excel: {:?}",
                    shown(&again, index),
                    shown(&excel_book, index)
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Excel's table with a format on a group's label (Region2's Group1),
/// which names its field by its index, after the fields of grouped dates
/// (`pivot-format-shifted.xlsx`): the dates ungrouped in zcel move Region2
/// down two places, and the saved format names it there; the group taken
/// apart then takes the format with its field.
#[test]
fn a_format_names_its_field_where_fields_taken_away_moved_it() {
    let source = fixtures().join("pivot-format-shifted.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let reference = |book: &Book| {
        let pivot = &book.pivot_tables()[0];
        pivot
            .formats
            .iter()
            .flat_map(|f| &f.areas)
            .flat_map(|a| &a.references)
            .map(|r| (r.dim, r.items.clone()))
            .collect::<Vec<_>>()
    };
    let group1 = vec!["Group1".to_owned()];
    assert_eq!(book.pivot_tables()[0].fields[7].name, "Region2");
    assert_eq!(
        reference(&book),
        [(zcel_core::PivotDim::Field(7), group1.clone())]
    );
    book.ungroup_pivot_field(0, 5).unwrap();
    book.refresh_pivot(0).unwrap();
    assert_eq!(book.pivot_tables()[0].fields[5].name, "Region2");
    assert_eq!(
        reference(&book),
        [(zcel_core::PivotDim::Field(5), group1.clone())]
    );
    let dir = tempfile::tempdir().unwrap();
    let ours = dir.path().join("shifted.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
    let table = part_text(&ours, "xl/pivotTables/pivotTable1.xml");
    let formats = element_of(&table, "formats").unwrap();
    assert!(
        formats.contains(r#"<reference field="5" count="1"><x v="1"/></reference>"#),
        "{formats}"
    );
    assert_eq!(
        attribute_of(&table, "pivotFields", "count").as_deref(),
        Some("6")
    );
    let again = zcel_io::load(&ours).unwrap().book;
    assert_eq!(reference(&again), [(zcel_core::PivotDim::Field(5), group1)]);
    // The group taken apart takes Region2, and the format with it.
    book.ungroup_pivot_items(0, &[(5, "Group1".to_owned())])
        .unwrap();
    book.refresh_pivot(0).unwrap();
    assert!(book.pivot_tables()[0].formats.is_empty());
    zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
    let table = part_text(&ours, "xl/pivotTables/pivotTable1.xml");
    assert!(element_of(&table, "formats").is_none(), "{table}");
}

/// A table Excel saved, by name, the file to start from and what zcel
/// does to its table to get there.
type SavedCase = (&'static str, PathBuf, fn(&mut Book));

/// Each of `cases`, a name, a file and a change: the file's first pivot
/// table changed so in zcel, refreshed and saved, says what Excel's
/// `pivot-{name}.xlsx` says, part for part, in the file's own cache and
/// in one zcel writes whole, and reopened shows what Excel's shows.
fn saved_as_excel_saves(cases: &[SavedCase]) {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (name, source, arrange) in cases {
        let (name, arrange) = (*name, *arrange);
        let excel = fixtures().join(format!("pivot-{name}.xlsx"));
        let mut book = zcel_io::load(source).unwrap().book;
        arrange(&mut book);
        assert!(book.pivot_tables()[0].rearranged, "{name}");
        book.refresh_pivot(0).unwrap();
        let ours = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &ours, Some(source)).unwrap();
        for difference in table_differences(&ours, &excel) {
            failed.push(format!("{name}: {difference}"));
        }
        // The cache's fields: groups and calculated fields as Excel wrote
        // them.
        let cache_text = |path: &Path| {
            let file = std::fs::File::open(path).unwrap();
            let names: Vec<String> = zip::ZipArchive::new(file)
                .unwrap()
                .file_names()
                .filter_map(|n| Some(n.ok()?.into_owned()))
                .collect();
            let part = names
                .iter()
                .find(|n| n.starts_with("xl/pivotCache/pivotCacheDefinition"))
                .unwrap();
            part_text(path, part)
        };
        let fields = |path: &Path| {
            let cache = cache_text(path);
            let all = element_of(&cache, "cacheFields").unwrap_or_default();
            all.split("<cacheField ")
                .skip(1)
                .filter(|f| f.contains("<fieldGroup") || f.contains("formula="))
                .map(|f| {
                    // The dates' own values and kinds are Excel's to list.
                    f.find("<fieldGroup").map_or(f, |at| &f[at..]).to_owned()
                })
                .collect::<Vec<String>>()
        };
        if fields(&ours) != fields(&excel) {
            failed.push(format!(
                "{name}: cache fields\n  zcel:  {:?}\n  excel: {:?}",
                fields(&ours),
                fields(&excel)
            ));
        }
        // The calculated items, each naming its field and place.
        let items = |path: &Path| element_of(&cache_text(path), "calculatedItems");
        if items(&ours) != items(&excel) {
            failed.push(format!(
                "{name}: calculated items\n  zcel:  {:?}\n  excel: {:?}",
                items(&ours),
                items(&excel)
            ));
        }
        // And in a cache zcel writes whole, as for a table it made.
        let mut made = book.clone();
        made.arrange_pivot(0, |p| (p.part, p.cache_part) = (None, None));
        let fresh = dir.path().join(format!("{name}-made.xlsx"));
        zcel_io::save_as(&made, made.first_sheet(), &fresh, Some(source)).unwrap();
        let fresh_fields: Vec<String> = fields(&fresh);
        if fresh_fields != fields(&excel) {
            failed.push(format!(
                "{name}: cache fields written whole\n  zcel:  {fresh_fields:?}\n  excel: {:?}",
                fields(&excel)
            ));
        }
        let fresh_items = items(&fresh);
        if fresh_items != items(&excel) {
            failed.push(format!(
                "{name}: calculated items written whole\n  zcel:  {fresh_items:?}\n  excel: {:?}",
                items(&excel)
            ));
        }
        // Reopened, the table is Excel's without a refresh.
        let again = zcel_io::load(&ours).unwrap().book;
        let excel_book = zcel_io::load(&excel).unwrap().book;
        assert_eq!(shown(&again, 0), shown(&excel_book, 0), "{name}");
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Excel's calculated field and items changed and taken away in zcel are
/// saved so: reopened, the file has the new formulas and not the ones
/// taken away, and shows what zcel worked out.
#[test]
fn calculated_fields_and_items_changed_or_taken_away_are_saved_so() {
    let dir = tempfile::tempdir().unwrap();
    let round = |file: &str, change: &dyn Fn(&mut Book)| {
        let source = fixtures().join(file);
        let mut book = zcel_io::load(&source).unwrap().book;
        change(&mut book);
        book.refresh_pivot(0).unwrap();
        let ours = dir.path().join(file);
        zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&source)).unwrap();
        let again = zcel_io::load(&ours).unwrap().book;
        assert_eq!(shown(&again, 0), shown(&book, 0), "{file}");
        again
    };
    let field = |b: &Book, name: &str| {
        b.pivot_tables()[0]
            .fields
            .iter()
            .position(|f| f.name == name)
    };
    let again = round("pivot-calc-field.xlsx", &|b| {
        let profit = field(b, "Profit").unwrap();
        b.change_calculated_field(0, profit, "=Amount*2-Units")
            .unwrap();
    });
    let profit = field(&again, "Profit").unwrap();
    assert_eq!(
        again.pivot_tables()[0].fields[profit].formula.as_deref(),
        Some("Amount*2-Units")
    );
    let again = round("pivot-calc-nested.xlsx", &|b| {
        let margin = field(b, "Margin").unwrap();
        b.remove_calculated_field(0, margin).unwrap();
    });
    assert_eq!(field(&again, "Margin"), None);
    let again = round("pivot-calc-item-formula.xlsx", &|b| {
        b.change_calculated_item(0, 1, "Mix", "=Apples*3").unwrap();
        b.remove_calculated_item(0, 1, "Half").unwrap();
    });
    let items: Vec<(String, String)> = again.pivot_tables()[0].fields[1]
        .calculated_items
        .iter()
        .map(|c| (c.name.clone(), c.formula.clone()))
        .collect();
    assert_eq!(items, [("Mix".to_owned(), "Product[Apples]*3".to_owned())]);
}

/// Every table Excel arranged and refreshed, refreshed by zcel and saved,
/// once into Excel's own definition and once written afresh as a table
/// whose fields were moved is: either way its lines and columns are
/// written as Excel wrote them, item for item, groups that lack some
/// items among them, and written afresh each field (its items, its
/// caption, its form) and each value field is as Excel wrote it too.
#[test]
fn a_refreshed_tables_lines_and_fields_are_saved_as_excel_wrote_them() {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pivot-")
                && p.extension().is_some_and(|x| x == "xlsx")
        })
        .collect();
    // Excel lists the items of a field that was taken off the table;
    // zcel, writing the table afresh, does not.
    paths.retain(|p| !p.ends_with("pivot-charts-changed.xlsx"));
    paths.sort();
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for path in paths {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let excel_table = with_format_codes(&path);
        for afresh in [false, true] {
            let mut book = zcel_io::load(&path).unwrap().book;
            book.refresh_pivot(0).unwrap();
            if afresh {
                book.arrange_pivot(0, |p| p.rearranged = true);
            }
            let ours = dir.path().join(format!("{afresh}-{file}"));
            zcel_io::save_as(&book, book.first_sheet(), &ours, Some(&path)).unwrap();
            let table = with_format_codes(&ours);
            let parts: &[&str] = if afresh {
                &TABLE_PARTS
            } else {
                &["rowItems", "colItems"]
            };
            for name in parts {
                let (o, e) = (element_of(&table, name), element_of(&excel_table, name));
                if o != e {
                    failed.push(format!(
                        "{file} (afresh {afresh}): {name}\n  zcel:  {o:?}\n  excel: {e:?}"
                    ));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

fn sales() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, text) in [
        ("A1", "Month"),
        ("B1", "North"),
        ("C1", "South"),
        ("A2", "Jan"),
        ("B2", "10"),
        ("C2", "30"),
        ("A3", "Feb"),
        ("B3", "40"),
        ("C3", "-5"),
        ("A4", "Mar"),
        ("B4", "25"),
        ("C4", "15"),
    ] {
        book.set_input(sheet, at(cell), text).unwrap();
    }
    book
}

fn sum_of_units() -> zcel_core::DataField {
    zcel_core::DataField {
        field: 4,
        name: "Sum of Units".to_owned(),
        function: zcel_core::Aggregate::Sum,
        num_fmt: None,
        ..Default::default()
    }
}

fn anchor(row: u32) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(4, 0, row, 0),
        to: Marker::new(11, 0, row + 15, 0),
        follows: Follows::MoveAndSize,
        size: None,
    }
}

/// Writes the files Excel is to open: charts, threads and pivot tables.
/// A note changed or deleted on a sheet with a header picture leaves the
/// picture's drawing, and the image it shows, in the file and bound in.
#[test]
fn header_pictures_outlive_the_notes_beside_them() {
    let source = fixtures().join("header-picture.xlsx");
    let dir = tempfile::tempdir().unwrap();
    for keep in [true, false] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Report").unwrap();
        let note = keep.then(|| Note::new("New note", Some("Cy")));
        book.set_note(s, at("B2"), note);
        let out = dir.path().join("out.xlsx");
        zcel_io::save_as(&book, s, &out, Some(&source)).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        let sheet = read("xl/worksheets/sheet1.xml");
        let rels = read("xl/worksheets/_rels/sheet1.xml.rels");
        let hf_rels = read("xl/drawings/_rels/vmlDrawing2.vml.rels");
        assert!(hf_rels.contains("../media/image1.png"), "{hf_rels}");
        assert!(zip.by_name("xl/media/image1.png").is_ok());
        let id = sheet
            .split("<legacyDrawingHF r:id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("no legacyDrawingHF in {sheet}"));
        assert!(
            rels.contains(&format!("Id=\"{id}\"")) && rels.contains("../drawings/vmlDrawing2.vml"),
            "{rels}"
        );
        assert_eq!(sheet.contains("<legacyDrawing "), keep, "{sheet}");
        let again = zcel_io::load(&out).unwrap().book;
        let s = again.sheet_by_name("Report").unwrap();
        assert_eq!(again.note_at(s, at("B2")).is_some(), keep);
    }
}

/// The text of a part of the package at `path`.
fn part_text(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    text
}

/// The parts a part's relationships point at, by relationship id, each
/// resolved from the part's directory.
fn related(path: &Path, part: &str) -> Vec<(String, String)> {
    let (dir, file) = part.rsplit_once('/').unwrap();
    let rels = part_text(path, &format!("{dir}/_rels/{file}.rels"));
    rels.split("<Relationship ")
        .skip(1)
        .map(|r| {
            let attr = |key: &str| {
                r.split(&format!("{key}=\""))
                    .nth(1)
                    .and_then(|v| v.split('"').next())
                    .unwrap()
                    .to_owned()
            };
            let target = attr("Target");
            let mut at: Vec<&str> = dir.split('/').collect();
            for step in target.split('/') {
                match step {
                    ".." => {
                        at.pop();
                    }
                    step => at.push(step),
                }
            }
            (attr("Id"), at.join("/").trim_start_matches('/').to_owned())
        })
        .collect()
}

/// The drawing part of the sheet named `name`.
fn drawing_of(path: &Path, name: &str) -> String {
    let workbook = part_text(path, "xl/workbook.xml");
    let rid = workbook
        .split(&format!("<sheet name=\"{name}\""))
        .nth(1)
        .and_then(|rest| rest.split("r:id=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no sheet {name}"))
        .to_owned();
    let sheet = related(path, "xl/workbook.xml")
        .into_iter()
        .find(|(id, _)| *id == rid)
        .unwrap()
        .1;
    related(path, &sheet)
        .into_iter()
        .find(|(_, part)| part.starts_with("xl/drawings/drawing"))
        .unwrap_or_else(|| panic!("{name} has no drawing"))
        .1
}

/// The formulas of a chart drawing.
fn chart_formulas(drawing: &zcel_core::Drawing) -> Vec<String> {
    match &drawing.kind {
        DrawingKind::Chart(chart) => chart
            .all_series()
            .flat_map(|s| [&s.name, &s.categories, &s.values])
            .filter_map(|s| s.as_ref()?.formula.clone())
            .collect(),
        other => panic!("not a chart: {other:?}"),
    }
}

/// A copy of Excel's sheet takes its charts, shape and picture along, in
/// a drawing part of its own with charts of its own, which read the copy
/// where the original's read the original, as Excel's copy does; the
/// original's parts stay as Excel wrote them. Saved again, it still has
/// them.
#[test]
fn a_copied_sheet_takes_its_charts_shapes_and_pictures_along() {
    let source = fixtures().join("sheet-copy.xlsx");
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.sheet_by_name("Data").unwrap();
    let copy = book.duplicate_sheet(data).unwrap();
    assert_eq!(book.sheet_name(copy), "Data (2)");
    let out = dir.path().join("copied.xlsx");
    zcel_io::save_as(&book, data, &out, Some(&source)).unwrap();

    // The original's drawing and charts are as Excel wrote them.
    let theirs = drawing_of(&out, "Data");
    assert_eq!(theirs, drawing_of(&source, "Data"));
    assert_eq!(part_text(&out, &theirs), part_text(&source, &theirs));
    let their_parts = related(&out, &theirs);
    for (_, part) in &their_parts {
        if part.ends_with(".xml") {
            assert_eq!(part_text(&out, part), part_text(&source, part), "{part}");
        }
    }
    // The copy's are its own, but for the image, which both show.
    let ours = drawing_of(&out, "Data (2)");
    assert_ne!(ours, theirs);
    assert_eq!(part_text(&out, &ours), part_text(&source, &theirs));
    let our_parts = related(&out, &ours);
    assert_eq!(our_parts.len(), their_parts.len());
    let types = part_text(&out, "[Content_Types].xml");
    for (id, part) in &our_parts {
        let (_, theirs) = their_parts.iter().find(|(i, _)| i == id).unwrap();
        if part.starts_with("xl/media/") {
            assert_eq!(part, theirs);
            continue;
        }
        assert_ne!(part, theirs);
        assert!(types.contains(&format!("PartName=\"/{part}\"")), "{part}");
        // Each chart's style and colours are its own too.
        let styles = related(&out, part);
        assert_eq!(styles.len(), 2, "{part}");
        for (_, style) in styles {
            assert!(!related(&out, theirs).iter().any(|(_, s)| *s == style));
            assert!(types.contains(&format!("PartName=\"/{style}\"")), "{style}");
        }
        let xml = part_text(&out, part);
        assert!(!xml.contains("<c:f>Data!"), "{xml}");
        assert!(
            xml.contains("<c:f>'Data (2)'!$B$2:$D$2</c:f>")
                || xml.contains("<c:f>Other!$A$1:$A$4</c:f>")
        );
    }

    for path in [&out, &dir.path().join("again.xlsx")] {
        if path != &out {
            // Saved again, over the file the first save wrote, as a save
            // in the app does.
            zcel_io::save_as(&book, data, path, Some(&out)).unwrap();
        }
        // Each sheet's drawing and charts, and nothing an earlier save
        // left behind.
        let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let names: Vec<String> = zip
            .file_names()
            .filter_map(|n| Some(n.ok()?.into_owned()))
            .collect();
        let count = |prefix: &str| names.iter().filter(|n| n.starts_with(prefix)).count();
        assert_eq!(count("xl/drawings/drawing"), 2);
        assert_eq!(count("xl/charts/chart"), 4);
        let again = zcel_io::load(path).unwrap().book;
        let data = again.sheet_by_name("Data").unwrap();
        let copy = again.sheet_by_name("Data (2)").unwrap();
        let kinds = |sheet| {
            again
                .drawings(sheet)
                .map(|d| match &d.kind {
                    DrawingKind::Picture(_) => "picture".to_owned(),
                    DrawingKind::Chart(_) => "chart".to_owned(),
                    DrawingKind::Shape(_) => "shape".to_owned(),
                    DrawingKind::Diagram(_) => "diagram".to_owned(),
                    DrawingKind::Slicer(_) => "slicer".to_owned(),
                    DrawingKind::Timeline(_) => "timeline".to_owned(),
                    DrawingKind::Control(control) => control.kind.name().to_owned(),
                    DrawingKind::Embedded(_) => "object".to_owned(),
                    DrawingKind::Signature(_) => "signature line".to_owned(),
                    DrawingKind::Other(name) => name.to_string(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(copy), ["chart", "chart", "shape", "picture"]);
        assert_eq!(kinds(copy), kinds(data));
        let charts: Vec<_> = again.drawings(copy).take(2).collect();
        assert!(
            chart_formulas(charts[0])
                .iter()
                .all(|f| f.starts_with("'Data (2)'!")),
            "{:?}",
            chart_formulas(charts[0])
        );
        assert_eq!(
            chart_formulas(charts[1]),
            [
                "'Data (2)'!$B$1",
                "Other!$A$1:$A$4",
                "'Data (2)'!$A$2:$A$4",
                "'Data (2)'!$C$2:$C$4"
            ]
        );
        let first = again.drawings(data).next().unwrap();
        assert!(chart_formulas(first).iter().all(|f| f.starts_with("Data!")));

        // Its sparklines read the copy, or the other sheet as before.
        let mut read: Vec<(String, String)> = again
            .sparklines(copy)
            .unwrap()
            .groups()
            .iter()
            .flat_map(|g| &g.sparklines)
            .map(|s| (s.at.to_string(), s.formula.clone()))
            .collect();
        read.sort();
        let read: Vec<(&str, &str)> = read.iter().map(|(a, f)| (&a[..], &f[..])).collect();
        assert_eq!(
            read,
            [
                ("E2", "'Data (2)'!B2:D2"),
                ("E3", "'Data (2)'!B3:D3"),
                ("E4", "'Data (2)'!B4:D4"),
                ("F2", "Other!A1:D1"),
            ]
        );
    }
}

/// A deleted sheet's drawing and charts leave the file with it.
#[test]
fn a_deleted_sheet_takes_its_drawing_and_charts_out_of_the_file() {
    let source = fixtures().join("sheet-copy.xlsx");
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.sheet_by_name("Data").unwrap();
    book.take_sheet(data).unwrap();
    let out = dir.path().join("deleted.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&source)).unwrap();
    let zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let left: Vec<String> = zip
        .file_names()
        .filter_map(|n| Some(n.ok()?.into_owned()))
        .filter(|n| n.starts_with("xl/drawings/") || n.starts_with("xl/charts/"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    let types = part_text(&out, "[Content_Types].xml");
    assert!(
        !types.contains("/xl/charts/") && !types.contains("/xl/drawings/"),
        "{types}"
    );
    assert_eq!(zcel_io::load(&out).unwrap().book.sheet_count(), 1);
}

/// The phonetic guides Excel saved in `phonetic.xlsx` are in zcel's save,
/// with or without the file it came from, after a cell beside them
/// changed, and every guide names a font the stylesheet has. Excel opens
/// these saves cleanly and keeps the guides when it saves them again.
#[test]
fn phonetic_guides_survive_a_save() {
    fn part(path: &Path, name: &str) -> String {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
        text
    }
    let source = fixtures().join("phonetic.xlsx");
    let excel = part(&source, "xl/sharedStrings.xml");
    let guides: Vec<&str> = excel
        .split("<rPh ")
        .skip(1)
        .map(|g| &g[..g.find("</rPh>").unwrap()])
        .collect();
    assert_eq!(guides.len(), 5, "{excel}");
    let dir = tempfile::tempdir().unwrap();
    for from in [Some(source.as_path()), None] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Names").unwrap();
        let before = book.rich_text(s, at("A2")).unwrap().phonetic.clone();
        book.set_input(s, at("A4"), "changed").unwrap();
        let out = dir.path().join("out.xlsx");
        zcel_io::save_as(&book, s, &out, from).unwrap();
        let strings = part(&out, "xl/sharedStrings.xml");
        for guide in &guides {
            assert!(strings.contains(guide), "{guide} in {strings}");
        }
        assert!(
            strings.contains(r#"type="Hiragana" alignment="center"/>"#),
            "{strings}"
        );
        let styles = part(&out, "xl/styles.xml");
        let fonts: usize = styles
            .split(r#"<fonts count=""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        let sheet = part(&out, "xl/worksheets/sheet1.xml");
        for xml in [&strings, &sheet] {
            for font in xml.split(r#"<phoneticPr fontId=""#).skip(1) {
                let id: usize = font.split('"').next().unwrap().parse().unwrap();
                assert!(id < fonts, "font {id} of {fonts}");
            }
        }
        let again = zcel_io::load(&out).unwrap().book;
        let s = again.sheet_by_name("Names").unwrap();
        // The same guides; their font is the writer's first.
        let guides_of = |p: &str| p.split("<phoneticPr").next().unwrap().to_owned();
        let after = &again.rich_text(s, at("A2")).unwrap().phonetic;
        assert_eq!(guides_of(after), guides_of(&before));
    }
}

/// A new book is written in the theme zcel draws it in: the Office 2013 -
/// 2022 theme, as Excel writes it for a book given that theme (no
/// `defaultThemeVersion`, as Excel writes none for it), so theme colours
/// open in Excel as zcel showed them. A file's own theme stays when the
/// book is saved into it.
#[test]
fn a_new_book_is_written_in_the_theme_it_is_drawn_in() {
    use zcel_core::{CellRange, Color, StylePatch};
    let dir = tempfile::tempdir().unwrap();
    let excel = fixtures().join("theme-office-2013.xlsx");
    let text = |path: &Path, name: &str| String::from_utf8(zip_part(path, name).unwrap()).unwrap();
    let excels_theme = text(&excel, "xl/theme/theme1.xml").replace("\r\n", "\n");

    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "Accent 1").unwrap();
    book.set_style(
        s,
        CellRange::new(at("A1"), at("A1")),
        StylePatch {
            fill: Some(Some(Color::themed(4, 0., zcel_core::OFFICE_THEME[4]))),
            ..StylePatch::default()
        },
    );
    let out = dir.path().join("new.xlsx");
    zcel_io::save(&book, s, &out).unwrap();
    assert_eq!(
        text(&out, "xl/theme/theme1.xml").replace("\r\n", "\n"),
        excels_theme
    );
    assert!(!text(&out, "xl/workbook.xml").contains("defaultThemeVersion"));

    // Read back, it is the theme a new book has, as Excel's file is.
    for path in [&out, &excel] {
        let again = zcel_io::load(path).unwrap().book;
        assert_eq!(
            again.theme_colors(),
            zcel_core::OFFICE_THEME,
            "{}",
            path.display()
        );
        let fill = again.style_at(again.first_sheet(), at("A1")).fill;
        assert_eq!(
            fill.map(|c| c.to_rgb()),
            Some(0x4472C4),
            "{}",
            path.display()
        );
        let font = again.default_font();
        assert_eq!(
            font.family,
            book.default_font().family,
            "{}",
            path.display()
        );
        assert_eq!(font.size, book.default_font().size, "{}", path.display());
    }

    // Excel's 2023 theme in a file of its own stays through a save into it.
    let aptos = fixtures().join("default-font-aptos.xlsx");
    let mut book = zcel_io::load(&aptos).unwrap().book;
    let s = book.first_sheet();
    book.set_input(s, at("C1"), "added").unwrap();
    let saved = dir.path().join("aptos.xlsx");
    zcel_io::save_as(&book, s, &saved, Some(&aptos)).unwrap();
    assert_eq!(
        theme_of(&saved),
        theme_of(&aptos),
        "the file's theme is kept"
    );
    fn theme_of(path: &Path) -> Vec<u8> {
        zip_part(path, "xl/theme/theme1.xml").unwrap()
    }
}

/// The default fonts Excel made, by file: family, size and the row height
/// Excel gave them (on the 120 dpi screen it ran on).
const DEFAULT_FONTS: [(&str, &str, f32, f32); 3] = [
    ("default-font-arial.xlsx", "Arial", 10., 12.5),
    ("default-font-aptos.xlsx", "Aptos Narrow", 11., 14.5),
    ("default-font-meiryo.xlsx", "Meiryo", 11., 18.),
];

/// The `<font>` elements of a saved stylesheet's `<fonts>`.
fn fonts_of(path: &Path) -> Vec<String> {
    let styles = String::from_utf8(zip_part(path, "xl/styles.xml").unwrap()).unwrap();
    let fonts = styles.split("<fonts").nth(1).unwrap();
    let fonts = &fonts[..fonts.find("</fonts>").unwrap()];
    fonts
        .split("<font>")
        .skip(1)
        .map(|f| format!("<font>{}", &f[..f.find("</font>").unwrap() + 7]))
        .collect()
}

/// A book's default font is the first font of Excel's stylesheet, and
/// cells that leave out family or size are in it.
#[test]
fn the_default_font_is_read_as_excel_wrote_it() {
    use zcel_core::{FontFamily, FontSize};
    for (file, family, size, row) in DEFAULT_FONTS {
        let book = zcel_io::load(&fixtures().join(file)).unwrap().book;
        let s = book.first_sheet();
        let font = book.default_font();
        assert_eq!(font.family.name(), family, "{file}");
        assert_eq!(font.size, FontSize::from_points(size), "{file}");
        assert_eq!(font.row_points, row, "{file}");
        assert_eq!(book.default_row_height(s), row, "{file}");
        assert_eq!(book.custom_default_row_height(s), None, "{file}");
        let plain = book.style_at(s, at("A1"));
        assert_eq!((plain.font_family, plain.font_size), (None, None), "{file}");
        let bold = book.style_at(s, at("A2"));
        assert!(bold.bold && bold.font_family.is_none() && bold.font_size.is_none());
        // Calibri 11: its size is the default's in an 11-point book.
        let calibri = book.style_at(s, at("A3"));
        assert_eq!(
            (calibri.font_family, calibri.font_size),
            (
                Some(FontFamily::named("Calibri")),
                (size != 11.).then(|| FontSize::from_points(11.))
            ),
            "{file}"
        );
        let large = book.style_at(s, at("A4"));
        assert_eq!(
            (large.font_family, large.font_size),
            (None, Some(FontSize::from_points(14.))),
            "{file}"
        );
        // Column widths are in characters of the default font, kept.
        assert_eq!(book.col_width(s, 1).map(|w| w > 20.5), Some(true), "{file}");
    }
}

/// Saved into Excel's file or written afresh, the book keeps its default
/// font: the stylesheet's first font is it (as Excel wrote it, with the
/// theme's scheme and the charset, when saved into Excel's file), a bold
/// cell's font is in its family and size, and the sheet's default row
/// height is left to the font, not set.
#[test]
fn the_default_font_survives_a_save() {
    use zcel_core::FontSize;
    let dir = tempfile::tempdir().unwrap();
    for (file, family, size, row) in DEFAULT_FONTS {
        let source = fixtures().join(file);
        let excel = fonts_of(&source);
        for into_excels in [true, false] {
            let mut book = zcel_io::load(&source).unwrap().book;
            let s = book.first_sheet();
            book.set_input(s, at("C1"), "added").unwrap();
            let out = dir.path().join(format!("{into_excels}-{file}"));
            let from = into_excels.then_some(source.as_path());
            zcel_io::save_as(&book, s, &out, from).unwrap();
            let fonts = fonts_of(&out);
            let name = format!(r#"<name val="{family}"/>"#);
            let sz = format!(r#"<sz val="{size}"/>"#);
            if into_excels {
                assert_eq!(fonts[0], excel[0], "{file}");
            } else {
                assert!(
                    fonts[0].contains(&name) && fonts[0].contains(&sz),
                    "{fonts:?}"
                );
            }
            assert!(
                fonts
                    .iter()
                    .any(|f| f.contains("<b/>") && f.contains(&name) && f.contains(&sz)),
                "{file}: {fonts:?}"
            );
            let sheet =
                String::from_utf8(zip_part(&out, "xl/worksheets/sheet1.xml").unwrap()).unwrap();
            let format_pr = sheet.split("<sheetFormatPr").nth(1).unwrap();
            let format_pr = &format_pr[..format_pr.find('>').unwrap()];
            assert!(!format_pr.contains("customHeight"), "{file}: {format_pr}");

            let again = zcel_io::load(&out).unwrap().book;
            let s = again.first_sheet();
            let font = again.default_font();
            assert_eq!(font.family.name(), family, "{file}");
            // Named by the theme or not, as the file had it.
            let was = zcel_io::load(&fixtures().join(file)).unwrap().book;
            assert_eq!(font.family, was.default_font().family, "{file}");
            assert_eq!(font.size, FontSize::from_points(size), "{file}");
            // In the writer's whole pixels.
            assert!((font.row_points - row).abs() <= 0.375, "{file}: {font:?}");
            for cell in ["A1", "A2", "A3", "A4"] {
                assert_eq!(
                    again.style_at(s, at(cell)),
                    book.style_at(book.first_sheet(), at(cell)),
                    "{file} {cell}"
                );
            }
            // Widths are written in sevenths, as before.
            let (a, b) = (
                again.col_width(s, 1).unwrap(),
                book.col_width(book.first_sheet(), 1).unwrap(),
            );
            assert!((a - b).abs() < 1. / 7., "{file}: {a} {b}");
        }
    }
}

/// A new book is Calibri 11, written as the writer always wrote it.
#[test]
fn a_new_book_keeps_calibri_11() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "new").unwrap();
    let out = dir.path().join("new.xlsx");
    zcel_io::save(&book, s, &out).unwrap();
    let fonts = fonts_of(&out);
    assert!(
        fonts[0].contains(r#"<name val="Calibri"/>"#)
            && fonts[0].contains(r#"<sz val="11"/>"#)
            && fonts[0].contains(r#"<scheme val="minor"/>"#),
        "{fonts:?}"
    );
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(again.default_font(), zcel_core::DefaultFont::calibri());
}

fn zip_names(path: &Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut names: Vec<String> = (0..zip.len())
        .map(|i| zip.name_for_index(i).unwrap().unwrap().to_string())
        .collect();
    names.sort();
    names
}

fn zip_part(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name(name).ok()?, &mut bytes).unwrap();
    Some(bytes)
}

/// `chart-kinds.xlsx`, the charts of every other kind in each style of
/// its gallery, a sheet for each kind (`make-chart-kinds.ps1`).
fn chart_kinds() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/package/chart_parts/chart-kinds.xlsx")
}

/// Excel's charts in each chart style zcel offers, from
/// `make-chart-styles.ps1`: built into zcel, and read here from where it
/// is.
fn chart_styles() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/package/chart_parts/chart-styles.xlsx")
}

/// Every chart part of the package at `path` by the style its style part
/// names.
fn charts_by_style(path: &Path) -> Vec<(u32, String)> {
    let names = zip_names(path);
    let mut out = Vec::new();
    for name in names
        .iter()
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
    {
        // Excel gives a surface chart no style part.
        if !names.contains(&format!(
            "xl/charts/_rels/{}.rels",
            &name["xl/charts/".len()..]
        )) {
            continue;
        }
        let Some(style) = related(path, name)
            .into_iter()
            .find(|(_, part)| part.contains("/style"))
            .map(|(_, part)| part_text(path, &part))
        else {
            continue;
        };
        let id = style
            .split(" id=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|v| v.parse().ok())
            .unwrap();
        out.push((id, part_text(path, name)));
    }
    out
}

/// A chart part with what differs between two charts of the same data
/// and look taken out: the ids of axes and of series and points, caches,
/// formulas (which quote sheet names as they may), the language, and the
/// extensions of series and points.
fn look_of_part(xml: &str) -> String {
    let mut out = xml.to_owned();
    for (open, close) in [
        ("<c:strCache>", "</c:strCache>"),
        ("<c:numCache>", "</c:numCache>"),
        ("<c:ext uri=\"{C3380CC4", "</c:ext>"),
        ("<c:ext uri=\"{02D57815", "</c:ext>"),
        ("<c:extLst>", "</c:extLst>"),
        ("<c:f>", "</c:f>"),
    ] {
        while let Some(at) = out.find(open) {
            let end = out[at..].find(close).unwrap() + at + close.len();
            out.replace_range(at..end, "");
        }
    }
    for tag in ["<c:axId val=\"", "<c:crossAx val=\""] {
        let mut rest = out.as_str();
        let mut kept = String::new();
        while let Some(at) = rest.find(tag) {
            let end = rest[at + tag.len()..].find('"').unwrap() + at + tag.len();
            kept.push_str(&rest[..at + tag.len()]);
            rest = &rest[end..];
        }
        kept.push_str(rest);
        out = kept;
    }
    out.replace("<c:lang val=\"en-US\"/>", "")
}

/// Each of Excel's charts in a style, given another style of its kind's
/// gallery in zcel (Edit Chart's gallery, `chart_in_style`), is written
/// as Excel writes a chart of its kind in that style: every element's
/// look (the chart's and the plot area's fill, the title's and axes'
/// text, the series' fills, lines, effects and markers, the labels,
/// gridlines and legend), with the style part Excel writes, and reads back
/// in the style.
#[test]
fn a_style_picked_formats_the_chart_as_excel_does() {
    assert_eq!(styles_picked(&chart_styles()), 72);
}

/// As for the plain kinds, for stacked columns and bars, doughnuts,
/// scatter charts with lines, combinations, radars, stock charts and
/// bubbles.
#[test]
fn a_style_picked_formats_the_other_kinds_as_excel_does() {
    assert_eq!(styles_picked(&chart_kinds()), 126);
}

/// How many charts of the book at `source` zcel gave the next style of
/// their gallery, each checked against Excel's in that style.
fn styles_picked(source: &Path) -> usize {
    // By the sheet a chart's data is on, and the style.
    let keyed = |path: &Path| -> Vec<((String, u32), String)> {
        charts_by_style(path)
            .into_iter()
            .map(|(id, xml)| {
                let at = xml.find("<c:f>").unwrap() + "<c:f>".len();
                let sheet = xml[at..].split('!').next().unwrap().to_owned();
                ((sheet, id), xml)
            })
            .collect()
    };
    let excels = keyed(source);
    let mut book = zcel_io::load(source).unwrap().book;
    let mut picked = Vec::new();
    for sheet in book.sheet_ids() {
        let charts: Vec<(zcel_core::DrawingId, Chart)> = book
            .drawings(sheet)
            .filter_map(|d| match &d.kind {
                DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
                _ => None,
            })
            .collect();
        for (id, chart) in charts {
            let styles = chart.styles();
            let Some(at) = styles.iter().position(|s| Some(*s) == chart.style) else {
                continue;
            };
            // The next style of the gallery, round to the first.
            let to = styles[(at + 1) % styles.len()];
            let styled = zcel_io::chart_in_style(&chart, to, &book, sheet).unwrap();
            assert_eq!(styled.style, Some(to));
            assert!(book.set_chart(sheet, id, styled));
            picked.push((book.sheet_name(sheet).to_owned(), to));
        }
    }
    picked.sort_unstable();
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("styled.xlsx");
    let s = book.first_sheet();
    zcel_io::save_as(&book, s, &out, Some(source)).unwrap();
    let mut written = keyed(&out);
    written.retain(|((sheet, _), _)| picked.iter().any(|(p, _)| p == sheet));
    written.sort();
    let keys: Vec<(String, u32)> = written.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(keys, picked);
    let mut differ = Vec::new();
    for (key, xml) in &written {
        let (_, excel) = excels.iter().find(|(e, _)| e == key).unwrap();
        let (mut mine, mut theirs) = (look_of_part(xml), look_of_part(excel));
        if key.0 == "Bubble" {
            // Excel gives an x axis whose cells start with a heading no
            // format of its own.
            for look in [&mut mine, &mut theirs] {
                *look = look.replace(r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#, "");
            }
        }
        if mine != theirs {
            let at = mine
                .bytes()
                .zip(theirs.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(mine.len().min(theirs.len()));
            let from = at.saturating_sub(200);
            let upto = |s: &str| (at + 200).min(s.len());
            differ.push(format!(
                "{key:?} differs at {at}:\nzcel:  {}\nExcel: {}",
                &mine[from..upto(&mine)],
                &theirs[from..upto(&theirs)]
            ));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n\n"));
    let again = zcel_io::load(&out).unwrap().book;
    let mut read = Vec::new();
    for sheet in again.sheet_ids() {
        for drawing in again.drawings(sheet) {
            let name = again.sheet_name(sheet).to_owned();
            if let DrawingKind::Chart(c) = &drawing.kind
                && let Some(style) = c.style
                && picked.iter().any(|(p, _)| *p == name)
            {
                read.push((name, style));
            }
        }
    }
    read.sort_unstable();
    assert_eq!(read, picked);
    picked.len()
}

/// The data of `chart-styles.xlsx`'s sheets on a sheet named `name` of
/// a new book.
fn styled_data(name: &str) -> Book {
    data_of(
        name,
        &[
            "Month North South West",
            "Jan 10 30 12",
            "Feb 40 25 18",
            "Mar 25 15 30",
            "Apr 35 20 24",
        ],
    )
}

/// The prices of `chart-kinds.xlsx`'s stock charts.
fn prices(name: &str) -> Book {
    data_of(
        name,
        &[
            "Day Volume Open High Low Close",
            "Mon 100 20 30 12 24",
            "Tue 140 24 35 18 22",
            "Wed 90 22 40 20 38",
            "Thu 160 38 42 24 30",
            "Fri 90 30 33 28 29",
            "Sat 80 29 31 25 27",
        ],
    )
}

/// A book of one sheet `name` with `rows` from A1.
fn data_of(name: &str, rows: &[&str]) -> Book {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.rename_sheet(s, name).unwrap();
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.split(' ').enumerate() {
            book.set_input(s, CellRef::new(r as u32, c as u32), text)
                .unwrap();
        }
    }
    book
}

/// `look_of_part` from the chart space's children on, without the title,
/// which Excel's new chart shows on its own (an automatic title zcel does
/// not write), nor the print settings Excel writes into every chart part.
fn look_without_title(xml: &str) -> String {
    let out = look_of_part(xml);
    // The root's declarations differ too.
    let mut out = out[out.find("<c:roundedCorners").unwrap()..]
        // The format a value axis has when it has none of its own, which
        // zcel's writes and Excel's x axis leaves out.
        .replace(r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#, "");
    for (open, close) in [
        ("<c:title>", "</c:title>"),
        ("<c:printSettings>", "</c:printSettings>"),
    ] {
        if let Some(at) = out.find(open) {
            let end = out[at..].find(close).unwrap() + at + close.len();
            out.replace_range(at..end, "");
        }
    }
    out
}

/// A chart zcel makes of each kind is in the first style of its kind's
/// gallery, as Excel's new chart is: written as Excel writes its chart of
/// the same data (but the automatic title), with the style and colours
/// parts beside it, and read back in that style.
#[test]
fn a_new_chart_is_in_its_kinds_first_style_as_excels() {
    let plain = charts_by_style(&chart_styles());
    let others = charts_by_style(&chart_kinds());
    let sheets = [
        ("StackedColumn", ChartForm::StackedColumn.into()),
        ("StackedBar", ChartForm::StackedBar.into()),
        ("Doughnut", ChartForm::Doughnut.into()),
        ("ScatterLines", ChartForm::ScatterLines.into()),
        ("ScatterMarkers", ChartForm::ScatterLinesMarkers.into()),
        ("ColumnLine", Combo::ColumnLineSecondary.into()),
        ("AreaColumn", Combo::AreaColumn.into()),
        ("Radar", ChartForm::Radar.into()),
        ("RadarMarkers", ChartForm::RadarMarkers.into()),
        ("RadarFilled", ChartForm::FilledRadar.into()),
        ("VolumeOhlc", ChartForm::VolumeOpenHighLowClose.into()),
        ("Bubble", ChartForm::Bubble.into()),
    ];
    let cases = [
        ChartType::Column,
        ChartType::Bar,
        ChartType::Line,
        ChartType::Pie,
        ChartType::Scatter,
        ChartType::Area,
    ]
    .into_iter()
    .map(|kind| (kind.name(), ChartChoice::from(kind)))
    .chain(sheets);
    let dir = tempfile::tempdir().unwrap();
    let mut differ = Vec::new();
    for (kind, choice) in cases {
        let (mut book, end) = match kind {
            // Of as many days as make its columns series; the ranges are
            // cut to Excel's below.
            "VolumeOhlc" => (prices(kind), "F7"),
            "Bubble" => {
                let rows = ["Width Height Size", "1 10 5", "2 40 9", "3 25 2", "4 35 6"];
                (data_of(kind, &rows), "C5")
            }
            "Pie" => (styled_data(kind), "B5"),
            _ => (styled_data(kind), "D5"),
        };
        let s = book.first_sheet();
        let range = CellRange::new(at("A1"), at(end));
        let mut chart = book.chart_from_range(s, range, choice).unwrap();
        if kind == "VolumeOhlc" {
            for n in 0..5 {
                for part in [SeriesPart::Categories, SeriesPart::Values] {
                    let s = chart.all_series().nth(n).unwrap();
                    let source = match part {
                        SeriesPart::Values => &s.values,
                        _ => &s.categories,
                    };
                    let input = source.as_ref().unwrap().input().replace("$7", "$5");
                    chart.set_series_input(n, part, &input).unwrap();
                }
            }
        }
        if kind == "Bubble" {
            // Excel takes the headings of three columns for a first bubble.
            for (part, input) in [
                (SeriesPart::Name, ""),
                (SeriesPart::Categories, "=Bubble!$A$1:$A$5"),
                (SeriesPart::Values, "=Bubble!$B$1:$B$5"),
                (SeriesPart::Sizes, "=Bubble!$C$1:$C$5"),
            ] {
                chart.set_series_input(0, part, input).unwrap();
            }
        }
        let first = chart.style.unwrap();
        assert_eq!(first, chart.styles()[0], "{kind}");
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        book.add_drawing(s, anchor(6), DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        let path = dir.path().join(format!("{}.xlsx", kind));
        zcel_io::save(&book, s, &path).unwrap();
        let written = charts_by_style(&path);
        assert_eq!(written.len(), 1, "{kind}");
        assert_eq!(written[0].0, first, "{kind}");
        // Excel's of the same kind, which its formulas' sheet names.
        let (_, excel) = (plain.iter().chain(&others))
            .find(|(id, xml)| *id == first && xml.contains(&format!("<c:f>{kind}!")))
            .unwrap_or_else(|| panic!("no {kind} in style {first}"));
        let (mine, theirs) = (look_without_title(&written[0].1), look_without_title(excel));
        if mine != theirs {
            let at = mine
                .bytes()
                .zip(theirs.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(mine.len().min(theirs.len()));
            let from = at.saturating_sub(200);
            differ.push(format!(
                "{kind} differs at {at}:\nzcel:  {}\nExcel: {}",
                &mine[from..(at + 200).min(mine.len())],
                &theirs[from..(at + 200).min(theirs.len())]
            ));
        }
        let colours = related(&path, "xl/charts/chart1.xml")
            .into_iter()
            .find(|(_, p)| p.contains("/colors"))
            .map(|(_, p)| part_text(&path, &p))
            .unwrap();
        assert!(colours.contains(r#"meth="cycle" id="10""#), "{colours}");
        let again = zcel_io::load(&path).unwrap().book;
        let DrawingKind::Chart(read) = &again.drawings(s).next().unwrap().kind else {
            panic!("a chart")
        };
        assert_eq!(read.style, Some(first));
    }
    assert!(differ.is_empty(), "{}", differ.join("\n\n"));
}

/// `chart-3d.xlsx`, a chart of each kind in three dimensions but bubbles
/// as Excel makes it, a sheet for each (`make-chart-3d.ps1`).
fn charts_with_depth() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/package/chart_parts/chart-3d.xlsx")
}

/// Each kind of chart in three dimensions made in zcel is written as Excel
/// writes one of the same data, but the automatic title: how it is
/// turned, its walls, its plot's elements and the axis of its series.
#[test]
fn a_new_chart_in_three_dimensions_is_written_as_excels() {
    let source = charts_with_depth();
    let excels = zcel_io::load(&source).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let mut differ = Vec::new();
    let forms = ChartForm::ALL.into_iter().filter(|f| f.is_solid());
    let mut seen = 0;
    for form in forms {
        let (n, sheet) = excels
            .sheet_ids()
            .into_iter()
            .enumerate()
            .find(|(_, s)| {
                excels
                    .drawings(*s)
                    .any(|d| matches!(&d.kind, DrawingKind::Chart(c) if c.form() == Some(form)))
            })
            .unwrap_or_else(|| panic!("no {}", form.name()));
        seen += 1;
        let name = excels.sheet_name(sheet);
        let mut book = styled_data(name);
        let s = book.first_sheet();
        let range = CellRange::new(at("A1"), at("D5"));
        let chart = book.chart_from_range(s, range, form).unwrap();
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        book.add_drawing(s, anchor(6), DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        let path = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save(&book, s, &path).unwrap();
        let mine = look_without_title(&part_text(&path, "xl/charts/chart1.xml"));
        let part = format!("xl/charts/chart{}.xml", n + 1);
        let theirs = look_without_title(&part_text(&source, &part));
        if mine != theirs {
            let at = (mine.bytes().zip(theirs.bytes()))
                .position(|(a, b)| a != b)
                .unwrap_or(mine.len().min(theirs.len()));
            let from = at.saturating_sub(200);
            differ.push(format!(
                "{name} differs at {at}:\nzcel:  {}\nExcel: {}",
                &mine[from..(at + 200).min(mine.len())],
                &theirs[from..(at + 200).min(theirs.len())]
            ));
        }
        let again = zcel_io::load(&path).unwrap().book;
        let DrawingKind::Chart(read) = &again.drawings(s).next().unwrap().kind else {
            panic!("a chart")
        };
        assert_eq!(read.form(), Some(form));
        assert_eq!(read.view, form.view(), "{name}");
    }
    assert_eq!(seen, 14);
    assert!(differ.is_empty(), "{}", differ.join("\n\n"));
}

/// Excel's column chart in `chart-styles-gallery-src.xlsx` (Colorful
/// Palette 3, a series and a column coloured by hand) given Style 5 of
/// the gallery in zcel is Excel's in `chart-styles-gallery.xlsx`, given
/// it from Excel's gallery: the colours set by hand gone, every series in
/// the palette's colour in the style's look, the style part Excel's.
#[test]
fn a_style_from_the_gallery_clears_colours_set_by_hand() {
    let source = fixtures().join("chart-styles-gallery-src.xlsx");
    let excel = fixtures().join("chart-styles-gallery.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let drawing = book.drawings(s).next().unwrap();
    let (id, DrawingKind::Chart(chart)) = (drawing.id, &drawing.kind) else {
        panic!("a chart")
    };
    let chart = (**chart).clone();
    assert_eq!((chart.style, chart.palette), (Some(201), 12));
    assert_eq!(chart.all_series().nth(1).unwrap().fill, Some(0xFF0000));
    assert_eq!(
        chart.all_series().next().unwrap().point_fills,
        [(1, 0x00B050)]
    );
    let fifth = chart.styles()[4];
    assert_eq!(fifth, 206);
    let styled = zcel_io::chart_in_style(&chart, fifth, &book, s).unwrap();
    assert_eq!(styled.palette, 12);
    assert!(styled.all_series().all(|s| s.point_fills.is_empty()));
    assert_ne!(styled.all_series().nth(1).unwrap().fill, Some(0xFF0000));
    assert!(book.set_chart(s, id, styled));
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("gallery.xlsx");
    zcel_io::save_as(&book, s, &out, Some(&source)).unwrap();
    assert_eq!(
        look_of_part(&part_text(&out, "xl/charts/chart1.xml")),
        look_of_part(&part_text(&excel, "xl/charts/chart1.xml"))
    );
    let style = |path: &Path| {
        related(path, "xl/charts/chart1.xml")
            .into_iter()
            .find(|(_, p)| p.contains("/style"))
            .map(|(_, p)| part_text(path, &p))
    };
    assert_eq!(style(&out), style(&excel));
    // Read and saved again, nothing changes.
    let again = dir.path().join("again.xlsx");
    let book = zcel_io::load(&out).unwrap().book;
    zcel_io::save_as(&book, s, &again, Some(&out)).unwrap();
    assert_eq!(
        zip_part(&again, "xl/charts/chart1.xml"),
        zip_part(&out, "xl/charts/chart1.xml")
    );
}

/// The chart edits the oracle files are made with: a new chart saved in
/// place, edited and saved again; and Excel's second chart deleted.
type ChartEdit = fn(&Path);
const CHART_EDITS: [(&str, ChartEdit); 2] = [
    ("new-edited-twice", |path| {
        let mut book = zcel_io::load(path).unwrap().book;
        let s = book.first_sheet();
        let range = CellRange::new(at("A1"), at("C4"));
        let chart = book.chart_from_range(s, range, ChartType::Pie).unwrap();
        let id = book
            .add_drawing(s, anchor(20), DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        zcel_io::save(&book, s, path).unwrap();
        for (title, kind) in [
            ("Edited", ChartType::Bar),
            ("Edited again", ChartType::Line),
        ] {
            let drawing = book.drawings(s).find(|d| d.id == id).unwrap();
            let DrawingKind::Chart(chart) = &drawing.kind else {
                unreachable!()
            };
            let mut chart = (**chart).clone();
            chart.set_title(title);
            chart.set_type(kind);
            assert!(book.set_chart(s, id, chart));
            zcel_io::save(&book, s, path).unwrap();
        }
    }),
    ("second-deleted", |path| {
        let mut book = zcel_io::load(path).unwrap().book;
        let s = book.first_sheet();
        let id = book.drawings(s).nth(1).unwrap().id;
        book.remove_drawing(s, id).unwrap();
        zcel_io::save(&book, s, path).unwrap();
    }),
];

/// Excel's charts through those edits: a chart edited between saves
/// leaves no part behind, and a deleted one takes its style and colours
/// with it, while the other chart's parts stay byte for byte.
#[test]
fn chart_parts_follow_the_charts_across_saves() {
    let source = fixtures().join("charts-src.xlsx");
    let dir = tempfile::tempdir().unwrap();
    let charts = |names: &[String]| -> Vec<String> {
        names
            .iter()
            .filter(|n| n.starts_with("xl/charts/"))
            .cloned()
            .collect()
    };
    let first = [
        "xl/charts/chart1.xml",
        "xl/charts/_rels/chart1.xml.rels",
        "xl/charts/style1.xml",
        "xl/charts/colors1.xml",
    ];

    let path = dir.path().join("new.xlsx");
    std::fs::copy(&source, &path).unwrap();
    CHART_EDITS[0].1(&path);
    let names = zip_names(&path);
    // Excel's two charts with their parts, and one chart part of zcel's
    // with its own style and colours parts.
    assert_eq!(charts(&names).len(), 12, "{names:?}");
    let book = zcel_io::load(&path).unwrap().book;
    let s = book.first_sheet();
    let titles: Vec<String> = book
        .drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some(c.title_input()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["Columns", "Lines", "Edited again"]);
    let types = String::from_utf8(zip_part(&path, "[Content_Types].xml").unwrap()).unwrap();
    assert_eq!(types.matches("drawingml.chart+xml").count(), 3, "{types}");

    let path = dir.path().join("deleted.xlsx");
    std::fs::copy(&source, &path).unwrap();
    CHART_EDITS[1].1(&path);
    let names = zip_names(&path);
    let mut expected: Vec<String> = first.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(charts(&names), expected);
    for name in first {
        assert_eq!(zip_part(&path, name), zip_part(&source, name), "{name}");
    }
    let types = String::from_utf8(zip_part(&path, "[Content_Types].xml").unwrap()).unwrap();
    for gone in ["chart2.xml", "style2.xml", "colors2.xml"] {
        assert!(!types.contains(gone), "{gone} in {types}");
    }
}

/// Excel's chart of `chart-extras.xlsx` made a chart of `kind` by zcel
/// and saved as `path`.
fn extras_as(kind: ChartType, path: &Path) {
    let source = fixtures().join("chart-extras.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let drawing = book.drawings(sheet).next().unwrap();
    let (id, DrawingKind::Chart(chart)) = (drawing.id, &drawing.kind) else {
        panic!("a chart")
    };
    let mut chart = (**chart).clone();
    chart.set_type(kind);
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save_as(&book, sheet, path, Some(&source)).unwrap();
}

/// Excel's column chart with data labels, a trendline, error bars read
/// from cells and a line on a secondary axis, made each kind by zcel,
/// keeps what Excel keeps when it changes the kind (`Chart.ChartType`):
/// the labels everywhere but on a surface, the trendline and error bars
/// where the kind has them. The secondary axis stays too, where Excel
/// would move the line onto the primary axis; a pie has no axes, and a
/// radar, a surface and a stock chart without volume one pair.
#[test]
fn a_new_kind_keeps_labels_trendlines_error_bars_and_the_secondary_axis() {
    let dir = tempfile::tempdir().unwrap();
    for kind in ChartType::ALL {
        // The kinds of 2016 have none of these but labels: see
        // `chart_ex.rs`.
        if ChartForm::from(kind).is_extended() {
            continue;
        }
        let path = dir.path().join(format!("{}.xlsx", kind.name()));
        extras_as(kind, &path);
        let xml = String::from_utf8(zip_part(&path, "xl/charts/chart1.xml").unwrap()).unwrap();
        let count = |what: &str| xml.matches(what).count();
        let form = ChartForm::from(kind);
        let pie = kind == ChartType::Pie;
        let surface = kind == ChartType::Surface;
        let one = !form.has_error_bars();
        let book = zcel_io::load(&path).unwrap().book;
        let s = book.first_sheet();
        let DrawingKind::Chart(chart) = &book.drawings(s).next().unwrap().kind else {
            panic!("a chart")
        };
        assert_eq!(chart.chart_type(), Some(kind));
        let secondary: Vec<bool> = chart.plots.iter().map(|p| p.secondary).collect();
        assert_eq!(secondary, if one { vec![false] } else { vec![false, true] });
        // North and Margin are labelled, as are both plots (none shown).
        let labels = match (surface, one) {
            (true, _) => 0,
            (_, true) => 3,
            _ => 4,
        };
        assert_eq!(count("<c:dLbls>"), labels, "{kind:?}");
        let north = chart.all_series().next().unwrap().extras;
        assert_eq!(north.labels, !surface);
        assert_eq!(
            (north.trendlines, north.error_bars),
            (u32::from(form.has_trendlines()), u32::from(!one)),
            "{kind:?}"
        );
        assert_eq!(count("<c:f>Sales!$E$2:$E$5</c:f>"), if one { 0 } else { 2 });
        let margin = chart.all_series().find(|s| s.index == 2).unwrap();
        assert_eq!(margin.extras.labels, !surface);
        // Excel names the error bars' direction for all but bars.
        let named = !one && !matches!(kind, ChartType::Column | ChartType::Bar);
        assert_eq!(
            count(r#"<c:errDir val="y"/>"#),
            usize::from(named),
            "{kind:?}"
        );
        // The secondary value axis keeps Excel's look and faces the
        // primary one, over a hidden axis of its own.
        let facing = if kind == ChartType::Bar { "t" } else { "r" };
        assert_eq!(
            count(&format!(r#"<c:axPos val="{facing}"/>"#)),
            usize::from(!one),
            "{kind:?}"
        );
        assert_eq!(count(r#"<c:crosses val="max"/>"#), usize::from(!one));
        assert_eq!(
            count("<c:valAx>") + count("<c:catAx>"),
            match (pie, one) {
                (true, _) => 0,
                (_, true) => 2,
                _ => 4,
            },
            "{kind:?}"
        );
        // Saved again, nothing changes.
        let again = dir.path().join(format!("{}-again.xlsx", kind.name()));
        zcel_io::save_as(&book, s, &again, Some(&path)).unwrap();
        assert_eq!(
            zip_part(&again, "xl/charts/chart1.xml"),
            zip_part(&path, "xl/charts/chart1.xml"),
            "{kind:?}"
        );
    }
}

/// The edits Excel made to the charts of `charts-src.xlsx` to make
/// `chart-edited.xlsx`, made by zcel (in an order where each new series
/// follows one not yet edited, whose look it takes, as Excel's takes the
/// chart style's), saved as `path`.
fn edit_charts_as_excel_did(path: &Path) {
    let source = fixtures().join("charts-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let charts: Vec<(zcel_core::DrawingId, Chart)> = book
        .drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
            _ => None,
        })
        .collect();
    let [(columns_id, columns), (lines_id, lines)] = &charts[..] else {
        panic!("two charts")
    };
    let read = |c: &mut Chart, n: usize, name: &str, values: &str| {
        c.set_series_input(n, SeriesPart::Name, name).unwrap();
        c.set_series_input(n, SeriesPart::Values, values).unwrap();
        c.set_series_input(n, SeriesPart::Categories, "=Sales!$A$2:$A$4")
            .unwrap();
    };
    let mut c = columns.clone();
    assert!(c.remove_series(0));
    let n = c.add_series();
    read(&mut c, n, "=Sales!$B$1", "=Sales!$B$2:$B$4");
    assert!(c.set_series_color(0, Some(0xFF0000)));
    let (v, k) = (AxisPart::Value, AxisPart::Category);
    for (field, input) in [
        (AxisField::Title, "Amount"),
        (AxisField::Min, "-10"),
        (AxisField::Max, "50"),
        (AxisField::MajorUnit, "10"),
        (AxisField::Format, "0.0"),
    ] {
        c.set_axis_input(v, field, input).unwrap();
    }
    c.value_axis.gridlines = false;
    c.set_axis_input(k, AxisField::Title, "Month").unwrap();
    let (columns_id, lines_id) = (*columns_id, *lines_id);
    let mut l = lines.clone();
    assert!(book.set_chart(s, columns_id, c));

    let n = l.add_series();
    read(&mut l, n, "Copy", "=Sales!$C$2:$C$4");
    assert!(l.set_series_color(0, Some(0x00B050)));
    assert!(l.set_series_line_width(0, Some(4.)));
    assert!(l.set_series_markers(1, true));
    assert!(book.set_chart(s, lines_id, l));
    zcel_io::save_as(&book, s, path, Some(&source)).unwrap();
}

/// What a chart shows that the edits change, colours that are a series'
/// automatic ones as none.
fn chart_look(chart: &Chart) -> String {
    let input = |s: &Option<zcel_core::chart::Source>| s.as_ref().map(|s| s.input());
    let own = |c: Option<u32>, i: u32| c.filter(|c| *c != automatic_color(&chart.accents, i));
    let series: Vec<String> = chart
        .all_series()
        .map(|s| {
            format!(
                "{} {:?} {:?} {:?} fill {:?} line {:?} {} {:?} {:?}",
                s.index,
                input(&s.name),
                input(&s.categories),
                input(&s.values),
                own(s.fill, s.index),
                own(s.line, s.index),
                s.no_line,
                s.line_width,
                s.markers
            )
        })
        .collect();
    format!(
        "{:?}\n{}\n{:?}\n{:?}",
        chart.title_input(),
        series.join("\n"),
        chart.category_axis,
        chart.value_axis
    )
}

fn chart_looks(path: &Path) -> Vec<String> {
    let book = zcel_io::load(path).unwrap().book;
    let s = book.first_sheet();
    book.drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some(chart_look(c)),
            _ => None,
        })
        .collect()
}

/// The `<filterColumn>` elements of a sheet part.
fn filter_columns(xml: &str) -> Vec<String> {
    xml.split("<filterColumn ")
        .skip(1)
        .map(|rest| {
            let end = rest.find("</filterColumn>").expect("closed");
            format!("<filterColumn {}</filterColumn>", &rest[..end])
        })
        .collect()
}

/// Each of Excel's AutoFilter conditions, applied again by zcel, hides the
/// rows Excel hid, and saved is written as Excel wrote it.
#[test]
fn autofilter_conditions_hide_the_rows_excel_hides_and_are_written_as_excel_writes_them() {
    let source = fixtures().join("filters.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheets = book.sheet_ids();
    let mut wrong = Vec::new();
    for &sheet in &sheets {
        let excel: Vec<u32> = book.hidden_rows(sheet).collect();
        assert!(!excel.is_empty(), "{}", book.sheet_name(sheet));
        book.filter_rows(sheet);
        let zcel: Vec<u32> = book.hidden_rows(sheet).collect();
        if zcel != excel {
            let rows = |r: &[u32]| r.iter().map(|r| r + 1).collect::<Vec<_>>();
            wrong.push(format!(
                "{}: Excel hid rows {:?}, zcel {:?}",
                book.sheet_name(sheet),
                rows(&excel),
                rows(&zcel)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "
"
        )
    );

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("filters.xlsx");
    zcel_io::save_as(&book, sheets[0], &out, Some(&source)).unwrap();
    for (i, &sheet) in sheets.iter().enumerate() {
        let part = format!("xl/worksheets/sheet{}.xml", i + 1);
        assert_eq!(
            filter_columns(&part_text(&out, &part)),
            filter_columns(&part_text(&source, &part)),
            "{}",
            book.sheet_name(sheet)
        );
    }
}

/// The middle of each column of a sparkline laid out `w` by `h`.
fn column_centres(marks: &[zcel_core::chart::Mark]) -> Vec<(f32, u32)> {
    marks
        .iter()
        .filter_map(|m| match m {
            zcel_core::chart::Mark::Rect {
                x,
                w,
                fill: Some(f),
                ..
            } => Some((x + w / 2., *f)),
            _ => None,
        })
        .collect()
}

/// zcel's chart edits against Excel's: a series deleted and added back,
/// a colour, an axis given a title, bounds, a unit and a format and no
/// gridlines, the other one a title; a line's colour and width, markers
/// and a series named in the chart. The charts read the same, and the
/// parts have Excel's order and accents.
#[test]
fn chart_edits_match_excel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.xlsx");
    edit_charts_as_excel_did(&path);
    let excel = fixtures().join("chart-edited.xlsx");
    assert_eq!(chart_looks(&path), chart_looks(&excel));

    let xml = |p: &Path, n: u32| {
        String::from_utf8(zip_part(p, &format!("xl/charts/chart{n}.xml")).unwrap()).unwrap()
    };
    let (ours, theirs) = (xml(&path, 1), xml(&excel, 1));
    // South keeps its index, and so its colour, and comes first now;
    // North, back, takes the lowest index free and comes last.
    let places = |xml: &str| -> Vec<String> {
        xml.split("<c:ser>")
            .skip(1)
            .map(|s| s.split("<c:tx>").next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(places(&ours), places(&theirs));
    assert!(ours.contains(r#"<a:srgbClr val="FF0000"/>"#));
    for kept in [
        r#"<c:max val="50"/><c:min val="-10"/>"#,
        r#"<c:numFmt formatCode="0.0" sourceLinked="0"/>"#,
        r#"<c:majorUnit val="10"/>"#,
    ] {
        assert!(ours.contains(kept), "{kept}");
        assert!(theirs.contains(kept), "{kept}");
    }
    // What was not edited stays as Excel wrote it: South's id, the axes'
    // fonts, the chart's own style.
    for kept in [
        "{00000001-4406-4056-B660-5CD669C5A677}",
        r#"<a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0">"#,
        r#"<c:style val="2"/>"#,
    ] {
        assert!(ours.contains(kept), "{kept}");
    }
    let lines = xml(&path, 2);
    assert!(
        lines.contains(r#"<a:ln w="50800" cap="rnd"><a:solidFill><a:srgbClr val="00B050"/>"#),
        "{lines}"
    );
    // The new line takes the look of the one before it, in its own accent.
    assert!(lines.contains(
        r#"<c:spPr><a:ln w="28575" cap="rnd"><a:solidFill><a:schemeClr val="accent3"/>"#
    ));

    // Saved again, nothing changes.
    let book = zcel_io::load(&path).unwrap().book;
    let again = dir.path().join("again.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &again, Some(&path)).unwrap();
    for n in [1, 2] {
        assert_eq!(xml(&again, n), xml(&path, n), "chart{n}");
    }
}

/// Gives the charts of `chart-style-src.xlsx` the edits Excel made in
/// `chart-style-edited.xlsx` (see `make-chart-style.ps1`) and saves the
/// book into `path`.
fn edit_chart_styles_as_excel_did(path: &Path) {
    let source = fixtures().join("chart-style-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let charts: Vec<(zcel_core::DrawingId, Chart)> = book
        .drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
            _ => None,
        })
        .collect();
    let [(columns_id, columns), (pie_id, pie), (mono_id, mono)] = &charts[..] else {
        panic!("three charts")
    };
    let mut c = columns.clone();
    c.set_axis_input(AxisPart::Category, AxisField::Title, "=Sales!$G$1")
        .unwrap();
    assert!(c.set_point_color(0, 1, Some(0xFF0000)));
    for (field, input) in [
        (AxisField::Min, "0"),
        (AxisField::Max, "40"),
        (AxisField::MajorUnit, "10"),
        (AxisField::Format, "0.0"),
        (AxisField::Title, "West units"),
    ] {
        c.set_axis_input(AxisPart::SecondaryValue, field, input)
            .unwrap();
    }
    let ids = (*columns_id, *pie_id, *mono_id);
    let (mut p, mut m) = (pie.clone(), mono.clone());
    assert!(book.set_chart(s, ids.0, c));

    assert!(p.set_point_color(0, 2, Some(0x00B050)));
    p.set_palette(11);
    assert!(book.set_chart(s, ids.1, p));

    m.set_palette(14);
    let n = m.add_series();
    m.set_series_input(n, SeriesPart::Name, "=Sales!$D$1")
        .unwrap();
    m.set_series_input(n, SeriesPart::Values, "=Sales!$D$2:$D$5")
        .unwrap();
    m.set_series_input(n, SeriesPart::Categories, "=Sales!$A$2:$A$5")
        .unwrap();
    assert!(book.set_chart(s, ids.2, m));
    zcel_io::save_as(&book, s, path, Some(&source)).unwrap();
}

/// What the style edits change in a chart, as zcel reads and draws it:
/// the palette, each series' colour and its points', and the axes'
/// titles (as typed, and as drawn), bounds, units and formats.
fn style_look(book: &Book, chart: &Chart) -> String {
    let sheet = book.first_sheet();
    let data = book.chart_data(sheet, chart);
    let mut out = format!("palette {}\n", chart.palette);
    for (n, (s, d)) in chart
        .all_series()
        .zip(data.plots.iter().flatten())
        .enumerate()
    {
        let count = d.values.len() as u32;
        let points: Vec<String> = (0..count)
            .filter(|_| chart.series_has_point_colors(n))
            .map(|p| format!("{:06X}", chart.point_color(n, p, count).unwrap()))
            .collect();
        out += &format!(
            "series {} {:?} {:06X} points {}\n",
            s.index,
            d.name,
            chart.series_color(n).unwrap(),
            points.join(" ")
        );
    }
    for axis in [
        AxisPart::Category,
        AxisPart::Value,
        AxisPart::SecondaryValue,
    ] {
        let fields: Vec<String> = [
            AxisField::Title,
            AxisField::Min,
            AxisField::Max,
            AxisField::MajorUnit,
            AxisField::Format,
        ]
        .iter()
        .map(|&f| chart.axis_input(axis, f))
        .collect();
        out += &format!("{axis:?} {fields:?}\n");
    }
    out + &format!("titles drawn {:?}\n", data.axis_titles)
}

fn style_looks(path: &Path) -> Vec<String> {
    let book = zcel_io::load(path).unwrap().book;
    let s = book.first_sheet();
    book.drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some(style_look(&book, c)),
            _ => None,
        })
        .collect()
}

/// zcel's chart style edits against Excel's: an axis title read from a
/// cell, a column and a slice given colours of their own, the secondary
/// value axis given a title, bounds, a unit and a format, Colorful Palette
/// 2 on a pie and Monochromatic Palette 1 on columns with a series added.
/// The charts read and draw the same, and the parts have Excel's
/// references, points, colours and palettes.
#[test]
fn chart_styles_colours_and_axes_match_excel() {
    let source = fixtures().join("chart-style-src.xlsx");
    let excel = fixtures().join("chart-style-edited.xlsx");
    // Excel's value axis title reads a cell, shown with its text.
    let src = style_looks(&source);
    assert!(src[0].contains(r#"Value ["=Sales!$F$1""#), "{}", src[0]);
    assert!(src[0].contains(r#"Some("Amount (GBP)")"#), "{}", src[0]);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("styled.xlsx");
    edit_chart_styles_as_excel_did(&path);
    let (ours, theirs) = (style_looks(&path), style_looks(&excel));
    for (o, t) in ours.iter().zip(&theirs) {
        assert_eq!(o, t);
    }
    assert_eq!(ours.len(), 3);

    let xml = |p: &Path, n: u32| part_text(p, &format!("xl/charts/chart{n}.xml"));
    let (columns, pie, mono) = (xml(&path, 1), xml(&path, 2), xml(&path, 3));
    // The category title is a reference with its cache, as Excel's.
    for kept in [
        r#"<c:title><c:tx><c:strRef><c:f>Sales!$G$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Month of sale</c:v></c:pt></c:strCache></c:strRef></c:tx>"#,
        r#"<c:dPt><c:idx val="1"/><c:invertIfNegative val="0"/><c:bubble3D val="0"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#,
        r#"<c:max val="40"/><c:min val="0"/>"#,
        r#"<c:majorUnit val="10"/>"#,
    ] {
        assert!(columns.contains(kept), "{kept}");
    }
    // The palette's colours, written as Excel writes them.
    for (part, kept) in [
        (
            &pie,
            r#"<a:schemeClr val="accent1"><a:lumMod val="60000"/></a:schemeClr>"#,
        ),
        (&pie, r#"<a:srgbClr val="00B050"/>"#),
        (
            &mono,
            r#"<a:schemeClr val="accent1"><a:shade val="65000"/></a:schemeClr>"#,
        ),
        (
            &mono,
            r#"<a:schemeClr val="accent1"><a:tint val="65000"/></a:schemeClr>"#,
        ),
        (&mono, r#"<c14:style val="103"/>"#),
        (&mono, r#"<c:style val="3"/>"#),
    ] {
        assert!(part.contains(kept), "{kept}");
        let theirs = if std::ptr::eq(part, &pie) {
            xml(&excel, 2)
        } else {
            xml(&excel, 3)
        };
        assert!(theirs.contains(kept), "Excel: {kept}");
    }
    let colors = |p: &Path, n: u32| part_text(p, &format!("xl/charts/colors{n}.xml"));
    for n in [1, 2, 3] {
        assert_eq!(colors(&path, n), colors(&excel, n), "colors{n}");
    }

    // Saved again, nothing changes.
    let book = zcel_io::load(&path).unwrap().book;
    let again = dir.path().join("again.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &again, Some(&path)).unwrap();
    for n in [1, 2, 3] {
        assert_eq!(xml(&again, n), xml(&path, n), "chart{n}");
    }
}

/// Excel's editable ranges and their passwords, and its sheet on which
/// only unlocked cells may be selected.
#[test]
fn excels_range_passwords_are_read_and_open_their_ranges() {
    let mut book = zcel_io::load(&fixtures().join("protection.xlsx"))
        .unwrap()
        .book;
    let s = book.sheet_by_name("Ranges").unwrap();
    let ranges = book.protected_ranges(s);
    let named: Vec<(&str, String, bool)> = ranges
        .iter()
        .map(|r| {
            (
                r.name.as_str(),
                r.ranges[0].to_string(),
                r.password.is_some(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            ("One", "A1:A3".to_owned(), true),
            ("Same", "C1:C3".to_owned(), true),
            ("Two", "E1:E3".to_owned(), true),
            ("Open", "G1:G3".to_owned(), false),
        ]
    );
    // Excel's SHA-512 hashes, salted and spun 100,000 times.
    assert_eq!(
        ranges[0].password.as_ref().unwrap().verify("one"),
        Some(true)
    );
    assert_eq!(
        ranges[2].password.as_ref().unwrap().verify("one"),
        Some(false)
    );
    assert!(book.cell_locked(s, at("A1")) && !book.cell_locked(s, at("G2")));
    assert!(!book.cell_locked(s, at("B2")), "B2 is unlocked");
    assert_eq!(book.range_to_unlock(s, at("C2")), Some("Same"));
    // As in Excel, "one" opens both ranges under it, and only those.
    assert_eq!(book.unlock_ranges(s, "one"), Some(2));
    assert!(!book.cell_locked(s, at("A1")) && !book.cell_locked(s, at("C3")));
    assert!(book.cell_locked(s, at("E1")));
    let select = book.sheet_by_name("Select").unwrap();
    let p = book.active_protection(select).unwrap();
    assert!(!p.select_locked_cells && p.select_unlocked_cells);
}

/// Each sparkline group of a sheet: its kind, its series colour and its
/// cells in order, the groups sorted, as files from Excel and zcel
/// compare (neither the order of the groups nor of the cells in one
/// shows).
fn sparkline_groups(book: &Book, sheet: SheetId) -> Vec<(String, u32, Vec<String>)> {
    let mut groups: Vec<(String, u32, Vec<String>)> = book
        .sparklines(sheet)
        .map(|s| s.groups().to_vec())
        .unwrap_or_default()
        .iter()
        .map(|g| {
            let mut cells: Vec<String> = g.sparklines.iter().map(|s| s.at.to_string()).collect();
            cells.sort();
            (format!("{:?}", g.kind), g.colors.series.to_rgb(), cells)
        })
        .collect();
    groups.sort();
    groups
}

/// Excel's Group (F1:G7, F5 active), then Ungroup (F2:F4), and Clear
/// Selected Sparkline Groups (F5) on the source, done in zcel: the same
/// groups, with the same settings.
#[test]
fn sparkline_groups_come_together_and_apart_as_in_excel() {
    let load = |name: &str| zcel_io::load(&fixtures().join(name)).unwrap().book;
    let mut book = load("sparkline-groups-src.xlsx");
    let s = book.first_sheet();
    let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
    let excel = |name: &str| {
        let book = load(name);
        sparkline_groups(&book, book.first_sheet())
    };
    assert!(book.group_sparklines(s, range("F1", "G7"), at("F5")));
    assert_eq!(sparkline_groups(&book, s), excel("sparkline-grouped.xlsx"));
    let grouped = book.sparkline_group_at(s, at("F1")).unwrap();
    assert!(grouped.high && !grouped.markers, "the columns' settings");
    assert!(book.ungroup_sparklines(s, range("F2", "F4")));
    assert_eq!(
        sparkline_groups(&book, s),
        excel("sparkline-ungrouped.xlsx")
    );

    let mut book = load("sparkline-groups-src.xlsx");
    assert!(book.clear_sparkline_groups(s, CellRange::single(at("F5"))));
    assert_eq!(
        sparkline_groups(&book, s),
        excel("sparkline-groups-cleared.xlsx")
    );
}

/// Each of the 36 styles of Excel's gallery, given by Excel to the group
/// in row n, against zcel's: the same theme colours and tints (to the
/// millionth zcel keeps) or the same fixed colours, and the axis kept.
#[test]
fn sparkline_styles_are_the_colours_excel_writes() {
    let book = zcel_io::load(&fixtures().join("sparkline-styles.xlsx"))
        .unwrap()
        .book;
    let s = book.first_sheet();
    let theme = book.theme_colors();
    let same = |a: zcel_core::Color, b: zcel_core::Color| {
        a.to_rgb() == b.to_rgb()
            && match (a.theme(), b.theme()) {
                (Some((i, t)), Some((j, u))) => i == j && (t - u).abs() < 1e-6,
                (None, None) => true,
                _ => false,
            }
    };
    for (n, style) in zcel_core::SPARKLINE_STYLES.iter().enumerate() {
        let cell = CellRef::new(n as u32, 5);
        let group = book.sparkline_group_at(s, cell).unwrap();
        let name = book.display(s, CellRef::new(n as u32, 7)).unwrap();
        assert!(
            name.contains(&format!("Sparkline Style {}", style.name)),
            "{name} is not {}",
            style.name
        );
        let ours = style.apply(group.colors, &theme);
        let c = &group.colors;
        for (slot, excel, zcel) in [
            ("series", c.series, ours.series),
            ("negative", c.negative, ours.negative),
            ("axis", c.axis, ours.axis),
            ("markers", c.markers, ours.markers),
            ("first", c.first, ours.first),
            ("last", c.last, ours.last),
            ("high", c.high, ours.high),
            ("low", c.low, ours.low),
        ] {
            assert!(
                same(excel, zcel),
                "{}: {slot} {excel:?} {zcel:?}",
                style.name
            );
        }
    }
    let first = book.sparkline_group_at(s, at("F1")).unwrap();
    assert_eq!(
        first.colors.axis.to_rgb(),
        0xFF0000,
        "the axis kept its red"
    );
}

/// Excel's sparklines, laid out by zcel in a cell the size of Excel's
/// picture of it (338 by 81 pixels, at 150%), against where Excel drew
/// them in that picture.
#[test]
fn sparklines_are_spaced_by_date_as_excel_spaces_them() {
    let book = zcel_io::load(&fixtures().join("sparkline-dates.xlsx"))
        .unwrap()
        .book;
    let sheet = book.first_sheet();
    let size = (338., 81.);
    let laid_out = |cell: &str| {
        let group = book.sparkline_group_at(sheet, at(cell)).unwrap();
        let sparkline = group.sparklines.iter().find(|s| s.at == at(cell)).unwrap();
        let values = book.sparkline_values(sheet, group, sparkline);
        let dates = book.sparkline_dates(sheet, group);
        zcel_core::sparkline_layout(group, &values, dates.as_deref(), None, size)
    };
    let near = |zcel: &[f32], excel: &[f32]| {
        zcel.len() == excel.len() && zcel.iter().zip(excel).all(|(a, b)| (a - b).abs() <= 1.5)
    };

    // Columns a day's slot wide, 32 slots across, as Excel drew them.
    let g2 = book.sparkline_group_at(sheet, at("G2")).unwrap();
    assert_eq!(g2.date_axis.as_deref(), Some("Data!A1:E1"));
    let centres: Vec<f32> = column_centres(&laid_out("G2"))
        .iter()
        .map(|c| c.0)
        .collect();
    let excel = [7.5, 18., 101., 111.5, 329.5];
    assert!(near(&centres, &excel), "{centres:?} against {excel:?}");

    // A line through the same dates: Excel's runs from 7 to 330.
    let line = laid_out("F2");
    let Some(zcel_core::chart::Mark::Line { points, .. }) = line.first() else {
        panic!("a line: {line:?}")
    };
    let xs: Vec<f32> = points.iter().map(|p| p.0).collect();
    assert!(near(&[xs[0], xs[4]], &[7.5, 330.]), "{xs:?}");

    // The value whose date is missing is left out: four points.
    let Some(zcel_core::chart::Mark::Line { points, .. }) = laid_out("H2").first().cloned() else {
        panic!("a line")
    };
    assert_eq!(points.len(), 4);

    // Right to left, the last value at the left in the last point's
    // colour (green), the first at the right in the first's; Excel's
    // columns are 48 pixels wide, centred at 35.5 and 301.5.
    let bars = column_centres(&laid_out("F3"));
    assert_eq!(bars[0].1, 0x00FF00);
    assert_eq!(bars[4].1, 0xD00000);
    assert!(near(&[bars[0].0, bars[4].0], &[35.5, 301.5]), "{bars:?}");

    // Every option, as Excel set it.
    let all = book.sparkline_group_at(sheet, at("G3")).unwrap();
    assert!(all.markers && all.high && all.low && all.first && all.last && all.negative);
    assert!(all.show_axis && all.right_to_left && all.show_hidden);
    assert_eq!(all.colors.high.to_rgb(), 0x00FF00);
    assert_eq!(all.min, zcel_core::AxisBound::Custom(-5.));
    assert_eq!(all.max, zcel_core::AxisBound::Group);
    assert_eq!(all.empty_as, zcel_core::EmptyAs::Span);
    assert_eq!(all.line_weight, Some(1.5));
}

/// Moves the cells of `range` on `from` to `to` on `sheet`, inputs only,
/// as the cut and paste it stands for leaves them.
fn move_cells(book: &mut Book, from: SheetId, range: CellRange, sheet: SheetId, to: CellRef) {
    let moved = book.inputs_in(from, range);
    let mut edits: Vec<(SheetId, CellRef, String)> = moved
        .iter()
        .map(|(at, _)| (from, *at, String::new()))
        .collect();
    for (at, input) in moved {
        let landed = CellRef::new(
            to.row + at.row - range.start.row,
            to.col + at.col - range.start.col,
        );
        edits.push((sheet, landed, input.into_owned()));
    }
    book.apply(&edits);
}

/// An edit of a book, as a test makes it.
type BookEdit = fn(&mut Book);

/// Excel's edits of `chart-ranges-src.xlsx`, made by
/// `tools/oracle/windows/make-chart-ranges.ps1`, each made the way the
/// app makes it: the cells moved and the charts' ranges following.
const CHART_RANGE_EDITS: [(&str, BookEdit); 6] = [
    ("cut", |b| {
        let d = b.sheet_by_name("Data").unwrap();
        let range = CellRange::new(at("B1"), at("B5"));
        move_cells(b, d, range, d, at("E1"));
        b.move_chart_ranges(d, range, d, at("E1"));
    }),
    ("cut-over", |b| {
        let d = b.sheet_by_name("Data").unwrap();
        let range = CellRange::new(at("F1"), at("F1"));
        move_cells(b, d, range, d, at("B1"));
        b.move_chart_ranges(d, range, d, at("B1"));
    }),
    ("cut-away", |b| {
        let d = b.sheet_by_name("Data").unwrap();
        let o = b.sheet_by_name("Other").unwrap();
        let range = CellRange::new(at("B1"), at("B5"));
        move_cells(b, d, range, o, at("D1"));
        b.move_chart_ranges(d, range, o, at("D1"));
    }),
    ("inserted", |b| {
        let d = b.sheet_by_name("Data").unwrap();
        move_cells(b, d, CellRange::new(at("B3"), at("B5")), d, at("B4"));
        let edit = LineEdit::insert(Axis::Rows, 2, 1);
        b.shift_cells_in_charts(d, &edit, (1, 1));
    }),
    ("deleted", |b| {
        let d = b.sheet_by_name("Data").unwrap();
        let edits: Vec<_> = (2..=5)
            .map(|r| (d, at(&format!("B{r}")), String::new()))
            .collect();
        b.apply(&edits);
        let edit = LineEdit::delete(Axis::Rows, 1, 4);
        b.shift_cells_in_charts(d, &edit, (1, 1));
    }),
    ("sheet-deleted", |b| {
        let o = b.sheet_by_name("Other").unwrap();
        b.take_sheet(o).unwrap();
    }),
];

/// Each formula of each chart part in the file, by part, with the
/// content of the cache after it.
fn chart_ranges(path: &Path) -> Vec<(String, Vec<(String, String)>)> {
    let mut parts: Vec<String> = zip_names(path)
        .into_iter()
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
        .collect();
    parts.sort();
    parts
        .into_iter()
        .map(|part| {
            let xml = part_text(path, &part);
            let mut out = Vec::new();
            let mut rest = xml.as_str();
            while let Some(at) = rest.find("<c:f>") {
                rest = &rest[at + 5..];
                let end = rest.find("</c:f>").unwrap();
                let formula = rest[..end].to_owned();
                rest = &rest[end + 6..];
                let cache = ["<c:numCache>", "<c:strCache>"]
                    .iter()
                    .find(|open| rest.starts_with(**open))
                    .map(|open| {
                        let close = open.replace('<', "</");
                        let inner = &rest[open.len()..];
                        inner[..inner.find(&close).unwrap()].to_owned()
                    })
                    .unwrap_or_default();
                out.push((formula, cache));
            }
            (part, out)
        })
        .collect()
}

/// Chart ranges follow cells cut, cut over, cut to another sheet, and
/// moved by Insert and Delete Cells, and a deleted sheet's become
/// `#REF!`, as Excel 365 for Windows rewrote the same charts' parts, with
/// the caches Excel writes after them. Excel leaves the caches of a chart
/// on a sheet not shown as they were when its cells are lost, until it
/// draws the chart; zcel's are those Excel writes once it has.
#[test]
fn charts_follow_moved_and_lost_cells_as_in_excel() {
    let source = fixtures().join("chart-ranges-src.xlsx");
    let dir = tempfile::tempdir().unwrap();
    for (name, edit) in CHART_RANGE_EDITS {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let out = dir.path().join(format!("{name}.xlsx"));
        let sheet = book.first_sheet();
        zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
        let theirs = chart_ranges(&fixtures().join(format!("chart-ranges-{name}.xlsx")));
        let ours = chart_ranges(&out);
        assert_eq!(ours.len(), theirs.len(), "{name}");
        for ((part, ours), (_, theirs)) in ours.iter().zip(&theirs) {
            let formulas =
                |r: &[(String, String)]| r.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>();
            assert_eq!(formulas(ours), formulas(theirs), "{name} {part}");
            let stale = part.ends_with("chart2.xml") && ["cut-over", "deleted"].contains(&name);
            if !stale {
                assert_eq!(ours, theirs, "{name} {part}");
            }
        }
        // Saved again over that file, nothing more changes.
        let again = dir.path().join(format!("{name}-again.xlsx"));
        zcel_io::save_as(&book, sheet, &again, Some(&out)).unwrap();
        assert_eq!(chart_ranges(&again), ours, "{name}");
    }
}

/// The scale, bar and icon set elements of a sheet part (Excel 2007's and
/// the Excel 2010 extension's), in the order written, without the ids and
/// priorities each writer numbers afresh.
fn rule_elements(path: &Path) -> Vec<String> {
    let xml = part_text(path, "xl/worksheets/sheet1.xml");
    let mut found = Vec::new();
    for tag in [
        "dataBar",
        "colorScale",
        "iconSet",
        "x14:dataBar",
        "x14:iconSet",
    ] {
        let close = format!("</{tag}>");
        let mut from = 0;
        while let Some(i) = xml[from..].find(&format!("<{tag}")).map(|i| i + from) {
            from = i + 1;
            let next = xml.as_bytes()[i + tag.len() + 1];
            if next != b' ' && next != b'>' {
                continue;
            }
            let end = xml[i..].find(&close).map(|e| i + e + close.len()).unwrap();
            found.push((i, xml[i..end].to_owned()));
        }
    }
    found.sort();
    found.into_iter().map(|(_, e)| e).collect()
}

/// Every option of Excel's Edit Formatting Rule dialog for data bars,
/// colour scales and icon sets, set by Excel (`cf-options.xlsx`, from
/// `make-cond-formats.ps1`), is read as Excel meant it and written back
/// as Excel wrote it, into Excel's file and into a new one.
#[test]
fn scale_bar_and_icon_options_are_read_and_written_as_excel_wrote_them() {
    use zcel_core::{
        BarAxis, BarDirection, Color, DataBar, IconStyle, Rule, Threshold, ThresholdKind,
    };
    let source = fixtures().join("cf-options.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let rules = book.conditional_rules(sheet);
    let rule_on = |col: &str| {
        &rules
            .iter()
            .find(|r| r.ranges_text() == format!("{col}1:{col}7"))
            .unwrap_or_else(|| panic!("a rule on {col}"))
            .rule
    };
    let Rule::DataBar(menu) = rule_on("A") else {
        panic!("a bar")
    };
    assert_eq!(
        *menu,
        DataBar::excel(Color::rgb(0x638EC6)),
        "the menu's bar"
    );
    let Rule::DataBar(bar) = rule_on("B") else {
        panic!()
    };
    assert_eq!(
        (bar.min.kind, bar.max.kind, bar.gradient, bar.show_value),
        (ThresholdKind::Min, ThresholdKind::Max, false, false)
    );
    assert_eq!(
        (bar.border_color, bar.negative_color, bar.axis),
        (Some(Color::rgb(0xFF0000)), None, BarAxis::None)
    );
    let Rule::DataBar(bar) = rule_on("C") else {
        panic!()
    };
    assert_eq!(bar.min, Threshold::new(ThresholdKind::Number, "-30"));
    assert_eq!(bar.max, Threshold::new(ThresholdKind::Percent, "80"));
    assert_eq!(
        (bar.axis, bar.axis_color, bar.negative_color),
        (
            BarAxis::Midpoint,
            Some(Color::rgb(0x00B050)),
            Some(Color::rgb(0x7030A0))
        )
    );
    let Rule::DataBar(bar) = rule_on("E") else {
        panic!()
    };
    assert_eq!(bar.direction, BarDirection::RightToLeft);
    assert_eq!(bar.negative_border_color, Some(Color::rgb(0xFFFF00)));
    let Rule::DataBar(bar) = rule_on("F") else {
        panic!()
    };
    assert_eq!(
        (bar.min_length, bar.max_length, bar.direction),
        (5, 80, BarDirection::LeftToRight)
    );
    let Rule::ColorScale(points) = rule_on("H") else {
        panic!("a scale")
    };
    assert_eq!(
        points
            .iter()
            .map(|p| p.threshold.clone())
            .collect::<Vec<_>>(),
        [
            Threshold::min(),
            Threshold::new(ThresholdKind::Formula, "$N$2"),
            Threshold::percentile(95.)
        ]
    );
    assert_eq!(points[1].color, Color::rgb(0x123456));
    let Rule::IconSet(set) = rule_on("I") else {
        panic!("icons")
    };
    assert!(set.reverse && !set.show_value);
    assert!(!set.thresholds[1].inclusive && set.thresholds[2].inclusive);
    let Rule::IconSet(set) = rule_on("J") else {
        panic!()
    };
    assert_eq!(
        set.custom.as_deref(),
        Some(
            &[
                None,
                Some((IconStyle::RedToBlack4, 2)),
                Some((IconStyle::ArrowsGray3, 1))
            ][..]
        )
    );

    let excel = rule_elements(&source);
    let dir = tempfile::tempdir().unwrap();
    for into_excels in [true, false] {
        let out = dir.path().join(format!("{into_excels}.xlsx"));
        zcel_io::save_as(&book, sheet, &out, into_excels.then_some(source.as_path())).unwrap();
        let ours = rule_elements(&out);
        assert_eq!(ours.len(), excel.len());
        for (ours, excel) in ours.iter().zip(&excel) {
            assert_eq!(ours, excel);
        }
        let again = zcel_io::load(&out).unwrap().book;
        assert_eq!(again.conditional_rules(again.first_sheet()), rules);
    }
}

/// The rules Excel's New Formatting Rule dialog makes with OK pressed
/// on each rule type as it opens (`new-rules.xlsx`, from
/// `make-new-rules.ps1`) are read as Excel meant them, with no format,
/// and written back as Excel wrote them: no `dxfId`, and no `dxf` made.
#[test]
fn rules_of_excels_new_rule_dialog_are_read_and_written_as_excel_wrote_them() {
    use zcel_core::{Color, Rule, ScalePoint, StylePatch, Threshold};
    let source = fixtures().join("new-rules.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let rules = book.conditional_rules(sheet).to_vec();
    let point = |threshold, rgb| ScalePoint {
        threshold,
        color: Color::rgb(rgb),
    };
    let expected = [
        ("D1:D7", Rule::Duplicates { unique: false }),
        (
            "C1:C7",
            Rule::Average {
                below: false,
                or_equal: false,
                std_dev: 0,
            },
        ),
        (
            "B1:B7",
            Rule::Top {
                bottom: false,
                percent: false,
                rank: 10,
            },
        ),
        (
            "A1:A7",
            Rule::ColorScale(vec![
                point(Threshold::min(), 0xFF7128),
                point(Threshold::max(), 0xFFEF9C),
            ]),
        ),
    ];
    assert_eq!(rules.len(), expected.len());
    for (rule, (ranges, made)) in rules.iter().zip(&expected) {
        assert_eq!(rule.ranges_text(), *ranges);
        assert_eq!(rule.rule, *made, "{ranges}");
        assert_eq!(rule.format, StylePatch::default(), "{ranges}: no format");
        assert!(!rule.stop_if_true);
    }
    // Every `conditionalFormatting` of the sheet, by its cells: Excel
    // writes them in the order of the cells and zcel in the rules'.
    let written = |path: &Path| {
        let xml = part_text(path, "xl/worksheets/sheet1.xml");
        let close = "</conditionalFormatting>";
        let from = xml.find("<conditionalFormatting").unwrap();
        let to = xml.rfind(close).unwrap();
        let mut each: Vec<String> = xml[from..to].split(close).map(str::to_owned).collect();
        each.sort();
        each
    };
    let excel = written(&source);
    let dir = tempfile::tempdir().unwrap();
    for into_excels in [true, false] {
        let out = dir.path().join(format!("{into_excels}.xlsx"));
        zcel_io::save_as(&book, sheet, &out, into_excels.then_some(source.as_path())).unwrap();
        let ours = written(&out);
        assert_eq!(ours, excel);
        assert!(ours.iter().all(|rule| !rule.contains("dxfId")));
        let styles = part_text(&out, "xl/styles.xml");
        assert!(!styles.contains("<dxf>"), "no format, no dxf");
        let again = zcel_io::load(&out).unwrap().book;
        assert_eq!(again.conditional_rules(again.first_sheet()), rules);
    }
}

/// What `cf-shown.xlsx`'s cells show, as Excel wrote it on its last sheet
/// (from `make-cf-shown.ps1`), and as zcel shows them now: a line for each
/// cell, with its sheet, address, fill, bold, italic, struck through, and
/// text.
fn shown_by_rules(book: &zcel_core::Book) -> (Vec<String>, Vec<String>) {
    let list = book.sheet_by_name("Shown").unwrap();
    let read = |row, col| book.display(list, CellRef::new(row, col));
    let mut excel = Vec::new();
    let mut ours = Vec::new();
    for row in 0..book.used_range(list).unwrap().rows() {
        let line: Vec<String> = (0..7).map(|c| read(row, c).unwrap_or_default()).collect();
        let sheet = book.sheet_by_name(&line[0]).unwrap();
        let at: CellRef = line[1].parse().unwrap();
        let mut style = book.style_at(sheet, at);
        let mut format = book.format_at(sheet, at).cloned();
        if let Some(look) = book.conditional_at(sheet, at) {
            look.style.apply(&mut style);
            format = look.number_format.or(format);
        }
        let fill = match (style.fill_background, style.fill) {
            // Excel tells a pattern's background.
            (Some(c), _) | (None, Some(c)) => format!("{:06X}", c.to_rgb()),
            _ => "-".to_owned(),
        };
        let text = book.shown_in(sheet, at, format.as_ref());
        let flag = |on: bool| i32::from(on).to_string();
        let mine = [
            line[0].clone(),
            line[1].clone(),
            // A rule's gradient is kept in the file and not drawn.
            if line[2] == "gradient" {
                line[2].clone()
            } else {
                fill
            },
            flag(style.bold),
            flag(style.italic),
            flag(style.strikethrough),
            text.unwrap_or_default(),
        ];
        excel.push(line.join("|"));
        ours.push(mine.join("|"));
    }
    (excel, ours)
}

/// Conditional formats show what Excel shows, and are saved with all that
/// Excel wrote of them: number formats, pattern and gradient fills, bold
/// turned off.
#[test]
fn conditional_formats_show_what_excel_shows_and_keep_their_formats() {
    let source = fixtures().join("cf-shown.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let (excel, ours) = shown_by_rules(&book);
    assert_eq!(excel.len(), 270);
    let differ: Vec<_> = excel.iter().zip(&ours).filter(|(a, b)| a != b).collect();
    assert!(differ.is_empty(), "Excel, zcel: {differ:#?}");

    // Each rule's `dxf`, by the rule; the numbers of number formats are
    // the file's own business.
    let formats = |path: &Path| {
        let styles = part_text(path, "xl/styles.xml");
        let from = styles.find("<dxfs").unwrap();
        let to = styles.find("</dxfs>").unwrap();
        let dxfs: Vec<&str> = styles[from..to].split("<dxf>").skip(1).collect();
        let mut out = Vec::new();
        for part in ["sheet1", "sheet2", "sheet3"] {
            let xml = part_text(path, &format!("xl/worksheets/{part}.xml"));
            for rule in xml.split("<cfRule ").skip(1) {
                let value = |name: &str| {
                    let (_, rest) = rule.split_once(&format!(" {name}=\""))?;
                    rest.split_once('"').map(|(v, _)| v.to_owned())
                };
                let dxf = value("dxfId").map(|id| dxfs[id.parse::<usize>().unwrap()]);
                let mut dxf = dxf.unwrap_or_default().to_owned();
                if let Some((head, tail)) = dxf.split_once("numFmtId=\"") {
                    dxf = format!("{head}{}", tail.split_once('"').unwrap().1);
                }
                let priority: u32 = value("priority").unwrap().parse().unwrap();
                out.push((part, priority, dxf));
            }
        }
        out.sort();
        let ranked = out.into_iter().map(|(part, _, dxf)| (part, dxf));
        ranked.collect::<Vec<_>>()
    };
    let excels = formats(&source);
    let dir = tempfile::tempdir().unwrap();
    for into_excels in [true, false] {
        let out = dir.path().join(format!("{into_excels}.xlsx"));
        zcel_io::save_as(&book, sheet, &out, into_excels.then_some(source.as_path())).unwrap();
        assert_eq!(formats(&out), excels);
        let again = zcel_io::load(&out).unwrap().book;
        assert_eq!(shown_by_rules(&again).1, ours);
    }

    // A format changed is written as it now is, and only that one.
    let mut edited = book.clone();
    let at = |r: &zcel_core::ConditionalRule, range: &str| r.ranges_text() == range;
    let rules = edited.conditional_rules(sheet);
    let index = rules.iter().position(|r| at(r, "C1:C4")).unwrap();
    let mut rule = rules[index].clone();
    rule.format.bold = Some(false);
    rule.number_format = Some(zcel_core::NumberFormat::new("0\" <&>\""));
    edited
        .replace_conditional_rule(sheet, index, rule.clone())
        .unwrap();
    let out = dir.path().join("edited.xlsx");
    zcel_io::save_as(&edited, sheet, &out, Some(&source)).unwrap();
    let mut expected = excels;
    expected[index].1 = r#"<font><b val="0"/></font><numFmt  formatCode="0&quot; &lt;&amp;&gt;&quot;"/><fill><patternFill patternType="darkDown"><fgColor rgb="FFFF0000"/><bgColor rgb="FFFFFF00"/></patternFill></fill></dxf>"#.to_owned();
    assert_eq!(formats(&out), expected);
    let again = zcel_io::load(&out).unwrap().book;
    let read = &again.conditional_rules(again.first_sheet())[index];
    assert_eq!(
        (read.format, &read.number_format),
        (rule.format, &rule.number_format)
    );
}

/// Where Excel draws each bar of `cf-bars.xlsx` (from
/// `make-cond-formats.ps1`), measured on its pictures of the columns: the
/// first and last pixel of each bar, the cell's bar area being 340 pixels
/// across (`None` where nothing is drawn), and where the axis is.
/// A column of `cf-bars.xlsx`: its letter, each row's bar as its first and
/// last pixel, and the axis's pixel.
type BarColumn = (&'static str, [Option<(u16, u16)>; 7], Option<u16>);

const EXCEL_BARS: [BarColumn; 12] = [
    // Axis where the numbers put it, lengths 10 to 90.
    (
        "A",
        [
            Some((17, 143)),
            Some((72, 143)),
            Some((99, 143)),
            Some((143, 160)),
            Some((143, 187)),
            Some((143, 242)),
            Some((143, 323)),
        ],
        Some(143),
    ),
    // Only negative numbers and zero.
    (
        "B",
        [
            Some((18, 306)),
            Some((56, 306)),
            Some((95, 306)),
            Some((154, 306)),
            Some((213, 306)),
            Some((251, 306)),
            Some((308, 324)),
        ],
        Some(306),
    ),
    // Lowest and highest from zero.
    (
        "C",
        [
            Some((0, 16)),
            Some((0, 55)),
            Some((0, 94)),
            Some((0, 152)),
            Some((0, 211)),
            Some((0, 250)),
            Some((0, 289)),
        ],
        None,
    ),
    // Lowest and highest above zero.
    (
        "D",
        [
            Some((0, 33)),
            Some((0, 78)),
            Some((0, 123)),
            Some((0, 169)),
            Some((0, 215)),
            Some((0, 260)),
            Some((0, 306)),
        ],
        None,
    ),
    // No axis.
    (
        "E",
        [
            Some((0, 33)),
            Some((0, 88)),
            Some((0, 115)),
            Some((0, 142)),
            Some((0, 169)),
            Some((0, 223)),
            Some((0, 306)),
        ],
        None,
    ),
    // The axis in the middle.
    (
        "F",
        [
            Some((63, 171)),
            Some((108, 171)),
            Some((131, 171)),
            Some((170, 188)),
            Some((170, 210)),
            Some((170, 256)),
            Some((170, 323)),
        ],
        Some(170),
    ),
    // Right to left.
    (
        "G",
        [
            Some((198, 323)),
            Some((198, 268)),
            Some((198, 241)),
            Some((180, 196)),
            Some((153, 196)),
            Some((98, 197)),
            Some((17, 197)),
        ],
        Some(197),
    ),
    // Numbers -50 and 100.
    (
        "H",
        [
            Some((35, 123)),
            Some((72, 123)),
            Some((89, 123)),
            Some((124, 142)),
            Some((124, 160)),
            Some((124, 196)),
            Some((124, 251)),
        ],
        Some(124),
    ),
    // Numbers -30 and 80, the whole width: past the ends bars stop.
    (
        "I",
        [
            Some((0, 91)),
            Some((30, 91)),
            Some((61, 91)),
            None,
            Some((92, 122)),
            Some((92, 185)),
            Some((92, 278)),
        ],
        Some(92),
    ),
    // Numbers 20 and 50 over 0 to 70.
    (
        "J",
        [
            None,
            None,
            None,
            Some((0, 169)),
            Some((0, 340)),
            Some((0, 340)),
            Some((0, 340)),
        ],
        None,
    ),
    // No axis, automatic ends, nothing below zero.
    (
        "K",
        [
            Some((0, 33)),
            Some((0, 72)),
            Some((0, 111)),
            Some((0, 169)),
            Some((0, 227)),
            Some((0, 266)),
            Some((0, 306)),
        ],
        None,
    ),
    // The whole width with an axis.
    (
        "L",
        [
            Some((0, 135)),
            Some((68, 135)),
            Some((102, 135)),
            None,
            Some((136, 169)),
            Some((136, 238)),
            Some((136, 340)),
        ],
        Some(136),
    ),
];

/// zcel draws data bars and their axis where Excel 365 for Windows draws
/// them, for every axis setting, lengths, ends and direction, negative
/// bars in their own colour.
#[test]
fn data_bars_and_their_axis_sit_where_excel_draws_them() {
    use zcel_core::Color;
    let book = zcel_io::load(&fixtures().join("cf-bars.xlsx"))
        .unwrap()
        .book;
    let sheet = book.first_sheet();
    let near = |ours: f32, px: u16| (ours - f32::from(px) / 340.).abs() < 0.012;
    for (col, rows, axis) in EXCEL_BARS {
        for (r, expected) in rows.iter().enumerate() {
            let cell = format!("{col}{}", r + 1);
            let look = book.conditional_at(sheet, at(&cell)).unwrap();
            assert!(look.hide_value, "{cell}: bar only");
            let bar = look.bar.unwrap_or_else(|| panic!("{cell} has a bar"));
            match expected {
                Some((start, end)) => assert!(
                    near(bar.start, *start) && near(bar.end, *end),
                    "{cell}: {:.3}..{:.3}, Excel {:.3}..{:.3}",
                    bar.start,
                    bar.end,
                    f32::from(*start) / 340.,
                    f32::from(*end) / 340.
                ),
                None => assert!(bar.length() < 0.01, "{cell}: nothing drawn"),
            }
            match (axis, bar.axis) {
                (Some(px), Some((ours, color))) => {
                    assert!(near(ours, px), "{cell}: axis {ours:.3}");
                    assert_eq!(color, Color::rgb(0), "{cell}: Excel's axis is black");
                }
                (None, None) => {}
                (theirs, ours) => panic!("{cell}: axis {ours:?}, Excel {theirs:?}"),
            }
            let negative = matches!(
                book.get(sheet, at(&cell)),
                Some(zcel_core::CellValue::Number(n)) if *n < 0.
            );
            let red = Color::rgb(0xFF0000);
            assert_eq!(bar.color == red, negative, "{cell}: negative colour");
        }
    }
}

/// Each `<filterColumn>` of a sheet's part, its `dxfId` replaced by the
/// format it names, so files whose formats are numbered differently
/// compare.
fn filter_columns_with_formats(path: &Path, part: &str) -> Vec<String> {
    let styles = part_text(path, "xl/styles.xml");
    let dxfs: Vec<String> = styles
        .split("<dxfs")
        .nth(1)
        .map(|d| {
            d.split("<dxf>")
                .skip(1)
                .map(|x| x[..x.find("</dxf>").unwrap_or(x.len())].to_owned())
                .collect()
        })
        .unwrap_or_default();
    filter_columns(&part_text(path, part))
        .into_iter()
        .map(|column| match column.split_once(r#"dxfId=""#) {
            Some((head, rest)) => {
                let (n, tail) = rest.split_once('"').unwrap();
                let n: usize = n.parse().unwrap();
                format!("{head}dxf=\"{}\"{tail}", dxfs[n])
            }
            None => column,
        })
        .collect()
}

/// Excel's filters by cell colour, font colour and icon (a conditional
/// format's fill, font and icons among them) and by two custom
/// conditions, applied again by zcel, hide the rows Excel hid, and are
/// written as Excel wrote them, formats and all. Excel's row heights,
/// column widths and editable ranges set through its automation read
/// back as set.
#[test]
fn colour_icon_and_custom_filters_hide_excels_rows_and_are_written_as_excel_writes_them() {
    let source = fixtures().join("dialogs.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheets = book.sheet_ids();
    let mut wrong = Vec::new();
    for &sheet in &sheets {
        if book.auto_filter(sheet).is_none() {
            continue;
        }
        let excel: Vec<u32> = book.hidden_rows(sheet).collect();
        book.filter_rows(sheet);
        let zcel: Vec<u32> = book.hidden_rows(sheet).collect();
        if zcel != excel {
            let rows = |r: &[u32]| r.iter().map(|r| r + 1).collect::<Vec<_>>();
            wrong.push(format!(
                "{}: Excel hid rows {:?}, zcel {:?}",
                book.sheet_name(sheet),
                rows(&excel),
                rows(&zcel)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "
"
        )
    );

    // Written afresh, not into Excel's file, so every format is zcel's.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("dialogs.xlsx");
    zcel_io::save(&book, sheets[0], &out).unwrap();
    for (i, &sheet) in sheets.iter().enumerate() {
        let part = format!("xl/worksheets/sheet{}.xml", i + 1);
        assert_eq!(
            filter_columns_with_formats(&out, &part),
            filter_columns_with_formats(&source, &part),
            "{}",
            book.sheet_name(sheet)
        );
    }

    // Filter by Color offers what the column's cells show, a conditional
    // format's green fill and red font among them, in the order Excel's
    // menu lists them (read from its window): yellow, red, green, No
    // Fill; red, blue, Automatic; Red Down, Yellow Side and Green Up
    // Arrow, No Icon. The icons stop at 60, whose rule above the icon set
    // stops the rules after it.
    use zcel_core::{Color, FilterScope, IconStyle};
    let sheet = book.sheet_by_name("FillYellow").unwrap();
    let colors = book.filter_colors_in(sheet, &FilterScope::Sheet, 0);
    let rgb = |c: &[Option<Color>]| c.iter().map(|c| c.map(|c| c.to_rgb())).collect::<Vec<_>>();
    assert_eq!(
        rgb(&colors.fills),
        [Some(0xFFFF00), Some(0xFF0000), Some(0x00FF00), None]
    );
    assert_eq!(rgb(&colors.fonts), [Some(0xFF0000), Some(0x0000FF), None]);
    let arrows = |i| Some((IconStyle::Arrows3, i));
    assert_eq!(colors.icons, [arrows(0), arrows(1), arrows(2), None]);

    let sizes = book.sheet_by_name("Sizes").unwrap();
    assert!(book.is_row_hidden(sizes, 1) && book.is_col_hidden(sizes, 2));
    let points = |row| book.row_height(sizes, row).map(|h| (h.points, h.custom));
    assert_eq!(points(3), Some((30., true)));
    assert_eq!(points(4), Some((20.25, true)));

    let ranges = book.sheet_by_name("Ranges").unwrap();
    let ranges = book.protected_ranges(ranges);
    let listed: Vec<(&str, Vec<String>)> = ranges
        .iter()
        .map(|r| {
            (
                r.name.as_str(),
                r.ranges.iter().map(|c| c.to_string()).collect(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("Range1", vec!["B2:C4".to_owned()]),
            ("Open", vec!["E1:E4".to_owned(), "G5".to_owned()]),
        ]
    );
    let hash = ranges[0].password.as_ref().unwrap();
    assert_eq!(hash.verify("secret"), Some(true));
    assert!(ranges[1].password.is_none());
}

/// Gives `chart` every element of Add Chart Element's it can have.
fn every_element(chart: &mut Chart) {
    use zcel_core::chart::{
        AxisPart, ChartElement, DataTable, ErrorChoice, LabelChoice, LegendPos, PlotLine,
        TitlePlace, TrendChoice,
    };
    for element in [
        ChartElement::AxisTitle(AxisPart::Category),
        ChartElement::AxisTitle(AxisPart::Value),
        ChartElement::Gridlines(AxisPart::Category),
        ChartElement::Title(Some(TitlePlace::Above)),
        ChartElement::Legend(Some(LegendPos::Right)),
        ChartElement::DataTable(Some(DataTable { keys: true })),
        ChartElement::Lines(PlotLine::Drop),
        ChartElement::Lines(PlotLine::HighLow),
        ChartElement::UpDownBars(true),
        ChartElement::Lines(PlotLine::Series),
        ChartElement::MinorGridlines(AxisPart::Category),
        ChartElement::MinorGridlines(AxisPart::Value),
        ChartElement::DataLabels(Some(LabelChoice::Shown)),
        ChartElement::ErrorBars(Some(ErrorChoice::StandardError)),
    ] {
        chart.pick_element(element);
    }
    for n in chart.trend_series() {
        chart.add_trendline(n, TrendChoice::LinearForecast);
        chart.add_trendline(n, TrendChoice::MovingAverage);
    }
}

#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = out_dir();

    // Filled columns, written as shared formulas: relative, mixed and
    // absolute references, whole columns, text results, a row inserted
    // inside the run and a copy typed over in the middle. The column
    // reading another sheet is written out in full (Excel refuses a
    // shared formula that names a sheet).
    let mut book = Book::new();
    let s = book.first_sheet();
    let data = book.add_sheet(Some("Data 2"), None).unwrap();
    let mut edits = Vec::new();
    for r in 1..=200u32 {
        edits.push((s, CellRef::new(r - 1, 0), r.to_string()));
        edits.push((s, CellRef::new(r - 1, 1), format!("=A{r}*2+$A$1")));
        edits.push((s, CellRef::new(r - 1, 2), format!("=SUM($A$1:A{r})")));
        edits.push((
            s,
            CellRef::new(r - 1, 3),
            format!("=IF(B{r}>100,\"big\",\"small\")"),
        ));
        edits.push((s, CellRef::new(r - 1, 4), format!("='Data 2'!A{r}+A$1")));
        edits.push((s, CellRef::new(r - 1, 5), format!("=$A{r}+A$1-SUM(A:A)")));
        edits.push((data, CellRef::new(r - 1, 0), (r * 10).to_string()));
    }
    book.apply(&edits);
    book.edit_lines(s, zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 50, 2))
        .unwrap();
    book.set_input(s, at("B100"), "=A100*3").unwrap();
    zcel_io::save(&book, s, &out.join("shared-formulas.xlsx")).unwrap();

    // Copies across a row and over a block, written as shared formulas as
    // Excel writes a range filled right and down; copies using a defined
    // name, and text with `!` and `[` in quotes, written shared too; LET,
    // a LAMBDA called in place, a table's row and column and a run of
    // sheets, written out in full.
    let mut book = Book::new();
    let s = book.first_sheet();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    let mut edits = Vec::new();
    for r in 1..=30u32 {
        edits.push((s, CellRef::new(r - 1, 0), r.to_string()));
        edits.push((other, CellRef::new(r - 1, 0), (r * 10).to_string()));
        edits.push((s, CellRef::new(r - 1, 1), format!("=A{r}*Rate")));
        edits.push((s, CellRef::new(r - 1, 2), format!("=A{r}&\"!\"&\"[x]\"")));
        edits.push((s, CellRef::new(r - 1, 3), format!("=LET(x,A{r},x*x)")));
        edits.push((s, CellRef::new(r - 1, 4), format!("=LAMBDA(v,v*2)(A{r})")));
        edits.push((
            s,
            CellRef::new(r - 1, 5),
            format!("=SUM(Sheet1:Other!A{r})"),
        ));
    }
    for c in 7..=12u32 {
        let left = zcel_core::column_name(c - 7);
        let at = CellRef::new(31, c);
        edits.push((s, at, format!("={left}1+{left}$2*Rate")));
        for r in 34..=40u32 {
            edits.push((s, CellRef::new(r - 1, c), format!("=$A{r}*{left}$1")));
        }
    }
    edits.push((s, CellRef::new(0, 20), "Q1".to_owned()));
    for r in 2..=10u32 {
        edits.push((s, CellRef::new(r - 1, 20), (r * 3).to_string()));
    }
    book.apply(&edits);
    book.define_name("Rate", None, "=Sheet1!$A$2").unwrap();
    let column = zcel_core::TableColumn {
        name: "Q1".to_owned(),
        ..Default::default()
    };
    let range = CellRange::new(CellRef::new(0, 20), CellRef::new(9, 20));
    book.add_table(zcel_core::Table::new(s, "Sales", range, vec![column]))
        .unwrap();
    let edits: Vec<_> = (2..=10u32)
        .flat_map(|r| {
            [
                (s, CellRef::new(r - 1, 22), "=Sales[@Q1]*2".to_owned()),
                (s, CellRef::new(r - 1, 23), format!("=SUM(Sales[Q1])+A{r}")),
            ]
        })
        .collect();
    book.apply(&edits);
    zcel_io::save(&book, s, &out.join("shared-formulas-more.xlsx")).unwrap();

    // New charts, one kind per file, then every kind in one book.
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
    let mut all = sales();
    // A stock chart takes more series than there are here: see
    // `chart-forms.xlsx`.
    let kinds = || {
        ChartType::ALL
            .into_iter()
            .filter(|k| *k != ChartType::Stock)
    };
    for (i, kind) in kinds().enumerate() {
        let mut book = sales();
        let sheet = book.first_sheet();
        let chart = book.chart_from_range(sheet, range, kind).unwrap();
        book.add_drawing(sheet, anchor(1), DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        zcel_io::save(
            &book,
            sheet,
            &out.join(format!("chart-new-{}.xlsx", kind.name())),
        )
        .unwrap();
        let sheet = all.first_sheet();
        let chart = all.chart_from_range(sheet, range, kind).unwrap();
        all.add_drawing(
            sheet,
            anchor(1 + 16 * i as u32),
            DrawingKind::Chart(Arc::new(chart)),
            None,
        )
        .unwrap();
    }
    zcel_io::save(&all, all.first_sheet(), &out.join("chart-new-all.xlsx")).unwrap();

    // Excel's charts edited: the second becomes each kind in turn, with a
    // title, no legend and new values, and a pie chart is added.
    let source = corpus("charts.xlsx");
    for kind in ChartType::ALL {
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.first_sheet();
        let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
        let DrawingKind::Chart(second) = &book.drawings(sheet).nth(1).unwrap().kind else {
            panic!("a chart")
        };
        let mut chart = (**second).clone();
        chart.set_type(kind);
        chart.set_title("Edited & retitled");
        chart.legend = None;
        chart
            .set_series_input(0, SeriesPart::Values, "=Charts!$B$2:$B$6")
            .unwrap();
        assert!(book.set_chart(sheet, ids[1], chart));
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(5, 1));
        let pie = book.chart_from_range(sheet, range, ChartType::Pie).unwrap();
        book.add_drawing(sheet, anchor(20), DrawingKind::Chart(Arc::new(pie)), None);
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("chart-edited-{}.xlsx", kind.name())),
            Some(&source),
        )
        .unwrap();
    }

    // Excel's threads and notes, edited in several ways.
    let source = fixtures().join("threads-src.xlsx");
    // After the fixture's own stamps (UTC), as a reply made now would be.
    const DATE: &str = "2026-11-14T10:00:00.00";
    let date = DATE;
    type Edit = fn(&mut Book);
    let edits: [(&str, Edit); 6] = [
        ("untouched", |_| {}),
        ("note-only", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            b.set_note(s, at("D4"), Some(Note::new("New note", Some("Cy"))));
        }),
        ("reply", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            assert!(b.reply_to_thread(s, at("B2"), "Cy", "Fixed it.", DATE));
        }),
        ("everything", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            assert!(b.edit_thread_comment(s, at("B2"), 0, "Is this right now?"));
            assert!(b.reply_to_thread(s, at("B2"), "Cy", "Fixed it.", DATE));
            assert!(b.set_thread_done(s, at("B2"), true));
            assert!(b.start_thread(s, at("E5"), "Cy", "New thread", DATE));
            b.set_note(s, at("D4"), Some(Note::new("New note", Some("Cy"))));
            b.set_note(s, at("C3"), None);
            b.set_note(s, at("F6"), Some(Note::new("Added note", Some("Cy"))));
        }),
        ("delete-threads", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            b.set_note(s, at("B2"), None);
            b.set_note(s, at("C3"), None);
        }),
        ("other-sheet", |b| {
            let s = b.sheet_by_name("Other").unwrap();
            assert!(b.start_thread(s, at("B2"), "Cy", "Thread on Other", DATE));
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("threads-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_note(s, at("A1"), Some(Note::new("A note", Some("Ada"))));
    assert!(book.start_thread(s, at("B2"), "Ada", "First & <second>", date));
    assert!(book.reply_to_thread(s, at("B2"), "Bob", "Line one\nline two", date));
    zcel_io::save(&book, s, &out.join("threads-new.xlsx")).unwrap();

    // Excel's notes in boxes it placed and its thread over two lines:
    // edited over several lines (an earlier reply too), and moved down a
    // row with a new note beside them.
    let source = fixtures().join("notes-src.xlsx");
    // After notes-src.xlsx's own stamps.
    const LATER: &str = "2026-11-16T10:00:00.00";
    let edits: [(&str, Edit); 3] = [
        ("mentions", |b| {
            // Excel User (the file's person, a local name) and Ada, a
            // person made in zcel, mentioned in a reply and a new thread.
            let s = b.sheet_by_name("Notes").unwrap();
            let user = b.persons()[0].id.clone();
            let ada = b.person_for("Ada");
            let both = [user.clone(), ada];
            assert!(b.reply_to_thread(s, at("D8"), "Excel User", "@Ada see this", LATER));
            assert!(b.mention_in_comment(s, at("D8"), 3, &both));
            assert!(b.start_thread(
                s,
                at("F9"),
                "Excel User",
                "Ask @Excel User\nand @Ada",
                LATER
            ));
            assert!(b.mention_in_comment(s, at("F9"), 0, &both));
        }),
        ("lines", |b| {
            let s = b.sheet_by_name("Notes").unwrap();
            let mut note = b.note_at(s, at("B2")).unwrap().clone();
            note.text = "Three\nlines\nnow".into();
            b.set_note(s, at("B2"), Some(note));
            assert!(b.edit_thread_comment(s, at("D8"), 1, "Reply one,\nedited"));
            assert!(b.reply_to_thread(s, at("D8"), "Excel User", "A\nB", LATER));
            assert!(b.start_thread(s, at("F9"), "Excel User", "New\nthread", LATER));
        }),
        ("boxes", |b| {
            let s = b.sheet_by_name("Notes").unwrap();
            let mut note = b.note_at(s, at("C5")).unwrap().clone();
            note.text = "Still shown".into();
            b.set_note(s, at("C5"), Some(note));
            b.edit_lines(s, zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1))
                .unwrap();
            b.set_note(s, at("H20"), Some(Note::new("New", Some("Cy"))));
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("notes-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }

    // Excel's header picture, beside a note that changes and one that goes.
    let source = fixtures().join("header-picture.xlsx");
    let edits: [(&str, Edit); 2] = [
        ("note-changed", |b| {
            let s = b.sheet_by_name("Report").unwrap();
            b.set_note(s, at("B2"), Some(Note::new("New note", Some("Cy"))));
        }),
        ("note-deleted", |b| {
            let s = b.sheet_by_name("Report").unwrap();
            b.set_note(s, at("B2"), None);
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("header-picture-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }

    // Excel's sheet of charts, a shape, a picture and sparklines, copied:
    // as it is, with the copy's chart moved and the original deleted, and
    // copied twice.
    let source = fixtures().join("sheet-copy.xlsx");
    let edits: [(&str, Edit); 3] = [
        ("copied", |b| {
            let s = b.sheet_by_name("Data").unwrap();
            b.duplicate_sheet(s).unwrap();
        }),
        ("copied-original-deleted", |b| {
            let s = b.sheet_by_name("Data").unwrap();
            let copy = b.duplicate_sheet(s).unwrap();
            let chart = b.drawings(copy).next().unwrap().id;
            b.set_drawing_anchor(copy, chart, anchor(12));
            b.take_sheet(s).unwrap();
        }),
        ("copied-twice", |b| {
            let s = b.sheet_by_name("Data").unwrap();
            let copy = b.duplicate_sheet(s).unwrap();
            b.duplicate_sheet(copy).unwrap();
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("sheet-copy-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }
    // A copy saved, then saved again over that file.
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    book.duplicate_sheet(sheet).unwrap();
    let first = out.join("sheet-copy-saved-once.xlsx");
    zcel_io::save_as(&book, sheet, &first, Some(&source)).unwrap();
    let again = out.join("sheet-copy-saved-twice.xlsx");
    zcel_io::save_as(&book, sheet, &again, Some(&first)).unwrap();
    std::fs::remove_file(first).unwrap();

    // Excel's charts, their cells cut, cut over, cut to another sheet,
    // inserted and deleted, and a sheet they read deleted.
    let source = fixtures().join("chart-ranges-src.xlsx");
    for (name, edit) in CHART_RANGE_EDITS {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        let path = out.join(format!("chart-ranges-{name}.xlsx"));
        zcel_io::save_as(&book, sheet, &path, Some(&source)).unwrap();
    }
    // Categories lost under a paste, which Excel itself moves out of
    // `c:cat` into an extension, and rows deleted under every range.
    let mut book = zcel_io::load(&source).unwrap().book;
    let d = book.sheet_by_name("Data").unwrap();
    let range = CellRange::new(at("H1"), at("H5"));
    book.move_chart_ranges(d, range, d, at("A1"));
    book.edit_lines(d, LineEdit::delete(Axis::Rows, 1, 4))
        .unwrap();
    let path = out.join("chart-ranges-all-lost.xlsx");
    zcel_io::save_as(&book, d, &path, Some(&source)).unwrap();

    // Excel's charts, edited across saves.
    for (name, edit) in CHART_EDITS {
        let path = out.join(format!("charts-{name}.xlsx"));
        std::fs::copy(fixtures().join("charts-src.xlsx"), &path).unwrap();
        edit(&path);
    }

    // Excel's charts given Excel's edits, by zcel.
    edit_charts_as_excel_did(&out.join("chart-edits-as-excel.xlsx"));

    // A chart of zcel's with series, colours, lines and axes edited:
    // written whole, and patched into the part an earlier save wrote.
    let edit = |chart: &mut zcel_core::chart::Chart| {
        assert!(chart.remove_series(0));
        let n = chart.add_series();
        chart
            .set_series_input(n, SeriesPart::Values, "=Sheet1!$B$2:$B$4")
            .unwrap();
        chart
            .set_series_input(n, SeriesPart::Name, "North")
            .unwrap();
        chart.set_series_color(0, Some(0xC00000));
        chart.set_series_line_width(0, Some(3.));
        chart.set_series_markers(n, true);
        for (field, input) in [
            (AxisField::Title, "Amount"),
            (AxisField::Min, "-10"),
            (AxisField::Max, "60"),
            (AxisField::MajorUnit, "10"),
            (AxisField::Format, "0.0"),
        ] {
            chart.set_axis_input(AxisPart::Value, field, input).unwrap();
        }
        chart
            .set_axis_input(AxisPart::Category, AxisField::Title, "Month")
            .unwrap();
    };
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
    let mut book = sales();
    let sheet = book.first_sheet();
    let mut chart = book
        .chart_from_range(sheet, range, ChartType::Line)
        .unwrap();
    edit(&mut chart);
    book.add_drawing(sheet, anchor(1), DrawingKind::Chart(Arc::new(chart)), None)
        .unwrap();
    zcel_io::save(&book, sheet, &out.join("chart-new-series-axes.xlsx")).unwrap();
    let mut book = sales();
    let chart = book
        .chart_from_range(sheet, range, ChartType::Line)
        .unwrap();
    book.add_drawing(sheet, anchor(1), DrawingKind::Chart(Arc::new(chart)), None)
        .unwrap();
    let path = out.join("chart-saved-series-axes.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let mut book = zcel_io::load(&path).unwrap().book;
    let drawing = book.drawings(sheet).next().unwrap();
    let (id, DrawingKind::Chart(chart)) = (drawing.id, &drawing.kind) else {
        panic!("a chart")
    };
    let mut chart = (**chart).clone();
    edit(&mut chart);
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save(&book, sheet, &path).unwrap();

    // Excel's charts given Excel's style edits, by zcel.
    edit_chart_styles_as_excel_did(&out.join("chart-style-as-excel.xlsx"));
    // Charts of zcel's in a palette, with a column and a slice coloured
    // and axis titles read from cells: written whole, and patched into
    // the parts an earlier save wrote (which have no colours part).
    let style = |chart: &mut Chart| {
        chart.set_palette(15);
        assert!(chart.set_point_color(0, 1, Some(0xFF0000)));
        if chart.has_axes() {
            chart
                .set_axis_input(AxisPart::Value, AxisField::Title, "=Sheet1!$C$1")
                .unwrap();
            chart
                .set_axis_input(AxisPart::Category, AxisField::Title, "=Sheet1!$A$1")
                .unwrap();
        }
    };
    let pie_range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 1));
    let plain = |book: &mut Book| {
        let column = book
            .chart_from_range(sheet, range, ChartType::Column)
            .unwrap();
        let pie = book
            .chart_from_range(sheet, pie_range, ChartType::Pie)
            .unwrap();
        for (n, chart) in [column, pie].into_iter().enumerate() {
            book.add_drawing(
                sheet,
                anchor(1 + 16 * n as u32),
                DrawingKind::Chart(Arc::new(chart)),
                None,
            )
            .unwrap();
        }
    };
    let restyle = |book: &mut Book| {
        let ids: Vec<(zcel_core::DrawingId, Chart)> = book
            .drawings(sheet)
            .filter_map(|d| match &d.kind {
                DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
                _ => None,
            })
            .collect();
        for (id, mut chart) in ids {
            style(&mut chart);
            assert!(book.set_chart(sheet, id, chart));
        }
    };
    let mut book = sales();
    plain(&mut book);
    restyle(&mut book);
    zcel_io::save(&book, sheet, &out.join("chart-style-new.xlsx")).unwrap();
    let mut book = sales();
    plain(&mut book);
    let path = out.join("chart-style-saved.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let mut book = zcel_io::load(&path).unwrap().book;
    restyle(&mut book);
    zcel_io::save(&book, sheet, &path).unwrap();
    // Excel's charts: the columns made a line chart (the plot area
    // written afresh, its axis title read from a cell kept), the
    // monochromatic one reversed with a series taken out.
    let source = fixtures().join("chart-style-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let charts: Vec<(zcel_core::DrawingId, Chart)> = book
        .drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
            _ => None,
        })
        .collect();
    let mut columns = charts[0].1.clone();
    columns.set_type(ChartType::Line);
    assert!(book.set_chart(s, charts[0].0, columns));
    let mut mono = charts[2].1.clone();
    mono.set_palette(21);
    assert!(mono.remove_series(0));
    assert!(book.set_chart(s, charts[2].0, mono));
    zcel_io::save_as(&book, s, &out.join("chart-style-kind.xlsx"), Some(&source)).unwrap();

    // Excel's chart with labels, a trendline, error bars and a secondary
    // axis, made each kind.
    for kind in ChartType::ALL {
        extras_as(
            kind,
            &out.join(format!("chart-extras-{}.xlsx", kind.name())),
        );
    }

    // The corpus pivot table rearranged by zcel.
    let source = corpus("pivot.xlsx");
    type Arrange = fn(&mut zcel_core::PivotTable);
    let layouts: [(&str, Arrange); 22] = [
        // Items collapsed, one and a whole field, down and across, with
        // the values under them; and no buttons or headers.
        ("drill-one", |p| {
            p.fields[0].collapsed = vec!["North".to_owned()]
        }),
        ("drill-field", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.fields[0].collapsed = p.fields[0].items.clone();
        }),
        ("drill-values", |p| {
            p.rows = vec![0];
            p.cols = vec![2, 1];
            p.data.push(sum_of_units());
            p.fields[2].collapsed = vec!["Q1".to_owned()];
        }),
        ("drill-bare", |p| {
            p.data.push(sum_of_units());
            (p.show_buttons, p.show_headers) = (false, false);
        }),
        ("outline", |p| p.set_layout(PivotLayout::Outline)),
        ("outline-bottom", |p| {
            p.set_layout(PivotLayout::Outline);
            p.set_subtotals(PivotSubtotals::Bottom);
        }),
        ("tabular", |p| p.set_layout(PivotLayout::Tabular)),
        ("tabular-repeat-blank", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_repeat_labels(true);
            p.set_blank_rows(true);
        }),
        ("tabular-none", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_subtotals(PivotSubtotals::Hidden);
        }),
        ("compact-blank", |p| p.set_blank_rows(true)),
        // Two value fields down the rows, under and between the fields.
        ("values-rows", |p| {
            p.data.push(sum_of_units());
            p.data_on_rows = true;
        }),
        ("values-rows-middle", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.data.push(sum_of_units());
            p.data_on_rows = true;
            p.data_position = Some(1);
        }),
        // Two value fields under and over a column field.
        ("values-cols", |p| p.data.push(sum_of_units())),
        ("values-cols-outer", |p| {
            p.rows = vec![0];
            p.data.push(sum_of_units());
            p.data_position = Some(0);
        }),
        ("cols3", |p| {
            p.rows = vec![4];
            p.cols = vec![2, 0, 1];
        }),
        // Each field laid out on its own (Field Settings), written into
        // the file's own definition.
        ("field-settings", |p| {
            p.fields[0].set_field_layout(zcel_core::FieldLayout {
                form: PivotLayout::Tabular,
                subtotals: PivotSubtotals::Bottom,
                blank_row: true,
                repeat_labels: true,
                show_all: false,
                functions: Default::default(),
                page_break: false,
                new_items: false,
            });
            let quarter = zcel_core::FieldLayout {
                subtotals: PivotSubtotals::Hidden,
                show_all: true,
                ..p.fields[2].field_layout()
            };
            p.fields[2].set_field_layout(quarter);
        }),
        ("field-outline-top", |p| {
            p.fields[0].set_field_layout(zcel_core::FieldLayout {
                form: PivotLayout::Outline,
                subtotals: PivotSubtotals::Top,
                blank_row: false,
                repeat_labels: false,
                show_all: true,
                functions: Default::default(),
                page_break: false,
                new_items: false,
            });
        }),
        // Subtotals by functions, of an outer and of the innermost field,
        // a page break after each item and new items let in.
        ("subtotals", |p| {
            p.fields[0].functions[0] = true;
            p.fields[0].functions[2] = true;
            p.fields[0].page_break = true;
            p.fields[1].functions[3] = true;
            p.fields[1].new_items = true;
        }),
        ("subtotals-tabular", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.fields[0].functions = [true; 11];
        }),
        // Sorted by its values and by one column's, and filtered by both
        // kinds of filter.
        ("sorted", |p| {
            p.fields[0].sort = Some(PivotSort {
                descending: true,
                by: Some(PivotSortBy {
                    data: 0,
                    line: vec![("Quarter".to_owned(), "Q2".to_owned())],
                }),
            });
            p.fields[1].sort = Some(PivotSort {
                descending: true,
                by: None,
            });
        }),
        ("filtered", |p| {
            let top = PivotValueTest::Top {
                top: true,
                of: PivotTopOf::Items,
                count: 2.,
            };
            p.filter_values(0, Some((0, top)));
            let test = PivotLabelTest::Text {
                compare: PivotCompare::NotContains,
                value: "i<g".to_owned(),
                high: String::new(),
            };
            p.filter_labels(1, Some(test));
        }),
        // A filter set to an item.
        ("filter-item", |p| {
            p.rows = vec![0];
            p.filters = vec![(1, Some("Pears".to_owned()))];
        }),
    ];
    let write = |book: &Book, name: &str, from: Option<&Path>| {
        let sheet = book.first_sheet();
        zcel_io::save_as(book, sheet, &out.join(format!("pivot-{name}.xlsx")), from).unwrap();
        // What zcel shows, for dump-content.ps1's grid of what Excel does.
        let grid: Vec<String> = (0..book.pivot_tables().len())
            .flat_map(|i| shown(book, i).into_iter().map(|line| line.join(" | ")))
            .collect();
        std::fs::write(out.join(format!("pivot-{name}.txt")), grid.join("\n")).unwrap();
    };
    for (name, arrange) in layouts {
        let mut book = zcel_io::load(&source).unwrap().book;
        book.arrange_pivot(0, arrange);
        book.refresh_pivot(0).unwrap();
        write(&book, name, Some(&source));
    }
    // The records behind a value on a sheet of their own.
    let mut book = zcel_io::load(&source).unwrap().book;
    let details = book.pivot_details(0, at("D5")).unwrap();
    let sheet = book.add_sheet(None, None).unwrap();
    book.write_pivot_details(&details, sheet).unwrap();
    write(&book, "drill-details", Some(&source));
    // Excel's filter set to another item, and to all of them: the file's
    // own definition with just the item changed.
    let excel_filter = fixtures().join("pivot-filter-item.xlsx");
    for (name, item) in [("filter-figs", Some("Figs")), ("filter-all", None)] {
        let mut book = zcel_io::load(&excel_filter).unwrap().book;
        book.arrange_pivot(0, |p| p.filters[0].1 = item.map(str::to_owned));
        assert!(!book.pivot_tables()[0].rearranged);
        book.refresh_pivot(0).unwrap();
        write(&book, name, Some(&excel_filter));
    }
    // A table made in zcel with a filter set to an item: its cache lists
    // the item.
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.add_sheet(Some("New"), None).unwrap();
    let mut made = book.pivot_tables()[0].clone();
    made.name = "Made".to_owned();
    made.sheet = sheet;
    made.range = CellRange::single(at("B2"));
    made.part = None;
    made.cache_part = None;
    made.rows = vec![0];
    made.cols.clear();
    made.filters = vec![(1, Some("Figs".to_owned())), (2, None)];
    for field in &mut made.fields {
        field.cache_items.clear();
    }
    let made = book.add_pivot_table(made);
    book.refresh_pivot(made).unwrap();
    write(&book, "made-filter", Some(&source));
    // Excel's table with number formats and captions rearranged by zcel;
    // the corpus table filtered on a column of numbers, and with that
    // column down the rows: as Excel arranged them for
    // `rearranged_tables_are_saved_with_their_formats_captions_and_items_as_excel_saves_them`.
    let captions = fixtures().join("pivot-captions.xlsx");
    let rearranged: [(&str, &Path, Arrange); 3] = [
        ("captions-moved", &captions, |p| {
            p.rows = vec![2, 0];
            p.cols = vec![1];
            p.set_layout(PivotLayout::Tabular);
        }),
        ("filter-number", &source, |p| {
            p.rows = vec![0];
            p.filters = vec![(4, Some("7".to_owned()))];
        }),
        ("units-rows", &source, |p| {
            p.rows = vec![4];
            p.cols = vec![0];
        }),
    ];
    for (name, from, arrange) in rearranged {
        let mut book = zcel_io::load(from).unwrap().book;
        book.arrange_pivot(0, arrange);
        book.refresh_pivot(0).unwrap();
        write(&book, name, Some(from));
    }
    // Excel's formatted tables (`formatted-pivot*.xlsx`) left alone, and
    // rearranged by zcel as Excel did for the tests in pivot_formats.rs:
    // formats, conditional formats over cells and over none, chart
    // formats, buttons and an offset kept and moved.
    type Formats = (&'static str, &'static str, Arrange);
    let formatted: [Formats; 8] = [
        ("", "untouched", |_| {}),
        ("", "moved", |p| {
            p.rows = vec![2, 0];
            p.cols = vec![1];
        }),
        ("", "regionpage", |p| {
            p.rows = vec![1];
            p.filters = vec![(0, None)];
        }),
        ("", "addunits", |p| p.data.push(sum_of_units())),
        ("-values", "noamount", |p| {
            p.data.remove(0);
        }),
        ("-values", "noproduct", |p| p.rows = vec![0]),
        ("-buttons", "regioncols", |p| {
            p.rows = vec![1];
            p.cols = vec![2, 0];
        }),
        ("-buttons", "compact", |p| {
            p.set_layout(PivotLayout::Compact);
        }),
    ];
    for (kind, name, arrange) in formatted {
        let from = fixtures().join(format!("formatted-pivot{kind}.xlsx"));
        let mut book = zcel_io::load(&from).unwrap().book;
        if name != "untouched" {
            book.arrange_pivot(0, arrange);
            book.refresh_pivot(0).unwrap();
        }
        write(&book, &format!("formats{kind}-{name}"), Some(&from));
    }

    // Filters on several items, values shown otherwise, groups and
    // calculated fields made in zcel: in the corpus table, in Excel's
    // grouped tables ungrouped and grouped otherwise, and in tables zcel
    // made whole.
    {
        use zcel_core::{BaseItem, DateUnit, Grouping, ShowAs};
        let number = fixtures().join("pivot-group-number.xlsx");
        let quarters = fixtures().join("pivot-group-quarters.xlsx");
        let items = fixtures().join("pivot-group-items.xlsx");
        type Change = fn(&mut Book);
        let changes: [(&str, &Path, Change); 13] = [
            ("fields-filter-multi", &source, |b| {
                b.arrange_pivot(0, |p| {
                    p.rows = vec![0];
                    p.filters = vec![(1, None)];
                    p.fields[1].multiple = true;
                    p.fields[1].hidden = vec!["Figs".to_owned(), "Apples".to_owned()];
                });
            }),
            ("fields-show-of", &source, |b| {
                b.arrange_pivot(0, |p| {
                    p.data[0].set_show_as(ShowAs::Percent, 0, BaseItem::Item(1));
                });
            }),
            ("fields-show-parent-row", &source, |b| {
                b.arrange_pivot(0, |p| {
                    p.data[0].set_show_as(ShowAs::PercentOfParentRow, 0, BaseItem::default());
                });
            }),
            ("fields-show-diff-prev", &source, |b| {
                b.arrange_pivot(0, |p| {
                    p.data[0].set_show_as(ShowAs::Difference, 1, BaseItem::Previous);
                });
            }),
            ("fields-show-rank", &source, |b| {
                b.arrange_pivot(0, |p| {
                    p.data.push(sum_of_units());
                    p.data[1].set_show_as(ShowAs::RankAscending, 1, BaseItem::default());
                });
            }),
            ("fields-calc", &source, |b| {
                b.add_calculated_field(0, "Price", "=Amount/Units").unwrap();
            }),
            ("fields-group-number", &number, |b| {
                b.ungroup_pivot_field(0, 4).unwrap();
                let by = Grouping::Numbers {
                    start: None,
                    end: None,
                    by: 3.,
                };
                b.group_pivot_field(0, 4, &by).unwrap();
            }),
            ("fields-group-number-off", &number, |b| {
                b.ungroup_pivot_field(0, 4).unwrap();
            }),
            ("fields-group-months", &quarters, |b| {
                b.ungroup_pivot_field(0, 6).unwrap();
                let by = Grouping::Dates {
                    units: vec![DateUnit::Months, DateUnit::Years],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(0, 5, &by).unwrap();
            }),
            ("fields-group-days", &quarters, |b| {
                b.ungroup_pivot_field(0, 6).unwrap();
                let by = Grouping::Dates {
                    units: vec![DateUnit::Days],
                    start: None,
                    end: None,
                    days: 90.,
                };
                b.group_pivot_field(0, 5, &by).unwrap();
            }),
            ("fields-group-items", &items, |b| {
                b.ungroup_pivot_field(0, 6).unwrap();
                let picked = vec!["Pears".to_owned(), "Figs".to_owned()];
                b.group_pivot_field(0, 1, &Grouping::Items(picked)).unwrap();
            }),
            // Tables zcel made, their caches written whole.
            ("fields-made-groups", &quarters, |b| {
                let sheet = b.add_sheet(Some("Made"), None).unwrap();
                let mut made = b.pivot_tables()[0].clone();
                (made.name, made.sheet) = ("Made".to_owned(), sheet);
                made.range = CellRange::single(at("A3"));
                (made.part, made.cache_part) = (None, None);
                let made = b.add_pivot_table(made);
                b.ungroup_pivot_field(made, 6).unwrap();
                let by = Grouping::Dates {
                    units: vec![DateUnit::Quarters, DateUnit::Years],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(made, 5, &by).unwrap();
                let picked = vec!["Apples".to_owned(), "Figs".to_owned()];
                b.arrange_pivot(made, |p| p.cols = vec![1]);
                b.group_pivot_field(made, 1, &Grouping::Items(picked))
                    .unwrap();
                b.refresh_pivot(made).unwrap();
            }),
            ("fields-made-calc", &source, |b| {
                let sheet = b.add_sheet(Some("Made"), None).unwrap();
                let mut made = b.pivot_tables()[0].clone();
                (made.name, made.sheet) = ("Made".to_owned(), sheet);
                made.range = CellRange::single(at("A3"));
                (made.part, made.cache_part) = (None, None);
                let made = b.add_pivot_table(made);
                b.add_calculated_field(made, "Profit", "=Amount-Units*5")
                    .unwrap();
                b.arrange_pivot(made, |p| {
                    p.data[1].set_show_as(ShowAs::PercentOfCol, 0, BaseItem::default());
                });
                b.refresh_pivot(made).unwrap();
            }),
        ];
        for (name, from, change) in changes {
            let mut book = zcel_io::load(from).unwrap().book;
            change(&mut book);
            book.refresh_pivot(0).unwrap();
            write(&book, name, Some(from));
        }
    }

    // Items grouped by hand in zcel, as Group Selection groups them: in
    // the table Excel left with no group, one group, two, a name typed
    // over one and a third, an item of a group grouped with one outside
    // it, groups grouped again and one under them ungrouped; Excel's
    // groups ungrouped one by one; and in a table zcel made whole. With
    // them dates and numbers grouped from a start typed in.
    {
        use zcel_core::{DateUnit, Grouping};
        fn group(b: &mut Book, index: usize, field: usize, items: &[&str]) {
            let picks: Vec<(usize, String)> =
                items.iter().map(|i| (field, (*i).to_owned())).collect();
            b.group_pivot_items(index, &picks).unwrap();
        }
        fn ungroup(b: &mut Book, field: usize, items: &[&str]) {
            let picks: Vec<(usize, String)> =
                items.iter().map(|i| (field, (*i).to_owned())).collect();
            assert!(b.ungroup_pivot_items(0, &picks).unwrap());
        }
        let plain = fixtures().join("pivot-hand-ungroup-all.xlsx");
        let two = fixtures().join("pivot-hand-two.xlsx");
        let again = fixtures().join("pivot-hand-again.xlsx");
        let cols = fixtures().join("pivot-hand-cols.xlsx");
        let levels = fixtures().join("pivot-hand-levels.xlsx");
        type Change = fn(&mut Book);
        let changes: [(&str, &Path, Change); 13] = [
            ("hand-one", &plain, |b| group(b, 0, 1, &["Lyon", "Nice"])),
            ("hand-two", &plain, |b| {
                group(b, 0, 1, &["Lyon", "Nice"]);
                group(b, 0, 1, &["Oslo", "Bern"]);
            }),
            ("hand-rename-third", &two, |b| {
                b.rename_pivot_item(0, 5, "Group1", "Coast").unwrap();
                b.rename_pivot_item(0, 1, "Kiel", "Kiel Canal").unwrap();
                group(b, 0, 1, &["Kiel", "Riga"]);
            }),
            ("hand-partial", &plain, |b| {
                group(b, 0, 1, &["Lyon", "Nice", "Kiel"]);
                group(b, 0, 1, &["Nice", "Oslo"]);
            }),
            ("hand-again", &two, |b| {
                group(b, 0, 5, &["Group1", "Group2"]);
            }),
            ("hand-again-under", &again, |b| ungroup(b, 5, &["Group1"])),
            ("hand-again-off", &again, |b| ungroup(b, 6, &["Group3"])),
            ("hand-ungroup", &two, |b| ungroup(b, 5, &["Group2"])),
            ("hand-ungroup-all", &two, |b| {
                ungroup(b, 5, &["Group1", "Group2"]);
            }),
            ("hand-cols", &cols, |b| {
                group(b, 0, 1, &["Kiel", "Lyon"]);
                group(b, 0, 5, &["Group1", "Group2"]);
            }),
            // Three fields deep: a group of City2 under City3's groups.
            ("hand-levels-apart", &levels, |b| {
                group(b, 0, 1, &["Lyon", "Oslo"]);
            }),
            ("hand-levels-singles", &levels, |b| {
                group(b, 0, 5, &["Kiel", "Oslo"]);
            }),
            // A table zcel made, its cache written whole.
            ("hand-made", &plain, |b| {
                let sheet = b.add_sheet(Some("Made"), None).unwrap();
                let mut made = b.pivot_tables()[0].clone();
                (made.name, made.sheet) = ("Made".to_owned(), sheet);
                made.range = CellRange::single(at("A3"));
                (made.part, made.cache_part) = (None, None);
                let made = b.add_pivot_table(made);
                group(b, made, 1, &["Lyon", "Nice"]);
                group(b, made, 1, &["Oslo", "Bern"]);
                group(b, made, 5, &["Group2", "Kiel"]);
                b.rename_pivot_item(made, 6, "Group3", "North Sea").unwrap();
                b.refresh_pivot(made).unwrap();
                let by = Grouping::Dates {
                    units: vec![DateUnit::Months, DateUnit::Years],
                    start: Some(zcel_core::format::date_serial(2024, 3, 1)),
                    end: Some(zcel_core::format::date_serial(2025, 6, 30)),
                    days: 1.,
                };
                b.arrange_pivot(0, |p| p.rows = vec![4]);
                b.group_pivot_field(0, 4, &by).unwrap();
            }),
        ];
        for (name, from, change) in changes {
            let mut book = zcel_io::load(from).unwrap().book;
            change(&mut book);
            book.refresh_pivot(0).unwrap();
            write(&book, name, Some(from));
        }
    }

    // Calculated items made in zcel: in the corpus table, under its
    // regions' subtotals, of its column field, with the items they name
    // hidden; Excel's changed and taken away; and in a table zcel made.
    // And calculated fields naming another, changed and taken away.
    {
        let excel_item = fixtures().join("pivot-calc-item.xlsx");
        let excel_two = fixtures().join("pivot-calc-item-formula.xlsx");
        let excel_field = fixtures().join("pivot-calc-field.xlsx");
        let excel_nested = fixtures().join("pivot-calc-nested.xlsx");
        type Change = fn(&mut Book);
        let changes: [(&str, &Path, Change); 10] = [
            ("fields-nested", &source, |b| {
                b.add_calculated_field(0, "Profit", "=Amount-Units*5")
                    .unwrap();
                b.add_calculated_field(0, "Share", "=Profit/Amount")
                    .unwrap();
            }),
            ("fields-calc-changed", &excel_field, |b| {
                let profit = b.pivot_tables()[0]
                    .fields
                    .iter()
                    .position(|f| f.name == "Profit")
                    .unwrap();
                b.change_calculated_field(0, profit, "=Amount*2-Units")
                    .unwrap();
            }),
            ("fields-calc-removed", &excel_nested, |b| {
                let margin = b.pivot_tables()[0]
                    .fields
                    .iter()
                    .position(|f| f.name == "Margin")
                    .unwrap();
                b.remove_calculated_field(0, margin).unwrap();
            }),
            ("items-add", &source, |b| {
                b.arrange_pivot(0, |p| p.rows = vec![1]);
                b.add_calculated_item(0, 1, "Orchard", "=Apples+Pears")
                    .unwrap();
                b.add_calculated_item(0, 1, "Ratio", "=Apples/(Pears-80)")
                    .unwrap();
            }),
            ("items-sub", &source, |b| {
                b.add_calculated_item(0, 1, "Plus", "=Figs+10").unwrap();
            }),
            ("items-cols", &source, |b| {
                b.arrange_pivot(0, |p| p.rows = vec![1]);
                b.add_calculated_item(0, 2, "Growth", "=Q2-Q1").unwrap();
            }),
            ("items-hidden", &source, |b| {
                b.arrange_pivot(0, |p| p.rows = vec![1]);
                b.add_calculated_item(0, 1, "Orchard", "=Apples+Pears")
                    .unwrap();
                b.arrange_pivot(0, |p| {
                    p.fields[1].hidden = vec!["Apples".to_owned(), "Pears".to_owned()];
                });
            }),
            ("items-changed", &excel_item, |b| {
                b.change_calculated_item(0, 1, "Orchard", "=Apples*2-Figs")
                    .unwrap();
            }),
            ("items-removed", &excel_two, |b| {
                b.remove_calculated_item(0, 1, "Half").unwrap();
            }),
            ("items-made", &source, |b| {
                let sheet = b.add_sheet(Some("Made"), None).unwrap();
                let mut made = b.pivot_tables()[0].clone();
                (made.name, made.sheet) = ("Made".to_owned(), sheet);
                made.range = CellRange::single(at("A3"));
                (made.part, made.cache_part) = (None, None);
                let made = b.add_pivot_table(made);
                b.add_calculated_item(made, 1, "Orchard", "=Apples+Pears")
                    .unwrap();
                b.refresh_pivot(made).unwrap();
            }),
        ];
        for (name, from, change) in changes {
            let mut book = zcel_io::load(from).unwrap().book;
            change(&mut book);
            book.refresh_pivot(0).unwrap();
            write(&book, name, Some(from));
        }
    }

    // Two tables reading one cache: a group made by hand, and taken apart
    // where the other table shows its field; a calculated field and item;
    // dates grouped and ungrouped; numbers grouped in the other table.
    // And Excel's format naming a field after grouped dates, the dates
    // ungrouped and then the group under it taken apart.
    {
        use zcel_core::{DateUnit, Grouping};
        let plain = fixtures().join("pivot-shared-plain.xlsx");
        let city2 = fixtures().join("pivot-shared-city2.xlsx");
        let dates = fixtures().join("pivot-shared-dates-plain.xlsx");
        let numbers = fixtures().join("pivot-shared-numbers-plain.xlsx");
        let shifted = fixtures().join("pivot-format-shifted.xlsx");
        type Change = fn(&mut Book);
        let changes: [(&str, &Path, Change); 9] = [
            ("shared-hand", &plain, |b| {
                let picks = [(1, "Lyon".to_owned()), (1, "Nice".to_owned())];
                b.group_pivot_items(0, &picks).unwrap();
            }),
            ("shared-city2-ungrouped", &city2, |b| {
                assert!(
                    b.ungroup_pivot_items(0, &[(5, "Group1".to_owned())])
                        .unwrap()
                );
            }),
            ("shared-calc", &plain, |b| {
                b.add_calculated_field(0, "Twice", "=Amount*2").unwrap();
            }),
            ("shared-calcitem", &plain, |b| {
                b.add_calculated_item(0, 1, "Both", "=Lyon+Nice").unwrap();
            }),
            ("shared-dates", &dates, |b| {
                let by = Grouping::Dates {
                    units: vec![DateUnit::Months, DateUnit::Years],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(0, 4, &by).unwrap();
            }),
            ("shared-dates-ungrouped", &dates, |b| {
                let by = Grouping::Dates {
                    units: vec![DateUnit::Quarters],
                    start: None,
                    end: None,
                    days: 1.,
                };
                b.group_pivot_field(1, 4, &by).unwrap();
                b.ungroup_pivot_field(0, 5).unwrap();
            }),
            ("shared-numbers", &numbers, |b| {
                let by = Grouping::Numbers {
                    start: Some(0.),
                    end: None,
                    by: 5.,
                };
                b.group_pivot_field(1, 3, &by).unwrap();
            }),
            ("format-shifted", &shifted, |b| {
                b.ungroup_pivot_field(0, 5).unwrap();
            }),
            ("format-shifted-gone", &shifted, |b| {
                b.ungroup_pivot_field(0, 5).unwrap();
                assert!(
                    b.ungroup_pivot_items(0, &[(5, "Group1".to_owned())])
                        .unwrap()
                );
            }),
        ];
        for (name, from, change) in changes {
            let mut book = zcel_io::load(from).unwrap().book;
            change(&mut book);
            for index in 0..book.pivot_tables().len() {
                book.refresh_pivot(index).unwrap();
            }
            write(&book, name, Some(from));
        }
    }

    // Excel's phonetic guides, saved beside a changed cell, with and
    // without the file they came from.
    let source = fixtures().join("phonetic.xlsx");
    for (name, from) in [("resaved", Some(source.as_path())), ("new", None)] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Names").unwrap();
        book.set_input(s, at("A4"), "changed").unwrap();
        zcel_io::save_as(&book, s, &out.join(format!("phonetic-{name}.xlsx")), from).unwrap();
    }

    // Excel's table converted to a range by zcel.
    let source = fixtures().join("table-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.sheet_by_name("Data").unwrap();
    let plan = book.plan_unlist("Sales").unwrap();
    book.remove_table("Sales");
    book.apply(&plan.inputs);
    for (range, patch) in plan.formats {
        book.set_style(data, range, patch);
    }
    for (name, scope, definition) in plan.names {
        book.define_name(&name, scope, &definition).unwrap();
    }
    zcel_io::save_as(&book, data, &out.join("table-unlisted.xlsx"), Some(&source)).unwrap();

    // Excel's editable ranges moved by two rows inserted above them, the
    // range under "two" now kept under the legacy 16-bit hash.
    let source = fixtures().join("protection.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.sheet_by_name("Ranges").unwrap();
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 2))
        .unwrap();
    let mut ranges = book.protected_ranges(s).to_vec();
    ranges[2].password = Some(PasswordHash::legacy("two"));
    book.set_protected_ranges(s, ranges);
    zcel_io::save_as(&book, s, &out.join("protection-moved.xlsx"), Some(&source)).unwrap();

    // Excel's sparklines given every option by zcel, a date axis taken off
    // one and put on another, and a new group spaced by date.
    let source = fixtures().join("sparkline-dates.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.first_sheet();
    let mut looks = zcel_core::SparklineGroup::new(zcel_core::SparklineKind::Column);
    looks.high = true;
    looks.low = true;
    looks.first = true;
    looks.last = true;
    looks.negative = true;
    looks.show_axis = true;
    looks.right_to_left = true;
    looks.show_hidden = true;
    looks.empty_as = zcel_core::EmptyAs::Zero;
    looks.min = zcel_core::AxisBound::Custom(-3.);
    looks.max = zcel_core::AxisBound::Custom(8.5);
    looks.colors.series = zcel_core::Color::rgb(0x7030A0);
    looks.colors.high = zcel_core::Color::rgb(0x00B050);
    looks.colors.low = zcel_core::Color::rgb(0xFFC000);
    looks.colors.axis = zcel_core::Color::rgb(0xFF0000);
    looks.date_axis = Some("Data!A4:E4".to_owned());
    assert!(book.set_sparkline_looks(data, CellRange::single(at("G3")), &looks));
    let mut line = zcel_core::SparklineGroup::new(zcel_core::SparklineKind::Line);
    line.markers = true;
    line.line_weight = Some(2.25);
    line.min = zcel_core::AxisBound::Group;
    line.max = zcel_core::AxisBound::Group;
    line.empty_as = zcel_core::EmptyAs::Span;
    assert!(book.set_sparkline_looks(data, CellRange::single(at("F2")), &line));
    let mut dated = zcel_core::SparklineGroup::new(zcel_core::SparklineKind::WinLoss);
    dated.date_axis = Some("Data!A1:E1".to_owned());
    dated.sparklines.push(zcel_core::Sparkline {
        at: at("H3"),
        formula: "Data!A3:E3".to_owned(),
    });
    book.add_sparkline_group(data, dated);
    zcel_io::save_as(
        &book,
        data,
        &out.join("sparkline-options.xlsx"),
        Some(&source),
    )
    .unwrap();
    zcel_io::save(&book, data, &out.join("sparkline-options-new.xlsx")).unwrap();

    // Excel's three sparkline groups grouped by zcel from F5, F2 and G7
    // taken out again, row 2 given a style and its data and cells edited;
    // and a new book with a group in each of four styles (theme colours
    // among them), one moved and one sparkline reading a column.
    let source = fixtures().join("sparkline-groups-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    assert!(book.group_sparklines(s, CellRange::new(at("F1"), at("G7")), at("F5")));
    assert!(book.ungroup_sparklines(s, CellRange::single(at("F2"))));
    assert!(book.ungroup_sparklines(s, CellRange::single(at("G7"))));
    assert!(book.set_sparkline_style(s, CellRange::single(at("F2")), 19));
    book.edit_sparkline_group(s, at("F2"), "A2:E3", CellRange::new(at("H2"), at("H3")))
        .unwrap();
    book.edit_sparkline_data(s, at("G7"), "A1:A8").unwrap();
    zcel_io::save_as(&book, s, &out.join("sparkline-groups.xlsx"), Some(&source)).unwrap();
    let mut book = Book::new();
    let s = book.first_sheet();
    for r in 0..8u32 {
        for c in 0..5u32 {
            let v = (r * 3 + c * 7) % 11;
            book.set_input(s, CellRef::new(r, c), &(i64::from(v) - 3).to_string())
                .unwrap();
        }
    }
    for (n, (kind, style)) in [
        (zcel_core::SparklineKind::Line, 0),
        (zcel_core::SparklineKind::Column, 24),
        (zcel_core::SparklineKind::WinLoss, 33),
        (zcel_core::SparklineKind::Line, 35),
    ]
    .into_iter()
    .enumerate()
    {
        let row = 2 * n as u32;
        let mut group = zcel_core::SparklineGroup::new(kind);
        group.markers = kind == zcel_core::SparklineKind::Line;
        group.high = true;
        group.low = true;
        group.negative = true;
        for r in row..row + 2 {
            group.sparklines.push(zcel_core::Sparkline {
                at: CellRef::new(r, 5),
                formula: format!("Sheet1!A{0}:E{0}", r + 1),
            });
        }
        book.add_sparkline_group(s, group);
        assert!(book.set_sparkline_style(s, CellRange::single(CellRef::new(row, 5)), style));
    }
    book.edit_sparkline_group(s, at("F7"), "A1:B5", CellRange::new(at("H1"), at("I1")))
        .unwrap();
    book.edit_sparkline_data(s, at("F1"), "C1:C8").unwrap();
    zcel_io::save(&book, s, &out.join("sparkline-styles-new.xlsx")).unwrap();

    // Excel's filtered sheets, each filtered again by zcel, and a new
    // book with a condition of each kind zcel's menu sets, one per sheet.
    let source = fixtures().join("filters.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    for sheet in book.sheet_ids() {
        book.filter_rows(sheet);
    }
    let first = book.first_sheet();
    zcel_io::save_as(
        &book,
        first,
        &out.join("filters-refiltered.xlsx"),
        Some(&source),
    )
    .unwrap();
    use zcel_core::{ColumnFilter, Condition, Criteria, DynamicKind, FilterOp};
    let compare = |op, value: &str| Condition {
        op,
        value: value.to_owned(),
    };
    let conditions: [(&str, Criteria); 8] = [
        (
            "between",
            Criteria::Custom {
                first: compare(FilterOp::GreaterOrEqual, "46082"),
                second: Some(compare(FilterOp::LessOrEqual, "46100")),
                and: true,
            },
        ),
        (
            "begins",
            Criteria::Custom {
                first: compare(FilterOp::Equal, "ap*"),
                second: None,
                and: false,
            },
        ),
        (
            "not-blank",
            Criteria::Custom {
                first: compare(FilterOp::NotEqual, " "),
                second: None,
                and: false,
            },
        ),
        (
            "top",
            Criteria::Top {
                top: true,
                percent: false,
                count: 2,
            },
        ),
        (
            "above-average",
            Criteria::Dynamic(DynamicKind::AboveAverage),
        ),
        ("this-month", Criteria::Dynamic(DynamicKind::ThisMonth)),
        ("last-quarter", Criteria::Dynamic(DynamicKind::LastQuarter)),
        ("march", Criteria::Dynamic(DynamicKind::Month(3))),
    ];
    let mut book = Book::new();
    for (i, (name, criteria)) in conditions.into_iter().enumerate() {
        let sheet = if i == 0 {
            let s = book.first_sheet();
            book.rename_sheet(s, name).unwrap();
            s
        } else {
            book.add_sheet(Some(name), None).unwrap()
        };
        for (r, (text, number, date)) in [
            ("Name", "Amount", "Date"),
            ("apple", "10", "2026-03-01"),
            ("pear", "30", "2026-11-02"),
            ("", "25", "2026-08-15"),
            ("apricot", "5", "2026-03-19"),
        ]
        .into_iter()
        .enumerate()
        {
            for (c, input) in [text, number, date].into_iter().enumerate() {
                if !input.is_empty() {
                    book.set_input(sheet, CellRef::new(r as u32, c as u32), input)
                        .unwrap();
                }
            }
        }
        let col = match criteria {
            Criteria::Custom { ref first, .. }
                if first.value.contains('*') || first.value == " " =>
            {
                0
            }
            Criteria::Dynamic(kind) if kind.is_date() => 2,
            Criteria::Custom { .. } => 2,
            _ => 1,
        };
        book.add_auto_filter(sheet, CellRange::new(at("A1"), at("C5")));
        book.set_column_filter(sheet, col, Some(ColumnFilter::by(criteria)));
    }
    let first = book.first_sheet();
    zcel_io::save(&book, first, &out.join("filters-new.xlsx")).unwrap();

    // Excel's books in other default fonts, edited and saved into a copy
    // of Excel's file (`-saved`) and written afresh (`-new`): Excel should
    // read back the same Normal font.
    for (file, ..) in DEFAULT_FONTS {
        let source = fixtures().join(file);
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.first_sheet();
        book.set_input(s, at("C1"), "added by zcel").unwrap();
        let _ = book.set_style(
            s,
            CellRange::single(at("C2")),
            zcel_core::StylePatch {
                bold: Some(true),
                ..Default::default()
            },
        );
        book.set_input(s, at("C2"), "bold by zcel").unwrap();
        let stem = file.trim_end_matches(".xlsx");
        let saved = out.join(format!("{stem}-saved.xlsx"));
        std::fs::copy(&source, &saved).unwrap();
        zcel_io::save(&book, s, &saved).unwrap();
        let new = out.join(format!("{stem}-new.xlsx"));
        // Not saved into an earlier run's file.
        let _ = std::fs::remove_file(&new);
        zcel_io::save_as(&book, s, &new, None).unwrap();
    }
    // Excel's links moved by zcel: sorted, copied (cut to the cells, tiled
    // and joined), cut, shifted by Insert and Delete Cells and cleared,
    // saved as links-moved.xlsx, then saved again over Excel's file.
    let source = fixtures().join("links-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
    book.sort(
        sheet,
        range("A1", "C6"),
        &[zcel_core::SortKey::descending(0)],
    )
    .unwrap();
    let copied = book.links_in(sheet, range("A2", "B3"));
    let tiles = [(0, 5), (2, 5), (4, 5)];
    book.paste_links(sheet, range("F1", "G6"), &copied, &tiles, false, None);
    let one = book.links_in(sheet, range("A2", "A2"));
    let down = [(1, 7), (2, 7), (3, 7)];
    book.paste_links(sheet, range("H3", "H5"), &one, &down, false, None);
    book.move_links(sheet, range("A4", "B5"), sheet, at("J10"));
    book.shift_links_in_lanes(sheet, &LineEdit::insert(Axis::Rows, 1, 2), (1, 1));
    book.shift_links_in_lanes(sheet, &LineEdit::delete(Axis::Cols, 0, 1), (9, 10));
    book.remove_links_touching(sheet, range("D2", "D2"));
    zcel_io::save(&book, sheet, &out.join("links-moved.xlsx")).unwrap();
    zcel_io::save_as(
        &book,
        sheet,
        &out.join("links-moved-over.xlsx"),
        Some(&source),
    )
    .unwrap();

    // Scales, bars and icon sets with every option the rule bar edits:
    // Excel's own rules changed (each bar's ends, colours, axis and
    // direction, scale points, icon thresholds, order and icons), saved
    // into Excel's file and into a new one, and the menu's bar on its own.
    {
        use zcel_core::{
            BarAxis, BarDirection, Color, DataBar, IconStyle, Rule, Threshold, ThresholdKind,
        };
        let source = fixtures().join("cf-options.xlsx");
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.first_sheet();
        let mut rules = book.conditional_rules(sheet).to_vec();
        for rule in &mut rules {
            match &mut rule.rule {
                Rule::DataBar(bar) => {
                    bar.min = Threshold::new(ThresholdKind::Percentile, "5");
                    bar.max = Threshold::new(ThresholdKind::AutoMax, "");
                    bar.axis = match bar.axis {
                        BarAxis::Automatic => BarAxis::Midpoint,
                        BarAxis::Midpoint => BarAxis::None,
                        BarAxis::None => BarAxis::Automatic,
                    };
                    bar.direction = BarDirection::RightToLeft;
                    bar.gradient ^= true;
                    bar.negative_color = Some(Color::rgb(0x00B050));
                    bar.show_value ^= true;
                }
                Rule::ColorScale(points) => {
                    points[0].threshold = Threshold::new(ThresholdKind::Formula, "$N$1*2");
                    points[0].color = Color::rgb(0x7030A0);
                }
                Rule::IconSet(set) => {
                    set.reverse ^= true;
                    set.show_value ^= true;
                    set.thresholds[1].inclusive ^= true;
                    set.thresholds[1].threshold = Threshold::new(ThresholdKind::Number, "-5");
                    if let Some(custom) = &mut set.custom {
                        custom[0] = Some((IconStyle::Stars3, 2));
                    }
                }
                _ => {}
            }
        }
        book.set_conditional_rules(sheet, rules);
        zcel_io::save(&book, sheet, &out.join("cf-edited.xlsx")).unwrap();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join("cf-edited-over.xlsx"),
            Some(&source),
        )
        .unwrap();

        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, n) in ["-40", "-10", "0", "30", "60"].into_iter().enumerate() {
            book.set_input(sheet, CellRef::new(r as u32, 0), n).unwrap();
        }
        let bar = Rule::DataBar(DataBar::excel(Color::rgb(0x638EC6)));
        let range = CellRange::new(at("A1"), at("A5"));
        book.add_conditional_rule(
            sheet,
            zcel_core::ConditionalRule::new(vec![range], bar, Default::default()),
        )
        .unwrap();
        zcel_io::save(&book, sheet, &out.join("cf-menu-bar.xlsx")).unwrap();
    }
    {
        // A rule of every kind the New Formatting Rule dialog makes, one
        // to a column: each Format Style as the dialog starts it, then
        // the rules that format cells, the first of each pair with no
        // format set and the second with one.
        use zcel_core::{
            Color, Comparison, ConditionalRule, DataBar, IconSet, IconStyle, Rule, ScalePoint,
            StylePatch, TextMatch, Threshold, TimePeriod,
        };
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let point = |threshold, rgb| ScalePoint {
            threshold,
            color: Color::rgb(rgb),
        };
        let mut bar = DataBar::excel(Color::rgb(0x638EC6));
        (bar.gradient, bar.border_color, bar.negative_border_color) = (false, None, None);
        let rules = [
            Rule::ColorScale(vec![
                point(Threshold::min(), 0xFF7128),
                point(Threshold::max(), 0xFFEF9C),
            ]),
            Rule::ColorScale(vec![
                point(Threshold::min(), 0xF8696B),
                point(Threshold::percentile(50.), 0xFFEB84),
                point(Threshold::max(), 0x63BE7B),
            ]),
            Rule::DataBar(bar),
            Rule::IconSet(IconSet::new(IconStyle::TrafficLights3)),
            Rule::CellIs {
                op: Comparison::Between,
                value: "5".into(),
                second: Some("$A$1*2".into()),
            },
            Rule::CellIs {
                op: Comparison::NotEqual,
                value: "\"a\"".into(),
                second: None,
            },
            Rule::Text {
                op: TextMatch::Contains,
                text: "ab".into(),
            },
            Rule::Text {
                op: TextMatch::EndsWith,
                text: "0".into(),
            },
            Rule::TimePeriod(TimePeriod::Yesterday),
            Rule::TimePeriod(TimePeriod::NextMonth),
            Rule::Blanks { not: false },
            Rule::Blanks { not: true },
            Rule::Errors { not: false },
            Rule::Errors { not: true },
            Rule::Top {
                bottom: false,
                percent: false,
                rank: 10,
            },
            Rule::Top {
                bottom: true,
                percent: true,
                rank: 25,
            },
            Rule::Average {
                below: false,
                or_equal: false,
                std_dev: 0,
            },
            Rule::Average {
                below: true,
                or_equal: false,
                std_dev: 2,
            },
            Rule::Average {
                below: false,
                or_equal: true,
                std_dev: 0,
            },
            Rule::Duplicates { unique: false },
            Rule::Duplicates { unique: true },
            Rule::Expression("$A1>5".into()),
            Rule::Expression("MOD(ROW(),2)=0".into()),
        ];
        let formatted = StylePatch {
            bold: Some(true),
            fill: Some(Some(Color::rgb(0xFFC7CE))),
            font_color: Some(Some(Color::rgb(0x9C0006))),
            ..StylePatch::default()
        };
        for (c, rule) in rules.into_iter().enumerate() {
            let c = c as u32;
            for r in 0..7 {
                let n = (i64::from(r) - 3) * 10;
                book.set_input(sheet, CellRef::new(r, c), &n.to_string())
                    .unwrap();
            }
            let range = CellRange::new(CellRef::new(0, c), CellRef::new(6, c));
            let graded = matches!(
                rule,
                Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_)
            );
            let format = if graded || c.is_multiple_of(2) {
                StylePatch::default()
            } else {
                formatted
            };
            book.add_conditional_rule(sheet, ConditionalRule::new(vec![range], rule, format))
                .unwrap();
        }
        let path = out.join("cf-new-rules.xlsx");
        zcel_io::save(&book, sheet, &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        assert_eq!(
            again.conditional_rules(again.first_sheet()),
            book.conditional_rules(sheet)
        );
    }
    {
        // Themes applied: to a file of Excel's, saved into it, and to a
        // new book, whose theme part is zcel's own given the theme.
        use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
        use zcel_core::{Color, StylePatch};
        let facet = THEMES.iter().find(|t| t.label == "Facet").unwrap();
        let slate = COLOR_SETS.iter().find(|s| s.label == "Slipstream").unwrap();
        let fonts = FONT_SETS.iter().find(|s| s.label == "Georgia").unwrap();
        let mut book = zcel_io::load(&fixtures().join("theme-src.xlsx"))
            .unwrap()
            .book;
        book.apply_theme(facet.into());
        let path = out.join("theme-facet.xlsx");
        std::fs::copy(fixtures().join("theme-src.xlsx"), &path).unwrap();
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();

        // The workbook's own table styles, saved both ways, and with a
        // style changed, one deleted and one made:
        // `make-table-styles.ps1 -Check` prints Excel's reading of each.
        use zcel_core::{TableElement, TableFormat, TableStyleDef};
        let source = fixtures().join("table-styles.xlsx");
        let mut book = zcel_io::load(&source).unwrap().book;
        let path = out.join("table-styles.xlsx");
        std::fs::copy(&source, &path).unwrap();
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();
        let path = out.join("table-styles-new.xlsx");
        zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();
        let format = |rgb| TableFormat {
            patch: StylePatch {
                fill: Some(Some(Color::rgb(rgb))),
                italic: Some(true),
                ..StylePatch::default()
            },
            ..TableFormat::default()
        };
        let mut mine = book.own_table_style("Mine").unwrap().clone();
        mine.name = "Renamed".to_owned();
        mine.set_element(TableElement::HeaderRow, Some(format(0x336699)));
        mine.set_element(TableElement::LastTotalCell, None);
        book.change_table_style("Mine", mine).unwrap();
        book.delete_table_style("Both").unwrap();
        let mut made = TableStyleDef {
            name: "Made in zcel".to_owned(),
            for_tables: false,
            ..TableStyleDef::default()
        };
        made.set_element(TableElement::FirstSubtotalRow, Some(format(0xFFEEDD)));
        book.add_table_style(made).unwrap();
        book.set_default_table_style("TableStyleLight9", false);
        book.set_default_table_style("Made in zcel", true);
        let path = out.join("table-styles-edited.xlsx");
        std::fs::copy(&source, &path).unwrap();
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();

        // Table styles with formats zcel does not model whole, saved both
        // ways, and with a stripe that has a size and no format:
        // `make-table-style-formats.ps1 -Check` prints Excel's reading.
        let source = fixtures().join("table-style-formats.xlsx");
        let mut book = zcel_io::load(&source).unwrap().book;
        let path = out.join("table-style-formats.xlsx");
        std::fs::copy(&source, &path).unwrap();
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();
        let path = out.join("table-style-formats-new.xlsx");
        zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();
        let mut rich = book.own_table_style("Rich").unwrap().clone();
        rich.set_element(
            TableElement::SecondColumnStripe,
            Some(TableFormat::default()),
        );
        for element in &mut rich.elements {
            if element.0 == TableElement::SecondColumnStripe {
                element.1 = 2;
            }
        }
        book.change_table_style("Rich", rich).unwrap();
        let path = out.join("table-style-formats-stripe.xlsx");
        zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();

        // What names the theme beside what equals it, saved both ways:
        // `make-theme-refs.ps1 -Check` prints Excel's reading of each.
        let source = fixtures().join("theme-refs.xlsx");
        let book = zcel_io::load(&source).unwrap().book;
        let path = out.join("theme-refs.xlsx");
        std::fs::copy(&source, &path).unwrap();
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();
        let path = out.join("theme-refs-new.xlsx");
        zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();

        let mut book = Book::new();
        let sheet = book.first_sheet();
        for index in 0..12u8 {
            let cell = CellRef::new(u32::from(index), 0);
            book.set_input(sheet, cell, &index.to_string()).unwrap();
            let rgb = book.theme_colors()[usize::from(index)];
            let fill = StylePatch {
                fill: Some(Some(Color::themed(index, 0., rgb))),
                ..StylePatch::default()
            };
            book.set_style(sheet, CellRange::single(cell), fill);
        }
        book.apply_theme(facet.into());
        zcel_io::save(&book, sheet, &out.join("theme-new-facet.xlsx")).unwrap();
        book.apply_theme_colors(slate.into());
        book.apply_theme_fonts(fonts.into());
        zcel_io::save(&book, sheet, &out.join("theme-new-parts.xlsx")).unwrap();

        // Rich text whose runs name the theme's fonts and a colour of it,
        // in a new file and after another theme: Excel is to read each
        // run's `Font.ThemeFont` and name (`make-theme-refs.ps1 -Runs`).
        use zcel_core::{FontFamily, RichText, RunFont, TextRun, ThemeFont};
        let run = |text: &str, family, color| TextRun {
            text: text.into(),
            font: Some(RunFont {
                family: Some(family),
                color,
                ..RunFont::default()
            }),
        };
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rich = RichText {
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
        };
        book.load_rich(sheet, CellRef::new(0, 0), &rich);
        zcel_io::save(&book, sheet, &out.join("theme-runs-new.xlsx")).unwrap();
        book.apply_theme(facet.into());
        zcel_io::save(&book, sheet, &out.join("theme-runs-facet.xlsx")).unwrap();
    }
    {
        // Rich text as zcel's cell editor commits it: the cell in its first
        // character's font, and runs in whole fonts of their own (family and
        // size written, colours in RGB) where they differ from it, raised and
        // lowered ones among them. The app's `write_rich_edit_files_for_excel`
        // writes the editor's own saves of `rich-edit.xlsx`.
        use zcel_core::{
            CellInput, Color, FontFamily, FontSize, RichText, RunFont, StylePatch, TextRun,
            Underline, VertAlign,
        };
        let font = |change: fn(&mut RunFont)| {
            let mut font = RunFont {
                family: Some(FontFamily::named("Calibri")),
                size: Some(FontSize::from_points(11.)),
                ..RunFont::default()
            };
            change(&mut font);
            Some(font)
        };
        let run = |text: &str, font: Option<RunFont>| TextRun {
            text: text.to_owned(),
            font,
        };
        let cells = [
            (
                "A1",
                vec![run("Hello", None), run(" world", font(|_| {}))],
                true,
            ),
            (
                "A2",
                vec![
                    run("E = mc", None),
                    run("2", font(|f| f.vert_align = VertAlign::Superscript)),
                    run(" ", None),
                    run(
                        "red",
                        font(|f| {
                            f.family = Some(FontFamily::named("Arial"));
                            f.size = Some(FontSize::from_points(14.));
                            f.italic = true;
                            f.underline = Underline::Single;
                            f.strikethrough = true;
                            f.color = Some(Color::rgb(0xFF0000));
                        }),
                    ),
                ],
                false,
            ),
            (
                "A3",
                vec![
                    run("H", None),
                    run("2", font(|f| f.vert_align = VertAlign::Subscript)),
                    run("O", None),
                ],
                false,
            ),
            // Text that reads as a number, kept text by its apostrophe.
            ("A4", vec![run("1", None), run("2", font(|_| {}))], true),
            (
                "A5",
                vec![
                    run("Hello ", None),
                    run(
                        "world",
                        font(|f| {
                            f.size = Some(FontSize::from_points(16.));
                            f.color = Some(Color::rgb(0x0070C0));
                        }),
                    ),
                ],
                false,
            ),
        ];
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, runs, bold) in cells {
            let rich = RichText {
                runs,
                phonetic: String::new(),
            };
            book.apply_inputs(&[(s, at(cell), CellInput::Rich(rich))]);
            if bold {
                let patch = StylePatch {
                    bold: Some(true),
                    ..StylePatch::default()
                };
                book.set_style(s, CellRange::single(at(cell)), patch);
            }
        }
        assert_eq!(book.input(s, at("A4")).as_deref(), Some("'12"));
        zcel_io::save(&book, s, &out.join("rich-made.xlsx")).unwrap();
    }
    {
        // What zcel's new dialogs set, written afresh: Excel's colour, icon
        // and custom filters made again by zcel, sizes set as the Row Height
        // and Column Width dialogs set them, and ranges added from Allow Edit
        // Ranges under a password hashed by zcel.
        let source = fixtures().join("dialogs.xlsx");
        let excel = zcel_io::load(&source).unwrap().book;
        let mut book = zcel_io::load(&source).unwrap().book;
        for sheet in book.sheet_ids() {
            if let Some(filter) = excel.auto_filter(sheet).cloned() {
                book.remove_auto_filter(sheet);
                for row in 1..12 {
                    book.set_line_hidden(sheet, Axis::Rows, row, false);
                }
                book.add_auto_filter(sheet, filter.range);
                for (col, f) in filter.columns {
                    book.set_column_filter(sheet, col, Some(f));
                }
                book.filter_rows(sheet);
            }
        }
        let sizes = book.sheet_by_name("Sizes").unwrap();
        for row in 0..12 {
            book.set_row_height(sizes, row, None);
            book.set_line_hidden(sizes, Axis::Rows, row, false);
        }
        for col in 0..8 {
            book.set_col_width(sizes, col, None);
            book.set_line_hidden(sizes, Axis::Cols, col, false);
        }
        // Rows 3 and 4 at 30 points, row 6 at 18.5; row 8 given 25 and then
        // 0, so hidden; column B 12.3 characters (13 with padding, 12.29
        // shown), D 20 (20.71), F given 15 and then 0.
        for (row, points) in [(2, 30.), (3, 30.), (5, 18.5), (7, 25.)] {
            book.set_row_height(sizes, row, Some(zcel_core::RowHeight::custom(points)));
        }
        book.set_line_hidden(sizes, Axis::Rows, 7, true);
        for (col, width) in [(1, 13.), (3, 5302. / 256.), (5, 4022. / 256.)] {
            book.set_col_width(sizes, col, Some(width));
        }
        book.set_line_hidden(sizes, Axis::Cols, 5, true);
        let ranges = book.sheet_by_name("Ranges").unwrap();
        let mut listed = book.protected_ranges(ranges).to_vec();
        listed.push(zcel_core::ProtectedRange {
            name: "Added".to_owned(),
            ranges: vec![
                CellRange::new(at("J1"), at("K3")),
                CellRange::single(at("M7")),
            ],
            password: Some(PasswordHash::new("zcel pw")),
            file_extras: Vec::new(),
            unlocked: false,
        });
        listed[1].name = "Renamed".to_owned();
        listed[1].password = Some(PasswordHash::new("now"));
        listed.remove(0);
        book.set_protected_ranges(ranges, listed);
        zcel_io::save_as(
            &book,
            book.first_sheet(),
            &out.join("dialogs-new.xlsx"),
            None,
        )
        .unwrap();
    }

    // A new book: a cell in the theme's first accent and a new chart, in
    // the Office 2013 - 2022 theme and the chart's first style.
    let mut book = styled_data("Sheet1");
    let s = book.first_sheet();
    book.set_style(
        s,
        CellRange::single(at("F1")),
        zcel_core::StylePatch {
            fill: Some(Some(zcel_core::Color::themed(4, 0., 0x4472C4))),
            ..zcel_core::StylePatch::default()
        },
    );
    let chart = book
        .chart_from_range(s, CellRange::new(at("A1"), at("D5")), ChartType::Column)
        .unwrap();
    let chart = zcel_io::chart_in_its_style(&chart, &book, s);
    book.add_drawing(s, anchor(6), DrawingKind::Chart(Arc::new(chart)), None)
        .unwrap();
    zcel_io::save(&book, s, &out.join("new-book-theme.xlsx")).unwrap();

    // New charts of each kind, each in its kind's first style; and the
    // same given the fourth style of their galleries.
    for (name, place) in [
        ("chart-styles-new.xlsx", 0),
        ("chart-styles-fourth.xlsx", 3),
    ] {
        let mut book = styled_data("Data");
        let s = book.first_sheet();
        for (n, kind) in ChartType::ALL.into_iter().enumerate() {
            let range = if kind == ChartType::Pie {
                CellRange::new(at("A1"), at("B5"))
            } else {
                CellRange::new(at("A1"), at("D5"))
            };
            let chart = book.chart_from_range(s, range, kind).unwrap();
            // A surface has no gallery.
            let chart = match zcel_core::chart::styles::gallery(kind).get(place) {
                Some(style) => zcel_io::chart_in_style(&chart, *style, &book, s).unwrap(),
                None => zcel_io::chart_in_its_style(&chart, &book, s),
            };
            book.add_drawing(
                s,
                anchor(1 + 16 * n as u32),
                DrawingKind::Chart(Arc::new(chart)),
                None,
            )
            .unwrap();
        }
        zcel_io::save(&book, s, &out.join(name)).unwrap();
    }

    // A chart of every form and combination; and the same, each changed to
    // the next in the opened file.
    let choices: Vec<ChartChoice> = (ChartForm::ALL.into_iter().map(ChartChoice::from))
        .chain(Combo::ALL.into_iter().map(ChartChoice::from))
        .collect();
    let refused = |choice: ChartChoice, count: usize| match choice {
        ChartChoice::Form(form) => form.refusal(count).is_some(),
        ChartChoice::Combo(_) => false,
    };
    let mut book = prices("Data");
    let s = book.first_sheet();
    for (n, choice) in choices.iter().enumerate() {
        let count = (3..6).find(|n| !refused(*choice, *n)).unwrap();
        let range = CellRange::new(at("A1"), CellRef::new(6, count as u32));
        let chart = book.chart_from_range(s, range, *choice).unwrap();
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        let kind = DrawingKind::Chart(Arc::new(chart));
        book.add_drawing(s, anchor(1 + 16 * n as u32), kind, None)
            .unwrap();
    }
    let made = out.join("chart-forms.xlsx");
    zcel_io::save(&book, s, &made).unwrap();
    let mut book = zcel_io::load(&made).unwrap().book;
    let ids: Vec<zcel_core::DrawingId> = book.drawings(s).map(|d| d.id).collect();
    for (n, id) in ids.into_iter().enumerate() {
        let drawing = book.drawings(s).find(|d| d.id == id).unwrap();
        let DrawingKind::Chart(chart) = &drawing.kind else {
            panic!("a chart")
        };
        let mut chart = (**chart).clone();
        let count = chart.all_series().count();
        let next = (1..).map(|by| choices[(n + by) % choices.len()]);
        chart.set_choice(next.into_iter().find(|c| !refused(*c, count)).unwrap());
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        assert!(book.set_chart(s, id, chart));
    }
    let changed = out.join("chart-forms-changed.xlsx");
    zcel_io::save_as(&book, s, &changed, Some(&made)).unwrap();

    // Excel's plain charts given each element they can have, one of them
    // its rows and columns switched and one moved to a chart sheet; and
    // a new chart with every element.
    let source = fixtures().join("chart-elements.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    for name in ["Column", "Line", "Area", "NoAxes", "Table"] {
        let s = book.sheet_by_name(name).unwrap();
        let drawing = book.drawings(s).next().unwrap();
        let id = drawing.id;
        let DrawingKind::Chart(chart) = &drawing.kind else {
            panic!("a chart")
        };
        let mut chart = (**chart).clone();
        if name == "NoAxes" {
            let switched = book.chart_switched(s, &chart).unwrap();
            chart = zcel_io::chart_in_its_style(&switched, &book, s);
        } else if name == "Table" {
            book.remove_drawing(s, id);
            book.add_chart_sheet("Moved", s, chart).unwrap();
            continue;
        } else {
            every_element(&mut chart);
        }
        assert!(book.set_chart(s, id, chart));
    }
    let s = book.sheet_by_name("NoGrid").unwrap();
    let mut chart = book
        .chart_from_range(s, CellRange::new(at("A1"), at("D5")), ChartType::Line)
        .unwrap();
    every_element(&mut chart);
    let chart = zcel_io::chart_in_its_style(&chart, &book, s);
    let kind = DrawingKind::Chart(Arc::new(chart));
    book.add_drawing(s, anchor(20), kind, None).unwrap();
    let changed = out.join("chart-elements-changed.xlsx");
    zcel_io::save_as(&book, s, &changed, Some(&source)).unwrap();

    // Each chart recommended for some cells; and charts with logarithmic
    // axes, axes crossing elsewhere and blanks drawn in each way.
    let mut book = styled_data("Data");
    let s = book.first_sheet();
    let cells = [CellRange::new(at("A1"), at("D5"))];
    for (n, made) in book.recommended_charts(s, &cells).into_iter().enumerate() {
        let chart = zcel_io::chart_in_its_style(&made.chart, &book, s);
        let kind = DrawingKind::Chart(Arc::new(chart));
        book.add_drawing(s, anchor(20 + 16 * n as u32), kind, None)
            .unwrap();
    }
    zcel_io::save(&book, s, &out.join("charts-recommended.xlsx")).unwrap();
    let mut book = styled_data("Data");
    for (n, form) in [ChartType::Column, ChartType::Line, ChartType::Scatter]
        .into_iter()
        .enumerate()
    {
        use zcel_core::chart::{AxisField, AxisPart, Blanks};
        let mut chart = book.chart_from_range(s, cells[0], form).unwrap();
        for (axis, field, input) in [
            (AxisPart::Value, AxisField::LogBase, ["10", "2", ""][n]),
            (AxisPart::Value, AxisField::Crossed, ["100", "max", "5"][n]),
            (AxisPart::Category, AxisField::Crossed, ["2", "max", ""][n]),
        ] {
            chart.set_axis_input(axis, field, input).unwrap();
        }
        chart.blanks = [Blanks::Gap, Blanks::Zero, Blanks::Joined][n];
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        let kind = DrawingKind::Chart(Arc::new(chart));
        book.add_drawing(s, anchor(20 + 16 * n as u32), kind, None)
            .unwrap();
    }
    zcel_io::save(&book, s, &out.join("chart-axes.xlsx")).unwrap();

    // A chart sheet made in zcel, a copy of it with a red tab in front of
    // it, printing portrait; and Excel's chart sheets with the first's
    // chart made a line chart, the second one's copied.
    let mut book = styled_data("Data");
    let s = book.first_sheet();
    let chart = book
        .chart_from_range(s, CellRange::new(at("A1"), at("D5")), ChartType::Column)
        .unwrap();
    let chart = zcel_io::chart_in_its_style(&chart, &book, s);
    let sheet = book.add_chart_sheet("Chart1", s, chart).unwrap();
    let copy = book.duplicate_sheet(sheet).unwrap();
    book.set_tab_color(copy, Some(zcel_core::Color::rgb(0xFF0000)));
    let mut setup = book.page_setup(copy).clone();
    setup.orientation = zcel_core::print::Orientation::Portrait;
    book.set_page_setup(copy, setup);
    book.set_active_sheet(Some(copy));
    zcel_io::save(&book, copy, &out.join("chart-sheets-made.xlsx")).unwrap();
    let source = fixtures().join("chart-sheets.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheets = book.sheet_ids();
    let drawing = book.sheet_chart(sheets[0]).unwrap().clone();
    let DrawingKind::Chart(chart) = &drawing.kind else {
        panic!("a chart")
    };
    let mut chart = (**chart).clone();
    chart.set_choice(ChartForm::Line.into());
    assert!(book.set_chart(sheets[0], drawing.id, chart));
    book.duplicate_sheet(sheets[1]).unwrap();
    let changed = out.join("chart-sheets-changed.xlsx");
    zcel_io::save_as(&book, sheets[0], &changed, Some(&source)).unwrap();

    // Excel's charts in each style, each given the next style of its
    // gallery (as `a_style_picked_formats_the_chart_as_excel_does`).
    let source = chart_styles();
    let mut book = zcel_io::load(&source).unwrap().book;
    for sheet in book.sheet_ids() {
        let charts: Vec<(zcel_core::DrawingId, Chart)> = book
            .drawings(sheet)
            .filter_map(|d| match &d.kind {
                DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
                _ => None,
            })
            .collect();
        for (id, chart) in charts {
            let styles = chart.styles();
            let at = styles.iter().position(|s| Some(*s) == chart.style).unwrap();
            let to = styles[(at + 1) % styles.len()];
            let styled = zcel_io::chart_in_style(&chart, to, &book, sheet).unwrap();
            assert!(book.set_chart(sheet, id, styled));
        }
    }
    let s = book.first_sheet();
    zcel_io::save_as(
        &book,
        s,
        &out.join("chart-styles-picked.xlsx"),
        Some(&source),
    )
    .unwrap();

    // Excel's chart with colours set by hand, given Style 5 of the gallery
    // (`a_style_from_the_gallery_clears_colours_set_by_hand`).
    let source = fixtures().join("chart-styles-gallery-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let drawing = book.drawings(s).next().unwrap();
    let (id, DrawingKind::Chart(chart)) = (drawing.id, &drawing.kind) else {
        panic!("a chart")
    };
    let styled = zcel_io::chart_in_style(chart, chart.styles()[4], &book, s).unwrap();
    assert!(book.set_chart(s, id, styled));
    zcel_io::save_as(
        &book,
        s,
        &out.join("chart-styles-gallery.xlsx"),
        Some(&source),
    )
    .unwrap();

    // Excel's charts of `chart-style-src.xlsx` given new kinds, drawn as
    // their styles draw them: the pie made columns, the monochromatic
    // columns made lines.
    let source = fixtures().join("chart-style-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let charts: Vec<(zcel_core::DrawingId, Chart)> = book
        .drawings(s)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, (**c).clone())),
            _ => None,
        })
        .collect();
    for (n, kind) in [(1, ChartType::Column), (2, ChartType::Line)] {
        let (id, chart) = &charts[n];
        let mut chart = chart.clone();
        chart.set_type(kind);
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        assert!(book.set_chart(s, *id, chart));
    }
    zcel_io::save_as(&book, s, &out.join("chart-styles-kind.xlsx"), Some(&source)).unwrap();
    println!("wrote {}", out.display());
}

/// How every cell of `A1:J12` looks, with what else a theme colours:
/// each colour with the theme colour it names when `named`.
fn themed_looks(book: &Book, named: bool) -> Vec<String> {
    use zcel_core::{Color, Side};
    let sheet = book.first_sheet();
    let said = |color: Option<Color>| match color {
        Some(c) if named => format!("{:06X}{:?}", c.to_rgb(), c.theme()),
        Some(c) => format!("{:06X}", c.to_rgb()),
        None => "-".to_owned(),
    };
    let mut looks = Vec::new();
    for row in 0..12 {
        for col in 0..10 {
            let cell = CellRef::new(row, col);
            let style = book.style_at(sheet, cell);
            // A font with the theme font it names when `named`.
            let family = style.font_family.unwrap_or(book.default_font().family);
            let family = match family.theme() {
                Some(which) if named => format!("{} {which:?}", family.name()),
                _ => family.name().to_owned(),
            };
            let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom].map(|side| {
                let border = style.borders.get(side);
                border.map_or("-".to_owned(), |b| {
                    format!("{:?} {}", b.style, said(b.color))
                })
            });
            looks.push(format!(
                "{cell}: {family} font {} fill {} {} borders {sides:?}",
                said(style.font_color),
                said(style.fill),
                said(style.fill_background),
            ));
        }
    }
    for rule in book.conditional_rules(sheet) {
        looks.push(format!(
            "{} font {} fill {}",
            rule.ranges_text(),
            said(rule.format.font_color.flatten()),
            said(rule.format.fill.flatten())
        ));
    }
    looks.push(format!("tab {}", said(book.tab_color(sheet))));
    looks.push(format!("theme {:06X?}", book.theme_colors()));
    looks.push(format!("charts {:06X?}", book.chart_accents()));
    looks
}

/// The looks of `ours` that are not those of `excel`.
fn looks_apart(ours: &Book, excel: &Book, named: bool) -> Vec<(String, String)> {
    let (ours, excel) = (themed_looks(ours, named), themed_looks(excel, named));
    assert_eq!(ours.len(), excel.len());
    let pairs = ours.into_iter().zip(excel);
    pairs.filter(|(a, b)| a != b).collect()
}

/// A theme but its effects, which zcel keeps as the file has them.
fn theme_said(book: &Book) -> (String, zcel_core::ThemeColors, zcel_core::ThemeFonts) {
    let theme = book.theme();
    (
        theme.name.clone(),
        theme.colors.clone(),
        theme.fonts.clone(),
    )
}

/// The colour and font schemes of a file's theme part.
fn schemes_of(path: &Path) -> (String, String) {
    let theme = part_text(path, "xl/theme/theme1.xml");
    let colors = element_of(&theme, "a:clrScheme").unwrap();
    let fonts = element_of(&theme, "a:fontScheme").unwrap();
    // The names of the two Latin faces; those of other scripts are the
    // file's own, and zcel writes no `panose`, not knowing the fonts.
    let latin: Vec<String> = ["a:majorFont", "a:minorFont"]
        .iter()
        .map(|of| {
            let font = element_of(&fonts, of).unwrap();
            attribute_of(&font, "a:latin", "typeface").unwrap()
        })
        .collect();
    (colors, latin.join(", "))
}

/// A file's table styles as its stylesheet says them: the `tableStyles`
/// element with each element's `dxfId` replaced by the format it names.
fn table_styles_said(path: &Path) -> String {
    let styles = part_text(path, "xl/styles.xml");
    let dxfs = element_of(&styles, "dxfs").unwrap_or_default();
    let dxfs: Vec<&str> = dxfs.split("<dxf>").skip(1).collect();
    let said = element_of(&styles, "tableStyles").unwrap();
    let mut out = String::new();
    let mut rest = said.as_str();
    while let Some(at) = rest.find(" dxfId=\"") {
        let from = at + " dxfId=\"".len();
        let len = rest[from..].find('"').unwrap();
        let id: usize = rest[from..from + len].parse().unwrap();
        let dxf = dxfs[id].split("</dxf>").next().unwrap();
        out.push_str(&rest[..at]);
        out.push_str(&format!(" dxf=[{dxf}]"));
        rest = &rest[from + len + 1..];
    }
    out.push_str(rest);
    out
}

/// The workbook's own table and PivotTable styles (`table-styles.xlsx`,
/// from `make-table-styles.ps1`: a style with every element of a table,
/// one for PivotTables only, one for both, a copy Excel made of Table
/// Style Medium 2, and two of them the workbook's defaults) are read
/// with what they are offered for, and written as Excel wrote them.
#[test]
fn the_workbooks_own_table_styles_are_read_and_written_as_excel_writes_them() {
    use zcel_core::{BorderStyle, Color, TableElement};
    let dir = tempfile::tempdir().unwrap();
    let source = fixtures().join("table-styles.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let looks = book.table_looks().clone();
    let offered: Vec<(&str, bool, bool)> = looks
        .custom
        .iter()
        .map(|s| (s.name.as_str(), s.for_tables, s.for_pivots))
        .collect();
    assert_eq!(
        offered,
        [
            ("Both", true, true),
            ("Medium2 Copy", true, false),
            ("Mine", true, false),
            ("Pivots", false, true),
        ]
    );
    assert_eq!(book.default_table_style(), "Mine");
    assert_eq!(book.default_pivot_style(), "Pivots");
    assert!(book.table_style_names().contains(&"Mine".to_owned()));
    assert!(!book.table_style_names().contains(&"Pivots".to_owned()));
    assert!(book.pivot_style_names().contains(&"Pivots".to_owned()));
    assert!(!book.pivot_style_names().contains(&"Mine".to_owned()));

    let mine = book.own_table_style("Mine").unwrap();
    assert_eq!(mine.elements.len(), 13);
    let (size, whole) = mine.element(TableElement::WholeTable).unwrap();
    assert_eq!(size, 1);
    let left = whole.patch.left.flatten().unwrap();
    assert_eq!(
        (left.style, left.color),
        (BorderStyle::Medium, Some(Color::rgb(0x204080)))
    );
    assert_eq!(whole.vertical.unwrap().style, BorderStyle::Dashed);
    let between = whole.horizontal.unwrap().color.unwrap();
    assert_eq!(between.theme().map(|t| t.0), Some(4));
    assert_eq!(mine.element(TableElement::FirstRowStripe).unwrap().0, 2);
    assert_eq!(mine.element(TableElement::FirstColumnStripe).unwrap().0, 3);
    let pivots = book.own_table_style("Pivots").unwrap();
    let kinds: Vec<TableElement> = pivots.elements.iter().map(|e| e.0).collect();
    assert_eq!(
        kinds,
        [
            TableElement::WholeTable,
            TableElement::HeaderRow,
            TableElement::FirstSubtotalRow,
            TableElement::PageFieldLabels,
        ]
    );
    // Excel's copy of Medium 2 is zcel's Medium 2 in the file's theme.
    let copy = book.own_table_style("Medium2 Copy").unwrap();
    let built_in = book.table_style("TableStyleMedium2").unwrap();
    assert_eq!(copy.in_order(), built_in.in_order());

    // Saved into a copy of the file it came from, and as a new file.
    let into = dir.path().join("into.xlsx");
    std::fs::copy(&source, &into).unwrap();
    zcel_io::save(&book, book.first_sheet(), &into).unwrap();
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &fresh, None).unwrap();
    // Every format is the file's own text of it, the identifier Excel
    // stamped on each style too.
    for saved in [&into, &fresh] {
        let back = zcel_io::load(saved).unwrap().book;
        assert_eq!(*back.table_looks(), looks, "{saved:?}");
        assert_eq!(
            table_styles_said(saved),
            table_styles_said(&source),
            "{saved:?}"
        );
        let table = part_text(saved, "xl/tables/table1.xml");
        assert!(table.contains(r#"<tableStyleInfo name="Mine""#), "{table}");
    }
    // Saved again, no format of a style is left behind.
    let count = |path: &Path| attribute_of(&part_text(path, "xl/styles.xml"), "dxfs", "count");
    let again = zcel_io::load(&into).unwrap().book;
    let before = count(&into);
    zcel_io::save(&again, again.first_sheet(), &into).unwrap();
    assert_eq!(count(&into), before);
    assert_eq!(count(&into), count(&source));
}

/// What a table style's elements have that zcel does not model whole
/// (`table-style-formats.xlsx`, from `make-table-style-formats.ps1`: a
/// style for tables and one for PivotTables with a pattern fill of two
/// colours, one in theme colours, a gradient, a struck-through font in
/// a tinted theme colour, six kinds of line with both inner ones, and
/// stripes two to four wide) is saved as the file had it, to the
/// letter, until the element is changed; and then only that element is
/// the model's.
#[test]
fn a_table_styles_formats_are_saved_as_the_file_had_them() {
    use zcel_core::{StylePatch, TableElement, TableFormat};
    let dir = tempfile::tempdir().unwrap();
    let source = fixtures().join("table-style-formats.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let said = table_styles_said(&source);
    for wanted in [
        r#"<patternFill patternType="lightGray"><fgColor rgb="FFC00000"/><bgColor rgb="FFFFFFC0"/>"#,
        r#"<patternFill patternType="lightUp"><fgColor theme="5" tint="0.39997558519241921"/>"#,
        r#"<gradientFill degree="90"><stop position="0">"#,
        r#"<font><strike/><color theme="4" tint="-0.499984740745262"/></font>"#,
        r#"<vertical style="hair">"#,
        r#"<horizontal style="dashDot">"#,
        r#"type="firstColumnStripe" size="4""#,
        r#" xr9:uid="{"#,
        r#"<tableStyle name="Rich Pivot" table="0" count="7""#,
    ] {
        assert!(said.contains(wanted), "the fixture has no {wanted}: {said}");
    }
    let into = dir.path().join("into.xlsx");
    std::fs::copy(&source, &into).unwrap();
    zcel_io::save(&book, book.first_sheet(), &into).unwrap();
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &fresh, None).unwrap();
    let count = |path: &Path| attribute_of(&part_text(path, "xl/styles.xml"), "dxfs", "count");
    for saved in [&into, &fresh] {
        assert_eq!(table_styles_said(saved), said, "{saved:?}");
        assert_eq!(count(saved), count(&source), "{saved:?}");
        let back = zcel_io::load(saved).unwrap().book;
        assert_eq!(back.table_looks(), book.table_looks(), "{saved:?}");
        // And again from what was saved.
        let again = dir.path().join("again.xlsx");
        zcel_io::save_as(&back, back.first_sheet(), &again, None).unwrap();
        assert_eq!(table_styles_said(&again), said, "{saved:?}");
    }
    // The identifier's namespace is one the new file's stylesheet says.
    let styles = part_text(&fresh, "xl/styles.xml");
    assert!(styles.contains(r#"xmlns:xr9=""#), "{styles}");

    // Another theme leaves the text, which names the theme, as it is.
    let themes = zcel_core::theme::THEMES.iter();
    let facet = themes.clone().find(|t| t.label == "Facet").unwrap();
    let mut themed = book.clone();
    themed.apply_theme(facet.into());
    let path = dir.path().join("themed.xlsx");
    zcel_io::save_as(&themed, themed.first_sheet(), &path, None).unwrap();
    assert_eq!(table_styles_said(&path), said);

    // A copy has the formats and not the identifier; a changed element
    // is written from the model, the others still as the file had them.
    let rich = book.own_table_style("Rich").unwrap().clone();
    let copy = rich.copy_named("Rich 2".to_owned());
    book.add_table_style(copy).unwrap();
    let mut changed = rich;
    let bold = TableFormat {
        patch: StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        },
        ..TableFormat::default()
    };
    changed.set_element(TableElement::TotalRow, Some(bold));
    book.change_table_style("Rich", changed).unwrap();
    let path = dir.path().join("changed.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &path, None).unwrap();
    let now = table_styles_said(&path);
    let style = |said: &str, name: &str| {
        let from = said.find(&format!(r#"<tableStyle name="{name}""#)).unwrap();
        let len = said[from..].find("</tableStyle>").unwrap();
        said[from..from + len].to_owned()
    };
    let uid = |style: &str| style.contains(" xr9:uid=");
    let elements = |style: &str| style[style.find('>').unwrap()..].to_owned();
    assert!(uid(&style(&now, "Rich")) && !uid(&style(&now, "Rich 2")));
    assert_eq!(
        elements(&style(&now, "Rich 2")),
        elements(&style(&said, "Rich"))
    );
    assert_eq!(style(&now, "Rich Pivot"), style(&said, "Rich Pivot"));
    let total = r#"<tableStyleElement type="totalRow" dxf=[<font><b/></font>]/>"#;
    let was = elements(&style(&said, "Rich"));
    let at = was.find(r#"<tableStyleElement type="totalRow""#).unwrap();
    let end = at + was[at..].find("]/>").unwrap() + 3;
    let expected = format!("{}{total}{}", &was[..at], &was[end..]);
    assert_eq!(elements(&style(&now, "Rich")), expected);
}

/// A book with no style of its own says Excel's defaults, and a style
/// made, set as the default and deleted is written and gone.
#[test]
fn table_styles_made_in_zcel_are_written_and_deleted_ones_are_gone() {
    use zcel_core::{Color, StylePatch, TableElement, TableFormat, TableStyleDef};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("styles.xlsx");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    zcel_io::save(&book, sheet, &path).unwrap();
    assert_eq!(
        table_styles_said(&path),
        r#"<tableStyles count="0" defaultTableStyle="TableStyleMedium2" defaultPivotStyle="PivotStyleLight16"/>"#
    );
    let mut style = TableStyleDef {
        name: "Q&A <1>".to_owned(),
        for_pivots: false,
        ..TableStyleDef::default()
    };
    let format = TableFormat {
        patch: StylePatch {
            bold: Some(true),
            fill: Some(Some(Color::themed(4, 0., 0x4472C4))),
            ..StylePatch::default()
        },
        ..TableFormat::default()
    };
    style.set_element(TableElement::HeaderRow, Some(format));
    book.add_table_style(style).unwrap();
    book.set_default_table_style("Q&A <1>", false);
    zcel_io::save(&book, sheet, &path).unwrap();
    assert_eq!(
        table_styles_said(&path),
        concat!(
            r#"<tableStyles count="1" defaultTableStyle="Q&amp;A &lt;1&gt;" defaultPivotStyle="PivotStyleLight16">"#,
            r#"<tableStyle name="Q&amp;A &lt;1&gt;" pivot="0" count="1">"#,
            r#"<tableStyleElement type="headerRow" dxf=[<font><b/></font><fill><patternFill><bgColor theme="4"/></patternFill></fill>]/>"#,
            r#"</tableStyle></tableStyles>"#
        )
    );
    let mut back = zcel_io::load(&path).unwrap().book;
    // As it was made, and with the file's text of its format beside it.
    let mut read = back.table_looks().custom.clone();
    assert_eq!(read[0].kept.formats.len(), 1);
    read[0].kept = zcel_core::TableStyleKept::default();
    assert_eq!(read, book.table_looks().custom);
    assert_eq!(back.default_table_style(), "Q&A <1>");
    back.delete_table_style("q&a <1>").unwrap();
    zcel_io::save(&back, back.first_sheet(), &path).unwrap();
    let styles = part_text(&path, "xl/styles.xml");
    assert!(
        styles.contains(r#"<dxfs count="0"/><tableStyles count="0" defaultTableStyle="TableStyleMedium2" defaultPivotStyle="PivotStyleLight16"/>"#),
        "{styles}"
    );
}

/// What names the theme is told from what only equals it
/// (`theme-refs.xlsx`, from `make-theme-refs.ps1`): a fill, a line and a
/// rule in an accent and in the accent's colour by value, text in text 1,
/// in text 1 darkened (black still) and in black, cells in the theme's
/// fonts and in fonts of those names. A save keeps each as the file said
/// it, and given the Facet theme by zcel the book is Excel's given it
/// (`theme-refs-facet.xlsx`): only what named the theme has moved.
#[test]
fn what_names_the_theme_is_told_from_what_equals_it() {
    use zcel_core::theme::THEMES;
    use zcel_core::{Color, FontFamily, ThemeFont};
    let dir = tempfile::tempdir().unwrap();
    let source = fixtures().join("theme-refs.xlsx");
    let excel = zcel_io::load(&fixtures().join("theme-refs-facet.xlsx"))
        .unwrap()
        .book;
    let facet = THEMES.iter().find(|t| t.label == "Facet").unwrap();
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let style = |book: &Book, cell: &str| book.style_at(sheet, cell.parse().unwrap());
    let accent = 0x156082;
    assert_eq!(style(&book, "A1").fill, Some(Color::themed(4, 0., accent)));
    assert_eq!(style(&book, "A2").fill, Some(Color::rgb(accent)));
    assert_eq!(
        style(&book, "A3").fill,
        Some(Color::themed(0, 0., 0xFFFFFF))
    );
    assert_eq!(style(&book, "A4").fill, Some(Color::rgb(0xFFFFFF)));
    // Text 1 is the default text's colour, so the cell has none of its own.
    assert_eq!(style(&book, "A5").font_color, None);
    let darker = style(&book, "A6").font_color.unwrap();
    assert_eq!((darker.to_rgb(), darker.theme().unwrap().0), (0, 1));
    assert_eq!(style(&book, "A7").font_color, Some(Color::rgb(0)));
    assert_eq!(book.default_font().family.theme(), Some(ThemeFont::Minor));
    assert_eq!(style(&book, "B1").font_family, None);
    let by_name = Some(FontFamily::named("Aptos Narrow"));
    assert_eq!(style(&book, "B2").font_family, by_name);
    let heading = Some(FontFamily::themed(ThemeFont::Major, "Aptos Display"));
    assert_eq!(style(&book, "B3").font_family, heading);
    let by_name = Some(FontFamily::named("Aptos Display"));
    assert_eq!(style(&book, "B4").font_family, by_name);
    assert_eq!(book.tab_color(sheet), Some(Color::rgb(accent)));

    // Saved into a copy of the file it came from, and as a new file.
    let into = dir.path().join("into.xlsx");
    std::fs::copy(&source, &into).unwrap();
    zcel_io::save(&book, sheet, &into).unwrap();
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save_as(&book, sheet, &fresh, None).unwrap();
    for saved in [&into, &fresh] {
        let mut back = zcel_io::load(saved).unwrap().book;
        assert_eq!(looks_apart(&back, &book, true), [], "{saved:?}");
        assert_ne!(looks_apart(&back, &excel, true), []);
        back.apply_theme(facet.into());
        assert_eq!(looks_apart(&back, &excel, true), [], "{saved:?}");
        let b2 = style(&back, "B2").font_family.unwrap();
        assert_eq!((b2.name(), b2.theme()), ("Aptos Narrow", None));
    }
    // The file says each as Excel's did.
    let styles = part_text(&fresh, "xl/styles.xml");
    for said in [
        r#"<fgColor theme="4"/>"#,
        r#"<fgColor rgb="FF156082"/>"#,
        r#"<fgColor theme="0"/>"#,
        r#"<fgColor rgb="FFFFFFFF"/>"#,
        r#"<color rgb="FF000000"/>"#,
        r#"<name val="Aptos Display"/><family val="2"/><scheme val="major"/>"#,
        r#"<name val="Aptos Display"/><family val="2"/></font>"#,
        r#"<name val="Aptos Narrow"/><family val="2"/></font>"#,
    ] {
        assert!(styles.contains(said), "{said} in {styles}");
    }
    let sheet_xml = part_text(&fresh, "xl/worksheets/sheet1.xml");
    assert!(sheet_xml.contains(r#"<tabColor rgb="FF156082"/>"#));
}

/// A workbook in theme colours, tints, fonts, cell styles, a table and a
/// rule (`theme-src.xlsx`, from `make-themes.ps1`), given the Facet theme
/// by zcel, looks as it does given it by Excel (`theme-facet.xlsx`), and
/// so with the Blue colours and the Arial fonts (`theme-parts.xlsx`);
/// saved, the theme part says the colours and the fonts as Excel's does.
#[test]
fn a_theme_applied_gives_the_colours_fonts_and_theme_part_excel_gives() {
    use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
    let dir = tempfile::tempdir().unwrap();
    let source = fixtures().join("theme-src.xlsx");
    let facet = THEMES.iter().position(|t| t.label == "Facet").unwrap();
    let facet = zcel_io::themes::preset(facet).unwrap();
    let blue = COLOR_SETS.iter().find(|s| s.label == "Blue").unwrap();
    let arial = FONT_SETS.iter().position(|s| s.label == "Arial").unwrap();
    let arial = zcel_io::themes::font_set(arial).unwrap();
    type Change = Box<dyn Fn(&mut Book)>;
    let cases: [(&str, Change); 2] = [
        (
            "theme-facet.xlsx",
            Box::new(move |book| {
                book.apply_theme(facet.clone());
            }),
        ),
        (
            "theme-parts.xlsx",
            Box::new(move |book| {
                book.apply_theme_colors(blue.into());
                book.apply_theme_fonts(arial.clone());
            }),
        ),
    ];
    for (name, change) in cases {
        let excel_path = fixtures().join(name);
        let excel = zcel_io::load(&excel_path).unwrap().book;
        let mut book = zcel_io::load(&source).unwrap().book;
        assert_ne!(looks_apart(&book, &excel, true), [], "{name}");
        change(&mut book);
        assert_eq!(looks_apart(&book, &excel, true), [], "{name}");
        assert_eq!(theme_said(&book), theme_said(&excel), "{name}");

        // Saved into a copy of the file it came from, and as a new file.
        let into = dir.path().join(format!("into-{name}"));
        std::fs::copy(&source, &into).unwrap();
        zcel_io::save(&book, book.first_sheet(), &into).unwrap();
        let fresh = dir.path().join(format!("fresh-{name}"));
        zcel_io::save_as(&book, book.first_sheet(), &fresh, None).unwrap();
        for saved in [&into, &fresh] {
            assert_eq!(schemes_of(saved), schemes_of(&excel_path), "{name}");
            let back = zcel_io::load(saved).unwrap().book;
            assert_eq!(theme_said(&back), theme_said(&excel), "{name}");
            // Each colour by the theme colour it names, black and black
            // darkened apart, and each font by the theme font.
            assert_eq!(looks_apart(&back, &excel, true), [], "{name}");
        }
        // The cells name the theme's colours still, not their values.
        let styles = part_text(&into, "xl/styles.xml");
        assert!(styles.contains(r#"<fgColor theme="5"/>"#), "{name}");
    }
}

/// A cell of a PivotTable picked while a formula is typed writes what
/// Excel writes, and the formula finds the value Excel shows.
/// Subtotals by functions of their own are left as references: Excel
/// writes a form for them that it answers with `#REF!`.
#[test]
fn pivot_cells_picked_in_a_formula_match_excel() {
    let text = std::fs::read_to_string(fixtures().join("pivot-click.txt")).unwrap();
    let mut failed = Vec::new();
    let mut cases = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let [name, cell, excel, shown] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut book = zcel_io::load(&fixtures().join(format!("{name}.xlsx")))
            .unwrap()
            .book;
        let sheet = book.sheet_by_name("Pivot").unwrap();
        for refreshed in [false, true] {
            if refreshed {
                book.refresh_pivot(0).unwrap();
            }
            cases += 1;
            let ours = book.pivot_formula_at(sheet, at(cell), sheet);
            let ours = ours.map_or_else(|| format!("={cell}"), |f| format!("={f}"));
            let excel = match shown {
                "#REF!" => format!("={cell}"),
                _ => excel.to_owned(),
            };
            if ours != excel {
                failed.push(format!("{name} {cell} {refreshed}: {ours}, Excel {excel}"));
                continue;
            }
            book.set_input(sheet, at("L20"), &ours).unwrap();
            let value = book.display(sheet, at("L20")).unwrap_or_default();
            if shown != "#REF!" && value != shown {
                failed.push(format!("{name} {ours}: {value}, Excel {shown}"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(cases > 100, "{cases}");
}

/// Every built-in PivotTable style, with its options on and off, fills,
/// colours and rules the cells of a table as Excel shows them.
#[test]
fn pivot_styles_look_as_in_excel() {
    let text = std::fs::read_to_string(fixtures().join("pivot-styles.txt")).unwrap();
    let mut book = zcel_io::load(&corpus("pivot.xlsx")).unwrap().book;
    let pivot = book.sheet_by_name("Pivot").unwrap();
    let mut failed = Vec::new();
    let mut cases = 0;
    let bgr = |c: zcel_core::Color| {
        let (r, g, b) = (
            c.to_rgb() >> 16 & 255,
            c.to_rgb() >> 8 & 255,
            c.to_rgb() & 255,
        );
        format!("{b:02X}{g:02X}{r:02X}")
    };
    // A tint is a unit off Excel's in some channels: it is worked out in
    // steps of 1/240 there.
    let near = |ours: &str, excel: &str| {
        let parts = |c: &str| {
            u32::from_str_radix(c, 16)
                .ok()
                .map(|n| [n >> 16, n >> 8 & 255, n & 255])
        };
        match (parts(ours), parts(excel)) {
            (Some(a), Some(b)) => a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
            (a, b) => a == b,
        }
    };
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let (head, cells) = line.split_once('\t').unwrap();
        let (name, options) = head.split_once(' ').unwrap();
        let on: Vec<bool> = options.chars().map(|c| c == '1').collect();
        book.set_pivot_style(
            0,
            zcel_core::PivotStyleInfo {
                name: Some(name.to_owned()),
                row_headers: on[0],
                col_headers: on[1],
                row_stripes: on[2],
                col_stripes: on[3],
                last_column: true,
            },
        );
        let look = |row: u32, col: u32| book.pivot_look(pivot, CellRef::new(row, col));
        for (i, cell) in cells.split(';').enumerate() {
            let (row, col) = (2 + i as u32 / 4, i as u32 % 4);
            let excel: Vec<&str> = cell.split(',').collect();
            let at = look(row, col).unwrap();
            let fill = at.fill.flatten().map_or_else(|| "-".to_owned(), bgr);
            let font = at
                .font_color
                .flatten()
                .map_or_else(|| "000000".to_owned(), bgr);
            let bold = if at.bold == Some(true) { "B" } else { "n" };
            // An edge is the cell's or its neighbour's, as Excel tells it.
            let up = row.checked_sub(1).and_then(|r| look(r, col));
            let left = col.checked_sub(1).and_then(|c| look(row, c));
            let (down, right) = (look(row + 1, col), look(row, col + 1));
            let edges = [
                at.top.flatten().or(up.and_then(|l| l.bottom.flatten())),
                at.bottom.flatten().or(down.and_then(|l| l.top.flatten())),
                at.left.flatten().or(left.and_then(|l| l.right.flatten())),
                at.right.flatten().or(right.and_then(|l| l.left.flatten())),
            ];
            let same_edges = edges
                .iter()
                .zip(&excel[3..])
                .all(|(ours, theirs)| ours.is_some() == (*theirs != "-"));
            cases += 1;
            if !near(&fill, excel[0]) || !near(&font, excel[1]) || bold != excel[2] || !same_edges {
                failed.push(format!(
                    "{head} {}: {fill} {font} {bold} {:?} Excel {cell}",
                    CellRef::new(row, col),
                    edges.map(|e| e.is_some())
                ));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {cases}\n{}",
        failed.len(),
        failed.join("\n")
    );
}
