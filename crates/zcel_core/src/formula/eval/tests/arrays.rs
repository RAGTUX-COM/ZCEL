//! Array values, as Excel with dynamic arrays computes them. Results that
//! spill are written as array constants: `{1,2;3,4}`.

use super::{check, eval_at};

#[test]
fn single_takes_the_value_in_the_formulas_row_or_column() {
    assert_eq!(eval_at("SINGLE(F1:F5)", "H3"), "7");
    assert_eq!(eval_at("SINGLE(E2:G2)", "F9"), "5");
    assert_eq!(eval_at("SINGLE(F1:F5)", "H9"), "#VALUE!");
    assert_eq!(eval_at("SINGLE(E1:G5)", "H1"), "#VALUE!");
    assert_eq!(eval_at("SINGLE({4,5})", "A1"), "4");
    assert_eq!(eval_at("SINGLE(F1:F5)*2", "H2"), "10");
}

#[test]
fn array_constants_and_arithmetic() {
    check(&[
        ("{1,2;3,4}", "{1,2;3,4}"),
        ("{1,\"a\";TRUE,#N/A}", "{1,a;TRUE,#N/A}"),
        ("{-1,+2.5}", "{-1,2.5}"),
        ("{7}", "7"),
        ("{1,2,3}*2", "{2,4,6}"),
        ("-{1,2}", "{-1,-2}"),
        ("{1,2}%", "{0.01,0.02}"),
        ("{1;2;3}+{10,20}", "{11,21;12,22;13,23}"),
        ("{1,2,3}+{1,2}", "{2,4,#N/A}"),
        ("{1,2;3,4}*{10;100}", "{10,20;300,400}"),
        ("{1,2}=1", "{TRUE,FALSE}"),
        ("\"x\"&{1,2}", "{x1,x2}"),
        ("1/{1,0}", "{1,#DIV/0!}"),
        ("F1:F3*2", "{6;10;14}"),
        ("F1:F2+F3:F4", "{10;14}"),
        ("G3:G4", "{red;0}"),
        ("A1:A2", "{1;2}"),
        ("SUM({1,2,3}*{4,5,6})", "32"),
        ("SUM(F1:F5*(G1:G5=\"red\"))", "10"),
        ("SUMPRODUCT((G1:G5=\"red\")*F1:F5)", "10"),
        ("SUMPRODUCT(--(F1:F5>4))", "4"),
        ("SUMPRODUCT({1,2}, {3,4})", "11"),
        ("SUMPRODUCT({1,2}, {3,4,5})", "#VALUE!"),
        ("MAX({1,5,3})", "5"),
        ("AVERAGE({1,2,\"x\"})", "1.5"),
        ("SUM({1,#N/A})", "#N/A"),
        ("COUNT({1,\"a\",TRUE})", "1"),
        ("COUNTA({1,\"a\",TRUE})", "3"),
        ("AND({TRUE,FALSE})", "FALSE"),
        ("OR(F1:F5>10)", "TRUE"),
        ("CONCAT({\"a\",\"b\"}, \"c\")", "abc"),
        ("TEXTJOIN(\"-\", TRUE, {\"a\",\"\",\"b\"})", "a-b"),
        ("MEDIAN({5,1,3})", "3"),
        ("LARGE({5,1,3}, 2)", "3"),
        ("ROWS({1,2;3,4})", "2"),
        ("COLUMNS({1,2,3})", "3"),
        ("TYPE({1,2})", "64"),
        ("ROW(A1:A3)", "{1;2;3}"),
        ("COLUMN(A1:C2)", "{1,2,3}"),
        ("SUM(ROW(A1:A10))", "55"),
    ]);
}

