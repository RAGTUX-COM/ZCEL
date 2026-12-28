//! What the buttons that come up at the cells offer: after a paste Paste
//! Options, after a drag of the fill handle AutoFill Options, and after an
//! insertion beside cells with a format Insert Options. Another choice
//! takes back what was done and does it the other way, which leaves one
//! step to undo. An offer stands until the book is changed or a step is
//! undone. Which choices there are, and in what order, was read from Excel
//! for fills and insertions (`tools/oracle/windows/cell-helpers.ps1`).

use zcel_core::paint::{PaintConditional, PaintOptions};
use zcel_core::{Axis, CellRange, CellRef, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, StylePatch};

use super::repeat::Repeats;
use super::styling::FormatLayers;
use super::{
    Again, Change, Clip, FillHow, FormatStep, GridState, PasteSpecial, PasteWhat, SizeStep, View,
};

/// A choice of the Paste Options menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PasteChoice {
    All,
    Formulas,
    FormulasAndNumbers,
    KeepSource,
    NoBorders,
    ColumnWidths,
    Transpose,
    MergeConditional,
    Values,
    ValuesAndNumbers,
    ValuesAndSource,
    Formatting,
    Link,
    /// The window makes the picture ([`GridState::take_back`]).
    Picture,
    LinkedPicture,
}

impl PasteChoice {
    /// The pastes it is made of; none for those that are no paste of cells.
    fn pastes(self) -> Vec<PasteSpecial> {
        let of = |what| PasteSpecial {
            what,
            ..PasteSpecial::default()
        };
        match self {
            Self::All => vec![of(PasteWhat::All)],
            Self::Formulas => vec![of(PasteWhat::Formulas)],
            Self::FormulasAndNumbers => vec![of(PasteWhat::FormulasAndFormats)],
            Self::KeepSource => vec![of(PasteWhat::SourceTheme)],
            Self::NoBorders => vec![of(PasteWhat::ExceptBorders)],
            Self::ColumnWidths => vec![of(PasteWhat::All), of(PasteWhat::ColumnWidths)],
            Self::Transpose => vec![PasteSpecial::transposed()],
            Self::MergeConditional => vec![of(PasteWhat::MergeConditional)],
            Self::Values => vec![of(PasteWhat::Values)],
            Self::ValuesAndNumbers => vec![of(PasteWhat::ValuesAndFormats)],
            Self::ValuesAndSource => vec![of(PasteWhat::Values), of(PasteWhat::Formats)],
            Self::Formatting => vec![of(PasteWhat::Formats)],
            Self::Link | Self::Picture | Self::LinkedPicture => Vec::new(),
        }
    }

    /// The choice that pastes as `special` does.
    fn of(special: &PasteSpecial) -> Option<Self> {
        [
            Self::All,
            Self::Formulas,
            Self::FormulasAndNumbers,
            Self::KeepSource,
            Self::NoBorders,
            Self::Transpose,
            Self::MergeConditional,
            Self::Values,
            Self::ValuesAndNumbers,
            Self::Formatting,
        ]
        .into_iter()
        .find(|choice| choice.pastes() == [*special])
    }
}

/// A choice of the AutoFill menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillChoice {
    As(FillHow),
    Flash,
}

/// How inserted cells look: a choice of the Insert Options menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InsertLook {
    /// As the cells above or to the left, which is how they come.
    Before,
    /// As the cells below or to the right.
    After,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    Paste(PasteChoice),
    Fill(FillChoice),
    Insert(InsertLook),
}

/// What was done, to be done another way.
#[derive(Debug, Clone)]
pub enum Done {
    Paste(Box<Clip>),
    Fill {
        source: CellRange,
        target: CellRange,
    },
    /// Cells were inserted, or with `lines` whole rows or columns.
    Insert {
        axis: Axis,
        lines: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub done: Done,
    /// The choice in force, when it is one of the menu's.
    pub chosen: Option<Choice>,
    pub sheet: SheetId,
    /// The cells it was done to, at whose corner the button is.
    pub range: CellRange,
    /// The steps there were when it was done: with any other it is past.
    steps_made: u64,
    undo_len: usize,
}

/// A step taken back for another to take its place.
#[derive(Debug)]
pub struct TakenBack {
    offer: Offer,
    change: Change,
    view: View,
    clip: Option<Clip>,
    repeats: Repeats,
    refusals: u64,
}

impl GridState {
    /// What was done last, while it can still be done another way.
    pub fn offer(&self) -> Option<&Offer> {
        self.offer.as_ref().filter(|offer| {
            self.editor.is_none()
                && offer.sheet == self.sheet
                && offer.steps_made == self.steps_made
                && offer.undo_len == self.undo.len()
        })
    }

