//! Pivot tables with nothing down the side, no value fields or no fields
//! at all, as the PivotTable Fields pane leaves them on the way to a
//! layout. Each grid is what Excel 16.0.20625 laid out for the same data
//! and the same fields.

use crate::{
    Aggregate, Book, CellRange, CellRef, DataField, PivotField, PivotLayout, PivotSource,
    PivotTable,
};

const ROWS: [[&str; 5]; 8] = [
    ["Region", "Product", "Date", "Qty", "Amount"],
    ["North", "Apples", "1/15/2024", "3", "10"],
    ["North", "Pears", "2/20/2024", "7", "20"],
    ["South", "Apples", "1/9/2025", "1", "5"],
    ["South", "Figs", "3/3/2024", "4", "8"],
    ["East", "Pears", "7/1/2024", "2", "12"],
    ["East", "Apples", "11/30/2025", "5", "30"],
    ["North", "Figs", "5/5/2025", "6", "7"],
];

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// The data on the first sheet and a table of it at H3 with no fields.
fn book() -> (Book, usize) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (r, line) in ROWS.iter().enumerate() {
        for (c, text) in line.iter().enumerate() {
            book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                .unwrap();
        }
    }
    let index = book.add_pivot_table(PivotTable {
        source: PivotSource {
            book: None,
            sheet: None,
            range: Some(CellRange::new(at("A1"), at("E8"))),
            name: None,
        },
        // Each field's items in the order Excel first lists them, A to Z,
        // as the PivotTable Fields pane lists them when it places a field.
        fields: ROWS[0]
            .map(|name| PivotField {
                name: name.to_owned(),
                subtotal: true,
                items: match name {
                    "Region" => ["East", "North", "South"].map(String::from).to_vec(),
                    "Product" => ["Apples", "Figs", "Pears"].map(String::from).to_vec(),
                    _ => Vec::new(),
                },
                ..PivotField::default()
            })
            .to_vec(),
        ..PivotTable::new("PT1", sheet, at("H3"))
    });
    (book, index)
}

fn sum(field: usize) -> DataField {
    DataField {
        field,
        name: format!("Sum of {}", ROWS[0][field]),
        function: Aggregate::Sum,
        ..DataField::default()
    }
}

