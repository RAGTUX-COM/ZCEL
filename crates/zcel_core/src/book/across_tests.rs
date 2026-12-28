//! Sheets copied within their workbook and brought from another, against
//! what Excel 365 made of the same sheets (`Sheet.Copy`, `Sheet.Move`).

use std::collections::HashMap;

use super::pivots::{Aggregate, DataField, PivotField, PivotSource, PivotTable};
use super::*;
use crate::theme::Theme;
use crate::{Color, DataValidation, FontSize, ValidationKind};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    CellRange::new(at(a), at(b))
}

fn sheet(book: &Book, name: &str) -> SheetId {
    book.sheet_by_name(name)
        .unwrap_or_else(|| panic!("no sheet {name} in {:?}", names(book)))
}

fn names(book: &Book) -> Vec<&str> {
    let ids = book.sheet_ids();
    ids.into_iter().map(|s| book.sheet_name(s)).collect()
}

fn set(book: &mut Book, on: &str, cells: &[(&str, &str)]) {
    let on = sheet(book, on);
    for (cell, text) in cells {
        book.set_input(on, at(cell), text).unwrap();
    }
}

fn input(book: &Book, on: &str, cell: &str) -> String {
    let input = book.input(sheet(book, on), at(cell));
    input.map(|i| i.into_owned()).unwrap_or_default()
}

fn value(book: &Book, on: &str, cell: &str) -> String {
    let value = book.get(sheet(book, on), at(cell));
    value.map(ToString::to_string).unwrap_or_default()
}

/// Sheets A, B and C that read each other in every way.
fn three() -> Book {
    let mut book = Book::new();
    book.rename_sheet(book.first_sheet(), "A").unwrap();
    book.add_sheet(Some("B"), None).unwrap();
    book.add_sheet(Some("C"), None).unwrap();
    for (n, name) in ["A", "B", "C"].into_iter().enumerate() {
        set(&mut book, name, &[("A1", &(10 * (n + 1)).to_string())]);
    }
    let a = sheet(&book, "A");
    book.define_name("OnA", None, "A!$A$1").unwrap();
    book.define_name("OnB", None, "B!$A$1").unwrap();
    book.define_name("Idle", None, "C!$A$1").unwrap();
    book.define_name("K", None, "7").unwrap();
    book.define_name("Mine", Some(a), "A!$A$1*2").unwrap();
    set(
        &mut book,
        "A",
        &[
            ("B1", "=A1+1"),
            ("B2", "=A!A1+1"),
            ("B3", "=B!A1+1"),
            ("B4", "=SUM(A:C!A1)"),
            ("B5", "=SUM(B:C!A1)"),
            ("B6", "=OnA+OnB+K"),
            ("B7", "=Mine"),
        ],
    );
    set(&mut book, "B", &[("B1", "=A!A1*2"), ("B2", "=SUM(A:C!A1)")]);
    book
}

fn arrival<'a>(
    from: &'a Book,
    names: &'a HashMap<String, NameChoice>,
    parts: &'a HashMap<SheetId, Arc<CarriedSheet>>,
) -> Arrival<'a> {
    Arrival {
        from,
        from_path: "src.xlsx",
        path: Some("dst.xlsx"),
        moved: false,
        names,
        parts,
    }
}

/// Copies `sheets` of `from` to the end of `to`.
fn bring(to: &mut Book, from: &Book, sheets: &[&str]) -> SheetsCopied {
    let (names, parts) = (HashMap::new(), HashMap::new());
    let ids: Vec<SheetId> = sheets.iter().map(|s| sheet(from, s)).collect();
    let end = to.sheet_ids().len();
    to.bring_sheets(&arrival(from, &names, &parts), &ids, end)
        .unwrap()
}

