//! What Review > Check Performance finds and clears: formatting on empty
//! cells away from a sheet's data, which a file stores and Excel reads
//! cell by cell. Which cells count was read from Excel 365's own pane
//! (2026-12-24):
//!
//! - Excel keeps rows in blocks of 16. An empty cell among a block's
//!   filled ones, inside the smallest range that holds them, is left; any
//!   other formatted one is excess. So a coloured gap in a table is left,
//!   and the same gap across two blocks is not.
//! - Whole rows without data are excess with their heights and when they
//!   are hidden. Whole columns, and the width of columns, never are, nor
//!   are rows hidden to the end of the sheet, which a file says once.
//! - Cells in the print area, in merged cells and in tables are left, and
//!   so is a protected sheet.
//! - Only the formatting goes: notes, validation and conditional formats
//!   stay.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::accessibility::stack;
use super::styles::CellStyles;
use super::{Book, Grid, RowHeight};
use crate::{CellRange, CellRef, CellStyle, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, StylePatch};

/// Rows Excel keeps together.
const BLOCK: u32 = 16;
/// The most cells of one formatted range that are looked at one by one.
/// Larger ones are left alone but for what reaches past the data below
/// and beside it.
const MOST_CELLS: u64 = 4_000_000;

/// Kinds of formatting, as bits, in the order the pane names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Excess(u16);

impl Excess {
    const NUMBER: u16 = 1;
    const TEXT: u16 = 2;
    const ALIGNMENT: u16 = 4;
    const FILL: u16 = 8;
    const BORDER: u16 = 16;
    const PROTECTION: u16 = 32;
    const HEIGHT: u16 = 64;
    const HIDDEN: u16 = 128;

    /// What there is to remove, as the pane says it.
    pub fn label(self) -> String {
        let names = [
            (Self::NUMBER, "number format"),
            (Self::TEXT, "text properties"),
            (Self::ALIGNMENT, "text alignment"),
            (Self::FILL, "fill color"),
            (Self::BORDER, "cell border"),
            (Self::PROTECTION, "cell protection"),
            (Self::HEIGHT, "row height"),
            (Self::HIDDEN, "row visibility"),
        ];
        let names: Vec<&str> = names
            .iter()
            .filter(|(bit, _)| self.0 & bit != 0)
            .map(|(_, name)| *name)
            .collect();
        format!("Remove {}", names.join(", "))
    }

    /// How `style` differs from `base`, the look of the cell's column.
    fn between(style: &CellStyle, base: &CellStyle) -> Self {
        let mut bits = 0;
        let mut set = |bit, differs: bool| bits |= if differs { bit } else { 0 };
        let text = |s: &CellStyle| {
            (
                (s.font_family, s.font_size, s.bold, s.italic),
                (s.underline, s.strikethrough, s.font_color, s.script),
                s.named_style,
            )
        };
        set(Self::TEXT, text(style) != text(base));
        let align = |s: &CellStyle| {
            (
                (s.h_align, s.v_align, s.wrap, s.shrink),
                (s.indent, s.rotation, s.reading_order),
            )
        };
        set(Self::ALIGNMENT, align(style) != align(base));
        let fill = |s: &CellStyle| (s.fill, s.fill_pattern, s.fill_background, s.gradient);
        set(Self::FILL, fill(style) != fill(base));
        set(Self::BORDER, style.borders != base.borders);
        let guard = |s: &CellStyle| (s.unlocked, s.formula_hidden, s.checkbox);
        set(Self::PROTECTION, guard(style) != guard(base));
        Self(bits)
    }
}

/// Cells of a sheet with formatting they have no use for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcessCells {
    /// Whole rows are ranges of every column.
    pub range: CellRange,
    pub excess: Excess,
}

impl ExcessCells {
    /// How many cells it counts as; a whole row is one, there being one
    /// thing to take away.
    pub fn count(&self) -> u64 {
        let across = match self.range.cols() {
            MAX_COLS => 1,
            cols => u64::from(cols),
        };
        across * u64::from(self.range.rows())
    }
}

/// How a sheet's cells and rows looked, kept to give it back.
#[derive(Debug, Clone)]
pub struct SheetLooks {
    sheet: SheetId,
    formats: Vec<(CellRange, NumberFormat)>,
    cell_formats: HashMap<CellRef, NumberFormat>,
    styles: Vec<(CellRange, StylePatch)>,
    cell_styles: CellStyles,
    row_styles: BTreeMap<u32, CellStyle>,
    line_formats: super::line_looks::LineFormats,
    row_heights: BTreeMap<u32, RowHeight>,
    hidden_rows: super::LineSet,
}

