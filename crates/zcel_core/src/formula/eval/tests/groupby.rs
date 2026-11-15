//! GROUPBY, PIVOTBY and PERCENTOF, on worked examples like those in
//! Excel's documentation: sales by year, by product and by category.

use super::super::{CellSource, evaluate_cell};
use super::{Cells, Eval, check, parse, show};
use crate::{Axis, Book, CellRange, CellRef, CellValue, LineEdit, SheetId, SortKey};

/// A1:D8: Year, Category, Product, Sales with a header row. "apple" in
/// row 5 groups with "Apple", text being compared ignoring case.
fn sales() -> Cells {
    let mut c = Cells::default();
    let rows: [(&str, &str, &str, &str); 8] = [
        ("Year", "Category", "Product", "Sales"),
        ("2022", "Fruit", "Apple", "10"),
        ("2023", "Fruit", "Banana", "20"),
        ("2022", "Veg", "Carrot", "5"),
        ("2023", "Fruit", "apple", "15"),
        ("2024", "Veg", "Carrot", "8"),
        ("2022", "Fruit", "Banana", "7"),
        ("2024", "Fruit", "Apple", "12"),
    ];
    for (r, row) in (0u32..).zip(rows) {
        for (col, text) in (0u32..).zip([row.0, row.1, row.2, row.3]) {
            let v = match text.parse::<f64>() {
                Ok(n) => CellValue::Number(n),
                Err(_) => CellValue::Text(text.into()),
            };
            c.0.insert((r, col), v);
        }
    }
    c
}

fn on_sales(src: &str) -> String {
    let expr = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
    let at = CellRef::new(0, 10);
    show(Eval::new(&sales(), SheetId(0), Some(at)).run(&expr))
}

fn check_sales(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(on_sales(src), *want, "{src:?}");
    }
}

#[test]
fn groupby_sums_by_one_field_with_a_grand_total() {
    check_sales(&[
        // Total sales by year (the first example in Excel's help).
        (
            "GROUPBY(A2:A8,D2:D8,SUM)",
            "{2022,22;2023,35;2024,20;Total,77}",
        ),
        // Sorted descending by sales (the second example).
        (
            "GROUPBY(C2:C8,D2:D8,SUM,,,-2)",
            "{Apple,37;Banana,27;Carrot,13;Total,77}",
        ),
        (
            "GROUPBY(C2:C8,D2:D8,SUM,,,2)",
            "{Carrot,13;Banana,27;Apple,37;Total,77}",
        ),
        (
            "GROUPBY(C2:C8,D2:D8,SUM,,,-1)",
            "{Carrot,13;Banana,27;Apple,37;Total,77}",
        ),
        ("GROUPBY(A2:A8,D2:D8,SUM,,0)", "{2022,22;2023,35;2024,20}"),
        (
            "GROUPBY(A2:A8,D2:D8,SUM,,-1)",
            "{Total,77;2022,22;2023,35;2024,20}",
        ),
    ]);
}

#[test]
fn groupby_field_headers() {
    check_sales(&[
        // Text over a number: taken for a header, kept out, not shown.
        (
            "GROUPBY(A1:A8,D1:D8,SUM)",
            "{2022,22;2023,35;2024,20;Total,77}",
        ),
        (
            "GROUPBY(A1:A8,D1:D8,SUM,3)",
            "{Year,Sales;2022,22;2023,35;2024,20;Total,77}",
        ),
        ("GROUPBY(A1:A8,D1:D8,SUM,1,0)", "{2022,22;2023,35;2024,20}"),
        (
            "GROUPBY(A2:A8,D2:D8,SUM,2,0)",
            "{Row Field 1,Value 1;2022,22;2023,35;2024,20}",
        ),
        // Detected headers are never shown, however many levels of groups
        // (Excel 365).
        (
            "GROUPBY(B1:C8,D1:D8,SUM)",
            "{Fruit,Apple,37;Fruit,Banana,27;Veg,Carrot,13;Total,,77}",
        ),
        (
            "GROUPBY(B1:C8,D1:D8,SUM,,2)",
            "{Fruit,Apple,37;Fruit,Banana,27;Fruit,,64;Veg,Carrot,13;Veg,,13;Grand Total,,77}",
        ),
        // 0 says the first row is data: "Sales" makes its own group.
        (
            "GROUPBY(D1:D8,D1:D8,COUNTA,0,0)",
            "{5,1;7,1;8,1;10,1;12,1;15,1;20,1;Sales,1}",
        ),
        ("GROUPBY(A1:A8,D1:D8,SUM,4)", "#VALUE!"),
    ]);
}

#[test]
fn groupby_subtotals_and_hierarchy() {
    check_sales(&[
        (
            "GROUPBY(B2:C8,D2:D8,SUM,,2)",
            "{Fruit,Apple,37;Fruit,Banana,27;Fruit,,64;Veg,Carrot,13;Veg,,13;Grand Total,,77}",
        ),
        (
            "GROUPBY(B2:C8,D2:D8,SUM,,-2)",
            "{Grand Total,,77;Fruit,,64;Fruit,Apple,37;Fruit,Banana,27;Veg,,13;Veg,Carrot,13}",
        ),
        // A value column sorts each level by its own totals.
        (
            "GROUPBY(B2:C8,D2:D8,SUM,,0,3)",
            "{Veg,Carrot,13;Fruit,Banana,27;Fruit,Apple,37}",
        ),
        (
            "GROUPBY(B2:C8,D2:D8,SUM,,0,{-1,-2})",
            "{Veg,Carrot,13;Fruit,Banana,27;Fruit,Apple,37}",
        ),
        // Subtotals need a second field column.
        ("GROUPBY(A2:A8,D2:D8,SUM,,2)", "#VALUE!"),
        ("GROUPBY(B2:C8,D2:D8,SUM,,3)", "#VALUE!"),
    ]);
}

