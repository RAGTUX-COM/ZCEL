//! Tables the book owns: made, edited and removed in zcel, they are
//! written into their own parts and read back as they were, and a table
//! loaded from a file follows the edits made to it.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Axis, Book, CellRange, CellRef, ColumnFilter, FilterScope, LineEdit, SheetId, TotalsCell,
    TotalsFunction,
};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(a: &str, b: &str) -> CellRange {
    CellRange::new(at(a), at(b))
}

fn corpus(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus"
    ))
    .join(name)
}

fn entries(path: &Path) -> HashMap<String, String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = HashMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_ok() {
            out.insert(entry.name().unwrap().into_owned(), text);
        }
    }
    out
}

fn apply(book: &mut Book, s: SheetId, inputs: Vec<(CellRef, String)>) {
    let edits: Vec<_> = inputs.into_iter().map(|(at, i)| (s, at, i)).collect();
    book.apply(&edits);
}

/// Regions and sales in B2:D6, made a table with a totals row, a
/// calculated column and a filter on Region.
fn made_in_zcel() -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, v) in [
        ("B2", "Region"),
        ("C2", "Sales"),
        ("D2", "2026"),
        ("B3", "East"),
        ("C3", "10"),
        ("B4", "West"),
        ("C4", "20"),
        ("B5", "North"),
        ("C5", "30"),
    ] {
        book.set_input(s, at(cell), v).unwrap();
    }
    let (table, inputs) = book.plan_table(s, range("B2", "D5"), true).unwrap();
    book.add_table(table).unwrap();
    apply(&mut book, s, inputs);
    for row in 3..=5 {
        book.set_input(s, at(&format!("D{row}")), "=[@Sales]*2")
            .unwrap();
    }
    book.set_column_formulas(vec![(0, 2, Some("[@Sales]*2".to_owned()))]);
    let (table, inputs) = book.plan_totals_row("Table1", true).unwrap();
    book.replace_table("Table1", table).unwrap();
    apply(&mut book, s, inputs);
    let (cell, input) = book
        .totals_input("Table1", 1, Some(TotalsFunction::Average))
        .unwrap();
    book.set_input(s, cell, &input).unwrap();
    let scope = FilterScope::Table("Table1".into());
    book.set_column_filter_in(
        s,
        &scope,
        1,
        Some(ColumnFilter::values(
            vec!["East".into(), "North".into()],
            false,
        )),
    );
    (book, s)
}