    /// Escape takes the button away.
    pub(super) fn drop_offer(&mut self) {
        if self.editor.is_none() {
            self.offer = None;
        }
    }

    fn offer_to(&mut self, done: Done, chosen: Option<Choice>, range: CellRange) {
        self.offer = Some(Offer {
            done,
            chosen,
            sheet: self.sheet,
            range,
            steps_made: self.steps_made,
            undo_len: self.undo.len(),
        });
    }

    // ---- Paste ---------------------------------------------------------------

    /// [`GridState::try_paste_from`], offering the other ways to paste.
    /// Cut cells, and text from elsewhere, have none.
    pub fn paste_offering(
        &mut self,
        clip: Option<Clip>,
        text: Option<&str>,
        special: &PasteSpecial,
    ) -> Result<(), zcel_core::MergeError> {
        let kept = clip.clone().filter(|c| !c.is_cut());
        let alone = self.editor.is_none() && !self.several_areas();
        let steps = self.steps_made;
        let result = self.try_paste_from(clip, text, special);
        if let Some(clip) = kept
            && alone
            && result.is_ok()
            && self.steps_made != steps
        {
            let chosen = PasteChoice::of(special).map(Choice::Paste);
            self.offer_to(Done::Paste(Box::new(clip)), chosen, self.selection());
        }
        result
    }

    fn paste_as(&mut self, clip: &Clip, choice: PasteChoice) -> Result<(), String> {
        let pastes = choice.pastes();
        if pastes.is_empty() {
            self.as_part(|s| s.paste_link(clip));
            return Ok(());
        }
        if let [special] = &pastes[..] {
            let result = self.try_paste_from(Some(clip.clone()), None, special);
            return result.map_err(|e| e.to_string());
        }
        let mut result = Ok(());
        self.as_part(|s| {
            s.one_step(|s| {
                pastes.iter().all(|special| {
                    result = s.try_paste_from(Some(clip.clone()), None, special);
                    result.is_ok()
                })
            })
        });
        result.map_err(|e| e.to_string())
    }

    // ---- Fill ----------------------------------------------------------------

    /// Fills from the selection to `target` as `choice` says, offering the
    /// other choices.
    pub fn fill_offering(&mut self, target: CellRange, choice: FillChoice) -> Result<(), String> {
        let source = self.selection();
        let steps = self.steps_made;
        self.fill_as(target, choice)?;
        let longer = target != source && target.union(&source) == target;
        if longer && self.steps_made != steps {
            let choice = match choice {
                FillChoice::As(how) if how == FillHow::AUTO => self.automatic(source, target),
                other => other,
            };
            let done = Done::Fill { source, target };
            self.offer_to(done, Some(Choice::Fill(choice)), target);
        }
        Ok(())
    }

    /// The choice of the menu that a drag of the fill handle is.
    fn automatic(&self, source: CellRange, target: CellRange) -> FillChoice {
        let kind = match self.fill_offers(source, fills_down(source, target)).counts {
            true => zcel_core::fill::FillKind::Series,
            false => zcel_core::fill::FillKind::Copy,
        };
        FillChoice::As(FillHow::of(kind))
    }

    fn fill_as(&mut self, target: CellRange, choice: FillChoice) -> Result<(), String> {
        match choice {
            FillChoice::As(how) => self.try_fill_to_as(target, how).map_err(|e| e.to_string()),
            FillChoice::Flash => {
                let (view, steps) = (self.view(), self.steps_made);
                self.select_range(target);
                let result = self.as_part(Self::try_flash_fill).map_err(str::to_owned);
                if self.steps_made == steps {
                    self.restore(view);
                }
                result
            }
        }
    }

    /// Whether Flash Fill can take the place of a fill of one column down.
    pub fn may_flash_fill(source: CellRange, target: CellRange) -> bool {
        source.cols() == 1 && target.cols() == 1 && target.end.row > source.end.row
    }

    // ---- Insert --------------------------------------------------------------

    /// Runs `insert`, which inserts cells at the selection, or with
    /// `lines` whole rows or columns, and offers how they are to look when
    /// the cells beside them have a format.
    pub fn insert_offering<R>(
        &mut self,
        axis: Axis,
        lines: bool,
        insert: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let selected = self.selection();
        let whole = match axis {
            Axis::Rows => CellRange::rows_span(selected.start.row, selected.end.row),
            Axis::Cols => CellRange::columns(selected.start.col, selected.end.col),
        };
        let lines = lines || selected == whole;
        let band = if lines { whole } else { selected };
        let alone = !self.several_areas();
        let steps = self.steps_made;
        let result = insert(self);
        if alone && self.steps_made != steps && self.has_dressed_neighbour(band, axis) {
            let chosen = Some(Choice::Insert(InsertLook::Before));
            self.offer_to(Done::Insert { axis, lines }, chosen, band);
        }
        result
    }

