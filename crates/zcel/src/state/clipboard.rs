//! Copy, cut and paste: what a copy remembers (inputs, values, styles,
//! number formats, merges, validation, notes, sparklines, hyperlinks and
//! column widths), pasting it
//! whole or in part (Paste Special), tiling it over a larger selection,
//! and moving the references of a cut along with its cells.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use zcel_core::formula::{
    move_references_onto, quote_sheet_name, shift_references, transpose_references,
};
use zcel_core::paint::{CopiedFormats, PaintConditional, PaintOptions, painted_range};
use zcel_core::print::absolute_range;
use zcel_core::{
    Anchor, CellError, CellInput, CellRange, CellRef, CellValue, ColWidth, Hyperlink, KeptFormula,
    MAX_COLS, MAX_ROWS, MergeError, Note, SheetId, SparklineGroup, ValidationRule, delimited,
};

use super::drawings::DrawingStep;
use super::links::LinkStep;
use super::notes::NoteStep;
use super::styling::FormatLayers;
use super::validation::ValidationStep;
use super::{Change, CopiedDrawing, FormatStep, GridState, MAX_TILED_EDITS, SizeStep};

/// What Excel says of a paste onto several areas that are not each a
/// whole number of copies.
pub const PASTE_SIZES_DIFFER: &str = "You can\u{2019}t paste this here because the Copy area and \
     paste area aren\u{2019}t the same size.";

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
    /// Under manual calculation, what the copied formulas show, which
    /// their copies show until they are calculated.
    pub(super) shown: Vec<(CellRef, CellValue)>,
    /// The styles, number formats, merged cells and conditional formats
    /// of the source; text from elsewhere has none.
    pub(super) formats: Option<CopiedFormats>,
    /// The source columns' widths, as set.
    pub(super) col_widths: Vec<(u32, Option<ColWidth>)>,
    /// Merged ranges inside the source.
    pub(super) merges: Vec<CellRange>,
    /// Paste inputs as-is: true for cuts (which move) and external text.
    pub(super) verbatim: bool,
    pub(super) cut: bool,
    /// Rows and columns are changed over ([`Clip::transposed`]).
    turned: bool,
    /// A cut's references move with its cells: those elsewhere reading
    /// them, and those among them reading each other.
    pub(super) follow: bool,
    /// The text put on the system clipboard, to recognise our own copy.
    pub(super) text: String,
    /// The validation rules of the copied cells, which pasting brings.
    pub(super) validations: Vec<ValidationRule>,
    /// The runs of copied cells holding rich text, the pictures of those
    /// holding one and the numbers of more digits than typing keeps,
    /// which pasting brings.
    pub(super) untyped: Vec<(CellRef, CellInput)>,
    /// The pictures and the numbers of more digits than typing keeps that
    /// the copied cells show, formulas' results among them, which pasting
    /// values brings.
    pub(super) untyped_values: Vec<(CellRef, CellInput)>,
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
    /// The other areas copied along with this one, the first, when
    /// several were selected: each with how many rows and columns below
    /// and right of this one's first cell its own lands in a paste,
    /// where the areas close up into one block.
    pub(super) rest: Vec<(Clip, (u32, u32))>,
}

/// What copied cells show, as [`Clip`] holds it.
struct Results {
    values: Vec<(CellRef, String)>,
    shown: Vec<(CellRef, CellValue)>,
    untyped_values: Vec<(CellRef, CellInput)>,
}

/// One of several things pasted together ([`GridState::paste_items`]).
pub enum PasteItem {
    Cells(Box<Clip>),
    /// A copied drawing, and whether it was copied in this book.
    Drawing(Arc<CopiedDrawing>, bool),
    /// A picture, and how large it shows, in pixels at 100%.
    Picture(zcel_core::Picture, (f32, f32)),
}

static NEXT_CLIP_ID: AtomicU64 = AtomicU64::new(1);

