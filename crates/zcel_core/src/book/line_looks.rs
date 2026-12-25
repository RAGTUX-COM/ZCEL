//! The looks and number formats of whole columns and rows as files have
//! them: one entry for the line, and entries for the cells in it that
//! look otherwise. A format given to a column or a row in zcel is a layer
//! over a range, which this works those entries out from.

use std::collections::{BTreeMap, BTreeSet};

use super::{Book, Grid, area, cells_of};
use crate::{
    Axis, CellRange, CellRef, CellStyle, LineEdit, MAX_COLS, MAX_ROWS, NumberFormat, SheetId,
};

/// The number formats whole columns and rows have, as files record them;
/// a cell's own wins over its row's, which wins over its column's.
#[derive(Debug, Clone, Default)]
pub(super) struct LineFormats {
    pub cols: BTreeMap<u32, NumberFormat>,
    pub rows: BTreeMap<u32, NumberFormat>,
}

impl LineFormats {
    fn axis_mut(&mut self, axis: Axis) -> &mut BTreeMap<u32, NumberFormat> {
        match axis {
            Axis::Rows => &mut self.rows,
            Axis::Cols => &mut self.cols,
        }
    }

    pub fn at(&self, at: CellRef) -> Option<&NumberFormat> {
        self.rows.get(&at.row).or_else(|| self.cols.get(&at.col))
    }

    pub fn values(&self) -> impl Iterator<Item = &NumberFormat> {
        self.cols.values().chain(self.rows.values())
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut NumberFormat> {
        self.cols.values_mut().chain(self.rows.values_mut())
    }

    /// Moves the formats with their lines.
    pub fn shift(&mut self, edit: &LineEdit) {
        let formats = self.axis_mut(edit.axis);
        *formats = std::mem::take(formats)
            .into_iter()
            .filter_map(|(line, format)| Some((edit.map_line(line)?, format)))
            .collect();
    }
}

/// How cells look, and the number format they were given unless it is
/// General.
pub type Look = (CellStyle, Option<NumberFormat>);

/// A sheet's looks as files have them (see [`Book::saved_looks`]).
#[derive(Debug, Clone, Default)]
pub struct SavedLooks {
    /// The columns whose cells look otherwise than plain ones.
    pub cols: BTreeMap<u32, Look>,
    /// The rows whose cells look otherwise than their columns say, plain
    /// ones among them.
    pub rows: BTreeMap<u32, Look>,
    /// The cells that look otherwise than their row, or else their column,
    /// says, in row-major order.
    pub cells: Vec<CellRef>,
}

impl SavedLooks {
    /// How a cell looks by its row, or else its column, alone.
    pub fn lent(&self, at: CellRef) -> Option<&Look> {
        self.rows.get(&at.row).or_else(|| self.cols.get(&at.col))
    }

    /// Whether a cell with nothing said of it does not look plain.
    pub fn is_lent(&self, at: CellRef) -> bool {
        self.lent(at).is_some_and(|look| *look != Look::default())
    }
}

/// The most rows above a block that reaches the end of the sheet for its
/// columns to be given its look, and those rows theirs.
const MOST_ROWS_ABOVE: u32 = 100_000;

/// The most rows, and the most cells, whose looks are worked out for the
/// lines they are in, and the largest block whose cells are all listed;
/// past that only cells as far as the sheet is used are.
const MOST_LISTED: u64 = 500_000;

/// How a layer over a range is written.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// As its columns' look, but for the rows above it.
    Columns,
    Rows,
    Cells,
}

/// Works out [`SavedLooks`].
struct Lines<'a> {
    grid: &'a Grid,
    styles: Vec<Kind>,
    formats: Vec<Kind>,
    rows: BTreeSet<u32>,
    /// How far down columns' layers begin.
    above: u32,
}

impl<'a> Lines<'a> {
    fn new(grid: &'a Grid) -> Self {
        let mut lines = Self {
            grid,
            styles: Vec::new(),
            formats: Vec::new(),
            rows: BTreeSet::new(),
            above: 0,
        };
        lines.rows.extend(grid.row_styles.keys());
        lines.rows.extend(grid.line_formats.rows.keys());
        lines.styles = grid.styles.iter().map(|(r, _)| lines.kind(r)).collect();
        lines.formats = grid.formats.iter().map(|(r, _)| lines.kind(r)).collect();
        lines.rows.extend(0..lines.above);
        lines
    }

    fn kind(&mut self, range: &CellRange) -> Kind {
        if range.end.row == MAX_ROWS - 1
            && range.rows() >= MAX_ROWS / 2
            && range.start.row <= MOST_ROWS_ABOVE
        {
            self.above = self.above.max(range.start.row);
            return Kind::Columns;
        }
        let rows = self.rows.len() as u64 + u64::from(range.rows());
        if range.cols() >= MAX_COLS / 2 && rows <= MOST_LISTED {
            self.rows.extend(range.start.row..=range.end.row);
            return Kind::Rows;
        }
        Kind::Cells
    }