/// The parts of `range` outside `hole`.
fn outside(range: CellRange, hole: &CellRange) -> Vec<CellRange> {
    let Some(cut) = range.intersection(hole) else {
        return vec![range];
    };
    let mut parts = Vec::new();
    let mut add = |r0: u32, c0: u32, r1: u32, c1: u32| {
        parts.push(CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1)));
    };
    let (a, b) = (range.start, range.end);
    if cut.start.row > a.row {
        add(a.row, a.col, cut.start.row - 1, b.col);
    }
    if cut.start.col > a.col {
        add(cut.start.row, a.col, cut.end.row, cut.start.col - 1);
    }
    if cut.end.col < b.col {
        add(cut.start.row, cut.end.col + 1, cut.end.row, b.col);
    }
    if cut.end.row < b.row {
        add(cut.end.row + 1, a.col, b.row, b.col);
    }
    parts
}

fn without<T: Clone>(layers: &[(CellRange, T)], holes: &[CellRange]) -> Vec<(CellRange, T)> {
    // From the top down, each with how far down it or one before it
    // reaches: a file can have a hundred thousand of each.
    let mut holes: Vec<(CellRange, u32)> = holes.iter().map(|h| (*h, h.end.row)).collect();
    holes.sort_by_key(|(h, _)| h.start.row);
    let mut lowest = 0;
    for (_, down_to) in &mut holes {
        lowest = lowest.max(*down_to);
        *down_to = lowest;
    }
    let mut out = Vec::with_capacity(layers.len());
    for (range, what) in layers {
        // A whole column keeps its look under the holes.
        if range.rows() == MAX_ROWS {
            out.push((*range, what.clone()));
            continue;
        }
        let mut parts = vec![*range];
        let first = holes.partition_point(|(_, down_to)| *down_to < range.start.row);
        let beside = holes[first..]
            .iter()
            .take_while(|(h, _)| h.start.row <= range.end.row);
        for (hole, _) in beside {
            if range.intersection(hole).is_some() {
                parts = parts.into_iter().flat_map(|p| outside(p, hole)).collect();
            }
        }
        out.extend(parts.into_iter().map(|p| (p, what.clone())));
    }
    out
}

/// The cells of a sheet whose formatting is left: those among its data.
struct Kept {
    /// By block of rows, the range round what the block holds.
    blocks: HashMap<u32, CellRange>,
    ranges: Vec<CellRange>,
    /// The rows merged cells reach.
    merged: BTreeSet<u32>,
}

/// The first of the rows hidden to the end of the sheet, where they are
/// most of it: the file has them in one attribute, so they cost nothing,
/// and clearing them would show a million empty rows.
fn hidden_rest(grid: &Grid) -> u32 {
    match grid.hidden_rows.run_at(MAX_ROWS - 1) {
        Some((first, _)) if first <= MAX_ROWS / 2 => first,
        _ => MAX_ROWS,
    }
}

impl Kept {
    fn add(&mut self, range: CellRange) {
        for block in range.start.row / BLOCK..=range.end.row / BLOCK {
            let rows = CellRange::rows_span(block * BLOCK, block * BLOCK + BLOCK - 1);
            if let Some(part) = range.intersection(&rows) {
                self.blocks
                    .entry(block)
                    .and_modify(|r| *r = r.union(&part))
                    .or_insert(part);
            }
        }
    }

    fn has(&self, at: CellRef) -> bool {
        self.blocks
            .get(&(at.row / BLOCK))
            .is_some_and(|r| r.contains(at))
            || self.ranges.iter().any(|r| r.contains(at))
    }

    fn has_row(&self, row: u32) -> bool {
        self.blocks
            .get(&(row / BLOCK))
            .is_some_and(|r| r.contains_row(row))
            || self.merged.contains(&row)
            || self.ranges.iter().any(|r| r.contains_row(row))
    }
}

