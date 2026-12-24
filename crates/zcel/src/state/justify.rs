//! Fill > Justify on the grid: the text down the selection's first
//! column broken again to the selection's width
//! ([`zcel_core::justify`]), as one undoable step. The lines may need
//! more rows than are selected; Excel asks before it writes below the
//! selection, so the lines are worked out first ([`GridState::justify`])
//! and written after ([`GridState::write_justified`]).

use zcel_core::{CellRef, CellStyle, CellValue, MAX_ROWS, SheetId};

use super::GridState;

/// What Excel says of a number, a logical value or a formula among the
/// cells to justify.
pub const JUSTIFY_NOT_TEXT: &str = "Cannot justify cells containing numbers or formulas.";
/// What Excel asks before lines go below the selection.
pub const JUSTIFY_BELOW: &str = "Text will extend below selected range.";

/// What a line of text has to leave free of the selection's width, in
/// pixels at 100 %. Excel's own was narrowed down with runs of digits in
/// columns of 4 to 20 characters: between two and four pixels.
const JUSTIFY_MARGIN: f32 = 3.;

/// The cells Fill > Justify is about to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Justified {
    edits: Vec<(SheetId, CellRef, String)>,
    /// Whether lines go below the selection, over what is there.
    pub below: bool,
}

/// `text` as an input that gives it again as text.
fn text_input(text: &str) -> String {
    match CellValue::parse_input(text) {
        Some(CellValue::Text(_)) if !text.starts_with('\'') => text.to_owned(),
        _ if text.is_empty() => String::new(),
        _ => format!("'{text}"),
    }
}

impl GridState {
    /// Works out Fill > Justify for the selection: the text down its
    /// first column, joined, in lines that fit across all its columns.
    /// `measure` gives the width of a line in a cell's font, in pixels
    /// at 100 %; the font is the first text's. `None` when there is no
    /// text to justify.
    pub fn justify(
        &mut self,
        mut measure: impl FnMut(&str, &CellStyle) -> f32,
    ) -> Result<Option<Justified>, &'static str> {
        if !self.commit() {
            return Ok(None);
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let sheet = self.sheet;
        let selection = self.selection();
        let col = selection.start.col;
        // Whole columns are read as far as the sheet holds anything.
        let last = self
            .book
            .used_range(sheet)
            .map_or(selection.start.row, |used| used.end.row)
            .clamp(selection.start.row, selection.end.row);
        let rows = (last - selection.start.row + 1) as usize;
        let mut texts: Vec<String> = Vec::with_capacity(rows);
        let mut style = None;
        for row in selection.start.row..=last {
            let at = CellRef::new(row, col);
            match self.book.get(sheet, at) {
                _ if self.book.is_formula(sheet, at) => return Err(JUSTIFY_NOT_TEXT),
                None => texts.push(String::new()),
                Some(CellValue::Text(text)) => {
                    style.get_or_insert_with(|| self.book.style_at(sheet, at));
                    texts.push(text.clone());
                }
                Some(_) => return Err(JUSTIFY_NOT_TEXT),
            }
        }
        let Some(style) = style else {
            return Ok(None);
        };
        let width: f32 = (col..=selection.end.col)
            .map(|c| self.col_width_at(c, 1.))
            .sum();
        let room = width - JUSTIFY_MARGIN;
        let cells: Vec<&str> = texts.iter().map(String::as_str).collect();
        let lines = zcel_core::justify::justify(&cells, |line| measure(line, &style) <= room);
        if selection.start.row as usize + lines.len() > MAX_ROWS as usize {
            return Err("The text needs more rows than the sheet has below the selection");
        }
        // Every cell read is written, or emptied when the lines end
        // above it; lines past the selection go over what is there.
        let edits = (0..lines.len().max(rows))
            .filter_map(|i| {
                let at = CellRef::new(selection.start.row + i as u32, col);
                let line = lines.get(i).map_or("", String::as_str);
                let now = self.book.get(sheet, at);
                let same = match now {
                    None => line.is_empty(),
                    Some(CellValue::Text(text)) => text == line && !self.book.is_formula(sheet, at),
                    Some(_) => false,
                };
                (!same).then(|| (sheet, at, text_input(line)))
            })
            .collect();
        Ok(Some(Justified {
            edits,
            below: lines.len() > selection.rows() as usize,
        }))
    }

