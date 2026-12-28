//! A few letters can ask for any amount of work or memory. What is asked
//! for is given while it is a reasonable amount, once and not over and
//! over, and else the formula is an error, the one Excel gives where Excel
//! gives one (Excel 365, over COM, 2026-12-27).

use zcel_core::{Book, CellRef, SheetId};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// On a stack as small as the threads have that an application works on in
/// the background.
fn with_little_stack(work: fn()) {
    let thread = std::thread::Builder::new().stack_size(1 << 20);
    thread.spawn(work).unwrap().join().unwrap();
}

/// A book with `names` defined.
fn with(names: &[(&str, &str)]) -> (Book, SheetId) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (name, definition) in names {
        book.define_name(name, None, definition).unwrap();
    }
    (book, sheet)
}

fn shown(book: &mut Book, sheet: SheetId, formula: &str) -> String {
    book.set_input(sheet, at("E5"), formula).unwrap();
    book.display(sheet, at("E5")).unwrap_or_default()
}

fn check(names: &[(&str, &str)], cases: &[(&str, &str)]) {
    let (mut book, sheet) = with(names);
    for (formula, want) in cases {
        assert_eq!(shown(&mut book, sheet, formula), *want, "{formula}");
    }
}

/// `name_0` is `first`, and each of the `count` after it what `next` makes
/// of the one before.
fn named(count: usize, first: &str, next: impl Fn(String) -> String) -> (Book, SheetId) {
    let (mut book, sheet) = with(&[("name_0", first)]);
    for n in 1..=count {
        let definition = next(format!("name_{}", n - 1));
        book.define_name(&format!("name_{n}"), None, &definition)
            .unwrap();
    }
    (book, sheet)
}

#[test]
fn a_name_using_another_twice_is_worked_out_once() {
    let twice = |before: String| format!("{before}+{before}");
    let (mut book, s) = named(40, "1", twice);
    assert_eq!(shown(&mut book, s, "=name_40/2^40"), "1");
    assert!(book.direct_precedents(s, at("E5")).is_empty());

    let (mut book, s) = named(40, "Sheet1!$A$1", twice);
    book.set_input(s, at("A1"), "3").unwrap();
    assert_eq!(shown(&mut book, s, "=name_40/2^40"), "3");
    let read = book.direct_precedents(s, at("E5"));
    assert_eq!(read, [(s, zcel_core::CellRange::single(at("A1")))]);
    book.set_input(s, at("A1"), "4").unwrap();
    assert_eq!(book.display(s, at("E5")).as_deref(), Some("4"));

    // Names of references, and of functions.
    let (mut book, s) = named(40, "Sheet1!$A$1", |before| format!("{before}:{before}"));
    book.set_input(s, at("A1"), "3").unwrap();
    assert_eq!(shown(&mut book, s, "=SUM(name_40)"), "3");
    assert_eq!(book.direct_precedents(s, at("E5")).len(), 1);
    let (mut book, s) = named(40, "LAMBDA(x,x+1)", |before| {
        format!("IF(TRUE,{before},{before})")
    });
    assert_eq!(shown(&mut book, s, "=name_40(1)"), "2");
}

/// A name without `$` stands for other cells in each cell that uses it.
#[test]
fn a_relative_name_is_worked_out_for_its_own_cell() {
    let (mut book, s) = with(&[("beside", "Sheet1!A1"), ("both", "beside+beside")]);
    for (cell, input) in [("A2", "1"), ("A3", "10"), ("B1", "=both"), ("B2", "=both")] {
        book.set_input(s, at(cell), input).unwrap();
    }
    // As defined, seen from A1, the name is the cell using it.
    book.define_name("beside", None, "Sheet1!XFD2").unwrap();
    assert_eq!(book.display(s, at("B1")).as_deref(), Some("2"));
    assert_eq!(book.display(s, at("B2")).as_deref(), Some("20"));
}

#[test]
fn a_name_that_draws_a_random_number_draws_one_at_each_use() {
    check(
        &[
            ("rr", "RAND()"),
            ("same", "rr"),
            ("many", "RANDARRAY(3)"),
            ("noon", "NOW()"),
        ],
        &[
            ("=rr=rr", "FALSE"),
            ("=rr-rr=0", "FALSE"),
            ("=same=rr", "FALSE"),
            ("=SUM(many)=SUM(many)", "FALSE"),
            ("=LET(a,rr,a-a)", "0"),
            ("=noon-noon=0", "TRUE"),
        ],
    );
}

#[test]
fn names_that_stand_for_themselves() {
    check(
        &[
            ("own", "own+own"),
            ("caught", "IFERROR(caught,5)"),
            ("unused", "IF(TRUE,3,unused)"),
            ("one", "two+two"),
            ("two", "one+one"),
        ],
        &[
            ("=own", "#CIRC!"),
            ("=caught", "5"),
            ("=unused", "3"),
            ("=unused+unused", "6"),
            ("=one", "#CIRC!"),
        ],
    );
}

