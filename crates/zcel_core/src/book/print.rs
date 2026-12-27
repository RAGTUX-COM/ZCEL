//! Each sheet's page setup (see `print.rs`), which moves with the sheet's
//! rows and columns, and the block of cells a sheet prints when it has no
//! print area.
//!
//! Excel keeps a print area and print titles as names of the sheet. Plain
//! ranges are in the [`PageSetup`] here. One made of a formula, such as
//! `OFFSET(Sheet1!$A$1,0,0,COUNTA(Sheet1!$A:$A),2)`, is a defined name of
//! the sheet like any other, called what Excel calls it, and is worked out
//! when the sheet is to be printed ([`Book::print_setup`]).

use std::borrow::Cow;
use std::sync::OnceLock;

use super::{Book, Grid, NameError};
use crate::formula;
use crate::print::{PageSetup, absolute_range, cols_of, cols_range, rows_of, rows_range};
use crate::{CellRange, CellRef, HAlign, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

/// The name of a sheet that is its print area, where a formula gives it.
pub const PRINT_AREA_NAME: &str = "Print_Area";
/// The same for the rows and columns printed on every page.
pub const PRINT_TITLES_NAME: &str = "Print_Titles";

/// What [`PRINT_AREA_NAME`] and [`PRINT_TITLES_NAME`] of a sheet say.
pub(super) type PrintNames = [Option<String>; 2];

/// The sheet whose print area or titles `name` is in `scope`, and which of
/// the two.
fn print_name_of(name: &str, scope: Option<SheetId>) -> Option<(&'static str, SheetId)> {
    [PRINT_AREA_NAME, PRINT_TITLES_NAME]
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .zip(scope)
}

/// The part of `range`, which has a fill or a border, that prints as empty
/// cells do, `last_row` being the last that holds something: as in Excel
/// whole columns down to it, unless they go on to the edge of the sheet,
/// and nothing of whole rows.
fn filled_block(range: CellRange, last_row: Option<u32>) -> Option<CellRange> {
    if range.is_whole_rows() {
        return None;
    }
    if !range.is_whole_columns() {
        return Some(range);
    }
    let end = (range.end.col < MAX_COLS - 1).then_some(range.end.col)?;
    Some(CellRange::new(range.start, CellRef::new(last_row?, end)))
}

fn default_setup() -> &'static PageSetup {
    static DEFAULT: OnceLock<PageSetup> = OnceLock::new();
    DEFAULT.get_or_init(PageSetup::default)
}