/// The table laid out with `change`: its range and its cells, line by
/// line, joined with bars.
fn laid(change: impl FnOnce(&mut PivotTable)) -> (String, Vec<String>) {
    let (mut book, index) = book();
    book.arrange_pivot(index, change);
    book.refresh_pivot(index).unwrap();
    let pivot = &book.pivot_tables()[index];
    let r = pivot.range;
    let grid = (r.start.row..=r.end.row)
        .map(|row| {
            (r.start.col..=r.end.col)
                .map(|col| {
                    book.display(pivot.sheet, CellRef::new(row, col))
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect();
    (r.to_string(), grid)
}

fn lines(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|l| (*l).to_owned()).collect()
}

#[test]
fn a_table_with_no_fields_keeps_excels_room_for_one() {
    let (range, grid) = laid(|_| {});
    assert_eq!(range, "H3:J20");
    assert!(grid.iter().all(|line| line == "||"));
    // With a filter alone, the one cell under it.
    let (mut book, index) = book();
    book.arrange_pivot(index, |p| p.filters = vec![(0, None)]);
    book.refresh_pivot(index).unwrap();
    let pivot = &book.pivot_tables()[index];
    assert_eq!(pivot.range.to_string(), "H3");
    assert_eq!((pivot.header_rows, pivot.label_cols), (0, 0));
    let shown = |cell: &str| book.display(pivot.sheet, at(cell)).unwrap_or_default();
    assert_eq!(
        (shown("H1"), shown("I1")),
        ("Region".into(), "(All)".into())
    );
}

#[test]
fn value_fields_alone_are_one_line_of_summaries() {
    assert_eq!(
        laid(|p| p.data = vec![sum(3)]),
        ("H3:H4".to_owned(), lines(&["Sum of Qty", "28"]))
    );
    assert_eq!(
        laid(|p| p.data = vec![sum(3), sum(4)]),
        (
            "H3:I4".to_owned(),
            lines(&["Sum of Qty|Sum of Amount", "28|92"])
        )
    );
    // Down the side they are headed "Values", with no grand total.
    let down = |p: &mut PivotTable| {
        p.data = vec![sum(3), sum(4)];
        p.data_on_rows = true;
    };
    let grid = lines(&["Values|", "Sum of Qty|28", "Sum of Amount|92"]);
    assert_eq!(laid(down), ("H3:I5".to_owned(), grid.clone()));
    assert_eq!(
        laid(|p| {
            down(p);
            p.set_layout(PivotLayout::Outline);
        }),
        ("H3:I5".to_owned(), grid)
    );
    // The line is there without the grand totals too.
    assert_eq!(
        laid(|p| {
            p.data = vec![sum(3)];
            p.row_grand_totals = false;
            p.col_grand_totals = false;
        }),
        ("H3:H4".to_owned(), lines(&["Sum of Qty", "28"]))
    );
    // A filter over them.
    let (mut book, index) = book();
    book.arrange_pivot(index, |p| {
        p.filters = vec![(0, None)];
        p.data = vec![sum(3)];
    });
    book.refresh_pivot(index).unwrap();
    let pivot = &book.pivot_tables()[index];
    assert_eq!(pivot.range.to_string(), "H3:H4");
    assert_eq!((pivot.header_rows, pivot.label_cols), (1, 0));
}

#[test]
fn columns_without_rows_have_no_labels_but_one_value_fields_name() {
    assert_eq!(
        laid(|p| p.cols = vec![0]),
        (
            "H3:K4".to_owned(),
            lines(&["Column Labels|||", "East|North|South|Grand Total"])
        )
    );
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.row_grand_totals = false;
            p.col_grand_totals = false;
        }),
        (
            "H3:J4".to_owned(),
            lines(&["Column Labels||", "East|North|South"])
        )
    );
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.data = vec![sum(3)];
        }),
        (
            "H3:L5".to_owned(),
            lines(&[
                "|Column Labels|||",
                "|East|North|South|Grand Total",
                "Sum of Qty|7|16|5|28"
            ])
        )
    );
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.data = vec![sum(3)];
            p.set_layout(PivotLayout::Tabular);
        }),
        (
            "H3:L5".to_owned(),
            lines(&[
                "|Region|||",
                "|East|North|South|Grand Total",
                "Sum of Qty|7|16|5|28"
            ])
        )
    );
    // Two value fields under the regions, then over them.
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.data = vec![sum(3), sum(4)];
        }),
        (
            "H3:O6".to_owned(),
            lines(&[
                "Column Labels|||||||",
                "East||North||South||Total Sum of Qty|Total Sum of Amount",
                "Sum of Qty|Sum of Amount|Sum of Qty|Sum of Amount|Sum of Qty|Sum of Amount||",
                "7|42|16|37|5|13|28|92"
            ])
        )
    );
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.data = vec![sum(3), sum(4)];
            p.data_position = Some(0);
        }),
        (
            "H3:O6".to_owned(),
            lines(&[
                "Column Labels|||||||",
                "Sum of Qty|||Sum of Amount|||Total Sum of Qty|Total Sum of Amount",
                "East|North|South|East|North|South||",
                "7|16|5|42|37|13|28|92"
            ])
        )
    );
    // Values down the side under columns: a line each, headed "Values".
    assert_eq!(
        laid(|p| {
            p.cols = vec![0];
            p.data = vec![sum(3), sum(4)];
            p.data_on_rows = true;
        }),
        (
            "H3:L6".to_owned(),
            lines(&[
                "|Column Labels|||",
                "Values|East|North|South|Grand Total",
                "Sum of Qty|7|16|5|28",
                "Sum of Amount|42|37|13|92"
            ])
        )
    );
}