/// Excel fills new rows from the formula the table's part gives, which is
/// the first data row's: rows put in above the table move it too.
#[test]
fn a_calculated_columns_formula_is_written_for_its_first_row() {
    let (mut book, s) = made_in_zcel();
    book.set_input(s, at("E2"), "Dbl").unwrap();
    let (mut table, inputs) = book.plan_growth(s, at("E2")).unwrap();
    table.columns[3].calculated_formula = Some("C3*2".to_owned());
    book.replace_table("Table1", table).unwrap();
    apply(&mut book, s, inputs);
    for row in 3..=5 {
        book.set_input(s, at(&format!("E{row}")), &format!("=C{row}*2"))
            .unwrap();
    }
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("relative.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let table = &entries(&path)["xl/tables/table1.xml"];
    let written = "<calculatedColumnFormula>C4*2</calculatedColumnFormula>";
    assert!(table.contains(written), "{table}");
}

/// The formula read back is the one the column's cells are read to hold,
/// or a change of one of them would not go down the column. One that works
/// on arrays says so, as Excel's own files do: without `array="1"` Excel
/// puts an `@` in the rows it adds.
#[test]
fn a_calculated_columns_formula_comes_back_as_its_cells_have_it() {
    for (formula, written) in [
        (
            "Table1[[#This Row],[Sales]]*2",
            "<calculatedColumnFormula>Table1[[#This Row],[Sales]]*2<",
        ),
        ("ROWS(Table1)", "<calculatedColumnFormula>ROWS(Table1[])<"),
        (
            "XLOOKUP(1,F3,G3)",
            "<calculatedColumnFormula>_xlfn.XLOOKUP(1,F3,G3)<",
        ),
        (
            "SUM(F3:F4*2)",
            "<calculatedColumnFormula array=\"1\">SUM(F3:F4*2)<",
        ),
        (
            "MAX(SEQUENCE(2))",
            "<calculatedColumnFormula array=\"1\">MAX(_xlfn.SEQUENCE(2))<",
        ),
        ("@F:F*2", "<calculatedColumnFormula>_xlfn.SINGLE(F:F)*2<"),
    ] {
        let (mut book, s) = made_in_zcel();
        book.set_input(s, at("D3"), "x").unwrap();
        book.set_input(s, at("D4"), "").unwrap();
        book.set_input(s, at("D5"), "").unwrap();
        book.set_input(s, at("D3"), &format!("={formula}")).unwrap();
        let (table, inputs) = book.plan_calculated_columns(s, range("D3", "D3")).unwrap();
        book.replace_table("Table1", table).unwrap();
        apply(&mut book, s, inputs);
        let dir = tempfile::tempdir().unwrap();
        for ext in ["xlsx", "xlsb"] {
            let path = dir.path().join(format!("column.{ext}"));
            zcel_io::save(&book, s, &path).unwrap();
            if ext == "xlsx" {
                let table = &entries(&path)["xl/tables/table1.xml"];
                assert!(table.contains(written), "{written}\n{table}");
            }
            let mut loaded = zcel_io::load(&path).unwrap().book;
            let known = loaded.tables()[0].columns[2].calculated_formula.clone();
            assert_eq!(known.as_deref(), Some(formula), "{ext}");
            loaded.set_input(s, at("D4"), "=[@Sales]*3").unwrap();
            let filled = loaded.plan_calculated_columns(s, range("D4", "D4"));
            assert_eq!(filled.map(|(_, i)| i.len()), Some(2), "{ext}: {formula}");
        }
    }
}

/// A book whose cells and names read a table and a column deleted since.
fn reading_what_is_gone() -> (Book, SheetId) {
    let (mut book, s) = made_in_zcel();
    book.define_name("Part", None, "=SUM(Table1[Sales])")
        .unwrap();
    let on = book.add_sheet(Some("Reads"), None).unwrap();
    for (cell, input) in [
        ("D1", "Gone"),
        ("E1", "Kept"),
        ("D2", "4"),
        ("E2", "5"),
        ("A1", "=SUM(Table1[Sales])"),
        ("A2", "=ROWS(Table1)"),
    ] {
        book.set_input(on, at(cell), input).unwrap();
    }
    let (table, _) = book.plan_table(on, range("D1", "E2"), true).unwrap();
    let name = table.name.clone();
    book.add_table(table).unwrap();
    let reads = format!("=SUM({name}[Gone])+SUM({name}[[Gone]:[Kept]])+SUM({name}[Kept])");
    book.set_input(on, at("A3"), &reads).unwrap();
    book.edit_lines(on, LineEdit::delete(Axis::Cols, 3, 1))
        .unwrap();
    book.edit_lines(s, LineEdit::delete(Axis::Rows, 0, 9))
        .unwrap();
    assert_eq!(book.tables().len(), 1);
    (book, s)
}

/// Excel writes a table named alone as `Sales[]`, in cells and names, and
/// shows it without the brackets.
#[test]
fn a_table_named_alone_is_written_as_excel_writes_it() {
    let (mut book, s) = made_in_zcel();
    book.define_name("Whole", None, "=table1").unwrap();
    book.set_input(s, at("G1"), "=ROWS(Table1)+SUM(Table1[Sales])")
        .unwrap();
    book.set_input(s, at("G2"), "=ROWS(Whole)").unwrap();
    let dir = tempfile::tempdir().unwrap();
    for ext in ["xlsx", "xlsb"] {
        let path = dir.path().join(format!("alone.{ext}"));
        zcel_io::save(&book, s, &path).unwrap();
        if ext == "xlsx" {
            let parts = entries(&path);
            let sheet = &parts["xl/worksheets/sheet1.xml"];
            assert!(
                sheet.contains("<f>ROWS(Table1[])+SUM(Table1[Sales])</f>"),
                "{sheet}"
            );
            assert!(parts["xl/workbook.xml"].contains(">Table1[]</definedName>"));
        }
        let loaded = zcel_io::load(&path).unwrap().book;
        assert_eq!(
            loaded.input(s, at("G1")).as_deref(),
            Some("=ROWS(Table1)+SUM(Table1[Sales])"),
            "{ext}"
        );
        assert_eq!(loaded.display(s, at("G2")).as_deref(), Some("3"), "{ext}");
        let name = loaded.names().iter().find(|n| n.name() == "Whole").unwrap();
        assert_eq!(name.formula(), "Table1", "{ext}");
    }
}

/// Writes a book with a table named alone, in cells, names and a
/// calculated column, and an exception in that column, for
/// `open-check.ps1`: into `zcel/` of the folder `ZCEL_ORACLE_DIR` names.
#[test]
#[ignore = "writes a file for Excel to check"]
fn write_tables_for_excel() {
    let (mut book, s) = made_in_zcel();
    book.define_name("Whole", None, "=Table1").unwrap();
    for (cell, input) in [
        ("G1", "=ROWS(Table1)+SUM(Table1[Sales])"),
        ("G2", "=ROWS(Whole)"),
        ("G3", "=VLOOKUP(\"West\",Table1,2,FALSE)"),
    ] {
        book.set_input(s, at(cell), input).unwrap();
    }
    for row in 3..=5 {
        let input = format!("=C{row}*ROWS(Table1)");
        book.set_input(s, at(&format!("D{row}")), &input).unwrap();
    }
    book.set_column_formulas(vec![(0, 2, Some("C3*ROWS(Table1)".to_owned()))]);
    book.set_input(s, at("D4"), "7").unwrap();
    let dir = std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
    let out = std::path::Path::new(&dir).join("zcel");
    std::fs::create_dir_all(&out).unwrap();
    book.set_input(s, at("E2"), "Arrays").unwrap();
    let (mut table, inputs) = book.plan_growth(s, at("E2")).unwrap();
    table.columns[3].calculated_formula = Some("SUM(I3:I4*2)".to_owned());
    book.replace_table("Table1", table).unwrap();
    apply(&mut book, s, inputs);
    for row in 3..=5 {
        let input = format!("=SUM(I{row}:I{}*2)", row + 1);
        book.set_input(s, at(&format!("E{row}")), &input).unwrap();
    }
    for name in ["tables-alone.xlsx", "tables-alone.xlsb"] {
        zcel_io::save(&book, s, &out.join(name)).unwrap();
    }
    let source = corpus("structured.xlsx");
    let mut copied = zcel_io::load(&source).unwrap().book;
    let sheet = copied.tables()[0].sheet;
    let on = copied.duplicate_sheet(sheet).unwrap();
    for name in ["tables-copied.xlsx", "tables-copied.xlsb"] {
        zcel_io::save_as(&copied, on, &out.join(name), Some(&source)).unwrap();
    }
    let (book, s) = reading_what_is_gone();
    for name in ["tables-gone.xlsx", "tables-gone.xlsb"] {
        zcel_io::save(&book, s, &out.join(name)).unwrap();
    }
}

/// A copied sheet's table is a table of the file too, with a name of its
/// own that its formulas use.
#[test]
fn a_copied_sheets_tables_are_written_beside_the_originals() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("structured.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let first = book.tables()[0].clone();
    let on = book.duplicate_sheet(first.sheet).unwrap();
    let copy = book.tables_on(on).next().unwrap().clone();
    assert_eq!(copy.columns.len(), first.columns.len());
    let in_full = |f: &str| zcel_core::formula::structured_to_file(f, Some(&copy.name));
    for ext in ["xlsx", "xlsb"] {
        let path = dir.path().join(format!("copied.{ext}"));
        zcel_io::save_as(&book, on, &path, Some(&source)).unwrap();
        let loaded = zcel_io::load(&path).unwrap().book;
        assert_eq!(loaded.tables().len(), book.tables().len(), "{ext}");
        let now = loaded.table_named(&copy.name).expect("the copy's table");
        assert_eq!(now.range, copy.range, "{ext}");
        for (now, was) in now.columns.iter().zip(&copy.columns) {
            assert_eq!(now.name, was.name, "{ext}");
            let formula = now.calculated_formula.as_deref();
            let was = was.calculated_formula.as_deref().map(in_full);
            assert_eq!(formula.map(in_full), was, "{ext}");
            assert!(
                !formula
                    .unwrap_or_default()
                    .contains(&format!("{}[", first.name))
            );
        }
        for (at, _) in book.inputs_in(on, copy.range) {
            let text = |book: &Book, sheet| book.input(sheet, at).as_deref().map(in_full);
            assert_eq!(text(&loaded, now.sheet), text(&book, on), "{ext} {at}");
        }
    }
}

/// A value over one cell leaves the column its formula in the file, and
/// the row added after opening it gets it.
#[test]
fn a_column_with_an_exception_keeps_its_formula_in_the_file() {
    let (mut book, s) = made_in_zcel();
    book.set_input(s, at("D4"), "7").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("odd.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let table = &entries(&path)["xl/tables/table1.xml"];
    let written = "<calculatedColumnFormula>Table1[[#This Row],[Sales]]*2";
    assert!(table.contains(written), "{table}");
    let loaded = zcel_io::load(&path).unwrap().book;
    let t = loaded.table_named("Table1").unwrap();
    assert!(loaded.calculated_input(t, 2, 6).is_some());
}

#[test]
fn a_table_made_in_zcel_is_written_and_read_back() {
    let (book, s) = made_in_zcel();
    // SUBTOTAL leaves out the row the filter hides.
    assert_eq!(book.display(s, at("D6")).as_deref(), Some("80"));
    assert!(book.is_row_hidden(s, 3), "West is filtered out");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.xlsx");
    zcel_io::save(&book, s, &path).unwrap();

    let parts = entries(&path);
    let table = &parts["xl/tables/table1.xml"];
    for expected in [
        r#"name="Table1" displayName="Table1" ref="B2:D6" totalsRowCount="1""#,
        r#"<autoFilter ref="B2:D5"><filterColumn colId="0"><filters><filter val="East"/><filter val="North"/></filters></filterColumn></autoFilter>"#,
        r#"<tableColumn id="1" name="Region" totalsRowLabel="Total"/>"#,
        r#"<tableColumn id="2" name="Sales" totalsRowFunction="average"/>"#,
        r#"<tableColumn id="3" name="2026" totalsRowFunction="sum"><calculatedColumnFormula>Table1[[#This Row],[Sales]]*2</calculatedColumnFormula></tableColumn>"#,
        r#"<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/>"#,
    ] {
        assert!(table.contains(expected), "{expected} in {table}");
    }
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(
        sheet.contains(r#"<tableParts count="1"><tablePart r:id="#),
        "{sheet}"
    );
    // Cell formulas spell out their table; the numeric header is text.
    assert!(
        sheet.contains("<f>Table1[[#This Row],[Sales]]*2</f>"),
        "{sheet}"
    );
    assert!(
        sheet.contains("<f>SUBTOTAL(101,Table1[Sales])</f>"),
        "{sheet}"
    );
    assert!(parts["[Content_Types].xml"].contains("/xl/tables/table1.xml"));
    assert!(parts["xl/worksheets/_rels/sheet1.xml.rels"].contains("relationships/table\""));

    let loaded = zcel_io::load(&path).unwrap().book;
    let s = loaded.first_sheet();
    let t = loaded.table_named("Table1").unwrap();
    let before = book.table_named("Table1").unwrap();
    assert_eq!(t.range, before.range);
    assert_eq!(t.style, before.style);
    assert_eq!(t.filter, before.filter);
    let names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Region", "Sales", "2026"]);
    assert_eq!(
        loaded.totals_cell(t, 1),
        TotalsCell::Function(TotalsFunction::Average)
    );
    assert_eq!(loaded.display(s, at("C6")).as_deref(), Some("20"));
    assert_eq!(loaded.display(s, at("D2")).as_deref(), Some("2026"));
    assert!(loaded.is_row_hidden(s, 3));
}

#[test]
fn a_loaded_table_follows_edits_and_keeps_what_zcel_does_not_model() {
    let source = corpus("tables.xlsx");
    let before = entries(&source);
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    // Two rows above the table, and its Q2 column renamed from its header.
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 2))
        .unwrap();
    book.apply(&[(s, at("C5"), "Second".to_owned())]);
    assert_eq!(
        book.input(s, at("C9")).as_deref(),
        Some("=SUBTOTAL(109,Sales[Second])")
    );
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("tables.xlsx");
    zcel_io::save_as(&book, s, &saved, Some(&source)).unwrap();

    let after = entries(&saved);
    let table = &after["xl/tables/table1.xml"];
    assert_ne!(*table, before["xl/tables/table1.xml"]);
    for expected in [
        r#"ref="A5:D9""#,
        r#"<autoFilter ref="A5:D8"/>"#,
        r#"name="Second""#,
        // What zcel does not model stays.
        r#"xr:uid="{00000000-000C-0000-FFFF-FFFF00000000}""#,
        r#"xr3:uid="{00000000-0010-0000-0000-000003000000}""#,
        "Sales[[#This Row],[Q1]]+Sales[[#This Row],[Second]]</calculatedColumnFormula>",
    ] {
        assert!(table.contains(expected), "{expected} in {table}");
    }
    assert_eq!(
        before["xl/worksheets/_rels/sheet1.xml.rels"],
        after["xl/worksheets/_rels/sheet1.xml.rels"]
    );
    let loaded = zcel_io::load(&saved).unwrap().book;
    let t = loaded.table_named("Sales").unwrap();
    assert_eq!(t.range, range("A5", "D9"));
    assert_eq!(loaded.display(s, at("C9")).as_deref(), Some("25"));
}

#[test]
fn removed_and_added_tables_lose_and_gain_their_parts() {
    let source = corpus("tables.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let s = book.first_sheet();
    let inputs = book.plan_unlist("Sales").unwrap().inputs;
    book.remove_table("Sales");
    book.apply(&inputs);
    for (cell, v) in [("F1", "Name"), ("F2", "x")] {
        book.set_input(s, at(cell), v).unwrap();
    }
    let (table, _) = book.plan_table(s, range("F1", "F2"), true).unwrap();
    book.add_table(table).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("swapped.xlsx");
    zcel_io::save_as(&book, s, &saved, Some(&source)).unwrap();

    let after = entries(&saved);
    let tables: Vec<&String> = after
        .keys()
        .filter(|k| k.starts_with("xl/tables/"))
        .collect();
    assert_eq!(tables.len(), 1, "{tables:?}");
    let part = tables[0];
    assert!(after[part].contains(r#"name="Table1""#), "{}", after[part]);
    let types = &after["[Content_Types].xml"];
    assert!(types.contains(&format!("/{part}")), "{types}");
    let rels = &after["xl/worksheets/_rels/sheet1.xml.rels"];
    assert_eq!(rels.matches("relationships/table\"").count(), 1, "{rels}");
    let sheet = &after["xl/worksheets/sheet1.xml"];
    assert!(sheet.contains(r#"<tableParts count="1">"#), "{sheet}");
    // The formulas that read the old table now read its cells.
    assert!(sheet.contains("<f>SUM(Tables!$B$4:$B$6)</f>"), "{sheet}");
    let loaded = zcel_io::load(&saved).unwrap().book;
    assert!(loaded.table_named("Sales").is_none());
    assert_eq!(
        loaded.table_named("Table1").unwrap().range,
        range("F1", "F2")
    );
}

#[test]
fn file_table_styles_and_theme_are_read() {
    let book = zcel_io::load(&corpus("tables.xlsx")).unwrap().book;
    let s = book.first_sheet();
    assert_eq!(book.table_looks().theme.len(), 12);
    // TableStyleMedium9: a dark accent 1 header with white bold text.
    let header = book.table_look(s, at("B3")).unwrap();
    assert_eq!(header.bold, Some(true));
    assert!(header.fill.flatten().is_some());
    assert_eq!(
        header.font_color.flatten().map(|c| c.to_rgb()),
        Some(0xFFFFFF)
    );
}

#[test]
fn a_header_of_two_lines_is_the_columns_name_in_the_table() {
    let (mut book, s) = made_in_zcel();
    apply(&mut book, s, vec![(at("C2"), "Net\nsales".to_owned())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("lines.xlsx");
    zcel_io::save(&book, s, &out).unwrap();
    let xml = &entries(&out)["xl/tables/table1.xml"];
    // A bare line break in an attribute reads as a space, which is not the
    // header's text: Excel does not open such a file.
    assert!(xml.contains(r#"name="Net_x000A_sales""#), "{xml}");
    let back = zcel_io::load(&out).unwrap().book;
    assert_eq!(back.tables()[0].columns[1].name, "Net\nsales");
}