#[test]
fn groupby_field_relationship_table_sorts_each_column_on_its_own() {
    check_sales(&[
        (
            "GROUPBY(HSTACK(C2:C8,A2:A8),D2:D8,SUM,,0,2)",
            "{Apple,2022,10;Apple,2023,15;Apple,2024,12;Banana,2022,7;Banana,2023,20;\
             Carrot,2022,5;Carrot,2024,8}",
        ),
        (
            "GROUPBY(HSTACK(C2:C8,A2:A8),D2:D8,SUM,,0,2,,1)",
            "{Apple,2022,10;Banana,2022,7;Carrot,2022,5;Apple,2023,15;Banana,2023,20;\
             Apple,2024,12;Carrot,2024,8}",
        ),
        (
            "GROUPBY(HSTACK(C2:C8,A2:A8),D2:D8,SUM,,1,-3,,1)",
            "{Banana,2023,20;Apple,2023,15;Apple,2024,12;Apple,2022,10;Carrot,2024,8;\
             Banana,2022,7;Carrot,2022,5;Total,,77}",
        ),
        ("GROUPBY(B2:C8,D2:D8,SUM,,2,,,1)", "#VALUE!"),
        ("GROUPBY(B2:C8,D2:D8,SUM,,,,,2)", "#VALUE!"),
    ]);
}

#[test]
fn groupby_filter() {
    check_sales(&[
        (
            "GROUPBY(A2:A8,D2:D8,SUM,,,,B2:B8=\"Fruit\")",
            "{2022,17;2023,35;2024,12;Total,64}",
        ),
        (
            "GROUPBY(A1:A8,D1:D8,SUM,3,0,,B1:B8<>\"Fruit\")",
            "{Year,Sales;2022,5;2024,8}",
        ),
        ("GROUPBY(A2:A8,D2:D8,SUM,,,,B2:B8=\"Nuts\")", "#CALC!"),
        ("GROUPBY(A2:A8,D2:D8,SUM,,,,B2:B7=\"Fruit\")", "#VALUE!"),
    ]);
}

#[test]
fn groupby_eta_lambdas() {
    check_sales(&[
        ("GROUPBY(B2:B8,D2:D8,AVERAGE,,0)", "{Fruit,12.8;Veg,6.5}"),
        ("GROUPBY(B2:B8,D2:D8,COUNT,,0)", "{Fruit,5;Veg,2}"),
        ("GROUPBY(B2:B8,C2:C8,COUNTA,,0)", "{Fruit,5;Veg,2}"),
        ("GROUPBY(B2:B8,D2:D8,MAX,,0)", "{Fruit,20;Veg,8}"),
        ("GROUPBY(B2:B8,D2:D8,MIN,,0)", "{Fruit,7;Veg,5}"),
        ("GROUPBY(B2:B8,D2:D8,MEDIAN,,0)", "{Fruit,12;Veg,6.5}"),
        ("GROUPBY(B2:B8,D2:D8,PRODUCT,,0)", "{Fruit,252000;Veg,40}"),
        ("GROUPBY(B2:B8,D2:D8,VAR.S,,0)", "{Fruit,24.7;Veg,4.5}"),
        (
            "DROP(GROUPBY(B2:B8,D2:D8,STDEV.S,,0),0,1)=SQRT({24.7;4.5})",
            "{TRUE;TRUE}",
        ),
        (
            "GROUPBY(B2:B8,C2:C8,CONCAT,,0)",
            "{Fruit,AppleBananaappleBananaApple;Veg,CarrotCarrot}",
        ),
        (
            "GROUPBY(A2:A8,C2:C8,ARRAYTOTEXT)",
            "{2022,Apple, Carrot, Banana;2023,Banana, apple;2024,Carrot, Apple;\
             Total,Apple, Banana, Carrot, apple, Carrot, Banana, Apple}",
        ),
        (
            "ROUND(DROP(GROUPBY(A2:A8,D2:D8,PERCENTOF),0,1)*77,9)",
            "{22;35;20;77}",
        ),
    ]);
}

#[test]
fn groupby_percentof_and_custom_lambdas() {
    check(&[
        (
            "GROUPBY({\"a\";\"b\";\"a\"},{1;2;1},PERCENTOF)",
            "{a,0.5;b,0.5;Total,1}",
        ),
        (
            "GROUPBY({\"a\";\"b\";\"a\"},{1;2;1},LAMBDA(s,t,SUM(s)/SUM(t)))",
            "{a,0.5;b,0.5;Total,1}",
        ),
        (
            "GROUPBY({\"a\";\"b\";\"a\"},{1;5;4},LAMBDA(x,MAX(x)-MIN(x)),,0)",
            "{a,3;b,0}",
        ),
        (
            "GROUPBY({\"a\";\"b\"},{1;2},LAMBDA(x,{1,2}),,0)",
            "{a,#CALC!;b,#CALC!}",
        ),
        ("GROUPBY({\"a\";\"a\"},{1;#N/A},SUM,,0)", "{a,#N/A}"),
        ("GROUPBY({\"a\";\"b\"},{1;#N/A},SUM,,0)", "{a,1;b,#N/A}"),
        ("GROUPBY({\"a\";\"b\"},{1;2},5)", "#VALUE!"),
        ("GROUPBY({\"a\";\"b\"},{1;2;3},SUM)", "#VALUE!"),
        ("GROUPBY({\"a\";\"b\"},{1;2},SUM,,,0)", "#VALUE!"),
        ("GROUPBY({\"a\";\"b\"},{1;2},SUM,,,3)", "#VALUE!"),
        ("GROUPBY({\"a\";\"b\"},{1;2},SUM,,,{1,2})", "#VALUE!"),
        ("PERCENTOF({1,2},{1,2,3,4})", "0.3"),
        ("PERCENTOF(1,{0,0})", "#DIV/0!"),
        ("PERCENTOF({1,#N/A},5)", "#N/A"),
    ]);
}

#[test]
fn groupby_several_values_and_functions() {
    check_sales(&[
        (
            "GROUPBY(B2:B8,D2:D8,HSTACK(SUM,COUNT))",
            "{,SUM,COUNT;Fruit,64,5;Veg,13,2;Total,77,7}",
        ),
        (
            "GROUPBY(B2:B8,D2:D8,VSTACK(HSTACK(SUM,COUNT),{\"Sales\",\"Orders\"}),,0)",
            "{,Sales,Orders;Fruit,64,5;Veg,13,2}",
        ),
        // Labels, then the field headers below them.
        (
            "GROUPBY(B1:B8,D1:D8,VSTACK(HSTACK(SUM,COUNT),{\"Sales\",\"Orders\"}),3,0)",
            "{,Sales,Orders;Category,Sales,Sales;Fruit,64,5;Veg,13,2}",
        ),
        // A column of functions puts each in a row of its own.
        (
            "GROUPBY(B2:B8,D2:D8,VSTACK(SUM,MAX),,0)",
            "{Fruit,SUM,64;Fruit,MAX,20;Veg,SUM,13;Veg,MAX,8}",
        ),
        (
            "GROUPBY(B2:B8,HSTACK(D2:D8,A2:A8),MAX,,0)",
            "{Fruit,20,2024;Veg,8,2024}",
        ),
        (
            "GROUPBY(B1:B8,HSTACK(D1:D8,A1:A8),MIN,3,0)",
            "{Category,Sales,Year;Fruit,7,2022;Veg,5,2022}",
        ),
        (
            "GROUPBY(B2:B8,D2:D8,VSTACK(HSTACK(SUM,COUNT),HSTACK(MAX,MIN)))",
            "#VALUE!",
        ),
        (
            "GROUPBY(B2:B8,D2:D8,VSTACK(HSTACK(SUM,COUNT),{\"Sales\",1,2}))",
            "#VALUE!",
        ),
    ]);
}