#[test]
fn rows_without_value_fields_are_labels_alone() {
    assert_eq!(
        laid(|p| p.rows = vec![0]),
        (
            "H3:H7".to_owned(),
            lines(&["Row Labels", "East", "North", "South", "Grand Total"])
        )
    );
    assert_eq!(
        laid(|p| {
            p.rows = vec![0];
            p.row_grand_totals = false;
            p.col_grand_totals = false;
        }),
        (
            "H3:H6".to_owned(),
            lines(&["Row Labels", "East", "North", "South"])
        )
    );
    assert_eq!(
        laid(|p| p.rows = vec![0, 1]),
        (
            "H3:H14".to_owned(),
            lines(&[
                "Row Labels",
                "East",
                "Apples",
                "Pears",
                "North",
                "Apples",
                "Figs",
                "Pears",
                "South",
                "Apples",
                "Figs",
                "Grand Total"
            ])
        )
    );
    assert_eq!(
        laid(|p| {
            p.rows = vec![0, 1];
            p.set_layout(PivotLayout::Tabular);
        }),
        (
            "H3:I14".to_owned(),
            lines(&[
                "Region|Product",
                "East|Apples",
                "|Pears",
                "East Total|",
                "North|Apples",
                "|Figs",
                "|Pears",
                "North Total|",
                "South|Apples",
                "|Figs",
                "South Total|",
                "Grand Total|"
            ])
        )
    );
    // With columns, the grid is there and empty.
    assert_eq!(
        laid(|p| {
            p.rows = vec![0];
            p.cols = vec![1];
        }),
        (
            "H3:L8".to_owned(),
            lines(&[
                "|Column Labels|||",
                "Row Labels|Apples|Figs|Pears|Grand Total",
                "East||||",
                "North||||",
                "South||||",
                "Grand Total||||"
            ])
        )
    );
}

#[test]
fn text_in_the_values_is_counted() {
    assert_eq!(
        laid(|p| {
            p.rows = vec![1];
            p.data = vec![DataField {
                field: 0,
                name: "Count of Region".to_owned(),
                function: Aggregate::Count,
                ..DataField::default()
            }];
        }),
        (
            "H3:I7".to_owned(),
            lines(&[
                "Row Labels|Count of Region",
                "Apples|3",
                "Figs|2",
                "Pears|2",
                "Grand Total|7"
            ])
        )
    );
}

#[test]
fn a_table_with_no_fields_has_excels_frame_until_one_comes() {
    use crate::{Border, BorderStyle, Color};
    let line = |rgb| {
        Some(Border {
            style: BorderStyle::Thin,
            color: Some(Color::rgb(rgb)),
        })
    };
    let (grey, white) = (line(0xABABAB), line(0xFFFFFF));
    let (mut book, index) = book();
    let sheet = book.first_sheet();
    let before = book.pivot_snapshot();
    book.refresh_pivot(index).unwrap();
    let of = |book: &Book, cell: &str| {
        let b = book.style_at(sheet, at(cell)).borders;
        [b.left, b.right, b.top, b.bottom]
    };
    assert_eq!(of(&book, "H3"), [grey, None, grey, None]);
    assert_eq!(of(&book, "I10"), [white, None, white, None]);
    assert_eq!(of(&book, "J20"), [white, grey, white, grey]);
    // Excel's default style paints its header only once there is one.
    let look = |book: &Book| book.pivot_look(sheet, at("H3")).unwrap();
    assert_eq!(look(&book), crate::StylePatch::default());
    // Emptied of nothing new, the frame is not laid twice.
    let layers = book.style_layers(sheet).len();
    book.refresh_pivot(index).unwrap();
    assert_eq!(book.style_layers(sheet).len(), layers);
    // A field on the table takes it away, and taken off brings it back.
    let framed = book.pivot_snapshot();
    book.arrange_pivot(index, |p| p.rows = vec![0]);
    book.refresh_pivot(index).unwrap();
    assert!(look(&book).fill.flatten().is_some());
    for cell in ["H3", "I10", "J20"] {
        assert_eq!(of(&book, cell), [None; 4], "{cell}");
    }
    book.restore_pivots(framed);
    assert_eq!(of(&book, "J20"), [white, grey, white, grey]);
    book.restore_pivots(before);
    assert_eq!(of(&book, "J20"), [None; 4]);
}