    fn has_dressed_neighbour(&self, band: CellRange, axis: Axis) -> bool {
        [
            line_beside(band, axis, false),
            line_beside(band, axis, true),
        ]
        .into_iter()
        .flatten()
        .any(|line| !self.book.copied_formats(self.sheet, line).is_plain())
    }

    /// Inserts cells at the selection, or with `lines` whole rows or
    /// columns, that look as `look` says. One undoable step.
    pub fn insert_dressed(
        &mut self,
        axis: Axis,
        lines: bool,
        look: InsertLook,
    ) -> Result<(), String> {
        if let Some(result) = self.repeated(move |s| s.insert_dressed(axis, lines, look)) {
            return result;
        }
        let mut result = Ok(());
        self.one_step(|s| {
            let selected = s.selection();
            let band = match (lines, axis) {
                (false, _) => selected,
                (_, Axis::Rows) => CellRange::rows_span(selected.start.row, selected.end.row),
                (_, Axis::Cols) => CellRange::columns(selected.start.col, selected.end.col),
            };
            result = match lines {
                true => s.insert_lines(axis).map_err(|e| e.to_string()),
                false => s.shift_cells(true, axis).map_err(str::to_owned),
            };
            if result.is_err() {
                return false;
            }
            // As the line before is how they come.
            if look != InsertLook::Before && !s.over_group(|s| s.dress(band, axis, lines, look)) {
                s.dress(band, axis, lines, look);
            }
            true
        });
        result
    }

    /// Gives whole lines just inserted the look of the one before them.
    pub(super) fn dress_lines(&mut self, axis: Axis, start: u32, count: u32) {
        let band = match axis {
            Axis::Rows => CellRange::rows_span(start, start + count - 1),
            Axis::Cols => CellRange::columns(start, start + count - 1),
        };
        let plain = |s: &Self, range| s.book.copied_formats(s.sheet, range).is_plain();
        if line_beside(band, axis, false).is_some_and(|line| !plain(self, line))
            || !plain(self, band)
        {
            self.dress(band, axis, true, InsertLook::Before);
        }
    }

