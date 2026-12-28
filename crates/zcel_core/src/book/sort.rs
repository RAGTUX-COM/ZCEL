//! Sorting the rows of a range, and finding the data a sort applies to.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use super::{Addr, Book, Cell, CellInput, Grid, Note};
use crate::formula;
use crate::{
    CellRange, CellRef, CellStyle, CellValue, Color, IconLook, MAX_COLS, MAX_ROWS, NumberFormat,
    SheetId, StylePatch,
};

/// A part of a cell's look a sort can go by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookPart {
    Fill,
    Font,
    Icon,
}

/// One column to sort by: its values, or with `color`, `font_color` or
/// `icon` the cells filled with that colour, written in it or showing
/// that icon first (last when descending). With `list` its values come
/// in the order of a custom list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortKey {
    pub col: u32,
    pub descending: bool,
    /// Tell `a` from `A`; lower case sorts first, as Excel has it.
    pub case_sensitive: bool,
    pub color: Option<Color>,
    /// The font colour to sort on; a cell written in the automatic
    /// colour has none, black or not.
    pub font_color: Option<Color>,
    /// The conditional format's icon to sort on.
    pub icon: Option<IconLook>,
    /// The cells with no fill, in the automatic font colour or without an
    /// icon come first: Excel's No Fill, Automatic and No Icon.
    pub plain: Option<LookPart>,
    /// The custom list whose order the values take: its entries first,
    /// in its order whatever their case, then every other value as a
    /// sort without it orders them. Descending is that order reversed.
    pub list: Option<Arc<[String]>>,
}

impl SortKey {
    pub const fn ascending(col: u32) -> Self {
        Self {
            col,
            descending: false,
            case_sensitive: false,
            color: None,
            font_color: None,
            icon: None,
            plain: None,
            list: None,
        }
    }

    pub const fn descending(col: u32) -> Self {
        Self {
            col,
            descending: true,
            case_sensitive: false,
            color: None,
            font_color: None,
            icon: None,
            plain: None,
            list: None,
        }
    }

    pub const fn with_case(mut self, case_sensitive: bool) -> Self {
        self.case_sensitive = case_sensitive;
        self
    }

    /// Sort on the cells' fill colour rather than their values.
    pub const fn by_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sort on the cells' font colour rather than their values.
    pub const fn by_font_color(mut self, color: Color) -> Self {
        self.font_color = Some(color);
        self
    }

    /// Sort on the icon a conditional format shows in the cells.
    pub const fn by_icon(mut self, icon: IconLook) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Sort on having no fill, no font colour of its own or no icon.
    pub const fn by_plain(mut self, part: LookPart) -> Self {
        self.plain = Some(part);
        self
    }

    /// Sort the values in a custom list's order.
    pub fn by_list(mut self, list: &[String]) -> Self {
        self.list = Some(list.into());
        self
    }

    /// Whether the key sorts on how the cells look, not on what they hold.
    const fn on_look(&self) -> bool {
        self.color.is_some()
            || self.font_color.is_some()
            || self.icon.is_some()
            || self.plain.is_some()
    }
}

/// Why a range could not be sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortError {
    NoKeys,
    /// A key column is not one of the range's columns.
    KeyOutsideRange,
    /// Merged cells in the range are not all the same size.
    MergedCells,
    NoSuchSheet,
    /// The range holds results of a data table, which do not move.
    DataTable,
    /// An array in the range takes in more than the cells of one row.
    PartOfArray,
}

impl SortError {
    pub const fn message(&self) -> &'static str {
        match self {
            Self::NoKeys => "Choose a column to sort by",
            Self::KeyOutsideRange => "The sort column is outside the range being sorted",
            Self::MergedCells => "To sort, all the merged cells need to be the same size",
            Self::NoSuchSheet => "That sheet no longer exists",
            Self::DataTable => crate::DataTableError::PartOfDataTable.message(),
            Self::PartOfArray => "You can't change part of an array",
        }
    }
}

impl fmt::Display for SortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for SortError {}

/// What [`Book::undo_sort`] needs to reverse a [`Book::sort`].
#[derive(Debug, Clone)]
pub struct SortUndo {
    sheet: SheetId,
    range: CellRange,
    keys: Vec<SortKey>,
    /// The rows that moved, in order.
    rows: Vec<u32>,
    /// The cells of those rows inside the range, as they were.
    before: Vec<(CellRef, Cell)>,
    formats: Vec<(CellRange, NumberFormat)>,
    cell_formats: Vec<(CellRef, NumberFormat)>,
    styles: Vec<(CellRange, StylePatch)>,
    cell_styles: Vec<(CellRef, CellStyle)>,
    validations: Vec<super::ValidationRule>,
    /// The notes of those rows inside the range, as they were.
    notes: Vec<(CellRef, Note)>,
    /// The sheet's links, as they were.
    links: Vec<(CellRange, super::Hyperlink)>,
    /// The sheet's groups and hidden rows, as they were, when the sort
    /// moved grouped rows.
    lines: Option<Box<super::outline::SortedLines>>,
    /// Where the drawings that went with their rows were.
    drawings: Vec<(crate::DrawingId, crate::Anchor)>,
}

impl SortUndo {
    pub fn sheet(&self) -> SheetId {
        self.sheet
    }

    /// The rows sorted.
    pub fn range(&self) -> CellRange {
        self.range
    }

    /// Whether the sort left every row where it was.
    pub fn is_noop(&self) -> bool {
        self.rows.is_empty()
    }
}

/// A cell's value reduced to what sorting compares: Excel orders numbers
/// before text (ignoring case), then pictures, then FALSE, TRUE, then errors (all equal).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SortValue {
    /// An entry of the key's custom list, by its place in the list.
    Listed(usize),
    Number(f64),
    /// The text lower-cased, and as written when case matters.
    Text(String, Option<String>),
    /// A picture in the cell, by its label lower-cased.
    Picture(String),
    Bool(bool),
    Error,
}

impl SortValue {
    pub(super) fn of(value: &CellValue) -> Self {
        Self::of_case(value, false)
    }