impl Clip {
    /// Whether the cells were cut, not copied.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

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
            shown: Vec::new(),
            cells,
            formats: None,
            col_widths: Vec::new(),
            merges: Vec::new(),
            verbatim: true,
            turned: false,
            cut: false,
            follow: true,
            text: text.to_owned(),
            validations: Vec::new(),
            untyped: Vec::new(),
            untyped_values: Vec::new(),
            kept: Vec::new(),
            notes: Vec::new(),
            sparklines: Vec::new(),
            sheet_name: String::new(),
            links: Vec::new(),
            rest: Vec::new(),
        }
    }

    /// The text this copy put on the system clipboard.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether cells can be linked to these: a copy made in this book.
    pub fn links(&self) -> bool {
        self.sheet.is_some() && !self.cut
    }

    /// The cells of this book a picture can be made of; `None` for a cut,
    /// for several areas and for a copy from elsewhere.
    pub fn pictured(&self) -> Option<(SheetId, CellRange)> {
        let one = !self.cut && self.rest.is_empty();
        self.sheet.filter(|_| one).map(|sheet| (sheet, self.source))
    }

    /// Whether the copied cells have conditional formats.
    pub fn has_conditional(&self) -> bool {
        let formats = self.formats.as_ref();
        formats.is_some_and(CopiedFormats::has_conditional)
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
        let rest = std::mem::take(&mut self.rest);
        self.rest = rest.into_iter().map(|(c, at)| (c.foreign(), at)).collect();
        self
    }

    /// This copy to paste once more: cut cells were moved by the first
    /// paste, and from then on are copied.
    pub fn again(mut self) -> Self {
        self.cut = false;
        self.verbatim &= self.sheet.is_none();
        let rest = std::mem::take(&mut self.rest);
        self.rest = rest.into_iter().map(|(c, at)| (c.again(), at)).collect();
        self
    }

    /// About how many bytes the copy takes.
    pub fn weight(&self) -> usize {
        // A cell is held as its input and as its value, each its place and
        // a string, whose text has room of its own.
        const HELD: usize = std::mem::size_of::<(CellRef, String)>() + 16;
        let strings = |cells: &[(CellRef, String)]| -> usize {
            cells.iter().map(|(_, text)| HELD + text.len()).sum()
        };
        // What few cells have, at about what one takes.
        let number = |(_, input): &&(CellRef, CellInput)| matches!(input, CellInput::Number { .. });
        let numbers = self.untyped.iter().filter(number).count();
        let rare =
            self.untyped.len() - numbers + self.kept.len() + self.notes.len() + self.links.len();
        let image = |(_, input): &(CellRef, CellInput)| match input {
            CellInput::Picture(picture) => picture.image.bytes.len(),
            _ => 0,
        };
        self.text.len()
            + self.untyped.iter().map(image).sum::<usize>()
            + strings(&self.cells)
            + strings(&self.values)
            + (self.shown.len() + numbers + self.untyped_values.len()) * HELD
            + rare * 512
            + self.rest.iter().map(|(c, _)| c.weight()).sum::<usize>()
    }

    /// The copy with rows and columns swapped.
    fn transposed(&self) -> Self {
        let origin = self.source.start;
        let flip = |at: CellRef| at.transposed(origin);
        let flip_all = |v: &[(CellRef, String)]| -> Vec<(CellRef, String)> {
            v.iter().map(|(at, s)| (flip(*at), s.clone())).collect()
        };
        Self {
            id: self.id,
            sheet: self.sheet,
            source: CellRange::new(origin, flip(self.source.end)),
            cells: flip_all(&self.cells),
            values: flip_all(&self.values),
            shown: self
                .shown
                .iter()
                .map(|(at, v)| (flip(*at), v.clone()))
                .collect(),
            formats: self.formats.as_ref().map(CopiedFormats::transposed),
            col_widths: Vec::new(),
            merges: self
                .merges
                .iter()
                .map(|m| CellRange::new(flip(m.start), flip(m.end)))
                .collect(),
            verbatim: self.verbatim,
            cut: false,
            follow: true,
            text: self.text.clone(),
            validations: self
                .validations
                .iter()
                .map(|v| v.clone().transposed(origin))
                .collect(),
            turned: !self.turned,
            untyped: self
                .untyped
                .iter()
                .map(|(at, r)| (flip(*at), r.clone()))
                .collect(),
            untyped_values: self
                .untyped_values
                .iter()
                .map(|(at, p)| (flip(*at), p.clone()))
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
            rest: Vec::new(),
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
    /// Comments and Notes.
    Notes,
    /// All using Source theme: a copy within a book has its theme, so
    /// this pastes what All does.
    SourceTheme,
    ExceptBorders,
    /// All merging conditional formats.
    MergeConditional,
    /// What a sort moves with a cell: all but the conditional formats,
    /// validation and sparklines, which stay with the places. Not one of
    /// Paste Special's choices.
    Sorted,
}

impl PasteWhat {
    /// Everything the cells have, but for what the kind says.
    fn everything(self) -> bool {
        matches!(
            self,
            Self::All
                | Self::SourceTheme
                | Self::ExceptBorders
                | Self::MergeConditional
                | Self::Sorted
        )
    }

    fn inputs(self) -> bool {
        self.everything()
            || matches!(
                self,
                Self::Formulas | Self::Values | Self::FormulasAndFormats | Self::ValuesAndFormats
            )
    }

    fn values(self) -> bool {
        matches!(self, Self::Values | Self::ValuesAndFormats)
    }

    /// What is painted of the copied formats, if anything is. A cut
    /// leaves the conditional formats where they are.
    fn paints(self, cut: bool) -> Option<PaintOptions> {
        let numbers = matches!(self, Self::FormulasAndFormats | Self::ValuesAndFormats);
        (self.everything() || numbers).then_some(PaintOptions {
            styles: !numbers,
            borders: self != Self::ExceptBorders,
            // Pasted with the inputs (`GridState::pasted_merges`).
            merges: false,
            conditional: match self {
                _ if cut || numbers || self == Self::Sorted => PaintConditional::Leave,
                Self::MergeConditional => PaintConditional::Merge,
                _ => PaintConditional::Replace,
            },
        })
    }

    fn validation(self) -> bool {
        (self.everything() && self != Self::Sorted) || self == Self::Validation
    }

    fn merges(self) -> bool {
        self.everything()
    }

    /// Notes, sparklines and hyperlinks come only with everything, as in
    /// Excel.
    fn objects(self) -> bool {
        self.everything()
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
    /// Whether the operation goes with what is pasted: there are values.
    pub fn operates(&self) -> bool {
        self.what.inputs()
    }

    /// Whether Paste Link goes with these choices: a link brings what the
    /// cells show, so there is nothing else to choose.
    pub fn links(&self) -> bool {
        matches!(self.what, PasteWhat::All | PasteWhat::ExceptBorders)
            && *self
                == Self {
                    what: self.what,
                    ..Self::default()
                }
    }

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
pub(super) fn value_as_input(value: &CellValue) -> String {
    match value {
        CellValue::Number(n) => zcel_core::fill::number_input(*n),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.to_string(),
        CellValue::Picture(p) => p.label().to_owned(),
        CellValue::Text(t) => {
            // Text that would read as something else keeps its quote.
            match CellValue::parse_input(t) {
                Some(CellValue::Text(_)) if !t.starts_with('\'') => t.clone(),
                _ => format!("'{t}"),
            }
        }
    }
}

impl GridState {
    /// The copied cells on this sheet, outlined with a marquee.
    pub fn clip_range(&self) -> Option<CellRange> {
        self.clip
            .as_ref()
            .filter(|c| c.sheet == Some(self.sheet))
            .map(|c| c.source)
    }

    /// Every area copied on this sheet, each outlined with a marquee.
    pub fn clip_ranges(&self) -> Vec<CellRange> {
        let Some(clip) = self.clip.as_ref().filter(|c| c.sheet == Some(self.sheet)) else {
            return Vec::new();
        };
        let rest = clip.rest.iter().map(|(c, _)| c.source);
        std::iter::once(clip.source).chain(rest).collect()
    }

    /// The last copy or cut made in this window.
    pub fn clip(&self) -> Option<&Clip> {
        self.clip.as_ref()
    }

    /// Lets go of what was copied, when something else is on the clipboard.
    pub fn forget_copy(&mut self) {
        self.clip = None;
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
        if self.several_areas() {
            return self.copy_areas(cut);
        }
        Some(self.copy_range(self.selection(), cut))
    }

    /// Copies several areas, as Excel does: only when they close up into
    /// one block (see [`super::areas::copy_grid`]), which is what a paste
    /// brings, and never to cut them.
    fn copy_areas(&mut self, cut: bool) -> Option<String> {
        let mut areas = self.areas();
        let Some((rows, cols)) = super::areas::copy_grid(&areas).filter(|_| !cut) else {
            self.refuse(super::MULTIPLE_SELECTIONS);
            return None;
        };
        // How far into the block a line of the sheet lands.
        let landing = |spans: &[(u32, u32)], line: u32| -> u32 {
            let before = spans.iter().take_while(|(start, _)| *start < line);
            before.map(|(start, end)| end - start + 1).sum()
        };
        areas.sort_by_key(|a| (a.start.row, a.start.col));
        let mut pieces: Vec<(Clip, (u32, u32))> = Vec::new();
        for area in areas {
            self.copy_range(area, false);
            let at = (
                landing(&rows, area.start.row),
                landing(&cols, area.start.col),
            );
            pieces.extend(self.clip.take().map(|clip| (clip, at)));
        }
        // The text is the block's, up to the last row and column that
        // hold anything.
        let occupied = |of: &dyn Fn(&CellRef) -> u32| {
            let cells = pieces.iter().flat_map(|(c, _)| c.cells.iter());
            cells.map(|(at, _)| of(at)).max()
        };
        let lines = |spans: &[(u32, u32)], last: Option<u32>| -> Vec<u32> {
            let first = spans.first().map_or(0, |s| s.0);
            let last = last.unwrap_or(first);
            let all = spans.iter().flat_map(|(a, b)| *a..=(*b).min(last));
            all.collect()
        };
        let (rows, cols) = (
            lines(&rows, occupied(&|at| at.row)),
            lines(&cols, occupied(&|at| at.col)),
        );
        let shown = &*self;
        let text = delimited::write(
            rows.iter().map(|&row| {
                cols.iter()
                    .map(move |&col| shown.display(CellRef::new(row, col)).unwrap_or_default())
            }),
            '\t',
            "\n",
        );
        let mut pieces = pieces.into_iter();
        let (mut first, _) = pieces.next()?;
        first.text.clone_from(&text);
        first.rest = pieces.collect();
        self.clip = Some(first);
        Some(text)
    }

    /// What `cells` of `sheet`, each with its input, show now.
    fn results_of<'a>(
        &self,
        sheet: SheetId,
        cells: impl Iterator<Item = &'a (CellRef, String)> + Clone,
    ) -> Results {
        let book = &self.book;
        let values = cells
            .clone()
            .map(|(at, input)| {
                let value = book
                    .get(sheet, *at)
                    .map_or_else(|| input.clone(), value_as_input);
                (*at, value)
            })
            .collect();
        let shown = match book.calc_settings().automatic {
            true => Vec::new(),
            false => cells
                .clone()
                .filter(|(_, input)| input.starts_with('='))
                .filter_map(|(at, _)| Some((*at, book.get(sheet, *at)?.clone())))
                .collect(),
        };
        let untyped_values = cells
            .filter_map(|(at, _)| Some((*at, book.untyped_value(sheet, *at)?)))
            .collect();
        Results {
            values,
            shown,
            untyped_values,
        }
    }

    /// `clip` to paste now: where it is the copy last made here, the
    /// formulas copied that are still in their cells give what they show
    /// now and not what they showed when they were copied, which another
    /// calculation may have changed since. A cell changed since the copy
    /// is pasted as it was.
    fn with_results_now(&self, mut clip: Clip) -> Clip {
        if self.clip.as_ref().is_none_or(|c| c.id != clip.id) {
            return clip;
        }
        let rest = std::mem::take(&mut clip.rest);
        self.refresh_results(&mut clip);
        clip.rest = rest;
        for (area, _) in &mut clip.rest {
            self.refresh_results(area);
        }
        clip
    }

    fn refresh_results(&self, clip: &mut Clip) {
        let Some(sheet) = clip.sheet.filter(|s| self.book.contains_sheet(*s)) else {
            return;
        };
        if clip.turned {
            return;
        }
        let same = |(at, input): &&(CellRef, String)| {
            input.starts_with('=')
                && self
                    .book
                    .input(sheet, *at)
                    .is_some_and(|now| now.as_ref() == input.as_str())
        };
        let formulas: Vec<&(CellRef, String)> = clip.cells.iter().filter(same).collect();
        if formulas.is_empty() {
            return;
        }
        let now = self.results_of(sheet, formulas.iter().copied());
        let taken: HashSet<CellRef> = formulas.iter().map(|(at, _)| *at).collect();
        clip.values.retain(|(at, _)| !taken.contains(at));
        clip.values.extend(now.values);
        clip.shown.retain(|(at, _)| !taken.contains(at));
        clip.shown.extend(now.shown);
        clip.untyped_values.retain(|(at, _)| !taken.contains(at));
        clip.untyped_values.extend(now.untyped_values);
    }

    /// Copies (or cuts) `source`, returning the clipboard text.
    pub(super) fn copy_range(&mut self, source: CellRange, cut: bool) -> String {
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
        let shown = &*self;
        let text = delimited::write(
            (source.start.row..=last_row).map(|row| {
                (source.start.col..=last_col)
                    .map(move |col| shown.display(CellRef::new(row, col)).unwrap_or_default())
            }),
            '\t',
            "\n",
        );
        let Results {
            values,
            shown,
            untyped_values,
        } = self.results_of(sheet, cells.iter());
        let col_widths = (source.start.col..=last_col)
            .map(|col| (col, book.col_width_setting(sheet, col)))
            .collect();
        let merges = self.merges_inside(source);
        let untyped = cells
            .iter()
            .filter_map(|(at, _)| Some((*at, book.untyped_input(sheet, *at)?)))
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
            shown,
            formats: Some(book.copied_formats(sheet, source)),
            col_widths,
            merges,
            verbatim: cut,
            turned: false,
            cut,
            follow: true,
            text: text.clone(),
            validations: book.validations_in(sheet, source),
            untyped,
            untyped_values,
            kept,
            notes: book.notes_in(sheet, source),
            sparklines: book.sparkline_groups_in(sheet, source),
            sheet_name: book.sheet_name(sheet).to_owned(),
            links: book.links_in(sheet, source),
            rest: Vec::new(),
        });
        text
    }

    /// Whether dropping the selection `to` (its top-left corner) would
    /// replace what cells there hold: Excel asks first. The cells a move
    /// takes along are not replaced.
    pub fn drop_replaces(&self, to: CellRef, copy: bool) -> bool {
        let source = self.selection();
        if self.editor.is_some() || to == source.start {
            return false;
        }
        let end = to.offset(i64::from(source.rows()) - 1, i64::from(source.cols()) - 1);
        let landing = CellRange::new(to, end);
        let held = self.book.inputs_in(self.sheet, landing);
        held.into_iter().any(|(at, _)| copy || !source.contains(at))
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
        self.select_alone(to);
        let result = self.try_paste_from(clip, None, &PasteSpecial::default());
        self.clip = saved;
        result
    }

    /// Cuts `block` and pastes it at `to`, with everything a cut carries
    /// but leaving references to its cells, and those in it, as they are
    /// (the caller rewrites them), tables to the caller and the clipboard
    /// as it was.
    pub(super) fn move_block(&mut self, block: CellRange, to: CellRef) -> Result<(), MergeError> {
        let saved = self.clip.take();
        self.copy_range(block, true);
        let clip = self.clip.take().map(|mut c| {
            c.follow = false;
            c
        });
        self.select_alone(to);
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
        // Steps made over several areas are kept whole, as parts, and so is
        // a renaming: it takes back the texts there were before it, which a
        // step before it may have written.
        let whole = |step: &Change| !step.parts.is_empty() || step.renamed.is_some();
        if steps.iter().any(whole) {
            let view = steps[0].view.clone();
            self.undo.push(Change {
                parts: steps,
                ..Change::at(view)
            });
            return;
        }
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
                    first.formats = match (first.formats, step.formats) {
                        (Some(was), Some(later)) => Some(was.then(later)),
                        (was, later) => was.or(later),
                    };
                    first.validation = first.validation.or(step.validation);
                    first.links = first.links.or(step.links);
                    first.book_links = first.book_links.or(step.book_links);
                    first.notes = first.notes.or(step.notes);
                    first.sparklines = first.sparklines.or(step.sparklines);
                    first.drawings = first.drawings.or(step.drawings);
                    first.size = first.size.or(step.size);
                    first.data_tables = first.data_tables.or(step.data_tables);
                    for (sheet, had) in step.rules {
                        if !first.rules.iter().any(|(s, _)| *s == sheet) {
                            first.rules.push((sheet, had));
                        }
                    }
                    for (sheet, had) in step.watches {
                        if !first.watches.iter().any(|(s, _)| *s == sheet) {
                            first.watches.push((sheet, had));
                        }
                    }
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
        let clip = clip.map(|clip| self.with_results_now(clip));
        self.paste_clip(clip, text, special)
    }

    fn paste_clip(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<(), MergeError> {
        // A copy is pasted on every sheet of a group, as in Excel; cut
        // cells can only move to one place.
        if self.editor.is_none() && !clip.as_ref().is_some_and(|c| c.cut) {
            let mut result = Ok(());
            let each = |s: &mut Self| {
                result = s.paste_clip(clip.clone(), text, special);
                result.is_ok()
            };
            if self.over_group_while(each) {
                return result;
            }
        }
        if self.editor.is_none() && self.spreads() {
            return self.paste_onto_areas(clip, text, special);
        }
        if self.editor.is_none()
            && let Some(clip) = clip.as_ref().filter(|c| !c.rest.is_empty())
        {
            return self.paste_areas(clip.clone(), special);
        }
        if let Some(dest) = self.paste_from(clip, text, special)? {
            self.after_table_paste(dest);
        }
        Ok(())
    }

    /// Whether the sheet `clip` was copied from is still in the book.
    pub fn has_source(&self, clip: &Clip) -> bool {
        clip.sheet.is_some_and(|s| self.book.contains_sheet(s))
    }

    /// Pastes `items` from the selection's first cell down, each under
    /// the one before, as one undoable step. Nothing is pasted when one
    /// of them cannot be, or would go past the last row.
    pub fn paste_items(&mut self, items: Vec<PasteItem>) -> Result<(), MergeError> {
        if items.is_empty() || !self.commit() {
            return Ok(());
        }
        let first = self.selection().start;
        let mut result = Ok(());
        self.one_step(|s| {
            let mut row = first.row;
            for item in items {
                if row >= MAX_ROWS {
                    s.refuse(PASTE_SIZES_DIFFER);
                    return false;
                }
                s.select(CellRef::new(row, first.col), false);
                match item {
                    PasteItem::Cells(clip) => {
                        result = s.try_paste_from(Some(*clip), None, &PasteSpecial::default());
                        if result.is_err() {
                            return false;
                        }
                        row = s.selection().end.row + 1;
                    }
                    PasteItem::Drawing(..) | PasteItem::Picture(..) => {
                        s.select_drawing(None);
                        let pasted = match item {
                            PasteItem::Drawing(copied, here) => s.paste_drawing(&copied, here),
                            PasteItem::Picture(picture, size) => {
                                s.insert_picture_sized(picture, size)
                            }
                            PasteItem::Cells(_) => false,
                        };
                        if !pasted {
                            return false;
                        }
                        let to = s.selected_drawing().and_then(|d| match d.anchor {
                            Anchor::TwoCell { to, .. } => Some(to.row),
                            _ => None,
                        });
                        row = to.unwrap_or(row) + 1;
                        s.select_drawing(None);
                    }
                }
            }
            true
        });
        result
    }

    /// Pastes onto several areas, as one undoable step: each takes the
    /// copy as it would alone. As in Excel, every area has to be one row
    /// or a whole number of copies high, and one column or a whole number
    /// wide; a cut, or a copy of several areas, is not pasted so.
    fn paste_onto_areas(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<(), MergeError> {
        let clip = match (clip, text) {
            (Some(clip), _) => clip,
            (None, Some(text)) => Clip::from_text(text),
            (None, None) => return Ok(()),
        };
        if clip.cut || !clip.rest.is_empty() {
            self.refuse(super::MULTIPLE_SELECTIONS);
            return Ok(());
        }
        let (rows, cols) = if special.transpose {
            (clip.source.cols(), clip.source.rows())
        } else {
            (clip.source.rows(), clip.source.cols())
        };
        let areas = self.areas();
        let fits = |a: &CellRange| {
            (a.rows() == 1 || a.rows().is_multiple_of(rows))
                && (a.cols() == 1 || a.cols().is_multiple_of(cols))
        };
        let lines = matches!(special.what, PasteWhat::ColumnWidths);
        if !lines && !areas.iter().all(fits) {
            self.refuse(PASTE_SIZES_DIFFER);
            return Ok(());
        }
        let mut result = Ok(());
        self.over_these(areas, |s| {
            result = s.paste_clip(Some(clip.clone()), None, special);
            result.is_ok()
        });
        result
    }

    /// Pastes a copy of several areas at the selection's first cell, as
    /// one undoable step: the areas closed up into one block, each with
    /// everything a paste of it alone brings.
    fn paste_areas(&mut self, mut clip: Clip, special: &PasteSpecial) -> Result<(), MergeError> {
        if !self.commit() {
            return Ok(());
        }
        let target = match self.selection() {
            s if self.selection_is_cell() => CellRange::single(s.start),
            s => s,
        };
        let start = target.start;
        let rest = std::mem::take(&mut clip.rest);
        // Each piece with where it lands in the block and its size there.
        let pieces: Vec<_> = std::iter::once((clip, (0, 0)))
            .chain(rest)
            .map(|(piece, (down, right))| {
                let (rows, cols) = (piece.source.rows(), piece.source.cols());
                if special.transpose {
                    (piece, (right, down), (cols, rows))
                } else {
                    (piece, (down, right), (rows, cols))
                }
            })
            .collect();
        // The block the areas close up into, which the selection takes
        // as many times as a copy of one block of its size.
        let size = pieces
            .iter()
            .fold((0, 0), |(rows, cols), (_, (down, right), (high, wide))| {
                (rows.max(down + high), cols.max(right + wide))
            });
        let cells: u64 = pieces.iter().map(|(p, ..)| p.cells.len() as u64).sum();
        let (tile_rows, tile_cols) = Self::tiles(target, size)
            .filter(|(down, across)| {
                u64::from(*down) * u64::from(*across) * cells.max(1) <= MAX_TILED_EDITS
            })
            .unwrap_or((1, 1));
        let tiles = (0..tile_rows).flat_map(|r| (0..tile_cols).map(move |c| (r, c)));
        let mut block: Option<CellRange> = None;
        let mut result = Ok(());
        let done = self.one_step(|s| {
            let refusals = s.refusal_count();
            for (tile_row, tile_col) in tiles {
                for (piece, (down, right), _) in &pieces {
                    // An area that would land past the sheet's end is left
                    // out.
                    let at = CellRef::new(
                        start.row + tile_row * size.0 + down,
                        start.col + tile_col * size.1 + right,
                    );
                    if at.row >= MAX_ROWS || at.col >= MAX_COLS {
                        continue;
                    }
                    s.drop_areas();
                    (s.anchor, s.extent, s.active) = (at, at, at);
                    match s.paste_from(Some(piece.clone()), None, special) {
                        Ok(Some(dest)) => s.after_table_paste(dest),
                        Ok(None) => {}
                        Err(e) => result = Err(e),
                    }
                    if result.is_err() || s.refusal_count() != refusals {
                        return false;
                    }
                    let pasted = s.selection();
                    block = Some(block.map_or(pasted, |b| b.union(&pasted)));
                }
            }
            true
        });
        if done && let Some(block) = block {
            self.select_pasted(block);
        }
        result
    }

    /// [`GridState::try_paste_from`], leaving tables as they are. Returns
    /// where the cells' inputs landed, when they did.
    pub(super) fn paste_from(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<Option<CellRange>, MergeError> {
        if let Some(editor) = &mut self.editor {
            if let Some(text) = text {
                let text = text.strip_suffix('\n').unwrap_or(text);
                let text = text.strip_suffix('\r').unwrap_or(text);
                editor.buffer.paste(&text.replace("\r\n", "\n"));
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
        if special.what == PasteWhat::Formats {
            self.paste_formats(&clip)?;
            return Ok(None);
        }
        if special.what == PasteWhat::Notes {
            self.paste_notes(&clip, special.skip_blanks);
            return Ok(None);
        }

        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        let (dest, (tile_rows, tile_cols)) = self.paste_area(&clip);
        let start = dest.start;
        let sheet = self.sheet;
        // A cut moves a data table whole, with the values and formulas
        // beside it, and not onto another's results.
        let cut_from = clip.sheet.filter(|_| clip.cut && special.what.inputs());
        if let Some(from) = cut_from
            && let Err(e) = self
                .book
                .check_data_table_move(from, clip.source, sheet, dest.start)
        {
            self.refuse(e.message());
            return Ok(None);
        }
        let merges = if special.what.merges() {
            self.pasted_merges(&clip, dest, (tile_rows, tile_cols))?
        } else {
            None
        };
        let mut origins = Vec::new();
        for tile_row in 0..tile_rows {
            for tile_col in 0..tile_cols {
                origins.push(start.offset(i64::from(tile_row * rows), i64::from(tile_col * cols)));
            }
        }

        // Order matters: later edits to the same cell win.
        let mut edits: Vec<(SheetId, CellRef, CellInput)> = Vec::new();
        let moving = clip.cut && clip.sheet.is_some();
        let columns = if moving && clip.follow {
            self.moved_columns(&clip, dest)
        } else {
            Vec::new()
        };
        if moving && special.what.inputs() {
            if clip.follow {
                edits.extend(self.moved_reference_edits(&clip, dest));
            }
            edits.extend(clip.cells.iter().map(|(at, _)| {
                let sheet = clip.sheet.expect("moving");
                (sheet, *at, CellInput::Typed(String::new()))
            }));
        }
        if special.what.inputs() {
            edits.extend(self.pasted_inputs(&clip, &origins, dest, special));
        }
        // Rich text keeps its runs, unless only values are pasted or the
        // paste computes with them. A picture is a value, and so is a
        // number's every digit.
        let rich: Vec<(SheetId, CellRef, zcel_core::CellInput)> =
            if special.what.inputs() && special.operation == Operation::None {
                let untyped = match special.what.values() {
                    true => &clip.untyped_values,
                    false => &clip.untyped,
                };
                origins
                    .iter()
                    .flat_map(|origin| {
                        untyped.iter().filter_map(move |(from, input)| {
                            let row = origin.row + (from.row - clip.source.start.row);
                            let col = origin.col + (from.col - clip.source.start.col);
                            (row < MAX_ROWS && col < MAX_COLS).then(|| {
                                let to = CellRef::new(row, col);
                                (sheet, to, input.clone())
                            })
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };

        let (before, undo_len) = (ValidationStep::capture(self), self.undo.len());
        let paints = clip.formats.as_ref().zip(special.what.paints(clip.cut));
        let layers = (merges.is_some() || paints.is_some())
            .then(|| FormatLayers::capture(&self.book, sheet));
        if let Some(merges) = merges {
            self.book.set_merges(sheet, merges);
        }
        let mut brings_styles = false;
        if let Some((formats, options)) = paints {
            self.book.paint_copied(formats, sheet, dest, options)?;
            brings_styles = options.styles;
        }
        let refusals = self.refusal_count();
        if cut_from == Some(sheet) {
            let before = super::data_tables::DataTablesStep::capture(&self.book, sheet);
            if self.book.move_data_tables(sheet, clip.source, dest.start) {
                self.moving_data_tables = Some(before);
            }
        }
        if special.operation == Operation::None {
            self.place_inputs_with(edits, layers);
        } else {
            self.apply_inputs_with(edits, layers);
        }
        // No step was pushed to carry the tables' move: it is put back.
        if let Some(before) = self.moving_data_tables.take() {
            before.restore(&mut self.book);
        }
        let landed = special.what.inputs() && self.refusal_count() == refusals;
        if brings_styles
            && self.refusal_count() == refusals
            && let Some(names) = self.bring_named_styles(&clip)
            && let Some(change) = self.undo.last_mut()
        {
            change.formats = Some(match change.formats.take() {
                Some(was) => was.then(names),
                None => names,
            });
        }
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
        if moving && clip.follow && landed {
            // Conditional formats go with the cells, and those that read
            // them go on reading them.
            let rules = self.book.move_conditional_formats(
                clip.sheet.expect("moving"),
                clip.source,
                sheet,
                dest,
            );
            if !rules.is_empty()
                && let Some(change) = self.undo.last_mut()
            {
                change.rules = rules;
            }
            self.set_columns_in_last_step(columns, undo_len);
            for (name, scope, definition) in self.moved_names(&clip, dest) {
                // Moved references always make a valid definition.
                let _ = self.define_name(&name, scope, &definition);
            }
            self.merge_changes_since(undo_len);
        }
        self.select_pasted(dest);
        if clip.cut {
            self.clip = None;
        }
        Ok(landed.then_some(dest))
    }

    /// The cells a paste of `clip` fills, and how many times the copy goes
    /// down and across them.
    fn paste_area(&self, clip: &Clip) -> (CellRange, (u32, u32)) {
        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        // A merged cell is one cell to paste into, not a block to tile.
        let target = match self.selection() {
            s if self.selection_is_cell() => CellRange::single(s.start),
            s => s,
        };
        let tiles = Self::tiles(target, (rows, cols));
        let small = tiles.is_some_and(|(down, across)| {
            u64::from(down) * u64::from(across) * (clip.cells.len() as u64).max(1)
                <= MAX_TILED_EDITS
        });
        let tiles = tiles.filter(|_| small && !clip.cut).unwrap_or((1, 1));
        let end = target
            .start
            .offset(i64::from(rows * tiles.0) - 1, i64::from(cols * tiles.1) - 1);
        (CellRange::new(target.start, end), tiles)
    }

    /// How many times a copy of `size` rows and columns goes down and
    /// across `target`, as Excel has it: along each way the cells
    /// selected are a whole number of copies, or one row or column,
    /// which takes one copy. `None` when either way is neither: the
    /// copy is then pasted once.
    fn tiles(target: CellRange, (rows, cols): (u32, u32)) -> Option<(u32, u32)> {
        let along = |selected: u32, copied: u32| {
            (selected == 1 || selected.is_multiple_of(copied)).then(|| (selected / copied).max(1))
        };
        Some((along(target.rows(), rows)?, along(target.cols(), cols)?))
    }

    /// How far each tile of a paste lands from the copied cells.
    fn tile_offsets(clip: &Clip, dest: CellRange, tiles: (u32, u32)) -> Vec<(i64, i64)> {
        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        let by = |to: u32, from: u32, tile: u32, n: u32| {
            i64::from(to) + i64::from(tile) * i64::from(n) - i64::from(from)
        };
        (0..tiles.0)
            .flat_map(|r| (0..tiles.1).map(move |c| (r, c)))
            .map(|(r, c)| {
                (
                    by(dest.start.row, clip.source.start.row, r, rows),
                    by(dest.start.col, clip.source.start.col, c, cols),
                )
            })
            .collect()
    }

    /// Paste Special > Comments and Notes, as one undoable step.
    fn paste_notes(&mut self, clip: &Clip, skip_blanks: bool) {
        let (dest, tiles) = self.paste_area(clip);
        let offsets = Self::tile_offsets(clip, dest, tiles);
        let (before, undo_len) = (NoteStep::capture(self), self.undo.len());
        self.book
            .paste_notes(self.sheet, dest, &clip.notes, &offsets, skip_blanks, true);
        self.record_notes(before, undo_len);
        self.select_pasted(dest);
    }

    /// Paste Special > Paste Link: formulas reading the copied cells, as
    /// one undoable step.
    pub fn paste_link(&mut self, clip: &Clip) {
        let Some(from) = clip.sheet.filter(|s| self.book.contains_sheet(*s)) else {
            return;
        };
        if clip.cut || !self.commit() {
            return;
        }
        // Excel links one area to one area.
        if !clip.rest.is_empty() && !self.areas.spreading() {
            self.refuse(super::MULTIPLE_SELECTIONS);
            return;
        }
        if self.over_areas(|s| s.paste_link(clip)) {
            return;
        }
        let (dest, _) = self.paste_area(clip);
        if u64::from(dest.rows()) * u64::from(dest.cols()) > MAX_TILED_EDITS {
            self.refuse("That is too many cells to link");
            return;
        }
        let sheet = self.sheet;
        let prefix = if from == sheet {
            String::new()
        } else {
            format!("{}!", quote_sheet_name(self.book.sheet_name(from)))
        };
        let source = clip.source;
        let mut edits = Vec::new();
        for row in dest.start.row..=dest.end.row {
            for col in dest.start.col..=dest.end.col {
                // Every cell of a larger selection reads one cell copied;
                // a block is read on past its end, as Excel has it.
                let read = if source.is_single() {
                    absolute_range(source)
                } else {
                    let row = source.start.row + (row - dest.start.row);
                    let col = source.start.col + (col - dest.start.col);
                    if row >= MAX_ROWS || col >= MAX_COLS {
                        continue;
                    }
                    CellRef::new(row, col).to_string()
                };
                let to = CellRef::new(row, col);
                edits.push((sheet, to, CellInput::Typed(format!("={prefix}{read}"))));
            }
        }
        let refusals = self.refusal_count();
        self.apply_inputs_with(edits, None);
        if self.refusal_count() == refusals {
            self.select_pasted(dest);
            self.after_table_paste(dest);
        }
    }

    /// The notes and sparklines a paste brings, as part of its step (the
    /// one pushed since the stack was `undo_len` long). As in Excel, the
    /// notes in the pasted area go, unless blanks are skipped and nothing
    /// lands on them, and so do its sparklines; a cut moves the notes and
    /// sparklines of its cells and their watches, and sparklines and
    /// charts anywhere reading them follow.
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
                let watches = self.watches_as_they_are();
                self.book.move_watches(from, clip.source, sheet, dest.start);
                self.record_watches_since(watches, undo_len);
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
                if from.is_some() && special.what != PasteWhat::Sorted {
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
        let shown: HashMap<CellRef, &CellValue> =
            clip.shown.iter().map(|(at, v)| (*at, v)).collect();
        // Text from another program is read by the cell it lands in; cells
        // copied bring what they hold.
        let from_text = clip.sheet.is_none() && clip.formats.is_none();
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
                        if special.operation != Operation::None {
                            // A blank counts as nothing to the operation.
                            if !special.skip_blanks
                                && let Some(input) = self.combined(to, "", special.operation)
                            {
                                edits.push((sheet, to, self.combined_input(to, input)));
                            }
                            continue;
                        }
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
                    if let Some(k) = kept.get(&from) {
                        if special.operation != Operation::None {
                            continue;
                        }
                        let k = if !clip.verbatim {
                            k.copied(dr, dc)
                        } else if clip.cut && clip.sheet.is_some() {
                            let text = if clip.follow {
                                let moved = self.moved_formula(clip, input, dest);
                                moved.strip_prefix('=').unwrap_or(&moved).to_owned()
                            } else {
                                k.formula.clone()
                            };
                            k.moved(text, dr, dc)
                        } else {
                            (*k).clone()
                        };
                        edits.push((sheet, to, CellInput::Kept(k)));
                        continue;
                    }
                    let input = match input.strip_prefix('=') {
                        Some(src) if !clip.verbatim && !special.what.values() => {
                            let text = if clip.turned {
                                let was = from.transposed(clip.source.start);
                                transpose_references(src, was, to)
                            } else {
                                shift_references(src, dr, dc)
                            };
                            format!("={text}")
                        }
                        Some(_) if clip.cut && clip.sheet.is_some() && clip.follow => {
                            self.moved_formula(clip, input, dest)
                        }
                        _ => (*input).to_owned(),
                    };
                    let input = match special.operation {
                        Operation::None if from_text => self.book.placed_into(sheet, to, &input),
                        Operation::None => {
                            let value = shown.get(&from).copied();
                            self.book.copied_input(input, value)
                        }
                        op => match self.combined(to, &input, op) {
                            Some(input) => self.combined_input(to, input),
                            None => continue,
                        },
                    };
                    edits.push((sheet, to, input));
                }
            }
        }
        edits
    }

    /// What an operation made of the cell at `at`, to write there. Under
    /// manual calculation Excel leaves a formula there its value until it
    /// is calculated, and shows 0 where there was none.
    fn combined_input(&self, at: CellRef, input: String) -> CellInput {
        let there = self.book.get(self.sheet, at);
        let there = there.filter(|_| self.book.is_formula(self.sheet, at));
        self.book
            .copied_input(input, Some(there.unwrap_or(&CellValue::Number(0.))))
    }

    /// What a pasted input combined by `op` with what the cell holds
    /// makes of the cell, as Excel has it: numbers compute, a formula on
    /// either side makes a formula, a blank counts as 0. `None` leaves the
    /// cell as it is: text and logical values on either side do, and
    /// nothing pasted on nothing.
    fn combined(&self, at: CellRef, pasted: &str, op: Operation) -> Option<String> {
        enum Operand {
            Number(f64),
            Formula(String),
        }
        let operand = |input: &str| match input.strip_prefix('=') {
            Some(body) => Some(Operand::Formula(format!("({body})"))),
            None if input.is_empty() => Some(Operand::Number(0.)),
            None => match CellValue::parse_input_in(input, self.book.date_system()) {
                Some((CellValue::Number(n), _)) => Some(Operand::Number(n)),
                _ => None,
            },
        };
        let here = self.book.input(self.sheet, at).unwrap_or_default();
        if here.is_empty() && pasted.is_empty() {
            return None;
        }
        let text = |o: Operand| match o {
            Operand::Number(n) => zcel_core::fill::number_input(n),
            Operand::Formula(f) => f,
        };
        Some(match (operand(&here)?, operand(pasted)?) {
            (Operand::Number(a), Operand::Number(b)) => {
                let n = op.apply(a, b);
                if n.is_finite() {
                    zcel_core::fill::number_input(n)
                } else if op == Operation::Divide && b == 0. {
                    CellError::Div0.to_string()
                } else {
                    CellError::Num.to_string()
                }
            }
            (a, b) => format!("={}{}{}", text(a), op.symbol(), text(b)),
        })
    }

    /// Paste Special > Formats: what the Format Painter paints, over the
    /// selection, as one undoable step.
    fn paste_formats(&mut self, clip: &Clip) -> Result<(), MergeError> {
        let Some(formats) = &clip.formats else {
            return Ok(());
        };
        let (sheet, view) = (self.sheet, self.view());
        let dest = painted_range(clip.source, self.selection());
        let previous = FormatLayers::capture(&self.book, sheet);
        self.book
            .paint_copied(formats, sheet, dest, PaintOptions::ALL)?;
        let mut step = FormatStep::Layers(previous);
        if let Some(names) = self.bring_named_styles(clip) {
            step = step.then(names);
        }
        self.revision += 1;
        self.push_change(Change {
            formats: Some(step),
            ..Change::at(view)
        });
        self.select_pasted(dest);
        Ok(())
    }

    /// Cells of another book bring their named styles with them. Where
    /// this one has a style of the name, it stays as it is and the cells
    /// keep the look they had, as in Excel. Returns what takes those that
    /// came away again, if any did.
    fn bring_named_styles(&mut self, clip: &Clip) -> Option<FormatStep> {
        let formats = clip.formats.as_ref().filter(|_| clip.sheet.is_none())?;
        let was = self.book.styles_snapshot();
        let had = self.book.named_styles().len();
        for style in formats.named_styles() {
            self.book.add_named_style(style);
        }
        (self.book.named_styles().len() > had).then_some(FormatStep::Names(was))
    }

    /// Selects the cells a paste filled.
    fn select_pasted(&mut self, dest: CellRange) {
        self.anchor = dest.start;
        self.active = dest.start;
        self.extent = dest.end;
        self.tab_origin = None;
        self.scroll_into_view(dest.start);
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
            before.push((col, self.book.col_width_setting(self.sheet, col)));
            self.book.put_col_width(self.sheet, col, width);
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
                let on_dest = |prefix: Option<&str>| match prefix {
                    None => sheet == dest_sheet,
                    Some(name) => self.book.sheet_by_name(name) == Some(dest_sheet),
                };
                let moved = move_references_onto(
                    body,
                    &on_source,
                    clip.source,
                    delta,
                    dest_prefix,
                    None,
                    &on_dest,
                    dest,
                );
                if moved != body {
                    let input = self.book.rewritten_input(sheet, at, format!("={moved}"));
                    edits.push((sheet, at, input));
                }
            }
        }
        edits
    }

    /// The formulas tables have for their columns, following the cells cut
    /// as their cells do, for [`GridState::set_columns_in_last_step`].
    fn moved_columns(&self, clip: &Clip, dest: CellRange) -> Vec<(usize, usize, Option<String>)> {
        let Some(source_sheet) = clip.sheet else {
            return Vec::new();
        };
        let delta = (
            i64::from(dest.start.row) - i64::from(clip.source.start.row),
            i64::from(dest.start.col) - i64::from(clip.source.start.col),
        );
        let (book, dest_sheet) = (&self.book, self.sheet);
        book.plan_moved_columns(|src, sheet| {
            let on = |this: SheetId| {
                move |prefix: Option<&str>| match prefix {
                    None => sheet == this,
                    Some(name) => book.sheet_by_name(name) == Some(this),
                }
            };
            let dest_prefix = (dest_sheet != sheet).then(|| book.sheet_name(dest_sheet));
            move_references_onto(
                src,
                &on(source_sheet),
                clip.source,
                delta,
                dest_prefix,
                None,
                &on(dest_sheet),
                dest,
            )
        })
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
        // What it read of the cells it lands among is pasted over.
        let on_dest = |prefix: Option<&str>| match prefix {
            None => self.sheet == source_sheet,
            Some(name) => self.book.sheet_by_name(name) == Some(self.sheet),
        };
        let moved = move_references_onto(
            body,
            &on_source,
            clip.source,
            delta,
            None,
            stay,
            &on_dest,
            dest,
        );
        format!("={moved}")
    }

    /// The names a cut and paste changes, as Excel leaves them: those of
    /// the cut cells follow, and those of the cells pasted over become
    /// `#REF!`.
    fn moved_names(&self, clip: &Clip, dest: CellRange) -> Vec<(String, Option<SheetId>, String)> {
        let Some(source_sheet) = clip.sheet else {
            return Vec::new();
        };
        let delta = (
            i64::from(dest.start.row) - i64::from(clip.source.start.row),
            i64::from(dest.start.col) - i64::from(clip.source.start.col),
        );
        let named = |sheet: SheetId| {
            move |prefix: Option<&str>| {
                prefix.is_some_and(|name| self.book.sheet_by_name(name) == Some(sheet))
            }
        };
        let (on_source, on_dest) = (named(source_sheet), named(self.sheet));
        let dest_name = self.book.sheet_name(self.sheet);
        // A relative name reads cells by their place from the cell using
        // it, not the cells cut: Excel leaves it.
        let names = self.book.names().iter().filter(|n| {
            !n.is_opaque() && !zcel_core::formula::has_relative_references(n.formula())
        });
        names
            .filter_map(|n| {
                let moved = move_references_onto(
                    n.formula(),
                    &on_source,
                    clip.source,
                    delta,
                    Some(dest_name),
                    None,
                    &on_dest,
                    dest,
                );
                (moved != n.formula()).then(|| (n.name().to_owned(), n.scope(), moved))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FontToggle;
    use zcel_core::{Axis, Book, NumberFormat, StylePatch};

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

    fn saved_and_loaded(s: &GridState) -> Book {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Book.xlsx");
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let loaded = zcel_io::load(&path).unwrap();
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
        let again = saved_and_loaded(&s);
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
        let again = saved_and_loaded(&s);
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
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Book.xlsx");
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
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
    fn cells_bring_their_styles_to_another_book() {
        use zcel_core::{Book, CellStyle, Color, NamedStyle};
        let mut from = GridState::new(Book::new());
        let look = CellStyle {
            fill: Some(Color::rgb(0x112233)),
            ..CellStyle::default()
        };
        let mine = NamedStyle::new("Mine", look, NumberFormat::general());
        from.change_cell_style(None, mine.clone());
        from.apply_cell_style(Some(&mine));
        from.copy(false);
        let clip = from.clip().unwrap().clone().foreign();
        let mut to = GridState::new(Book::new());
        let special = PasteSpecial::default();
        to.try_paste_from(Some(clip.clone()), None, &special)
            .unwrap();
        assert_eq!(to.active_cell_style(), Some(mine.name));
        assert_eq!(to.book.named_style("mine"), Some(mine.clone()));
        // It goes with them when the paste is undone, and comes back; so it
        // does when formats alone are pasted.
        let formats = PasteSpecial::formats();
        for paste in [&special, &formats] {
            let mut to = GridState::new(Book::new());
            let steps = to.undo_len();
            to.try_paste_from(Some(clip.clone()), None, paste).unwrap();
            assert_eq!(to.undo_len(), steps + 1);
            to.undo();
            assert_eq!(to.book.named_styles(), []);
            assert_ne!(to.active_cell_style(), Some(mine.name));
            to.redo();
            assert_eq!(to.active_cell_style(), Some(mine.name));
            assert_eq!(to.book.named_style("mine"), Some(mine.clone()));
            to.undo();
            assert_eq!(to.book.named_styles(), []);
        }
        // A style of that name is left, and the cells keep their look.
        let other = NamedStyle::new("Mine", CellStyle::default(), NumberFormat::general());
        let mut to = GridState::new(Book::new());
        to.change_cell_style(None, other.clone());
        to.try_paste_from(Some(clip), None, &special).unwrap();
        assert_eq!(to.book.named_style("Mine"), Some(other));
        let is = to.book.style_at(to.sheet(), to.active());
        assert_eq!(is.fill, look.fill);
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

    /// A date typed in a workbook from 1904 is its serial there.
    #[test]
    fn a_date_is_added_in_the_book_s_date_system() {
        let mut s = state();
        s.book.set_date_system(zcel_core::DateSystem::From1904);
        s.set_cell(at("A1"), "3/4/2024").unwrap();
        s.set_cell(at("C1"), "1").unwrap();
        s.select(at("A1"), false);
        s.copy(false).unwrap();
        let clip = s.clip().cloned();
        s.select(at("C1"), false);
        let special = PasteSpecial {
            operation: Operation::Add,
            ..PasteSpecial::default()
        };
        s.try_paste_from(clip, None, &special).unwrap();
        assert_eq!(s.value(at("C1")), Some(&CellValue::Number(43_894.)));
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

    /// A1:B2 to copy and D5:E6 to paste on, each with every kind of thing
    /// a cell can have.
    fn dressed() -> GridState {
        use zcel_core::conditional::Rule;
        use zcel_core::{Border, Color, ConditionalRule, DataValidation, Side};
        let mut s = state();
        for (cell, input) in [
            ("A1", "1.5"),
            ("B1", "=A1*2"),
            ("A2", "txt"),
            ("D5", "9"),
            ("E6", "8"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        let range = |s: &str| {
            let (a, b) = s.split_once(':').unwrap();
            CellRange::new(at(a), at(b))
        };
        let sheet = s.sheet;
        let line = Some(Border::thin());
        let none = StylePatch::default;
        let bold = StylePatch {
            bold: Some(true),
            ..none()
        };
        let italic = StylePatch {
            italic: Some(true),
            ..none()
        };
        let red = StylePatch {
            fill: Some(Some(Color::rgb(0xFF0000))),
            ..none()
        };
        for (cells, patch) in [
            ("A1:A1", bold),
            ("B2:B2", red),
            ("A2:B2", none().with_border(&[Side::Bottom], line)),
            ("D5:D5", italic),
            ("D5:D6", none().with_border(&[Side::Left], line)),
        ] {
            s.book.set_style(sheet, range(cells), patch);
        }
        s.book
            .set_format(sheet, range("A1:A1"), NumberFormat::new("0.00"));
        for (cell, text) in [("A1", "src"), ("E6", "dst")] {
            s.book
                .set_note(sheet, at(cell), Some(Note::new(text, None)));
        }
        for (cell, item) in [("B1", "1"), ("D6", "3")] {
            s.book
                .set_validation(
                    sheet,
                    &[CellRange::single(at(cell))],
                    at(cell),
                    DataValidation::list(&[item]),
                )
                .unwrap();
        }
        for cells in ["A1:B1", "D5:E6"] {
            let rule = Rule::Expression("1=1".into());
            s.book
                .add_conditional_rule(
                    sheet,
                    ConditionalRule::new(vec![range(cells)], rule, StylePatch::default()),
                )
                .unwrap();
        }
        s
    }

    /// What D5, E5, D6 and E6 have: input, number format, bold, italic,
    /// filled, own borders, note, validation and how many conditional
    /// formats.
    fn described(s: &GridState) -> Vec<String> {
        ["D5", "E5", "D6", "E6"]
            .iter()
            .map(|cell| {
                let cell = at(cell);
                let style = s.style_at(cell);
                let mut out = s.input(cell).unwrap_or_default().into_owned();
                if let Some(f) = s.format_at(cell) {
                    out += &format!(" {}", f.code());
                }
                for (has, mark) in [
                    (style.bold, " b"),
                    (style.italic, " i"),
                    (style.fill.is_some(), " fill"),
                    (style.borders.left.is_some(), " L"),
                    (style.borders.bottom.is_some(), " B"),
                ] {
                    if has {
                        out += mark;
                    }
                }
                if let Some(n) = s.note_at(cell) {
                    out += &format!(" {}", n.text);
                }
                if let Some(v) = s.book.validation_at(s.sheet, cell) {
                    out += &format!(" dv{}", v.validation().formula1.trim_matches('"'));
                }
                let rules = s.book.conditional_rules(s.sheet);
                let cf = rules.iter().filter(|r| r.contains(cell)).count();
                out + &format!(" cf{cf}")
            })
            .collect()
    }

    /// What Excel's `Range.PasteSpecial` gave for the same cells, each
    /// kind undone as one step.
    #[test]
    fn paste_special_gives_the_cells_excels_does() {
        let paste = |what, transpose| PasteSpecial {
            what,
            transpose,
            ..PasteSpecial::default()
        };
        let all = [
            "1.5 0.00 b src cf1",
            "=D5*2 dv1 cf1",
            "txt B cf0",
            " fill B cf0",
        ];
        for (special, expected) in [
            (paste(PasteWhat::All, false), all),
            (paste(PasteWhat::SourceTheme, false), all),
            (
                paste(PasteWhat::Formats, false),
                ["9 0.00 b cf1", " cf1", " B dv3 cf0", "8 fill B dst cf0"],
            ),
            (
                paste(PasteWhat::Notes, false),
                ["9 i L src cf1", " cf1", " L dv3 cf1", "8 cf1"],
            ),
            (
                PasteSpecial {
                    skip_blanks: true,
                    ..paste(PasteWhat::Notes, true)
                },
                ["9 i L src cf1", " cf1", " L dv3 cf1", "8 dst cf1"],
            ),
            (
                paste(PasteWhat::ExceptBorders, false),
                [
                    "1.5 0.00 b L src cf1",
                    "=D5*2 dv1 cf1",
                    "txt L cf0",
                    " fill cf0",
                ],
            ),
            (
                paste(PasteWhat::ExceptBorders, true),
                [
                    "1.5 0.00 b L src cf1",
                    "txt cf0",
                    "=D5*2 L dv1 cf1",
                    " fill cf0",
                ],
            ),
            (
                paste(PasteWhat::MergeConditional, false),
                [
                    "1.5 0.00 b src cf2",
                    "=D5*2 dv1 cf2",
                    "txt B cf1",
                    " fill B cf1",
                ],
            ),
            (
                paste(PasteWhat::Values, false),
                ["1.5 i L cf1", "3 cf1", "txt L dv3 cf1", " dst cf1"],
            ),
            (
                paste(PasteWhat::Validation, false),
                ["9 i L cf1", " dv1 cf1", " L cf1", "8 dst cf1"],
            ),
            (
                PasteSpecial {
                    operation: Operation::Add,
                    ..paste(PasteWhat::ExceptBorders, false)
                },
                [
                    "10.5 0.00 b L src cf1",
                    "=0+(D5*2) dv1 cf1",
                    " L cf0",
                    "8 fill cf0",
                ],
            ),
        ] {
            let mut s = dressed();
            let before = described(&s);
            select(&mut s, "A1", "B2");
            s.copy(false).unwrap();
            let clip = s.clip().cloned();
            s.select(at("D5"), false);
            s.try_paste_from(clip, None, &special).unwrap();
            assert_eq!(described(&s), expected, "{special:?}");
            s.undo();
            assert_eq!(described(&s), before, "{special:?} undone");
        }
    }

    /// A number, a formula, text, a blank, TRUE and a text formula pasted
    /// with each operation on a number, a formula, text and a blank, as
    /// Excel's `Range.PasteSpecial` has them.
    #[test]
    fn operations_combine_as_excels_do() {
        let cases = [
            (Operation::Add, "9", "12|=9+(E9*2)|9|9|9|=9+(\"q\")"),
            (
                Operation::Add,
                "=H1+1",
                "=(H1+1)+3|=(H2+1)+(E9*2)|=H3+1|=(H4+1)+0|=H5+1|=(H6+1)+(\"q\")",
            ),
            (Operation::Add, "word", "word|word|word|word|word|word"),
            (Operation::Subtract, "", "-3|=0-(E9*2)||||=0-(\"q\")"),
            (Operation::Multiply, "9", "27|=9*(E9*2)|9|0|9|=9*(\"q\")"),
            (Operation::Multiply, "", "0|=0*(E9*2)||||=0*(\"q\")"),
            (Operation::Divide, "9", "3|=9/(E9*2)|9|#DIV/0!|9|=9/(\"q\")"),
        ];
        for (operation, here, expected) in cases {
            let mut s = state();
            for (cell, input) in [
                ("A1", "3"),
                ("A2", "=B9*2"),
                ("A3", "txt"),
                ("A5", "TRUE"),
                ("A6", "=\"q\""),
            ] {
                s.set_cell(at(cell), input).unwrap();
            }
            for row in 1..=6 {
                let input = here.replace("H1", &format!("H{row}"));
                if !input.is_empty() {
                    s.set_cell(at(&format!("D{row}")), &input).unwrap();
                }
            }
            select(&mut s, "A1", "A6");
            s.copy(false).unwrap();
            let clip = s.clip().cloned();
            s.select(at("D1"), false);
            let special = PasteSpecial {
                operation,
                ..PasteSpecial::default()
            };
            s.try_paste_from(clip, None, &special).unwrap();
            let got: Vec<String> = (1..=6)
                .map(|row| {
                    let input = s.input(at(&format!("D{row}")));
                    input.unwrap_or_default().into_owned()
                })
                .collect();
            assert_eq!(got.join("|"), expected, "{operation:?} on {here:?}");
        }
    }

    #[test]
    fn text_from_elsewhere_keeps_the_cells_formats() {
        let mut s = dressed();
        s.select(at("D5"), false);
        s.try_paste_from(None, Some("1\t2"), &PasteSpecial::default())
            .unwrap();
        assert_eq!(described(&s)[0], "1 i L cf1");
    }

    /// The formulas Excel's Paste Link wrote, and the cells it selected.
    #[test]
    fn paste_link_reads_the_copied_cells_as_excels_does() {
        for (source, other, to, formulas, selected) in [
            (
                ("A1", "B2"),
                false,
                ("D5", "D5"),
                "=A1 =B1 =A2 =B2",
                "D5:E6",
            ),
            (("A1", "A1"), false, ("D5", "D5"), "=$A$1 - - 8", "D5"),
            (
                ("A1", "B2"),
                true,
                ("D5", "D5"),
                "=Sheet1!A1 =Sheet1!B1 =Sheet1!A2 =Sheet1!B2",
                "D5:E6",
            ),
            (
                ("A1", "A1"),
                true,
                ("D5", "E6"),
                "=Sheet1!$A$1 =Sheet1!$A$1 =Sheet1!$A$1 =Sheet1!$A$1",
                "D5:E6",
            ),
            (
                ("A1", "B2"),
                false,
                ("D5", "G8"),
                "=A1 =B1 =A2 =B2",
                "D5:G8",
            ),
        ] {
            let mut s = dressed();
            s.set_cell(at("D5"), "").unwrap();
            select(&mut s, source.0, source.1);
            s.copy(false).unwrap();
            let clip = s.clip().cloned().unwrap();
            assert!(clip.links());
            if other {
                s.add_sheet();
            }
            select(&mut s, to.0, to.1);
            let undo = s.undo_len();
            s.paste_link(&clip);
            let got: Vec<String> = ["D5", "E5", "D6", "E6"]
                .iter()
                .map(|c| s.input(at(c)).map_or("-".into(), |i| i.into_owned()))
                .collect();
            assert_eq!(got.join(" "), formulas);
            assert_eq!(s.selection().to_string(), selected);
            assert_eq!(s.undo_len(), undo + 1);
            if selected == "D5:G8" {
                // A block is read on past its end.
                assert_eq!(s.input(at("F5")).as_deref(), Some("=C1"));
                assert_eq!(s.input(at("G8")).as_deref(), Some("=D4"));
            }
        }
    }

    /// As Excel's `Range.Value2` gives them: a paste, a paste of the
    /// values and a fill bring all the digits of a formula's result and
    /// of a constant that a file or a paste left.
    #[test]
    fn copies_of_a_number_have_all_its_digits() {
        let n = 1. / 3. * 3.1;
        let mut s = state();
        s.set_cell(at("A1"), "=1/3*3.1").unwrap();
        let paste = |s: &mut GridState, from: &str, to: &str, special: PasteSpecial| {
            s.select(at(from), false);
            s.copy(false).unwrap();
            let clip = s.clip().cloned();
            s.select(at(to), false);
            s.try_paste_from(clip, None, &special).unwrap();
        };
        paste(&mut s, "A1", "B1", PasteSpecial::values());
        paste(&mut s, "B1", "C1", PasteSpecial::default());
        paste(&mut s, "C1", "D1", PasteSpecial::transposed());
        s.select(at("D1"), false);
        s.fill_to(CellRange::new(at("D1"), at("D3")));
        for cell in ["B1", "C1", "D1", "D3"] {
            assert_eq!(s.value(at(cell)), Some(&CellValue::Number(n)), "{cell}");
        }
        // Typed, it has fifteen.
        s.set_cell(at("E1"), &n.to_string()).unwrap();
        assert_eq!(
            s.value(at("E1")),
            Some(&CellValue::Number(1.03333333333333))
        );
    }

    /// Measured in Excel: under manual calculation a pasted or filled
    /// formula shows what its source shows, stale or not, until F9.
    #[test]
    fn under_manual_calculation_copies_show_their_sources_values() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet;
        for (cell, input) in [
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("A4", "4"),
            ("B1", "=A1*10"),
            ("C1", "=A1"),
            ("H1", "=B1+A1"),
            ("J1", "=A1+5"),
            ("K1", "3"),
        ] {
            s.book.set_input(sheet, at(cell), input).unwrap();
        }
        s.book.set_calc_settings(zcel_core::CalcSettings {
            automatic: false,
            ..Default::default()
        });
        let show = |s: &GridState, cells: &[&str]| -> Vec<String> {
            let shown = cells.iter().map(|c| s.display(at(c)).unwrap_or_default());
            shown.collect()
        };
        // Paste.
        select(&mut s, "B1", "B1");
        s.copy(false);
        select(&mut s, "B2", "B3");
        s.paste(None);
        assert_eq!(show(&s, &["B2", "B3"]), ["10", "10"]);
        s.undo();
        assert_eq!(show(&s, &["B2", "B3"]), ["", ""]);
        s.redo();
        assert_eq!(show(&s, &["B2", "B3"]), ["10", "10"]);
        s.calculate_now();
        assert_eq!(show(&s, &["B2", "B3"]), ["20", "30"]);
        // Fill Down, Fill Right and a drag of the handle, whose source
        // shows a value already out of date.
        s.book.set_input(sheet, at("A1"), "7").unwrap();
        select(&mut s, "C1", "C2");
        s.fill_down();
        select(&mut s, "C1", "D1");
        s.fill_right();
        select(&mut s, "B1", "B1");
        s.fill_to(CellRange::new(at("B1"), at("B4")));
        assert_eq!(show(&s, &["C2", "D1", "B2", "B4"]), ["1", "1", "10", "10"]);
        // An operation leaves a formula there its value, and shows 0 else.
        select(&mut s, "J1", "J1");
        s.copy(false);
        let clip = s.clip().cloned();
        let add = PasteSpecial {
            operation: Operation::Add,
            ..PasteSpecial::default()
        };
        for cell in ["K1", "C1"] {
            select(&mut s, cell, cell);
            s.try_paste_from(clip.clone(), None, &add).unwrap();
        }
        assert_eq!(show(&s, &["K1", "C1"]), ["0", "1"]);
        // A cut, and what reads it, go on showing what they did.
        select(&mut s, "B1", "B1");
        s.copy(true);
        select(&mut s, "B9", "B9");
        s.paste(None);
        assert_eq!(show(&s, &["B9", "H1"]), ["10", "11"]);
        assert_eq!(s.book.input(sheet, at("H1")).unwrap(), "=B9+A1");
        s.calculate_now();
        assert_eq!(
            show(&s, &["B9", "H1", "C2", "D1", "B4"]),
            ["70", "77", "2", "70", "40"]
        );
    }

    /// Excel 365: after a calculation that leaves the copy there
    /// (Ctrl+Alt+F9), every paste shows what the source shows then.
    #[test]
    fn under_manual_calculation_a_copy_pasted_later_shows_its_source_as_it_is() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet;
        s.book.set_input(sheet, at("A1"), "1").unwrap();
        s.book.set_input(sheet, at("B1"), "=$A$1*2").unwrap();
        s.book.set_input(sheet, at("B2"), "=$A$1/3").unwrap();
        s.book.set_calc_settings(zcel_core::CalcSettings {
            automatic: false,
            ..Default::default()
        });
        let paste = |s: &mut GridState, to: &str, what: PasteWhat| {
            select(s, to, to);
            let clip = s.clip().cloned();
            let special = PasteSpecial {
                what,
                ..PasteSpecial::default()
            };
            s.try_paste_from(clip, None, &special).unwrap();
            s.display(at(to)).unwrap_or_default()
        };
        select(&mut s, "B1", "B2");
        s.copy(false);
        // The source waits for calculation: so does what it shows.
        s.book.set_input(sheet, at("A1"), "5").unwrap();
        assert_eq!(paste(&mut s, "D1", PasteWhat::All), "2");
        assert_eq!(paste(&mut s, "E1", PasteWhat::Values), "2");
        s.calculate_all();
        for (to, what) in [
            ("F1", PasteWhat::All),
            ("G1", PasteWhat::Formulas),
            ("H1", PasteWhat::Values),
        ] {
            assert_eq!(paste(&mut s, to, what), "10", "{to}");
        }
        assert_eq!(s.value(at("H2")), Some(&CellValue::Number(5. / 3.)));
        // A cell typed in since is pasted as it was copied.
        s.book.set_input(sheet, at("B1"), "=$A$1*3").unwrap();
        s.calculate_all();
        assert_eq!(paste(&mut s, "J1", PasteWhat::Values), "2");
    }

    #[test]
    fn a_paste_tiles_over_the_selection_as_excels_does() {
        // What `Worksheet.Paste` wrote and left selected, for a block of
        // 11..33 in A1:C3 with the cells in the first column copied and
        // those in the second selected.
        let cases = [
            ("A1:A2", "E1:G1", "E1:G2"),
            ("A1:A2", "E1:G2", "E1:G2"),
            ("A1:A2", "E1:G3", "E1:E2"),
            ("A1:A2", "E1:G4", "E1:G4"),
            ("A1:B1", "E1:E3", "E1:F3"),
            ("A1:B1", "E1:G3", "E1:F1"),
            ("A1:B1", "E1:H3", "E1:H3"),
            ("A1:B2", "E1:H1", "E1:H2"),
            ("A1:B2", "E1:E4", "E1:F4"),
            ("A1:B2", "E1:G1", "E1:F2"),
            ("A1:B2", "E1:G4", "E1:F2"),
            ("A1:B2", "E1:H4", "E1:H4"),
            ("A1:B2", "E1:H3", "E1:F2"),
            ("A1:A2,C1:C2", "E1", "E1:F2"),
            ("A1:A2,C1:C2", "E1:H2", "E1:H2"),
            ("A1:A2,C1:C2", "E1:H4", "E1:H4"),
            ("A1:A2,C1:C2", "E1:E4", "E1:F4"),
            ("A1:A2,C1:C2", "E1:G2", "E1:F2"),
        ];
        for (copied, onto, pasted) in cases {
            let mut s = state();
            for row in 1..=3 {
                for (i, col) in ["A", "B", "C"].iter().enumerate() {
                    let value = (row * 10 + i + 1).to_string();
                    s.set_cell(at(&format!("{col}{row}")), &value).unwrap();
                }
            }
            crate::state::areas::tests::selecting(&mut s, copied);
            s.copy(false).unwrap();
            crate::state::areas::tests::selecting(&mut s, onto);
            let steps = s.undo_len();
            s.paste(None);
            let case = format!("{copied} onto {onto}");
            assert_eq!(crate::state::areas::tests::shown(&s), pasted, "{case}");
            // The copied columns, closed up, repeat over what was pasted.
            let cols: Vec<u32> = copied
                .split(',')
                .flat_map(|a| {
                    let (from, to) = a.split_once(':').unwrap();
                    at(from).col..=at(to).col
                })
                .collect();
            let rows = at(copied.split_once(':').unwrap().1.split(',').next().unwrap()).row + 1;
            let dest = s.selection();
            for cell in s
                .book
                .inputs_in(s.sheet, CellRange::new(at("E1"), at("L12")))
            {
                assert!(dest.contains(cell.0), "{case}: {} written", cell.0);
            }
            for row in dest.start.row..=dest.end.row {
                for col in dest.start.col..=dest.end.col {
                    let from_col = cols[(col - dest.start.col) as usize % cols.len()];
                    let from_row = (row - dest.start.row) % rows;
                    let want = ((from_row + 1) * 10 + from_col + 1).to_string();
                    let got = s.input(CellRef::new(row, col)).unwrap_or_default();
                    assert_eq!(got, want.as_str(), "{case}: {}", CellRef::new(row, col));
                }
            }
            assert_eq!(s.undo_len(), steps + 1, "{case}: one step");
        }
        // A copy of several areas does not go onto several.
        let mut s = state();
        crate::state::areas::tests::selecting(&mut s, "A1:A2,C1:C2");
        s.copy(false).unwrap();
        crate::state::areas::tests::selecting(&mut s, "E1:F2,E5:F6");
        s.paste(None);
        assert_eq!(
            s.take_refusal().as_deref(),
            Some(super::super::MULTIPLE_SELECTIONS)
        );
    }
}