    /// Writes what [`GridState::justify`] worked out, as one undoable
    /// step.
    pub fn write_justified(&mut self, justified: Justified) {
        self.apply(justified.edits);
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRange};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    /// Justifies with every character seven pixels wide, and writes.
    fn run(s: &mut GridState) -> Result<Option<bool>, &'static str> {
        let justified = s.justify(|line, _| line.chars().count() as f32 * 7.)?;
        Ok(justified.map(|j| {
            let below = j.below;
            s.write_justified(j);
            below
        }))
    }

    /// The inputs of the cells that hold anything in A1:C12.
    fn held(s: &GridState) -> Vec<String> {
        let range = CellRange::new(at("A1"), at("C12"));
        let mut cells: Vec<(CellRef, String)> = s
            .book
            .inputs_in(s.sheet, range)
            .into_iter()
            .map(|(at, input)| (at, input.into_owned()))
            .collect();
        cells.sort_by_key(|(at, _)| (at.col, at.row));
        cells
            .into_iter()
            .map(|(at, input)| format!("{at}={input}"))
            .collect()
    }

    #[test]
    fn justify_rewrites_the_first_column_to_the_selections_width() {
        // The cells are those `Range.Justify` left for the same texts;
        // where its lines break depends on the font, so the widths here
        // are chosen to break where Excel's default column did.
        let fox = "The quick brown fox jumps over the lazy dog";
        let mut s = state(&[("A1", fox)]);
        s.set_col_width(0, 80.);
        select(&mut s, "A1:A10");
        assert_eq!(run(&mut s), Ok(Some(false)));
        assert_eq!(
            held(&s),
            [
                "A1=The quick",
                "A2=brown fox",
                "A3=jumps over",
                "A4=the lazy",
                "A5=dog"
            ]
        );
        s.undo();
        assert_eq!(held(&s), [format!("A1={fox}")], "one step");

        // The width is all the selection's columns'; cells left over are
        // emptied, those under the selection stay.
        let mut s = state(&[
            ("A1", "a"),
            ("A2", "b"),
            ("A3", "c"),
            ("A4", "d"),
            ("A5", "e"),
        ]);
        select(&mut s, "A1:C4");
        assert_eq!(run(&mut s), Ok(Some(false)));
        assert_eq!(held(&s), ["A1=a b c d", "A5=e"]);

        // Only the first column is read.
        let mut s = state(&[
            ("A1", "outside"),
            ("B1", "right side text"),
            ("B2", "more right"),
        ]);
        s.set_col_width(1, 80.);
        s.set_col_width(2, 80.);
        select(&mut s, "B1:C6");
        assert_eq!(run(&mut s), Ok(Some(false)));
        assert_eq!(
            held(&s),
            ["A1=outside", "B1=right side text more", "B2=right"]
        );

        // An empty cell keeps two paragraphs apart.
        let mut s = state(&[
            ("A1", "one two three four"),
            ("A2", "five"),
            ("A4", "six seven eight nine ten"),
            ("A5", "eleven"),
        ]);
        s.set_col_width(0, 80.);
        select(&mut s, "A1:A12");
        assert_eq!(run(&mut s), Ok(Some(false)));
        assert_eq!(
            held(&s),
            [
                "A1=one two",
                "A2=three four",
                "A3=five",
                "A5=six seven",
                "A6=eight nine",
                "A7=ten eleven"
            ]
        );
    }

    #[test]
    fn justify_says_when_lines_go_below_and_refuses_what_is_not_text() {
        let fox = "The quick brown fox jumps over the lazy dog";
        let mut s = state(&[("A1", fox), ("A2", "below"), ("A4", "keep"), ("B3", "b3")]);
        s.set_col_width(0, 80.);
        select(&mut s, "A1:A2");
        let justified = s
            .justify(|line, _| line.chars().count() as f32 * 7.)
            .unwrap()
            .unwrap();
        assert!(justified.below);
        assert_eq!(held(&s).len(), 4, "nothing is written before the answer");
        s.write_justified(justified);
        assert_eq!(
            held(&s),
            [
                "A1=The quick",
                "A2=brown fox",
                "A3=jumps over",
                "A4=the lazy",
                "A5=dog below",
                "B3=b3"
            ]
        );
        // One cell selected is justified alone.
        let mut s = state(&[("A1", fox), ("A2", "below"), ("A7", "keep")]);
        s.set_col_width(0, 80.);
        select(&mut s, "A1");
        assert_eq!(run(&mut s), Ok(Some(true)));
        assert_eq!(
            held(&s),
            [
                "A1=The quick",
                "A2=brown fox",
                "A3=jumps over",
                "A4=the lazy",
                "A5=dog",
                "A7=keep"
            ]
        );
        for other in ["5", "=\"x\"&\"y\"", "TRUE"] {
            let mut s = state(&[("A1", "text"), ("A2", other), ("A3", "more")]);
            select(&mut s, "A1:C6");
            assert_eq!(run(&mut s), Err(JUSTIFY_NOT_TEXT), "{other}");
            assert_eq!(held(&s).len(), 3);
        }
        // Several areas are refused, and no text is nothing to do.
        let mut s = state(&[("A1", "one two"), ("C1", "three")]);
        crate::state::areas::tests::selecting(&mut s, "A1:A5,C1:C5");
        assert_eq!(run(&mut s), Err(crate::state::MULTIPLE_SELECTIONS));
        select(&mut s, "E1:E5");
        assert_eq!(run(&mut s), Ok(None));
        // A line that reads as a number stays text.
        let mut s = state(&[("A1", "about 12345678901 or so")]);
        s.set_col_width(0, 80.);
        select(&mut s, "A1:A5");
        assert_eq!(run(&mut s), Ok(Some(false)));
        assert_eq!(held(&s), ["A1=about", "A2='12345678901", "A3=or so"]);
    }
}