    /// Like [`SortValue::of`], keeping the case of text to tell `a` from
    /// `A` when `case_sensitive`.
    pub(super) fn of_case(value: &CellValue, case_sensitive: bool) -> Self {
        match value {
            CellValue::Number(n) => Self::Number(*n),
            CellValue::Text(t) => Self::Text(t.to_lowercase(), case_sensitive.then(|| t.clone())),
            CellValue::Bool(b) => Self::Bool(*b),
            CellValue::Error(_) => Self::Error,
            CellValue::Picture(p) => Self::Picture(p.label().to_lowercase()),
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Listed(_) => 0,
            Self::Number(_) => 1,
            Self::Text(..) => 2,
            Self::Picture(_) => 3,
            Self::Bool(_) => 4,
            Self::Error => 5,
        }
    }

    /// Excel's ascending order.
    pub(super) fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Listed(a), Self::Listed(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a, ra), Self::Text(b, rb)) => a.cmp(b).then_with(|| match (ra, rb) {
                // Same letters: lower case first, so `a` before `A`.
                (Some(ra), Some(rb)) => rb.cmp(ra),
                _ => Ordering::Equal,
            }),
            (Self::Picture(a), Self::Picture(b)) => a.cmp(b),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

/// The order a stable sort by `keys` puts rows (or columns) in, `keyed`
/// holding what each key compares for each of them.
fn sorted_order(keyed: &[Vec<Option<SortValue>>], keys: &[SortKey]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..keyed.len()).collect();
    order.sort_by(|&a, &b| {
        keys.iter()
            .enumerate()
            .map(|(i, k)| compare(keyed[a][i].as_ref(), keyed[b][i].as_ref(), k.descending))
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    order
}

/// How two cells compare when sorting: blanks (`None`) go last in either
/// direction, and descending reverses the order of everything else.
fn compare(a: Option<&SortValue>, b: Option<&SortValue>, descending: bool) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) if descending => b.cmp(a),
        (Some(a), Some(b)) => a.cmp(b),
    }
}

/// Excel's sort order for two values (`None`: blank), as [`Book::sort`]
/// uses it.
pub fn compare_values(a: Option<&CellValue>, b: Option<&CellValue>, descending: bool) -> Ordering {
    compare(
        a.map(SortValue::of).as_ref(),
        b.map(SortValue::of).as_ref(),
        descending,
    )
}

impl Book {
    /// Sorts the rows of `range` by `keys`, the first key deciding first.
    /// Rows that compare equal keep their order, and hidden rows (filtered
    /// out) stay where they are while the visible rows sort around them.
    ///
    /// Grouped rows sort as Excel sorts an outline: each outermost group
    /// moves as one with its summary row, hidden or not, placed by that
    /// row's cells, and the rows inside it keep their order. The rows'
    /// levels and hidden state move with them.
    ///
    /// Cells move with their rows, along with their stored and applied
    /// number formats. As in other spreadsheets, a moved formula is
    /// rewritten as if copied to its new row: relative references shift by
    /// the distance moved, so references to its own row still read its own
    /// row, while `$`-absolute ones stay. Formulas outside the range keep
    /// reading the same cells. The result undoes the sort when passed to
    /// [`Book::undo_sort`] before anything else changes.
    pub fn sort(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        keys: &[SortKey],
    ) -> Result<SortUndo, SortError> {
        if keys.is_empty() {
            return Err(SortError::NoKeys);
        }
        if keys.iter().any(|k| !range.contains_col(k.col)) {
            return Err(SortError::KeyOutsideRange);
        }
        let grid = self.grid(sheet).ok_or(SortError::NoSuchSheet)?;
        self.check_sort_merges(sheet, range)?;
        // A data table's results stay where its values and formulas are.
        if grid
            .data_tables
            .iter()
            .any(|t| t.range.intersection(&range).is_some())
        {
            return Err(SortError::DataTable);
        }
        self.check_sort_arrays(sheet, range)?;
        let eval = self.conditional_eval(sheet);
        let outlined = grid.outline.has_rows_in(range.start.row..=range.end.row);
        let rows: Vec<u32> = (range.start.row..=range.end.row)
            .filter(|r| !grid.hidden_rows.contains(r) || grid.outline.row_level(*r) > 0)
            .collect();
        // What sorts as one: each row, or each outermost group of rows.
        let units = if outlined {
            super::outline::sort_units(grid, &rows)
        } else {
            (0..rows.len())
                .map(|i| super::outline::SortUnit {
                    rows: i..i + 1,
                    key: i,
                })
                .collect()
        };
        let keyed: Vec<Vec<Option<SortValue>>> = units
            .iter()
            .map(|unit| {
                let row = rows[unit.key];
                keys.iter()
                    .map(|k| self.sort_value(grid, &eval, CellRef::new(row, k.col), k))
                    .collect()
            })
            .collect();
        let order = sorted_order(&keyed, keys);
        // Where each row that moves goes.
        let dest: HashMap<u32, u32> = order
            .iter()
            .flat_map(|&unit| units[unit].rows.clone())
            .enumerate()
            .filter(|(to, from)| to != from)
            .map(|(to, from)| (rows[from], rows[to]))
            .collect();
        Ok(self.move_rows(sheet, range, keys, &dest, outlined, true))
    }

