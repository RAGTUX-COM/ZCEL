//! Copy, cut and paste: what a copy remembers (inputs, values, styles,
//! number formats, merges, validation, notes, sparklines, hyperlinks and
//! column widths), pasting it
//! whole or in part (Paste Special), tiling it over a larger selection,
//! and moving the references of a cut along with its cells.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use zcel_core::formula::{move_references, shift_references};
use zcel_core::{
    Axis, CellInput, CellRange, CellRef, CellStyle, CellValue, Hyperlink, KeptFormula, LineEdit,
    MAX_COLS, MAX_ROWS, MergeError, Note, NumberFormat, SheetId, SparklineGroup, StylePatch,
    ValidationRule, delimited,
};

use super::drawings::DrawingStep;
use super::links::LinkStep;
use super::notes::NoteStep;
use super::styling::FormatLayers;
use super::validation::ValidationStep;
use super::{Change, GridState, MAX_TILED_EDITS, SizeStep};

/// Copied or cut cells, kept so pastes can carry formulas, styles and
/// the rest, not just text.
#[derive(Debug, Clone)]
pub struct Clip {
    /// Tells one copy from another, across windows.
    pub id: u64,
    /// The sheet copied from; `None` for text from other apps or another
    /// window, whose sheets are not this book's.
    pub(super) sheet: Option<SheetId>,
    pub(super) source: CellRange,
    /// Occupied cells and their raw inputs, at their source positions.
    pub(super) cells: Vec<(CellRef, String)>,
    /// The cells' computed values typed back as inputs, for Paste Values.
    pub(super) values: Vec<(CellRef, String)>,
    /// Cells with a style of their own, and that style.
    pub(super) styles: Vec<(CellRef, CellStyle)>,
    /// Cells with a number format of their own, and that format.
    pub(super) formats: Vec<(CellRef, NumberFormat)>,
    /// The source columns' widths, as set.
    pub(super) col_widths: Vec<(u32, Option<f32>)>,
    /// Merged ranges inside the source.
    pub(super) merges: Vec<CellRange>,
    /// Paste inputs as-is: true for cuts (which move) and external text.
    pub(super) verbatim: bool,
    pub(super) cut: bool,
    /// The text put on the system clipboard, to recognise our own copy.
    pub(super) text: String,
    /// The validation rules of the copied cells, which pasting brings.
    pub(super) validations: Vec<ValidationRule>,
    /// The runs of copied cells holding rich text, which pasting brings.
    pub(super) rich: Vec<(CellRef, zcel_core::RichText)>,
    /// The copied cells holding formulas kept from a file, which paste as
    /// kept formulas (see [`KeptFormula::copied`]).
    pub(super) kept: Vec<(CellRef, KeptFormula)>,
    /// The notes and threaded comments on the copied cells.
    pub(super) notes: Vec<(CellRef, Note)>,
    /// The sparklines in the copied cells, by group.
    pub(super) sparklines: Vec<SparklineGroup>,
    /// The name of the sheet copied from as it was then, which the
    /// sparklines' ranges name.
    pub(super) sheet_name: String,
    /// The hyperlinks on the copied cells, each cut to them.
    pub(super) links: Vec<(CellRange, Hyperlink)>,
}

static NEXT_CLIP_ID: AtomicU64 = AtomicU64::new(1);

impl Clip {
    /// Cells from tab-separated clipboard text written by another app.
    pub fn from_text(text: &str) -> Self {
        let rows = delimited::parse(text, '\t');
        let width = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let cells: Vec<(CellRef, String)> = rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .filter(|(_, v)| !v.is_empty())
                    .map(move |(c, v)| {
                        // Row/column counts come from clipboard text, far below u32::MAX.
                        (CellRef::new(r as u32, c as u32), v.clone())
                    })
            })
            .collect();
        let end = CellRef::new(rows.len().max(1) as u32 - 1, width as u32 - 1);
        Self {
            id: NEXT_CLIP_ID.fetch_add(1, Ordering::Relaxed),
            sheet: None,
            source: CellRange::new(CellRef::new(0, 0), end),
            values: cells.clone(),
            cells,
            styles: Vec::new(),
            formats: Vec::new(),
            col_widths: Vec::new(),
            merges: Vec::new(),
            verbatim: true,
            cut: false,
            text: text.to_owned(),
            validations: Vec::new(),
            rich: Vec::new(),
            kept: Vec::new(),
            notes: Vec::new(),
            sparklines: Vec::new(),
            sheet_name: String::new(),
            links: Vec::new(),
        }
    }

    /// The text this copy put on the system clipboard.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// This copy as another window sees it: its sheet and cut mean
    /// nothing there, so it pastes as a copy of cells from elsewhere.
    pub fn foreign(mut self) -> Self {
        self.sheet = None;
        self.cut = false;
        self.verbatim = false;
        self.merges.clear();
        // Their ranges name sheets of the other book.
        self.sparklines.clear();
        self
    }

    /// The copy with rows and columns swapped.
    fn transposed(&self) -> Self {
        let origin = self.source.start;
        let flip = |at: CellRef| {
            CellRef::new(
                origin.row + (at.col - origin.col),
                origin.col + (at.row - origin.row),
            )
        };
        let flip_all = |v: &[(CellRef, String)]| -> Vec<(CellRef, String)> {
            v.iter().map(|(at, s)| (flip(*at), s.clone())).collect()
        };
        Self {
            id: self.id,
            sheet: self.sheet,
            source: CellRange::new(origin, flip(self.source.end)),
            cells: flip_all(&self.cells),
            values: flip_all(&self.values),
            styles: self.styles.iter().map(|(at, s)| (flip(*at), *s)).collect(),
            formats: self
                .formats
                .iter()
                .map(|(at, f)| (flip(*at), f.clone()))
                .collect(),
            col_widths: Vec::new(),
            merges: self
                .merges
                .iter()
                .map(|m| CellRange::new(flip(m.start), flip(m.end)))
                .collect(),
            verbatim: self.verbatim,
            cut: false,
            text: self.text.clone(),
            // Rules do not turn with the cells.
            validations: Vec::new(),
            rich: self
                .rich
                .iter()
                .map(|(at, r)| (flip(*at), r.clone()))
                .collect(),
            kept: self
                .kept
                .iter()
                .map(|(at, k)| (flip(*at), k.clone()))
                .collect(),
            notes: self
                .notes
                .iter()
                .map(|(at, n)| (flip(*at), n.clone()))
                .collect(),
            // Excel will not paste sparklines turned.
            sparklines: Vec::new(),
            sheet_name: self.sheet_name.clone(),
            links: self
                .links
                .iter()
                .map(|(r, l)| (CellRange::new(flip(r.start), flip(r.end)), l.clone()))
                .collect(),
        }
    }
}

/// What Paste Special pastes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteWhat {
    #[default]
    All,
    Formulas,
    Values,
    Formats,
    FormulasAndFormats,
    ValuesAndFormats,
    Validation,
    ColumnWidths,
}

impl PasteWhat {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Formulas,
        Self::Values,
        Self::Formats,
        Self::FormulasAndFormats,
        Self::ValuesAndFormats,
        Self::Validation,
        Self::ColumnWidths,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Formulas => "Formulas",
            Self::Values => "Values",
            Self::Formats => "Formats",
            Self::FormulasAndFormats => "Formulas and number formats",
            Self::ValuesAndFormats => "Values and number formats",
            Self::Validation => "Validation",
            Self::ColumnWidths => "Column widths",
        }
    }

    fn inputs(self) -> bool {
        matches!(
            self,
            Self::All
                | Self::Formulas
                | Self::Values
                | Self::FormulasAndFormats
                | Self::ValuesAndFormats
        )
    }

    fn values(self) -> bool {
        matches!(self, Self::Values | Self::ValuesAndFormats)
    }

    fn styles(self) -> bool {
        matches!(self, Self::All | Self::Formats)
    }

    fn number_formats(self) -> bool {
        matches!(
            self,
            Self::All | Self::Formats | Self::FormulasAndFormats | Self::ValuesAndFormats
        )
    }

    fn validation(self) -> bool {
        matches!(self, Self::All | Self::Validation)
    }

    fn merges(self) -> bool {
        matches!(self, Self::All)
    }

    /// Notes, sparklines and hyperlinks come only with everything, as in
    /// Excel.
    fn objects(self) -> bool {
        matches!(self, Self::All)
    }
}

/// Arithmetic Paste Special does between the pasted values and what the
/// cells hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Operation {
    #[default]
    None,
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Operation {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Divide,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Multiply => "Multiply",
            Self::Divide => "Divide",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
        }
    }

    fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Self::None => b,
            Self::Add => a + b,
            Self::Subtract => a - b,
            Self::Multiply => a * b,
            Self::Divide => a / b,
        }
    }
}

