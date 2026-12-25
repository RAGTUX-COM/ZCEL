//! The rows of the Navigation pane and what going to one does. The things
//! on a sheet are the engine's list (`Book::sheet_contents`); here are
//! which of them the pane shows, by the sheets that are open in it and
//! by what is searched for.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use zcel_core::{Axis, SheetId, SheetItem, SheetItemPlace, SheetVisibility};

use super::GridState;

/// The things listed of each sheet, as last read.
pub type SheetLists = HashMap<SheetId, Rc<Vec<SheetItem>>>;

/// The things of one sheet the pane shows, at most: the rest is found by
/// searching.
const MOST: usize = 300;

/// A row of the Navigation pane.
#[derive(Debug, Clone, PartialEq)]
pub enum NavRow {
    Sheet {
        sheet: SheetId,
        name: String,
        /// The sheet is hidden: its row is greyed.
        hidden: bool,
        /// The sheet shown in the window.
        active: bool,
        /// What is on it is listed under it.
        open: bool,
    },
    Item {
        sheet: SheetId,
        item: SheetItem,
    },
    /// So many more things on the sheet than the pane shows.
    More {
        sheet: SheetId,
        count: usize,
    },
}

impl GridState {
    /// The sheets the pane lists, in the order of their tabs: those that
    /// are "very hidden" and chart sheets are left out, as Excel leaves
    /// them.
    pub fn nav_sheets(&self) -> Vec<SheetId> {
        let mut sheets = self.book.sheet_ids();
        sheets.retain(|s| {
            self.book.sheet_visibility(*s) != SheetVisibility::VeryHidden
                && !self.book.is_chart_sheet(*s)
        });
        sheets
    }

    /// The pane's rows: each sheet, under it what is on it (`lists`)
    /// when it is in `open`. With something in `search`, the things whose
    /// names hold it and their sheets, all open, and the sheets whose own
    /// names do.
    pub fn nav_rows(
        &self,
        lists: &SheetLists,
        open: &HashSet<SheetId>,
        search: &str,
    ) -> Vec<NavRow> {
        let wanted = search.trim().to_lowercase();
        let matches = |name: &str| name.to_lowercase().contains(&wanted);
        let mut rows = Vec::new();
        for sheet in self.nav_sheets() {
            let name = self.book.sheet_name(sheet).to_owned();
            let open = !wanted.is_empty() || open.contains(&sheet);
            let items: Vec<&SheetItem> = lists
                .get(&sheet)
                .filter(|_| open)
                .into_iter()
                .flat_map(|list| list.iter())
                .filter(|item| matches(&item.name))
                .collect();
            if items.is_empty() && !matches(&name) {
                continue;
            }
            rows.push(NavRow::Sheet {
                sheet,
                name,
                hidden: self.book.sheet_visibility(sheet) != SheetVisibility::Visible,
                active: sheet == self.sheet,
                open,
            });
            let count = items.len().saturating_sub(MOST);
            rows.extend(items.into_iter().take(MOST).map(|item| NavRow::Item {
                sheet,
                item: item.clone(),
            }));
            if count > 0 {
                rows.push(NavRow::More { sheet, count });
            }
        }
        rows
    }

    /// Goes to a sheet, or to a thing on it: its cells are selected, or
    /// the drawing is and is scrolled to. A hidden sheet cannot be gone
    /// to.
    pub fn go_to_item(
        &mut self,
        sheet: SheetId,
        place: Option<SheetItemPlace>,
    ) -> Result<(), String> {
        if !self.book.contains_sheet(sheet) {
            return Ok(());
        }
        if self.book.sheet_visibility(sheet) != SheetVisibility::Visible {
            let name = self.book.sheet_name(sheet);
            return Err(format!(
                "\"{name}\" is hidden. Unhide the sheet to go to it."
            ));
        }
        if !self.commit() {
            return Ok(());
        }
        self.switch_sheet(sheet);
        match place {
            None => {}
            Some(SheetItemPlace::Cells(range)) => {
                self.drawing = None;
                self.select_range(range);
            }
            Some(SheetItemPlace::Drawing(id)) => {
                self.select_drawing(Some(id));
                self.show_selected_drawing();
            }
        }
        Ok(())
    }