    /// Checks that the arrays in `range`, spilled or entered with
    /// Ctrl+Shift+Enter, can go with its rows: as in Excel, each is in the
    /// cells of one row there.
    pub(super) fn check_sort_arrays(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> Result<(), SortError> {
        let kept = self
            .grid(sheet)
            .filter(|_| self.has_kept)
            .into_iter()
            .flat_map(|g| g.cells.values())
            .filter_map(|cell| cell.kept()?.array);
        let stays = |block: CellRange| {
            block
                .intersection(&range)
                .is_some_and(|shared| !block.is_single() && (block.rows() > 1 || shared != block))
        };
        if self.fixed_arrays_in(sheet, range).into_iter().any(stays)
            || self.spill_areas(sheet).any(stays)
            || kept.into_iter().any(stays)
        {
            return Err(SortError::PartOfArray);
        }
        Ok(())
    }

    /// The columns of `range` in the order a sort from left to right
    /// puts them, a `keys` entry's `col` naming the row it sorts by:
    /// entry `i` is the column whose cells go to the `i`th column of the
    /// range. Columns that compare equal keep their order, and hidden
    /// columns stay where they are. The caller moves the cells.
    pub fn sorted_columns(
        &self,
        sheet: SheetId,
        range: CellRange,
        keys: &[SortKey],
    ) -> Result<Vec<u32>, SortError> {
        if keys.is_empty() {
            return Err(SortError::NoKeys);
        }
        if keys.iter().any(|k| !range.contains_row(k.col)) {
            return Err(SortError::KeyOutsideRange);
        }
        let grid = self.grid(sheet).ok_or(SortError::NoSuchSheet)?;
        if self.merges_in(sheet, range).next().is_some() {
            return Err(SortError::MergedCells);
        }
        let eval = self.conditional_eval(sheet);
        let cols: Vec<u32> = (range.start.col..=range.end.col)
            .filter(|c| !grid.hidden_cols.contains(c))
            .collect();
        let keyed: Vec<Vec<Option<SortValue>>> = cols
            .iter()
            .map(|&col| {
                keys.iter()
                    .map(|k| self.sort_value(grid, &eval, CellRef::new(k.col, col), k))
                    .collect()
            })
            .collect();
        let mut sorted = sorted_order(&keyed, keys).into_iter();
        Ok((range.start.col..=range.end.col)
            .map(|col| match grid.hidden_cols.contains(&col) {
                true => col,
                false => sorted.next().map_or(col, |i| cols[i]),
            })
            .collect())
    }

    /// What `key` compares for the cell at `at`; `None` is a blank, which
    /// a sort on values puts last.
    fn sort_value(
        &self,
        grid: &Grid,
        eval: &super::ConditionalEval,
        at: CellRef,
        key: &SortKey,
    ) -> Option<SortValue> {
        if key.on_look() {
            // The chosen colour or icon ranks first; the others after it.
            let same = |a: Option<Color>, b: Color| a.is_some_and(|a| a.to_rgb() == b.to_rgb());
            let icon = || self.conditional_look(eval, at).and_then(|l| l.icon);
            let (fill, font) = self.shown_colors(eval, at);
            let matches = if let Some(part) = key.plain {
                match part {
                    LookPart::Fill => fill.is_none(),
                    LookPart::Font => font.is_none(),
                    LookPart::Icon => icon().is_none(),
                }
            } else {
                match (key.color, key.font_color) {
                    (Some(color), _) => same(fill, color),
                    (None, Some(color)) => same(font, color),
                    (None, None) => icon() == key.icon,
                }
            };
            return Some(SortValue::Number(if matches { 0. } else { 1. }));
        }
        let value = grid.cells.get(&at)?.value();
        if let (Some(list), CellValue::Text(text)) = (&key.list, value) {
            let text = text.to_lowercase();
            if let Some(place) = list.iter().position(|entry| entry.to_lowercase() == text) {
                return Some(SortValue::Listed(place));
            }
        }
        Some(SortValue::of_case(value, key.case_sensitive))
    }

    /// Moves the cells of `range` in each row of `dest` to the row it
    /// gives, with what goes along with them: `outlined` the rows' groups,
    /// `rules` their data validation and drawings. The rows only trade places: `dest`
    /// gives each of its rows once. [`Book::undo_sort`] puts them back.
    pub(super) fn move_rows(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        keys: &[SortKey],
        dest: &HashMap<u32, u32>,
        outlined: bool,
        rules: bool,
    ) -> SortUndo {
        let mut moved: Vec<u32> = dest.keys().copied().collect();
        moved.sort_unstable();
        let empty = Grid::default();
        let grid = self.grid(sheet).unwrap_or(&empty);

        let in_moved = |at: &CellRef| range.contains_col(at.col) && dest.contains_key(&at.row);
        let mut cells: Vec<CellRef> = grid
            .cells
            .range(range)
            .map(|(at, _)| at)
            .filter(in_moved)
            .collect();
        cells.sort_unstable();
        let formats = grid.formats.to_vec();
        let mut cell_formats: Vec<(CellRef, NumberFormat)> = grid
            .cell_formats
            .iter()
            .filter(|(at, _)| in_moved(at))
            .map(|(at, f)| (*at, f.clone()))
            .collect();
        cell_formats.sort_unstable_by_key(|(at, _)| *at);
        let styles = grid.styles.to_vec();
        let mut cell_styles: Vec<(CellRef, CellStyle)> = grid
            .cell_styles
            .iter()
            .filter(|(at, _)| in_moved(at))
            .map(|(at, s)| (*at, *s))
            .collect();
        cell_styles.sort_unstable_by_key(|(at, _)| *at);
        let validations = grid.validations.to_vec();
        let links = grid.links.to_vec();
        let lines = outlined.then(|| Box::new(super::outline::SortedLines::of(grid)));
        let notes: Vec<(CellRef, Note)> = grid
            .notes
            .iter()
            .filter(|(at, _)| in_moved(at))
            .map(|(at, n)| (*at, n.clone()))
            .collect();

        let drawings = if rules {
            self.sorted_drawings(sheet, range, dest)
        } else {
            Vec::new()
        };
        let drawings = self.swap_anchors(sheet, drawings);

        let taken: Vec<(CellRef, Cell)> = cells
            .iter()
            .filter_map(|at| Some((*at, self.take(Addr { sheet, at: *at })?)))
            .collect();
        let mut touched: Vec<Addr> = Vec::with_capacity(taken.len() * 2);
        for (from, cell) in &taken {
            let to = CellRef::new(dest[&from.row], from.col);
            let addr = Addr { sheet, at: to };
            let rows = i64::from(to.row) - i64::from(from.row);
            let shift = |src: &str| formula::shift_references(src, rows, 0);
            let shifted = match cell.unformatted_input() {
                // One zcel cannot read moves as text, with its value.
                CellInput::Kept(kept) => {
                    Some(CellInput::Kept(kept.moved(shift(&kept.formula), rows, 0)))
                }
                CellInput::Array {
                    formula,
                    rows,
                    cols,
                } => Some(CellInput::Array {
                    formula: format!("={}", shift(formula.strip_prefix('=').unwrap_or(&formula))),
                    rows,
                    cols,
                }),
                _ => cell.formula().map(|_| {
                    let input = cell.input();
                    let src = input.strip_prefix('=').unwrap_or(&input);
                    CellInput::Typed(format!("={}", shift(src)))
                }),
            };
            match shifted {
                Some(input) => {
                    self.write_cell_input(addr, &input);
                    // It computes what it did before, so keeps its format.
                    if let Some(c) = self.cell_mut(addr) {
                        c.implicit = cell.implicit.clone();
                    }
                }
                None => self.put(addr, cell.clone()),
            }
            touched.push(Addr { sheet, at: *from });
            touched.push(addr);
        }
        // Cells left empty by rows moving away change too.
        touched.extend(cells.iter().map(|at| Addr { sheet, at: *at }));

        let cols = (range.start.col, range.end.col);
        if let Some(grid) = self.grid_mut(sheet) {
            for (at, _) in &cell_formats {
                grid.cell_formats.remove(at);
            }
            for (at, f) in &cell_formats {
                grid.cell_formats
                    .insert(CellRef::new(dest[&at.row], at.col), f.clone());
            }
            grid.formats = std::mem::take(&mut grid.formats)
                .into_iter()
                .flat_map(|(layer, f)| {
                    let parts =
                        permute_layer(layer, cols, &moved, dest).unwrap_or_else(|| vec![layer]);
                    parts.into_iter().map(move |r| (r, f.clone()))
                })
                .collect();
            for (at, _) in &cell_styles {
                grid.cell_styles.remove(at);
            }
            for (at, style) in &cell_styles {
                grid.cell_styles
                    .insert(CellRef::new(dest[&at.row], at.col), *style);
            }
            grid.styles = std::mem::take(&mut grid.styles)
                .into_iter()
                .flat_map(|(layer, patch)| {
                    let parts =
                        permute_layer(layer, cols, &moved, dest).unwrap_or_else(|| vec![layer]);
                    parts.into_iter().map(move |r| (r, patch))
                })
                .collect();
            if rules {
                super::validation::sort_rows(grid, cols, &moved, dest);
            }
            super::links::sort_rows(grid, cols, dest);
            // Notes move with their cells, as in Excel; sparklines stay
            // where they are, reading the same cells, as in Excel too.
            for (at, _) in &notes {
                grid.notes.remove(at);
            }
            for (at, note) in &notes {
                let row = dest[&at.row];
                let mut note = note.clone();
                let by = i64::from(row) - i64::from(at.row);
                note.shape = note.shape.map(|b| b.moved_by(by, 0));
                grid.notes.insert(CellRef::new(row, at.col), note);
            }
            if outlined {
                super::outline::sort_rows(grid, dest);
            }
        }
        touched.sort_unstable();
        touched.dedup();
        self.recalculate(&touched);
        SortUndo {
            sheet,
            range,
            keys: keys.to_vec(),
            rows: moved,
            before: taken,
            formats,
            cell_formats,
            styles,
            cell_styles,
            validations,
            notes,
            links,
            lines,
            drawings,
        }
    }

    /// Reverses a [`Book::sort`]. Returns the sheet, range and keys that
    /// redo it.
    pub fn undo_sort(&mut self, undo: SortUndo) -> (SheetId, CellRange, Vec<SortKey>) {
        let SortUndo {
            sheet,
            range,
            keys,
            rows,
            before,
            formats,
            cell_formats,
            styles,
            cell_styles,
            validations,
            notes,
            links,
            lines,
            drawings,
        } = undo;
        self.swap_anchors(sheet, drawings);
        let in_rows =
            |at: &CellRef| range.contains_col(at.col) && rows.binary_search(&at.row).is_ok();
        let current: Vec<CellRef> = self
            .grid(sheet)
            .into_iter()
            .flat_map(|g| g.cells.range(range))
            .map(|(at, _)| at)
            .filter(in_rows)
            .collect();
        let mut touched: Vec<Addr> = current.iter().map(|at| Addr { sheet, at: *at }).collect();
        for addr in &touched {
            self.remove(*addr);
        }
        for (at, cell) in before {
            let addr = Addr { sheet, at };
            self.put(addr, cell);
            touched.push(addr);
        }
        if let Some(grid) = self.grid_mut(sheet) {
            grid.formats = formats.into();
            grid.cell_formats.retain(|at, _| !in_rows(at));
            grid.cell_formats.extend(cell_formats);
            grid.styles = styles.into();
            grid.cell_styles.retain(|at, _| !in_rows(at));
            grid.cell_styles.extend(cell_styles);
            grid.validations = validations.into();
            grid.links = links.into();
            grid.notes.retain(|at, _| !in_rows(at));
            grid.notes.extend(notes);
            if let Some(lines) = lines {
                lines.restore(grid);
            }
        }
        touched.sort_unstable();
        touched.dedup();
        self.recalculate(&touched);
        (sheet, range, keys)
    }

    /// The block of data around `at`, bounded by empty rows and columns
    /// (Excel's "current region"): `at` itself when nothing surrounds it.
    pub fn current_region(&self, sheet: SheetId, at: CellRef) -> CellRange {
        let occupied = |row: u32, col: u32| self.is_occupied(sheet, CellRef::new(row, col));
        let (mut top, mut left, mut bottom, mut right) = (at.row, at.col, at.row, at.col);
        // Each side grows while the line beyond it (corners included) holds
        // something; repeat until no side moves.
        loop {
            let mut grew = false;
            let (c0, c1) = (left.saturating_sub(1), (right + 1).min(MAX_COLS - 1));
            while top > 0 && (c0..=c1).any(|c| occupied(top - 1, c)) {
                top -= 1;
                grew = true;
            }
            while bottom + 1 < MAX_ROWS && (c0..=c1).any(|c| occupied(bottom + 1, c)) {
                bottom += 1;
                grew = true;
            }
            let (r0, r1) = (top.saturating_sub(1), (bottom + 1).min(MAX_ROWS - 1));
            while left > 0 && (r0..=r1).any(|r| occupied(r, left - 1)) {
                left -= 1;
                grew = true;
            }
            while right + 1 < MAX_COLS && (r0..=r1).any(|r| occupied(r, right + 1)) {
                right += 1;
                grew = true;
            }
            if !grew {
                break;
            }
        }
        CellRange::new(CellRef::new(top, left), CellRef::new(bottom, right))
    }

    /// Whether the first row of `range` looks like column headings rather
    /// than data: it holds only text, and in some column (the sort column
    /// `col` included) that text sits over a number, boolean or error.
    pub fn has_header_row(&self, sheet: SheetId, range: CellRange, col: u32) -> bool {
        if range.rows() < 2 {
            return false;
        }
        let (first, second) = (range.start.row, range.start.row + 1);
        let value = |row: u32, col: u32| self.get(sheet, CellRef::new(row, col));
        let is_text = |v: Option<&CellValue>| matches!(v, Some(CellValue::Text(_)));
        let all_text = (range.start.col..=range.end.col)
            .all(|c| value(first, c).is_none() || is_text(value(first, c)));
        let over_data = |c: u32| {
            let below = value(second, c);
            is_text(value(first, c)) && below.is_some() && !is_text(below)
        };
        is_text(value(first, col))
            && all_text
            && (over_data(col) || (range.start.col..=range.end.col).any(over_data))
    }
}

/// The parts of a format or style layer after the rows in `moved` (sorted) move as
/// `dest` says, within columns `cols`; `None` when the layer is unchanged.
/// Parts outside the columns keep the layer's rows, and inside them each
/// moved row takes its format along.
pub(super) fn permute_layer(
    layer: CellRange,
    cols: (u32, u32),
    moved: &[u32],
    dest: &HashMap<u32, u32>,
) -> Option<Vec<CellRange>> {
    let (c0, c1) = (layer.start.col.max(cols.0), layer.end.col.min(cols.1));
    let (r0, r1) = (layer.start.row, layer.end.row);
    if c0 > c1 {
        return None;
    }
    let lo = moved.partition_point(|r| *r < r0);
    let hi = moved.partition_point(|r| *r <= r1);
    let inside = &moved[lo..hi];
    // Moved rows only trade places with each other, so a layer covering
    // all of them, or none, covers the same cells afterwards.
    if inside.is_empty() || inside.len() == moved.len() {
        return None;
    }
    let rect = |(a, b): (u32, u32), (c, d): (u32, u32)| {
        CellRange::new(CellRef::new(a, c), CellRef::new(b, d))
    };
    let mut out = Vec::new();
    if layer.start.col < c0 {
        out.push(rect((r0, r1), (layer.start.col, c0 - 1)));
    }
    if c1 < layer.end.col {
        out.push(rect((r0, r1), (c1 + 1, layer.end.col)));
    }
    // Rows of the layer that stay, then where the moved ones land.
    let mut spans: Vec<(u32, u32)> = Vec::with_capacity(inside.len() * 2 + 1);
    let mut next = r0;
    for &row in inside {
        if row > next {
            spans.push((next, row - 1));
        }
        next = row + 1;
    }
    if next <= r1 {
        spans.push((next, r1));
    }
    spans.extend(inside.iter().map(|r| (dest[r], dest[r])));
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(spans.len());
    for (a, b) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    out.extend(merged.into_iter().map(|rows| rect(rows, (c0, c1))));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CellError, CellValue};

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn book(inputs: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (cell, input) in inputs {
            book.set_input(S, at(cell), input).unwrap();
        }
        book
    }