#[test]
fn a_copy_is_named_as_excel_names_it() {
    let mut book = Book::new();
    let first = book.first_sheet();
    let long = "abcdefghijklmnopqrstuvwxyz12345";
    for (name, copy) in [
        ("x", "x (2)"),
        ("x (2)", "x (3)"),
        ("x(3)", "x(4)"),
        ("y (9)", "y (10)"),
        (long, "abcdefghijklmnopqrstuvwxyz1 (2)"),
    ] {
        book.rename_sheet(first, name).unwrap();
        let id = book.duplicate_sheet(first).unwrap();
        assert_eq!(book.sheet_name(id), copy, "{name}");
        book.remove_sheet(id).unwrap();
    }
}

#[test]
fn a_copy_reads_itself_and_has_names_of_its_own() {
    let mut book = three();
    let a = sheet(&book, "A");
    book.duplicate_sheet(a).unwrap();
    assert_eq!(names(&book), ["A", "A (2)", "B", "C"]);
    set(&mut book, "A (2)", &[("A1", "100")]);
    let on = "A (2)";
    assert_eq!(input(&book, on, "B1"), "=A1+1");
    assert_eq!(input(&book, on, "B2"), "='A (2)'!A1+1");
    assert_eq!(input(&book, on, "B3"), "=B!A1+1");
    assert_eq!(input(&book, on, "B5"), "=SUM(B:C!A1)");
    assert_eq!(value(&book, on, "B2"), "101");
    // A name of the workbook for cells of the sheet is the copy's own there.
    assert_eq!(value(&book, on, "B6"), "127");
    assert_eq!(value(&book, on, "B7"), "200");
    assert_eq!(value(&book, "A", "B6"), "37");
    let copy = sheet(&book, on);
    assert_eq!(book.name_formula("OnA", Some(copy)), Some("'A (2)'!$A$1"));
    assert_eq!(book.name_formula("OnB", Some(copy)), None);
    assert_eq!(book.name_formula("OnA", None), Some("A!$A$1"));
}

#[test]
fn sheets_copied_together_read_each_other() {
    let mut book = three();
    let (a, b) = (sheet(&book, "A"), sheet(&book, "B"));
    // In tab order, whichever was picked first.
    let copied = book.copy_sheets(&[b, a], 3).unwrap();
    assert_eq!(names(&book), ["A", "B", "C", "A (2)", "B (2)"]);
    assert_eq!(input(&book, "A (2)", "B3"), "='B (2)'!A1+1");
    assert_eq!(input(&book, "B (2)", "B1"), "='A (2)'!A1*2");
    // Of several no name of the workbook is copied.
    let copy = sheet(&book, "A (2)");
    assert_eq!(book.name_formula("OnA", Some(copy)), None);
    assert!(book.name_formula("Mine", Some(copy)).is_some());
    let before = book.names().len();
    let redo = book.undo_sheets(copied.undo);
    assert_eq!(names(&book), ["A", "B", "C"]);
    assert_eq!(book.names().len(), before - 1);
    let undo = book.undo_sheets(redo);
    assert_eq!(names(&book), ["A", "B", "C", "A (2)", "B (2)"]);
    assert_eq!(value(&book, "A (2)", "B7"), "20");
    assert_eq!(value(&book, "B (2)", "B1"), "20");
    book.undo_sheets(undo);
    assert_eq!(names(&book), ["A", "B", "C"]);
}