impl Book {
    /// How `sheet` prints, with the cells its print area and titles are
    /// now when a formula gives them. One that gives no cells of the sheet
    /// is as none, as in Excel.
    pub fn print_setup(&self, sheet: SheetId) -> Cow<'_, PageSetup> {
        let area = self.print_name(sheet, PRINT_AREA_NAME);
        let titles = self.print_name(sheet, PRINT_TITLES_NAME);
        if area.is_none() && titles.is_none() {
            return Cow::Borrowed(self.page_setup(sheet));
        }
        let mut setup = self.page_setup(sheet).clone();
        if let Some(area) = area {
            setup.print_area = area;
        }
        if let Some(titles) = titles {
            setup.title_rows = titles.iter().rev().find_map(|r| rows_of(*r));
            setup.title_cols = titles.iter().rev().find_map(|r| cols_of(*r));
        }
        Cow::Owned(setup)
    }

    /// The cells the sheet's own `name` stands for now, all of them on the
    /// sheet; `None` when it has no such name.
    fn print_name(&self, sheet: SheetId, name: &str) -> Option<Vec<CellRange>> {
        let is = |n: &&super::DefinedName| {
            n.scope() == Some(sheet) && n.name().eq_ignore_ascii_case(name)
        };
        let defined = self.names.iter().find(is)?;
        let areas = formula::evaluate_areas(&defined.expr, self, sheet).unwrap_or_default();
        if areas.iter().any(|(on, _)| *on != sheet) {
            return Some(Vec::new());
        }
        Some(areas.into_iter().map(|(_, range)| range).collect())
    }

    /// Changes how `sheet` prints to `next`, made from what
    /// [`Book::print_setup`] gave, and says whether that was a change. As
    /// Excel does it, a new print area or new titles take the place of
    /// those a formula gave, their name keeping its comment; page breaks
    /// leave the formulas; and any other
    /// change leaves the cells the formulas gave then in their place.
    pub fn change_print_setup(&mut self, sheet: SheetId, next: PageSetup) -> bool {
        let now = self.print_setup(sheet).into_owned();
        if next == now {
            return false;
        }
        let rest = PageSetup {
            print_area: now.print_area.clone(),
            title_rows: now.title_rows,
            title_cols: now.title_cols,
            row_breaks: now.row_breaks.clone(),
            col_breaks: now.col_breaks.clone(),
            pivot_row_breaks: now.pivot_row_breaks.clone(),
            pivot_col_breaks: now.pivot_col_breaks.clone(),
            ..next.clone()
        };
        let settles = rest != now;
        let titles = |s: &PageSetup| -> Vec<CellRange> {
            let cols = s.title_cols.map(cols_range);
            cols.into_iter()
                .chain(s.title_rows.map(rows_range))
                .collect()
        };
        let mut kept = next.clone();
        for (name, was, is) in [
            (
                PRINT_AREA_NAME,
                now.print_area.clone(),
                next.print_area.clone(),
            ),
            (PRINT_TITLES_NAME, titles(&now), titles(&next)),
        ] {
            let Some(formula) = self.name_formula(name, Some(sheet)).map(str::to_owned) else {
                continue;
            };
            // The name a comment was written for takes the new cells and
            // keeps the comment, which a `PageSetup` has no place for.
            let ends = was != is && !self.is_commented(name, sheet);
            if ends || (is.is_empty() && (settles || was != is)) {
                self.remove_name(name, Some(sheet));
                continue;
            }
            if (settles || was != is)
                && let Some(ranges) = self.ranges_text(sheet, &is)
                && ranges != formula
            {
                let _ = self.define_name(name, Some(sheet), &ranges);
            }
            // The name goes on saying it.
            if name == PRINT_AREA_NAME {
                kept.print_area.clear();
            } else {
                (kept.title_rows, kept.title_cols) = (None, None);
            }
        }
        self.set_page_setup(sheet, kept);
        true
    }

    /// Has a print area that is a name of `sheet`, made of a formula or
    /// with a comment, give way to `areas`, about to be chosen: it is no
    /// name any more, or the comment's name with those cells. Says whether
    /// there was one.
    pub fn replace_print_area_name(&mut self, sheet: SheetId, areas: &[CellRange]) -> bool {
        if self.name_formula(PRINT_AREA_NAME, Some(sheet)).is_none() {
            return false;
        }
        match self.ranges_text(sheet, areas) {
            Some(ranges) if self.is_commented(PRINT_AREA_NAME, sheet) => {
                drop(self.define_name(PRINT_AREA_NAME, Some(sheet), &ranges));
            }
            _ => drop(self.remove_name(PRINT_AREA_NAME, Some(sheet))),
        }
        true
    }

    /// Whether the sheet's own `name` has a comment.
    fn is_commented(&self, name: &str, sheet: SheetId) -> bool {
        let mut names = self.names.iter();
        names.any(|n| {
            n.scope() == Some(sheet) && n.name().eq_ignore_ascii_case(name) && n.comment().is_some()
        })
    }

    /// `ranges` as a name of `sheet` refers to them; `None` for none.
    fn ranges_text(&self, sheet: SheetId, ranges: &[CellRange]) -> Option<String> {
        let on = formula::quote_sheet_name(self.sheet_name(sheet));
        let ranges: Vec<String> = ranges
            .iter()
            .map(|r| format!("{on}!{}", absolute_range(*r)))
            .collect();
        (!ranges.is_empty()).then(|| ranges.join(","))
    }

    /// The ranges a print area or titles kept in `setup` are, as Excel
    /// writes them as a name of `sheet`: `Sheet1!$A:$B,Sheet1!$1:$2`.
    fn print_ranges_text(&self, sheet: SheetId, setup: &PageSetup, name: &str) -> Option<String> {
        let ranges: Vec<CellRange> = if name == PRINT_AREA_NAME {
            setup.print_area.clone()
        } else {
            let cols = setup.title_cols.map(cols_range);
            cols.into_iter()
                .chain(setup.title_rows.map(rows_range))
                .collect()
        };
        self.ranges_text(sheet, &ranges)
    }

    /// The print areas and titles that are plain ranges, as the names Excel
    /// has for them: the name, its sheet and what it refers to. Those that
    /// formulas give are among [`Book::names`].
    pub fn plain_print_names(&self) -> Vec<(&'static str, SheetId, String)> {
        let mut out = Vec::new();
        for sheet in self.sheet_ids() {
            for name in [PRINT_AREA_NAME, PRINT_TITLES_NAME] {
                if self.name_formula(name, Some(sheet)).is_none()
                    && let Some(is) = self.print_ranges_text(sheet, self.page_setup(sheet), name)
                {
                    out.push((name, sheet, is));
                }
            }
        }
        out
    }

    /// The definition of `name` in exactly `scope`, as
    /// [`Book::name_formula`] has it, a print area and titles that are
    /// plain ranges among them.
    pub fn definition(&self, name: &str, scope: Option<SheetId>) -> Option<Cow<'_, str>> {
        if let Some(formula) = self.name_formula(name, scope) {
            return Some(Cow::Borrowed(formula));
        }
        let (name, sheet) = print_name_of(name, scope)?;
        self.print_ranges_text(sheet, self.page_setup(sheet), name)
            .map(Cow::Owned)
    }

    /// Defines a name as [`Book::define_name`] does, a print area and
    /// titles among them: those given as plain ranges of their sheet are
    /// its [`PageSetup`]'s. Returns the previous definition.
    pub fn redefine(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
    ) -> Result<Option<String>, NameError> {
        let Some((name, sheet)) = print_name_of(name, scope) else {
            return self.define_name(name, scope, formula);
        };
        let was = self.definition(name, scope).map(Cow::into_owned);
        self.define_name(name, scope, formula)?;
        self.clear_plain(sheet, name);
        let now = self.print_setup(sheet).into_owned();
        let commented = self.is_commented(name, sheet);
        let plain = self.print_ranges_text(sheet, &now, name);
        if !commented && plain.as_deref() == self.name_formula(name, scope) {
            self.remove_name(name, scope);
            let mut setup = self.page_setup(sheet).clone();
            if name == PRINT_AREA_NAME {
                setup.print_area = now.print_area;
            } else {
                (setup.title_rows, setup.title_cols) = (now.title_rows, now.title_cols);
            }
            self.set_page_setup(sheet, setup);
        }
        Ok(was)
    }

    /// Removes a name as [`Book::remove_name`] does, a print area and
    /// titles among them, returning its definition.
    pub fn undefine(&mut self, name: &str, scope: Option<SheetId>) -> Option<String> {
        let was = self.definition(name, scope).map(Cow::into_owned);
        self.remove_name(name, scope);
        if let Some((name, sheet)) = print_name_of(name, scope) {
            self.clear_plain(sheet, name);
        }
        was
    }

    /// Takes the plain ranges of the print area or titles `name` away.
    fn clear_plain(&mut self, sheet: SheetId, name: &str) {
        let mut setup = self.page_setup(sheet).clone();
        if name == PRINT_AREA_NAME {
            setup.print_area.clear();
        } else {
            (setup.title_rows, setup.title_cols) = (None, None);
        }
        if setup != *self.page_setup(sheet) {
            self.set_page_setup(sheet, setup);
        }
    }

    pub(super) fn print_names(&self, sheet: SheetId) -> PrintNames {
        [PRINT_AREA_NAME, PRINT_TITLES_NAME]
            .map(|n| self.name_formula(n, Some(sheet)).map(str::to_owned))
    }

    pub(super) fn set_print_names(&mut self, sheet: SheetId, names: PrintNames) {
        for (name, formula) in [PRINT_AREA_NAME, PRINT_TITLES_NAME].into_iter().zip(names) {
            if self.name_formula(name, Some(sheet)) == formula.as_deref() {
                continue;
            }
            match formula {
                Some(f) => {
                    if self.define_name(name, Some(sheet), &f).is_err() {
                        let _ = self.define_opaque_name(name, Some(sheet), &f);
                    }
                }
                None => {
                    self.remove_name(name, Some(sheet));
                }
            }
        }
    }

    /// Gives `copy`, a copy of `sheet` as it was called `was`, its print
    /// area and titles made of formulas, reading the copy where they read
    /// the original, as in Excel.
    pub(super) fn copy_print_names(&mut self, sheet: SheetId, copy: SheetId, was: &str) {
        let now = self.sheet_name(copy).to_owned();
        let names = self
            .print_names(sheet)
            .map(|f| f.map(|f| formula::rename_sheet_references(&f, was, Some(&now))));
        self.set_print_names(copy, names);
    }

    /// How `sheet` prints, but for a print area or titles that a formula
    /// gives: [`Book::print_setup`] has those too.
    pub fn page_setup(&self, sheet: SheetId) -> &PageSetup {
        self.grid(sheet)
            .and_then(|g| g.page.as_deref())
            .unwrap_or_else(|| default_setup())
    }

    /// Sets how `sheet` prints. Not undoable, as in Excel.
    pub fn set_page_setup(&mut self, sheet: SheetId, mut setup: PageSetup) {
        // The mark of a break goes with the break.
        let PageSetup {
            row_breaks,
            col_breaks,
            pivot_row_breaks,
            pivot_col_breaks,
            ..
        } = &mut setup;
        pivot_row_breaks.retain(|b| row_breaks.contains(b));
        pivot_col_breaks.retain(|b| col_breaks.contains(b));
        if let Some(grid) = self.grid_mut(sheet) {
            grid.page = (!setup.is_default()).then(|| Box::new(setup));
        }
    }

    /// The blocks arrays spill into on `sheet`, whose values print.
    pub(crate) fn spilled_blocks(&self, sheet: SheetId) -> Vec<CellRange> {
        self.spill_areas(sheet).collect()
    }

    /// The block of cells a sheet prints without a print area: from `A1`,
    /// as Excel prints, to the last used row and column, counting cells
    /// that hold something, spilled values, merged blocks and cells with a
    /// fill or a border, which print even when empty. `None` for a sheet
    /// with nothing to print.
    pub fn print_extent(&self, sheet: SheetId) -> Option<CellRange> {
        let grid = self.grid(sheet)?;
        let mut extent: Option<CellRange> = None;
        let mut add = |r: CellRange| {
            extent = Some(extent.map_or(r, |e| e.union(&r)));
        };
        if let (Some(last_row), Some(last_col)) = (grid.cells.last_row(), grid.cells.last_col()) {
            add(CellRange::single(CellRef::new(last_row, last_col)));
        }
        for area in self.spill_areas(sheet) {
            add(area);
        }
        for m in grid.merges.iter() {
            add(*m);
        }
        // Cells that text may be centred across print where the rows hold
        // something, though they are empty.
        let last_row = grid.cells.last_row();
        for (at, style) in grid.cell_styles.iter() {
            if style.shown_fill().is_some()
                || style.gradient.is_some()
                || !style.borders.is_empty()
                || (style.h_align == HAlign::CenterAcross && Some(at.row) <= last_row)
            {
                add(CellRange::single(*at));
            }
        }
        for (range, patch) in grid.styles.iter() {
            let across = patch.h_align == Some(HAlign::CenterAcross);
            if let Some(last_row) = last_row.filter(|r| across && *r >= range.start.row)
                && !range.is_whole_rows()
            {
                let end = CellRef::new(range.end.row.min(last_row), range.end.col);
                add(CellRange::new(range.start, end));
            }
            let visible = matches!(patch.fill, Some(Some(_)))
                || matches!(patch.gradient, Some(Some(_)))
                || [patch.left, patch.right, patch.top, patch.bottom]
                    .iter()
                    .any(|b| matches!(b, Some(Some(_))));
            if visible && let Some(block) = filled_block(*range, last_row) {
                add(block);
            }
        }
        // A table prints whole, its empty cells too.
        for table in self.tables.iter().filter(|t| t.sheet == sheet) {
            add(table.range);
        }
        // What floats over the cells or is drawn in them prints too.
        for group in grid.sparklines.groups() {
            for sparkline in &group.sparklines {
                add(CellRange::single(sparkline.at));
            }
        }
        for drawing in grid.drawings.iter() {
            if let Some(end) = self.drawing_end(sheet, &drawing.anchor) {
                add(CellRange::single(end));
            }
        }
        extent.map(|e| CellRange::new(CellRef::new(0, 0), e.end))
    }

    /// Shows `seen` the blocks of `area`, the cells `sheet` prints without a
    /// print area, that something prints in, until it says to stop: what
    /// [`Book::print_extent`] goes by, but for hidden rows and columns,
    /// which print nothing.
    pub(crate) fn each_printed(
        &self,
        sheet: SheetId,
        area: CellRange,
        seen: &mut dyn FnMut(CellRange) -> bool,
    ) {
        let Some(grid) = self.grid(sheet) else {
            return;
        };
        // From the first line that shows to the last.
        let mut show = |block: CellRange| {
            let Some(b) = block.intersection(&area) else {
                return true;
            };
            let rows = (b.start.row..=b.end.row).rfind(|r| !self.is_row_hidden(sheet, *r));
            let cols = (b.start.col..=b.end.col).rfind(|c| !self.is_col_hidden(sheet, *c));
            let first = (b.start.row..=b.end.row).find(|r| !self.is_row_hidden(sheet, *r));
            let left = (b.start.col..=b.end.col).find(|c| !self.is_col_hidden(sheet, *c));
            match (first, left, rows, cols) {
                (Some(r0), Some(c0), Some(r1), Some(c1)) => {
                    seen(CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1)))
                }
                _ => true,
            }
        };
        // The likely last page first, which ends most searches at once.
        let corner = (grid.cells.last_row(), grid.cells.last_col());
        if let (Some(row), Some(col)) = corner
            && grid.cells.contains_key(&CellRef::new(row, col))
            && !show(CellRange::single(CellRef::new(row, col)))
        {
            return;
        }
        let last_row = grid.cells.last_row();
        let blocks =
            self.spill_areas(sheet)
                .chain(grid.merges.iter().copied())
                .chain(
                    self.tables
                        .iter()
                        .filter(|t| t.sheet == sheet)
                        .map(|t| t.range),
                )
                .chain(
                    grid.styles
                        .iter()
                        .filter(|(_, patch)| {
                            matches!(patch.fill, Some(Some(_)))
                                || matches!(patch.gradient, Some(Some(_)))
                                || [patch.left, patch.right, patch.top, patch.bottom]
                                    .iter()
                                    .any(|b| matches!(b, Some(Some(_))))
                        })
                        .filter_map(|(range, _)| filled_block(*range, last_row)),
                )
                .chain(
                    grid.cell_styles
                        .iter()
                        .filter(|(_, style)| {
                            style.shown_fill().is_some()
                                || style.gradient.is_some()
                                || !style.borders.is_empty()
                        })
                        .map(|(at, _)| CellRange::single(*at)),
                )
                .chain(
                    grid.sparklines
                        .groups()
                        .iter()
                        .flat_map(|g| g.sparklines.iter().map(|s| CellRange::single(s.at))),
                )
                .chain(grid.drawings.iter().filter_map(|d| {
                    let from = match d.anchor {
                        crate::Anchor::TwoCell { from, .. }
                        | crate::Anchor::OneCell { from, .. } => CellRef::new(from.row, from.col),
                        crate::Anchor::Absolute { .. } => CellRef::new(0, 0),
                    };
                    let end = self.drawing_end(sheet, &d.anchor)?;
                    Some(CellRange::new(
                        CellRef::new(from.row.min(end.row), from.col.min(end.col)),
                        end,
                    ))
                }));
        for block in blocks {
            if !show(block) {
                return;
            }
        }
        for (at, _) in grid.cells.iter() {
            let end = self.text_reach(sheet, at, area.end.col);
            if !show(CellRange::new(at, CellRef::new(at.row, end))) {
                return;
            }
        }
    }

    /// The last column the text of `at` may run over, up to `last`: a guess
    /// that is rather too far than too near.
    fn text_reach(&self, sheet: SheetId, at: CellRef, last: u32) -> u32 {
        /// What a character takes in pixels, in 11 points.
        const CHARACTER: f32 = 8.;
        let Some(crate::CellValue::Text(text)) = self.get(sheet, at) else {
            return at.col;
        };
        // Most text fits its cell, whose style need not be looked up.
        let chars = text.chars().count() as f32;
        let width = |col| self.col_width(sheet, col).map_or(64., |w| w * 7.);
        if at.col >= last || chars * CHARACTER * 0.5 < width(at.col) {
            return at.col;
        }
        let style = self.style_at(sheet, at);
        if style.wrap || matches!(style.h_align, HAlign::Right | HAlign::Fill) {
            return at.col;
        }
        let mut left = chars * CHARACTER * style.font_size.map_or(11., crate::FontSize::points)
            / 11.
            - width(at.col);
        let mut end = at.col;
        while left > 0. && end < last && !self.is_occupied(sheet, CellRef::new(at.row, end + 1)) {
            end += 1;
            left -= width(end);
        }
        end
    }

    /// The last cell a drawing reaches into, going by the sizes Excel
    /// gives the columns and rows.
    fn drawing_end(&self, sheet: SheetId, anchor: &crate::Anchor) -> Option<CellRef> {
        use crate::{Anchor, EMU_PER_PIXEL, Follows};
        // The line `size` pixels on from `start` pixels into line `line`.
        let walk = |mut line: u32, start: f32, size: f32, px: &dyn Fn(u32) -> f32, max: u32| {
            let mut left = start + size;
            while line + 1 < max && left > px(line) {
                left -= px(line);
                line += 1;
            }
            line
        };
        let col_px = |c: u32| {
            if self.is_col_hidden(sheet, c) {
                0.
            } else {
                self.col_width(sheet, c).map_or(64., |w| (w * 7.).round())
            }
        };
        let row_px = |r: u32| {
            if self.is_row_hidden(sheet, r) {
                0.
            } else {
                self.row_points(sheet, r) * 96. / 72.
            }
        };
        let px = |emu: i64| emu as f32 / EMU_PER_PIXEL as f32;
        let sized = |from: crate::Marker, size: (i64, i64)| {
            CellRef::new(
                walk(
                    from.row,
                    px(from.row_off),
                    px(size.1) - 1.,
                    &row_px,
                    MAX_ROWS,
                ),
                walk(
                    from.col,
                    px(from.col_off),
                    px(size.0) - 1.,
                    &col_px,
                    MAX_COLS,
                ),
            )
        };
        Some(match *anchor {
            Anchor::TwoCell {
                from,
                size: Some(size),
                follows: Follows::Move,
                ..
            }
            | Anchor::OneCell { from, size } => sized(from, size),
            // A corner at the very start of a cell does not reach into it.
            Anchor::TwoCell { from, to, .. } => CellRef::new(
                if to.row_off == 0 && to.row > from.row {
                    to.row - 1
                } else {
                    to.row
                },
                if to.col_off == 0 && to.col > from.col {
                    to.col - 1
                } else {
                    to.col
                },
            ),
            Anchor::Absolute { pos, size } => {
                sized(crate::Marker::default(), (pos.0 + size.0, pos.1 + size.1))
            }
        })
    }
}

