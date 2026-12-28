//! What the cells' context menu does by the active cell: Filter shows the
//! rows like it, Sort puts cells that look like it on top, and Pick From
//! Drop-down List lists the texts of its column.

use zcel_core::{CellRef, CellValue, ColumnFilter, Criteria, MAX_ROWS, SortKey};

use super::GridState;

/// What about the active cell is gone by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellTrait {
    Value,
    Color,
    FontColor,
    Icon,
}

/// How far from the cell the texts of its column are looked for.
const PICKED_ROWS: u32 = 10_000;

impl GridState {
    /// Filters the active cell's column to the cells like it, as one
    /// undoable step; without a filter there, one is put on the data
    /// around the cell first.
    pub fn filter_by_cell(&mut self, by: CellTrait) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let at = self.active;
        let look = self.book.shown_look(self.sheet, at);
        let shown = self.display(at).unwrap_or_default();
        let criteria = match by {
            CellTrait::Value => None,
            CellTrait::Color => Some(Criteria::Color {
                color: look.fill,
                font: false,
            }),
            CellTrait::FontColor => Some(Criteria::Color {
                color: look.font,
                font: true,
            }),
            CellTrait::Icon => {
                let icon = look.icon.ok_or("The cell shows no icon")?;
                Some(Criteria::Icon {
                    style: icon.style,
                    index: Some(icon.index as u8),
                })
            }
        };
        let filter = ColumnFilter {
            blanks: criteria.is_none() && shown.is_empty(),
            values: match criteria.is_none() && !shown.is_empty() {
                true => vec![shown],
                false => Vec::new(),
            },
            criteria,
            ..ColumnFilter::default()
        };
        let selected = (self.anchor, self.extent);
        let mut result = Ok(());
        self.as_part(|s| {
            s.one_step(|s| {
                // The filter that turns on is over all of the data.
                (s.anchor, s.extent) = (at, at);
                if s.filter_at(at).is_none() {
                    result = s.toggle_filter();
                }
                (s.anchor, s.extent) = selected;
                if result.is_err() {
                    return false;
                }
                let scope = s
                    .filter_at(at)
                    .filter(|(_, filter)| at.row > filter.range.start.row)
                    .map(|(scope, _)| scope);
                let Some(scope) = scope else {
                    result = Err("Select a cell under the headings to filter by it");
                    return false;
                };
                s.set_column_filter_in(&scope, at.col, Some(filter));
                true
            })
        });
        result
    }

    /// Sorts so that the cells of the active cell's column that look like
    /// it come first, as one undoable step.
    pub fn sort_like_cell(&mut self, by: CellTrait) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let look = self.book.shown_look(self.sheet, self.active);
        let key = SortKey::ascending(self.active.col);
        let key = match by {
            CellTrait::Value => key,
            CellTrait::Color => SortKey {
                color: Some(look.fill.ok_or("The cell has no colour to sort by")?),
                ..key
            },
            CellTrait::FontColor => SortKey {
                font_color: Some(look.font.ok_or("The cell has no font colour to sort by")?),
                ..key
            },
            CellTrait::Icon => SortKey {
                icon: Some(look.icon.ok_or("The cell shows no icon")?),
                ..key
            },
        };
        self.sort_by_key(key)
    }

    /// What there is to pick for the active cell: what its validation list
    /// has, or else the texts typed in the cells above and below it up to
    /// the first empty one, each once, in order.
    pub fn column_choices(&self) -> Vec<String> {
        if self.has_list_dropdown() {
            return self.list_choices();
        }
        let (sheet, at) = (self.sheet, self.active);
        let mut texts: Vec<String> = Vec::new();
        let mut look = |row: u32| {
            let cell = CellRef::new(row, at.col);
            if !self.book.is_occupied(sheet, cell) {
                return false;
            }
            if let Some(CellValue::Text(text)) = self.book.get(sheet, cell)
                && !self.book.is_formula(sheet, cell)
            {
                texts.push(text.clone());
            }
            true
        };
        let above = (at.row.saturating_sub(PICKED_ROWS)..at.row).rev();
        let below = at.row + 1..MAX_ROWS.min(at.row.saturating_add(PICKED_ROWS));
        let _ = above.into_iter().all(&mut look);
        let _ = below.into_iter().all(&mut look);
        texts.sort_by_cached_key(|text| text.to_lowercase());
        texts.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
        texts
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, Color, StylePatch};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        let rows = [
            ("Fruit", "n"),
            ("pear", "3"),
            ("fig", "1"),
            ("Pear", "2"),
            ("fig", "4"),
        ];
        for (row, (a, b)) in rows.into_iter().enumerate() {
            s.set_cell(CellRef::new(row as u32, 0), a).unwrap();
            s.set_cell(CellRef::new(row as u32, 1), b).unwrap();
        }
        s.select(at("A4"), false);
        s.set_style(StylePatch {
            fill: Some(Some(Color::rgb(0xff_0000))),
            ..StylePatch::default()
        });
        s
    }

    fn hidden(s: &GridState) -> Vec<u32> {
        (0..6)
            .filter(|row| s.book.is_row_hidden(s.sheet(), *row))
            .collect()
    }

    #[test]
    fn a_filter_by_the_cell_turns_filtering_on_in_one_step() {
        let mut s = state();
        let undo = s.undo_len();
        s.select(at("A3"), false);
        s.filter_by_cell(CellTrait::Value).unwrap();
        assert_eq!(hidden(&s), [1, 3]);
        assert_eq!(s.undo_len(), undo + 1);
        s.undo();
        assert!(hidden(&s).is_empty() && s.auto_filter().is_none());
        s.select(at("A4"), false);
        s.filter_by_cell(CellTrait::Color).unwrap();
        assert_eq!(hidden(&s), [1, 2, 4]);
        // On the filter there is now.
        s.select(at("B4"), false);
        s.filter_by_cell(CellTrait::Value).unwrap();
        assert_eq!(hidden(&s), [1, 2, 4]);
        s.undo();
        s.undo();
        assert!(s.auto_filter().is_none());
        // Neither its heading nor an icon it does not show.
        s.select(at("A1"), false);
        assert!(s.filter_by_cell(CellTrait::Value).is_err());
        assert!(s.filter_by_cell(CellTrait::Icon).is_err());
        assert!(s.auto_filter().is_none());
        assert_eq!(s.undo_len(), undo);
    }

    #[test]
    fn cells_of_the_active_ones_colour_go_on_top() {
        let mut s = state();
        s.select(at("A4"), false);
        s.sort_like_cell(CellTrait::Color).unwrap();
        let col: Vec<_> = (0..5)
            .map(|row| s.input(CellRef::new(row, 1)).unwrap().into_owned())
            .collect();
        assert_eq!(col, ["n", "2", "3", "1", "4"]);
        s.select(at("A3"), false);
        assert!(s.sort_like_cell(CellTrait::Color).is_err());
    }

    #[test]
    fn a_column_offers_its_texts_once_each() {
        let mut s = state();
        s.set_cell(at("A7"), "apart").unwrap();
        s.select(at("A6"), false);
        assert_eq!(s.column_choices(), ["apart", "fig", "Fruit", "Pear"]);
        s.select(at("A8"), false);
        assert_eq!(s.column_choices(), ["apart"]);
        // Numbers are not offered.
        s.select(at("B6"), false);
        assert_eq!(s.column_choices(), ["n"]);
    }
}