#[test]
fn a_sheet_brought_links_to_what_it_left() {
    let from = three();
    let mut to = Book::new();
    let copied = bring(&mut to, &from, &["A"]);
    assert_eq!(names(&to), ["Sheet1", "A"]);
    assert_eq!(input(&to, "A", "B2"), "=A!A1+1");
    assert_eq!(input(&to, "A", "B3"), "='[src.xlsx]B'!A1+1");
    assert_eq!(value(&to, "A", "B3"), "21");
    // A run of sheets no more here is a link with the value it had.
    assert_eq!(input(&to, "A", "B5"), "=SUM('[src.xlsx]B:C'!A1)");
    assert_eq!(value(&to, "A", "B5"), "50");
    assert_eq!(value(&to, "A", "B4"), "60");
    assert_eq!(value(&to, "A", "B6"), "37");
    assert_eq!(value(&to, "A", "B7"), "20");
    let formula = |name| to.name_formula(name, None);
    assert_eq!(formula("OnA"), Some("A!$A$1"));
    assert_eq!(formula("OnB"), Some("'[src.xlsx]B'!$A$1"));
    assert_eq!(formula("K"), Some("7"));
    // What nothing uses and stands for cells left behind stays there.
    assert_eq!(formula("Idle"), None);
    assert_eq!(to.external_books().len(), 1);
    // The sheet works on.
    set(&mut to, "A", &[("A1", "1")]);
    assert_eq!(value(&to, "A", "B2"), "2");
    let redo = to.undo_sheets(copied.undo);
    assert_eq!(names(&to), ["Sheet1"]);
    assert!(to.names().is_empty() && to.external_books().is_empty());
    to.undo_sheets(redo);
    assert_eq!(value(&to, "A", "B3"), "21");
    assert_eq!(value(&to, "A", "B6"), "28");
}

#[test]
fn sheets_brought_together_need_no_link() {
    let from = three();
    let mut to = Book::new();
    to.rename_sheet(to.first_sheet(), "A").unwrap();
    bring(&mut to, &from, &["A", "B", "C"]);
    assert_eq!(names(&to), ["A", "A (2)", "B", "C"]);
    assert_eq!(input(&to, "A (2)", "B4"), "=SUM('A (2):C'!A1)");
    assert_eq!(value(&to, "A (2)", "B4"), "60");
    assert_eq!(input(&to, "B", "B1"), "='A (2)'!A1*2");
    assert!(to.external_books().is_empty());
}

#[test]
fn a_link_back_becomes_the_books_own() {
    let mut from = Book::new();
    from.add_external("dst.xlsx");
    set(&mut from, "Sheet1", &[("A1", "=[dst.xlsx]Own!A1*2")]);
    let mut to = Book::new();
    to.rename_sheet(to.first_sheet(), "Own").unwrap();
    set(&mut to, "Own", &[("A1", "21")]);
    bring(&mut to, &from, &["Sheet1"]);
    assert_eq!(input(&to, "Sheet1", "A1"), "='Own'!A1*2");
    assert_eq!(value(&to, "Sheet1", "A1"), "42");
}

#[test]
fn a_name_there_already_is_used_or_the_other_renamed() {
    let from = three();
    let mut to = Book::new();
    to.define_name("K", None, "1000").unwrap();
    let a = sheet(&from, "A");
    assert_eq!(to.name_clashes(&from, &[a]), ["K"]);
    let mut theirs = to.clone();
    bring(&mut theirs, &from, &["A"]);
    assert_eq!(value(&theirs, "A", "B6"), "1030");
    let parts = HashMap::new();
    let names = HashMap::from([("k".to_owned(), NameChoice::Rename("K_2".to_owned()))]);
    to.bring_sheets(&arrival(&from, &names, &parts), &[a], 1)
        .unwrap();
    assert_eq!(input(&to, "A", "B6"), "=OnA+OnB+K_2");
    assert_eq!(value(&to, "A", "B6"), "37");
    // The same constant is no other name.
    let mut alike = Book::new();
    alike.define_name("K", None, "7").unwrap();
    assert!(alike.name_clashes(&from, &[a]).is_empty());
}