impl Book {
    fn kept_looks(&self, sheet: SheetId, grid: &Grid) -> Kept {
        let mut kept = Kept {
            blocks: HashMap::new(),
            ranges: self.print_setup(sheet).into_owned().print_area,
            merged: self
                .merges(sheet)
                .iter()
                .flat_map(|m| m.start.row..=m.end.row)
                .collect(),
        };
        for at in grid.cells.keys() {
            kept.add(CellRange::single(at));
        }
        for area in self.spill_areas(sheet) {
            kept.add(area);
        }
        kept.ranges
            .extend(self.tables_on(sheet).map(|table| table.range));
        let pivots = self.pivot_tables().iter().filter(|p| p.sheet == sheet);
        kept.ranges.extend(pivots.map(|p| p.range));
        kept
    }

    /// The formatting on a sheet that nothing needs, row by row.
    pub fn excess_formatting(&self, sheet: SheetId) -> Vec<ExcessCells> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        if self.sheet_protection(sheet).is_some() {
            return Vec::new();
        }
        let kept = self.kept_looks(sheet, grid);
        let whole = |r: &CellRange| r.rows() == MAX_ROWS || r.cols() == MAX_COLS;
        let area = |r: &CellRange| u64::from(r.rows()) * u64::from(r.cols());

        // The empty cells with formatting of their own, or a range's.
        let mut cells: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut add = |at: CellRef| {
            if !kept.has(at) && self.merge_at(sheet, at).is_none() {
                cells.insert((at.row, at.col));
            }
        };
        grid.cell_styles.keys().copied().for_each(&mut add);
        grid.cell_formats.keys().copied().for_each(&mut add);
        let styled = grid.styles.iter().map(|(r, _)| *r);
        let formatted = grid.formats.iter().map(|(r, _)| *r);
        for range in styled.chain(formatted) {
            if whole(&range) || area(&range) > MOST_CELLS {
                continue;
            }
            for row in range.start.row..=range.end.row {
                (range.start.col..=range.end.col).for_each(|col| add(CellRef::new(row, col)));
            }
        }

        // What a column's cells look like by the column alone.
        let mut columns: HashMap<u32, (CellStyle, Option<NumberFormat>)> = HashMap::new();
        let mut column = |col: u32| {
            columns
                .entry(col)
                .or_insert_with(|| {
                    let all = CellRange::columns(col, col);
                    let over = |r: &CellRange| r.intersection(&all) == Some(all);
                    let mut style = grid.col_styles.get(&col).copied().unwrap_or_default();
                    for (_, patch) in grid.styles.iter().filter(|(r, _)| over(r)) {
                        patch.apply(&mut style);
                    }
                    let format = grid.formats.iter().rev().find(|(r, _)| over(r));
                    let format = format.map(|(_, f)| f);
                    let format = format.or_else(|| grid.line_formats.cols.get(&col));
                    (style, format.cloned())
                })
                .clone()
        };
        let mut runs: Vec<(CellRange, Excess)> = Vec::new();
        for (row, col) in cells {
            let at = CellRef::new(row, col);
            let (base, format) = column(col);
            let mut excess = Excess::between(&self.style_at(sheet, at), &base);
            let plain = |f: Option<&NumberFormat>| {
                f.filter(|f| !f.is_plain_general())
                    .map(|f| f.code().to_owned())
            };
            if plain(self.applied_format(sheet, at)) != plain(format.as_ref()) {
                excess.0 |= Excess::NUMBER;
            }
            if excess.0 == 0 {
                continue;
            }
            match runs.last_mut() {
                Some((run, had))
                    if *had == excess && run.end.row == row && run.end.col + 1 == col =>
                {
                    run.end.col = col;
                }
                _ => runs.push((CellRange::single(at), excess)),
            }
        }

