//! A workbook: named sheets of cells whose formulas are kept up to date,
//! including formulas that read other sheets.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;

use crate::formula::{self, BinaryOp, CellSource, Expr, FormulaError, UnaryOp};
use crate::{
    CellError, CellRange, CellRef, CellValue, Direction, MAX_COLS, MAX_ROWS, NumberFormat, SheetId,
};

/// Ranges up to this many cells are expanded into the per-cell dependency
/// index; larger ones are kept in a list that is scanned on each change.
const INDEXED_RANGE_CELLS: u64 = 64;

/// Longest sheet name other spreadsheets accept.
const MAX_SHEET_NAME: usize = 31;

/// A cell on a particular sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Addr {
    sheet: SheetId,
    at: CellRef,
}

#[derive(Debug, Clone)]
struct Formula {
    expr: Expr,
    /// Everything the formula reads, with unqualified references resolved
    /// to the formula's own sheet.
    deps: Vec<(SheetId, CellRange)>,
    /// The last computed result.
    value: CellValue,
}

#[derive(Debug, Clone)]
enum Content {
    Value(CellValue),
    Formula(Box<Formula>),
}

#[derive(Debug, Clone)]
struct Cell {
    /// Exactly what the user typed, shown when the cell is edited.
    input: String,
    content: Content,
    /// The format implied by the input (`12%`, `2026-11-07`), or for a
    /// formula, by what it refers to when entered. Derived from the input,
    /// so undoing an edit restores it too.
    implicit: Option<NumberFormat>,
}

impl Cell {
    fn value(&self) -> &CellValue {
        match &self.content {
            Content::Value(v) => v,
            Content::Formula(f) => &f.value,
        }
    }

    fn formula(&self) -> Option<&Formula> {
        match &self.content {
            Content::Formula(f) => Some(f),
            Content::Value(_) => None,
        }
    }
}

/// One sheet's contents.
#[derive(Debug, Clone, Default)]
struct Grid {
    cells: HashMap<CellRef, Cell>,
    /// Number formats applied to ranges, later layers on top.
    formats: Vec<(CellRange, NumberFormat)>,
    /// Formats of single cells, as read from files. Applied layers win.
    cell_formats: HashMap<CellRef, NumberFormat>,
    /// Columns with a width set, in characters (see [`Book::col_width`]).
    col_widths: BTreeMap<u32, f32>,
}

#[derive(Debug, Clone)]
struct SheetData {
    id: SheetId,
    name: String,
    grid: Grid,
}

/// Why a sheet could not be named, added or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetError {
    EmptyName,
    NameTooLong,
    /// Names cannot contain `: \ / ? * [ ]` or start or end with `'`.
    InvalidCharacter(char),
    DuplicateName(String),
    /// A workbook always keeps at least one sheet.
    LastSheet,
    NoSuchSheet,
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("A sheet name cannot be empty"),
            Self::NameTooLong => write!(
                f,
                "A sheet name can have at most {MAX_SHEET_NAME} characters"
            ),
            Self::InvalidCharacter(c) => write!(f, "A sheet name cannot contain \"{c}\""),
            Self::DuplicateName(name) => write!(f, "There is already a sheet named \"{name}\""),
            Self::LastSheet => f.write_str("A workbook needs at least one sheet"),
            Self::NoSuchSheet => f.write_str("That sheet no longer exists"),
        }
    }
}

impl std::error::Error for SheetError {}

/// Named sheets of cells. Every edit recalculates only the formulas that
/// (transitively) read the changed cells, on any sheet.
#[derive(Debug, Clone)]
pub struct Book {
    /// In tab order.
    sheets: Vec<SheetData>,
    next_id: u32,
    /// Cell → formulas reading it through a reference or a small range.
    dependents: HashMap<Addr, HashSet<Addr>>,
    /// Large ranges read by formulas, as `(sheet, range, formula cell)`.
    wide: Vec<(SheetId, CellRange, Addr)>,
}

impl Default for Book {
    fn default() -> Self {
        Self::new()
    }
}

impl Book {
    /// A book with one empty sheet, "Sheet1".
    pub fn new() -> Self {
        Self {
            sheets: vec![SheetData {
                id: SheetId(0),
                name: "Sheet1".to_owned(),
                grid: Grid::default(),
            }],
            next_id: 1,
            dependents: HashMap::new(),
            wide: Vec::new(),
        }
    }

    // ---- Sheets ----------------------------------------------------------

    /// Sheet ids in tab order.
    pub fn sheet_ids(&self) -> Vec<SheetId> {
        self.sheets.iter().map(|s| s.id).collect()
    }

    pub fn first_sheet(&self) -> SheetId {
        self.sheets[0].id
    }

    pub fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    pub fn contains_sheet(&self, sheet: SheetId) -> bool {
        self.sheets.iter().any(|s| s.id == sheet)
    }

