//! Formulas as long as Excel takes them, all of it one operator after
//! another, are worked out or refused; they do not end the program.

use zcel_core::{Book, CellRef};

/// On a stack as large as the program's main thread has.
#[test]
fn long_chains_of_operators_do_not_end_the_program() {
    with_room(chains);
}

fn with_room(work: fn()) {
    let thread = std::thread::Builder::new().stack_size(8 << 20);
    thread.spawn(work).unwrap().join().unwrap();
}

fn chains() {
    let chains = [
        ("percent", format!("=1{}", "%".repeat(8000))),
        ("minus", format!("={}1", "-".repeat(8000))),
        ("plus", format!("=1{}", "+1".repeat(4000))),
        ("text", format!("=\"a\"{}", "&\"a\"".repeat(2000))),
        (
            "brackets",
            format!("={}1{}", "(".repeat(4000), ")".repeat(4000)),
        ),
        ("cells", format!("=B1{}", "+B1".repeat(2600))),
        ("shared", format!("=SUM(n{})", " n".repeat(4000))),
        ("ranges", format!("=SUM(n{})", ":n".repeat(4000))),
        ("areas", format!("=SUM((n{}))", ",n".repeat(4000))),
    ];
    for (what, formula) in chains {
        println!("{what}");
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let at = CellRef::new(0, 0);
        book.define_name("n", None, "Sheet1!$C$5").unwrap();
        if book.set_input(sheet, at, &formula).is_ok() {
            let _ = book.input(sheet, at);
            book.set_input(sheet, CellRef::new(0, 1), "2").unwrap();
            let _ = book.edit_lines(
                sheet,
                zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1),
            );
        }
    }
}

/// Read from Excel 365: brackets go 256 deep, and more are refused.
#[test]
fn brackets_nest_as_deep_as_in_excel() {
    with_room(brackets);
}

fn brackets() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut takes = |deep: usize| {
        let formula = format!("={}1{}", "(".repeat(deep), ")".repeat(deep));
        book.set_input(sheet, CellRef::new(0, 0), &formula).is_ok()
    };
    assert!(takes(256));
    assert!(!takes(257));
}

/// Unions with only a space between them share the product of their areas,
/// and names of unions of names hold as many again each: a line of text
/// that stands for more of them than there is memory for is an error.
#[test]
fn references_to_countless_areas_are_an_error() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let at = CellRef::new(20, 20);
    let union = format!("({})", ["A1:A9"; 10].join(","));
    let mut shown = |count: usize| {
        let formula = format!("=AREAS(({}))", vec![union.as_str(); count].join(" "));
        book.set_input(sheet, at, &formula).unwrap();
        let _ = book.direct_precedents(sheet, at);
        book.display(sheet, at).unwrap()
    };
    // As Excel says.
    assert_eq!(shown(5), "100000");
    assert_eq!(shown(30), "#VALUE!");

    book.define_name("many_0", None, "Sheet1!$A$1").unwrap();
    for n in 1..20 {
        let parts = vec![format!("many_{}", n - 1); 10].join(",");
        book.define_name(&format!("many_{n}"), None, &parts)
            .unwrap();
    }
    book.set_input(sheet, at, "=AREAS(many_19)").unwrap();
    let _ = book.direct_precedents(sheet, at);
    assert_eq!(book.display(sheet, at).as_deref(), Some("#VALUE!"));
}