/// Moves a sheet's page setup with its rows or columns.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    if let Some(page) = &mut grid.page {
        **page = page.after(edit);
    }
}

#[cfg(test)]
mod tests {
    use super::{PRINT_AREA_NAME, PRINT_TITLES_NAME};
    use crate::SheetId;

    const GROWING: &str = "OFFSET(Sheet1!$A$1,0,0,COUNTA(Sheet1!$A:$A),2)";

    /// A sheet of 60 rows, with a print area and titles made of formulas.
    fn growing() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..60 {
            book.set_input(sheet, CellRef::new(row, 0), "1").unwrap();
            book.set_input(sheet, CellRef::new(row, 6), "2").unwrap();
        }
        for (name, formula) in [
            (PRINT_AREA_NAME, GROWING),
            (PRINT_TITLES_NAME, "OFFSET(Sheet1!$1:$1,0,0,2),Sheet1!$A:$A"),
        ] {
            book.define_name(name, Some(sheet), formula).unwrap();
        }
        (book, sheet)
    }

    fn area(book: &Book, sheet: SheetId) -> String {
        let setup = book.print_setup(sheet);
        let areas = setup.print_area.iter().map(ToString::to_string);
        areas.collect::<Vec<_>>().join(",")
    }

    #[test]
    fn a_new_print_area_keeps_the_comment_of_its_name() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let on = Some(sheet);
        let area = |s: &str| crate::print::parse_range(s).unwrap();
        let said = |book: &Book, name: &str| {
            let is = |n: &&crate::DefinedName| n.name() == name;
            let name = book.names().iter().find(is)?;
            Some((name.formula().to_owned(), name.comment()?.to_owned()))
        };
        let text = |formula: &str, comment: &str| Some((formula.to_owned(), comment.to_owned()));
        for (name, formula) in [
            (PRINT_AREA_NAME, "Sheet1!$A$1:$C$5"),
            (PRINT_TITLES_NAME, "Sheet1!$1:$1"),
        ] {
            book.define_name(name, on, formula).unwrap();
            book.set_name_details(name, on, false, Some(name));
        }
        // As `Names("Print_Area").Comment` was in Excel 365 after each.
        let mut setup = book.print_setup(sheet).into_owned();
        setup.print_area = vec![area("B2:E9"), area("A12:B13")];
        assert!(book.change_print_setup(sheet, setup.clone()));
        let now = text("Sheet1!$B$2:$E$9,Sheet1!$A$12:$B$13", PRINT_AREA_NAME);
        assert_eq!(said(&book, PRINT_AREA_NAME), now);
        setup.title_rows = Some((0, 1));
        setup.title_cols = Some((0, 0));
        assert!(book.change_print_setup(sheet, setup.clone()));
        let now = text("Sheet1!$A:$A,Sheet1!$1:$2", PRINT_TITLES_NAME);
        assert_eq!(said(&book, PRINT_TITLES_NAME), now);
        assert_eq!(*book.print_setup(sheet), setup);
        // One made of a formula, given the cells it has.
        book.define_name(PRINT_AREA_NAME, on, "OFFSET(Sheet1!$A$1,0,0,3,3)")
            .unwrap();
        assert!(book.replace_print_area_name(sheet, &[area("A1:C3")]));
        let now = text("Sheet1!$A$1:$C$3", PRINT_AREA_NAME);
        assert_eq!(said(&book, PRINT_AREA_NAME), now);
        // Cleared, there is no name.
        setup.print_area.clear();
        assert!(book.change_print_setup(sheet, setup));
        assert_eq!(said(&book, PRINT_AREA_NAME), None);
        assert!(book.print_setup(sheet).print_area.is_empty());
    }

    /// Read from Excel 365 as `PageSetup.PrintArea` and the names'
    /// `RefersTo`.
    #[test]
    fn a_print_area_made_of_a_formula_is_worked_out() {
        let (mut book, sheet) = growing();
        assert_eq!(area(&book, sheet), "A1:B60");
        let setup = book.print_setup(sheet).into_owned();
        assert_eq!(
            (setup.title_rows, setup.title_cols),
            (Some((0, 1)), Some((0, 0)))
        );
        let pages = |book: &Book| {
            let job = crate::print::print_job(book, sheet, crate::print::PrintWhat::Sheet);
            let bands = &job[0].pagination.pages;
            (bands.len(), bands.iter().map(|p| p.cols.1).max())
        };
        assert_eq!(pages(&book), (2, Some(1)));
        for row in 60..120 {
            book.set_input(sheet, CellRef::new(row, 0), "1").unwrap();
        }
        assert_eq!(area(&book, sheet), "A1:B120");
        assert_eq!(pages(&book).0, 3);
        // It follows its cells and its sheet as any name does.
        book.edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(area(&book, sheet), "A2:B121");
        book.rename_sheet(sheet, "My Data").unwrap();
        assert_eq!(
            book.name_formula(PRINT_AREA_NAME, Some(sheet)),
            Some("OFFSET('My Data'!$A$2,0,0,COUNTA('My Data'!$A:$A),2)")
        );
        let copy = book.duplicate_sheet(sheet).unwrap();
        assert_eq!(
            book.name_formula(PRINT_AREA_NAME, Some(copy)),
            Some("OFFSET('My Data (2)'!$A$2,0,0,COUNTA('My Data (2)'!$A:$A),2)")
        );
        book.set_input(copy, CellRef::new(130, 0), "1").unwrap();
        assert_eq!(area(&book, copy), "A2:B122");
        assert_eq!(area(&book, sheet), "A2:B121");
    }

    #[test]
    fn what_a_print_area_may_be_made_of() {
        let (mut book, sheet) = growing();
        book.add_sheet(Some("Sheet2"), None).unwrap();
        book.define_name("MyArea", None, "Sheet1!$A$1:$C$70")
            .unwrap();
        for (formula, is) in [
            ("Sheet2!$A$1:$B$5", ""),
            ("5", ""),
            ("\"A1:B3\"", ""),
            ("1/0", ""),
            ("OFFSET(Sheet2!$A$1,0,0,3,3)", ""),
            ("OFFSET(Sheet1!$A$1,0,0,0,1)", ""),
            ("INDIRECT(\"A1:B3\")", "A1:B3"),
            ("IF(TRUE,INDIRECT(\"A1:B3\"))", "A1:B3"),
            ("INDEX(Sheet1!$A$1:$D$9,0,2)", "B1:B9"),
            (
                "OFFSET(Sheet1!$A$1,0,0,3,1),Sheet1!$D$1:$E$9",
                "A1:A3,D1:E9",
            ),
            (
                "(OFFSET(Sheet1!$A$1,0,0,3,1),OFFSET(Sheet1!$D$1,0,0,3,1))",
                "A1:A3,D1:D3",
            ),
            ("Sheet1!A1:B3", "A1:B3"),
            ("MyArea", "A1:C70"),
            ("CHOOSE(2,Sheet1!$A$1,Sheet1!$C$1:$D$70)", "C1:D70"),
            ("Sheet1!$A$1:$B$5 Sheet1!$B$2:$C$9", "B2:B5"),
            ("Sheet1!$A$1:INDEX(Sheet1!$A:$D,9,4)", "A1:D9"),
            ("Sheet1!$A$1:Sheet1!$C$9", "A1:C9"),
        ] {
            book.define_name(PRINT_AREA_NAME, Some(sheet), formula)
                .unwrap();
            assert_eq!(area(&book, sheet), is, "{formula}");
        }
        for (formula, rows, cols) in [
            ("OFFSET(Sheet1!$A:$A,0,0,,2)", None, Some((0, 1))),
            ("Sheet1!$A$1:$B$2", None, None),
            ("INDIRECT(\"1:3\")", Some((0, 2)), None),
        ] {
            book.define_name(PRINT_TITLES_NAME, Some(sheet), formula)
                .unwrap();
            let setup = book.print_setup(sheet);
            assert_eq!(
                (setup.title_rows, setup.title_cols),
                (rows, cols),
                "{formula}"
            );
        }
    }

    /// Read from Excel 365: page breaks leave the formulas, a new print
    /// area or new titles replace their own, and everything else puts the
    /// cells they stood for in their place, or nothing where there were
    /// none.
    #[test]
    fn changes_to_the_page_setup_settle_a_print_area_made_of_a_formula() {
        let names = |book: &Book, sheet| {
            [PRINT_AREA_NAME, PRINT_TITLES_NAME]
                .map(|n| book.name_formula(n, Some(sheet)).map(str::to_owned))
        };
        let changed = |change: &dyn Fn(&mut PageSetup)| {
            let (mut book, sheet) = growing();
            let before = names(&book, sheet);
            let mut setup = book.print_setup(sheet).into_owned();
            change(&mut setup);
            assert!(book.change_print_setup(sheet, setup.clone()));
            assert_eq!(*book.print_setup(sheet), setup);
            assert!(!book.change_print_setup(sheet, setup));
            (before, names(&book, sheet))
        };
        let (before, after) = changed(&|s| {
            s.row_breaks.insert(8);
        });
        assert_eq!(after, before);
        let (before, after) = changed(&|s| s.print_area.clear());
        assert_eq!(after, [None, before[1].clone()]);
        let (_, after) = changed(&|s| s.print_area = vec![parse_range("A1:B3").unwrap()]);
        assert_eq!(after[0], None);
        let (before, after) = changed(&|s| s.title_rows = Some((0, 0)));
        assert_eq!(after, [before[0].clone(), None]);
        let (_, after) = changed(&|s| s.margins.left = 0.25);
        assert_eq!(
            after.map(Option::unwrap),
            ["Sheet1!$A$1:$B$60", "Sheet1!$A:$A,Sheet1!$1:$2"]
        );
        let (mut book, sheet) = growing();
        book.define_name(PRINT_AREA_NAME, Some(sheet), "5").unwrap();
        let mut setup = book.print_setup(sheet).into_owned();
        setup.gridlines = true;
        book.change_print_setup(sheet, setup);
        assert_eq!(names(&book, sheet)[0], None);
    }

    #[test]
    fn a_custom_view_puts_a_print_area_made_of_a_formula_back() {
        let (mut book, sheet) = growing();
        book.add_custom_view("First", true, false, Vec::new());
        let id = book.custom_views()[0].id.clone();
        for row in 60..80 {
            book.set_input(sheet, CellRef::new(row, 0), "1").unwrap();
        }
        let before = book.views_snapshot(true);
        assert!(book.show_custom_view(&id));
        assert_eq!(area(&book, sheet), "A1:B60");
        let shown = book.swap_views(before);
        assert_eq!(
            book.name_formula(PRINT_AREA_NAME, Some(sheet)),
            Some(GROWING)
        );
        assert_eq!(area(&book, sheet), "A1:B80");
        book.swap_views(shown);
        assert_eq!(area(&book, sheet), "A1:B60");
        assert_eq!(book.name_formula(PRINT_AREA_NAME, Some(sheet)), None);
    }

    use crate::print::{PageSetup, parse_range};
    use crate::{Axis, Book, CellRef, LineEdit};

    #[test]
    fn page_setup_moves_with_rows_and_undoes() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(30, 0), "x").unwrap();
        let setup = PageSetup {
            print_area: vec![parse_range("A1:C20").unwrap()],
            row_breaks: [10].into(),
            ..PageSetup::default()
        };
        book.set_page_setup(sheet, setup.clone());
        let undo = book
            .edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.page_setup(sheet).print_area,
            vec![parse_range("A3:C22").unwrap()]
        );
        assert_eq!(book.page_setup(sheet).row_breaks, [12].into());
        book.undo_lines(undo);
        assert_eq!(book.page_setup(sheet), &setup);
    }

    #[test]
    fn copies_of_a_sheet_print_alike() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let setup = PageSetup {
            scale: 80,
            ..PageSetup::default()
        };
        book.set_page_setup(sheet, setup.clone());
        let copy = book.duplicate_sheet(sheet).unwrap();
        assert_eq!(book.page_setup(copy), &setup);
    }

    #[test]
    fn the_print_extent_runs_from_a1_to_the_last_used_cell() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        assert_eq!(book.print_extent(sheet), None);
        book.set_input(sheet, CellRef::new(4, 3), "x").unwrap();
        book.set_input(sheet, CellRef::new(9, 5), "y").unwrap();
        assert_eq!(
            book.print_extent(sheet),
            Some(parse_range("A1:F10").unwrap())
        );
        book.set_style(
            sheet,
            parse_range("H12").unwrap(),
            crate::StylePatch {
                fill: Some(Some(crate::Color::rgb(0xFF0000))),
                ..crate::StylePatch::default()
            },
        );
        assert_eq!(
            book.print_extent(sheet),
            Some(parse_range("A1:H12").unwrap())
        );
    }
}
