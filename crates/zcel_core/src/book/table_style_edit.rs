//! The workbook's own table and PivotTable styles, made, changed, copied,
//! deleted and made the default as Excel's New Table Style, Modify,
//! Duplicate, Delete and Set As Default do. What Excel does to the tables
//! in a style that goes was read over COM
//! (`tools/oracle/windows/make-table-styles.ps1`): they take the
//! workbook's default style, and a default that goes is Excel's own
//! again.

use super::table_styles::{
    DEFAULT_PIVOT_STYLE, DEFAULT_TABLE_STYLE, TableLooks, TableStyleDef, builtin_pivot_styles,
    builtin_table_styles,
};
use super::{Book, PivotStyleInfo};

/// The most characters Excel takes in a table style's name.
const NAME_LIMIT: usize = 255;

/// Why a table style cannot be made, changed or deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableStyleError {
    /// The name is empty.
    NoName,
    /// The name is longer than Excel takes.
    NameTooLong,
    /// Another of the workbook's own styles has the name.
    NameTaken,
    /// The workbook has no style of its own by the name.
    NoSuchStyle,
}

impl TableStyleError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoName => "You must enter a name for the style.",
            Self::NameTooLong => "The style's name is too long: it can have 255 characters.",
            Self::NameTaken => "A style with this name already exists. Enter a different name.",
            Self::NoSuchStyle => "The workbook has no style of its own by that name.",
        }
    }
}

