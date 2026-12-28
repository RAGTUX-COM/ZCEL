//! Pivot tables through a load, a refresh and a save, against the
//! workbook Excel made (`corpus/pivot.xlsx`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Aggregate, Book, CellRef, DataField, PivotField, PivotLayout, PivotLine, PivotSource,
    PivotTable,
};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
    Some(text)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// What every cell of a pivot table's range shows.
fn shown(book: &Book, index: usize) -> Vec<String> {
    let pivot = &book.pivot_tables()[index];
    let mut out = Vec::new();
    for row in pivot.range.start.row..=pivot.range.end.row {
        for col in pivot.range.start.col..=pivot.range.end.col {
            out.push(
                book.display(pivot.sheet, CellRef::new(row, col))
                    .unwrap_or_default(),
            );
        }
    }
    out
}

#[test]
fn excels_pivot_table_is_read_and_a_refresh_gives_what_excel_gave() {
    let loaded = zcel_io::load(&corpus("pivot.xlsx")).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report.summary());
    let mut book = loaded.book;
    let [pivot] = book.pivot_tables() else {
        panic!("one pivot table");
    };
    assert_eq!(pivot.name, "Sales");
    assert_eq!(pivot.range.to_string(), "A3:D17");
    assert_eq!(book.sheet_name(pivot.sheet), "Pivot");
    assert_eq!(pivot.source.sheet.as_deref(), Some("Data"));
    assert_eq!(
        (pivot.rows.clone(), pivot.cols.clone()),
        (vec![0, 1], vec![2])
    );
    assert_eq!(pivot.data[0].name, "Sum of Amount");
    assert_eq!(pivot.style.name.as_deref(), Some("PivotStyleLight16"));
    assert!(pivot.compact && pivot.unsupported.is_none());
    assert_eq!(pivot.layout(), Some(zcel_core::PivotLayout::Compact));

    // The cells Excel filled in are the cells a refresh works out.
    let excel = shown(&book, 0);
    assert!(excel.contains(&"Grand Total".to_owned()));
    assert!(excel.contains(&"975".to_owned()));
    book.refresh_pivot(0).unwrap();
    assert_eq!(book.pivot_tables()[0].range.to_string(), "A3:D17");
    assert_eq!(shown(&book, 0), excel);
}

