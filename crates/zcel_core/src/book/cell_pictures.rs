//! Pictures in cells: a value of the cell, as text and numbers are, that a
//! formula can pass on. Typing over one replaces it.

use std::sync::Arc;

use super::{Addr, Book, Content, rich::text_input};
use crate::{
    CellError, CellInput, CellPicture, CellRef, CellStyle, CellValue, HAlign, SheetId, VAlign,
};

impl Book {
    /// The picture a cell shows, its own or a formula's result.
    pub fn cell_picture(&self, sheet: SheetId, at: CellRef) -> Option<&Arc<CellPicture>> {
        match self.get(sheet, at)? {
            CellValue::Picture(picture) => Some(picture),
            _ => None,
        }
    }

    /// Every cell of `sheet` that shows a picture, and whether a formula
    /// gives it.
    pub fn cell_pictures(&self, sheet: SheetId) -> Vec<(CellRef, Arc<CellPicture>, bool)> {
        self.cells_showing(sheet, |value| match value {
            CellValue::Picture(p) => Some(p.clone()),
            _ => None,
        })
    }

    /// Every cell of `sheet` that shows an error.
    pub fn error_cells(&self, sheet: SheetId) -> Vec<(CellRef, CellError)> {
        let errors = self.cells_showing(sheet, |value| match value {
            CellValue::Error(e) => Some(*e),
            _ => None,
        });
        errors.into_iter().map(|(at, e, _)| (at, e)).collect()
    }

    /// The cells of `sheet`, in order, whose value `of` takes, with what it
    /// makes of it and whether a formula gives the value.
    fn cells_showing<T>(
        &self,
        sheet: SheetId,
        of: impl Fn(&CellValue) -> Option<T>,
    ) -> Vec<(CellRef, T, bool)> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let all = crate::CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(crate::MAX_ROWS - 1, crate::MAX_COLS - 1),
        );
        let mut out: Vec<_> = grid
            .cells
            .range(all)
            .filter_map(|(at, cell)| {
                let own = matches!(cell.content, Content::Value(_));
                Some((at, of(cell.value())?, !own))
            })
            .collect();
        for area in self.spilled_blocks(sheet) {
            for at in super::cells_of(&area) {
                if let Some(shown) = self.spilled_value(sheet, at).and_then(&of) {
                    out.push((at, shown, true));
                }
            }
        }
        out.sort_by_key(|(at, ..)| (at.row, at.col));
        out.dedup_by_key(|(at, ..)| *at);
        out
    }

    /// What puts a cell's constant in another cell where its text does
    /// not: text in runs of their own fonts, a picture, a number with
    /// more digits than typing keeps, and text that takes an apostrophe to
    /// type and was not typed after one.
    pub fn untyped_input(&self, sheet: SheetId, at: CellRef) -> Option<CellInput> {
        let cell = self.cell(Addr { sheet, at })?;
        match &cell.content {
            Content::Rich(_) => Some(cell.unformatted_input()),
            Content::Value(CellValue::Picture(p)) => Some(CellInput::Picture(p.clone())),
            Content::Value(CellValue::Number(_) | CellValue::Text(_)) => {
                match cell.unformatted_input() {
                    CellInput::Typed(_) => None,
                    input => Some(input),
                }
            }
            _ => None,
        }
    }

    /// What puts the value a cell shows in another cell where typing it
    /// does not: a picture, a number with more digits than typing keeps,
    /// and text that takes an apostrophe to type and has none.
    pub fn untyped_value(&self, sheet: SheetId, at: CellRef) -> Option<CellInput> {
        if let Some(picture) = self.cell_picture(sheet, at) {
            return Some(CellInput::Picture(picture.clone()));
        }
        match self.get(sheet, at)? {
            &CellValue::Number(value) if crate::value::truncate_to_15_digits(value) != value => {
                Some(CellInput::Number {
                    value,
                    format: None,
                })
            }
            CellValue::Text(_) if self.is_quoted(sheet, at) => None,
            CellValue::Text(text) => match CellInput::text(text) {
                CellInput::Typed(_) => None,
                input => Some(input),
            },
            _ => None,
        }
    }

    /// Stores a picture read from a file, like [`Book::load_value`]:
    /// nothing is recalculated.
    pub fn load_picture(&mut self, sheet: SheetId, at: CellRef, picture: &Arc<CellPicture>) {
        if self.contains_sheet(sheet) {
            self.store_picture(Addr { sheet, at }, picture);
        }
    }

    pub(super) fn store_picture(&mut self, addr: Addr, picture: &Arc<CellPicture>) {
        let content = Content::Value(CellValue::Picture(picture.clone()));
        self.write(addr, &text_input(picture.label()), Some((content, None)));
    }
}

/// Where a picture of `size` shows in a cell of `room`, as left, top, width
/// and height: as large as fits in its own proportions, where the cell's
/// alignment puts it (at the left and the bottom when it says nothing), as
/// measured in Excel.
pub fn picture_place(size: (f32, f32), room: (f32, f32), style: &CellStyle) -> [f32; 4] {
    let fit = (room.0 / size.0.max(1.)).min(room.1 / size.1.max(1.));
    let (w, h) = (size.0 * fit, size.1 * fit);
    let x = match style.h_align {
        HAlign::Right => room.0 - w,
        HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => (room.0 - w) / 2.,
        _ => 0.,
    };
    let y = match style.v_align {
        VAlign::Top => 0.,
        VAlign::Bottom => room.1 - h,
        _ => (room.1 - h) / 2.,
    };
    [x, y, w, h]
}