#[test]
fn pivotby_sales_by_product_and_year() {
    check_sales(&[
        (
            "PIVOTBY(C2:C8,A2:A8,D2:D8,SUM)",
            "{,2022,2023,2024,Total;Apple,10,15,12,37;Banana,7,20,,27;Carrot,5,,8,13;\
             Total,22,35,20,77}",
        ),
        // Rows by their totals, columns descending.
        (
            "PIVOTBY(C2:C8,A2:A8,D2:D8,SUM,,0,2,0,-1)",
            "{,2024,2023,2022;Carrot,8,,5;Banana,,20,7;Apple,12,15,10}",
        ),
        // Columns by their totals.
        (
            "PIVOTBY(C2:C8,A2:A8,D2:D8,SUM,,0,,-1,2)",
            "{,Total,2024,2022,2023;Apple,37,12,10,15;Banana,27,,7,20;Carrot,13,8,5,}",
        ),
        (
            "PIVOTBY(C1:C8,A1:A8,D1:D8,SUM,3,0,,0)",
            "{,Year,,;,2022,2023,2024;Product,Sales,Sales,Sales;Apple,10,15,12;Banana,7,20,;\
             Carrot,5,,8}",
        ),
        (
            "PIVOTBY(C2:C8,A2:A8,D2:D8,SUM,,0,,0,,B2:B8=\"Veg\")",
            "{,2022,2024;Carrot,5,8}",
        ),
        (
            "PIVOTBY(C2:C8,A2:A8,D2:D8,HSTACK(SUM,COUNT),,0,,0)",
            "{,2022,2022,2023,2023,2024,2024;,SUM,COUNT,SUM,COUNT,SUM,COUNT;\
             Apple,10,1,15,1,12,1;Banana,7,1,20,1,,;Carrot,5,1,,,8,1}",
        ),
        // No column fields: one column of values.
        (
            "PIVOTBY(C2:C8,,D2:D8,SUM,,0)",
            "{Apple,37;Banana,27;Carrot,13}",
        ),
        ("PIVOTBY(C2:C8,A2:A7,D2:D8,SUM)", "#VALUE!"),
        ("PIVOTBY(C2:C8,A2:A8,D2:D8,SUM,,,,2)", "#VALUE!"),
    ]);
}

#[test]
fn pivotby_column_subtotals() {
    check(&[(
        "PIVOTBY({\"p\";\"p\";\"p\";\"q\"},HSTACK({\"A\";\"A\";\"B\";\"A\"},\
         {\"a1\";\"a2\";\"b1\";\"a1\"}),{1;3;4;4},SUM,,,,2)",
        "{,A,A,A,B,B,Grand Total;,a1,a2,,b1,,;p,1,3,4,4,4,8;q,4,,4,,,4;Total,5,3,8,4,4,12}",
    )]);
}

#[test]
fn pivotby_relative_to() {
    let rows = "{\"x\";\"x\";\"y\";\"y\"}";
    let cols = "{\"p\";\"q\";\"p\";\"q\"}";
    let case = |values: &str, relative: &str| {
        format!("PIVOTBY({rows},{cols},{values},PERCENTOF,,0,,0,,,{relative})")
    };
    let cases = [
        // Column totals, the default.
        (case("{1;3;1;1}", ""), "{,p,q;x,0.5,0.75;y,0.5,0.25}"),
        (case("{1;3;1;1}", "0"), "{,p,q;x,0.5,0.75;y,0.5,0.25}"),
        (case("{1;3;1;1}", "1"), "{,p,q;x,0.25,0.75;y,0.5,0.5}"),
        (case("{1;1;1;1}", "2"), "{,p,q;x,0.25,0.25;y,0.25,0.25}"),
        (case("{1;1;1;1}", "5"), "#VALUE!"),
        (
            format!("PIVOTBY({rows},{cols},{{1;3;1;1}},PERCENTOF)"),
            "{,p,q,Total;x,0.5,0.75,0.666666666666667;y,0.5,0.25,0.333333333333333;\
             Total,1,1,1}",
        ),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    check(&cases);
    // Parent totals: the group one level up on the same axis.
    let fields = "HSTACK({\"A\";\"A\";\"B\";\"A\"},{\"a1\";\"a2\";\"b1\";\"a1\"})";
    let pq = "{\"p\";\"p\";\"p\";\"q\"}";
    check(&[
        (
            format!("PIVOTBY({fields},{pq},{{1;3;4;4}},PERCENTOF,,0,,0,,,4)").as_str(),
            "{,,p,q;A,a1,0.25,1;A,a2,0.75,;B,b1,1,}",
        ),
        (
            format!("PIVOTBY({pq},{fields},{{1;3;4;4}},PERCENTOF,,0,,0,,,3)").as_str(),
            "{,A,A,B;,a1,a2,b1;p,0.25,0.75,1;q,1,,}",
        ),
    ]);
}

/// Subtotals on either axis, below or above what they total, with headers.
#[test]
fn pivotby_row_and_column_subtotals_above_and_below() {
    check_sales(&[
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,2)"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,10,15,12,37;Fruit,Banana,7,20,,27;Fruit,,17,35,12,64;Veg,Carrot,5,,8,13;Veg,,5,,8,13;Grand Total,,22,35,20,77}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,-2,,-1)"#,
            r#"{,,Total,2022,2023,2024;Grand Total,,77,22,35,20;Fruit,,64,17,35,12;Fruit,Apple,37,10,15,12;Fruit,Banana,27,7,20,;Veg,,13,5,,8;Veg,Carrot,13,5,,8}"#,
        ),
        (
            r#"PIVOTBY(A2:A8,B2:C8,D2:D8,SUM,,1,,2)"#,
            r#"{,Fruit,Fruit,Fruit,Veg,Veg,Grand Total;,Apple,Banana,,Carrot,,;2022,10,7,17,5,5,22;2023,15,20,35,,,35;2024,12,,12,8,8,20;Total,37,27,64,13,13,77}"#,
        ),
        (
            r#"PIVOTBY(A2:A8,B2:C8,D2:D8,SUM,,-1,,-2)"#,
            r#"{,Grand Total,Fruit,Fruit,Fruit,Veg,Veg;,,,Apple,Banana,,Carrot;Total,77,64,37,27,13,13;2022,22,17,10,7,5,5;2023,35,35,15,20,,;2024,20,12,12,,8,8}"#,
        ),
        (
            r#"PIVOTBY(B1:C8,A1:A8,D1:D8,SUM,3,2,,1)"#,
            r#"{,,Year,,,;,,2022,2023,2024,Total;Category,Product,Sales,Sales,Sales,Sales;Fruit,Apple,10,15,12,37;Fruit,Banana,7,20,,27;Fruit,,17,35,12,64;Veg,Carrot,5,,8,13;Veg,,5,,8,13;Grand Total,,22,35,20,77}"#,
        ),
    ]);
}

