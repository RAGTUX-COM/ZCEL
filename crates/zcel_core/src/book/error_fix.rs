//! What the Error Checking dialog asks of the book besides the rules
//! (`error_check.rs`): the cells they mark, in order, and what would put
//! right the cell one marks.

use super::error_check::neighbour;
use super::{Addr, Book, Content, ErrorCheck, ErrorCheckOptions};
use crate::{CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, formula};

impl Book {
    /// The cells of `range` a rule marks, row by row, and the rule.
    pub fn marked_errors(
        &self,
        sheet: SheetId,
        range: CellRange,
        options: &ErrorCheckOptions,
    ) -> Vec<(CellRef, ErrorCheck)> {
        let Some(grid) = self.grid(sheet).filter(|_| options.background) else {
            return Vec::new();
        };
        grid.cells
            .range(range)
            .filter_map(|(at, _)| Some((at, self.error_check(sheet, at, options)?)))
            .collect()
    }

    /// The first cell from `from` on, itself included, that a rule marks,
    /// going row by row to the end of the sheet, or `back` to its start.
    pub fn marked_error_from(
        &self,
        sheet: SheetId,
        from: CellRef,
        back: bool,
        options: &ErrorCheckOptions,
    ) -> Option<(CellRef, ErrorCheck)> {
        let grid = self.grid(sheet)?;
        let mark = |at: CellRef| Some((at, self.error_check(sheet, at, options)?));
        let place = |at: CellRef| (at.row, at.col);
        let rows =
            |first, last| CellRange::new(CellRef::new(first, 0), CellRef::new(last, MAX_COLS - 1));
        if back {
            let before: Vec<CellRef> = grid
                .cells
                .range(rows(0, from.row))
                .map(|(at, _)| at)
                .filter(|at| place(*at) <= place(from))
                .collect();
            return before.into_iter().rev().find_map(mark);
        }
        grid.cells
            .range(rows(from.row, MAX_ROWS - 1))
            .map(|(at, _)| at)
            .filter(|at| place(*at) >= place(from))
            .find_map(mark)
    }

    /// The text typed in the cell, unless it holds something else.
    fn text_typed(&self, sheet: SheetId, at: CellRef) -> Option<&str> {
        match &self.cell(Addr { sheet, at })?.content {
            Content::Value(CellValue::Text(text)) => Some(text.trim()),
            _ => None,
        }
    }