    /// The look of `at` by its row or column and the layers of the kinds
    /// that are `wanted`, whatever the cell's own.
    fn look(&self, at: CellRef, row: bool, wanted: impl Fn(Kind) -> bool) -> Look {
        let grid = self.grid;
        let own_row = grid.row_styles.get(&at.row).filter(|_| row);
        let base = own_row.or_else(|| grid.col_styles.get(&at.col));
        let mut style = base.copied().unwrap_or_default();
        for &i in grid.styles.hits(at).iter() {
            if wanted(self.styles[i as usize]) {
                grid.styles[i as usize].1.apply(&mut style);
            }
        }
        let hits = grid.formats.hits(at);
        let layer = hits
            .iter()
            .rev()
            .find(|i| wanted(self.formats[**i as usize]));
        let own_row = grid.line_formats.rows.get(&at.row).filter(|_| row);
        let format = layer
            .map(|i| &grid.formats[*i as usize].1)
            .or(own_row)
            .or_else(|| grid.line_formats.cols.get(&at.col));
        (style, given(format).cloned())
    }

    /// The sheet's columns in runs whose cells are alike in every row but
    /// for what single cells and blocks have.
    fn runs(&self) -> Vec<(u32, u32)> {
        let grid = self.grid;
        let mut starts = BTreeSet::from([0]);
        let styles = grid.styles.iter().map(|(r, _)| r).zip(&self.styles);
        let formats = grid.formats.iter().map(|(r, _)| r).zip(&self.formats);
        for (range, _) in styles.chain(formats).filter(|(_, k)| **k != Kind::Cells) {
            starts.extend([range.start.col, range.end.col + 1]);
        }
        let base = |col: u32| (grid.col_styles.get(&col), grid.line_formats.cols.get(&col));
        let keys = grid.col_styles.keys().chain(grid.line_formats.cols.keys());
        for col in keys.flat_map(|col| [*col, *col + 1]) {
            if col > 0 && base(col) != base(col - 1) {
                starts.insert(col);
            }
        }
        starts.remove(&MAX_COLS);
        let ends = starts.iter().skip(1).map(|start| start - 1);
        let ends: Vec<u32> = ends.chain([MAX_COLS - 1]).collect();
        starts.into_iter().zip(ends).collect()
    }
}

/// A format, unless it is General.
fn given(format: Option<&NumberFormat>) -> Option<&NumberFormat> {
    format.filter(|f| !f.is_plain_general())
}

impl Book {
    /// Gives a whole row or column a number format, as files record them.
    pub fn set_line_format(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        line: u32,
        format: Option<NumberFormat>,
    ) {
        if let Some(grid) = self.grid_mut(sheet) {
            let formats = grid.line_formats.axis_mut(axis);
            match format {
                Some(format) => formats.insert(line, format),
                None => formats.remove(&line),
            };
        }
        self.appearance_changed();
    }