        // Whole rows past the data.
        let mut rows: BTreeMap<u32, u16> = BTreeMap::new();
        let mut add = |row: u32, bits: u16| {
            if bits != 0 && !kept.has_row(row) {
                *rows.entry(row).or_default() |= bits;
            }
        };
        for (row, height) in &grid.row_heights {
            add(*row, if height.custom { Excess::HEIGHT } else { 0 });
        }
        for row in grid.hidden_rows.range(..hidden_rest(grid)) {
            add(row, Excess::HIDDEN);
        }
        let plain = CellStyle::default();
        for (row, style) in &grid.row_styles {
            add(*row, Excess::between(style, &plain).0);
        }
        for (row, format) in &grid.line_formats.rows {
            if !format.is_plain_general() {
                add(*row, Excess::NUMBER);
            }
        }
        for (range, patch) in &grid.styles {
            if range.cols() == MAX_COLS && range.rows() < MAX_ROWS {
                let mut style = plain;
                patch.apply(&mut style);
                let bits = Excess::between(&style, &plain).0;
                (range.start.row..=range.end.row).for_each(|row| add(row, bits));
            }
        }
        for (range, format) in &grid.formats {
            if range.cols() == MAX_COLS && range.rows() < MAX_ROWS && !format.is_plain_general() {
                (range.start.row..=range.end.row).for_each(|row| add(row, Excess::NUMBER));
            }
        }
        // A row taken whole takes its cells with it.
        runs.retain(|(run, _)| !rows.contains_key(&run.start.row));
        runs.extend(
            rows.into_iter()
                .map(|(row, bits)| (CellRange::rows_span(row, row), Excess(bits))),
        );
        runs.sort_by_key(|(r, _)| (r.start.row, r.start.col));
        stack(runs.into_iter())
            .into_iter()
            .map(|(range, excess)| ExcessCells { range, excess })
            .collect()
    }

    /// Takes the formatting off cells [`Book::excess_formatting`] found on
    /// a sheet. Returns how it looked, for [`Book::swap_looks`].
    pub fn clear_excess(&mut self, sheet: SheetId, found: &[ExcessCells]) -> Option<SheetLooks> {
        let grid = self.grid_mut(sheet)?;
        let was = SheetLooks::of(sheet, grid);
        let holes: Vec<CellRange> = found.iter().map(|f| f.range).collect();
        grid.formats = without(&was.formats, &holes).into();
        grid.styles = without(&was.styles, &holes).into();
        // By row, for the many cells a file can have formatted.
        let mut by_row: BTreeMap<u32, Vec<CellRange>> = BTreeMap::new();
        for hole in &holes {
            for row in hole.start.row..=hole.end.row {
                by_row.entry(row).or_default().push(*hole);
            }
        }
        let rest = hidden_rest(grid);
        let gone = |at: &CellRef| {
            by_row
                .get(&at.row)
                .is_some_and(|holes| holes.iter().any(|h| h.contains(*at)))
        };
        grid.cell_formats.retain(|at, _| !gone(at));
        let styled: Vec<CellRef> = grid
            .cell_styles
            .keys()
            .filter(|at| gone(at))
            .copied()
            .collect();
        for at in styled {
            grid.cell_styles.remove(&at);
        }
        for (row, holes) in &by_row {
            if holes.iter().any(|h| h.cols() == MAX_COLS) {
                grid.row_styles.remove(row);
                grid.line_formats.rows.remove(row);
                grid.row_heights.remove(row);
                if *row < rest {
                    grid.hidden_rows.remove(row);
                }
            }
        }
        self.appearance_changed();
        Some(was)
    }

    /// Gives a sheet the look it had; returns the one it has now.
    pub fn swap_looks(&mut self, was: SheetLooks) -> SheetLooks {
        let Some(grid) = self.grid_mut(was.sheet) else {
            return was;
        };
        let now = SheetLooks::of(was.sheet, grid);
        grid.formats = was.formats.into();
        grid.cell_formats = was.cell_formats;
        grid.styles = was.styles.into();
        grid.cell_styles = was.cell_styles;
        grid.row_styles = was.row_styles;
        grid.line_formats = was.line_formats;
        grid.row_heights = was.row_heights;
        grid.hidden_rows = was.hidden_rows;
        self.appearance_changed();
        now
    }
}

impl SheetLooks {
    fn of(sheet: SheetId, grid: &Grid) -> Self {
        Self {
            sheet,
            formats: grid.formats.to_vec(),
            cell_formats: grid.cell_formats.clone(),
            styles: grid.styles.to_vec(),
            cell_styles: grid.cell_styles.clone(),
            row_styles: grid.row_styles.clone(),
            line_formats: grid.line_formats.clone(),
            row_heights: grid.row_heights.clone(),
            hidden_rows: grid.hidden_rows.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    const S: SheetId = SheetId(0);

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn fill(book: &mut Book, cells: &str) {
        let r = range(cells);
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                book.set_input(S, CellRef::new(row, col), "1").unwrap();
            }
        }
    }

    fn color(book: &mut Book, cells: &str) {
        let patch = StylePatch {
            fill: Some(Some(Color::rgb(0xFF0000))),
            ..StylePatch::default()
        };
        book.set_style(S, range(cells), patch);
    }

    fn found(book: &Book) -> Vec<String> {
        book.excess_formatting(S)
            .iter()
            .map(|f| format!("{} {}", f.range, f.excess.label()))
            .collect()
    }