#[test]
fn names_are_followed_a_thousand_deep_and_more_do_no_harm() {
    with_little_stack(|| {
        let next = |before: String| format!("{before}+1");
        let deep = 1000;
        let (mut book, s) = named(deep, "Sheet1!$A$1", next);
        let formula = format!("=name_{deep}");
        assert_eq!(shown(&mut book, s, &formula), deep.to_string());
        assert_eq!(book.direct_precedents(s, at("E5")).len(), 1);
        let (mut book, s) = named(20_000, "Sheet1!$A$1", next);
        assert_eq!(shown(&mut book, s, "=name_20000"), "#NUM!");
        assert_eq!(book.direct_precedents(s, at("E5")).len(), 1);
        let (mut book, s) = named(20_000, "Sheet1!$A$1", |before| before);
        shown(&mut book, s, "=SUM(name_20000)");
        book.direct_precedents(s, at("E5"));
    });
}

#[test]
fn functions_without_end_are_errors() {
    with_little_stack(|| {
        check(
            &[("forever", "LAMBDA(n,forever(n+1))")],
            &[
                ("=forever(1)", "#NUM!"),
                ("=LET(f,LAMBDA(g,g(g)),f(f))", "#NUM!"),
                // Each would hold the one before, thousands deep.
                (
                    "=TYPE(REDUCE(LAMBDA(x,x),SEQUENCE(3000),LAMBDA(a,b,LAMBDA(x,a(x)+1))))",
                    "128",
                ),
            ],
        );
    });
}

#[test]
fn text_too_long_for_a_cell() {
    check(
        &[],
        &[
            ("=LEN(REPT(\"a\",32767)&\"b\")", "32767"),
            ("=LEN(REPT(\"é\",32767)&\"b\")", "32767"),
            ("=REPT(\"a\",32768)", "#VALUE!"),
            ("=SUBSTITUTE(REPT(\"a\",32767),\"a\",\"bb\")", "#VALUE!"),
            ("=SUBSTITUTE(REPT(\"a\",32767),\"a\",\"bb\",1)", "#VALUE!"),
            ("=LEN(SUBSTITUTE(REPT(\"a\",32767),\"a\",\"é\"))", "32767"),
            ("=REPLACE(REPT(\"a\",32767),1,0,\"b\")", "#VALUE!"),
            ("=CONCAT(REPT(\"a\",32767),\"b\")", "#CALC!"),
            ("=LEN(CONCAT(REPT(\"é\",32766),\"b\"))", "32767"),
            ("=TEXTJOIN(\"\",TRUE,REPT(\"a\",32767),\"b\")", "#CALC!"),
            ("=ARRAYTOTEXT(SEQUENCE(20000))", "#CALC!"),
            (
                "=LEN(REGEXREPLACE(REPT(\"a\",32767),\"a\",\"bb\"))",
                "65534",
            ),
            ("=REGEXREPLACE(REPT(\"a\",32767),\"a\",\"bbb\")", "#CALC!"),
            (
                "=REGEXREPLACE(REPT(\"a\",32767),\"a+\",REPT(\"$0\",9999))",
                "#CALC!",
            ),
        ],
    );
}

#[test]
fn patterns_with_many_wildcards() {
    let tail = "&\"b\"";
    let many = format!("=COUNTIF(A1,REPT(\"*a\",100){tail})");
    let (mut book, s) = with(&[]);
    book.set_input(s, at("A1"), "=REPT(\"a\",32000)").unwrap();
    for (formula, want) in [
        (many.as_str(), "0"),
        ("=SEARCH(\"a*b\",REPT(\"a\",32767))", "#VALUE!"),
        ("=SEARCH(\"*a*a*a*b\",REPT(\"a\",32767))", "#VALUE!"),
        ("=SEARCH(\"a*c\",\"xabab-c\")", "2"),
        ("=SEARCH(\"b?b*d\",\"abbbcbabd\")", "2"),
        ("=SEARCH(\"b?b*d\",\"abbcbabd\")", "3"),
        ("=SEARCH(\"~*?\",\"a*b\")", "2"),
        ("=SEARCH(\"*c\",\"abc\",2)", "2"),
        ("=SEARCH(\"c?\",\"abc\")", "#VALUE!"),
        (
            "=REGEXTEST(REPT(\"a\",32000),\"(a?){500}a{500}b\")",
            "FALSE",
        ),
    ] {
        assert_eq!(shown(&mut book, s, formula), want, "{formula}");
    }
}

