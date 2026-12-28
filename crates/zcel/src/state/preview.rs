//! What a command would make of the workbook, shown and not done: while a
//! choice of Quick Analysis is pointed at, the sheet is drawn as the choice
//! would leave it. The command runs on a copy, whose book then stands in
//! for the workbook's own until the preview ends. That is no change: there
//! is nothing to undo, and nothing saves it so. A theme has a preview of
//! its own (`theme.rs`), under the same rules.

use std::collections::HashMap;

use zcel_core::{Book, SheetId};

use super::theme::PREVIEWS;
use super::{Fitted, GridState, Settled};

/// What puts the workbook's own book back.
#[derive(Debug)]
pub(super) struct BookPreview {
    book: Book,
    revision: u64,
    fitted: HashMap<SheetId, Fitted>,
    settled: HashMap<SheetId, Settled>,
}

impl GridState {
    /// This window's sheet over again with `run` done to it, to be shown
    /// with [`GridState::show_preview`]. `None` when it was refused, or its
    /// calculation is not done in the time there is for it.
    pub fn preview_of(
        &self,
        run: impl FnOnce(&mut GridState) -> Result<(), String>,
    ) -> Option<GridState> {
        if self.is_previewing() || self.editor.is_some() || self.book.has_calculation_left() {
            return None;
        }
        let mut other = GridState::new(self.book.clone());
        other.digit_width = self.digit_width;
        other.page_digit = self.page_digit;
        other.scale = self.scale;
        other.font_row = self.font_row;
        other.full_view = self.full_view;
        other.viewport_height = self.viewport_height;
        other.viewport_width = self.viewport_width;
        other.zooms = self.zooms.clone();
        other.fitted = self.fitted.clone();
        other.settled = self.settled.clone();
        other.restore(self.view());
        let done = run(&mut other).is_ok() && other.take_refusal().is_none();
        (done && !other.book.has_calculation_left()).then_some(other)
    }

    /// Shows the workbook as `other`, from [`GridState::preview_of`], has
    /// it, until [`GridState::end_preview`]. What is selected stays.
    pub fn show_preview(&mut self, other: GridState) {
        self.end_preview();
        // What is worked out for a revision is worked out anew.
        let shown = PREVIEWS + self.previews;
        self.previews += 1;
        self.book_preview = Some(Box::new(BookPreview {
            book: std::mem::replace(&mut self.book, other.book),
            revision: std::mem::replace(&mut self.revision, shown),
            fitted: std::mem::replace(&mut self.fitted, other.fitted),
            settled: std::mem::replace(&mut self.settled, other.settled),
        }));
    }

    /// Shows the workbook as it is again, whatever it was shown as.
    pub fn end_preview(&mut self) {
        self.end_theme_preview();
        if let Some(preview) = self.book_preview.take() {
            self.book = preview.book;
            self.revision = preview.revision;
            self.fitted = preview.fitted;
            self.settled = preview.settled;
        }
    }

    /// Whether the workbook is shown as it is not.
    pub fn is_previewing(&self) -> bool {
        self.theme_preview.is_some() || self.book_preview.is_some()
    }

    /// The revision the workbook is at, whatever it is shown as.
    pub fn kept_revision(&self) -> u64 {
        let theme = self.theme_preview.as_ref().map(|p| p.revision);
        let book = self.book_preview.as_ref().map(|p| p.revision);
        theme.or(book).unwrap_or(self.revision)
    }
}