    /// The number that the text in the cell reads as, for "Convert to
    /// Number".
    pub fn number_of_text(&self, sheet: SheetId, at: CellRef) -> Option<f64> {
        let text = self.text_typed(sheet, at)?;
        let (text, sign) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            Some(inside) => (inside, -1.),
            None => (text, 1.),
        };
        if let Some((CellValue::Number(n), _)) = CellValue::parse_input_in(text, self.date_system())
        {
            return Some(sign * n);
        }
        // A mixed fraction: `1 1/2`.
        let (whole, fraction) = text.split_once(' ')?;
        let (n, d) = fraction.trim().split_once('/')?;
        let [whole_n, n, d]: [f64; 3] = [whole.parse().ok()?, n.parse().ok()?, d.parse().ok()?];
        let sign = if whole.starts_with('-') { -sign } else { sign };
        (d != 0.).then(|| sign * (whole_n.abs() + n / d))
    }

    /// The text of a date with a 2-digit year in the cell, with `century`
    /// (`19` or `20`) before its year.
    pub fn text_date_in(&self, sheet: SheetId, at: CellRef, century: u8) -> Option<String> {
        let text = self.text_typed(sheet, at)?;
        let (date, year) = text.split_at_checked(text.len().checked_sub(2)?)?;
        year.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| format!("{date}{century}{year}"))
    }

    /// The formula that those on both sides of the cell agree on, as it
    /// is in the cell, and whether they are above and below it rather
    /// than left and right: what an inconsistent formula is put right by.
    pub fn formula_of_neighbours(&self, sheet: SheetId, at: CellRef) -> Option<(String, bool)> {
        let relative = |row: Option<u32>, col: Option<u32>| {
            let side = CellRef::new(row?, col?);
            let text = self.input(sheet, side)?;
            text.starts_with('=').then(|| formula::to_r1c1(&text, side))
        };
        let (row, col) = (Some(at.row), Some(at.col));
        let pairs = [
            (
                relative(at.row.checked_sub(1), col),
                relative(Some(at.row + 1), col),
                true,
            ),
            (
                relative(row, at.col.checked_sub(1)),
                relative(row, Some(at.col + 1)),
                false,
            ),
        ];
        pairs.into_iter().find_map(|(before, after, above)| {
            let before = before?;
            (after? == before).then(|| (formula::from_r1c1(&before, at), above))
        })
    }

    /// The cell's formula with its range grown over the numbers typed
    /// next to it at both ends: what a formula that omits cells is put
    /// right by.
    pub fn formula_including_cells(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        let text = self.input(sheet, at)?;
        let (range, step) = self.omitting_range(Addr { sheet, at }, &text)?;
        let grown = |mut end: CellRef, sign: i64| {
            while let Some(next) = neighbour(end, sign * step.0, sign * step.1)
                .filter(|next| *next != at && self.is_typed_number(sheet, *next))
            {
                end = next;
            }
            end
        };
        let wider = CellRange::new(grown(range.start, -1), grown(range.end, 1));
        // The range as written, not a part of a longer reference, the
        // same cells of another sheet or words in quotes.
        let written = range.to_string();
        let part_of_name = |c: char| c.is_alphanumeric() || matches!(c, '$' | '_' | '.' | '!');
        let start = text.match_indices(&written).map(|(i, _)| i).find(|&i| {
            text[..i].matches('"').count().is_multiple_of(2)
                && !text[..i].chars().next_back().is_some_and(part_of_name)
                && !text[i + written.len()..]
                    .chars()
                    .next()
                    .is_some_and(part_of_name)
        })?;
        let rest = &text[start + written.len()..];
        Some(format!("{}{wider}{rest}", &text[..start]))
    }

    /// The formula of the calculated column the cell is in, as it is
    /// for the cell's row: what an odd cell of the column is put right
    /// by.
    pub fn column_formula_at(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        let table = self.table_at(sheet, at)?;
        let data = table.data_range().filter(|d| d.contains(at))?;
        let column = table
            .columns
            .get((at.col - table.range.start.col) as usize)?;
        let kept = column.calculated_formula.as_ref()?;
        // The table keeps the formula as it is for the first data row. If
        // no other cell has it, rows were put in above since, and a
        // formula of another row says what it is now.
        let kept = formula::to_r1c1(&format!("={kept}"), CellRef::new(data.start.row, at.col));
        let mut beside = None;
        for row in (data.start.row..=data.end.row).filter(|row| *row != at.row) {
            let side = CellRef::new(row, at.col);
            let Some(text) = self.input(sheet, side).filter(|t| t.starts_with('=')) else {
                continue;
            };
            let relative = formula::to_r1c1(&text, side);
            if relative == kept {
                beside = None;
                break;
            }
            beside.get_or_insert(relative);
        }
        Some(formula::from_r1c1(&beside.unwrap_or(kept), at))
    }

    /// The number format of the cell that the formula here, one
    /// reference, reads: what a misleading number format is put right
    /// by.
    pub fn format_read_by(&self, sheet: SheetId, at: CellRef) -> Option<NumberFormat> {
        let (on, read) = self.misleading_source(Addr { sheet, at })?;
        Some(
            self.format_at(on, read)
                .cloned()
                .unwrap_or_else(NumberFormat::general),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(cells: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in cells {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        (book, sheet)
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn the_cells_marked_are_met_row_by_row_both_ways() {
        let (b, s) = book(&[("C1", "'7"), ("A2", "=1/0"), ("B2", "8"), ("A3", "'9")]);
        let options = ErrorCheckOptions::default();
        let next = |from: &str, back: bool| {
            b.marked_error_from(s, at(from), back, &options)
                .map(|(at, _)| at.to_string())
        };
        assert_eq!(next("A1", false).as_deref(), Some("C1"));
        assert_eq!(next("C1", false).as_deref(), Some("C1"));
        assert_eq!(next("D1", false).as_deref(), Some("A2"));
        assert_eq!(next("B3", false), None);
        assert_eq!(next("D2", true).as_deref(), Some("A2"));
        assert_eq!(next("B1", true), None);
        let all = b.marked_errors(s, CellRange::new(at("A1"), at("C3")), &options);
        assert_eq!(
            all,
            [
                (at("C1"), ErrorCheck::NumberAsText),
                (at("A2"), ErrorCheck::EvaluatesToError),
                (at("A3"), ErrorCheck::NumberAsText),
            ]
        );
        let mut off = options;
        off.background = false;
        assert!(
            b.marked_errors(s, CellRange::new(at("A1"), at("C3")), &off)
                .is_empty()
        );
    }

    #[test]
    fn text_becomes_the_number_or_the_date_it_reads_as() {
        let cases = [
            ("'123", Some(123.)),
            ("' 1,234.5 ", Some(1234.5)),
            ("'12%", Some(0.12)),
            ("'(7)", Some(-7.)),
            ("'1 1/2", Some(1.5)),
            ("'-2 1/4", Some(-2.25)),
            ("'abc", None),
            ("12", None),
        ];
        for (input, number) in cases {
            let (b, s) = book(&[("A1", input)]);
            assert_eq!(b.number_of_text(s, at("A1")), number, "{input}");
        }
        let (b, s) = book(&[("A1", "'1/5/25"), ("A2", "'é")]);
        assert_eq!(b.text_date_in(s, at("A1"), 19).as_deref(), Some("1/5/1925"));
        assert_eq!(b.text_date_in(s, at("A1"), 20).as_deref(), Some("1/5/2025"));
        assert_eq!(b.text_date_in(s, at("A2"), 20), None);
    }

    #[test]
    fn the_neighbours_formula_is_moved_to_the_cell() {
        let (b, s) = book(&[("B1", "=A1*2"), ("B2", "=A2*3"), ("B3", "=A3*2")]);
        assert_eq!(
            b.error_check(s, at("B2"), &ErrorCheckOptions::default()),
            Some(ErrorCheck::InconsistentFormula)
        );
        assert_eq!(
            b.formula_of_neighbours(s, at("B2")),
            Some(("=A2*2".to_owned(), true))
        );
        let (b, s) = book(&[("A2", "=A1*2"), ("B2", "=B1"), ("C2", "=C1*2")]);
        assert_eq!(
            b.formula_of_neighbours(s, at("B2")),
            Some(("=B1*2".to_owned(), false))
        );
        assert_eq!(b.formula_of_neighbours(s, at("A1")), None);
    }

    #[test]
    fn a_range_grows_over_the_numbers_beside_it() {
        let numbers = [
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("A4", "4"),
            ("A5", "5"),
        ];
        let mut cells = numbers.to_vec();
        cells.extend([("A6", "=SUM(A2:A3)"), ("C1", "=SUM(A2:A3)+LEN(\"A2:A3\")")]);
        let (b, s) = book(&cells);
        // Up to the formula's own cell, and not past it.
        assert_eq!(
            b.formula_including_cells(s, at("A6")).as_deref(),
            Some("=SUM(A1:A5)")
        );
        assert_eq!(
            b.formula_including_cells(s, at("C1")).as_deref(),
            Some("=SUM(A1:A5)+LEN(\"A2:A3\")")
        );
        // Not the words in quotes, nor the same cells of another sheet.
        let (mut b, s) = book(&numbers);
        b.add_sheet(Some("Other"), None).unwrap();
        for (input, fixed) in [
            ("=LEN(\"A2:A3\")+SUM(A2:A3)", "=LEN(\"A2:A3\")+SUM(A1:A5)"),
            (
                "=SUM(Other!A2:A3)+SUM(A2:A3)",
                "=SUM(Other!A2:A3)+SUM(A1:A5)",
            ),
        ] {
            b.set_input(s, at("C1"), input).unwrap();
            let grown = b.formula_including_cells(s, at("C1"));
            assert_eq!(grown.as_deref(), Some(fixed));
        }
        let (b, s) = book(&[("B1", "1"), ("C1", "2"), ("D1", "3"), ("F1", "=SUM(B1:C1)")]);
        assert_eq!(
            b.formula_including_cells(s, at("F1")).as_deref(),
            Some("=SUM(B1:D1)")
        );
        // Nothing is left out: nothing to put right.
        let (b, s) = book(&[("A1", "1"), ("A2", "2"), ("A3", "=SUM(A1:A2)")]);
        assert_eq!(b.formula_including_cells(s, at("A3")), None);
    }

    #[test]
    fn a_columns_formula_is_given_for_the_row() {
        let (mut b, s) = book(&[
            ("A1", "N"),
            ("B1", "Dbl"),
            ("A2", "1"),
            ("A3", "2"),
            ("A4", "3"),
            ("A5", "4"),
            ("B2", "=A2+100"),
            ("B3", "=A3*2"),
            ("B4", "=A4*2"),
            ("B5", "9"),
        ]);
        let columns = ["N", "Dbl"].map(|name| crate::TableColumn {
            name: name.to_owned(),
            calculated_formula: (name == "Dbl").then(|| "A2*2".to_owned()),
            ..Default::default()
        });
        let range = CellRange::new(at("A1"), at("B5"));
        b.add_table(crate::Table::new(s, "T", range, columns.to_vec()))
            .unwrap();
        // Not the formula of the odd cell above.
        let given = |b: &Book, cell| b.column_formula_at(s, at(cell));
        assert_eq!(given(&b, "B5").as_deref(), Some("=A5*2"));
        // With no formula left in the column, the one the table keeps.
        for cell in ["B2", "B3", "B4"] {
            b.set_input(s, at(cell), "7").unwrap();
        }
        assert_eq!(given(&b, "B4").as_deref(), Some("=A4*2"));
    }

    #[test]
    fn a_misleading_format_is_put_right_by_the_format_read() {
        let (mut b, s) = book(&[("A1", "45000"), ("B1", "=A1"), ("B2", "=A1+1")]);
        b.set_format(
            s,
            CellRange::single(at("A1")),
            NumberFormat::new("m/d/yyyy"),
        );
        assert_eq!(
            b.format_read_by(s, at("B1")),
            Some(NumberFormat::new("m/d/yyyy"))
        );
        assert_eq!(b.format_read_by(s, at("B2")), None);
        b.set_format(
            s,
            CellRange::single(at("B1")),
            NumberFormat::new("m/d/yyyy"),
        );
        assert_eq!(b.format_read_by(s, at("B1")), None);
    }
}