    /// The sheet's position in tab order.
    pub fn sheet_index(&self, sheet: SheetId) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == sheet)
    }

    pub fn sheet_name(&self, sheet: SheetId) -> &str {
        self.data(sheet).map_or("", |s| s.name.as_str())
    }

    /// Finds a sheet by name, ignoring case.
    pub fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .find(|s| s.name.to_lowercase() == name.to_lowercase())
            .map(|s| s.id)
    }

    /// Adds a sheet after `after` (or at the end), named `name` or the next
    /// free "SheetN".
    pub fn add_sheet(
        &mut self,
        name: Option<&str>,
        after: Option<SheetId>,
    ) -> Result<SheetId, SheetError> {
        let name = match name {
            Some(name) => {
                self.validate_name(name, None)?;
                name.to_owned()
            }
            None => (self.sheets.len() + 1..)
                .map(|n| format!("Sheet{n}"))
                .find(|n| self.sheet_by_name(n).is_none())
                .expect("some number is free"),
        };
        let id = SheetId(self.next_id);
        self.next_id += 1;
        let at = after
            .and_then(|a| self.sheet_index(a))
            .map_or(self.sheets.len(), |i| i + 1);
        self.sheets.insert(
            at,
            SheetData {
                id,
                name,
                grid: Grid::default(),
            },
        );
        Ok(id)
    }

    /// Renames a sheet, rewriting formulas that refer to it by name.
    pub fn rename_sheet(&mut self, sheet: SheetId, name: &str) -> Result<(), SheetError> {
        self.validate_name(name, Some(sheet))?;
        let old = self
            .data(sheet)
            .ok_or(SheetError::NoSuchSheet)?
            .name
            .clone();
        for addr in self.formulas_reading(sheet) {
            let cell = self.cell_mut(addr).expect("formula cells exist");
            let src = cell.input.strip_prefix('=').unwrap_or(&cell.input);
            cell.input = format!(
                "={}",
                formula::rename_sheet_references(src, &old, Some(name))
            );
        }
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.name = name.to_owned();
        }
        Ok(())
    }

    /// Deletes a sheet. Formulas elsewhere that read it get `#REF!` in place
    /// of those references.
    pub fn remove_sheet(&mut self, sheet: SheetId) -> Result<(), SheetError> {
        if self.sheets.len() == 1 {
            return Err(SheetError::LastSheet);
        }
        let index = self.sheet_index(sheet).ok_or(SheetError::NoSuchSheet)?;
        let old = self.sheets[index].name.clone();
        let readers: Vec<Addr> = self
            .formulas_reading(sheet)
            .into_iter()
            .filter(|a| a.sheet != sheet)
            .collect();
        let cells: Vec<CellRef> = self.sheets[index].grid.cells.keys().copied().collect();
        for at in cells {
            self.remove(Addr { sheet, at });
        }
        self.dependents.retain(|addr, _| addr.sheet != sheet);
        self.wide.retain(|(s, _, _)| *s != sheet);
        self.sheets.remove(index);

        for addr in &readers {
            let input = self.cell(*addr).expect("formula cells exist").input.clone();
            let src = input.strip_prefix('=').unwrap_or(&input);
            let rewritten = format!("={}", formula::rename_sheet_references(src, &old, None));
            let content = self.lenient_content(&rewritten);
            self.write(*addr, &rewritten, content);
        }
        self.recalculate(&readers);
        Ok(())
    }

    /// Moves a sheet to position `index` in tab order.
    pub fn move_sheet(&mut self, sheet: SheetId, index: usize) {
        if let Some(from) = self.sheet_index(sheet) {
            let data = self.sheets.remove(from);
            self.sheets.insert(index.min(self.sheets.len()), data);
        }
    }

    fn validate_name(&self, name: &str, renaming: Option<SheetId>) -> Result<(), SheetError> {
        if name.trim().is_empty() {
            return Err(SheetError::EmptyName);
        }
        if name.chars().count() > MAX_SHEET_NAME {
            return Err(SheetError::NameTooLong);
        }
        if let Some(c) = name
            .chars()
            .find(|c| matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']'))
        {
            return Err(SheetError::InvalidCharacter(c));
        }
        if name.starts_with('\'') || name.ends_with('\'') {
            return Err(SheetError::InvalidCharacter('\''));
        }
        match self.sheet_by_name(name) {
            Some(existing) if Some(existing) != renaming => Err(SheetError::DuplicateName(
                self.sheet_name(existing).to_owned(),
            )),
            _ => Ok(()),
        }
    }

    /// Formula cells (on any sheet) that read anything on `sheet`.
    fn formulas_reading(&self, sheet: SheetId) -> Vec<Addr> {
        let mut out: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|data| {
                data.grid.cells.iter().filter_map(move |(at, cell)| {
                    let reads = cell.formula()?.deps.iter().any(|(s, _)| *s == sheet);
                    reads.then_some(Addr {
                        sheet: data.id,
                        at: *at,
                    })
                })
            })
            .collect();
        out.sort_unstable();
        out
    }

    fn data(&self, sheet: SheetId) -> Option<&SheetData> {
        self.sheets.iter().find(|s| s.id == sheet)
    }

    fn grid(&self, sheet: SheetId) -> Option<&Grid> {
        self.data(sheet).map(|s| &s.grid)
    }

    fn grid_mut(&mut self, sheet: SheetId) -> Option<&mut Grid> {
        self.sheets
            .iter_mut()
            .find(|s| s.id == sheet)
            .map(|s| &mut s.grid)
    }

    fn cell(&self, addr: Addr) -> Option<&Cell> {
        self.grid(addr.sheet)?.cells.get(&addr.at)
    }

    fn cell_mut(&mut self, addr: Addr) -> Option<&mut Cell> {
        self.grid_mut(addr.sheet)?.cells.get_mut(&addr.at)
    }

    // ---- Cells -----------------------------------------------------------

    /// The displayed value: a constant, or a formula's current result.
    pub fn get(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.cell(Addr { sheet, at }).map(Cell::value)
    }

    /// The raw text the user entered in a cell, including any leading `=`.
    pub fn input(&self, sheet: SheetId, at: CellRef) -> Option<&str> {
        self.cell(Addr { sheet, at }).map(|c| c.input.as_str())
    }

    pub fn is_occupied(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at }).is_some()
    }

    pub fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at })
            .is_some_and(|c| c.formula().is_some())
    }

    pub fn has_formulas(&self, sheet: SheetId) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.cells.values().any(|c| c.formula().is_some()))
    }

    /// Cells on `sheet` that hold something.
    pub fn len(&self, sheet: SheetId) -> usize {
        self.grid(sheet).map_or(0, |g| g.cells.len())
    }

    /// Whether every sheet is empty.
    pub fn is_empty(&self) -> bool {
        self.sheets.iter().all(|s| s.grid.cells.is_empty())
    }

    /// Checks formula text (without its `=`) against this book's sheets.
    pub fn check_formula(&self, src: &str) -> Result<(), FormulaError> {
        formula::parse_with(src, &|name| self.sheet_by_name(name)).map(|_| ())
    }

    /// Sets a cell from raw user input and recalculates what depends on it.
    ///
    /// Input starting with `=` is a formula; a syntax error leaves the book
    /// unchanged. Empty input clears the cell.
    pub fn set_input(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        input: &str,
    ) -> Result<(), FormulaError> {
        let content = self.content_of(input)?;
        let addr = Addr { sheet, at };
        self.write(addr, input, content);
        self.recalculate(&[addr]);
        Ok(())
    }

    /// Writes many cells at once, recalculating once at the end, and returns
    /// what each cell held before (`""` for empty) so the batch can be undone.
    ///
    /// Unlike [`Book::set_input`] this never fails: a formula with a syntax
    /// error is stored as text, which is what pasted data needs. Edits to
    /// sheets that do not exist are skipped.
    pub fn apply(
        &mut self,
        edits: &[(SheetId, CellRef, String)],
    ) -> Vec<(SheetId, CellRef, String)> {
        let mut previous = Vec::with_capacity(edits.len());
        let mut changed = Vec::with_capacity(edits.len());
        for (sheet, at, input) in edits {
            if !self.contains_sheet(*sheet) {
                continue;
            }
            let addr = Addr {
                sheet: *sheet,
                at: *at,
            };
            let old = self.input(*sheet, *at).unwrap_or_default().to_owned();
            previous.push((*sheet, *at, old));
            let content = self.lenient_content(input);
            self.write(addr, input, content);
            changed.push(addr);
        }
        self.recalculate(&changed);
        // Undo must restore in reverse so repeated cells end at their oldest value.
        previous.reverse();
        previous
    }

    /// The block from `A1` to the last occupied row and column, or `None`
    /// for an empty sheet.
    pub fn used_range(&self, sheet: SheetId) -> Option<CellRange> {
        let cells = &self.grid(sheet)?.cells;
        let last_row = cells.keys().map(|at| at.row).max()?;
        let last_col = cells.keys().map(|at| at.col).max()?;
        Some(CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(last_row, last_col),
        ))
    }

    /// The raw inputs of occupied cells in `range`, in row-major order.
    pub fn inputs_in(&self, sheet: SheetId, range: CellRange) -> Vec<(CellRef, &str)> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let mut out: Vec<(CellRef, &str)> = grid
            .cells
            .iter()
            .filter(|(at, _)| range.contains(**at))
            .map(|(at, c)| (*at, c.input.as_str()))
            .collect();
        out.sort_unstable_by_key(|(at, _)| *at);
        out
    }

    /// Occupied cells inside `range`, in no particular order.
    pub fn values_in(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> impl Iterator<Item = (CellRef, &CellValue)> {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.cells.iter())
            .filter(move |(at, _)| range.contains(**at))
            .map(|(at, c)| (*at, c.value()))
    }

    /// Clears every cell in `range`.
    pub fn clear_range(&mut self, sheet: SheetId, range: CellRange) {
        let cleared: Vec<Addr> = self
            .inputs_in(sheet, range)
            .into_iter()
            .map(|(at, _)| Addr { sheet, at })
            .collect();
        for addr in &cleared {
            self.remove(*addr);
        }
        self.recalculate(&cleared);
    }

    /// Where a data-edge jump (Ctrl/Cmd + arrow) from `from` lands.
    ///
    /// Inside a run of filled cells it stops at the last filled cell of the run;
    /// otherwise it stops at the next filled cell, or the sheet edge if none.
    pub fn jump(&self, sheet: SheetId, from: CellRef, dir: Direction) -> CellRef {
        let occupied = |at: CellRef| self.is_occupied(sheet, at);
        let Some(next) = from.step(dir) else {
            return from;
        };
        if occupied(from) && occupied(next) {
            let mut at = next;
            while let Some(n) = at.step(dir).filter(|n| occupied(*n)) {
                at = n;
            }
            return at;
        }

        // Nearest occupied cell beyond `from` on the same line, without
        // walking up to a million empty cells.
        let ahead = |at: &CellRef| match dir {
            Direction::Up => at.col == from.col && at.row < from.row,
            Direction::Down => at.col == from.col && at.row > from.row,
            Direction::Left => at.row == from.row && at.col < from.col,
            Direction::Right => at.row == from.row && at.col > from.col,
        };
        let distance = |at: &CellRef| from.row.abs_diff(at.row) + from.col.abs_diff(at.col);
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.cells.keys())
            .filter(|at| ahead(at))
            .min_by_key(|at| distance(at))
            .copied()
            .unwrap_or_else(|| {
                let (dr, dc) = dir.delta();
                let far = i64::from(MAX_ROWS.max(MAX_COLS));
                from.offset(dr * far, dc * far)
            })
    }

    fn content_of(
        &self,
        input: &str,
    ) -> Result<Option<(Content, Option<NumberFormat>)>, FormulaError> {
        Ok(match input.strip_prefix('=') {
            Some(src) => {
                let expr = formula::parse_with(src, &|name| self.sheet_by_name(name))?;
                let formula = Formula {
                    deps: Vec::new(), // resolved in `write`, which knows the sheet
                    expr,
                    value: CellValue::Number(0.),
                };
                Some((Content::Formula(Box::new(formula)), None))
            }
            None => CellValue::parse_input_with_format(input)
                .map(|(value, format)| (Content::Value(value), format)),
        })
    }

    /// Content for `input`, storing a formula with a syntax error as text.
    fn lenient_content(&self, input: &str) -> Option<(Content, Option<NumberFormat>)> {
        self.content_of(input)
            .unwrap_or_else(|_| Some((Content::Value(CellValue::Text(input.to_owned())), None)))
    }

    /// Replaces a cell's content and dependency links, without recalculating.
    fn write(&mut self, addr: Addr, input: &str, content: Option<(Content, Option<NumberFormat>)>) {
        self.remove(addr);
        let Some((mut content, mut implicit)) = content else {
            return;
        };
        if let Content::Formula(f) = &mut content {
            f.deps = f
                .expr
                .references()
                .into_iter()
                .map(|(sheet, range)| (sheet.unwrap_or(addr.sheet), range))
                .collect();
            let deps = f.deps.clone();
            self.link(addr, &deps);
            implicit = self.infer_format(addr.sheet, &f.expr);
        }
        if let Some(grid) = self.grid_mut(addr.sheet) {
            let cell = Cell {
                input: input.to_owned(),
                content,
                implicit,
            };
            grid.cells.insert(addr.at, cell);
        }
    }

    // ---- Number formats and column widths ------------------------------

    /// The format a cell displays numbers with; `None` means General.
    ///
    /// A format applied to the cell's range wins; then a format stored for
    /// the cell (from a file); then the format its input implied.
    pub fn format_at(&self, sheet: SheetId, at: CellRef) -> Option<&NumberFormat> {
        let grid = self.grid(sheet)?;
        let applied = grid
            .formats
            .iter()
            .rev()
            .find(|(range, _)| range.contains(at))
            .map(|(_, f)| f);
        match applied.or_else(|| grid.cell_formats.get(&at)) {
            Some(f) if f.is_general() => None,
            Some(f) => Some(f),
            None => grid.cells.get(&at)?.implicit.as_ref(),
        }
    }

    /// Stores a format for one cell, as files record them. Unlike
    /// [`Book::set_format`] this is meant for loading, not for undoable edits.
    pub fn set_cell_format(&mut self, sheet: SheetId, at: CellRef, format: Option<NumberFormat>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match format {
                Some(f) => grid.cell_formats.insert(at, f),
                None => grid.cell_formats.remove(&at),
            };
        }
    }

    /// What a cell shows: its value, with numbers in the cell's format.
    pub fn display(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        Some(match self.get(sheet, at)? {
            CellValue::Number(n) => match self.format_at(sheet, at) {
                Some(format) => format.format(*n),
                None => crate::format_general(*n),
            },
            other => other.to_string(),
        })
    }

    /// Applies `format` to every cell in `range`, including empty cells and
    /// cells filled later. Applying General shows plain numbers, even in
    /// cells typed as `12%`.
    pub fn set_format(&mut self, sheet: SheetId, range: CellRange, format: NumberFormat) {
        if let Some(grid) = self.grid_mut(sheet) {
            // Layers this one hides completely are no longer needed.
            grid.formats
                .retain(|(r, _)| !(range.contains(r.start) && range.contains(r.end)));
            grid.formats.push((range, format));
        }
    }

    /// All applied format layers of a sheet, for saving or undo.
    pub fn format_layers(&self, sheet: SheetId) -> &[(CellRange, NumberFormat)] {
        self.grid(sheet).map_or(&[], |g| g.formats.as_slice())
    }

    pub fn set_format_layers(&mut self, sheet: SheetId, layers: Vec<(CellRange, NumberFormat)>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.formats = layers;
        }
    }

    /// A column's width, if one was set, in the unit spreadsheet files use:
    /// the number of digit widths of the default font, padding included.
    /// Views turn it into pixels with their own font's digit width.
    pub fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        self.grid(sheet)?.col_widths.get(&col).copied()
    }

    /// Sets (or with `None`, resets) a column's width, in characters.
    pub fn set_col_width(&mut self, sheet: SheetId, col: u32, width: Option<f32>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match width {
                Some(w) => grid.col_widths.insert(col, w),
                None => grid.col_widths.remove(&col),
            };
        }
    }

    /// Every column with a width set, in characters.
    pub fn col_widths(&self, sheet: SheetId) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.col_widths.iter().map(|(c, w)| (*c, *w)))
    }

    /// The format a new formula takes from what it computes: a date from
    /// `=A1+7` when A1 is a date, a currency from `=SUM(B1:B9)` over currency.
    fn infer_format(&self, sheet: SheetId, expr: &Expr) -> Option<NumberFormat> {
        match expr {
            Expr::Ref(at) => self.format_at(sheet, *at).cloned(),
            Expr::Range(r) => self.format_at(sheet, r.start).cloned(),
            Expr::SheetRef(other, r) => self.format_at(*other, r.start).cloned(),
            Expr::Unary(UnaryOp::Neg | UnaryOp::Plus, e) => self.infer_format(sheet, e),
            Expr::Binary(op @ (BinaryOp::Add | BinaryOp::Sub), l, r) => {
                let (l, r) = (self.infer_format(sheet, l), self.infer_format(sheet, r));
                // The difference of two dates is a number of days.
                let both_dates = l
                    .as_ref()
                    .zip(r.as_ref())
                    .is_some_and(|(l, r)| l.is_date() && r.is_date());
                if *op == BinaryOp::Sub && both_dates {
                    None
                } else {
                    l.or(r)
                }
            }
            Expr::Call(name, args) => match name.as_str() {
                "SUM" | "MIN" | "MAX" | "AVERAGE" => self.infer_format(sheet, args.first()?),
                "DATE" | "TODAY" => Some(NumberFormat::new("yyyy-mm-dd")),
                "NOW" => Some(NumberFormat::new("yyyy-mm-dd h:mm")),
                _ => None,
            },
            _ => None,
        }
    }

    // ---- Dependency graph ------------------------------------------------

    /// Removes a cell and its formula's dependency links, without recalculating.
    fn remove(&mut self, addr: Addr) {
        let removed = self
            .grid_mut(addr.sheet)
            .and_then(|g| g.cells.remove(&addr.at));
        if let Some(Cell {
            content: Content::Formula(f),
            ..
        }) = removed
        {
            self.unlink(addr, &f.deps);
        }
    }

    fn link(&mut self, formula: Addr, deps: &[(SheetId, CellRange)]) {
        for (sheet, range) in deps {
            if area(range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(range) {
                    let read = Addr { sheet: *sheet, at };
                    self.dependents.entry(read).or_default().insert(formula);
                }
            } else {
                self.wide.push((*sheet, *range, formula));
            }
        }
    }

    fn unlink(&mut self, formula: Addr, deps: &[(SheetId, CellRange)]) {
        for (sheet, range) in deps {
            if area(range) <= INDEXED_RANGE_CELLS {
                for at in cells_of(range) {
                    let read = Addr { sheet: *sheet, at };
                    if let Some(set) = self.dependents.get_mut(&read) {
                        set.remove(&formula);
                        if set.is_empty() {
                            self.dependents.remove(&read);
                        }
                    }
                }
            } else if let Some(i) = self
                .wide
                .iter()
                .position(|e| *e == (*sheet, *range, formula))
            {
                self.wide.swap_remove(i);
            }
        }
    }

    /// Formula cells that read `addr` directly.
    fn dependents_of(&self, addr: Addr) -> Vec<Addr> {
        let mut out: Vec<Addr> = self
            .dependents
            .get(&addr)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        out.extend(
            self.wide
                .iter()
                .filter(|(sheet, range, _)| *sheet == addr.sheet && range.contains(addr.at))
                .map(|(_, _, f)| *f),
        );
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Re-evaluates every formula downstream of `changed`, in dependency order.
    ///
    /// Formulas that cannot be ordered because they sit on, or downstream of,
    /// a reference cycle get `#CIRC!`.
    fn recalculate(&mut self, changed: &[Addr]) {
        // Walk the dependents, recording edges and how many affected cells each
        // formula waits on.
        let mut edges: HashMap<Addr, Vec<Addr>> = HashMap::new();
        let mut waiting: HashMap<Addr, usize> = HashMap::new();
        let mut seen: HashSet<Addr> = changed.iter().copied().collect();
        let mut queue: VecDeque<Addr> = seen.iter().copied().collect();
        while let Some(cell) = queue.pop_front() {
            let deps = self.dependents_of(cell);
            for &f in &deps {
                *waiting.entry(f).or_default() += 1;
                if seen.insert(f) {
                    queue.push_back(f);
                }
            }
            edges.insert(cell, deps);
        }

        // Kahn's algorithm: evaluate each formula once all its inputs are done.
        let mut ready: Vec<Addr> = seen
            .iter()
            .filter(|c| !waiting.contains_key(c))
            .copied()
            .collect();
        while let Some(cell) = ready.pop() {
            if let Some(f) = self.cell(cell).and_then(Cell::formula) {
                let value = formula::evaluate(&f.expr, self, cell.sheet);
                self.set_result(cell, value);
            }
            for f in edges.remove(&cell).unwrap_or_default() {
                let n = waiting.get_mut(&f).expect("every edge target is counted");
                *n -= 1;
                if *n == 0 {
                    waiting.remove(&f);
                    ready.push(f);
                }
            }
        }

        for cell in waiting.into_keys() {
            self.set_result(cell, CellValue::Error(CellError::Circular));
        }
    }

    fn set_result(&mut self, addr: Addr, value: CellValue) {
        if let Some(Cell {
            content: Content::Formula(f),
            ..
        }) = self.cell_mut(addr)
        {
            f.value = value;
        }
    }
}