/// Field and value sorts on both axes, each level sorted within its parent.
#[test]
fn pivotby_sorts_with_subtotals() {
    check_sales(&[
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,2,-3,1,-2)"#,
            r#"{,,2023,2022,2024,Total;Fruit,Apple,15,10,12,37;Fruit,Banana,20,7,,27;Fruit,,35,17,12,64;Veg,Carrot,,5,8,13;Veg,,,5,8,13;Grand Total,,35,22,20,77}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,2,{-1,2},1,-1)"#,
            r#"{,,2024,2023,2022,Total;Veg,Carrot,8,,5,13;Veg,,8,,5,13;Fruit,Apple,12,15,10,37;Fruit,Banana,,20,7,27;Fruit,,12,35,17,64;Grand Total,,20,35,22,77}"#,
        ),
    ]);
}

/// Rows filtered out leave the subtotals and totals too.
#[test]
fn pivotby_filter_with_subtotals() {
    check_sales(&[
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,2,,1,,D2:D8>6)"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,10,15,12,37;Fruit,Banana,7,20,,27;Fruit,,17,35,12,64;Veg,Carrot,,,8,8;Veg,,,,8,8;Grand Total,,17,35,20,72}"#,
        ),
        (
            r#"PIVOTBY(A2:A8,B2:C8,D2:D8,SUM,,1,,2,,A2:A8<>2023)"#,
            r#"{,Fruit,Fruit,Fruit,Veg,Veg,Grand Total;,Apple,Banana,,Carrot,,;2022,10,7,17,5,5,22;2024,12,,12,8,8,20;Total,22,7,29,13,13,42}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,SUM,,2,-3,1,,B2:B8="Fruit")"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,10,15,12,37;Fruit,Banana,7,20,,27;Fruit,,17,35,12,64;Grand Total,,17,35,12,64}"#,
        ),
    ]);
}

/// CONCAT, ARRAYTOTEXT and LAMBDAs get each cell's values in the data's order, totals included.
#[test]
fn pivotby_aggregators_see_members_in_data_order() {
    check_sales(&[
        (
            r#"PIVOTBY(B2:B8,A2:A8,C2:C8,ARRAYTOTEXT)"#,
            r#"{,2022,2023,2024,Total;Fruit,Apple, Banana,Banana, apple,Apple,Apple, Banana, apple, Banana, Apple;Veg,Carrot,,Carrot,Carrot, Carrot;Total,Apple, Carrot, Banana,Banana, apple,Carrot, Apple,Apple, Banana, Carrot, apple, Carrot, Banana, Apple}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,C2:C8,CONCAT,,2,,1)"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,Apple,apple,Apple,AppleappleApple;Fruit,Banana,Banana,Banana,,BananaBanana;Fruit,,AppleBanana,Bananaapple,Apple,AppleBananaappleBananaApple;Veg,Carrot,Carrot,,Carrot,CarrotCarrot;Veg,,Carrot,,Carrot,CarrotCarrot;Grand Total,,AppleCarrotBanana,Bananaapple,CarrotApple,AppleBananaCarrotappleCarrotBananaApple}"#,
        ),
        (
            r#"PIVOTBY(A2:A8,B2:C8,D2:D8,LAMBDA(x,TEXTJOIN("-",,x)),,1,,2)"#,
            r#"{,Fruit,Fruit,Fruit,Veg,Veg,Grand Total;,Apple,Banana,,Carrot,,;2022,10,7,10-7,5,5,10-5-7;2023,15,20,20-15,,,20-15;2024,12,,12,8,8,8-12;Total,10-15-12,20-7,10-20-15-7-12,5-8,5-8,10-20-5-15-8-7-12}"#,
        ),
        // Several value columns: Excel leaves the Total columns empty.
        (
            r#"PIVOTBY(B2:B8,A2:A8,HSTACK(D2:D8,C2:C8),VSTACK(COUNTA,CONCAT),,1,,1)"#,
            r#"{,,2022,2022,2023,2023,2024,2024,Total,Total;Fruit,COUNTA,2,2,2,2,1,1,,;Fruit,CONCAT,107,AppleBanana,2015,Bananaapple,12,Apple,,;Veg,COUNTA,1,1,,,1,1,,;Veg,CONCAT,5,Carrot,,,8,Carrot,,;Total,COUNTA,3,3,2,2,2,2,,;Total,CONCAT,1057,AppleCarrotBanana,2015,Bananaapple,812,CarrotApple,,}"#,
        ),
    ]);
}