    /// What column `col` shows in rows `rows`, blank as "".
    fn column(book: &Book, col: &str, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
        rows.map(|r| {
            book.display(S, at(&format!("{col}{r}")))
                .unwrap_or_default()
        })
        .collect()
    }

    #[test]
    fn values_order_like_excel() {
        use CellValue::*;
        let ascending = [
            Number(-2.),
            Number(10.),
            Text("apple".into()),
            Text("Banana".into()),
            Text("cherry".into()),
            Bool(false),
            Bool(true),
            Error(CellError::NA),
        ];
        for pair in ascending.windows(2) {
            let (a, b) = (Some(&pair[0]), Some(&pair[1]));
            assert_eq!(compare_values(a, b, false), Ordering::Less, "{pair:?}");
            assert_eq!(compare_values(a, b, true), Ordering::Greater, "{pair:?}");
        }
        // Case is ignored, errors are all alike, and blanks are always last.
        let (upper, lower) = (Text("APPLE".into()), Text("apple".into()));
        assert_eq!(
            compare_values(Some(&upper), Some(&lower), false),
            Ordering::Equal
        );
        let (div0, na) = (Error(CellError::Div0), Error(CellError::NA));
        assert_eq!(
            compare_values(Some(&div0), Some(&na), false),
            Ordering::Equal
        );
        for descending in [false, true] {
            for v in &ascending {
                assert_eq!(compare_values(None, Some(v), descending), Ordering::Greater);
            }
        }
    }