#[test]
fn an_untouched_table_keeps_its_parts_and_a_refreshed_one_is_marked() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    for name in [
        "xl/pivotTables/pivotTable1.xml",
        "xl/pivotCache/pivotCacheDefinition1.xml",
        "xl/pivotCache/pivotCacheRecords1.xml",
    ] {
        assert_eq!(part(&out, name), part(&source, name), "{name}");
    }

    // More data, the source grown to take it in, a refresh.
    let data = book.sheet_by_name("Data").unwrap();
    for (col, text) in ["West", "Apples", "Q3", "500", "40"].iter().enumerate() {
        book.set_input(data, CellRef::new(13, col as u32), text)
            .unwrap();
    }
    book.arrange_pivot(0, |p| {
        p.source.range = Some(zcel_core::CellRange::new(at("A1"), at("E14")));
        p.rearranged = false;
    });
    book.refresh_pivot(0).unwrap();
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert!(
        table.contains(r#"<location ref="A3:E19" "#),
        "the table grew"
    );
    assert!(table.contains("<rowItems"), "the rest is as Excel had it");
    let cache = part(&out, "xl/pivotCache/pivotCacheDefinition1.xml").unwrap();
    assert!(cache.contains(r#"<worksheetSource ref="A1:E14" sheet="Data"/>"#));
    assert!(cache.contains(r#"refreshOnLoad="1""#));

    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(again.pivot_tables()[0].range.to_string(), "A3:E19");
    assert_eq!(shown(&again, 0), shown(&book, 0));
    assert_eq!(
        again
            .display(again.pivot_tables()[0].sheet, at("E19"))
            .as_deref(),
        Some("1475")
    );
}

#[test]
fn a_rearranged_a_new_and_a_removed_table_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let data = book.sheet_by_name("Data").unwrap();
    // Products down the side, regions across, the average of units.
    book.arrange_pivot(0, |p| {
        p.rows = vec![1];
        p.cols = vec![0];
        p.data = vec![DataField {
            field: 4,
            name: "Average of Units".to_owned(),
            function: Aggregate::Average,
            num_fmt: None,
            ..Default::default()
        }];
    });
    book.refresh_pivot(0).unwrap();
    // A second table, made here, on the data's own sheet.
    let mut made = PivotTable::new(book.fresh_pivot_name(), data, at("H2"));
    made.source = PivotSource {
        book: None,
        sheet: Some("Data".to_owned()),
        range: Some(zcel_core::CellRange::new(at("A1"), at("E13"))),
        name: None,
    };
    made.fields = ["Region", "Product", "Quarter", "Amount", "Units"]
        .map(|name| PivotField {
            name: name.to_owned(),
            subtotal: true,
            ..PivotField::default()
        })
        .to_vec();
    made.rows = vec![2];
    made.data = vec![DataField {
        field: 3,
        name: "Sum of Amount".to_owned(),
        function: Aggregate::Sum,
        num_fmt: None,
        ..Default::default()
    }];
    let index = book.add_pivot_table(made);
    book.refresh_pivot(index).unwrap();
    assert_eq!(book.display(data, at("I5")).as_deref(), Some("975"));

    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert!(table.contains(r#"<dataField name="Average of Units" fld="4" subtotal="average""#));
    assert!(
        table.contains(r#"cacheId="13""#),
        "its cache is the one it had"
    );
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert_eq!(workbook.matches("<pivotCache ").count(), 2);
    assert!(part(&out, "xl/pivotTables/pivotTable2.xml").is_some());
    assert!(part(&out, "xl/pivotCache/pivotCacheDefinition2.xml").is_some());
    let types = part(&out, "[Content_Types].xml").unwrap();
    assert_eq!(types.matches("pivotTable+xml").count(), 2);

    let mut again = zcel_io::load(&out).unwrap().book;
    assert_eq!(again.pivot_tables().len(), 2);
    let read = again
        .pivot_tables()
        .iter()
        .find(|p| p.name == "PivotTable1")
        .unwrap();
    assert_eq!(read.range.to_string(), "H2:I5");
    assert_eq!(read.rows, [2]);
    let sales = |book: &Book| {
        let index = book
            .pivot_tables()
            .iter()
            .position(|p| p.name == "Sales")
            .unwrap();
        shown(book, index)
    };
    assert_eq!(sales(&again), sales(&book));

    // Taking the first away removes its parts and its cache; the other
    // stays, and saving in place writes nothing twice.
    let first = again
        .pivot_tables()
        .iter()
        .position(|p| p.name == "Sales")
        .unwrap();
    again.remove_pivot_table(first);
    zcel_io::save(&again, sheet, &out).unwrap();
    assert!(part(&out, "xl/pivotTables/pivotTable1.xml").is_none());
    assert!(part(&out, "xl/pivotCache/pivotCacheDefinition1.xml").is_none());
    assert!(part(&out, "xl/pivotCache/pivotCacheRecords1.xml").is_none());
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert_eq!(workbook.matches("<pivotCache ").count(), 1);
    let last = zcel_io::load(&out).unwrap().book;
    assert_eq!(last.pivot_tables().len(), 1);
    assert_eq!(last.pivot_tables()[0].name, "PivotTable1");

    // And in a book that was never a file.
    let mut fresh = Book::new();
    let s = fresh.first_sheet();
    for (cell, text) in [
        ("A1", "Kind"),
        ("B1", "N"),
        ("A2", "x"),
        ("B2", "1"),
        ("A3", "y"),
        ("B3", "2"),
    ] {
        fresh.set_input(s, at(cell), text).unwrap();
    }
    let mut made = PivotTable::new("P", s, at("D1"));
    made.source.range = Some(zcel_core::CellRange::new(at("A1"), at("B3")));
    made.source.sheet = Some("Sheet1".to_owned());
    made.fields = ["Kind", "N"]
        .map(|name| PivotField {
            name: name.to_owned(),
            subtotal: true,
            ..PivotField::default()
        })
        .to_vec();
    made.rows = vec![0];
    made.data = vec![DataField {
        field: 1,
        name: "Sum of N".to_owned(),
        function: Aggregate::Sum,
        num_fmt: None,
        ..Default::default()
    }];
    let index = fresh.add_pivot_table(made);
    fresh.refresh_pivot(index).unwrap();
    let path = dir.path().join("fresh.xlsx");
    zcel_io::save(&fresh, s, &path).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    assert_eq!(read.pivot_tables().len(), 1);
    assert_eq!(read.display(s, at("E4")).as_deref(), Some("3"));
}

#[test]
fn a_new_layout_is_saved_in_the_tables_own_definition() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    book.arrange_pivot(0, |p| {
        p.set_layout(PivotLayout::Tabular);
        p.set_repeat_labels(true);
    });
    book.refresh_pivot(0).unwrap();
    assert!(!book.pivot_tables()[0].rearranged);
    assert_eq!(book.pivot_tables()[0].range.to_string(), "A3:E17");
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    for wanted in [
        r#"<location ref="A3:E17" firstHeaderRow="1" firstDataRow="2" firstDataCol="2"/>"#,
        r#"<pivotField axis="axisRow" showAll="0" compact="0" outline="0">"#,
        r#"compact="0""#,
        r#"compactData="0""#,
        "fillDownLabels=\"1\"",
        // What the layout does not touch, Excel's own extension and
        // revision id among it, stays.
        "xpdl:pivotTableDefinition16",
        r#"xr:uid="{00000000-0007-0000-0100-000000000000}""#,
        r#"<pivotField dataField="1" showAll="0" compact="0" outline="0">"#,
    ] {
        assert!(table.contains(wanted), "{wanted} in {table}");
    }
    assert!(!table.contains(r#" outline="1""#));
    let again = zcel_io::load(&out).unwrap().book;
    let pivot = &again.pivot_tables()[0];
    assert_eq!(pivot.layout(), Some(PivotLayout::Tabular));
    assert!(pivot.repeats_labels());
    assert_eq!(shown(&again, 0), shown(&book, 0));
    assert_eq!(
        shown(&again, 0)[15..25],
        [
            "North", "Pears", "80", "90", "170", "North", "Figs", "", "30", "30"
        ]
    );
}

#[test]
fn a_new_layouts_lines_are_saved_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let compact = book.pivot_tables()[0].lines.clone();
    book.arrange_pivot(0, |p| {
        p.set_layout(PivotLayout::Tabular);
        p.set_subtotals(zcel_core::PivotSubtotals::Bottom);
        p.set_blank_rows(true);
    });
    book.refresh_pivot(0).unwrap();
    let pivot = book.pivot_tables()[0].clone();
    assert!(!pivot.rearranged);
    assert_ne!(pivot.lines, compact);
    assert!(
        pivot
            .lines
            .iter()
            .any(|l| matches!(l, PivotLine::Subtotal { .. }))
    );
    assert!(
        pivot
            .lines
            .iter()
            .any(|l| matches!(l, PivotLine::Blank { .. }))
    );

    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    // The location and the items Excel reads it by agree.
    let height = pivot.range.end.row - pivot.range.start.row + 1;
    let count = height - pivot.header_rows;
    assert!(
        table.contains(&format!(r#"<rowItems count="{count}">"#)),
        "{count} lines in {table}"
    );
    assert_eq!(
        table.matches("<i ").count() + table.matches("<i>").count(),
        count as usize + pivot.columns.len()
    );
    // Excel's own first lines: the first region with its first product,
    // then its second.
    assert!(table.contains(r#"<rowItems count="16"><i><x/><x/></i><i r="1"><x v="1"/></i>"#));
    assert!(table.contains(r#"<i t="default"><x/></i><i t="blank"><x/></i>"#));

    let again = zcel_io::load(&out).unwrap().book;
    let read = &again.pivot_tables()[0];
    assert_eq!(read.lines, pivot.lines);
    assert_eq!(read.columns, pivot.columns);
    assert_eq!(read.range, pivot.range);
    assert_eq!(
        (read.header_rows, read.label_cols),
        (pivot.header_rows, pivot.label_cols)
    );
    assert_eq!(read.lines.len() as u32, count);
}

/// For checking by hand against a file Excel has just refreshed and
/// saved: `ZCEL_PIVOT_FILE=book.xlsx cargo test -p zcel_io --test pivots
/// -- --ignored`. Every pivot table zcel can refresh must come out as the
/// file has it.
#[test]
#[ignore = "needs a file from Excel, named by ZCEL_PIVOT_FILE"]
fn a_refresh_matches_the_file_excel_saved() {
    let path = std::env::var("ZCEL_PIVOT_FILE").expect("ZCEL_PIVOT_FILE");
    let mut book = zcel_io::load(Path::new(&path)).unwrap().book;
    assert!(!book.pivot_tables().is_empty());
    for index in 0..book.pivot_tables().len() {
        let excel = shown(&book, index);
        let range = book.pivot_tables()[index].range;
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].range, range);
        assert_eq!(shown(&book, index), excel, "table {index}");
    }
}

/// A table of eight lines of sales at H3 of a new book, laid out with
/// `change`, saved and read again: its definition as written, and the
/// table as read and refreshed.
fn bare(change: impl FnOnce(&mut PivotTable)) -> (String, Book) {
    let mut book = Book::new();
    let s = book.first_sheet();
    let rows = [
        ["Region", "Product", "Qty", "Amount"],
        ["North", "Apples", "3", "10"],
        ["North", "Pears", "7", "20"],
        ["South", "Apples", "1", "5"],
        ["South", "Figs", "4", "8"],
        ["East", "Pears", "2", "12"],
        ["East", "Apples", "5", "30"],
        ["North", "Figs", "6", "7"],
    ];
    for (r, line) in rows.iter().enumerate() {
        for (c, text) in line.iter().enumerate() {
            book.set_input(s, CellRef::new(r as u32, c as u32), text)
                .unwrap();
        }
    }
    let mut made = PivotTable::new("PT1", s, at("H3"));
    made.source.range = Some(zcel_core::CellRange::new(at("A1"), at("D8")));
    made.source.sheet = Some("Sheet1".to_owned());
    made.fields = rows[0]
        .map(|name| PivotField {
            name: name.to_owned(),
            subtotal: true,
            ..PivotField::default()
        })
        .to_vec();
    change(&mut made);
    let index = book.add_pivot_table(made);
    book.refresh_pivot(index).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bare.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let table = part(&path, "xl/pivotTables/pivotTable1.xml").unwrap();
    let mut read = zcel_io::load(&path).unwrap().book;
    let before = shown(&read, 0);
    let (made, back) = (&book.pivot_tables()[0], &read.pivot_tables()[0]);
    assert_eq!(back.range, made.range);
    assert_eq!(
        (&back.rows, &back.cols, &back.filters, &back.data),
        (&made.rows, &made.cols, &made.filters, &made.data)
    );
    assert_eq!(
        (back.header_rows, back.label_cols, back.data_on_rows),
        (made.header_rows, made.label_cols, made.data_on_rows)
    );
    assert_eq!(back.unsupported, None);
    read.refresh_pivot(0).unwrap();
    assert_eq!(shown(&read, 0), before, "a refresh changes nothing");
    (table, read)
}

/// The `location` of a written definition, and whether it has row items,
/// column items and value fields.
fn written(table: &str) -> (String, bool, bool, bool) {
    let from = table.find("<location ").unwrap();
    let to = from + table[from..].find("/>").unwrap();
    (
        table[from + 10..to].to_owned(),
        table.contains("<rowItems"),
        table.contains("<colItems"),
        table.contains("<dataFields"),
    )
}

fn sum(field: usize, name: &str) -> DataField {
    DataField {
        field,
        name: name.to_owned(),
        function: Aggregate::Sum,
        ..Default::default()
    }
}

// What Excel 16.0.20625 wrote for each of these layouts of the same data.
#[test]
fn tables_without_rows_values_or_any_field_are_written_as_excel_writes_them() {
    let (table, read) = bare(|_| {});
    assert_eq!(
        written(&table),
        (
            r#"ref="H3:J20" firstHeaderRow="1" firstDataRow="1" firstDataCol="0""#.to_owned(),
            false,
            false,
            false
        )
    );
    assert!(read.pivot_tables()[0].rows.is_empty());

    let (table, _) = bare(|p| p.filters = vec![(0, None)]);
    assert_eq!(
        written(&table),
        (
            r#"ref="H3" firstHeaderRow="0" firstDataRow="0" firstDataCol="0" rowPageCount="1" colPageCount="1""#
                .to_owned(),
            false,
            false,
            false
        )
    );

    let (table, read) = bare(|p| p.data = vec![sum(2, "Sum of Qty")]);
    assert_eq!(
        written(&table),
        (
            r#"ref="H3:H4" firstHeaderRow="1" firstDataRow="1" firstDataCol="0""#.to_owned(),
            true,
            true,
            true
        )
    );
    assert!(table.contains(r#"<rowItems count="1"><i/></rowItems>"#));
    assert!(table.contains(r#"<colItems count="1"><i/></colItems>"#));
    assert_eq!(shown(&read, 0), ["Sum of Qty", "28"]);

    let (table, read) = bare(|p| {
        p.data = vec![sum(2, "Sum of Qty"), sum(3, "Sum of Amount")];
        p.data_on_rows = true;
    });
    assert_eq!(
        written(&table).0,
        r#"ref="H3:I5" firstHeaderRow="1" firstDataRow="1" firstDataCol="1""#
    );
    assert!(table.contains(r#"<rowFields count="1"><field x="-2"/></rowFields>"#));
    assert!(table.contains(r#"<rowItems count="2"><i><x/></i><i i="1"><x v="1"/></i></rowItems>"#));
    assert_eq!(
        shown(&read, 0),
        ["Values", "", "Sum of Qty", "28", "Sum of Amount", "92"]
    );

    let (table, _) = bare(|p| p.cols = vec![0]);
    assert_eq!(
        written(&table),
        (
            r#"ref="H3:K4" firstHeaderRow="1" firstDataRow="2" firstDataCol="0""#.to_owned(),
            true,
            true,
            false
        )
    );
    assert!(table.contains(r#"<rowItems count="1"><i/></rowItems>"#));

    let (table, read) = bare(|p| {
        p.cols = vec![0];
        p.data = vec![sum(2, "Sum of Qty")];
    });
    assert_eq!(
        written(&table).0,
        r#"ref="H3:L5" firstHeaderRow="1" firstDataRow="2" firstDataCol="1""#
    );
    assert!(table.contains(r#"<rowItems count="1"><i/></rowItems>"#));
    assert_eq!(shown(&read, 0)[10..], ["Sum of Qty", "7", "16", "5", "28"]);

    let (table, _) = bare(|p| {
        p.cols = vec![0];
        p.data = vec![sum(2, "Sum of Qty"), sum(3, "Sum of Amount")];
    });
    assert_eq!(
        written(&table).0,
        r#"ref="H3:O6" firstHeaderRow="1" firstDataRow="3" firstDataCol="0""#
    );

    let (table, read) = bare(|p| p.rows = vec![0]);
    assert_eq!(
        written(&table),
        (
            r#"ref="H3:H7" firstHeaderRow="1" firstDataRow="1" firstDataCol="1""#.to_owned(),
            true,
            true,
            false
        )
    );
    assert!(table.contains(r#"<colItems count="1"><i/></colItems>"#));
    assert_eq!(
        shown(&read, 0),
        ["Row Labels", "East", "North", "South", "Grand Total"]
    );

    let (table, _) = bare(|p| {
        p.rows = vec![0];
        p.cols = vec![1];
    });
    assert_eq!(
        written(&table).0,
        r#"ref="H3:L8" firstHeaderRow="1" firstDataRow="2" firstDataCol="1""#
    );
}

/// What the pivot dialogs change in a table a file has: its name, a
/// field's caption, a value field's name, function and number format,
/// and which items a report filter lets through.
#[test]
fn what_the_pivot_dialogs_set_is_saved_in_the_tables_definition() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    book.arrange_pivot(0, |p| {
        p.name = "Takings".to_owned();
        p.row_grand_totals = false;
        p.rows = vec![1];
        p.filters = vec![(0, Some("North".to_owned()))];
        p.fields[1].caption = Some("Fruit & nuts".to_owned());
        p.data[0].name = "Mean".to_owned();
        p.data[0].function = Aggregate::Average;
        p.data[0].num_fmt = Some(zcel_core::PivotNumFmt {
            id: 164,
            code: Some("0.000".to_owned()),
        });
    });
    book.refresh_pivot(0).unwrap();
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    let (ours, read) = (&book.pivot_tables()[0], &again.pivot_tables()[0]);
    assert_eq!(read.name, "Takings");
    assert!(!read.row_grand_totals && read.col_grand_totals);
    assert_eq!(read.filters, ours.filters);
    assert_eq!(read.filter_cells(), ours.filter_cells());
    assert_eq!(read.fields[1].shown_name(), "Fruit & nuts");
    assert_eq!(read.fields[1].name, "Product");
    let value = &read.data[0];
    assert_eq!(
        (value.name.as_str(), value.function),
        ("Mean", Aggregate::Average)
    );
    let code = value.num_fmt.as_ref().and_then(|f| f.code.as_deref());
    assert_eq!(code, Some("0.000"));
    assert_eq!(shown(&again, 0), shown(&book, 0));

    // Given back its own name, the caption goes; several items let
    // through are the rest hidden.
    let mut book = again;
    book.arrange_pivot(0, |p| {
        p.fields[1].caption = None;
        p.filters = vec![(0, None)];
        p.fields[0].hidden = vec!["North".to_owned()];
    });
    book.refresh_pivot(0).unwrap();
    zcel_io::save(&book, sheet, &out).unwrap();
    let last = zcel_io::load(&out).unwrap().book;
    let read = &last.pivot_tables()[0];
    assert_eq!(read.fields[1].shown_name(), "Product");
    assert!(read.filters_out(0));
    assert_eq!(shown(&last, 0), shown(&book, 0));
}