impl CellSource for Book {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.get(sheet, at)
    }

    fn for_each_in(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(&CellValue)) {
        let Some(grid) = self.grid(sheet) else {
            return;
        };
        // Probe each coordinate for small ranges; filter stored cells for big ones.
        if area(&range) <= grid.cells.len() as u64 {
            for at in cells_of(&range) {
                if let Some(cell) = grid.cells.get(&at) {
                    f(cell.value());
                }
            }
        } else {
            let mut hits: Vec<(&CellRef, &Cell)> = grid
                .cells
                .iter()
                .filter(|(at, _)| range.contains(**at))
                .collect();
            hits.sort_unstable_by_key(|(at, _)| **at);
            hits.into_iter().for_each(|(_, cell)| f(cell.value()));
        }
    }
}

fn area(range: &CellRange) -> u64 {
    u64::from(range.rows()) * u64::from(range.cols())
}

/// Every coordinate of `range`, row by row.
fn cells_of(range: &CellRange) -> impl Iterator<Item = CellRef> {
    let r = *range;
    (r.start.row..=r.end.row)
        .flat_map(move |row| (r.start.col..=r.end.col).map(move |col| CellRef::new(row, col)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn book(inputs: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (cell, input) in inputs {
            book.set_input(S, at(cell), input).unwrap();
        }
        book
    }

    fn show(book: &Book, cell: &str) -> String {
        book.display(S, at(cell)).unwrap_or_default()
    }

    #[test]
    fn set_and_clear() {
        let mut book = Book::new();
        let a1 = at("A1");
        book.set_input(S, a1, "3.5").unwrap();
        assert_eq!(book.get(S, a1), Some(&CellValue::Number(3.5)));
        assert_eq!(book.input(S, a1), Some("3.5"));
        book.set_input(S, a1, "").unwrap();
        assert!(book.is_empty());
    }

    #[test]
    fn keeps_raw_input() {
        let book = book(&[("A1", "3.50"), ("B1", "=A1*2")]);
        assert_eq!(book.input(S, at("A1")), Some("3.50"));
        assert_eq!(book.input(S, at("B1")), Some("=A1*2"));
        assert!(book.is_formula(S, at("B1")));
        assert_eq!(show(&book, "B1"), "7");
    }

    #[test]
    fn syntax_error_leaves_cell_untouched() {
        let mut book = book(&[("A1", "5")]);
        let err = book.set_input(S, at("A1"), "=1+").unwrap_err();
        assert_eq!(err.message, "Formula is incomplete");
        assert_eq!(show(&book, "A1"), "5");
    }

    #[test]
    fn apply_batches_and_returns_previous_inputs() {
        let mut book = book(&[("A1", "1"), ("B1", "=A1+A2")]);
        let edits = vec![
            (S, at("A1"), "5".to_owned()),
            (S, at("A2"), "=1+".to_owned()), // invalid formula: kept as text
            (S, at("A1"), "7".to_owned()),
        ];
        let previous = book.apply(&edits);
        assert_eq!(show(&book, "A2"), "=1+");
        assert_eq!(show(&book, "B1"), "#VALUE!");
        // Undoing restores the original values, even for repeated cells.
        book.apply(&previous);
        assert_eq!(book.input(S, at("A1")), Some("1"));
        assert_eq!(book.input(S, at("A2")), None);
        assert_eq!(show(&book, "B1"), "1");
        assert_eq!(
            book.inputs_in(S, CellRange::new(at("A1"), at("B9"))),
            [(at("A1"), "1"), (at("B1"), "=A1+A2")]
        );
    }

    #[test]
    fn used_range_spans_from_a1() {
        assert_eq!(Book::new().used_range(S), None);
        let book = book(&[("C2", "x"), ("B5", "y")]);
        assert_eq!(book.used_range(S).unwrap().to_string(), "A1:C5");
    }

    #[test]
    fn typed_and_applied_formats() {
        let mut book = book(&[
            ("A1", "2026-11-07"),
            ("A2", "=A1+7"),
            ("A3", "=A2-A1"),
            ("B1", "12.5%"),
            ("B2", "0.5"),
            ("C1", "$1,200"),
            ("C2", "=SUM(C1:C1)*2"),
            ("C3", "=SUM(C1:C1)"),
        ]);
        assert_eq!(show(&book, "A1"), "2026-11-07");
        assert_eq!(show(&book, "A2"), "2026-11-14");
        assert_eq!(show(&book, "A3"), "7");
        assert_eq!(show(&book, "B1"), "12.50%");
        assert_eq!(show(&book, "C2"), "2400", "only + - and aggregates inherit");
        assert_eq!(show(&book, "C3"), "$1,200");

        // Applied formats cover empty cells and beat typed ones, and later
        // layers win; General removes the typed format.
        let column_b = CellRange::new(at("B1"), at("B1048576"));
        book.set_format(S, column_b, NumberFormat::new("0.0"));
        assert_eq!(show(&book, "B2"), "0.5");
        assert_eq!(show(&book, "B1"), "0.1");
        book.set_format(S, CellRange::single(at("B1")), NumberFormat::general());
        assert_eq!(show(&book, "B1"), "0.125");
        book.set_input(S, at("B9"), "2").unwrap();
        assert_eq!(show(&book, "B9"), "2.0");
        // A layer covering an older one replaces it.
        book.set_format(S, column_b, NumberFormat::new("0%"));
        assert_eq!(book.format_layers(S).len(), 1);
    }

    #[test]
    fn stored_cell_formats_sit_between_applied_and_typed_ones() {
        let mut book = book(&[("A1", "1234.5"), ("A2", "50%")]);
        book.set_cell_format(S, at("A1"), Some(NumberFormat::new("\"$\"#,##0.00")));
        book.set_cell_format(S, at("A2"), Some(NumberFormat::new("0.0%")));
        assert_eq!(show(&book, "A1"), "$1,234.50");
        assert_eq!(show(&book, "A2"), "50.0%", "stored beats typed");
        book.set_format(S, CellRange::single(at("A1")), NumberFormat::general());
        assert_eq!(show(&book, "A1"), "1234.5", "applied beats stored");
    }

    #[test]
    fn recalculates_dependents_in_order() {
        // Diamond: D1 reads B1 and C1, which both read A1.
        let mut book = book(&[
            ("D1", "=B1+C1"),
            ("B1", "=A1*10"),
            ("C1", "=A1+1"),
            ("A1", "1"),
        ]);
        assert_eq!(show(&book, "D1"), "12");
        book.set_input(S, at("A1"), "2").unwrap();
        assert_eq!(show(&book, "D1"), "23");
        // Rewriting a formula relinks its dependencies.
        book.set_input(S, at("B1"), "=C1").unwrap();
        book.set_input(S, at("A1"), "0").unwrap();
        assert_eq!(show(&book, "D1"), "2");
    }

    #[test]
    fn ranges_track_changes_inside_them() {
        let mut book = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "=SUM(A1:A3)"),
            ("B2", "=SUM(A1:A100000)"),
        ]);
        let both = |b: &Book| (show(b, "B1"), show(b, "B2"));
        assert_eq!(both(&book), ("3".into(), "3".into()));
        book.set_input(S, at("A3"), "4").unwrap();
        book.set_input(S, at("A99999"), "10").unwrap();
        assert_eq!(both(&book), ("7".into(), "17".into()));
        book.clear_range(S, CellRange::new(at("A1"), at("A2")));
        assert_eq!(both(&book), ("4".into(), "14".into()));
        // Removing the wide formula stops tracking its range.
        book.set_input(S, at("B2"), "").unwrap();
        assert!(book.wide.is_empty());
    }

    #[test]
    fn cycles_become_errors_and_recover() {
        let mut book = book(&[("A1", "=B1+1"), ("B1", "=A1+1"), ("C1", "=A1")]);
        for cell in ["A1", "B1", "C1"] {
            assert_eq!(show(&book, cell), "#CIRC!", "{cell}");
        }
        // Breaking the cycle recalculates everything that was stuck on it.
        book.set_input(S, at("B1"), "5").unwrap();
        assert_eq!(show(&book, "A1"), "6");
        assert_eq!(show(&book, "C1"), "6");

        book.set_input(S, at("D1"), "=D1").unwrap();
        assert_eq!(show(&book, "D1"), "#CIRC!");
    }

    #[test]
    fn long_chains_do_not_overflow_the_stack() {
        let mut book = book(&[("A1", "1")]);
        for row in 2..=20_000 {
            let cell = CellRef::new(row - 1, 0);
            book.set_input(S, cell, &format!("=A{}+1", row - 1))
                .unwrap();
        }
        assert_eq!(show(&book, "A20000"), "20000");
        book.set_input(S, at("A1"), "101").unwrap();
        assert_eq!(show(&book, "A20000"), "20100");
    }

    #[test]
    fn clear_range_only_touches_range() {
        let mut book = book(&[("A1", "x"), ("B2", "x"), ("C3", "x")]);
        let range = CellRange::new(at("A1"), at("B2"));
        assert_eq!(book.values_in(S, range).count(), 2);
        book.clear_range(S, range);
        assert_eq!(book.len(S), 1);
        assert!(book.is_occupied(S, at("C3")));
    }

    #[test]
    fn for_each_in_is_row_major_for_any_range_size() {
        let book = book(&[("B2", "d"), ("A2", "c"), ("B1", "b"), ("A1", "a")]);
        for range in [
            CellRange::new(at("A1"), at("B2")),
            CellRange::new(at("A1"), at("Z1000")),
        ] {
            let mut seen = String::new();
            book.for_each_in(S, range, &mut |v| seen += &v.to_string());
            assert_eq!(seen, "abcd");
        }
    }

    #[test]
    fn data_edge_jumps() {
        // Column A: rows 1-3 filled, gap, row 7 filled.
        let book = book(&[("A1", "x"), ("A2", "x"), ("A3", "x"), ("A7", "x")]);
        let jump = |from: &str, dir| book.jump(S, at(from), dir);
        // Inside a run: go to its end.
        assert_eq!(jump("A1", Direction::Down), at("A3"));
        // At the end of a run: go to the next filled cell.
        assert_eq!(jump("A3", Direction::Down), at("A7"));
        // Nothing beyond: go to the sheet edge.
        assert_eq!(jump("A7", Direction::Down), CellRef::new(MAX_ROWS - 1, 0));
        assert_eq!(jump("A7", Direction::Up), at("A3"));
        assert_eq!(jump("A1", Direction::Up), at("A1"));
        // Empty cell on an empty row: go to the right edge.
        assert_eq!(jump("C5", Direction::Right), CellRef::new(4, MAX_COLS - 1));
        assert_eq!(jump("C2", Direction::Left), at("A2"));
    }

    #[test]
    fn formulas_read_and_recalculate_across_sheets() {
        let mut book = Book::new();
        let sales = book.add_sheet(Some("Q1 Sales"), None).unwrap();
        book.set_input(sales, at("A1"), "100").unwrap();
        book.set_input(sales, at("A2"), "50").unwrap();
        book.set_input(S, at("A1"), "='Q1 Sales'!A1*2").unwrap();
        book.set_input(S, at("A2"), "=SUM('q1 sales'!A1:A100)")
            .unwrap();
        assert_eq!(
            (show(&book, "A1"), show(&book, "A2")),
            ("200".into(), "150".into())
        );
        book.set_input(sales, at("A1"), "1").unwrap();
        assert_eq!(
            (show(&book, "A1"), show(&book, "A2")),
            ("2".into(), "51".into())
        );
        // Unqualified references stay on the formula's own sheet.
        book.set_input(sales, at("B1"), "=A1+A2").unwrap();
        assert_eq!(book.display(sales, at("B1")).as_deref(), Some("51"));
        assert_eq!(
            book.set_input(S, at("A3"), "=Nope!A1").unwrap_err().message,
            "There is no sheet named \"Nope\""
        );
    }

    #[test]
    fn renaming_and_removing_sheets() {
        let mut book = Book::new();
        let data = book.add_sheet(None, None).unwrap();
        assert_eq!(book.sheet_name(data), "Sheet2");
        book.set_input(data, at("A1"), "7").unwrap();
        book.set_input(S, at("A1"), "=Sheet2!A1+1").unwrap();

        book.rename_sheet(data, "Inputs 2026").unwrap();
        assert_eq!(book.input(S, at("A1")), Some("='Inputs 2026'!A1+1"));
        assert_eq!(show(&book, "A1"), "8");
        assert_eq!(book.sheet_by_name("inputs 2026"), Some(data));

        for (name, err) in [
            ("", SheetError::EmptyName),
            ("a/b", SheetError::InvalidCharacter('/')),
            ("'quoted", SheetError::InvalidCharacter('\'')),
            ("SHEET1", SheetError::DuplicateName("Sheet1".into())),
            (&"x".repeat(32), SheetError::NameTooLong),
        ] {
            assert_eq!(book.rename_sheet(data, name), Err(err), "{name:?}");
        }
        assert_eq!(
            book.rename_sheet(data, "INPUTS 2026"),
            Ok(()),
            "same sheet, new case"
        );

        let middle = book.add_sheet(None, Some(S)).unwrap();
        assert_eq!(book.sheet_ids(), [S, middle, data]);
        assert_eq!(book.sheet_name(middle), "Sheet3");

        book.remove_sheet(data).unwrap();
        assert_eq!(book.input(S, at("A1")), Some("=#REF!+1"));
        assert_eq!(show(&book, "A1"), "#REF!");
        book.remove_sheet(middle).unwrap();
        assert_eq!(book.remove_sheet(S), Err(SheetError::LastSheet));
    }
}
