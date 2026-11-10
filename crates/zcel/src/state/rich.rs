//! Rich text through the grid's edits: copies, fills and moves carry a
//! cell's runs; typing over the cell, as in Excel, leaves plain text.

use super::GridState;
use super::tests::state;
use zcel_core::{CellRef, RichText, RunFont, TextRun};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn runs() -> RichText {
    RichText {
        runs: vec![
            TextRun {
                text: "big".into(),
                font: Some(RunFont {
                    bold: true,
                    ..RunFont::default()
                }),
            },
            TextRun {
                text: " deal".into(),
                font: None,
            },
        ],
        phonetic: String::new(),
    }
}

fn with_runs() -> GridState {
    let mut s = state();
    let sheet = s.sheet();
    s.book.load_rich(sheet, at("A1"), &runs());
    s
}

fn rich(s: &GridState, cell: &str) -> Option<RichText> {
    s.book.rich_text(s.sheet(), at(cell)).cloned()
}

#[test]
fn copy_paste_and_fill_carry_runs_and_undo_takes_them_away() {
    let mut s = with_runs();
    s.select(at("A1"), false);
    s.copy(false);
    s.select(at("C3"), false);
    s.paste(None);
    assert_eq!(rich(&s, "C3"), Some(runs()));
    s.undo();
    assert_eq!(rich(&s, "C3"), None);
    assert_eq!(s.input(at("C3")), None);
    // Paste Values leaves the text without its runs.
    s.select(at("A1"), false);
    s.copy(false);
    s.select(at("C3"), false);
    let _ = s.try_paste_from(s.clip.clone(), None, &super::PasteSpecial::values());
    assert_eq!(s.display(at("C3")).as_deref(), Some("big deal"));
    assert_eq!(rich(&s, "C3"), None);
    // Fill down copies the runs.
    s.select(at("A1"), false);
    s.select(at("A3"), true);
    s.fill_down();
    assert_eq!(rich(&s, "A3"), Some(runs()));
    s.undo();
    assert_eq!(rich(&s, "A3"), None);
}

#[test]
fn typing_over_rich_text_leaves_plain_text() {
    let mut s = with_runs();
    s.select(at("A1"), false);
    s.type_text("plain");
    s.confirm(true);
    assert_eq!(rich(&s, "A1"), None);
    s.undo();
    assert_eq!(rich(&s, "A1"), Some(runs()));
    // Cutting moves the runs with the cell.
    s.select(at("A1"), false);
    s.copy(true);
    s.select(at("B5"), false);
    s.paste(None);
    assert_eq!(rich(&s, "B5"), Some(runs()));
    assert_eq!(rich(&s, "A1"), None);
}