#[test]
fn functions_of_one_value_apply_to_each() {
    check(&[
        ("LEN(E1:E3)", "{5;6;6}"),
        ("UPPER({\"a\",\"b\"})", "{A,B}"),
        ("ROUND({1.25,2.5}, 1)", "{1.3,2.5}"),
        ("LEFT(E1:E2, {1,2})", "{a,ap;b,ba}"),
        ("DATE(2026, {1;2}, 1) = DATE(2026, 1, 1)", "{TRUE;FALSE}"),
        ("ISNUMBER(A1:A4)", "{TRUE;TRUE;FALSE;FALSE}"),
        ("IF(F1:F3>4, \"big\", \"small\")", "{small;big;big}"),
        ("IF({TRUE,FALSE}, 1)", "{1,FALSE}"),
        ("IF({1,0}, {\"a\",\"b\"}, \"c\")", "{a,c}"),
        ("IFERROR(1/{1,0}, \"x\")", "{1,x}"),
        ("SUM(IF(F1:F3>4, F1:F3, 0))", "12"),
        ("MAX(IF(F1:F5<8, F1:F5))", "7"),
        ("SUMPRODUCT(IF(F1:F3>4, 1, 0))", "2"),
        ("SUM(LEN(IF(F1:F3>4, \"xx\", \"y\")))", "5"),
        ("CHOOSE({1,2}, \"a\", \"b\")", "{a,b}"),
        ("SUM(CHOOSE({1,2}, 10, 20))", "30"),
        ("CHOOSE({1,3}, \"a\", \"b\")", "{a,#VALUE!}"),
        ("IFNA({1,#N/A,#REF!}, 0)", "{1,0,#REF!}"),
        ("VLOOKUP({\"banana\";\"date\"}, E1:F5, 2, FALSE)", "{5;9}"),
        ("MATCH({9,3}, F1:F5, 0)", "{4,1}"),
        ("COUNTIF(G1:G5, {\"red\",\"brown\"})", "{2,1}"),
        ("SUM(COUNTIF(G1:G5, {\"red\",\"brown\"}))", "3"),
        ("SUMIFS(F1:F5, G1:G5, {\"red\";\"yellow\"})", "{10;5}"),
        ("LARGE(F1:F5, {1,2})", "{11,9}"),
        ("CONCATENATE(E1:E2, \"!\")", "{apple!;banana!}"),
    ]);
}

#[test]
fn lookups_in_arrays() {
    check(&[
        ("INDEX({1,2;3,4}, 2, 1)", "3"),
        ("INDEX({1,2;3,4}, 0, 2)", "{2;4}"),
        ("INDEX({1,2;3,4}, 2)", "{3,4}"),
        ("INDEX({1,2,3}, 2)", "2"),
        ("INDEX({1,2;3,4}, 3, 1)", "#REF!"),
        ("MATCH(\"c*\", {\"apple\",\"cherry\"}, 0)", "2"),
        ("VLOOKUP(2, {1,\"a\";2,\"b\"}, 2)", "b"),
        ("HLOOKUP(\"y\", {\"x\",\"y\";1,2}, 2, FALSE)", "2"),
        ("XLOOKUP(\"banana\", E1:E5, F1:G5)", "{5,yellow}"),
        ("XLOOKUP(3, F1:F5, E1:G5)", "{apple,3,red}"),
        ("XLOOKUP(5, {3,5,7}, {\"a\",\"b\",\"c\"})", "b"),
        ("XLOOKUP(\"x\", {\"a\";\"b\"}, {1,2})", "#VALUE!"),
        ("LOOKUP(4, {1,3,5}, {\"a\",\"b\",\"c\"})", "b"),
        ("LOOKUP(4, {1,3,5;\"a\",\"b\",\"c\"})", "b"),
    ]);
}

