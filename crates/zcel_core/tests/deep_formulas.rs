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
    ];
    for (what, formula) in chains {
        println!("{what}");
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let at = CellRef::new(0, 0);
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