    #[test]
    fn sorts_mixed_values_with_blanks_last_both_ways() {
        let mut book = book(&[
            ("A1", "pear"),
            ("A2", "TRUE"),
            ("A3", "3"),
            ("A5", "#N/A"),
            ("A6", "Apple"),
            ("A7", "-1"),
            ("B1", "1"),
            ("B2", "2"),
            ("B3", "3"),
            ("B4", "4"),
            ("B5", "5"),
            ("B6", "6"),
            ("B7", "7"),
        ]);
        let undo = book
            .sort(S, range("A1:B7"), &[SortKey::ascending(0)])
            .unwrap();
        assert_eq!(
            column(&book, "A", 1..=7),
            ["-1", "3", "Apple", "pear", "TRUE", "#N/A", ""]
        );
        assert_eq!(
            column(&book, "B", 1..=7),
            ["7", "3", "6", "1", "2", "5", "4"],
            "rows move whole"
        );
        book.undo_sort(undo);
        book.sort(S, range("A1:B7"), &[SortKey::descending(0)])
            .unwrap();
        assert_eq!(
            column(&book, "A", 1..=7),
            ["#N/A", "TRUE", "pear", "Apple", "3", "-1", ""]
        );
    }

    #[test]
    fn later_keys_break_ties_and_equal_rows_keep_their_order() {
        let mut book = book(&[
            ("A1", "b"),
            ("B1", "1"),
            ("C1", "first"),
            ("A2", "a"),
            ("B2", "2"),
            ("A3", "b"),
            ("B3", "2"),
            ("A4", "a"),
            ("B4", "1"),
            ("A5", "b"),
            ("B5", "1"),
            ("C5", "second"),
        ]);
        book.sort(
            S,
            range("A1:C5"),
            &[SortKey::ascending(0), SortKey::descending(1)],
        )
        .unwrap();
        assert_eq!(column(&book, "A", 1..=5), ["a", "a", "b", "b", "b"]);
        assert_eq!(column(&book, "B", 1..=5), ["2", "1", "2", "1", "1"]);
        assert_eq!(column(&book, "C", 1..=5), ["", "", "", "first", "second"]);
        assert_eq!(
            book.sort(S, range("A1:B5"), &[SortKey::ascending(2)])
                .unwrap_err(),
            SortError::KeyOutsideRange
        );
    }

