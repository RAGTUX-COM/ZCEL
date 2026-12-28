//! Formulas kept from a file that zcel cannot evaluate (see
//! [`KeptFormula`]): their text follows the cells it names when sheets are
//! renamed or deleted, lines are inserted or deleted, cells are cut and
//! pasted or copied, as Excel rewrites the same formulas. zcel's parser
//! rejects them, so their references are found token by token in text
//! that is otherwise left as written (see `formula::rewrite_tokens`).
//!
//! A formula the parser accepts is kept too when working it out needs
//! something zcel declines to answer (see [`Book::keep_declined`]).

use super::{Addr, Book, Cell, Content, KeptFormula};
use crate::{
    CellError, CellInput, CellRange, CellRef, CellValue, LinesMap, MAX_COLS, MAX_ROWS, SheetId,
    formula,
};

impl KeptFormula {
    /// A copy `rows` and `cols` away, as a paste or the fill handle makes
    /// one: relative references shift as in any formula, and the block an
    /// array formula covers goes with it. zcel cannot work out the copy's
    /// value, so it shows the one saved only when the text is the same
    /// (every reference absolute), and `#N/A` otherwise; Excel computes
    /// it when it opens the file.
    pub fn copied(&self, rows: i64, cols: i64) -> Self {
        let formula = formula::shift_references(&self.formula, rows, cols);
        let value = if formula == self.formula {
            self.value.clone()
        } else {
            CellValue::Error(CellError::NA)
        };
        Self {
            formula,
            value,
            array: self.array.and_then(|r| offset_range(r, rows, cols)),
            dynamic: self.dynamic,
        }
    }

    /// The formula moved `rows` and `cols` away by a cut and paste, its
    /// text rewritten to `formula`. It computes what it did, so keeps its
    /// value.
    pub fn moved(&self, formula: String, rows: i64, cols: i64) -> Self {
        Self {
            formula,
            value: self.value.clone(),
            array: self.array.and_then(|r| offset_range(r, rows, cols)),
            dynamic: self.dynamic,
        }
    }
}

/// `range` moved by `(rows, cols)`, or `None` when it would leave the sheet.
fn offset_range(range: CellRange, rows: i64, cols: i64) -> Option<CellRange> {
    let at = |c: CellRef| {
        let row = u32::try_from(i64::from(c.row) + rows).ok()?;
        let col = u32::try_from(i64::from(c.col) + cols).ok()?;
        (row < MAX_ROWS && col < MAX_COLS).then(|| CellRef::new(row, col))
    };
    Some(CellRange::new(at(range.start)?, at(range.end)?))
}

/// What a file holds for a formula that zcel may decline to work out.
#[derive(Debug, Clone, PartialEq)]
pub struct FileResult {
    pub sheet: SheetId,
    pub at: CellRef,
    /// The formula as the file had it, with the value stored for it.
    pub kept: KeptFormula,
    /// What puts the values stored in the other cells of its array there.
    pub spilled: Vec<(CellRef, CellInput)>,
}

impl Book {
    /// After filling a book from a file, keeps those of `results` whose
    /// formulas zcel declined to answer, FORECAST.ETS where it cannot tell
    /// the season Excel finds for one, with the values the file stored, as
    /// it keeps formulas it cannot parse: `#N/A` over them would lose
    /// what Excel had worked out, for the reader and for the next save.
    /// Returns how many it kept.
    ///
    /// A formula that reads a name of another workbook whose place the
    /// file does not say shows the value stored for it until it is next
    /// worked out, which gives `#NAME?`, as in Excel. Updating the link
    /// gives it its name.
    pub fn keep_declined(&mut self, results: Vec<FileResult>) -> usize {
        let mut results = self.hold_unread(results);
        let mut count = 0;
        // Formulas reading one that is kept are worked out again from its
        // value, and may be declined only then.
        loop {
            let (declined, rest): (Vec<_>, Vec<_>) = results.into_iter().partition(|r| {
                let addr = Addr {
                    sheet: r.sheet,
                    at: r.at,
                };
                self.calc.is_declined(addr) && self.get(r.sheet, r.at) != Some(&r.kept.value)
            });
            if declined.is_empty() {
                return count;
            }
            count += declined.len();
            let mut edits = Vec::new();
            for r in declined {
                edits.push((r.sheet, r.at, CellInput::Kept(r.kept)));
                edits.extend(
                    r.spilled
                        .into_iter()
                        .map(|(at, input)| (r.sheet, at, input)),
                );
            }
            self.apply_inputs(&edits);
            results = rest;
        }
    }