/// The whole sheet is more cells than there is memory for, though none of
/// them holds anything.
#[test]
fn every_cell_of_a_sheet_at_once() {
    for formula in [
        "=ROWS(SORT(A:XFD))",
        "=ROWS(UNIQUE(A:XFD))",
        "=ROWS(TOCOL(A:XFD))",
        "=ROWS(SCAN(0,A:XFD,LAMBDA(a,b,1)))",
        "=CORREL(A:XFD,A:XFD)",
        "=CHITEST(A:XFD,A:XFD)",
        "=SUMXMY2(A:XFD,A:XFD)",
        "=ARRAYTOTEXT(A:XFD)",
        "=ROWS(A:XFD+1)",
        "=ROWS(MAKEARRAY(1048576,16384,LAMBDA(r,c,1)))",
    ] {
        check(&[], &[(formula, "#NUM!")]);
    }
    let (mut book, s) = with(&[]);
    for (cell, input) in [("A1", "x"), ("C1", "7"), ("A9", "x"), ("XFD9", "8")] {
        book.set_input(s, at(cell), input).unwrap();
    }
    // Only what is kept takes room.
    let kept = "=SUM(FILTER(A:XFD,A:A=\"x\"))";
    book.set_input(s, at("E5"), "0").unwrap();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    let on_other = kept.replace("A:", "Sheet1!A:");
    assert_eq!(shown(&mut book, other, &on_other), "15");
    // Its own cell is among these, which do not go together.
    let product = "=SUM(MMULT(A:XFD,A:XFD))";
    assert_eq!(shown(&mut book, s, product), "#VALUE!");
    let on_other = product.replace("A:", "Sheet1!A:");
    assert_eq!(shown(&mut book, other, &on_other), "#NUM!");
}

/// What Excel shows for distributions of many trials, and where it stops.
#[test]
fn distributions_of_many_trials() {
    check(
        &[],
        &[
            ("=BINOM.INV(1E6,0.5,0.4)", "499873"),
            ("=BINOM.INV(1E8,0.5,0.4)", "49998733"),
            ("=BINOM.INV(1E15,0.5,0.5)", "#NUM!"),
            ("=ROUND(BINOM.DIST.RANGE(1E6,0.5,0,500000),6)", "0.500399"),
            ("=ROUND(BINOM.DIST.RANGE(1E9,0.5,0,5E8),6)", "0.500013"),
            ("=BINOM.DIST.RANGE(2147483648,0.5,0,1073741824)", "#NUM!"),
            ("=ROUND(NEGBINOM.DIST(1E7,5,0.000001,TRUE),6)", "0.970747"),
            ("=ROUND(NEGBINOM.DIST(1E9,5,0.00000001,TRUE),6)", "0.970747"),
            (
                "=ROUND(HYPGEOM.DIST(500000,1E6,5E6,1E7,TRUE),6)",
                "0.500421",
            ),
            ("=HYPGEOM.DIST(1E14,1E14,1E14,1E15,TRUE)", "#NUM!"),
            ("=COMBIN(1E15,5E14)", "#NUM!"),
            ("=COMBIN(2147483648,2)", "#NUM!"),
            ("=COMBIN(2147483647,2)", "2.30584E+18"),
            ("=PERMUT(1E15,1E15)", "#NUM!"),
            ("=DB(1E9,1,1E9,1E9)", "0"),
        ],
    );
}

/// Adding up term by term and as a whole meet.
#[test]
fn long_and_short_sums_agree() {
    check(
        &[],
        &[
            (
                "=ABS(BINOM.DIST.RANGE(3000,0.4,900,1300)+BINOM.DIST.RANGE(3000,0.4,1301,3000)\
                 -BINOM.DIST.RANGE(3000,0.4,900,3000))<1E-9",
                "TRUE",
            ),
            (
                "=ABS(HYPGEOM.DIST(1500,5000,3000,9000,TRUE)-HYPGEOM.DIST(1499,5000,3000,9000,TRUE)\
                 -HYPGEOM.DIST(1500,5000,3000,9000,FALSE))<1E-12",
                "TRUE",
            ),
            (
                "=BINOM.DIST(BINOM.INV(5000,0.3,0.7),5000,0.3,TRUE)>=0.7",
                "TRUE",
            ),
            (
                "=BINOM.DIST(BINOM.INV(5000,0.3,0.7)-1,5000,0.3,TRUE)<0.7",
                "TRUE",
            ),
        ],
    );
}

#[test]
fn counting_equal_numbers() {
    check(
        &[],
        &[
            ("=MODE(SEQUENCE(200000))", "#N/A"),
            ("=MODE({3,1,2,1,3})", "3"),
            ("=TEXTJOIN(\",\",TRUE,MODE.MULT({3,1,2,1,3,4,2}))", "3,1,2"),
            ("=MODE({0,5},-0)", "0"),
            (
                "=SUM(FREQUENCY(SEQUENCE(200000),SEQUENCE(200000)))",
                "200000",
            ),
            (
                "=TEXTJOIN(\",\",TRUE,FREQUENCY({1,2,3,4,5,9},{4,2,2}))",
                "2,2,0,2",
            ),
        ],
    );
}

/// A multiple past every number, taken further, went round for ever.
#[test]
fn common_multiples_end() {
    check(
        &[],
        &[
            ("=LCM(SEQUENCE(1000000))", "#NUM!"),
            ("=LCM(SEQUENCE(20))", "232792560"),
        ],
    );
}