#[test]
fn array_functions() {
    check(&[
        ("SEQUENCE(3)", "{1;2;3}"),
        ("SEQUENCE(2, 3)", "{1,2,3;4,5,6}"),
        ("SEQUENCE(2, 2, 10, -1)", "{10,9;8,7}"),
        ("SEQUENCE(1, 3, 0, 0.5)", "{0,0.5,1}"),
        ("SEQUENCE(1, 1, 5)", "5"),
        ("SEQUENCE(0)", "#CALC!"),
        ("SEQUENCE(1E6, 1E4)", "#NUM!"),
        ("ROWS(RANDARRAY(2, 3))", "2"),
        ("COLUMNS(RANDARRAY(2, 3))", "3"),
        (
            "AND(RANDARRAY(3, 3, 5, 6, TRUE) >= 5, RANDARRAY(3, 3, 5, 6, TRUE) <= 6)",
            "TRUE",
        ),
        ("SUM(RANDARRAY(4, 1, 1, 1, TRUE))", "4"),
        ("AND(RANDARRAY(10) >= 0, RANDARRAY(10) < 1)", "TRUE"),
        ("RANDARRAY(1, 1, 2, 1)", "#VALUE!"),
        ("RANDARRAY(0)", "#CALC!"),
        ("TRANSPOSE({1,2;3,4})", "{1,3;2,4}"),
        ("TRANSPOSE(E1:F2)", "{apple,banana;3,5}"),
        ("TRANSPOSE({1,2,3})", "{1;2;3}"),
        ("FILTER(E1:E5, F1:F5>6)", "{cherry;date;Apple pie}"),
        ("FILTER(E1:F5, G1:G5=\"red\")", "{apple,3;cherry,7}"),
        ("FILTER({1,2,3}, {1,0,1})", "{1,3}"),
        ("FILTER(E1:F2, {FALSE,TRUE})", "{3;5}"),
        ("FILTER(E1:E5, F1:F5>100)", "#CALC!"),
        ("FILTER(E1:E5, F1:F5>100, \"none\")", "none"),
        ("FILTER(E1:E5, F1:F4>1)", "#VALUE!"),
        ("FILTER(F1:F2, {1;#N/A})", "#N/A"),
        ("FILTER(F1:F2, {\"x\";1})", "#VALUE!"),
        ("SORT(F1:F5, 1, -1)", "{11;9;7;5;3}"),
        ("SORT(E1:E5)", "{apple;Apple pie;banana;cherry;date}"),
        (
            "SORT(E1:F5, 2, -1)",
            "{Apple pie,11;date,9;cherry,7;banana,5;apple,3}",
        ),
        ("SORT({3,1,2}, 1, 1, TRUE)", "{1,2,3}"),
        (
            "SORT({2,\"b\";1,\"b\";3,\"a\"}, {2,1}, {1,-1})",
            "{3,a;2,b;1,b}",
        ),
        ("SORT(G1:G5)", "{brown;red;red;yellow;0}"),
        ("SORT({TRUE;\"x\";1;#N/A})", "{1;x;TRUE;#N/A}"),
        ("SORT(F1:F5, 3)", "#VALUE!"),
        ("SORT(F1:F5, 1, 2)", "#VALUE!"),
        (
            "SORTBY(E1:E5, F1:F5, -1)",
            "{Apple pie;date;cherry;banana;apple}",
        ),
        (
            "SORTBY(E1:E3, G1:G3, 1, F1:F3, -1)",
            "{cherry;apple;banana}",
        ),
        ("SORTBY({\"a\",\"b\",\"c\"}, {3,1,2})", "{b,c,a}"),
        ("SORTBY(E1:E5, F1:F4)", "#VALUE!"),
        ("UNIQUE(G1:G5)", "{red;yellow;0;brown}"),
        ("UNIQUE({1,1,2}, TRUE)", "{1,2}"),
        ("UNIQUE({1;1;2}, FALSE, TRUE)", "2"),
        ("UNIQUE({\"a\";\"A\";\"b\"})", "{a;b}"),
        ("UNIQUE({1,2;1,2;3,4})", "{1,2;3,4}"),
        ("UNIQUE({1;1}, , TRUE)", "#CALC!"),
        ("SORT(UNIQUE(G1:G3))", "{red;yellow}"),
        ("INDEX(SORT(F1:F5, 1, -1), 1)", "11"),
        ("SUM(FILTER(F1:F5, G1:G5=\"red\"))", "10"),
        ("COUNTA(UNIQUE(G1:G5))", "4"),
        ("ROWS(FILTER(E1:E5, F1:F5>4))", "4"),
        // The empty cell stays empty inside the arrays, showing as 0 only
        // when spilled.
        (
            "TEXTJOIN(\",\", TRUE, SORT(UNIQUE(G1:G5)))",
            "brown,red,yellow",
        ),
        ("ERROR.TYPE(SEQUENCE(0))", "14"),
    ]);
}

