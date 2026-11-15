//! Cells holding rich text: reading their runs, and storing runs read
//! from a file or put back by undo. Typing into a cell replaces its runs
//! with plain text, as in Excel.

use super::{Addr, Book, Content, RichValue};
use crate::{CellRef, CellValue, RichText, SheetId};

/// The input that types `text` as text: with a `'` in front when it would
/// otherwise read as a number, a date, a boolean, an error or a formula.
pub(crate) fn text_input(text: &str) -> String {
    match CellValue::parse_input(text) {
        Some(CellValue::Text(t)) if t == text && !text.starts_with('=') => text.to_owned(),
        None if text.is_empty() => String::new(),
        _ => format!("'{text}"),
    }
}

/// What a cell holding `rich` stores: the input that types its text, and
/// the runs (or just the text, when the runs add nothing).
pub(super) fn rich_content(rich: &RichText) -> (String, Content) {
    let text = rich.text();
    let input = text_input(&text);
    let content = if rich.is_plain() {
        Content::Value(CellValue::Text(text))
    } else {
        Content::Rich(Box::new(RichValue {
            value: CellValue::Text(text),
            text: rich.clone(),
        }))
    };
    (input, content)
}

impl Book {
    /// The runs of a cell holding rich text.
    pub fn rich_text(&self, sheet: SheetId, at: CellRef) -> Option<&RichText> {
        self.cell(Addr { sheet, at })?.rich()
    }

    /// The cells of `sheet` holding rich text with a run that can make
    /// its line taller than the cell's font: one with a size of its own,
    /// or raised or lowered. They are found by reading every cell, so a
    /// caller asks once for each change to the sheet.
    pub fn tall_rich_cells(&self, sheet: SheetId) -> Vec<CellRef> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let all = crate::CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(crate::MAX_ROWS - 1, crate::MAX_COLS - 1),
        );
        grid.cells
            .range(all)
            .filter(|(_, cell)| cell.rich().is_some_and(RichText::has_tall_runs))
            .map(|(at, _)| at)
            .collect()
    }

    /// Stores rich text read from a file, like [`Book::load_value`]:
    /// nothing is recalculated.
    pub fn load_rich(&mut self, sheet: SheetId, at: CellRef, rich: &RichText) {
        if !self.contains_sheet(sheet) {
            return;
        }
        let (input, content) = rich_content(rich);
        self.write(Addr { sheet, at }, &input, Some((content, None)));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellInput, CellRef, RichText, RunFont, TextRun};

    fn rich() -> RichText {
        RichText {
            runs: vec![
                TextRun {
                    text: "12".into(),
                    font: Some(RunFont {
                        bold: true,
                        ..RunFont::default()
                    }),
                },
                TextRun {
                    text: " apples".into(),
                    font: None,
                },
            ],
            phonetic: String::new(),
        }
    }

    #[test]
    fn rich_text_is_text_and_undo_brings_its_runs_back() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let a1: CellRef = "A1".parse().unwrap();
        book.load_rich(s, a1, &rich());
        assert_eq!(book.display(s, a1).as_deref(), Some("12 apples"));
        assert_eq!(book.input(s, a1).as_deref(), Some("12 apples"));
        assert_eq!(book.rich_text(s, a1), Some(&rich()));
        // Typing over it leaves plain text; undo puts the runs back.
        let undo = book.apply(&[(s, a1, "pears".to_owned())]);
        assert_eq!(book.rich_text(s, a1), None);
        book.apply_inputs(&undo);
        assert_eq!(book.rich_text(s, a1), Some(&rich()));
        // Runs that add nothing are stored as plain text.
        let plain = RichText {
            runs: vec![TextRun {
                text: "7".into(),
                font: None,
            }],
            phonetic: String::new(),
        };
        book.apply_inputs(&[(s, a1, CellInput::Rich(plain))]);
        assert_eq!(book.rich_text(s, a1), None);
        assert_eq!(book.input(s, a1).as_deref(), Some("'7"));
        assert_eq!(book.display(s, a1).as_deref(), Some("7"));
    }

    #[test]
    fn sorting_and_moving_rows_carry_the_runs() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, "A1".parse().unwrap(), "zebra").unwrap();
        book.load_rich(s, "A2".parse().unwrap(), &rich());
        book.sort(
            s,
            crate::CellRange::new("A1".parse().unwrap(), "A2".parse().unwrap()),
            &[crate::SortKey::ascending(0)],
        )
        .unwrap();
        assert_eq!(book.rich_text(s, "A1".parse().unwrap()), Some(&rich()));
        book.edit_lines(s, crate::LineEdit::insert(crate::Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(book.rich_text(s, "A2".parse().unwrap()), Some(&rich()));
    }
}