/// What a two-argument function gets as its second argument, for every kind of cell.
#[test]
fn pivotby_relative_to_with_subtotals_and_totals() {
    check_sales(&[
        (
            r#"PIVOTBY(B2:B8,A2:A8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,1,,1)"#,
            r#"{,2022,2023,2024,Total;Fruit,10-7/10-5-7,20-15/20-15,12/8-12,10-20-15-7-12/10-20-5-15-8-7-12;Veg,5/10-5-7,,8/8-12,5-8/10-20-5-15-8-7-12;Total,10-5-7/10-5-7,20-15/20-15,8-12/8-12,10-20-5-15-8-7-12/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"PIVOTBY(B2:B8,A2:A8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,1,,1,,,1)"#,
            r#"{,2022,2023,2024,Total;Fruit,10-7/10-20-15-7-12,20-15/10-20-15-7-12,12/10-20-15-7-12,10-20-15-7-12/10-20-15-7-12;Veg,5/5-8,,8/5-8,5-8/5-8;Total,10-5-7/10-20-5-15-8-7-12,20-15/10-20-5-15-8-7-12,8-12/10-20-5-15-8-7-12,10-20-5-15-8-7-12/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"PIVOTBY(B2:B8,A2:A8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,1,,1,,,2)"#,
            r#"{,2022,2023,2024,Total;Fruit,10-7/10-20-5-15-8-7-12,20-15/10-20-5-15-8-7-12,12/10-20-5-15-8-7-12,10-20-15-7-12/10-20-5-15-8-7-12;Veg,5/10-20-5-15-8-7-12,,8/10-20-5-15-8-7-12,5-8/10-20-5-15-8-7-12;Total,10-5-7/10-20-5-15-8-7-12,20-15/10-20-5-15-8-7-12,8-12/10-20-5-15-8-7-12,10-20-5-15-8-7-12/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,2,,1,,,4)"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,10/10-7,15/20-15,12/12,10-15-12/10-20-15-7-12;Fruit,Banana,7/10-7,20/20-15,,20-7/10-20-15-7-12;Fruit,,10-7/10-5-7,20-15/20-15,12/8-12,10-20-15-7-12/10-20-5-15-8-7-12;Veg,Carrot,5/5,,8/8,5-8/5-8;Veg,,5/10-5-7,,8/8-12,5-8/10-20-5-15-8-7-12;Grand Total,,10-5-7/10-5-7,20-15/20-15,8-12/8-12,10-20-5-15-8-7-12/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"PIVOTBY(A2:A8,B2:C8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,1,,2,,,3)"#,
            r#"{,Fruit,Fruit,Fruit,Veg,Veg,Grand Total;,Apple,Banana,,Carrot,,;2022,10/10-7,7/10-7,10-7/10-5-7,5/5,5/10-5-7,10-5-7/10-5-7;2023,15/20-15,20/20-15,20-15/20-15,,,20-15/20-15;2024,12/12,,12/8-12,8/8,8/8-12,8-12/8-12;Total,10-15-12/10-20-15-7-12,20-7/10-20-15-7-12,10-20-15-7-12/10-20-5-15-8-7-12,5-8/5-8,5-8/10-20-5-15-8-7-12,10-20-5-15-8-7-12/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,PERCENTOF,,2,,1,,,4)"#,
            r#"{,,2022,2023,2024,Total;Fruit,Apple,0.588235294117647,0.428571428571429,1,0.578125;Fruit,Banana,0.411764705882353,0.571428571428571,,0.421875;Fruit,,0.772727272727273,1,0.6,0.831168831168831;Veg,Carrot,1,,1,1;Veg,,0.227272727272727,,0.4,0.168831168831169;Grand Total,,1,1,1,1}"#,
        ),
        (
            r#"PIVOTBY(B2:C8,A2:A8,D2:D8,HSTACK(SUM,PERCENTOF),,2,,1)"#,
            r#"{,,2022,2022,2023,2023,2024,2024,Total,Total;,,SUM,PERCENTOF,SUM,PERCENTOF,SUM,PERCENTOF,SUM,PERCENTOF;Fruit,Apple,10,0.454545454545455,15,0.428571428571429,12,0.6,37,0.480519480519481;Fruit,Banana,7,0.318181818181818,20,0.571428571428571,,,27,0.350649350649351;Fruit,,17,0.772727272727273,35,1,12,0.6,64,0.831168831168831;Veg,Carrot,5,0.227272727272727,,,8,0.4,13,0.168831168831169;Veg,,5,0.227272727272727,,,8,0.4,13,0.168831168831169;Grand Total,,22,1,35,1,20,1,77,1}"#,
        ),
    ]);
}

/// GROUPBY's subtotals with several values and functions, filters and table layout.
#[test]
fn groupby_subtotals_with_ordered_aggregators() {
    check_sales(&[
        (
            r#"GROUPBY(B2:C8,HSTACK(D2:D8,C2:C8),HSTACK(SUM,CONCAT),,2,-3)"#,
            r#"{,,SUM,CONCAT,SUM,CONCAT;Fruit,Apple,37,101512,0,AppleappleApple;Fruit,Banana,27,207,0,BananaBanana;Fruit,,64,102015712,0,AppleBananaappleBananaApple;Veg,Carrot,13,58,0,CarrotCarrot;Veg,,13,58,0,CarrotCarrot;Grand Total,,77,10205158712,0,AppleBananaCarrotappleCarrotBananaApple}"#,
        ),
        (
            r#"GROUPBY(B2:C8,D2:D8,LAMBDA(x,t,TEXTJOIN("-",,x)&"/"&TEXTJOIN("-",,t)),,-2)"#,
            r#"{Grand Total,,10-20-5-15-8-7-12/10-20-5-15-8-7-12;Fruit,,10-20-15-7-12/10-20-5-15-8-7-12;Fruit,Apple,10-15-12/10-20-5-15-8-7-12;Fruit,Banana,20-7/10-20-5-15-8-7-12;Veg,,5-8/10-20-5-15-8-7-12;Veg,Carrot,5-8/10-20-5-15-8-7-12}"#,
        ),
        (
            r#"GROUPBY(HSTACK(C2:C8,A2:A8),C2:C8,CONCAT,,1,{2,-1},D2:D8<>15,1)"#,
            r#"{Carrot,2022,Carrot;Banana,2022,Banana;Apple,2022,Apple;Banana,2023,Banana;Carrot,2024,Carrot;Apple,2024,Apple;Total,,AppleBananaCarrotCarrotBananaApple}"#,
        ),
    ]);
}