    /// Scrolls so that the selected drawing's top-left corner is in view.
    fn show_selected_drawing(&mut self) {
        let Some(anchor) = self.selected_drawing().map(|d| d.anchor) else {
            return;
        };
        let rect = self.drawing_rect(&anchor);
        let from = anchor.from();
        let (row, col) = from.map_or((0, 0), |m| (m.row, m.col));
        if rect.y < 0. || rect.y >= self.viewport_height() {
            self.scroll_to(Axis::Rows, row);
        }
        if rect.x < 0. || rect.x >= self.viewport_width() {
            self.scroll_to(Axis::Cols, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Anchor, Book, CellRef, DrawingKind, LoadedDrawing, Marker, SheetItemKind};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A book of a sheet with cells and a shape, a hidden one, an empty
    /// one and one very hidden.
    fn state() -> GridState {
        let mut book = Book::new();
        let first = book.first_sheet();
        book.set_input(first, at("B2"), "1").unwrap();
        book.set_input(first, at("F9"), "1").unwrap();
        book.define_name("Rate", None, "=Sheet1!$D$4").unwrap();
        book.load_drawings(
            first,
            vec![LoadedDrawing {
                name: "Oval 1".to_owned(),
                description: None,
                anchor: Anchor::OneCell {
                    from: Marker {
                        row: 200,
                        col: 40,
                        ..Marker::default()
                    },
                    size: (9525, 9525),
                },
                kind: DrawingKind::Other("sp".into()),
                hidden: false,
                xml: "<xdr:cNvPr id=\"2\" name=\"Oval 1\"/>".into(),
            }],
        );
        for (name, visibility) in [
            ("Hidden", SheetVisibility::Hidden),
            ("Empty", SheetVisibility::Visible),
            ("Secret", SheetVisibility::VeryHidden),
        ] {
            let sheet = book.add_sheet(Some(name), None).unwrap();
            book.set_sheet_visibility(sheet, visibility).unwrap();
        }
        let mut state = GridState::new(book);
        state.set_viewport(400., 600.);
        state
    }

    fn lists(s: &GridState) -> SheetLists {
        s.nav_sheets()
            .into_iter()
            .map(|sheet| (sheet, Rc::new(s.book.sheet_contents(sheet))))
            .collect()
    }

    /// The rows as text: a sheet's name with `-` when open and `+` when
    /// not, `(hidden)` or `*` for the one shown.
    fn rows(s: &GridState, open: &[SheetId], search: &str) -> Vec<String> {
        let open = open.iter().copied().collect();
        s.nav_rows(&lists(s), &open, search)
            .into_iter()
            .map(|row| match row {
                NavRow::Sheet {
                    name,
                    hidden,
                    active,
                    open,
                    ..
                } => format!(
                    "{}{name}{}{}",
                    if open { "-" } else { "+" },
                    if active { "*" } else { "" },
                    if hidden { "(hidden)" } else { "" }
                ),
                NavRow::Item { item, .. } => item.name,
                NavRow::More { count, .. } => format!("{count} more"),
            })
            .collect()
    }

    #[test]
    fn the_sheets_open_list_what_is_on_them_and_a_search_opens_all() {
        let s = state();
        assert_eq!(rows(&s, &[], ""), ["+Sheet1*", "+Hidden(hidden)", "+Empty"]);
        assert_eq!(
            rows(&s, &[s.sheet()], ""),
            [
                "-Sheet1*",
                "Sheet1!B2",
                "Rate",
                "Sheet1!F9",
                "Oval 1",
                "+Hidden(hidden)",
                "+Empty",
            ]
        );
        assert_eq!(rows(&s, &[], "ov"), ["-Sheet1*", "Oval 1"]);
        assert_eq!(rows(&s, &[], " HID "), ["-Hidden(hidden)"]);
        assert!(rows(&s, &[], "nothing").is_empty());
    }

    #[test]
    fn a_long_list_is_cut_and_says_so() {
        let mut s = state();
        let sheet = s.sheet();
        for row in 0..400 {
            let cell = CellRef::new(300 + row * 2, 0);
            s.book.set_input(sheet, cell, "1").unwrap();
        }
        let shown = rows(&s, &[sheet], "");
        assert_eq!(shown.len(), 1 + MOST + 1 + 2);
        assert_eq!(shown[1 + MOST], "104 more");
    }

    #[test]
    fn going_to_a_row_selects_its_cells_or_its_drawing() {
        let mut s = state();
        let first = s.sheet();
        let items = s.book.sheet_contents(first);
        let sheets = s.nav_sheets();
        s.go_to_item(sheets[2], None).unwrap();
        assert_eq!(s.sheet(), sheets[2]);
        let name = items
            .iter()
            .find(|i| i.kind == SheetItemKind::Name)
            .unwrap();
        s.go_to_item(first, Some(name.place)).unwrap();
        assert_eq!((s.sheet(), s.active()), (first, at("D4")));
        let shape = items
            .iter()
            .find(|i| i.kind == SheetItemKind::Shape)
            .unwrap();
        s.go_to_item(first, Some(shape.place)).unwrap();
        assert_eq!(s.selected_drawing().unwrap().name, "Oval 1");
        assert_eq!(s.active(), at("D4"), "the cells selected stay");
        let anchor = s.selected_drawing().unwrap().anchor;
        let rect = s.drawing_rect(&anchor);
        assert!(rect.x >= 0. && rect.x < s.viewport_width(), "{rect:?}");
        assert!(rect.y >= 0. && rect.y < s.viewport_height(), "{rect:?}");
        assert!(s.go_to_item(sheets[1], None).is_err());
        assert_eq!(s.sheet(), first);
    }

    #[test]
    fn a_chart_sheet_is_not_listed() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let chart = book.add_sheet(Some("Chart1"), None).unwrap();
        book.set_chart_sheet(chart);
        assert_eq!(GridState::new(book).nav_sheets(), [first]);
    }
}