    /// The rows or columns a file gave a look or a number format.
    pub(crate) fn formatted_lines(
        &self,
        sheet: SheetId,
        axis: Axis,
    ) -> impl Iterator<Item = u32> + '_ {
        self.grid(sheet).into_iter().flat_map(move |grid| {
            let (styles, formats) = match axis {
                Axis::Rows => (&grid.row_styles, &grid.line_formats.rows),
                Axis::Cols => (&grid.col_styles, &grid.line_formats.cols),
            };
            styles.keys().chain(formats.keys()).copied()
        })
    }

    /// The looks and number formats of a sheet as a file is to have them:
    /// those of whole columns and rows once, and the cells that differ.
    /// Excel writes them so: a block from some row on to the end of the
    /// sheet is its columns' look, the rows above it having the look they
    /// have as rows, and where rows and columns that were given looks
    /// cross, the cells say theirs. Blocks too large to list are listed
    /// as far as the sheet is used.
    pub fn saved_looks(&self, sheet: SheetId) -> SavedLooks {
        let mut out = SavedLooks::default();
        let Some(grid) = self.grid(sheet) else {
            return out;
        };
        let lines = Lines::new(grid);
        let runs = lines.runs();
        let last = MAX_ROWS - 1;
        let columns: Vec<Look> = runs
            .iter()
            .map(|(col, _)| {
                lines.look(CellRef::new(last, *col), false, |kind| {
                    kind == Kind::Columns
                })
            })
            .collect();
        for ((first, last), look) in runs.iter().zip(&columns) {
            if *look != Look::default() {
                out.cols.extend((*first..=*last).map(|c| (c, look.clone())));
            }
        }

        let mut extent = self.used_range(sheet);
        let blocks = grid.styles.iter().map(|(r, _)| *r).zip(&lines.styles);
        let blocks = blocks.chain(grid.formats.iter().map(|(r, _)| *r).zip(&lines.formats));
        let blocks: Vec<CellRange> = blocks
            .filter(|(_, kind)| **kind == Kind::Cells)
            .map(|(range, _)| range)
            .collect();
        let own = || grid.cell_styles.keys().chain(grid.cell_formats.keys());
        let small = blocks.iter().filter(|r| area(r) <= MOST_LISTED).copied();
        for range in small.chain(own().map(|at| CellRange::single(*at))) {
            extent = Some(extent.map_or(range, |e| e.union(&range)));
        }

        let mut cells: Vec<CellRef> = own().copied().collect();
        let mut crossings = 0;
        for &row in &lines.rows {
            let looks: Vec<Look> = runs
                .iter()
                .map(|(col, _)| {
                    lines.look(CellRef::new(row, *col), true, |kind| kind != Kind::Cells)
                })
                .collect();
            if looks == columns {
                continue;
            }
            // The row has the look most of its cells have.
            let width = |look: &Look| -> u32 {
                let alike = runs.iter().zip(&looks).filter(|(_, l)| *l == look);
                alike.map(|((first, last), _)| last - first + 1).sum()
            };
            let Some(most) = looks.iter().max_by_key(|look| width(look)) else {
                continue;
            };
            for ((first, last), _) in runs.iter().zip(&looks).filter(|(_, l)| *l != most) {
                let part = CellRange::new(CellRef::new(row, *first), CellRef::new(row, *last));
                crossings += area(&part);
                let part = if crossings <= MOST_LISTED {
                    Some(part)
                } else {
                    extent.and_then(|e| part.intersection(&e))
                };
                cells.extend(part.iter().flat_map(cells_of));
            }
            out.rows.insert(row, most.clone());
        }

        for range in blocks {
            let part = if area(&range) <= MOST_LISTED {
                Some(range)
            } else {
                extent.and_then(|e| range.intersection(&e))
            };
            cells.extend(part.iter().flat_map(cells_of));
        }
        cells.sort_unstable();
        cells.dedup();
        cells.retain(|at| {
            let style = self.style_at(sheet, *at);
            let format = given(self.applied_format(sheet, *at));
            match out.lent(*at) {
                Some((lent, number)) => style != *lent || format != number.as_ref(),
                None => !style.is_default() || format.is_some(),
            }
        });
        out.cells = cells;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, StylePatch};

    const S: SheetId = SheetId(0);

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn bold() -> StylePatch {
        StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        }
    }

    fn fill() -> StylePatch {
        StylePatch {
            fill: Some(Some(Color::rgb(0xFFFF00))),
            ..StylePatch::default()
        }
    }

    /// The columns, the rows and the cells, each with `b` for bold, `f`
    /// for a fill and `n` for a number format, runs of alike lines as one.
    fn said(book: &Book) -> String {
        let marks = |(style, format): &Look| {
            let mut out = String::new();
            for (on, mark) in [
                (style.bold, 'b'),
                (style.fill.is_some(), 'f'),
                (format.is_some(), 'n'),
            ] {
                out.extend(on.then_some(mark));
            }
            if out.is_empty() { "-".into() } else { out }
        };
        let looks = book.saved_looks(S);
        let lines = |lines: &BTreeMap<u32, Look>| {
            let mut runs: Vec<(u32, u32, String)> = Vec::new();
            for (line, look) in lines {
                match runs.last_mut() {
                    Some((_, last, was)) if *last + 1 == *line && *was == marks(look) => {
                        *last = *line;
                    }
                    _ => runs.push((*line, *line, marks(look))),
                }
            }
            let runs = runs
                .iter()
                .map(|(a, b, m)| format!("{}:{}{m}", a + 1, b + 1));
            runs.collect::<Vec<_>>().join(" ")
        };
        let cells = looks.cells.iter().map(|at| {
            let format = given(book.applied_format(S, *at)).cloned();
            format!("{at}{}", marks(&(book.style_at(S, *at), format)))
        });
        let cells = cells.collect::<Vec<_>>().join(" ");
        format!("{}|{}|{cells}", lines(&looks.cols), lines(&looks.rows))
    }

    /// The same as Excel 365 writes, but for the look of a row where
    /// columns look different and the cells in it that follow from that.
    #[test]
    fn whole_lines_are_said_once() {
        let mut book = Book::new();
        book.set_style(S, range("B1:B1048576"), fill());
        assert_eq!(said(&book), "2:2f||");
        book.set_style(S, range("A3:XFD3"), bold());
        assert_eq!(said(&book), "2:2f|3:3b|B3bf");
        // A cell given another look in the column, and one of the row
        // given its column's back.
        let plain = StylePatch {
            fill: Some(None),
            bold: Some(false),
            ..StylePatch::default()
        };
        book.set_style(S, range("B5"), plain);
        book.set_style(S, range("D3"), plain);
        assert_eq!(said(&book), "2:2f|3:3b|B3bf D3- B5-");
        book.set_format(S, range("C1:D1048576"), NumberFormat::new("0.00"));
        assert_eq!(said(&book), "2:2f 3:4n|3:3b|B3bf C3bn D3n B5-");
    }

    #[test]
    fn a_block_to_the_end_of_the_sheet_is_its_columns_look() {
        let mut book = Book::new();
        book.set_style(S, range("A5:XFD1048576"), fill());
        assert_eq!(said(&book), "1:16384f|1:4-|");
        let mut book = Book::new();
        book.set_style(S, range("B2:B1048576"), fill());
        assert_eq!(said(&book), "2:2f|1:1-|");
        // With a whole column beside it.
        book.set_style(S, range("D1:D1048576"), bold());
        assert_eq!(said(&book), "2:2f 4:4b|1:1-|D1b");
    }

    #[test]
    fn everything_with_one_look_is_one_entry_and_rows_add_to_it() {
        let mut book = Book::new();
        book.set_style(S, range("A1:XFD1048576"), fill());
        book.set_style(S, range("A3:XFD4"), bold());
        assert_eq!(said(&book), "1:16384f|3:4bf|");
        book.set_format(S, range("C3:XFD3"), NumberFormat::new("0.00"));
        assert_eq!(said(&book), "1:16384f|3:3bfn 4:4bf|A3bf B3bf");
    }

    /// Number formats of empty cells are kept too, and what is too large
    /// to list goes as far as the sheet is used.
    #[test]
    fn blocks_are_said_cell_by_cell() {
        let mut book = Book::new();
        book.set_format(S, range("B2:C2"), NumberFormat::new("0.00"));
        assert_eq!(said(&book), "||B2n C2n");
        book.set_style(S, range("A10:J800000"), bold());
        assert_eq!(said(&book), "||B2n C2n");
        book.set_input(S, "B11".parse().unwrap(), "1").unwrap();
        assert_eq!(said(&book), "||B2n C2n A10b B10b C10b A11b B11b C11b");
    }

    /// Read back, what a file says looks as it did.
    #[test]
    fn what_is_said_gives_the_looks_back() {
        use crate::book::spatial::tests::Rng;
        let mut rng = Rng::new(3);
        for _ in 0..60 {
            let mut book = Book::new();
            let mut ranges = Vec::new();
            for _ in 0..rng.below(7) {
                let (row, col) = (rng.below(6), rng.below(6));
                let range = match rng.below(5) {
                    0 => CellRange::columns(col, col + rng.below(3)),
                    1 => CellRange::rows_span(row, row + rng.below(3)),
                    2 => CellRange::new(CellRef::new(row, col), CellRef::new(MAX_ROWS - 1, col)),
                    3 => CellRange::new(CellRef::new(row, col), CellRef::new(row, MAX_COLS - 1)),
                    _ => CellRange::new(CellRef::new(row, col), CellRef::new(row + 1, col + 2)),
                };
                ranges.push(range);
                match rng.below(4) {
                    0 => book.set_format(S, range, NumberFormat::new("0.00")),
                    1 => book.set_format(S, range, NumberFormat::general()),
                    2 => drop(book.set_style(S, range, bold())),
                    _ => drop(book.set_style(S, range, fill())),
                }
            }
            let looks = book.saved_looks(S);
            let mut again = Book::new();
            for (axis, lines) in [(Axis::Cols, &looks.cols), (Axis::Rows, &looks.rows)] {
                for (line, (style, format)) in lines {
                    match axis {
                        Axis::Cols => again.set_col_style(S, *line, Some(*style)),
                        Axis::Rows => again.set_row_style(S, *line, Some(*style)),
                    }
                    let format = format.clone().unwrap_or_else(NumberFormat::general);
                    again.set_line_format(S, axis, *line, Some(format));
                }
            }
            for at in &looks.cells {
                again.set_cell_style(S, *at, Some(book.style_at(S, *at)));
                let format = given(book.applied_format(S, *at)).cloned();
                let format = format.unwrap_or_else(NumberFormat::general);
                again.set_cell_format(S, *at, Some(format));
            }
            for row in (0..10).chain([5000, MAX_ROWS - 1]) {
                for col in (0..10).chain([5000, MAX_COLS - 1]) {
                    let at = CellRef::new(row, col);
                    let look = |book: &Book| (book.style_at(S, at), book.format_at(S, at).cloned());
                    assert_eq!(look(&again), look(&book), "{at} of {ranges:?}");
                }
            }
        }
    }
}