    /// As Excel 365 did it (tools/oracle/windows/sort-arrays.ps1).
    #[test]
    fn arrays_move_with_their_row_or_are_not_torn() {
        let list = || {
            let mut book = Book::new();
            let s = book.first_sheet();
            for (row, key) in (2..).zip(["d", "b", "a", "c"]) {
                book.set_input(s, at(&format!("A{row}")), key).unwrap();
                book.set_input(s, at(&format!("B{row}")), &row.to_string())
                    .unwrap();
            }
            (book, s)
        };
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let by_a = [SortKey::ascending(0)];
        // In one cell, or in cells of one row.
        for last in ["C", "D"] {
            let (mut book, s) = list();
            for row in 2..=5 {
                let block = range(&format!("C{row}"), &format!("{last}{row}"));
                book.set_array_formula(s, block, &format!("=B{row}*{{1,2}}"))
                    .unwrap();
            }
            let undo = book.sort(s, range("A2", "D5"), &by_a).unwrap();
            for row in 2..=5 {
                let cell = at(&format!("C{row}"));
                assert_eq!(book.input(s, cell).unwrap(), format!("=B{row}*{{1,2}}"));
                let block = range(&format!("C{row}"), &format!("{last}{row}"));
                assert_eq!(book.fixed_array(s, cell), Some(block));
            }
            assert_eq!(book.display(s, at("C2")).as_deref(), Some("4"));
            book.undo_sort(undo);
            assert_eq!(book.display(s, at("C2")).as_deref(), Some("2"));
            assert!(book.fixed_array(s, at("C5")).is_some());
        }
        for (a, b, input) in [
            ("D3", "E3", "=B3*{1,2}"),
            ("C3", "C4", "=B3:B4*2"),
            ("C2", "C5", "=B2:B5*2"),
            ("C5", "C6", "=B2:B3*2"),
        ] {
            let (mut book, s) = list();
            book.set_array_formula(s, range(a, b), input).unwrap();
            let sorted = book.sort(s, range("A2", "D5"), &by_a);
            assert_eq!(sorted.err(), Some(SortError::PartOfArray), "{a}:{b}");
            assert_eq!(book.display(s, at("A2")).as_deref(), Some("d"));
        }
        for (cell, input, moves) in [
            ("C2", "=B2:B3*2", false),
            ("C1", "=B1:B4&\"x\"", false),
            ("C2", "=B2*{1,2}", true),
        ] {
            let (mut book, s) = list();
            book.set_input(s, at(cell), input).unwrap();
            let sorted = book.sort(s, range("A2", "D5"), &by_a);
            assert_eq!(sorted.is_ok(), moves, "{input}");
        }
    }

    /// Drawings in one row go with it, however they are placed.
    #[test]
    fn drawings_in_a_row_move_with_it() {
        use crate::{Anchor, DrawingKind, EMU_PER_PIXEL, Follows, Marker, Picture};
        let px = |n: i64| n * EMU_PER_PIXEL;
        let mut book = Book::new();
        let s = book.first_sheet();
        for (row, key) in (2..).zip(["d", "b", "a", "c"]) {
            book.set_input(s, at(&format!("A{row}")), key).unwrap();
        }
        let two = |row, to| Anchor::TwoCell {
            from: Marker::new(1, px(2), row, px(2)),
            to: Marker::new(1, px(40), to, px(12)),
            follows: Follows::MoveAndSize,
            size: None,
        };
        let one = |row| Anchor::OneCell {
            from: Marker::new(1, px(2), row, px(2)),
            size: (px(20), px(10)),
        };
        let at_y = |y| Anchor::Absolute {
            pos: (px(70), px(y)),
            size: (px(20), px(10)),
        };
        // Rows from 0, 20 pixels each: `a` is in 3 and goes to 1.
        let before = [two(3, 3), one(3), at_y(62), two(1, 2), two(9, 9)];
        let after = [two(1, 1), one(1), at_y(22), two(1, 2), two(9, 9)];
        let ids = before.map(|anchor| {
            let gif = Picture::from_bytes(b"GIF89a\x05\0\x04\0".to_vec(), None);
            let kind = DrawingKind::picture(Arc::new(gif.unwrap()));
            book.add_drawing(s, anchor, kind, None).unwrap()
        });
        let anchors = |book: &Book| ids.map(|id| book.drawing(s, id).unwrap().anchor);
        let range = CellRange::new(at("A2"), at("C5"));
        let undo = book.sort(s, range, &[SortKey::ascending(0)]).unwrap();
        assert_eq!(anchors(&book), after);
        book.undo_sort(undo);
        assert_eq!(anchors(&book), before);
    }