#[test]
fn a_name_called_as_a_table_there_is_called_otherwise() {
    let mut from = Book::new();
    let one = from.first_sheet();
    from.define_name("Sales", None, "5").unwrap();
    from.define_name("Costs", Some(one), "Sheet1!$C$1").unwrap();
    set(&mut from, "Sheet1", &[("C1", "3"), ("D1", "=Sales+Costs")]);
    let mut to = Book::new();
    let own = to.first_sheet();
    set(
        &mut to,
        "Sheet1",
        &[("A1", "a"), ("A2", "1"), ("D1", "a"), ("D2", "1")],
    );
    for (cells, name) in [("A1:A2", "Sales"), ("D1:D2", "Costs")] {
        let column = TableColumn {
            name: "a".to_owned(),
            ..TableColumn::default()
        };
        to.add_table(Table::new(own, name, range(cells), vec![column]))
            .unwrap();
    }
    let made = bring(&mut to, &from, &["Sheet1"]);
    let mut renamed = made.renamed;
    renamed.sort();
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        renamed,
        [pair("Costs", "Costs_2"), pair("Sales", "Sales_2")]
    );
    assert_eq!(input(&to, "Sheet1 (2)", "D1"), "=Sales_2+Costs_2");
    assert_eq!(value(&to, "Sheet1 (2)", "D1"), "8");
}

#[test]
fn a_book_a_sheet_left_reads_it_where_it_went() {
    let mut from = three();
    let mut to = Book::new();
    let a = sheet(&from, "A");
    from.set_conditional_rules(
        sheet(&from, "B"),
        vec![ConditionalRule::new(
            vec![range("A1")],
            crate::Rule::Expression("A!$A$1>5".into()),
            StylePatch::default(),
        )],
    );
    let copied = bring(&mut to, &from, &["A"]);
    let undo = from.give_sheets(&copied.sheets, &to, "dst.xlsx").unwrap();
    assert_eq!(names(&from), ["B", "C"]);
    assert_eq!(input(&from, "B", "B1"), "='[dst.xlsx]A'!A1*2");
    assert_eq!(value(&from, "B", "B1"), "20");
    assert_eq!(input(&from, "B", "B2"), "=SUM('B:C'!A1)");
    assert_eq!(value(&from, "B", "B2"), "50");
    assert_eq!(from.name_formula("OnA", None), Some("'[dst.xlsx]A'!$A$1"));
    let rule = |book: &Book| {
        let mut rule = book.conditional_rules(sheet(book, "B"))[0].rule.clone();
        rule.formulas_mut()[0].clone()
    };
    assert_eq!(rule(&from), "#REF!>5");
    let redo = from.undo_sheets(undo);
    assert_eq!(names(&from), ["A", "B", "C"]);
    assert_eq!(input(&from, "B", "B1"), "=A!A1*2");
    assert_eq!(value(&from, "B", "B2"), "60");
    assert_eq!(value(&from, "A", "B6"), "37");
    assert_eq!(value(&from, "A", "B7"), "20");
    assert_eq!(rule(&from), "A!$A$1>5");
    assert_eq!(sheet(&from, "A"), a);
    from.undo_sheets(redo);
    assert_eq!(names(&from), ["B", "C"]);
    assert_eq!(value(&from, "B", "B1"), "20");
    // The only sheet that shows stays.
    from.set_sheet_visibility(sheet(&from, "C"), SheetVisibility::Hidden)
        .unwrap();
    let b = sheet(&from, "B");
    assert!(from.give_sheets(&[(b, b)], &to, "dst.xlsx").is_err());
}

#[test]
fn tables_come_under_a_free_name() {
    let mut from = three();
    for (on, name) in [("A", "Near"), ("B", "Far")] {
        let on = sheet(&from, on);
        for (cell, text) in [("D1", "H"), ("D2", "3"), ("D3", "4")] {
            from.set_input(on, at(cell), text).unwrap();
        }
        let column = TableColumn {
            name: "H".to_owned(),
            ..TableColumn::default()
        };
        from.add_table(Table::new(on, name, range("D1:D3"), vec![column]))
            .unwrap();
    }
    set(
        &mut from,
        "A",
        &[("E1", "=SUM(Near[H])"), ("E2", "=SUM(Far[H])")],
    );
    let mut to = Book::new();
    bring(&mut to, &from, &["A"]);
    assert_eq!(input(&to, "A", "E1"), "=SUM(Near[H])");
    assert_eq!(input(&to, "A", "E2"), "=SUM('[src.xlsx]B'!$D$2:$D$3)");
    assert_eq!(value(&to, "A", "E2"), "7");
    bring(&mut to, &from, &["A"]);
    assert_eq!(input(&to, "A (2)", "E1"), "=SUM(Near2[H])");
    // Within the book the copy reads its own table and the other's.
    let a = sheet(&from, "A");
    from.duplicate_sheet(a).unwrap();
    assert_eq!(input(&from, "A (2)", "E1"), "=SUM(Near3[H])");
    assert_eq!(input(&from, "A (2)", "E2"), "=SUM(Far[H])");
}