/// Excel 16.114's results for the array-shaping functions over
/// {1,2,3;4,5,6;7,8,9}, and for LET.
#[test]
fn shaping_functions_and_let() {
    let m = "{1,2,3;4,5,6;7,8,9}";
    check(&[
        ("TEXTSPLIT(\"a,b,c\",\",\")", "{a,b,c}"),
        ("TEXTSPLIT(\"a,b;c,d\",\",\",\";\")", "{a,b;c,d}"),
        ("TEXTSPLIT(\"a,,b\",\",\",,TRUE)", "{a,b}"),
        ("TEXTSPLIT(\"a,,b\",\",\")", "{a,,b}"),
        ("TEXTSPLIT(\"a,b;c\",\",\",\";\",,,\"-\")", "{a,b;c,-}"),
        ("TEXTSPLIT(\"A-b-C\",\"B\",,,1)", "{A-,-C}"),
        ("TEXTSPLIT(\"a;b,c\",{\",\",\";\"})", "{a,b,c}"),
        ("TEXTSPLIT(\"a,1\",\",\")*2", "{#VALUE!,2}"),
        ("TEXTSPLIT(\"abc\",\"\")", "#VALUE!"),
        ("TEXTSPLIT(\"\",\",\")", "#VALUE!"),
        (
            &format!("VSTACK({m},{{10,20,30}})"),
            "{1,2,3;4,5,6;7,8,9;10,20,30}",
        ),
        ("VSTACK({1,2},{4,5,6})", "{1,2,#N/A;4,5,6}"),
        ("HSTACK({1;4;7},{3;6;9})", "{1,3;4,6;7,9}"),
        ("HSTACK({1;4},{3;6;9})", "{1,3;4,6;#N/A,9}"),
        (&format!("TAKE({m},2)"), "{1,2,3;4,5,6}"),
        (&format!("TAKE({m},-1,2)"), "{7,8}"),
        (&format!("TAKE({m},0)"), "#CALC!"),
        (&format!("TAKE({m},5)"), "{1,2,3;4,5,6;7,8,9}"),
        (&format!("TAKE({m},-5,-5)"), "{1,2,3;4,5,6;7,8,9}"),
        (&format!("DROP({m},1)"), "{4,5,6;7,8,9}"),
        (&format!("DROP({m},-1,-1)"), "{1,2;4,5}"),
        (&format!("DROP({m},3)"), "#CALC!"),
        (&format!("DROP({m},0,0)"), "{1,2,3;4,5,6;7,8,9}"),
        (&format!("CHOOSEROWS({m},3,1)"), "{7,8,9;1,2,3}"),
        (&format!("CHOOSEROWS({m},-1)"), "{7,8,9}"),
        (&format!("CHOOSECOLS({m},2,2)"), "{2,2;5,5;8,8}"),
        (&format!("CHOOSEROWS({m},5)"), "#VALUE!"),
        (&format!("CHOOSECOLS({m},0)"), "#VALUE!"),
        (
            "EXPAND({1,2;4,5},3,3)",
            "{1,2,#N/A;4,5,#N/A;#N/A,#N/A,#N/A}",
        ),
        ("EXPAND({1,2;4,5},3,3,0)", "{1,2,0;4,5,0;0,0,0}"),
        ("EXPAND({1,2;4,5},1)", "#VALUE!"),
        ("EXPAND({1,2;4,5},,3,\"-\")", "{1,2,-;4,5,-}"),
        (&format!("EXPAND({m},2,2)"), "#VALUE!"),
        (&format!("TOCOL({m})"), "{1;2;3;4;5;6;7;8;9}"),
        (&format!("TOCOL({m},,TRUE)"), "{1;4;7;2;5;8;3;6;9}"),
        (&format!("TOROW({m})"), "{1,2,3,4,5,6,7,8,9}"),
        ("TOCOL(E1:G2,1)", "{apple;3;red;banana;5;yellow}"),
        ("TOCOL(G3:G5)", "{red;0;brown}"),
        ("TOCOL(G3:G5,1)", "{red;brown}"),
        ("TOCOL({1,#N/A;2,3},2)", "{1;2;3}"),
        ("TOCOL({1,#N/A;2,3},4)", "#VALUE!"),
        ("WRAPROWS(SEQUENCE(7),3)", "{1,2,3;4,5,6;7,#N/A,#N/A}"),
        ("WRAPROWS(SEQUENCE(7),3,\"x\")", "{1,2,3;4,5,6;7,x,x}"),
        ("WRAPCOLS(SEQUENCE(7),3)", "{1,4,7;2,5,#N/A;3,6,#N/A}"),
        (&format!("WRAPROWS({m},2)"), "#VALUE!"),
        (
            "TRIMRANGE(E1:G9)",
            "{apple,3,red;banana,5,yellow;cherry,7,red;date,9,0;Apple pie,11,brown}",
        ),
        (
            "TRIMRANGE(D1:G9,3,3)",
            "{apple,3,red;banana,5,yellow;cherry,7,red;date,9,0;Apple pie,11,brown}",
        ),
        (
            "TRIMRANGE(E1:G9,0,3)",
            "{apple,3,red;banana,5,yellow;cherry,7,red;date,9,0;Apple pie,11,brown;0,0,0;0,0,0;0,0,0;0,0,0}",
        ),
        (
            "TRIMRANGE(D1:G9,3,0)",
            "{0,apple,3,red;0,banana,5,yellow;0,cherry,7,red;0,date,9,0;0,Apple pie,11,brown}",
        ),
        ("TRIMRANGE(Z1:Z9)", "#REF!"),
        ("LET(x,2,x*3)", "6"),
        ("LET(x,F1,y,x+1,x*y)", "12"),
        ("LET(x,F1:F3,SUM(x))", "15"),
        ("LET(x,F1:F3,x*2)", "{6;10;14}"),
        ("LET(x,1,y,x+1,z,y+1,x+y+z)", "6"),
        ("SUM(LET(a,2,a)+F1)", "5"),
        ("LET(x,1,x,x+1,x)", "2"),
        ("LET(1,2,3)", "#VALUE!"),
        ("LET(x,A1:A2,ROWS(x))", "2"),
    ]);
}