/// The workbook's table styles and the styles its tables and PivotTables
/// were in, for [`Book::swap_table_styles`].
#[derive(Debug, Clone, PartialEq)]
pub struct TableStylesSnapshot {
    looks: TableLooks,
    /// Each table's style, by the table's name.
    tables: Vec<(String, Option<String>)>,
    /// Each PivotTable's style, in the tables' order.
    pivots: Vec<Option<String>>,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Book {
    /// The workbook's own style called `name`, ignoring case.
    pub fn own_table_style(&self, name: &str) -> Option<&TableStyleDef> {
        let own = &self.table_looks.custom;
        own.iter().find(|s| same(&s.name, name))
    }

    /// Whether `name` is a style Excel has built in, for tables or for
    /// PivotTables, which cannot be changed or deleted.
    pub fn is_builtin_table_style(&self, name: &str) -> bool {
        self.own_table_style(name).is_none()
            && builtin_table_styles()
                .chain(builtin_pivot_styles())
                .any(|n| same(n, name))
    }

    /// A name for a copy of the style `name`, as Excel's Duplicate
    /// offers: the name and the first number from 2 that makes it new.
    pub fn table_style_copy_name(&self, name: &str) -> String {
        (2..)
            .map(|n| format!("{name} {n}"))
            .find(|n| self.own_table_style(n).is_none())
            .expect("a number not yet used")
    }

    /// A name for a new style, as Excel's New Table Style offers:
    /// `Table Style 1` (or `PivotTable Style 1`) with the first number
    /// that makes it new.
    pub fn new_table_style_name(&self, pivot: bool) -> String {
        let kind = if pivot { "PivotTable" } else { "Table" };
        (1..)
            .map(|n| format!("{kind} Style {n}"))
            .find(|n| self.own_table_style(n).is_none())
            .expect("a number not yet used")
    }

    fn check_style_name(&self, name: &str, but: Option<&str>) -> Result<(), TableStyleError> {
        if name.trim().is_empty() {
            return Err(TableStyleError::NoName);
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(TableStyleError::NameTooLong);
        }
        match self.own_table_style(name) {
            Some(other) if !but.is_some_and(|but| same(but, &other.name)) => {
                Err(TableStyleError::NameTaken)
            }
            _ => Ok(()),
        }
    }

    /// Adds `style` to the workbook's own. Returns the styles as they
    /// were, to take it away again.
    pub fn add_table_style(
        &mut self,
        style: TableStyleDef,
    ) -> Result<TableStylesSnapshot, TableStyleError> {
        self.check_style_name(&style.name, None)?;
        let was = self.table_styles_snapshot();
        self.table_looks.custom.push(style);
        self.appearance_changed();
        Ok(was)
    }

    /// Puts `style` in place of the workbook's own style called `name`.
    /// Under a new name, the tables and PivotTables in the style and the
    /// defaults follow it.
    pub fn change_table_style(
        &mut self,
        name: &str,
        style: TableStyleDef,
    ) -> Result<TableStylesSnapshot, TableStyleError> {
        let own = &self.table_looks.custom;
        let at = own.iter().position(|s| same(&s.name, name));
        let at = at.ok_or(TableStyleError::NoSuchStyle)?;
        self.check_style_name(&style.name, Some(name))?;
        let was = self.table_styles_snapshot();
        let new = style.name.clone();
        self.table_looks.custom[at] = style;
        if new != name {
            self.move_table_style(name, Some(&new));
            let looks = &mut *self.table_looks;
            for default in [&mut looks.default_table, &mut looks.default_pivot] {
                if default.as_deref().is_some_and(|d| same(d, name)) {
                    *default = Some(new.clone());
                }
            }
        }
        self.appearance_changed();
        Ok(was)
    }

    /// Deletes the workbook's own style called `name`. Tables and
    /// PivotTables in it take the workbook's default style, and a default
    /// that was it is Excel's again.
    pub fn delete_table_style(
        &mut self,
        name: &str,
    ) -> Result<TableStylesSnapshot, TableStyleError> {
        let own = &self.table_looks.custom;
        let at = own.iter().position(|s| same(&s.name, name));
        let at = at.ok_or(TableStyleError::NoSuchStyle)?;
        let was = self.table_styles_snapshot();
        self.table_looks.custom.remove(at);
        let looks = &mut *self.table_looks;
        for default in [&mut looks.default_table, &mut looks.default_pivot] {
            if default.as_deref().is_some_and(|d| same(d, name)) {
                *default = None;
            }
        }
        self.move_table_style(name, None);
        self.appearance_changed();
        Ok(was)
    }

    /// Makes the style called `name` the one new tables are given, or
    /// with `pivot` new PivotTables.
    pub fn set_default_table_style(&mut self, name: &str, pivot: bool) -> TableStylesSnapshot {
        let was = self.table_styles_snapshot();
        let excels = if pivot {
            DEFAULT_PIVOT_STYLE
        } else {
            DEFAULT_TABLE_STYLE
        };
        let own = self.own_table_style(name).is_some();
        let named = (own || !same(name, excels)).then(|| name.to_owned());
        if pivot {
            self.table_looks.default_pivot = named;
        } else {
            self.table_looks.default_table = named;
        }
        was
    }

    /// Moves the tables and PivotTables in the style `from` to the style
    /// `to`, or to the workbook's defaults.
    fn move_table_style(&mut self, from: &str, to: Option<&str>) {
        let table = to.unwrap_or(self.default_table_style()).to_owned();
        let pivot = to.unwrap_or(self.default_pivot_style()).to_owned();
        for t in &mut self.tables {
            if let Some(info) = &mut t.style
                && same(&info.name, from)
            {
                info.name.clone_from(&table);
            }
        }
        for index in 0..self.pivots.len() {
            let name = self.pivots[index].style.name.as_deref();
            if name.is_some_and(|n| same(n, from)) {
                self.name_pivot_style(index, Some(pivot.clone()));
            }
        }
    }

    fn name_pivot_style(&mut self, index: usize, name: Option<String>) {
        let style = PivotStyleInfo {
            name,
            ..self.pivots[index].style.clone()
        };
        self.set_pivot_style(index, style);
    }

    fn table_styles_snapshot(&self) -> TableStylesSnapshot {
        let style = |t: &super::Table| t.style.as_ref().map(|s| s.name.clone());
        TableStylesSnapshot {
            looks: (*self.table_looks).clone(),
            tables: self
                .tables
                .iter()
                .map(|t| (t.name.clone(), style(t)))
                .collect(),
            pivots: self.pivots.iter().map(|p| p.style.name.clone()).collect(),
        }
    }

    /// Gives the workbook back the table styles of `snapshot`, and its
    /// tables and PivotTables the styles they were in; returns those it
    /// has now, to change them back.
    pub fn swap_table_styles(&mut self, snapshot: TableStylesSnapshot) -> TableStylesSnapshot {
        let now = self.table_styles_snapshot();
        // The theme's colours are the book's, not the snapshot's.
        let theme = std::mem::take(&mut self.table_looks.theme);
        *self.table_looks = snapshot.looks;
        self.table_looks.theme = theme;
        for (name, style) in snapshot.tables {
            let table = self.tables.iter_mut().find(|t| t.name == name);
            if let (Some(info), Some(style)) = (table.and_then(|t| t.style.as_mut()), style) {
                info.name = style;
            }
        }
        for (index, style) in snapshot.pivots.into_iter().enumerate() {
            let is = self.pivots.get(index).map(|p| &p.style.name);
            if is.is_some_and(|is| *is != style) {
                self.name_pivot_style(index, style);
            }
        }
        self.appearance_changed();
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CellRange, CellRef, Color, SheetId, StylePatch, Table, TableColumn, TableElement,
        TableFormat, TableStyleInfo,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn filled(name: &str, rgb: u32) -> TableStyleDef {
        let format = TableFormat {
            patch: StylePatch {
                fill: Some(Some(Color::rgb(rgb))),
                ..StylePatch::default()
            },
            ..TableFormat::default()
        };
        TableStyleDef {
            name: name.to_owned(),
            elements: vec![(TableElement::WholeTable, 1, format)],
            for_tables: true,
            for_pivots: false,
            ..TableStyleDef::default()
        }
    }

    /// A book with a table over A1:B3 in the style `style`.
    fn book(style: &str) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, v) in [("A1", "a"), ("B1", "b")] {
            book.set_input(s, at(cell), v).unwrap();
        }
        let columns = ["a", "b"].map(|n| TableColumn {
            name: n.into(),
            ..TableColumn::default()
        });
        let range = CellRange::new(at("A1"), at("B3"));
        let mut table = Table::new(s, "T", range, columns.to_vec());
        table.style = Some(TableStyleInfo {
            name: style.into(),
            first_column: false,
            last_column: false,
            row_stripes: true,
            column_stripes: false,
        });
        book.add_table(table).unwrap();
        (book, s)
    }