#[test]
fn rules_that_read_what_was_left_stay_behind_and_are_told_of() {
    let mut from = three();
    let a = sheet(&from, "A");
    let rule = |f: &str| {
        ConditionalRule::new(
            vec![range("A1")],
            crate::Rule::Expression(f.into()),
            StylePatch::default(),
        )
    };
    from.set_conditional_rules(a, vec![rule("A!$A$1>5"), rule("B!$A$1>5")]);
    let list = DataValidation {
        kind: ValidationKind::List,
        formula1: "B!$A$1:$A$3".to_owned(),
        ..DataValidation::default()
    };
    from.set_validation(a, &[range("C1")], at("C1"), list)
        .unwrap();
    let mut to = Book::new();
    let copied = bring(&mut to, &from, &["A"]);
    let on = sheet(&to, "A");
    assert_eq!(to.conditional_rules(on).len(), 1);
    assert_eq!(copied.left.len(), 2, "{:?}", copied.left);
    let copied = from.copy_sheets(&[a], 1).unwrap();
    let mut rules = from.conditional_rules(copied.sheets[0].1).to_vec();
    assert_eq!(rules[0].rule.formulas_mut()[0], "'A (2)'!$A$1>5");
    assert_eq!(rules[1].rule.formulas_mut()[0], "B!$A$1>5");
    assert!(copied.left.is_empty());
}

#[test]
fn looks_follow_the_theme_and_styles_keep_apart() {
    let mut from = three();
    let a = sheet(&from, "A");
    let accent = from.theme().colors.colors[4];
    let mut theme = Theme::clone(from.theme());
    theme.colors.colors[4] = 0x123456;
    let style = |size: f32, book: &mut Book| {
        let look = CellStyle {
            font_size: Some(FontSize::from_points(size)),
            ..CellStyle::default()
        };
        let style = cell_styles::NamedStyle::new("Mine", look, NumberFormat::general());
        book.add_named_style(&style);
        style
    };
    let mine = style(20., &mut from);
    let patch = StylePatch {
        named_style: Some(Some(mine.name)),
        fill: Some(Some(Color::themed(4, 0., accent))),
        ..StylePatch::default()
    };
    from.set_style(a, range("A1"), patch);
    let mut to = Book::new();
    to.set_theme(theme);
    style(8., &mut to);
    bring(&mut to, &from, &["A"]);
    let on = sheet(&to, "A");
    let look = to.style_at(on, at("A1"));
    assert_eq!(look.fill.map(|c| c.to_rgb()), Some(0x123456));
    assert_eq!(
        look.named_style.map(|n| n.name().to_owned()).as_deref(),
        Some("Mine 2")
    );
    // Once more: the style there is by now the same one.
    bring(&mut to, &from, &["A"]);
    assert_eq!(to.named_styles().len(), 2);
}

const HEADS: [&str; 2] = ["Region", "Amount"];