/// PIVOTBY with two levels of fields on each axis, subtotals and totals,
/// checked cell by cell against groups worked out here: each cell's
/// values, and those it is relative to, in the data's order.
#[test]
fn pivotby_two_levels_each_way_against_a_brute_force() {
    const N: u32 = 120;
    // Row fields A and B, column fields C and D, values E.
    let field = |r: u32, col: u32| -> u32 {
        match col {
            0 => (r * 7) % 4,
            1 => (r * 5) % 3,
            2 => (r * 11) % 3,
            _ => r % 4,
        }
    };
    let mut cells = Cells::default();
    for r in 0..N {
        for col in 0..4 {
            cells
                .0
                .insert((r, col), CellValue::Number(f64::from(field(r, col))));
        }
        cells.0.insert((r, 4), CellValue::Number(f64::from(r + 1)));
    }
    // The groups of one axis in output order: each level's keys sorted,
    // subtotals below, the grand total last.
    let items = |first: u32| -> Vec<Vec<u32>> {
        let mut out = Vec::new();
        let mut outer: Vec<u32> = (0..N).map(|r| field(r, first)).collect();
        outer.sort_unstable();
        outer.dedup();
        for a in outer {
            let mut inner: Vec<u32> = (0..N)
                .filter(|&r| field(r, first) == a)
                .map(|r| field(r, first + 1))
                .collect();
            inner.sort_unstable();
            inner.dedup();
            out.extend(inner.into_iter().map(|b| vec![a, b]));
            out.push(vec![a]);
        }
        out.push(Vec::new());
        out
    };
    let (row_items, col_items) = (items(0), items(2));
    let within = |r: u32, keys: &[u32], first: u32| {
        (0u32..).zip(keys).all(|(j, &k)| field(r, first + j) == k)
    };
    let joined = |rows: &[&[u32]; 2]| -> String {
        (0..N)
            .filter(|&r| within(r, rows[0], 0) && within(r, rows[1], 2))
            .map(|r| (r + 1).to_string())
            .collect::<Vec<_>>()
            .join("-")
    };
    let parent = |keys: &[u32]| keys[..keys.len().saturating_sub(1)].to_vec();
    let label = |keys: &[u32], j: usize| match keys.get(j) {
        Some(k) => k.to_string(),
        None if keys.is_empty() && j == 0 => "Grand Total".to_owned(),
        None => String::new(),
    };
    for relative in 0..=4 {
        let mut lines = Vec::new();
        for level in 0..2 {
            let mut line = vec![String::new(); 2];
            line.extend(col_items.iter().map(|c| label(c, level)));
            lines.push(line.join(","));
        }
        for row in &row_items {
            let mut line = vec![label(row, 0), label(row, 1)];
            for col in &col_items {
                let members = joined(&[row, col]);
                if members.is_empty() {
                    line.push(String::new());
                    continue;
                }
                let (row_parent, col_parent) = (parent(row), parent(col));
                let total = match relative {
                    0 => joined(&[&[], col]),
                    1 => joined(&[row, &[]]),
                    2 => joined(&[&[], &[]]),
                    3 => joined(&[row, &col_parent]),
                    _ => joined(&[&row_parent, col]),
                };
                line.push(format!("{members}/{total}"));
            }
            lines.push(line.join(","));
        }
        let want = format!("{{{}}}", lines.join(";"));
        let src = format!(
            "PIVOTBY(A1:B{N},C1:D{N},E1:E{N},\
             LAMBDA(x,t,TEXTJOIN(\"-\",,x)&\"/\"&TEXTJOIN(\"-\",,t)),0,2,,2,,,{relative})"
        );
        let expr = parse(&src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        let got = show(Eval::new(&cells, SheetId(0), Some(CellRef::new(0, 20))).run(&expr));
        assert_eq!(got, want, "{src}");
    }
}

/// What Excel 365 does with empty cells, checked against it (the
/// excel-oracle fixture in zcel_io): an empty field cell's group is
/// labelled 0 and sorts after text; a text result from values with an
/// empty cell makes the whole formula #VALUE!.
#[test]
fn groupby_empty_cells() {
    let mut cells = sales();
    // C9 empty: a Veg row with no product.
    cells.0.insert((8, 0), CellValue::Number(2023.));
    cells.0.insert((8, 1), CellValue::Text("Veg".into()));
    cells.0.insert((8, 3), CellValue::Number(4.));
    let run = |src: &str| {
        let expr = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        show(Eval::new(&cells, SheetId(0), Some(CellRef::new(0, 10))).run(&expr))
    };
    for (src, want) in [
        (
            "GROUPBY(C2:C9,D2:D9,SUM)",
            "{Apple,37;Banana,27;Carrot,13;0,4;Total,81}",
        ),
        (
            "GROUPBY(B2:C9,D2:D9,SUM,,2)",
            "{Fruit,Apple,37;Fruit,Banana,27;Fruit,,64;Veg,Carrot,13;Veg,0,4;Veg,,17;\
             Grand Total,,81}",
        ),
        ("GROUPBY(A2:A9,C2:C9,ARRAYTOTEXT)", "#VALUE!"),
        ("GROUPBY(B2:B9,C2:C9,CONCAT)", "#VALUE!"),
        (
            "GROUPBY(A2:A9,C2:C9,LAMBDA(x,TEXTJOIN(\"-\",,x)))",
            "#VALUE!",
        ),
        // Without the empty cell, text results are fine.
        (
            "GROUPBY(B2:B8,C2:C8,CONCAT,,0)",
            "{Fruit,AppleBananaappleBananaApple;Veg,CarrotCarrot}",
        ),
    ] {
        assert_eq!(run(src), want, "{src}");
    }
}

#[test]
fn groupby_header_row_taken_as_data() {
    check_sales(&[
        // "Sales" is a group's only value: SUM skips text, as over a range.
        (
            "GROUPBY(A1:A8,D1:D8,SUM,2)",
            "{Row Field 1,Value 1;2022,22;2023,35;2024,20;Year,0;Total,77}",
        ),
        (
            "PIVOTBY(C1:C8,A1:A8,D1:D8,SUM,0,0,,0)",
            "{,2022,2023,2024,Year;Apple,10,15,12,;Banana,7,20,,;Carrot,5,,8,;Product,,,,0}",
        ),
    ]);
}

#[test]
fn pivotby_several_value_columns_leave_total_columns_empty() {
    check_sales(&[
        (
            "PIVOTBY(B2:B8,A2:A8,HSTACK(D2:D8,A2:A8),SUM,,0)",
            "{,2022,2022,2023,2023,2024,2024,Total,Total;\
             Fruit,17,4044,35,4046,12,2024,,;Veg,5,2022,,,8,2024,,}",
        ),
        // Several functions over one value column fill them.
        (
            "PIVOTBY(B2:B8,A2:A8,D2:D8,HSTACK(SUM,COUNT),,0)",
            "{,2022,2022,2023,2023,2024,2024,Total,Total;,SUM,COUNT,SUM,COUNT,SUM,COUNT,SUM,COUNT;\
             Fruit,17,2,35,2,12,1,64,5;Veg,5,1,,,8,1,13,2}",
        ),
    ]);
}

/// A book seen without its lookup cache, so every GROUPBY and PIVOTBY
/// groups its rows afresh.
struct Uncached<'a>(&'a Book);