    /// Puts back the values stored for those of `results` that read a name
    /// of another workbook the file says nothing of, and gives the others.
    fn hold_unread(&mut self, results: Vec<FileResult>) -> Vec<FileResult> {
        let through_names = self
            .names()
            .iter()
            .any(|n| self.reads_unread_name(n.formula()));
        let (unread, rest): (Vec<_>, Vec<_>) = results.into_iter().partition(|r| {
            let addr = Addr {
                sheet: r.sheet,
                at: r.at,
            };
            self.cell(addr).and_then(Cell::formula).is_some_and(|f| {
                through_names && f.shape().uses_names() || self.reads_unread_name(&r.kept.formula)
            })
        });
        if unread.is_empty() {
            return rest;
        }
        let mut cells = Vec::with_capacity(unread.len());
        for r in unread {
            let addr = Addr {
                sheet: r.sheet,
                at: r.at,
            };
            let spill = r.kept.array.filter(|a| a.rows() > 1 || a.cols() > 1);
            let spill = spill.map(|block| {
                let blank = CellValue::Text(String::new());
                let mut values = vec![blank; block.rows() as usize * block.cols() as usize];
                values[0] = r.kept.value.clone();
                for (at, input) in &r.spilled {
                    let value = match input {
                        CellInput::Number { value, .. } => Some(CellValue::Number(*value)),
                        CellInput::Typed(text) => CellValue::parse_input(text),
                        _ => None,
                    };
                    if let Some(value) = value.filter(|_| block.contains(*at)) {
                        let row = (at.row - block.start.row) as usize;
                        let col = (at.col - block.start.col) as usize;
                        values[row * block.cols() as usize + col] = value;
                    }
                }
                formula::Spilled {
                    rows: block.rows(),
                    cols: block.cols(),
                    values,
                }
            });
            self.calc.held.insert(addr, (r.kept.value, spill));
            cells.push(addr);
        }
        self.recalculate_now(&cells);
        self.calc.held.clear();
        rest
    }

    /// Every cell holding a kept formula, in sheet and cell order.
    pub(super) fn kept_cells(&self) -> Vec<Addr> {
        if !self.has_kept {
            return Vec::new();
        }
        self.sheets
            .iter()
            .flat_map(|s| {
                s.grid
                    .cells
                    .iter()
                    .filter(|(_, c)| matches!(c.content, Content::Kept(_)))
                    .map(move |(at, _)| Addr { sheet: s.id, at })
            })
            .collect()
    }

    /// Puts `kept` in place of the kept formula at `addr`, returning the
    /// cell as it was. Its value is the same, so nothing recalculates.
    pub(super) fn replace_kept(&mut self, addr: Addr, kept: KeptFormula) -> Option<Cell> {
        let cell = self.cell_mut(addr)?;
        if !matches!(cell.content, Content::Kept(_)) {
            return None;
        }
        let old = cell.clone();
        cell.text = format!("={}", kept.formula).into();
        cell.content = Content::Kept(Box::new(kept));
        Some(old)
    }

    /// Rewrites the kept formulas naming sheet `old`: to `new`, or to
    /// `#REF!` when the sheet was deleted. Returns those it changed, as
    /// they were.
    pub(super) fn rename_sheet_in_kept(
        &mut self,
        old: &str,
        new: Option<&str>,
    ) -> Vec<(Addr, KeptFormula)> {
        let mut before = Vec::new();
        for addr in self.kept_cells() {
            let Some(kept) = self.kept_at(addr) else {
                continue;
            };
            let text = formula::rename_sheet_references(&kept.formula, old, new);
            if text == kept.formula {
                continue;
            }
            let renamed = KeptFormula {
                formula: text,
                ..kept.clone()
            };
            before.push((addr, kept.clone()));
            self.replace_kept(addr, renamed);
        }
        before
    }