/// A PivotTable P on sheet Pivot of the data of Data, with a slicer of
/// Region on its own sheet and one on Other.
fn sliced() -> Book {
    let mut book = Book::new();
    book.rename_sheet(book.first_sheet(), "Data").unwrap();
    set(
        &mut book,
        "Data",
        &[
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "North"),
            ("B2", "1"),
            ("A3", "South"),
            ("B3", "2"),
        ],
    );
    let on = book.add_sheet(Some("Pivot"), None).unwrap();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    let index = book.add_pivot_table(PivotTable {
        source: PivotSource {
            book: None,
            sheet: Some("Data".to_owned()),
            range: Some(range("A1:B3")),
            name: None,
        },
        fields: HEADS
            .map(|name| PivotField {
                name: name.to_owned(),
                subtotal: true,
                ..PivotField::default()
            })
            .to_vec(),
        rows: vec![0],
        data: vec![DataField {
            field: 1,
            name: "Sum of Amount".to_owned(),
            function: Aggregate::Sum,
            ..DataField::default()
        }],
        part: Some("table".to_owned()),
        cache_part: Some("cache".to_owned()),
        ..PivotTable::new("P", on, at("A3"))
    });
    book.refresh_pivot(index).unwrap();
    let anchor = Anchor::TwoCell {
        from: crate::Marker::new(7, 0, 1, 0),
        to: crate::Marker::new(10, 0, 14, 0),
        follows: crate::Follows::Stay,
        size: None,
    };
    book.add_pivot_slicer(on, anchor, 0, 0).unwrap();
    book.add_pivot_slicer(other, anchor, 0, 0).unwrap();
    book
}

#[test]
fn a_copied_slicer_filters_the_copied_table_alone() {
    let mut book = sliced();
    let on = sheet(&book, "Pivot");
    let copied = book.copy_sheets(&[on], 2).unwrap();
    let new = copied.sheets[0].1;
    let pivots = book.pivot_tables();
    assert_eq!(pivots.len(), 2);
    assert_eq!((pivots[1].sheet, &*pivots[1].name), (new, "P"));
    assert_eq!(pivots[1].part, None);
    assert_eq!(pivots[1].copied_from.as_deref(), Some("table"));
    assert_eq!(pivots[1].cache_part.as_deref(), Some("cache"));
    assert_eq!(pivots[0].slicers, ["Slicer_Region"]);
    assert_eq!(pivots[1].slicers, ["Slicer_Region1"]);
    let (_, _, slicer) = book.slicers().find(|s| s.0 == new).unwrap();
    assert_eq!(
        (&*slicer.name, &*slicer.cache),
        ("Region 2", "Slicer_Region1")
    );
    book.undo_sheets(copied.undo);
    assert_eq!(book.slicer_caches().len(), 1);
    // A sheet with a slicer alone gets one more of the same.
    let other = sheet(&book, "Other");
    let copied = book.copy_sheets(&[other], 3).unwrap();
    assert_eq!(book.slicer_caches().len(), 1);
    let new = copied.sheets[0].1;
    let (_, _, slicer) = book.slicers().find(|s| s.0 == new).unwrap();
    assert_eq!(slicer.cache, "Slicer_Region");
}

#[test]
fn a_table_whose_slicer_stays_is_filtered_by_it_too() {
    let mut book = sliced();
    let on = sheet(&book, "Pivot");
    let (_, id, _) = book.slicers().find(|s| s.0 == on).unwrap();
    book.remove_drawing(on, id);
    book.duplicate_sheet(on).unwrap();
    assert_eq!(book.pivot_tables()[1].slicers, ["Slicer_Region"]);
    assert_eq!(book.slicer_pivots("Slicer_Region"), [0, 1]);
}