impl CellSource for Uncached<'_> {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.0.value(sheet, at)
    }
    fn for_each_cell(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    ) {
        self.0.for_each_cell(sheet, range, f);
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Rows of data in the random books, under a header row.
const ROWS: u32 = 120;

const TEXT_KEYS: &[&str] = &["a", "A", "b", "B", "c", "", "x y", "1", "TRUE"];
const NUMBER_KEYS: &[&str] = &["1", "2", "2", "3", "", "-0", "0", "x", "#N/A"];
const VALUES: &[&str] = &["1", "2.5", "-3", "10", "", "", "t", "TRUE"];
const FLAGS: &[&str] = &["1", "0", "TRUE", "FALSE", "1"];

/// The formulas checked, each in a block of columns of its own from H.
fn group_formulas() -> Vec<String> {
    let end = ROWS + 1;
    let (a, ab, b, c, d) = (
        format!("$A$2:$A${end}"),
        format!("$A$2:$B${end}"),
        format!("$B$2:$B${end}"),
        format!("$C$2:$C${end}"),
        format!("$D$2:$D${end}"),
    );
    let (ah, ch) = (format!("$A$1:$A${end}"), format!("$C$1:$C${end}"));
    [
        format!("GROUPBY({a},{c},SUM)"),
        format!("GROUPBY({a},{c},COUNT,,,-2)"),
        format!("GROUPBY({ab},{c},SUM,,2)"),
        format!("GROUPBY({ab},{c},MAX,0,0,,,1)"),
        format!("GROUPBY({a},{c},SUM,,,,{d}=1)"),
        format!("GROUPBY({ah},{ch},SUM,3)"),
        format!("GROUPBY({a},{c},SUM,,,$F$1)"),
        format!("PIVOTBY({a},{b},{c},SUM)"),
        format!("PIVOTBY({b},{a},{c},COUNTA,,,,,-1)"),
        format!("PIVOTBY({a},{b},{c},SUM,,,,,,{d})"),
    ]
    .into_iter()
    .map(|f| format!("={f}"))
    .collect()
}

fn group_book(rng: &mut Rng) -> (Book, SheetId, Vec<CellRef>) {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut edits = Vec::new();
    for (c, name) in ["Key", "Number", "Value", "Flag"].iter().enumerate() {
        edits.push((s, CellRef::new(0, c as u32), (*name).to_owned()));
    }
    for r in 1..=ROWS {
        edits.push((s, CellRef::new(r, 0), rng.pick(TEXT_KEYS).to_owned()));
        edits.push((s, CellRef::new(r, 1), rng.pick(NUMBER_KEYS).to_owned()));
        edits.push((s, CellRef::new(r, 2), rng.pick(VALUES).to_owned()));
        edits.push((s, CellRef::new(r, 3), rng.pick(FLAGS).to_owned()));
    }
    edits.push((s, CellRef::new(0, 5), "1".to_owned()));
    let mut checked = Vec::new();
    for (i, f) in group_formulas().into_iter().enumerate() {
        let at = CellRef::new(0, 7 + 30 * i as u32);
        edits.push((s, at, f));
        checked.push(at);
    }
    book.apply(&edits);
    (book, s, checked)
}

/// Every checked formula spills what grouping afresh gives.
fn assert_grouped_afresh(book: &Book, sheet: SheetId, checked: &[CellRef], when: &str) {
    for &at in checked {
        let input = book.input(sheet, at).expect("a formula");
        let expr = parse(&input[1..]).unwrap();
        let want = evaluate_cell(&expr, &Uncached(book), sheet, at);
        let (rows, cols, values) = match &want.spill {
            Some(s) => (s.rows, s.cols, s.values.clone()),
            None => (1, 1, vec![want.value.clone()]),
        };
        for r in 0..rows {
            for c in 0..cols {
                let cell = CellRef::new(at.row + r, at.col + c);
                let got = book.get(sheet, cell).cloned();
                let want = &values[(r * cols + c) as usize];
                assert_eq!(
                    got.as_ref().unwrap_or(&CellValue::Number(0.)),
                    want,
                    "{when}: {cell} of {at} {input}"
                );
            }
        }
    }
}

fn groupings(book: &Book) -> usize {
    CellSource::lookup_cache(book).map_or(0, |c| c.groups().len())
}

#[test]
fn kept_groupings_agree_with_grouping_afresh() {
    let mut rng = Rng(0x2026_1115);
    for round in 0..3 {
        let (mut book, s, checked) = group_book(&mut rng);
        assert!(groupings(&book) > 0, "the formulas kept their groupings");
        assert_grouped_afresh(&book, s, &checked, &format!("round {round}"));
        let mut undo = None;
        for step in 0..40 {
            let row = rng.below(ROWS as usize) as u32 + 1;
            let what = match rng.below(13) {
                0..=2 => {
                    let input = rng.pick(TEXT_KEYS).to_owned();
                    book.set_input(s, CellRef::new(row, 0), &input).unwrap();
                    format!("A{} = {input}", row + 1)
                }
                3 => {
                    let input = rng.pick(NUMBER_KEYS).to_owned();
                    book.set_input(s, CellRef::new(row, 1), &input).unwrap();
                    format!("B{} = {input}", row + 1)
                }
                4 => {
                    let input = rng.pick(VALUES).to_owned();
                    book.set_input(s, CellRef::new(row, 2), &input).unwrap();
                    format!("C{} = {input}", row + 1)
                }
                5 => {
                    let input = rng.pick(FLAGS).to_owned();
                    book.set_input(s, CellRef::new(row, 3), &input).unwrap();
                    format!("D{} = {input}", row + 1)
                }
                6 => {
                    // A key that is a formula, whose result changes with F2.
                    book.set_input(s, CellRef::new(row, 0), "=F2").unwrap();
                    let input = rng.pick(TEXT_KEYS).to_owned();
                    book.set_input(s, CellRef::new(1, 5), &input).unwrap();
                    format!("A{} = =F2, F2 = {input}", row + 1)
                }
                7 => {
                    // The sort order: by key, or by value descending.
                    let input = rng.pick(&["1", "-2", "2"]).to_owned();
                    book.set_input(s, CellRef::new(0, 5), &input).unwrap();
                    format!("F1 = {input}")
                }
                8 => {
                    let range = CellRange::new(CellRef::new(1, 0), CellRef::new(ROWS, 3));
                    let key = SortKey::ascending(rng.below(4) as u32);
                    undo = Some(book.sort(s, range, &[key]).unwrap());
                    "sort".to_owned()
                }
                9 => match undo.take() {
                    Some(u) => {
                        book.undo_sort(u);
                        "undo sort".to_owned()
                    }
                    None => {
                        book.set_input(s, CellRef::new(row, 0), "").unwrap();
                        format!("A{} = ", row + 1)
                    }
                },
                10 => {
                    // Keys typed over three rows, then undone: the undo
                    // puts back what was there.
                    let edits: Vec<_> = (0..3)
                        .map(|i| {
                            let at = CellRef::new((row + i - 1) % ROWS + 1, 0);
                            (s, at, rng.pick(TEXT_KEYS).to_owned())
                        })
                        .collect();
                    let undone = book.apply(&edits);
                    let when = format!("round {round} step {step}: type from A{}", row + 1);
                    assert_grouped_afresh(&book, s, &checked, &when);
                    book.apply_inputs(&undone);
                    format!("type from A{} and undo", row + 1)
                }
                11 => {
                    // A row inserted or deleted inside the data, and undone.
                    let edit = if rng.below(2) == 0 {
                        LineEdit::insert(Axis::Rows, row, 1)
                    } else {
                        LineEdit::delete(Axis::Rows, row, 1)
                    };
                    let undone = book.edit_lines(s, edit).unwrap();
                    let when = format!("round {round} step {step}: {edit:?}");
                    assert_grouped_afresh(&book, s, &checked, &when);
                    book.undo_lines(undone);
                    format!("{edit:?} and undo")
                }
                _ => {
                    book.clear_range(
                        s,
                        CellRange::new(CellRef::new(row, 0), CellRef::new(row, 3)),
                    );
                    format!("clear row {}", row + 1)
                }
            };
            assert_grouped_afresh(
                &book,
                s,
                &checked,
                &format!("round {round} step {step}: {what}"),
            );
        }
    }
}

/// Typing into a key column regroups at once; typing into the values
/// keeps the grouping.
#[test]
fn a_grouping_goes_when_its_fields_change() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut edits = Vec::new();
    for r in 0..100u32 {
        edits.push((s, CellRef::new(r, 0), format!("k{}", r % 3)));
        edits.push((s, CellRef::new(r, 1), "1".to_owned()));
    }
    edits.push((
        s,
        CellRef::new(0, 3),
        "=GROUPBY(A1:A100,B1:B100,SUM)".to_owned(),
    ));
    edits.push((
        s,
        CellRef::new(0, 6),
        "=GROUPBY(A1:A100,B1:B100,COUNT)".to_owned(),
    ));
    book.apply(&edits);
    let column = |book: &Book, col: u32| -> Vec<String> {
        (0..5)
            .map(|r| book.display(s, CellRef::new(r, col)).unwrap_or_default())
            .collect()
    };
    assert_eq!(column(&book, 3), ["k0", "k1", "k2", "Total", ""]);
    assert_eq!(column(&book, 4), ["34", "33", "33", "100", ""]);
    assert_eq!(groupings(&book), 1, "both formulas share one grouping");
    book.set_input(s, CellRef::new(5, 1), "2").unwrap();
    assert_eq!(column(&book, 4), ["34", "33", "34", "101", ""]);
    assert_eq!(groupings(&book), 1);
    book.set_input(s, CellRef::new(0, 0), "K1").unwrap();
    // The group shows the first value met in it.
    assert_eq!(column(&book, 3), ["k0", "K1", "k2", "Total", ""]);
    assert_eq!(column(&book, 4), ["33", "34", "34", "101", ""]);
    assert_eq!(column(&book, 7), ["33", "34", "33", "100", ""]);
    book.set_input(s, CellRef::new(99, 0), "new").unwrap();
    assert_eq!(column(&book, 3), ["k0", "K1", "k2", "new", "Total"]);
    assert_eq!(column(&book, 4), ["32", "34", "34", "1", "101"]);
}