    fn fill(book: &Book, s: SheetId) -> Option<u32> {
        let look = book.table_look(s, at("A2"))?;
        look.fill.flatten().map(Color::to_rgb)
    }

    fn style_of(book: &Book) -> String {
        book.table_named("T").unwrap().style.clone().unwrap().name
    }

    #[test]
    fn a_style_is_made_changed_renamed_and_deleted() {
        let (mut book, s) = book("Mine");
        assert_eq!(fill(&book, s), None, "no such style yet");
        let made = book.add_table_style(filled("Mine", 0x112233)).unwrap();
        assert_eq!(fill(&book, s), Some(0x112233));
        assert_eq!(book.table_style_names().last().unwrap(), "Mine");
        assert!(!book.pivot_style_names().contains(&"Mine".to_owned()));

        // Changed under a new name, the table follows; so does the default.
        book.set_default_table_style("mine", false);
        assert_eq!(book.default_table_style(), "mine");
        book.change_table_style("mine", filled("Yours", 0x445566))
            .unwrap();
        assert_eq!(style_of(&book), "Yours");
        assert_eq!(fill(&book, s), Some(0x445566));
        assert_eq!(book.default_table_style(), "Yours");
        assert!(book.own_table_style("Mine").is_none());

        // Deleted, the table is in the default style, which is Excel's
        // again as the default was the style.
        let deleted = book.delete_table_style("Yours").unwrap();
        assert_eq!(style_of(&book), DEFAULT_TABLE_STYLE);
        assert_eq!(book.default_table_style(), DEFAULT_TABLE_STYLE);
        assert!(book.table_looks().custom.is_empty());

        // Undone and done again.
        let again = book.swap_table_styles(deleted);
        assert_eq!(style_of(&book), "Yours");
        assert_eq!(book.default_table_style(), "Yours");
        assert_eq!(fill(&book, s), Some(0x445566));
        book.swap_table_styles(again);
        assert_eq!(style_of(&book), DEFAULT_TABLE_STYLE);
        book.swap_table_styles(made);
        assert!(book.table_looks().custom.is_empty());
    }