    /// A formula zcel only keeps reads its own row's cells where it goes.
    #[test]
    fn a_kept_formula_moves_with_its_row() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let kept = |row: u32, value: f64| crate::KeptFormula {
            formula: format!("VLOOKUP(A{row},[1]Sheet1!$A:$C,2,0)"),
            value: CellValue::Number(value),
            array: None,
            dynamic: false,
        };
        for (row, key) in (1..).zip(["b", "a"]) {
            book.set_input(s, at(&format!("A{row}")), key).unwrap();
            let input = CellInput::Kept(kept(row, f64::from(row)));
            book.apply_inputs(&[(s, at(&format!("B{row}")), input)]);
        }
        let list = CellRange::new(at("A1"), at("B2"));
        let undo = book.sort(s, list, &[SortKey::ascending(0)]).unwrap();
        assert_eq!(book.kept_formula(s, at("B1")), Some(&kept(1, 2.)));
        assert_eq!(book.kept_formula(s, at("B2")), Some(&kept(2, 1.)));
        book.undo_sort(undo);
        assert_eq!(book.kept_formula(s, at("B1")), Some(&kept(1, 1.)));
    }

    #[test]
    fn formulas_move_with_their_rows() {
        let mut book = book(&[
            ("A1", "3"),
            ("B1", "30"),
            ("C1", "=A1*B1"),
            ("D1", "=A1/$F$1"),
            ("A2", "1"),
            ("B2", "10"),
            ("C2", "=A2*B2"),
            ("D2", "=A2/$F$1"),
            ("A3", "2"),
            ("B3", "20"),
            ("C3", "=A3*B3"),
            ("D3", "=A3/$F$1"),
            ("F1", "10"),
            ("F2", "=SUM(C1:C3)"),
            ("F3", "=C1"),
        ]);
        let before: Vec<_> = ["C1", "C2", "C3", "F2", "F3"]
            .iter()
            .map(|c| book.input(S, at(c)).unwrap().into_owned())
            .collect();
        let undo = book
            .sort(S, range("A1:D3"), &[SortKey::ascending(0)])
            .unwrap();
        assert_eq!(book.input(S, at("C1")).as_deref(), Some("=A1*B1"));
        assert_eq!(book.input(S, at("D3")).as_deref(), Some("=A3/$F$1"));
        assert_eq!(column(&book, "C", 1..=3), ["10", "40", "90"]);
        assert_eq!(column(&book, "D", 1..=3), ["0.1", "0.2", "0.3"]);
        // Formulas outside the range keep reading the same cells.
        assert_eq!(book.input(S, at("F3")).as_deref(), Some("=C1"));
        assert_eq!(book.display(S, at("F3")).as_deref(), Some("10"));
        assert_eq!(book.display(S, at("F2")).as_deref(), Some("140"));
        // Moved cells keep recalculating from their new places.
        book.set_input(S, at("B1"), "100").unwrap();
        assert_eq!(book.display(S, at("C1")).as_deref(), Some("100"));

        book.set_input(S, at("B1"), "10").unwrap();
        book.undo_sort(undo);
        let after: Vec<_> = ["C1", "C2", "C3", "F2", "F3"]
            .iter()
            .map(|c| book.input(S, at(c)).unwrap().into_owned())
            .collect();
        assert_eq!(after, before);
        assert_eq!(column(&book, "C", 1..=3), ["90", "10", "40"]);
    }

    #[test]
    fn references_to_other_rows_keep_their_offset() {
        // A running total reads the row above, wherever the row lands.
        let mut book = book(&[("A1", "2"), ("B1", "=A1"), ("A2", "1"), ("B2", "=B1+A2")]);
        book.sort(S, range("A1:B2"), &[SortKey::ascending(0)])
            .unwrap();
        // B2 moved up to row 1, so "the row above" is off the sheet.
        assert_eq!(book.input(S, at("B1")).as_deref(), Some("=#REF!+A1"));
        assert_eq!(book.input(S, at("B2")).as_deref(), Some("=A2"));
    }

    #[test]
    fn number_formats_move_with_their_cells() {
        let mut book = book(&[
            ("A1", "3"),
            ("A2", "1"),
            ("A3", "2"),
            ("B1", "50%"),
            ("B2", "0.25"),
            ("B3", "0.5"),
            ("C1", "7"),
        ]);
        book.set_cell_format(S, at("B3"), Some(NumberFormat::new("0.00")));
        book.set_format(S, range("A1"), NumberFormat::new("0.0"));
        // A layer over all the sorted rows of a column stays as it is.
        book.set_format(S, range("C1:C1048576"), NumberFormat::new("0.000"));
        let layers = book.format_layers(S).to_vec();
        let undo = book
            .sort(S, range("A1:B3"), &[SortKey::ascending(0)])
            .unwrap();
        assert_eq!(column(&book, "A", 1..=3), ["1", "2", "3.0"]);
        assert_eq!(column(&book, "B", 1..=3), ["0.25", "0.50", "50%"]);
        assert_eq!(column(&book, "C", 1..=1), ["7.000"]);
        let ranges: Vec<String> = book
            .format_layers(S)
            .iter()
            .map(|(r, _)| r.to_string())
            .collect();
        assert_eq!(ranges, ["A3", "C:C"]);
        book.undo_sort(undo);
        assert_eq!(book.format_layers(S), layers);
        assert_eq!(column(&book, "B", 1..=3), ["50%", "0.25", "0.50"]);
    }

    #[test]
    fn styles_move_with_their_cells() {
        let mut book = book(&[("A1", "3"), ("A2", "1"), ("A3", "2")]);
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        book.set_style(S, range("A1"), bold);
        let italic = CellStyle {
            italic: true,
            ..CellStyle::default()
        };
        book.set_cell_style(S, at("A3"), Some(italic));
        let undo = book
            .sort(S, range("A1:A3"), &[SortKey::ascending(0)])
            .unwrap();
        // 1, 2, 3: the bold 3 is now last and the italic 2 in the middle.
        assert!(book.style_at(S, at("A3")).bold);
        assert!(!book.style_at(S, at("A1")).bold);
        assert!(book.style_at(S, at("A2")).italic);
        assert!(!book.style_at(S, at("A3")).italic);
        book.undo_sort(undo);
        assert!(book.style_at(S, at("A1")).bold);
        assert!(book.style_at(S, at("A3")).italic);
        assert!(!book.style_at(S, at("A2")).italic);
    }

    #[test]
    fn layers_split_where_rows_leave_them() {
        let dest: HashMap<u32, u32> = [(0, 2), (2, 0)].into();
        // B1:D2 with columns A..C sorting rows 1 and 3 swapped.
        let parts = permute_layer(range("B1:D2"), (0, 2), &[0, 2], &dest).unwrap();
        let parts: Vec<String> = parts.iter().map(ToString::to_string).collect();
        assert_eq!(parts, ["D1:D2", "B2:C3"]);
        assert_eq!(permute_layer(range("A1:C3"), (0, 2), &[0, 2], &dest), None);
        assert_eq!(permute_layer(range("E1:E3"), (0, 2), &[0, 2], &dest), None);
    }

    #[test]
    fn notes_move_with_their_rows_and_sparklines_stay_as_in_excel() {
        use crate::{Note, Sparkline, SparklineGroup, SparklineKind};
        let mut b = book(&[("A1", "3"), ("A2", "9"), ("A3", "5"), ("A4", "1")]);
        b.set_note(S, at("A1"), Some(Note::new("three", None)));
        b.set_note(S, at("B3"), Some(Note::new("five", None)));
        b.set_note(S, at("D1"), Some(Note::new("outside", None)));
        b.add_sparkline_group(
            S,
            SparklineGroup {
                sparklines: vec![Sparkline {
                    at: at("C1"),
                    formula: "Sheet1!A1:B1".to_owned(),
                }],
                ..SparklineGroup::new(SparklineKind::Line)
            },
        );
        let sparklines = b.sparkline_snapshot();
        let undo = b
            .sort(S, range("A1:C4"), &[SortKey::descending(0)])
            .unwrap();
        assert_eq!(column(&b, "A", 1..=4), ["9", "5", "3", "1"]);
        let text = |b: &Book, cell: &str| b.note_at(S, at(cell)).map(|n| n.text.clone());
        assert_eq!(text(&b, "A3").as_deref(), Some("three"));
        assert_eq!(text(&b, "B2").as_deref(), Some("five"));
        assert_eq!(text(&b, "A1"), None);
        assert_eq!(
            text(&b, "D1").as_deref(),
            Some("outside"),
            "outside the range"
        );
        assert_eq!(b.sparkline_snapshot(), sparklines);
        b.undo_sort(undo);
        assert_eq!(text(&b, "A1").as_deref(), Some("three"));
        assert_eq!(text(&b, "B3").as_deref(), Some("five"));
        assert_eq!(text(&b, "A3"), None);
        assert_eq!(b.notes(S).unwrap().len(), 3);
    }

    #[test]
    fn links_in_one_row_move_with_it_and_the_rest_stay_as_in_excel() {
        use crate::Hyperlink;
        let mut b = book(&[("A1", "3"), ("A2", "9"), ("A3", "5"), ("A4", "1")]);
        for (cells, to) in [
            ("B1", "one"),
            ("B3:C3", "three"),
            ("C1:C2", "rows"),
            ("C4:D4", "out"),
            ("E2", "beside"),
        ] {
            b.set_hyperlink(S, range(cells), Hyperlink::to(&format!("https://{to}/")));
        }
        let before = b.link_snapshot();
        let undo = b
            .sort(S, range("A1:C4"), &[SortKey::descending(0)])
            .unwrap();
        assert_eq!(column(&b, "A", 1..=4), ["9", "5", "3", "1"]);
        let to = |b: &Book, cell: &str| b.hyperlink_at(S, at(cell)).map(|l| l.target.address());
        // Rows 1 and 3 went to 3 and 2; a link over two rows, or reaching
        // out of the range, stays, as in Excel.
        assert_eq!(to(&b, "B3").as_deref(), Some("https://one/"));
        assert_eq!(to(&b, "B2").as_deref(), Some("https://three/"));
        assert_eq!(to(&b, "C2").as_deref(), Some("https://three/"));
        assert_eq!(to(&b, "C1").as_deref(), Some("https://rows/"));
        assert_eq!(to(&b, "D4").as_deref(), Some("https://out/"));
        assert_eq!(to(&b, "E2").as_deref(), Some("https://beside/"));
        assert_eq!(to(&b, "B1"), None);
        b.undo_sort(undo);
        assert_eq!(b.link_snapshot(), before);
    }

    #[test]
    fn hidden_rows_stay_put() {
        let mut book = book(&[("A1", "3"), ("A2", "1"), ("A3", "2"), ("A4", "0")]);
        book.set_row_hidden(S, 1, true);
        book.sort(S, range("A1:A4"), &[SortKey::ascending(0)])
            .unwrap();
        assert_eq!(column(&book, "A", 1..=4), ["0", "1", "2", "3"]);
        book.set_input(S, at("A2"), "9").unwrap();
        book.sort(S, range("A1:A4"), &[SortKey::descending(0)])
            .unwrap();
        assert_eq!(column(&book, "A", 1..=4), ["3", "9", "2", "0"]);
    }

    #[test]
    fn current_region_is_bounded_by_empty_lines() {
        let book = book(&[
            ("B2", "h"),
            ("C2", "h"),
            ("B3", "1"),
            ("D4", "diagonal"),
            ("B6", "apart"),
        ]);
        assert_eq!(book.current_region(S, at("B2")), range("B2:D4"));
        assert_eq!(book.current_region(S, at("C3")), range("B2:D4"));
        assert_eq!(book.current_region(S, at("B6")), range("B6"));
        assert_eq!(book.current_region(S, at("F9")), range("F9"));
        let corner = self::book(&[("A1", "x"), ("A2", "y")]);
        assert_eq!(corner.current_region(S, at("A1")), range("A1:A2"));
    }

    #[test]
    fn header_rows_are_text_over_data() {
        let book = book(&[
            ("A1", "Name"),
            ("B1", "Age"),
            ("A2", "Ann"),
            ("B2", "31"),
            ("A3", "Bob"),
            ("B3", "27"),
            ("D1", "Fruit"),
            ("D2", "pear"),
            ("D3", "apple"),
            ("F1", "10"),
            ("F2", "20"),
            ("H1", "Total"),
            ("I1", "12"),
            ("H2", "x"),
            ("I2", "5"),
        ]);
        assert!(book.has_header_row(S, range("B1:B3"), 1));
        // Over text in the sort column, other columns give it away.
        assert!(book.has_header_row(S, range("A1:B3"), 0));
        // Text over text alone, or numbers on top, is data.
        assert!(!book.has_header_row(S, range("D1:D3"), 3));
        assert!(!book.has_header_row(S, range("F1:F2"), 5));
        assert!(
            !book.has_header_row(S, range("H1:I2"), 7),
            "a number on top"
        );
        assert!(!book.has_header_row(S, range("B1"), 1), "one row");
    }
}