    /// The kept formulas that rows or columns inserted or deleted on
    /// `sheet` rewrite, where they are before the edit and as they become:
    /// references move with their cells, and the block an array formula
    /// on the sheet covers moves too.
    pub(super) fn kept_after_lines(
        &self,
        sheet: SheetId,
        edit: &impl LinesMap,
    ) -> Vec<(Addr, KeptFormula)> {
        let mut out = Vec::new();
        for addr in self.kept_cells() {
            let Some(kept) = self.kept_at(addr) else {
                continue;
            };
            let on_edited_sheet = |name: Option<&str>| match name {
                None => addr.sheet == sheet,
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            };
            let text = formula::follow_lines(&kept.formula, edit, &on_edited_sheet);
            let array = match kept.array {
                Some(block) if addr.sheet == sheet => edit.range(block),
                other => other,
            };
            if text != kept.formula || array != kept.array {
                out.push((
                    addr,
                    KeptFormula {
                        formula: text,
                        array,
                        ..kept.clone()
                    },
                ));
            }
        }
        out
    }

    /// The kept formulas that cells inserted or deleted on `sheet` in some
    /// lanes rewrite, where they are before the cells move, with their new
    /// text (without its `=`): `rewrite` rewrites formula text whose sheet
    /// prefixes name `sheet` as the function it is given says (see
    /// [`formula::shift_cells_references`]).
    pub(super) fn kept_after_shift_cells<F>(
        &self,
        sheet: SheetId,
        rewrite: F,
    ) -> Vec<(Addr, String)>
    where
        F: Fn(&str, &dyn Fn(Option<&str>) -> bool) -> String,
    {
        let mut out = Vec::new();
        for addr in self.kept_cells() {
            let Some(kept) = self.kept_at(addr) else {
                continue;
            };
            let on_sheet = |name: Option<&str>| match name {
                None => addr.sheet == sheet,
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            };
            let text = rewrite(&kept.formula, &on_sheet);
            if text != kept.formula {
                out.push((addr, text));
            }
        }
        out
    }

    pub(super) fn kept_at(&self, addr: Addr) -> Option<&KeptFormula> {
        self.cell(addr).and_then(Cell::kept)
    }

    /// What writing `input`, the formula of the cell at `at` with its
    /// references rewritten for cells that moved, puts there: a kept
    /// formula stays one, with its value, rather than becoming text the
    /// parser rejects, and one entered over a block with Ctrl+Shift+Enter
    /// stays so. Under manual calculation any other formula goes on
    /// showing its value too, and all else is `input` as typed. The format
    /// the formula gave its cell when entered stays.
    pub fn rewritten_input(&self, sheet: SheetId, at: CellRef, input: String) -> CellInput {
        let format = self.cell(super::Addr { sheet, at });
        let format = format.filter(|c| c.formula().is_some());
        let format = format.and_then(|c| c.implicit.clone());
        let format = format.filter(|_| input.starts_with('='));
        self.rewritten(sheet, at, input).formatted(format)
    }

    fn rewritten(&self, sheet: SheetId, at: CellRef, input: String) -> CellInput {
        let kept = self.kept_formula(sheet, at);
        let block = self.fixed_array(sheet, at).filter(|b| b.start == at);
        if let (None, Some(block), true) = (kept, block, input.starts_with('=')) {
            return CellInput::Array {
                formula: input,
                rows: block.rows(),
                cols: block.cols(),
            };
        }
        match (kept, input.strip_prefix('=')) {
            (Some(kept), Some(text)) => CellInput::Kept(KeptFormula {
                formula: text.to_owned(),
                ..kept.clone()
            }),
            _ => self.copied_input(input, self.get(sheet, at)),
        }
    }
}