    #[test]
    fn a_deleted_style_leaves_its_tables_in_the_workbooks_default() {
        let (mut book, _) = book("Mine");
        book.add_table_style(filled("Mine", 1)).unwrap();
        book.add_table_style(filled("Other", 2)).unwrap();
        book.set_default_table_style("Other", false);
        book.delete_table_style("Mine").unwrap();
        assert_eq!(style_of(&book), "Other");
        assert_eq!(book.default_table_style(), "Other");
        // Excel's own default is no name of the workbook's.
        book.set_default_table_style(DEFAULT_TABLE_STYLE, false);
        assert_eq!(book.table_looks().default_table, None);
        book.set_default_table_style("PivotStyleMedium2", true);
        assert_eq!(book.default_pivot_style(), "PivotStyleMedium2");
    }

    #[test]
    fn names_are_checked_as_excel_checks_them() {
        let (mut book, _) = book("Mine");
        book.add_table_style(filled("Mine", 1)).unwrap();
        let add = |book: &mut Book, name: &str| book.add_table_style(filled(name, 2)).err();
        assert_eq!(add(&mut book, "mine"), Some(TableStyleError::NameTaken));
        assert_eq!(add(&mut book, " "), Some(TableStyleError::NoName));
        let long = "x".repeat(256);
        assert_eq!(add(&mut book, &long), Some(TableStyleError::NameTooLong));
        // A built-in style's name is free, as in Excel, and the style of
        // the workbook's own is then the one the name means.
        assert!(book.is_builtin_table_style("tablestylemedium2"));
        assert_eq!(add(&mut book, "TableStyleMedium2"), None);
        assert!(!book.is_builtin_table_style("TableStyleMedium2"));
        assert_eq!(
            book.change_table_style("Nope", filled("X", 1)).err(),
            Some(TableStyleError::NoSuchStyle)
        );
        assert_eq!(
            book.change_table_style("Mine", filled("TableStyleMedium2", 1))
                .err(),
            Some(TableStyleError::NameTaken)
        );
        // A change may keep the name, in another case too.
        assert!(book.change_table_style("Mine", filled("MINE", 3)).is_ok());
        assert_eq!(book.table_style_copy_name("MINE"), "MINE 2");
        book.add_table_style(filled("MINE 2", 1)).unwrap();
        assert_eq!(book.table_style_copy_name("mine"), "mine 3");
        assert_eq!(book.new_table_style_name(false), "Table Style 1");
        assert_eq!(book.new_table_style_name(true), "PivotTable Style 1");
    }

    #[test]
    fn elements_are_set_cleared_and_ordered_as_excel_writes_them() {
        let mut style = filled("S", 1);
        let bold = TableFormat {
            patch: StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            },
            ..TableFormat::default()
        };
        style.set_element(TableElement::FirstRowStripe, Some(bold));
        style.set_element(TableElement::HeaderRow, Some(bold));
        style.set_element(TableElement::WholeTable, None);
        style.set_element(TableElement::LastColumn, None);
        assert_eq!(style.element(TableElement::WholeTable), None);
        assert_eq!(style.element(TableElement::HeaderRow), Some((1, bold)));
        let order: Vec<TableElement> = style.in_order().iter().map(|e| e.0).collect();
        assert_eq!(
            order,
            [TableElement::HeaderRow, TableElement::FirstRowStripe]
        );
    }
}