    fn ranges(book: &Book) -> Vec<String> {
        book.excess_formatting(S)
            .iter()
            .map(|f| f.range.to_string())
            .collect()
    }

    /// The gaps Excel's pane listed, and those it left alone.
    #[test]
    fn a_gap_in_the_data_is_left_unless_two_blocks_of_rows_meet_in_it() {
        let mut book = Book::new();
        for (above, below) in [
            (1, 3),
            (62, 65),
            (124, 128),
            (187, 192),
            (251, 257),
            (449, 458),
        ] {
            fill(&mut book, &format!("A{above}"));
            fill(&mut book, &format!("A{below}"));
            color(&mut book, &format!("A{}:A{}", above + 1, below - 1));
        }
        fill(&mut book, "A310:C310");
        fill(&mut book, "A316:F316");
        color(&mut book, "A311:F315");
        assert_eq!(ranges(&book), ["A63:A64", "A252:A256"]);
        assert_eq!(found(&book)[0], "A63:A64 Remove fill color");
    }

    #[test]
    fn formatting_beside_the_data_is_found_and_cleared_and_comes_back() {
        let mut book = Book::new();
        fill(&mut book, "A1:B3");
        color(&mut book, "A1:C40");
        book.set_format(S, range("H50"), NumberFormat::new("0.00"));
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        book.set_style(S, range("F2:F9"), bold);
        book.set_row_height(S, 499, Some(RowHeight::custom(40.)));
        book.set_row_hidden(S, 599, true);
        let before = found(&book);
        assert_eq!(
            before,
            [
                "C1:C3 Remove fill color",
                "F2:F9 Remove text properties",
                "A4:C40 Remove fill color",
                "H50 Remove number format",
                "500:500 Remove row height",
                "600:600 Remove row visibility",
            ]
        );
        let all = book.excess_formatting(S);
        assert_eq!(all.iter().map(ExcessCells::count).sum::<u64>(), 125);
        let was = book.clear_excess(S, &all).unwrap();
        assert!(found(&book).is_empty());
        let fill_at = |book: &Book, at: &str| book.style_at(S, at.parse().unwrap()).fill;
        assert!(fill_at(&book, "B3").is_some(), "the data keeps its look");
        assert!(fill_at(&book, "C3").is_none() && fill_at(&book, "A4").is_none());
        assert!(!book.is_row_hidden(S, 599) && book.row_height(S, 499).is_none());
        let cleared = book.swap_looks(was);
        assert_eq!(found(&book), before);
        book.swap_looks(cleared);
        assert!(found(&book).is_empty());
    }

    #[test]
    fn columns_print_areas_and_merged_cells_keep_theirs() {
        let mut book = Book::new();
        fill(&mut book, "A1");
        let all = CellRange::columns(5, 5);
        book.set_style(
            S,
            all,
            StylePatch {
                fill: Some(Some(Color::BLACK)),
                ..StylePatch::default()
            },
        );
        assert!(found(&book).is_empty());
        // A cell of the column that differs from it goes back to it.
        color(&mut book, "F20");
        assert_eq!(ranges(&book), ["F20"]);
        let excess = book.excess_formatting(S);
        book.clear_excess(S, &excess);
        let fill = book.style_at(S, "F20".parse().unwrap()).fill;
        assert_eq!(fill, Some(Color::BLACK));
        color(&mut book, "J20:K20");
        book.merge(S, range("J20:K20")).unwrap();
        assert!(found(&book).is_empty());
        color(&mut book, "M30");
        assert_eq!(ranges(&book), ["M30"]);
        let mut page = book.page_setup(S).clone();
        page.print_area = vec![range("A1:P40")];
        book.set_page_setup(S, page);
        assert!(found(&book).is_empty());
    }

    #[test]
    fn rows_hidden_to_the_end_are_no_excess() {
        let mut book = Book::new();
        book.set_input(S, CellRef::new(0, 0), "1").unwrap();
        book.set_lines_hidden(S, crate::Axis::Rows, 10..MAX_ROWS, true);
        book.set_row_height(S, 20, Some(RowHeight::custom(30.)));
        let found = book.excess_formatting(S);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].range, CellRange::rows_span(20, 20));
        book.clear_excess(S, &found);
        assert!(book.is_row_hidden(S, 20) && book.is_row_hidden(S, MAX_ROWS - 1));
        assert!(book.excess_formatting(S).is_empty());
    }
}