#[test]
fn a_pivot_table_reads_its_data_where_it_is() {
    let from = sliced();
    let mut to = Book::new();
    bring(&mut to, &from, &["Pivot"]);
    let source = &to.pivot_tables()[0].source;
    assert_eq!(source.book.as_deref(), Some("src.xlsx"));
    assert_eq!(source.sheet.as_deref(), Some("Data"));
    assert_eq!(to.pivot_tables()[0].slicers, ["Slicer_Region"]);
    let mut to = Book::new();
    // A slicer whose tables stayed stays too, and it is said.
    let made = bring(&mut to, &from, &["Other"]);
    assert!(to.slicer_caches().is_empty());
    assert_eq!(made.left.len(), 1);
    // Moved along with its data it reads that here.
    let (names, parts) = (HashMap::new(), HashMap::new());
    let mut to = Book::new();
    to.rename_sheet(to.first_sheet(), "Data").unwrap();
    let ids = [sheet(&from, "Data"), sheet(&from, "Pivot")];
    let coming = Arrival {
        moved: true,
        ..arrival(&from, &names, &parts)
    };
    to.bring_sheets(&coming, &ids, 1).unwrap();
    let source = to.pivot_tables()[0].source.clone();
    assert_eq!(
        (source.book, source.sheet.as_deref()),
        (None, Some("Data (2)"))
    );
    to.refresh_pivot(0).unwrap();
}

#[test]
fn undoing_a_link_keeps_the_one_a_save_brought() {
    let mut book = Book::new();
    let was = book.links();
    // As a save numbers the link of an object that came with a sheet.
    let link = crate::ExternalBook {
        part: Some(1),
        ..Default::default()
    };
    book.add_links(&[link]);
    book.restore_links(&was);
    assert_eq!(book.external_books().len(), 1);
}

/// Brings sheet A of `from` with `Rate` called `Rate_2`.
fn bring_renamed(to: &mut Book, from: &Book) -> SheetsCopied {
    let parts = HashMap::new();
    let rename = NameChoice::Rename("Rate_2".to_owned());
    let names = HashMap::from([("rate".to_owned(), rename)]);
    let a = sheet(from, "A");
    to.bring_sheets(&arrival(from, &names, &parts), &[a], 0)
        .unwrap()
}

/// `=Area(2)` on A, whose LAMBDA reads a name of a cell of B, which is 3.
fn lambdas() -> Book {
    let mut book = three();
    set(&mut book, "B", &[("A1", "3")]);
    for (name, formula) in [
        ("Rate", "B!$A$1"),
        ("Area", "LAMBDA(x,x*Rate)"),
        ("Far", "LAMBDA(x,x*B!$A$1)"),
    ] {
        book.define_name(name, None, formula).unwrap();
    }
    set(&mut book, "A", &[("D1", "=Area(2)"), ("D2", "=Far(2)")]);
    assert_eq!(value(&book, "A", "D1"), "6");
    book
}

#[test]
fn a_function_defined_as_a_name_brings_what_it_reads() {
    let from = lambdas();
    let mut to = Book::new();
    bring(&mut to, &from, &["A"]);
    assert_eq!(to.name_formula("Rate", None), Some("'[src.xlsx]B'!$A$1"));
    assert_eq!(value(&to, "A", "D1"), "6");
    assert_eq!(value(&to, "A", "D2"), "6");
}

/// Two functions of the same text differ where the names they read do.
#[test]
fn a_function_that_reads_another_name_there_is_another() {
    let mut from = lambdas();
    let mut to = Book::new();
    to.define_name("Rate", None, "7").unwrap();
    to.define_name("Area", None, "LAMBDA(x,x*Rate)").unwrap();
    let a = sheet(&from, "A");
    let mut clashes = to.name_clashes(&from, &[a]);
    clashes.sort();
    assert_eq!(clashes, ["Area", "Rate"]);
    let choice = |new: &str| NameChoice::Rename(new.to_owned());
    let names = HashMap::from([
        ("rate".to_owned(), choice("Rate_2")),
        ("area".to_owned(), choice("Area_2")),
    ]);
    let parts = HashMap::new();
    to.bring_sheets(&arrival(&from, &names, &parts), &[a], 0)
        .unwrap();
    assert_eq!(input(&to, "A", "D1"), "=Area_2(2)");
    assert_eq!(value(&to, "A", "D1"), "6");
    // Where all they read is alike, so are they.
    from.define_name("Rate", None, "7").unwrap();
    let mut same = Book::new();
    same.define_name("Rate", None, "7").unwrap();
    same.define_name("Area", None, "LAMBDA(x,x*Rate)").unwrap();
    assert!(same.name_clashes(&from, &[a]).is_empty());
}