    /// Gives the cells inserted the look of the line after or before them,
    /// but for its borders, or none. Whole rows take the height of the row
    /// after them too, and columns the width, as Excel's do.
    fn dress(&mut self, band: CellRange, axis: Axis, lines: bool, look: InsertLook) {
        let sheet = self.sheet;
        let view = self.view();
        let layers = FormatLayers::capture(&self.book, sheet);
        let like = match look {
            InsertLook::Before => line_beside(band, axis, false),
            InsertLook::After => line_beside(band, axis, true),
            InsertLook::Plain => None,
        };
        match like {
            Some(line) => {
                let formats = self.book.copied_formats(sheet, line);
                let options = PaintOptions {
                    borders: false,
                    merges: false,
                    conditional: PaintConditional::Leave,
                    ..PaintOptions::ALL
                };
                let _ = self.book.paint_copied(&formats, sheet, band, options);
            }
            None => {
                self.book.set_style_on(sheet, &[band], StylePatch::clear());
                self.book
                    .set_format_on(sheet, &[band], NumberFormat::general());
                self.book.clear_conditional_rules(sheet, Some(band));
            }
        }
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::Layers(layers)),
            ..Change::at(view)
        });
        let Some(line) = like.filter(|_| lines && look == InsertLook::After) else {
            return;
        };
        let size = match axis {
            Axis::Rows => {
                let height = self.book.row_height(sheet, line.start.row);
                SizeStep::Rows(self.put_heights(band, |_| height), None)
            }
            Axis::Cols => {
                let width = self.book.col_width_setting(sheet, line.start.col);
                SizeStep::Cols(self.put_widths(band, |_| width))
            }
        };
        self.record_size(size);
    }

    /// Sets the heights of the rows of `band`, counted from its first, and
    /// returns those they had.
    pub(super) fn put_heights(
        &mut self,
        band: CellRange,
        height: impl Fn(usize) -> Option<zcel_core::RowHeight>,
    ) -> Vec<(u32, Option<zcel_core::RowHeight>)> {
        let sheet = self.sheet;
        let rows = (band.start.row..=band.end.row).enumerate();
        rows.map(|(i, row)| {
            let had = self.book.row_height(sheet, row);
            self.book.set_row_height(sheet, row, height(i));
            (row, had)
        })
        .collect()
    }

    /// Sets the widths of the columns of `band`, and returns those they had.
    pub(super) fn put_widths(
        &mut self,
        band: CellRange,
        width: impl Fn(usize) -> Option<zcel_core::ColWidth>,
    ) -> Vec<(u32, Option<zcel_core::ColWidth>)> {
        let sheet = self.sheet;
        let cols = (band.start.col..=band.end.col).enumerate();
        cols.map(|(i, col)| {
            let had = self.book.col_width_setting(sheet, col);
            self.book.put_col_width(sheet, col, width(i));
            (col, had)
        })
        .collect()
    }

    // ---- Another choice ------------------------------------------------------

    /// Takes back what was done last, for the caller to do it another way
    /// and then call [`GridState::done_instead`]. `None` when it is past.
    pub fn take_back(&mut self) -> Option<TakenBack> {
        let offer = self.offer()?.clone();
        let (view, clip) = (self.view(), self.clip.clone());
        let (repeats, refusals) = (self.repeats.clone(), self.refusal_count());
        self.undo();
        if self.undo.len() == offer.undo_len {
            // Refused, and said so.
            return None;
        }
        let change = self.redo.pop()?;
        Some(TakenBack {
            offer,
            change,
            view,
            clip,
            repeats,
            refusals,
        })
    }

    /// Ends what [`GridState::take_back`] began, with whether the other way
    /// went through: if not, what was done stands as it was.
    pub fn done_instead(&mut self, back: TakenBack, choice: Choice, went: bool) {
        let TakenBack {
            offer,
            change,
            view,
            clip,
            repeats,
            refusals,
        } = back;
        let undone = self.undo.len() < offer.undo_len;
        self.clip = clip;
        if !went || self.refusal_count() != refusals {
            if undone {
                self.redo.push(change);
                self.redo();
                self.restore(view);
                self.repeats = repeats;
                self.offer = Some(offer);
            }
            return;
        }
        if undone {
            // It came to nothing, which is a step all the same.
            let view = self.view();
            self.push_change(Change::at(view));
        }
        if let (Choice::Paste(paste), Some(mark)) = (choice, pasted_mark(&repeats))
            && let [special] = &paste.pastes()[..]
        {
            self.can_be_repeated(Again::Paste(*special, mark));
        }
        let range = match offer.done {
            Done::Paste(_) => self.selection(),
            _ => offer.range,
        };
        self.offer_to(offer.done, Some(choice), range);
    }

    /// Does what was done last as `choice` says instead, as the one step it
    /// was.
    pub fn choose_instead(&mut self, choice: Choice) -> Result<(), String> {
        let Some(back) = self.take_back() else {
            return Ok(());
        };
        let done = back.offer.done.clone();
        let result = match (choice, &done) {
            (Choice::Paste(choice), Done::Paste(clip)) => self.paste_as(clip, choice),
            (Choice::Fill(choice), Done::Fill { source, target }) => {
                self.select_range(*source);
                self.fill_as(*target, choice)
            }
            (Choice::Insert(look), Done::Insert { axis, lines, .. }) => {
                self.insert_dressed(*axis, *lines, look)
            }
            _ => Err(String::new()),
        };
        self.done_instead(back, choice, result.is_ok());
        result
    }
}

/// What the last paste read of the clipboard.
fn pasted_mark(repeats: &Repeats) -> Option<u64> {
    match repeats.last() {
        [Again::Paste(_, mark)] => Some(*mark),
        _ => None,
    }
}

/// Whether a fill from `source` to `target` runs along the columns.
pub fn fills_down(source: CellRange, target: CellRange) -> bool {
    (target.start.col, target.end.col) == (source.start.col, source.end.col)
}

/// The line of cells before `band` along `axis`, or `after` it.
fn line_beside(band: CellRange, axis: Axis, after: bool) -> Option<CellRange> {
    let (first, last, size) = match axis {
        Axis::Rows => (band.start.row, band.end.row, MAX_ROWS),
        Axis::Cols => (band.start.col, band.end.col, MAX_COLS),
    };
    let line = match after {
        true => Some(last + 1).filter(|line| *line < size)?,
        false => first.checked_sub(1)?,
    };
    Some(match axis {
        Axis::Rows => CellRange::new(
            CellRef::new(line, band.start.col),
            CellRef::new(line, band.end.col),
        ),
        Axis::Cols => CellRange::new(
            CellRef::new(band.start.row, line),
            CellRef::new(band.end.row, line),
        ),
    })
}

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod tests;
