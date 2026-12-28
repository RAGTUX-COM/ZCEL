//! Named cell styles on the selection and in the book: giving one,
//! changing, deleting and merging them, each as one undo step.

use zcel_core::{NamedStyle, NumberFormat, StyleName, StylePart, StylePatch};

use super::styling::FormatLayers;
use super::{Change, FormatStep, GridState};

/// What Excel calls the style of a cell that has no other.
pub const NORMAL: &str = "Normal";

impl GridState {
    /// The style the active cell is in; `None` is Normal.
    pub fn active_cell_style(&self) -> Option<StyleName> {
        self.own_style(self.active).named_style
    }

    /// Puts the selection in `style`, or in Normal without one. The style
    /// gives the cells the parts it has and leaves the others; Normal has
    /// them all, so it clears what the cells had. A cell's checkbox is no
    /// part of a style and stays.
    pub fn apply_cell_style(&mut self, style: Option<&NamedStyle>) {
        if self
            .repeated({
                let style = style.cloned();
                move |s| s.apply_cell_style(style.as_ref())
            })
            .is_some()
        {
            return;
        }
        if !self.commit() {
            return;
        }
        if self.over_group(|s| s.apply_cell_style(style)) {
            return;
        }
        let previous = FormatLayers::capture(&self.book, self.sheet);
        let (patch, format) = match style {
            Some(style) => {
                let numbers = style.parts.has(StylePart::Number);
                (style.patch(), numbers.then(|| style.format.clone()))
            }
            None => {
                let clear = StylePatch {
                    checkbox: None,
                    ..StylePatch::clear()
                };
                (clear, Some(NumberFormat::general()))
            }
        };
        let areas = self.areas_to_format();
        self.book.set_style_on(self.sheet, &areas, patch);
        let rounded = self.round_to_formats(areas, |s, areas| {
            if let Some(format) = format {
                s.book.set_format_on(s.sheet, areas, format);
            }
        });
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::Layers(previous)),
            rounded,
            ..Change::at(self.view())
        });
    }

    /// Comma Style and Accounting Number Format: puts the selection in
    /// the book's style called `name` (`Comma`, `Currency`), which gives
    /// the cells its number format and leaves the rest of their look, as
    /// Excel's buttons do. In a book that has deleted the style the cells
    /// take `format` alone.
    pub fn apply_number_style(&mut self, name: &str, format: &str) {
        match self.book.named_style(name) {
            Some(style) => self.apply_cell_style(Some(&style)),
            None => self.set_number_format(NumberFormat::new(format)),
        }
    }

    /// Puts `new` in the place of the style `old` and on its cells, on
    /// every sheet; without an `old` one adds it to the book.
    pub fn change_cell_style(&mut self, old: Option<&NamedStyle>, new: NamedStyle) {
        if old == Some(&new) || !self.commit() {
            return;
        }
        let was = self.book.change_named_style(old, new);
        self.push_names(vec![FormatStep::Names(was)]);
    }

    /// Deletes `style` from the book; its cells are in Normal.
    pub fn delete_cell_style(&mut self, style: &NamedStyle) {
        if !self.commit() {
            return;
        }
        let was = self.book.delete_named_style(style);
        self.push_names(vec![FormatStep::Names(was)]);
    }

    /// The styles of `styles` that differ from the book's of that name.
    pub fn conflicting_styles(&self, styles: &[NamedStyle]) -> usize {
        let differs = |s: &&NamedStyle| {
            let here = self.book.named_style(s.name.name());
            here.is_some_and(|h| h != **s)
        };
        styles.iter().filter(differs).count()
    }

    /// Merge Styles: adds the `styles` of another book that this one has
    /// not and, with `replace`, puts the others in the place of this
    /// book's of the same names.
    pub fn merge_cell_styles(&mut self, styles: &[NamedStyle], replace: bool) {
        if !self.commit() {
            return;
        }
        let mut steps = Vec::new();
        for style in styles {
            let here = self.book.named_style(style.name.name());
            if here.as_ref().is_some_and(|h| h == style || !replace) {
                continue;
            }
            let was = self.book.change_named_style(here.as_ref(), style.clone());
            // The last change is reversed first.
            steps.insert(0, FormatStep::Names(was));
        }
        if !steps.is_empty() {
            self.push_names(steps);
        }
    }

    fn push_names(&mut self, mut steps: Vec<FormatStep>) {
        let step = if steps.len() == 1 {
            steps.remove(0)
        } else {
            FormatStep::Several(steps)
        };
        self.revision += 1;
        self.push_change(Change {
            formats: Some(step),
            ..Change::at(self.view())
        });
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, CellStyle, Color, HAlign, SheetProtection};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        GridState::new(Book::new())
    }

    fn look(s: &GridState, cell: &str) -> CellStyle {
        s.book.style_at(s.sheet(), at(cell))
    }

    fn code(s: &GridState, cell: &str) -> String {
        s.format_at(at(cell))
            .map_or_else(|| "General".to_owned(), |f| f.code().to_owned())
    }

    #[test]
    fn comma_and_accounting_put_the_cells_in_excels_styles() {
        // As `ExecuteMso("CommaStyle")` and `AccountingFormat` left a
        // bold, filled, centred cell: in the style, its look kept.
        const COMMA: &str = "#,##0.00";
        let mut s = state();
        s.set_style(StylePatch {
            bold: Some(true),
            fill: Some(Some(Color::rgb(0xFF0000))),
            h_align: Some(HAlign::Center),
            ..StylePatch::default()
        });
        s.apply_number_style("Comma", COMMA);
        let name = |s: &GridState| s.active_cell_style().map(|n| n.name().to_owned());
        assert_eq!(name(&s).as_deref(), Some("Comma"));
        let comma = s.book.named_style("Comma").unwrap();
        assert_eq!(code(&s, "A1"), comma.format.code());
        let shown = look(&s, "A1");
        assert!(shown.bold && shown.fill.is_some() && shown.h_align == HAlign::Center);
        s.apply_number_style("Currency", COMMA);
        assert_eq!(name(&s).as_deref(), Some("Currency"));
        assert!(code(&s, "A1").contains('$'));
        s.undo();
        assert_eq!(name(&s).as_deref(), Some("Comma"), "one step");
        // The style as the book has changed it is the one given.
        let mut own = comma.clone();
        own.format = NumberFormat::new("#,##0.0");
        s.change_cell_style(Some(&comma), own.clone());
        s.select(at("C1"), false);
        s.apply_number_style("Comma", COMMA);
        assert_eq!(code(&s, "C1"), "#,##0.0");
        // A book without the style gives the format alone.
        s.delete_cell_style(&own);
        s.select(at("D1"), false);
        s.apply_number_style("Comma", COMMA);
        assert_eq!(code(&s, "D1"), COMMA);
        assert_eq!(name(&s), None);
    }

    #[test]
    fn a_style_gives_its_parts_and_normal_clears() {
        let mut s = state();
        s.set_style(StylePatch {
            italic: Some(true),
            h_align: Some(HAlign::Center),
            checkbox: Some(true),
            ..StylePatch::default()
        });
        s.set_number_format(NumberFormat::new("0.0"));
        let good = s.book.named_style("Good").unwrap();
        let before = look(&s, "A1");
        let undo = s.undo_len();
        s.apply_cell_style(Some(&good));
        assert_eq!(s.undo_len(), undo + 1);
        assert_eq!(s.active_cell_style(), Some(good.name));
        let is = look(&s, "A1");
        assert!(!is.italic && is.fill == good.look.fill);
        assert_eq!(
            (is.h_align, code(&s, "A1").as_str()),
            (HAlign::Center, "0.0")
        );
        // Percent changes the number format alone.
        let percent = s.book.named_style("percent").unwrap();
        s.apply_cell_style(Some(&percent));
        assert_eq!(look(&s, "A1").fill, good.look.fill);
        assert_eq!(code(&s, "A1"), "0%");
        s.apply_cell_style(None);
        let plain = CellStyle {
            checkbox: true,
            ..CellStyle::default()
        };
        assert_eq!((look(&s, "A1"), code(&s, "A1")), (plain, "General".into()));
        for _ in 0..3 {
            s.undo();
        }
        assert_eq!((look(&s, "A1"), code(&s, "A1")), (before, "0.0".into()));
        s.redo();
        assert_eq!(s.active_cell_style(), Some(good.name));
    }

    #[test]
    fn changing_and_deleting_a_style_reach_every_sheet_and_undo() {
        let mut s = state();
        let first = s.sheet();
        let mine = NamedStyle::new("Mine", CellStyle::default(), NumberFormat::new("0.00"));
        s.change_cell_style(None, mine.clone());
        s.apply_cell_style(Some(&mine));
        let other = s.book.add_sheet(None, None).unwrap();
        let mut new = mine.clone();
        new.look.fill = Some(Color::rgb(0x00FF00));
        new.name = StyleName::named("Yours");
        s.switch_sheet(other);
        s.change_cell_style(Some(&mine), new.clone());
        let there = |s: &GridState| s.book.style_at(first, at("A1"));
        assert_eq!(there(&s).named_style, Some(new.name));
        assert_eq!(there(&s).fill, new.look.fill);
        s.delete_cell_style(&new);
        assert_eq!(there(&s), CellStyle::default());
        assert_eq!(s.book.named_styles(), []);
        s.undo();
        assert_eq!(there(&s).named_style, Some(new.name));
        s.undo();
        assert_eq!(there(&s).named_style, Some(mine.name));
        assert_eq!(s.book.named_styles(), std::slice::from_ref(&mine));
        s.redo();
        s.redo();
        assert_eq!(there(&s), CellStyle::default());
    }

    #[test]
    fn merging_asks_about_what_differs_and_is_one_step() {
        let mut s = state();
        let mut good = s.book.named_style("Good").unwrap();
        s.apply_cell_style(Some(&good));
        let was = good.clone();
        good.look.bold = true;
        let new = NamedStyle::new("New", CellStyle::default(), NumberFormat::general());
        let theirs = [
            good.clone(),
            new.clone(),
            s.book.named_style("Bad").unwrap(),
        ];
        assert_eq!(s.conflicting_styles(&theirs), 1);
        let undo = s.undo_len();
        s.merge_cell_styles(&theirs, false);
        assert_eq!(s.book.named_style("Good"), Some(was.clone()));
        assert_eq!(s.book.named_style("new"), Some(new.clone()));
        s.undo();
        s.merge_cell_styles(&theirs, true);
        assert_eq!(s.undo_len(), undo + 1);
        assert!(look(&s, "A1").bold);
        s.undo();
        assert!(!look(&s, "A1").bold);
        assert_eq!(s.book.named_style("New"), None);
        assert_eq!(s.book.named_style("Good"), Some(was));
    }

    #[test]
    fn a_protected_sheet_keeps_its_styles() {
        let mut s = state();
        let good = s.book.named_style("Good").unwrap();
        s.apply_cell_style(Some(&good));
        s.protect_sheet(SheetProtection::default(), "");
        s.apply_cell_style(None);
        s.delete_cell_style(&good);
        assert_eq!(look(&s, "A1").named_style, Some(good.name));
        assert_eq!(s.book.named_style("Good"), Some(good));
    }
}