/// The choices of the Paste Special dialog. The default pastes
/// everything, as Paste does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteSpecial {
    pub what: PasteWhat,
    pub operation: Operation,
    pub skip_blanks: bool,
    pub transpose: bool,
}

impl PasteSpecial {
    pub fn values() -> Self {
        Self {
            what: PasteWhat::Values,
            ..Self::default()
        }
    }

    pub fn formats() -> Self {
        Self {
            what: PasteWhat::Formats,
            ..Self::default()
        }
    }

    pub fn transposed() -> Self {
        Self {
            transpose: true,
            ..Self::default()
        }
    }
}

/// A computed value typed back as an input that gives it again.
fn value_as_input(value: &CellValue) -> String {
    match value {
        CellValue::Number(n) => zcel_core::fill::number_input(*n),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.to_string(),
        CellValue::Text(t) => {
            // Text that would read as something else keeps its quote.
            match CellValue::parse_input(t) {
                Some(CellValue::Text(_)) if !t.starts_with('\'') => t.clone(),
                _ => format!("'{t}"),
            }
        }
    }
}

/// Runs of cells along a row that share a value, as ranges: pasted
/// styles are laid down a run at a time rather than a cell at a time.
fn runs<T: PartialEq + Clone>(cells: &[(CellRef, T)]) -> Vec<(CellRange, T)> {
    let mut out: Vec<(CellRange, T)> = Vec::new();
    let mut sorted: Vec<&(CellRef, T)> = cells.iter().collect();
    sorted.sort_by_key(|(at, _)| (at.row, at.col));
    for (at, value) in sorted {
        if let Some((range, last)) = out.last_mut()
            && range.end.row == at.row
            && range.end.col + 1 == at.col
            && last == value
        {
            range.end = *at;
            continue;
        }
        out.push((CellRange::single(*at), value.clone()));
    }
    out
}

impl GridState {
    /// The copied cells on this sheet, outlined with a marquee.
    pub fn clip_range(&self) -> Option<CellRange> {
        self.clip
            .as_ref()
            .filter(|c| c.sheet == Some(self.sheet))
            .map(|c| c.source)
    }

    /// The last copy or cut made in this window.
    pub fn clip(&self) -> Option<&Clip> {
        self.clip.as_ref()
    }

    /// Copies (or cuts) the selection. Returns the tab-separated displayed
    /// values for the system clipboard. While editing it is the selected
    /// text that is copied (and cut out), or nothing without a selection.
    pub fn copy(&mut self, cut: bool) -> Option<String> {
        if let Some(e) = &mut self.editor {
            let text = e.buffer.selected_text().to_owned();
            if text.is_empty() {
                return None;
            }
            if cut {
                e.buffer.insert("");
                e.point = None;
            }
            return Some(text);
        }
        Some(self.copy_range(self.selection(), cut))
    }

    /// Copies (or cuts) `source`, returning the clipboard text.
    fn copy_range(&mut self, source: CellRange, cut: bool) -> String {
        let (book, sheet) = (&self.book, self.sheet);
        let cells: Vec<(CellRef, String)> = book
            .inputs_in(sheet, source)
            .into_iter()
            .map(|(at, input)| (at, input.into_owned()))
            .collect();
        // Text covers the selection up to its last occupied row and column,
        // so copying whole columns does not produce a million empty lines.
        let last_row = cells
            .iter()
            .map(|(at, _)| at.row)
            .max()
            .unwrap_or(source.start.row);
        let last_col = cells
            .iter()
            .map(|(at, _)| at.col)
            .max()
            .unwrap_or(source.start.col);
        let text = delimited::write(
            (source.start.row..=last_row).map(|row| {
                (source.start.col..=last_col).map(move |col| {
                    book.display(sheet, CellRef::new(row, col))
                        .unwrap_or_default()
                })
            }),
            '\t',
            "\n",
        );
        let values = cells
            .iter()
            .map(|(at, input)| {
                let value = book
                    .get(sheet, *at)
                    .map_or_else(|| input.clone(), value_as_input);
                (*at, value)
            })
            .collect();
        // Styles and formats within the same bounds as the text, so a
        // whole styled column copies in reasonable time.
        let styled = CellRange::new(source.start, CellRef::new(last_row, last_col));
        let (mut styles, mut formats) = (Vec::new(), Vec::new());
        if u64::from(styled.rows()) * u64::from(styled.cols()) <= MAX_TILED_EDITS {
            for row in styled.start.row..=styled.end.row {
                for col in styled.start.col..=styled.end.col {
                    let at = CellRef::new(row, col);
                    let style = book.style_at(sheet, at);
                    if !style.is_default() {
                        styles.push((at, style));
                    }
                    if let Some(format) = book.format_at(sheet, at) {
                        formats.push((at, format.clone()));
                    }
                }
            }
        }
        let col_widths = (source.start.col..=last_col)
            .map(|col| (col, book.col_width(sheet, col)))
            .collect();
        let merges = self.merges_inside(source);
        let rich = cells
            .iter()
            .filter_map(|(at, _)| Some((*at, book.rich_text(sheet, *at)?.clone())))
            .collect();
        let kept = cells
            .iter()
            .filter_map(|(at, _)| Some((*at, book.kept_formula(sheet, *at)?.clone())))
            .collect();
        self.clip = Some(Clip {
            id: NEXT_CLIP_ID.fetch_add(1, Ordering::Relaxed),
            sheet: Some(sheet),
            source,
            cells,
            values,
            styles,
            formats,
            col_widths,
            merges,
            verbatim: cut,
            cut,
            text: text.clone(),
            validations: book.validations_in(sheet, source),
            rich,
            kept,
            notes: book.notes_in(sheet, source),
            sparklines: book.sparkline_groups_in(sheet, source),
            sheet_name: book.sheet_name(sheet).to_owned(),
            links: book.links_in(sheet, source),
        });
        text
    }

    /// Drops the selection `to` (its top-left corner), moving it, or with
    /// `copy` copying it, with everything a paste carries. The clipboard
    /// is left as it was.
    pub fn move_selection(&mut self, to: CellRef, copy: bool) -> Result<(), MergeError> {
        if self.editor.is_some() || to == self.selection().start {
            return Ok(());
        }
        let saved = self.clip.take();
        self.copy_range(self.selection(), !copy);
        let clip = self.clip.take();
        self.select(to, false);
        let result = self.try_paste_from(clip, None, &PasteSpecial::default());
        self.clip = saved;
        result
    }

