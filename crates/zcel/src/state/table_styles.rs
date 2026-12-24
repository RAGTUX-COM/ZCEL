//! The workbook's own table and PivotTable styles: making, changing,
//! deleting one and choosing the default, each as one undo step.

use zcel_core::{TableStyleDef, TableStyleError, TableStylesSnapshot};

use super::{Change, FormatStep, GridState};

impl GridState {
    fn table_styles_changed(&mut self, was: TableStylesSnapshot) {
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::TableStyles(Box::new(was))),
            ..Change::at(self.view())
        });
    }

    /// Puts `style` among the workbook's own table styles: a new one, or
    /// with `old` in place of the style of that name, whose tables follow
    /// it under a new name. With `default` it becomes the style new
    /// tables are given, or with `pivot` new PivotTables.
    /// One undo step.
    pub fn save_table_style(
        &mut self,
        old: Option<&str>,
        style: TableStyleDef,
        default: bool,
        pivot: bool,
    ) -> Result<(), TableStyleError> {
        if !self.commit() {
            return Ok(());
        }
        let name = style.name.clone();
        let was = match old {
            Some(old) => self.book.change_table_style(old, style)?,
            None => self.book.add_table_style(style)?,
        };
        if default {
            self.book.set_default_table_style(&name, pivot);
        }
        self.table_styles_changed(was);
        Ok(())
    }

    /// Deletes the workbook's own table style called `name`; the tables
    /// in it take the default style. One undo step.
    pub fn delete_table_style(&mut self, name: &str) -> Result<(), TableStyleError> {
        if !self.commit() {
            return Ok(());
        }
        let was = self.book.delete_table_style(name)?;
        self.table_styles_changed(was);
        Ok(())
    }

    /// Makes the style called `name` the one new tables are given, or
    /// with `pivot` new PivotTables. One undo step.
    pub fn set_default_table_style(&mut self, name: &str, pivot: bool) {
        let is = if pivot {
            self.book.default_pivot_style()
        } else {
            self.book.default_table_style()
        };
        if is.eq_ignore_ascii_case(name) || !self.commit() {
            return;
        }
        let was = self.book.set_default_table_style(name, pivot);
        self.table_styles_changed(was);
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{
        Book, CellRange, CellRef, Color, DEFAULT_TABLE_STYLE, StylePatch, TableElement, TableFormat,
    };

    use super::*;

    fn filled(name: &str, rgb: u32) -> TableStyleDef {
        let mut style = TableStyleDef {
            name: name.to_owned(),
            for_pivots: false,
            ..TableStyleDef::default()
        };
        let format = TableFormat {
            patch: StylePatch {
                fill: Some(Some(Color::rgb(rgb))),
                ..StylePatch::default()
            },
            ..TableFormat::default()
        };
        style.set_element(TableElement::WholeTable, Some(format));
        style
    }

    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, text) in [("A1", "a"), ("B1", "b"), ("A2", "1"), ("B2", "2")] {
            book.set_input(sheet, cell.parse().unwrap(), text).unwrap();
        }
        let mut state = GridState::new(book);
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
        state.insert_table(range, true).unwrap();
        state
    }

    fn style_of(state: &GridState) -> String {
        let table = &state.book.tables()[0];
        table.style.as_ref().unwrap().name.clone()
    }

    #[test]
    fn a_style_made_changed_and_deleted_is_an_undo_step_each() {
        let mut s = state();
        assert_eq!(style_of(&s), DEFAULT_TABLE_STYLE);
        s.save_table_style(None, filled("Mine", 1), true, false)
            .unwrap();
        assert_eq!(s.book.default_table_style(), "Mine");
        s.set_table_style("Mine").unwrap();
        s.save_table_style(Some("Mine"), filled("Yours", 2), false, false)
            .unwrap();
        assert_eq!(style_of(&s), "Yours");
        s.delete_table_style("Yours").unwrap();
        assert_eq!(style_of(&s), DEFAULT_TABLE_STYLE);
        assert!(s.book.table_looks().custom.is_empty());

        s.undo();
        assert_eq!(style_of(&s), "Yours");
        assert_eq!(s.book.default_table_style(), "Yours");
        s.undo();
        assert_eq!(style_of(&s), "Mine");
        assert!(s.book.own_table_style("Yours").is_none());
        s.undo();
        s.undo();
        assert!(s.book.table_looks().custom.is_empty());
        assert_eq!(s.book.default_table_style(), DEFAULT_TABLE_STYLE);
        for _ in 0..4 {
            s.redo();
        }
        assert_eq!(style_of(&s), DEFAULT_TABLE_STYLE);
        assert!(s.book.table_looks().custom.is_empty());

        // A name taken changes nothing and leaves no step.
        s.save_table_style(None, filled("One", 1), false, false)
            .unwrap();
        let steps = s.undo_len();
        assert_eq!(
            s.save_table_style(None, filled("one", 2), false, false),
            Err(TableStyleError::NameTaken)
        );
        assert_eq!(s.undo_len(), steps);
    }

    #[test]
    fn a_new_table_is_in_the_default_style() {
        let mut s = state();
        s.save_table_style(None, filled("Mine", 1), false, false)
            .unwrap();
        s.set_default_table_style("Mine", false);
        let steps = s.undo_len();
        s.set_default_table_style("mine", false);
        assert_eq!(s.undo_len(), steps, "already the default");
        for (cell, text) in [("D1", "c"), ("D2", "3")] {
            let at: CellRef = cell.parse().unwrap();
            s.book.set_input(s.sheet(), at, text).unwrap();
        }
        let range = CellRange::new(CellRef::new(0, 3), CellRef::new(1, 3));
        s.insert_table(range, true).unwrap();
        let made = s.book.tables().last().unwrap();
        assert_eq!(made.style.as_ref().unwrap().name, "Mine");
        s.undo();
        s.undo();
        assert_eq!(s.book.default_table_style(), DEFAULT_TABLE_STYLE);
    }
}