/// Shown headers of several column fields: their names joined in one cell
/// over the first group's first value column, past totals put first.
#[test]
fn pivotby_names_several_column_fields_in_one_cell() {
    for (src, want) in [
        ("PIVOTBY(C1:C8,A1:B8,D1:D8,SUM,3)", "Year, Category"),
        (
            "PIVOTBY(C2:C8,A2:B8,D2:D8,SUM,2)",
            "Column Field 1, Column Field 2",
        ),
        ("PIVOTBY(C2:C8,A2:A8,D2:D8,SUM,2)", "Column Field 1"),
    ] {
        let out = on_sales(src);
        let first = out[1..].split(';').next().unwrap();
        let rest = first.strip_prefix(&format!(",{want}")).unwrap_or("?");
        assert!(rest.chars().all(|c| c == ','), "{src}: {out}");
    }
    check_sales(&[
        (
            "PIVOTBY(C1:C8,A1:A8,D1:D8,SUM,3,,,-1)",
            "{,,Year,,;,Total,2022,2023,2024;Product,Sales,Sales,Sales,Sales;\
             Apple,37,10,15,12;Banana,27,7,20,;Carrot,13,5,,8;Total,77,22,35,20}",
        ),
        (
            "PIVOTBY(C1:C8,A1:B8,D1:D8,SUM,3,,,-2)",
            "{,,,Year, Category,,,,,,;\
             ,Grand Total,2022,2022,2022,2023,2023,2024,2024,2024;\
             ,,,Fruit,Veg,,Fruit,,Fruit,Veg;\
             Product,Sales,Sales,Sales,Sales,Sales,Sales,Sales,Sales,Sales;\
             Apple,37,10,10,,15,15,12,12,;Banana,27,7,7,,20,20,,,;\
             Carrot,13,5,,5,,,8,,8;Total,77,22,17,5,35,35,20,12,8}",
        ),
    ]);
}