    /// Insert Cells or Delete Cells: shifts the cells below (or right of)
    /// the selection down (right) by the selection's height (width) to
    /// make room, or up (left) over it to close the gap. Whole rows or
    /// columns selected insert or delete lines instead. One undoable step;
    /// formulas pointing at the shifted cells follow them.
    pub fn shift_cells(&mut self, insert: bool, axis: Axis) -> Result<(), MergeError> {
        if !self.commit() {
            return Ok(());
        }
        let (whole_cols, whole_rows) = self.whole_lines();
        if whole_rows || whole_cols {
            let axis = if whole_cols { Axis::Cols } else { Axis::Rows };
            let result = if insert {
                self.insert_lines(axis)
            } else {
                self.delete_lines(axis)
            };
            return result.map_err(|_| MergeError::PartOfMerge);
        }
        let s = self.selection();
        let undo_len = self.undo.len();
        // Links move as Excel moves them with the cells, not as the cut
        // and paste below would move them.
        let (links, refusals) = (LinkStep::capture(self), self.refusal_count());
        let (edit, lanes) = match (axis, insert) {
            (Axis::Rows, true) => (
                LineEdit::insert(axis, s.start.row, s.rows()),
                (s.start.col, s.end.col),
            ),
            (Axis::Rows, false) => (
                LineEdit::delete(axis, s.start.row, s.rows()),
                (s.start.col, s.end.col),
            ),
            (Axis::Cols, true) => (
                LineEdit::insert(axis, s.start.col, s.cols()),
                (s.start.row, s.end.row),
            ),
            (Axis::Cols, false) => (
                LineEdit::delete(axis, s.start.col, s.cols()),
                (s.start.row, s.end.row),
            ),
        };
        let Some(used) = self.book.used_range(self.sheet) else {
            if !insert {
                self.delete();
            }
            if self.refusal_count() == refusals {
                self.shift_links_in_lanes(links, undo_len, &edit, lanes);
            }
            return Ok(());
        };
        let saved = self.clip.take();
        let drawings = DrawingStep::capture(self);
        // The block that moves: everything in the selection's lanes from
        // the selection (insert) or just past it (delete) to the data's end.
        let (block, to) = match (axis, insert) {
            (Axis::Rows, true) => (
                CellRange::new(
                    s.start,
                    CellRef::new(used.end.row.max(s.end.row), s.end.col),
                ),
                s.start.offset(i64::from(s.rows()), 0),
            ),
            (Axis::Rows, false) => (
                CellRange::new(
                    CellRef::new(s.end.row + 1, s.start.col),
                    CellRef::new(used.end.row.max(s.end.row + 1), s.end.col),
                ),
                s.start,
            ),
            (Axis::Cols, true) => (
                CellRange::new(
                    s.start,
                    CellRef::new(s.end.row, used.end.col.max(s.end.col)),
                ),
                s.start.offset(0, i64::from(s.cols())),
            ),
            (Axis::Cols, false) => (
                CellRange::new(
                    CellRef::new(s.start.row, s.end.col + 1),
                    CellRef::new(s.end.row, used.end.col.max(s.end.col + 1)),
                ),
                s.start,
            ),
        };
        if !insert {
            self.delete();
            // The deleted cells' notes and sparklines go with them.
            let (notes, sparklines) = (NoteStep::capture(self), self.book.sparkline_snapshot());
            let len = self.undo.len();
            self.book.take_notes(self.sheet, s);
            self.book.clear_sparklines(self.sheet, s);
            self.record_notes(notes, len);
            self.record_sparklines_since(sparklines, len);
        }
        let has_data = match axis {
            Axis::Rows => block.start.row <= used.end.row,
            Axis::Cols => block.start.col <= used.end.col,
        };
        let result = if has_data {
            self.copy_range(block, true);
            let clip = self.clip.take();
            self.select(to, false);
            self.paste_from(clip, None, &PasteSpecial::default())
                .map(|_| ())
        } else {
            Ok(())
        };
        self.clip = saved;
        // Charts follow the cells as Insert and Delete Cells move them, not
        // as the cut and paste did, which leaves ranges partly cut alone.
        let (edit, lanes) = match axis {
            Axis::Rows => ((s.start.row, s.rows()), (s.start.col, s.end.col)),
            Axis::Cols => ((s.start.col, s.cols()), (s.start.row, s.end.row)),
        };
        let edit = if insert {
            LineEdit::insert(axis, edit.0, edit.1)
        } else {
            LineEdit::delete(axis, edit.0, edit.1)
        };
        self.shift_cells_in_charts(drawings, &edit, lanes, undo_len);
        self.select(s.start, false);
        self.select(s.end, true);
        self.merge_changes_since(undo_len);
        if result.is_ok() && self.refusal_count() == refusals {
            self.shift_links_in_lanes(links, undo_len, &edit, lanes);
        }
        result
    }

    /// Cuts `block` and pastes it at `to`, with everything a cut carries,
    /// leaving tables to the caller and the clipboard as it was.
    pub(super) fn move_block(&mut self, block: CellRange, to: CellRef) -> Result<(), MergeError> {
        let saved = self.clip.take();
        self.copy_range(block, true);
        let clip = self.clip.take();
        self.select(to, false);
        let result = self.paste_from(clip, None, &PasteSpecial::default());
        self.clip = saved;
        result.map(|_| ())
    }

    /// How many undo steps there are, for [`GridState::merge_changes_since`].
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Folds the undo steps pushed since the stack was `undo_len` long
    /// into one, so a command made of several edits undoes at once.
    pub fn merge_changes_since(&mut self, undo_len: usize) {
        if self.undo.len() <= undo_len + 1 {
            return;
        }
        let steps = self.undo.split_off(undo_len);
        let mut combined: Option<Change> = None;
        for step in steps {
            combined = Some(match combined {
                None => step,
                Some(mut first) => {
                    // Undo runs the later step's inverse first; the
                    // snapshots of the first step are the ones to restore.
                    let mut edits = step.edits;
                    edits.extend(first.edits);
                    first.edits = edits;
                    first.names.extend(step.names);
                    first.data = first.data.or(step.data);
                    first.formats = first.formats.or(step.formats);
                    first.validation = first.validation.or(step.validation);
                    first.links = first.links.or(step.links);
                    first.notes = first.notes.or(step.notes);
                    first.sparklines = first.sparklines.or(step.sparklines);
                    first.drawings = first.drawings.or(step.drawings);
                    first.size = first.size.or(step.size);
                    first
                }
            });
        }
        if let Some(change) = combined {
            self.undo.push(change);
        }
    }

    /// [`GridState::try_paste`], ignoring a refusal.
    #[cfg(test)]
    pub fn paste(&mut self, clipboard: Option<&str>) {
        let _ = self.try_paste(clipboard);
    }

    /// Pastes at the selection: this window's own copy when `clipboard`
    /// still holds its text, else `clipboard` as typed input.
    #[cfg(test)]
    pub fn try_paste(&mut self, clipboard: Option<&str>) -> Result<(), MergeError> {
        let own = match (&self.clip, clipboard) {
            (Some(clip), Some(text)) if clip.text == text => Some(clip.clone()),
            (Some(clip), None) => Some(clip.clone()),
            _ => None,
        };
        self.try_paste_from(own, clipboard, &PasteSpecial::default())
    }