#[test]
fn a_sheets_own_name_is_not_renamed_with_the_books() {
    let mut from = three();
    let a = sheet(&from, "A");
    from.define_name("Rate", None, "3").unwrap();
    from.define_name("Rate", Some(a), "5").unwrap();
    from.define_name("Twice", None, "Rate*2").unwrap();
    set(&mut from, "A", &[("D1", "=Rate"), ("D2", "=Twice")]);
    let mut to = Book::new();
    to.define_name("Rate", None, "7").unwrap();
    bring_renamed(&mut to, &from);
    assert_eq!(value(&to, "A", "D1"), "5");
    // The workbook's names read each other.
    assert_eq!(to.name_formula("Twice", None), Some("Rate_2*2"));
    assert_eq!(to.name_formula("Rate_2", None), Some("3"));
}

#[test]
fn sparklines_bring_the_names_they_read() {
    let mut from = three();
    from.define_name("Line", None, "B!$A$1:$A$3").unwrap();
    let a = sheet(&from, "A");
    let mut group = SparklineGroup::new(SparklineKind::Line);
    group.sparklines = vec![Sparkline {
        formula: "Line".to_owned(),
        at: at("G1"),
    }];
    from.set_sparkline_groups(a, vec![group]);
    let mut to = Book::new();
    bring(&mut to, &from, &["A"]);
    assert!(to.name_formula("Line", None).is_some());
}

/// A new name for one table is not the name another came with.
#[test]
fn tables_keep_apart_from_those_that_come_with_them() {
    let mut from = Book::new();
    let one = from.first_sheet();
    from.rename_sheet(one, "A").unwrap();
    let table = |book: &mut Book, name: &str, cells: &str, id: u32| {
        let column = TableColumn {
            name: "H".to_owned(),
            ..TableColumn::default()
        };
        let mut table = Table::new(book.first_sheet(), name, range(cells), vec![column]);
        table.id = id;
        book.add_table(table).unwrap();
    };
    set(
        &mut from,
        "A",
        &[("A1", "H"), ("A2", "3"), ("C1", "H"), ("C2", "40")],
    );
    table(&mut from, "Tax", "A1:A2", 1);
    table(&mut from, "Tax_2", "C1:C2", 2);
    set(
        &mut from,
        "A",
        &[("E1", "=SUM(Tax[H])"), ("E2", "=SUM(Tax_2[H])")],
    );
    let mut to = Book::new();
    set(&mut to, "Sheet1", &[("A1", "H"), ("A2", "500")]);
    table(&mut to, "Tax", "A1:A2", 1);
    bring(&mut to, &from, &["A"]);
    assert_eq!(value(&to, "A", "E1"), "3");
    assert_eq!(value(&to, "A", "E2"), "40");
}

/// Excel's options for this are the program's, and so go along.
#[test]
fn a_new_book_goes_round_circles_as_the_first_does() {
    let mut from = three();
    from.set_calc_settings(CalcSettings {
        iterative: true,
        max_iterations: 100,
        max_change: 0.0001,
        ..CalcSettings::default()
    });
    set(&mut from, "A", &[("D1", "=D1/2+1")]);
    assert!(value(&from, "A", "D1").starts_with('2') || value(&from, "A", "D1").starts_with("1.9"));
    let (names, parts) = (HashMap::new(), HashMap::new());
    let a = sheet(&from, "A");
    let (book, _) = Book::of_sheets(&arrival(&from, &names, &parts), &[a]).unwrap();
    assert_eq!(book.calc_settings(), from.calc_settings());
    assert!(book.circular_references().is_empty());
    assert_ne!(value(&book, "A", "D1"), "0");
}