    /// Pastes `clip` (a copy made in this or another window), or else
    /// `text` from another app, as `special` says. Our own copies keep
    /// formulas, shifting their relative references, and bring styles,
    /// number formats, merges and validation; a selection that is a whole
    /// multiple of the copied block is filled by tiling it. While editing,
    /// `text` is inserted at the caret, line breaks and all but a trailing
    /// one.
    ///
    /// Merged cells in what was copied are merged where it is pasted, in
    /// place of those there; a paste that would break a merged cell is
    /// refused. Cutting moves: the cut cells are emptied and formulas
    /// anywhere in the book that pointed at them follow.
    ///
    /// A paste under or beside a table that brings something to the cells
    /// next to it grows the table over them, as typing there does.
    pub fn try_paste_from(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<(), MergeError> {
        if let Some(dest) = self.paste_from(clip, text, special)? {
            self.after_table_paste(dest);
        }
        Ok(())
    }

    /// [`GridState::try_paste_from`], leaving tables as they are. Returns
    /// where the cells' inputs landed, when they did.
    fn paste_from(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<Option<CellRange>, MergeError> {
        if let Some(editor) = &mut self.editor {
            if let Some(text) = text {
                let text = text.strip_suffix('\n').unwrap_or(text);
                let text = text.strip_suffix('\r').unwrap_or(text);
                editor.buffer.insert(&text.replace("\r\n", "\n"));
                editor.point = None;
            }
            return Ok(None);
        }
        let clip = match (clip, text) {
            (Some(clip), _) => clip,
            (None, Some(text)) => Clip::from_text(text),
            (None, None) => return Ok(None),
        };
        let clip = if special.transpose {
            clip.transposed()
        } else {
            clip
        };
        if special.what == PasteWhat::ColumnWidths {
            self.paste_col_widths(&clip);
            return Ok(None);
        }

        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        // A merged cell is one cell to paste into, not a block to tile.
        let target = match self.selection() {
            s if self.selection_is_cell() => CellRange::single(s.start),
            s => s,
        };
        let tiles = (
            u64::from(target.rows() / rows),
            u64::from(target.cols() / cols),
        );
        let fits = target.rows().is_multiple_of(rows) && target.cols().is_multiple_of(cols);
        let small = tiles.0 * tiles.1 * (clip.cells.len() as u64).max(1) <= MAX_TILED_EDITS;
        let (tile_rows, tile_cols) = if fits && small && !clip.cut {
            (tiles.0 as u32, tiles.1 as u32)
        } else {
            (1, 1)
        };

        let start = target.start;
        let dest = CellRange::new(
            start,
            start.offset(
                i64::from(rows * tile_rows) - 1,
                i64::from(cols * tile_cols) - 1,
            ),
        );
        let merges = if special.what.merges() {
            self.pasted_merges(&clip, dest, (tile_rows, tile_cols))?
        } else {
            None
        };
        let sheet = self.sheet;
        let mut origins = Vec::new();
        for tile_row in 0..tile_rows {
            for tile_col in 0..tile_cols {
                origins.push(start.offset(i64::from(tile_row * rows), i64::from(tile_col * cols)));
            }
        }

        // Order matters: later edits to the same cell win.
        let mut edits: Vec<(SheetId, CellRef, CellInput)> = Vec::new();
        let moving = clip.cut && clip.sheet.is_some();
        if moving && special.what.inputs() {
            edits.extend(self.moved_reference_edits(&clip, dest));
            edits.extend(clip.cells.iter().map(|(at, _)| {
                let sheet = clip.sheet.expect("moving");
                (sheet, *at, CellInput::Typed(String::new()))
            }));
        }
        if special.what.inputs() {
            edits.extend(self.pasted_inputs(&clip, &origins, dest, special));
        }
        // Rich text keeps its runs, unless only values are pasted or the
        // paste computes with them.
        let rich: Vec<(SheetId, CellRef, zcel_core::CellInput)> = if special.what.inputs()
            && !special.what.values()
            && special.operation == Operation::None
        {
            origins
                .iter()
                .flat_map(|origin| {
                    clip.rich.iter().filter_map(move |(from, text)| {
                        let row = origin.row + (from.row - clip.source.start.row);
                        let col = origin.col + (from.col - clip.source.start.col);
                        (row < MAX_ROWS && col < MAX_COLS).then(|| {
                            let to = CellRef::new(row, col);
                            (sheet, to, zcel_core::CellInput::Rich(text.clone()))
                        })
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        let (before, undo_len) = (ValidationStep::capture(self), self.undo.len());
        let wants_layers = merges.is_some()
            || (special.what.styles() || special.what.number_formats())
                && (!clip.styles.is_empty()
                    || !clip.formats.is_empty()
                    || special.what == PasteWhat::Formats
                    || special.what == PasteWhat::All);
        let layers = wants_layers.then(|| FormatLayers::capture(&self.book, sheet));
        if let Some(merges) = merges {
            self.book.set_merges(sheet, merges);
        }
        if special.what.styles() || special.what.number_formats() {
            self.paste_formats(&clip, &origins, dest, special);
        }
        let refusals = self.refusal_count();
        self.apply_inputs_with(edits, layers);
        let landed = special.what.inputs() && self.refusal_count() == refusals;
        if !rich.is_empty() && self.refusal_count() == refusals {
            let mut inverse = self.book.apply_inputs(&rich);
            if let Some(change) = self.undo.last_mut() {
                inverse.append(&mut change.edits);
                change.edits = inverse;
            }
        }
        if special.what.objects() && self.refusal_count() == refusals {
            self.paste_objects(&clip, dest, &origins, special, undo_len);
        }
        if special.what.validation() {
            self.paste_validations(&clip, dest, &origins, before, undo_len);
        }
        self.anchor = dest.start;
        self.active = dest.start;
        self.extent = dest.end;
        self.tab_origin = None;
        if clip.cut {
            self.clip = None;
        }
        self.scroll_into_view(dest.start);
        Ok(landed.then_some(dest))
    }

    /// The notes and sparklines a paste brings, as part of its step (the
    /// one pushed since the stack was `undo_len` long). As in Excel, the
    /// notes in the pasted area go, unless blanks are skipped and nothing
    /// lands on them, and so do its sparklines; a cut moves the notes and
    /// sparklines of its cells, and sparklines and charts anywhere reading
    /// them follow.
    /// Hyperlinks come as Excel brings them (see
    /// [`zcel_core::Book::paste_links`] and [`zcel_core::Book::move_links`]),
    /// but not onto a protected sheet that does not allow inserting them.
    /// Text from elsewhere brings none and leaves the cells' own.
    fn paste_objects(
        &mut self,
        clip: &Clip,
        dest: CellRange,
        origins: &[CellRef],
        special: &PasteSpecial,
        undo_len: usize,
    ) {
        if clip.sheet.is_none()
            && clip.notes.is_empty()
            && clip.sparklines.is_empty()
            && clip.links.is_empty()
        {
            return;
        }
        let sheet = self.sheet;
        let notes = NoteStep::capture(self);
        let sparklines = self.book.sparkline_snapshot();
        let links = LinkStep::capture(self);
        let may_link = self.may_insert_links();
        let drawings = DrawingStep::capture(self);
        match clip.sheet {
            Some(from) if clip.cut => {
                let moved = self.book.take_notes(from, clip.source);
                let delta = (
                    i64::from(dest.start.row) - i64::from(clip.source.start.row),
                    i64::from(dest.start.col) - i64::from(clip.source.start.col),
                );
                self.book
                    .paste_notes(sheet, dest, &moved, &[delta], false, false);
                self.book
                    .move_sparklines(from, clip.source, sheet, dest.start);
                if may_link {
                    self.book.move_links(from, clip.source, sheet, dest.start);
                }
                self.book
                    .move_chart_ranges(from, clip.source, sheet, dest.start);
            }
            from => {
                let offsets: Vec<(i64, i64)> = origins
                    .iter()
                    .map(|o| {
                        (
                            i64::from(o.row) - i64::from(clip.source.start.row),
                            i64::from(o.col) - i64::from(clip.source.start.col),
                        )
                    })
                    .collect();
                self.book.paste_notes(
                    sheet,
                    dest,
                    &clip.notes,
                    &offsets,
                    special.skip_blanks,
                    true,
                );
                let pasted = if may_link { &clip.links[..] } else { &[] };
                self.book
                    .paste_links(sheet, dest, pasted, &offsets, special.skip_blanks, None);
                if from.is_some() {
                    self.book.paste_sparklines(
                        sheet,
                        dest,
                        Some(&clip.sheet_name),
                        &clip.sparklines,
                        &offsets,
                    );
                }
            }
        }
        self.record_notes(notes, undo_len);
        self.record_sparklines_since(sparklines, undo_len);
        self.record_links(links, undo_len);
        self.record_drawings_since(drawings, undo_len);
    }

    /// The inputs a paste writes: each tile's cells placed from its
    /// origin, formulas shifted, values instead of formulas or combined
    /// with what is there as `special` says, and the rest of the pasted
    /// area cleared unless blanks are skipped.
    fn pasted_inputs(
        &self,
        clip: &Clip,
        origins: &[CellRef],
        dest: CellRange,
        special: &PasteSpecial,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let sheet = self.sheet;
        let kept: HashMap<CellRef, &KeptFormula> = match special.what.values() {
            true => HashMap::new(),
            false => clip.kept.iter().map(|(at, k)| (*at, k)).collect(),
        };
        let source_cells: Vec<&(CellRef, String)> = if special.what.values() {
            clip.values.iter().collect()
        } else {
            clip.cells.iter().collect()
        };
        let by_cell: HashMap<CellRef, &str> = source_cells
            .iter()
            .map(|(at, s)| (*at, s.as_str()))
            .collect();
        let mut edits = Vec::new();
        for origin in origins {
            for from_row in clip.source.start.row..=clip.source.end.row {
                for from_col in clip.source.start.col..=clip.source.end.col {
                    let from = CellRef::new(from_row, from_col);
                    let row = i64::from(origin.row) + i64::from(from.row - clip.source.start.row);
                    let col = i64::from(origin.col) + i64::from(from.col - clip.source.start.col);
                    let (Ok(row), Ok(col)) = (u32::try_from(row), u32::try_from(col)) else {
                        continue;
                    };
                    if row >= MAX_ROWS || col >= MAX_COLS {
                        continue;
                    }
                    let to = CellRef::new(row, col);
                    let Some(input) = by_cell.get(&from) else {
                        if !special.skip_blanks && self.book.is_occupied(sheet, to) {
                            edits.push((sheet, to, CellInput::Typed(String::new())));
                        }
                        continue;
                    };
                    let (dr, dc) = (
                        i64::from(to.row) - i64::from(from.row),
                        i64::from(to.col) - i64::from(from.col),
                    );
                    // A kept formula pastes as one, as Excel pastes the
                    // formula, unless the paste computes with it.
                    if let Some(k) = kept.get(&from)
                        && special.operation == Operation::None
                    {
                        let k = if !clip.verbatim {
                            k.copied(dr, dc)
                        } else if clip.cut && clip.sheet.is_some() {
                            let moved = self.moved_formula(clip, input, dest);
                            let text = moved.strip_prefix('=').unwrap_or(&moved).to_owned();
                            k.moved(text, dr, dc)
                        } else {
                            (*k).clone()
                        };
                        edits.push((sheet, to, CellInput::Kept(k)));
                        continue;
                    }
                    let input = match input.strip_prefix('=') {
                        Some(src) if !clip.verbatim && !special.what.values() => {
                            format!("={}", shift_references(src, dr, dc))
                        }
                        Some(_) if clip.cut && clip.sheet.is_some() => {
                            self.moved_formula(clip, input, dest)
                        }
                        _ => (*input).to_owned(),
                    };
                    let input = match special.operation {
                        Operation::None => input,
                        op => self.combined(to, &input, op),
                    };
                    edits.push((sheet, to, CellInput::Typed(input)));
                }
            }
        }
        edits
    }

    /// A pasted value combined with what the cell holds by `op`: numbers
    /// compute, a formula there grows by the operation, anything else is
    /// left as it was.
    fn combined(&self, at: CellRef, pasted: &str, op: Operation) -> String {
        let Some(CellValue::Number(b)) = CellValue::parse_input(pasted) else {
            return self.input(at).unwrap_or_default().into_owned();
        };
        let here = self.input(at).unwrap_or_default();
        if let Some(body) = here.strip_prefix('=') {
            return format!(
                "=({body}){}{}",
                op.symbol(),
                zcel_core::fill::number_input(b)
            );
        }
        match CellValue::parse_input(&here) {
            None => zcel_core::fill::number_input(op.apply(0., b)),
            Some(CellValue::Number(a)) => zcel_core::fill::number_input(op.apply(a, b)),
            Some(_) => here.into_owned(),
        }
    }

    /// Styles and number formats of the copy laid over the pasted area:
    /// the area's own formatting goes first (when styles are pasted), then
    /// each tile's, a run of alike cells at a time.
    fn paste_formats(
        &mut self,
        clip: &Clip,
        origins: &[CellRef],
        dest: CellRange,
        special: &PasteSpecial,
    ) {
        let sheet = self.sheet;
        if special.what.styles() {
            self.book.set_style(sheet, dest, StylePatch::clear());
        }
        if special.what.number_formats() {
            self.book.set_format(sheet, dest, NumberFormat::general());
        }
        for origin in origins {
            let (dr, dc) = (
                i64::from(origin.row) - i64::from(clip.source.start.row),
                i64::from(origin.col) - i64::from(clip.source.start.col),
            );
            let moved = |range: CellRange| {
                let start = range.start.offset(dr, dc);
                let end = range.end.offset(dr, dc);
                (start.offset(-dr, -dc) == range.start && end.offset(-dr, -dc) == range.end)
                    .then(|| CellRange::new(start, end))
            };
            if special.what.styles() {
                for (range, style) in runs(&clip.styles) {
                    if let Some(range) = moved(range) {
                        self.book
                            .set_style(sheet, range, StylePatch::from_style(style));
                    }
                }
            }
            if special.what.number_formats() {
                for (range, format) in runs(&clip.formats) {
                    if let Some(range) = moved(range) {
                        self.book.set_format(sheet, range, format);
                    }
                }
            }
        }
    }

    /// Paste Special > Column widths: the copied columns' widths on the
    /// selection's columns, repeating along it, as one undoable step.
    fn paste_col_widths(&mut self, clip: &Clip) {
        if clip.col_widths.is_empty() {
            return;
        }
        let selection = self.selection();
        let n = clip.col_widths.len() as u32;
        let span = if self.selection_is_cell() {
            n
        } else {
            selection.cols()
        };
        let mut before = Vec::new();
        for i in 0..span {
            let col = selection.start.col + i;
            if col >= MAX_COLS {
                break;
            }
            let (_, width) = clip.col_widths[(i % n) as usize];
            before.push((col, self.book.col_width(self.sheet, col)));
            self.book.set_col_width(self.sheet, col, width);
        }
        self.record_size(SizeStep::Cols(before));
    }

    /// The formulas elsewhere in the book that pointed at cells being cut,
    /// rewritten to point at where the cells land.
    fn moved_reference_edits(
        &self,
        clip: &Clip,
        dest: CellRange,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let Some(source_sheet) = clip.sheet else {
            return Vec::new();
        };
        let delta = (
            i64::from(dest.start.row) - i64::from(clip.source.start.row),
            i64::from(dest.start.col) - i64::from(clip.source.start.col),
        );
        let dest_sheet = self.sheet;
        let mut edits = Vec::new();
        for sheet in self.book.sheet_ids() {
            let Some(used) = self.book.used_range(sheet) else {
                continue;
            };
            let on_source = |prefix: Option<&str>| match prefix {
                None => sheet == source_sheet,
                Some(name) => self.book.sheet_by_name(name) == Some(source_sheet),
            };
            let dest_prefix = (dest_sheet != sheet).then(|| self.book.sheet_name(dest_sheet));
            for (at, input) in self.book.inputs_in(sheet, used) {
                // The cut cells move on their own; the landing area is
                // overwritten anyway.
                if (sheet == source_sheet && clip.source.contains(at))
                    || (sheet == dest_sheet && dest.contains(at))
                {
                    continue;
                }
                let Some(body) = input.strip_prefix('=') else {
                    continue;
                };
                let moved =
                    move_references(body, &on_source, clip.source, delta, dest_prefix, None);
                if moved != body {
                    let input = self.book.rewritten_input(sheet, at, format!("={moved}"));
                    edits.push((sheet, at, input));
                }
            }
        }
        edits
    }

    /// A cut formula as it lands: references to other cut cells follow
    /// them, and on another sheet its references to cells that stayed
    /// keep naming the old sheet.
    fn moved_formula(&self, clip: &Clip, input: &str, dest: CellRange) -> String {
        let Some(source_sheet) = clip.sheet else {
            return input.to_owned();
        };
        let Some(body) = input.strip_prefix('=') else {
            return input.to_owned();
        };
        let delta = (
            i64::from(dest.start.row) - i64::from(clip.source.start.row),
            i64::from(dest.start.col) - i64::from(clip.source.start.col),
        );
        let on_source = |prefix: Option<&str>| match prefix {
            None => true,
            Some(name) => self.book.sheet_by_name(name) == Some(source_sheet),
        };
        let stay = (self.sheet != source_sheet).then(|| self.book.sheet_name(source_sheet));
        format!(
            "={}",
            move_references(body, &on_source, clip.source, delta, None, stay)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FontToggle;
    use zcel_core::{Book, CellError};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    fn select(s: &mut GridState, from: &str, to: &str) {
        s.select(at(from), false);
        s.select(at(to), true);
    }

    /// Charts follow their cells as Excel's do: cut and pasted, dragged,
    /// and moved by Insert and Delete Cells, which grow and shrink a range
    /// a cut of the same cells would leave alone. Each undoes at once.
    #[test]
    fn charts_follow_cells_cut_dragged_and_shifted_and_undo_with_them() {
        use zcel_core::DrawingKind;
        use zcel_core::chart::ChartType;
        let mut s = state();
        for (cell, text) in [
            ("A1", "Month"),
            ("B1", "North"),
            ("A2", "Jan"),
            ("B2", "1"),
            ("A3", "Feb"),
            ("B3", "2"),
            ("A4", "Mar"),
            ("B4", "3"),
        ] {
            s.set_cell(at(cell), text).unwrap();
        }
        select(&mut s, "A1", "B4");
        s.insert_chart(ChartType::Column).unwrap();
        let id = s.selected_chart().unwrap().0;
        let values = |s: &GridState| match &s.book.drawing(s.sheet(), id).unwrap().kind {
            DrawingKind::Chart(c) => c.plots[0].series[0].values.clone().unwrap().formula,
            _ => unreachable!(),
        };
        let was = Some("Sheet1!$B$2:$B$4".to_owned());
        assert_eq!(values(&s), was);

        select(&mut s, "B1", "B4");
        s.copy(true).unwrap();
        s.select(at("D1"), false);
        s.paste(None);
        assert_eq!(values(&s).as_deref(), Some("Sheet1!$D$2:$D$4"));
        s.undo();
        assert_eq!(values(&s), was);

        select(&mut s, "B1", "B4");
        s.move_selection(at("E1"), false).unwrap();
        assert_eq!(values(&s).as_deref(), Some("Sheet1!$E$2:$E$4"));
        s.undo();
        assert_eq!(values(&s), was);

        s.select(at("B3"), false);
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(values(&s).as_deref(), Some("Sheet1!$B$2:$B$5"));
        assert_eq!(s.input(at("B4")).as_deref(), Some("2"));
        s.undo();
        assert_eq!(values(&s), was);
        assert_eq!(s.input(at("B3")).as_deref(), Some("2"));

        select(&mut s, "B2", "B4");
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(values(&s).as_deref(), Some("Sheet1!#REF!"));
        s.undo();
        assert_eq!(values(&s), was);
    }

    #[test]
    fn a_copy_carries_styles_formats_and_pastes_them() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "=A1*2").unwrap();
        s.select(at("A1"), false);
        s.toggle_font(FontToggle::Bold);
        s.set_number_format(NumberFormat::new("0.00"));
        select(&mut s, "A1", "A2");
        s.copy(false).unwrap();
        s.select(at("C1"), false);
        s.paste(None);
        assert_eq!(s.input(at("C2")).as_deref(), Some("=C1*2"));
        assert!(s.style_at(at("C1")).bold);
        assert!(!s.style_at(at("C2")).bold);
        assert_eq!(s.format_at(at("C1")).unwrap().code(), "0.00");
        assert_eq!(s.format_at(at("C2")), None);
        s.undo();
        assert_eq!(s.input(at("C1")), None);
        assert!(!s.style_at(at("C1")).bold);
    }

    /// The sparklines of the current sheet as (cell, range read), group
    /// by group.
    fn sparklines(s: &GridState) -> Vec<Vec<(String, String)>> {
        s.book
            .sparklines(s.sheet())
            .unwrap()
            .groups()
            .iter()
            .map(|g| {
                g.sparklines
                    .iter()
                    .map(|l| (l.at.to_string(), l.formula.clone()))
                    .collect()
            })
            .collect()
    }

    fn note(s: &GridState, cell: &str) -> Option<String> {
        s.note_at(at(cell)).map(|n| n.text.clone())
    }

    fn saved_and_loaded(s: &GridState, name: &str) -> Book {
        let path = std::env::temp_dir().join(format!("zcel-{name}-{}.xlsx", std::process::id()));
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let loaded = zcel_io::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(loaded.report.is_empty(), "{:?}", loaded.report.summary());
        loaded.book
    }

    /// A1:C1 numbers, a note on A1, a thread with a reply on B1, and a
    /// sparkline in D1 reading A1:C1.
    fn with_objects() -> GridState {
        let mut s = state();
        for (cell, input) in [("A1", "1"), ("B1", "3"), ("C1", "2")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("A1"), false);
        s.set_note("First").unwrap();
        s.select(at("B1"), false);
        s.start_thread("Why?").unwrap();
        s.reply_to_thread("Because.").unwrap();
        select(&mut s, "A1", "C1");
        s.insert_sparklines(zcel_core::SparklineKind::Line).unwrap();
        s
    }

    #[test]
    fn a_paste_brings_notes_and_sparklines_and_undoes_with_them() {
        let mut s = with_objects();
        s.select(at("A4"), false);
        s.set_note("Old").unwrap();
        s.select(at("E4"), false);
        s.set_note("Beside").unwrap();
        select(&mut s, "A1", "D1");
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        s.select(at("A4"), false);
        s.paste(None);
        assert_eq!(note(&s, "A4").as_deref(), Some("First"), "Old is replaced");
        assert_eq!(
            note(&s, "E4").as_deref(),
            Some("Beside"),
            "outside the paste"
        );
        let (thread, copy) = (s.note_at(at("B1")).unwrap(), s.note_at(at("B4")).unwrap());
        assert!(copy.threaded);
        assert_eq!(copy.replies[0].text, "Because.");
        assert_ne!(copy.meta.id, thread.meta.id, "a new thread");
        assert_eq!(
            sparklines(&s),
            [
                vec![("D1".to_owned(), "Sheet1!A1:C1".to_owned())],
                vec![("D4".to_owned(), "Sheet1!A4:C4".to_owned())],
            ]
        );

        // Values alone bring neither, and leave those there.
        s.select(at("A7"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::values())
            .unwrap();
        assert_eq!(note(&s, "A7"), None);
        assert_eq!(sparklines(&s).len(), 2);
        s.select(at("A4"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::formats())
            .unwrap();
        assert_eq!(note(&s, "A4").as_deref(), Some("First"));
        s.undo();
        s.undo();

        // Saved and opened again, the copies are there.
        let again = saved_and_loaded(&s, "paste-objects");
        let sheet = again.first_sheet();
        assert_eq!(again.note_at(sheet, at("A4")).unwrap().text, "First");
        let thread = again.note_at(sheet, at("B4")).unwrap();
        assert!(thread.threaded && thread.replies.len() == 1);
        assert_ne!(
            thread.meta.id,
            again.note_at(sheet, at("B1")).unwrap().meta.id
        );
        let read: Vec<_> = again
            .sparklines(sheet)
            .unwrap()
            .groups()
            .iter()
            .flat_map(|g| g.sparklines.iter().map(|l| l.formula.clone()))
            .collect();
        assert_eq!(read, ["Sheet1!A1:C1", "Sheet1!A4:C4"]);

        // One undo takes the paste back, notes and sparklines and all.
        s.undo();
        assert_eq!(note(&s, "A4").as_deref(), Some("Old"));
        assert_eq!(note(&s, "B4"), None);
        assert_eq!(s.input(at("A4")), None);
        assert_eq!(sparklines(&s).len(), 1);
        s.redo();
        assert_eq!(note(&s, "A4").as_deref(), Some("First"));
        assert_eq!(sparklines(&s).len(), 2);

        // On another sheet the sparkline reads that sheet, as in Excel; a
        // turned paste brings the notes turned but no sparklines, which
        // Excel will not turn.
        s.add_sheet();
        s.select(at("A2"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::default())
            .unwrap();
        assert_eq!(
            sparklines(&s),
            [vec![("D2".to_owned(), "Sheet2!A2:C2".to_owned())]]
        );
        assert_eq!(note(&s, "A2").as_deref(), Some("First"));
        s.select(at("F1"), false);
        s.try_paste_from(clip, None, &PasteSpecial::transposed())
            .unwrap();
        assert_eq!(note(&s, "F2").as_deref(), Some("Why?"));
        assert_eq!(sparklines(&s).len(), 1);
    }

    #[test]
    fn a_cut_moves_notes_and_sparklines_and_their_ranges_follow() {
        let mut s = with_objects();
        select(&mut s, "A1", "D1");
        s.copy(true).unwrap();
        s.select(at("B6"), false);
        s.paste(None);
        assert_eq!(note(&s, "A1"), None);
        assert_eq!(note(&s, "B6").as_deref(), Some("First"));
        assert!(s.note_at(at("C6")).unwrap().threaded);
        assert_eq!(
            sparklines(&s),
            [vec![("E6".to_owned(), "Sheet1!B6:D6".to_owned())]]
        );
        let again = saved_and_loaded(&s, "cut-objects");
        let sheet = again.first_sheet();
        assert_eq!(again.note_at(sheet, at("B6")).unwrap().text, "First");
        assert_eq!(again.notes(sheet).unwrap().len(), 2);
        s.undo();
        assert_eq!(note(&s, "A1").as_deref(), Some("First"));
        assert_eq!(note(&s, "B6"), None);
        assert_eq!(
            sparklines(&s),
            [vec![("D1".to_owned(), "Sheet1!A1:C1".to_owned())]]
        );

        // Dragging a block moves them too; deleting cells shifting up
        // takes the deleted cells' notes and sparklines.
        select(&mut s, "A1", "D1");
        s.move_selection(at("A3"), false).unwrap();
        assert_eq!(note(&s, "A3").as_deref(), Some("First"));
        assert_eq!(sparklines(&s)[0][0].0, "D3");
        s.select(at("A3"), false);
        s.select(at("D3"), true);
        s.shift_cells(false, Axis::Rows).unwrap();
        assert!(s.book.notes(s.sheet()).unwrap().is_empty());
        assert!(s.book.sparklines(s.sheet()).unwrap().is_empty());
        s.undo();
        assert_eq!(note(&s, "A3").as_deref(), Some("First"));
        assert_eq!(sparklines(&s)[0][0].0, "D3");
    }

    /// The current sheet's links as `range->address`, in order.
    fn links(s: &GridState) -> Vec<String> {
        let mut out: Vec<String> = s
            .book
            .hyperlinks(s.sheet())
            .iter()
            .map(|(r, l)| {
                let host = l.target.address();
                let host = host.trim_start_matches("https://").trim_end_matches('/');
                if r.is_single() {
                    format!("{}->{host}", r.start)
                } else {
                    format!("{}:{}->{host}", r.start, r.end)
                }
            })
            .collect();
        out.sort();
        out
    }

    fn link(s: &mut GridState, cells: &str, host: &str) {
        let (a, b) = cells.split_once(':').unwrap_or((cells, cells));
        select(s, a, b);
        s.set_hyperlink(&format!("https://{host}/"), None).unwrap();
    }

    #[test]
    fn a_paste_brings_hyperlinks_and_paste_special_leaves_them_as_excel_does() {
        let mut s = state();
        s.set_cell(at("A1"), "a").unwrap();
        s.set_cell(at("A2"), "b").unwrap();
        for (cells, host) in [("A1", "a"), ("C1", "c1"), ("C2", "c2"), ("C3", "c3")] {
            link(&mut s, cells, host);
        }
        select(&mut s, "A1", "A2");
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        s.select(at("C1"), false);
        s.paste(None);
        // C2's link goes with the unlinked A2 pasted on it; C3's stays.
        assert_eq!(links(&s), ["A1->a", "C1->a", "C3->c3"]);

        // One undo takes the paste back, links and all.
        s.undo();
        assert_eq!(links(&s), ["A1->a", "C1->c1", "C2->c2", "C3->c3"]);
        s.redo();
        assert_eq!(links(&s), ["A1->a", "C1->a", "C3->c3"]);

        // Saved and opened again, they are where they were pasted.
        let path =
            std::env::temp_dir().join(format!("zcel-paste-links-{}.xlsx", std::process::id()));
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let _ = std::fs::remove_file(&path);
        let sheet = again.first_sheet();
        assert_eq!(
            again
                .hyperlink_at(sheet, at("C1"))
                .map(|l| l.target.address()),
            Some("https://a/".into())
        );
        assert_eq!(again.hyperlink_at(sheet, at("C2")), None);

        // Turned, the links turn too.
        s.select(at("E1"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::transposed())
            .unwrap();
        assert_eq!(links(&s), ["A1->a", "C1->a", "C3->c3", "E1->a"]);

        // Values, formats and the rest bring none and leave those there.
        for special in [PasteSpecial::values(), PasteSpecial::formats()] {
            s.select(at("C3"), false);
            s.try_paste_from(clip.clone(), None, &special).unwrap();
            assert_eq!(links(&s), ["A1->a", "C1->a", "C3->c3", "E1->a"]);
        }

        // On another sheet they come as they are.
        s.add_sheet();
        s.select(at("B2"), false);
        s.try_paste_from(clip, None, &PasteSpecial::default())
            .unwrap();
        assert_eq!(links(&s), ["B2->a"]);
    }

    #[test]
    fn a_cut_drag_and_insert_or_delete_cells_move_hyperlinks_with_their_cells() {
        let mut s = state();
        s.set_cell(at("A1"), "a").unwrap();
        s.set_cell(at("A2"), "b").unwrap();
        link(&mut s, "A1", "a");
        link(&mut s, "C2", "c2");
        select(&mut s, "A1", "A2");
        s.copy(true).unwrap();
        s.select(at("C1"), false);
        s.paste(None);
        assert_eq!(links(&s), ["C1->a"], "C2's is pasted over");
        s.undo();
        assert_eq!(links(&s), ["A1->a", "C2->c2"]);

        // Dragged, the link goes along.
        s.select(at("A1"), false);
        s.move_selection(at("B5"), false).unwrap();
        assert_eq!(links(&s), ["B5->a", "C2->c2"]);

        // Insert Cells moves the links in the moving column, and leaves
        // one reaching out of it where it is, as Excel does; Delete Cells
        // brings them back, and takes the link of a deleted cell.
        link(&mut s, "B9:C9", "bc9");
        select(&mut s, "B2", "B3");
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(links(&s), ["B7->a", "B9:C9->bc9", "C2->c2"]);
        select(&mut s, "B2", "B3");
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(links(&s), ["B5->a", "B9:C9->bc9", "C2->c2"]);
        s.undo();
        assert_eq!(links(&s), ["B7->a", "B9:C9->bc9", "C2->c2"]);
        select(&mut s, "A7", "B7");
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(links(&s), ["B9:C9->bc9", "C2->c2"]);
        s.undo();
        assert_eq!(links(&s), ["B7->a", "B9:C9->bc9", "C2->c2"]);

        // Shifting right and left moves them along the row.
        select(&mut s, "A7", "A7");
        s.shift_cells(true, Axis::Cols).unwrap();
        assert_eq!(links(&s), ["B9:C9->bc9", "C2->c2", "C7->a"]);
        s.shift_cells(false, Axis::Cols).unwrap();
        assert_eq!(links(&s), ["B7->a", "B9:C9->bc9", "C2->c2"]);
    }

    #[test]
    fn paste_special_values_formats_and_transpose() {
        let mut s = state();
        s.set_cell(at("A1"), "2").unwrap();
        s.set_cell(at("A2"), "=A1*3").unwrap();
        s.set_cell(at("B1"), "x").unwrap();
        s.select(at("A2"), false);
        s.toggle_font(FontToggle::Italic);
        select(&mut s, "A1", "B2");
        s.copy(false).unwrap();
        let clip = s.clip().cloned();

        s.select(at("D1"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::values())
            .unwrap();
        assert_eq!(s.input(at("D2")).as_deref(), Some("6"));
        assert_eq!(s.input(at("E1")).as_deref(), Some("x"));
        assert!(!s.style_at(at("D2")).italic, "values only");

        s.select(at("D5"), false);
        s.try_paste_from(clip.clone(), None, &PasteSpecial::formats())
            .unwrap();
        assert_eq!(s.input(at("D6")), None);
        assert!(s.style_at(at("D6")).italic);

        s.select(at("G1"), false);
        s.try_paste_from(clip, None, &PasteSpecial::transposed())
            .unwrap();
        assert_eq!(
            s.input(at("H1")).as_deref(),
            Some("=G1*3"),
            "A2 lands at H1"
        );
        assert_eq!(s.input(at("G2")).as_deref(), Some("x"));
        assert!(s.style_at(at("H1")).italic);
    }

    #[test]
    fn paste_special_operations_and_skip_blanks() {
        let mut s = state();
        s.set_cell(at("A1"), "10").unwrap();
        s.set_cell(at("A3"), "5").unwrap();
        select(&mut s, "A1", "A3");
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        s.set_cell(at("C1"), "1").unwrap();
        s.set_cell(at("C2"), "keep").unwrap();
        s.set_cell(at("C3"), "=1+1").unwrap();
        s.select(at("C1"), false);
        let special = PasteSpecial {
            operation: Operation::Add,
            skip_blanks: true,
            ..PasteSpecial::default()
        };
        s.try_paste_from(clip, None, &special).unwrap();
        assert_eq!(s.input(at("C1")).as_deref(), Some("11"));
        assert_eq!(
            s.input(at("C2")).as_deref(),
            Some("keep"),
            "blank source skipped"
        );
        assert_eq!(s.input(at("C3")).as_deref(), Some("=(1+1)+5"));
    }

    #[test]
    fn column_widths_paste_onto_the_selection() {
        let mut s = state();
        s.set_col_width(0, 200.);
        s.record_col_resize(0, None);
        s.select(at("A1"), false);
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        select(&mut s, "C1", "D1");
        let special = PasteSpecial {
            what: PasteWhat::ColumnWidths,
            ..PasteSpecial::default()
        };
        s.try_paste_from(clip, None, &special).unwrap();
        assert_eq!(s.col_width_setting(2), s.col_width_setting(0));
        assert_eq!(s.col_width_setting(3), s.col_width_setting(0));
        s.undo();
        assert_eq!(s.col_width_setting(2), None);
    }

    /// A kept formula (one zcel's parser rejects) at `cell`, showing `value`.
    fn keep(s: &mut GridState, cell: &str, formula: &str, value: f64) {
        let kept = KeptFormula {
            formula: formula.to_owned(),
            value: CellValue::Number(value),
            array: None,
            dynamic: false,
        };
        s.book
            .apply_inputs(&[(s.sheet, at(cell), CellInput::Kept(kept))]);
    }

    fn kept_text(s: &GridState, cell: &str) -> Option<String> {
        s.kept_formula(at(cell)).map(|k| k.formula.clone())
    }

    #[test]
    fn a_copied_kept_formula_pastes_as_one_with_its_references_shifted() {
        let mut s = state();
        keep(&mut s, "B1", "SUM(A2:B3:C4)", 6.);
        keep(&mut s, "C1", "SUM($A$2:$B$3:$C$4)", 6.);
        select(&mut s, "B1", "C1");
        s.copy(false).unwrap();
        s.select(at("B8"), false);
        s.paste(None);
        // Excel for Windows: `=SUM(A9:B10:C11)`.
        assert_eq!(kept_text(&s, "B8").as_deref(), Some("SUM(A9:B10:C11)"));
        assert_eq!(s.value(at("B8")), Some(&CellValue::Error(CellError::NA)));
        // Nothing to shift: it shows what the original shows.
        assert_eq!(kept_text(&s, "C8").as_deref(), Some("SUM($A$2:$B$3:$C$4)"));
        assert_eq!(s.value(at("C8")), Some(&CellValue::Number(6.)));
        s.undo();
        assert_eq!(s.input(at("B8")), None);
        // Paste Values brings the value it shows.
        select(&mut s, "B1", "C1");
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        s.select(at("B8"), false);
        s.try_paste_from(clip, None, &PasteSpecial::values())
            .unwrap();
        assert!(s.kept_formula(at("B8")).is_none());
        assert_eq!(s.value(at("B8")), Some(&CellValue::Number(6.)));
    }

    #[test]
    fn a_cut_moves_kept_formulas_and_the_references_in_them() {
        let mut s = state();
        s.set_cell(at("A3"), "1").unwrap();
        keep(&mut s, "B1", "SUM(A3:B4:C5)", 1.);
        keep(&mut s, "D1", "FOO(A3)+B4", 2.);
        let first = s.sheet();
        // Cells read by kept formulas move, and the formulas follow them,
        // as Excel rewrites `=SUM(A3:B4:C5)` to `=SUM(J10:K11:L12)`.
        select(&mut s, "A3", "C5");
        s.copy(true).unwrap();
        s.select(at("J10"), false);
        s.paste(None);
        assert_eq!(kept_text(&s, "B1").as_deref(), Some("SUM(J10:K11:L12)"));
        assert_eq!(s.value(at("B1")), Some(&CellValue::Number(1.)));
        assert_eq!(kept_text(&s, "D1").as_deref(), Some("FOO(J10)+K11"));
        // A kept formula cut onto another sheet keeps reading this one.
        s.select(at("D1"), false);
        s.copy(true).unwrap();
        s.add_sheet();
        s.select(at("D1"), false);
        s.paste(None);
        assert_eq!(
            kept_text(&s, "D1").as_deref(),
            Some("FOO(Sheet1!J10)+Sheet1!K11")
        );
        assert_eq!(s.value(at("D1")), Some(&CellValue::Number(2.)));
        // Undone, it is back where it was, as it was.
        s.undo();
        s.switch_sheet(first);
        assert_eq!(kept_text(&s, "D1").as_deref(), Some("FOO(J10)+K11"));
        assert_eq!(s.value(at("D1")), Some(&CellValue::Number(2.)));
    }

    #[test]
    fn insert_cells_moves_the_references_in_kept_formulas() {
        let mut s = state();
        for cell in ["A3", "A4", "A5"] {
            s.set_cell(at(cell), "1").unwrap();
        }
        keep(&mut s, "C1", "SUM(A3:A4:A5)", 1.);
        select(&mut s, "A2", "A2");
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(kept_text(&s, "C1").as_deref(), Some("SUM(A4:A5:A6)"));
        assert_eq!(s.value(at("C1")), Some(&CellValue::Number(1.)));
        s.undo();
        assert_eq!(kept_text(&s, "C1").as_deref(), Some("SUM(A3:A4:A5)"));
    }

    #[test]
    fn cutting_moves_the_references_that_pointed_at_the_cells() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "=A1+1").unwrap();
        s.set_cell(at("B1"), "=SUM(A1:A2)").unwrap();
        s.set_cell(at("B2"), "=A3").unwrap();
        select(&mut s, "A1", "A2");
        s.copy(true).unwrap();
        s.select(at("D5"), false);
        s.paste(None);
        assert_eq!(s.input(at("A1")), None);
        assert_eq!(s.input(at("D5")).as_deref(), Some("1"));
        assert_eq!(
            s.input(at("D6")).as_deref(),
            Some("=D5+1"),
            "a moved formula follows its moved neighbour"
        );
        assert_eq!(s.input(at("B1")).as_deref(), Some("=SUM(D5:D6)"));
        assert_eq!(s.input(at("B2")).as_deref(), Some("=A3"), "untouched");
        assert_eq!(s.value(at("B1")), Some(&CellValue::Number(3.)));
        s.undo();
        assert_eq!(s.input(at("B1")).as_deref(), Some("=SUM(A1:A2)"));
        assert_eq!(s.input(at("A2")).as_deref(), Some("=A1+1"));
    }

    #[test]
    fn cutting_to_another_sheet_requalifies_references() {
        let mut s = state();
        let first = s.sheet();
        s.set_cell(at("A1"), "7").unwrap();
        s.set_cell(at("A2"), "=A1*2").unwrap();
        s.set_cell(at("C1"), "=A2").unwrap();
        s.select(at("A2"), false);
        s.copy(true).unwrap();
        s.add_sheet();
        let second = s.sheet();
        s.select(at("B3"), false);
        s.paste(None);
        assert_eq!(s.input(at("B3")).as_deref(), Some("=Sheet1!A1*2"));
        assert_eq!(s.value(at("B3")), Some(&CellValue::Number(14.)));
        s.switch_sheet(first);
        assert_eq!(s.input(at("C1")).as_deref(), Some("=Sheet2!B3"));
        assert_eq!(s.input(at("A2")), None);
        let _ = second;
    }

    #[test]
    fn a_copy_from_another_window_pastes_as_plain_cells() {
        let mut s = state();
        s.set_cell(at("A1"), "=1+1").unwrap();
        s.select(at("A1"), false);
        s.copy(true).unwrap();
        let foreign = s.clip().cloned().unwrap().foreign();
        let mut other = state();
        other.select(at("B2"), false);
        other
            .try_paste_from(Some(foreign), None, &PasteSpecial::default())
            .unwrap();
        assert_eq!(other.input(at("B2")).as_deref(), Some("=1+1"));
        // The cut did not take place in the window that pasted.
        assert_eq!(s.input(at("A1")).as_deref(), Some("=1+1"));
    }

    #[test]
    fn dragging_a_selection_moves_or_copies_it() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "=A1+1").unwrap();
        s.set_cell(at("C1"), "=A2").unwrap();
        s.select(at("A1"), false);
        s.copy(false).unwrap();
        let marquee = s.clip_range();
        select(&mut s, "A1", "A2");
        s.move_selection(at("D4"), false).unwrap();
        assert_eq!(s.input(at("A1")), None);
        assert_eq!(s.input(at("D5")).as_deref(), Some("=D4+1"));
        assert_eq!(
            s.input(at("C1")).as_deref(),
            Some("=D5"),
            "references follow a move"
        );
        assert_eq!(s.selection(), CellRange::new(at("D4"), at("D5")));
        assert_eq!(s.clip_range(), marquee, "the clipboard is untouched");
        s.move_selection(at("F1"), true).unwrap();
        assert_eq!(
            s.input(at("D4")).as_deref(),
            Some("1"),
            "a copy leaves the source"
        );
        assert_eq!(s.input(at("F2")).as_deref(), Some("=F1+1"));
        s.undo();
        assert_eq!(s.input(at("F2")), None);
        s.undo();
        assert_eq!(s.input(at("A2")).as_deref(), Some("=A1+1"));
        assert_eq!(s.input(at("C1")).as_deref(), Some("=A2"));
    }

    #[test]
    fn inserting_and_deleting_cells_shifts_the_rest_of_the_lane() {
        let mut s = state();
        for (cell, input) in [
            ("A1", "a"),
            ("A2", "b"),
            ("A3", "c"),
            ("B1", "=A3"),
            ("B2", "x"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("A2"), false);
        s.toggle_font(FontToggle::Bold);
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(s.input(at("A2")), None);
        assert_eq!(s.input(at("A3")).as_deref(), Some("b"));
        assert_eq!(s.input(at("A4")).as_deref(), Some("c"));
        assert_eq!(
            s.input(at("B1")).as_deref(),
            Some("=A4"),
            "references follow"
        );
        assert_eq!(
            s.input(at("B2")).as_deref(),
            Some("x"),
            "other columns stay"
        );
        assert!(s.style_at(at("A3")).bold, "styles move with the cells");
        assert_eq!(s.selection(), CellRange::single(at("A2")));
        s.undo();
        assert_eq!(s.input(at("A2")).as_deref(), Some("b"));
        assert_eq!(s.input(at("A3")).as_deref(), Some("c"));
        assert_eq!(s.input(at("B1")).as_deref(), Some("=A3"));
        assert!(s.style_at(at("A2")).bold);

        // Delete A1 shifting up: b and c move up, the last cell empties.
        s.select(at("A1"), false);
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(s.input(at("A1")).as_deref(), Some("b"));
        assert_eq!(s.input(at("A2")).as_deref(), Some("c"));
        assert_eq!(s.input(at("A3")), None);
        assert_eq!(s.input(at("B1")).as_deref(), Some("=A2"));
        s.undo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("a"));
        assert_eq!(s.input(at("A3")).as_deref(), Some("c"));

        // Shift right and left.
        s.select(at("A1"), false);
        s.shift_cells(true, Axis::Cols).unwrap();
        assert_eq!(s.input(at("A1")), None);
        assert_eq!(s.input(at("B1")).as_deref(), Some("a"));
        assert_eq!(s.input(at("C1")).as_deref(), Some("=A3"));
        s.shift_cells(false, Axis::Cols).unwrap();
        assert_eq!(s.input(at("A1")).as_deref(), Some("a"));
        assert_eq!(s.input(at("B1")).as_deref(), Some("=A3"));
        assert_eq!(s.input(at("C1")), None);

        // Deleting with nothing beyond just clears.
        s.select(at("A3"), false);
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(s.input(at("A3")), None);
        // Whole rows insert lines.
        s.select_rows(0, false);
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(s.input(at("A2")).as_deref(), Some("a"));
    }
}
