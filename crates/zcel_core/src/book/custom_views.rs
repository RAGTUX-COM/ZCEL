//! Custom views: named records of how every sheet of the book is looked
//! at (zoom, gridlines, panes, selection, which sheets show) and, when
//! asked for, how it prints and which rows and columns are hidden or
//! filtered out, to go back to at once. Each sheet's part moves with its
//! rows and columns and goes with the sheet.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};

use super::print::PrintNames;
use super::{AutoFilter, Book, Grid, LineSet, LineSplit, SheetView};
use crate::print::PageSetup;
use crate::{Axis, CellRange, CellRef, Frozen, LineEdit, PaneSplit, SheetId, SheetVisibility};

/// A custom view, but for the sheets' parts ([`Book::sheet_custom_view`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomView {
    pub name: String,
    /// The GUID that ties the sheets' parts to it, in braces.
    pub id: String,
    /// It has the print settings.
    pub print: bool,
    /// It has the hidden rows and columns and the filters.
    pub hidden: bool,
    /// The sheet in front.
    pub active: Option<SheetId>,
    /// What else a file says of it, such as the window's place, by
    /// attribute.
    pub other: Vec<(String, String)>,
}

/// The rows and columns a custom view hides on a sheet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HiddenView {
    /// Hidden by someone; none are recorded while a filter hides rows.
    pub rows: LineSet,
    pub cols: LineSet,
    pub filter: Option<AutoFilter>,
}

/// How a custom view shows one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetCustomView {
    pub view: SheetView,
    /// Every area selected, when several are ([`Book::selection_areas`]).
    pub areas: Vec<CellRange>,
    pub frozen: Frozen,
    /// The first frozen cell Excel shows: it can freeze a sheet scrolled
    /// past its first rows, which zcel then shows with the others.
    pub frozen_from: CellRef,
    pub split: Option<LineSplit>,
    /// In percent.
    pub zoom: u16,
    pub gridlines: bool,
    pub headings: bool,
    pub zeros: bool,
    pub formulas: bool,
    pub visibility: SheetVisibility,
    /// When the view has the print settings.
    pub print: Option<Box<PageSetup>>,
    /// When the view has the hidden rows and columns.
    pub hidden: Option<HiddenView>,
    /// What else a file says of it, by attribute.
    pub other: Vec<(String, String)>,
}

/// All that showing, adding or deleting a custom view changes, to put
/// back with [`Book::swap_views`].
#[derive(Debug, Clone)]
pub struct ViewsSnapshot {
    views: Vec<CustomView>,
    /// The sheet in front, when a view was shown.
    active: Option<Option<SheetId>>,
    sheets: Vec<SheetSnapshot>,
}

#[derive(Debug, Clone)]
struct SheetSnapshot {
    id: SheetId,
    now: Option<LookSnapshot>,
    views: BTreeMap<String, SheetCustomView>,
}

/// How a sheet is looked at, for when a view was shown.
#[derive(Debug, Clone)]
struct LookSnapshot {
    look: SheetCustomView,
    /// To the pixel, unlike in a view.
    split: Option<PaneSplit>,
    /// Those a filter hides are among them, unlike in a view.
    hidden_rows: LineSet,
    /// What the print area and titles made of a formula were, which a
    /// view has as ranges.
    print_names: PrintNames,
}

/// A new GUID as files write them.
pub fn new_guid() -> String {
    // The standard library's hasher is keyed at random.
    let random = || std::hash::RandomState::new().build_hasher().finish();
    let (a, b) = (random(), random());
    format!(
        "{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

impl Book {
    /// The custom views, the newest first, as files list them.
    pub fn custom_views(&self) -> &[CustomView] {
        &self.custom_views
    }

    /// Puts the views a file has in place of the book's.
    pub fn set_custom_views(&mut self, views: Vec<CustomView>) {
        self.custom_views = views;
    }

    /// How the custom view `id` shows `sheet`; `None` for a sheet made
    /// after the view, which showing it leaves as it is.
    pub fn sheet_custom_view(&self, sheet: SheetId, id: &str) -> Option<&SheetCustomView> {
        self.grid(sheet)?.custom_views.get(id)
    }

    pub fn set_sheet_custom_view(&mut self, sheet: SheetId, id: &str, view: SheetCustomView) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.custom_views.insert(id.to_owned(), view);
        }
    }

    /// Whether the book may have custom views: Excel offers none in a
    /// book with a table.
    pub fn custom_views_allowed(&self) -> bool {
        self.tables.is_empty()
    }

    fn capture_view(&self, sheet: SheetId, print: bool, hidden: bool) -> Option<SheetCustomView> {
        let data = self.data(sheet)?;
        let grid = &data.grid;
        let filtered = grid.filter.as_ref().is_some_and(|f| !f.columns.is_empty());
        Some(SheetCustomView {
            view: data.view.unwrap_or_default(),
            areas: data.view_areas.clone(),
            frozen: grid.frozen,
            frozen_from: CellRef::new(0, 0),
            split: grid.split.map(|s| self.split_in_lines(sheet, &s)),
            zoom: grid.zoom.unwrap_or(100),
            gridlines: !grid.gridlines_hidden,
            headings: !grid.headings_hidden,
            zeros: !grid.zeros_hidden,
            formulas: grid.show_formulas,
            visibility: data.visibility,
            print: print.then(|| Box::new(self.print_setup(sheet).into_owned())),
            hidden: hidden.then(|| HiddenView {
                rows: if filtered {
                    LineSet::new()
                } else {
                    grid.hidden_rows.clone()
                },
                cols: grid.hidden_cols.clone(),
                filter: grid.filter.clone(),
            }),
            other: Vec::new(),
        })
    }

    /// Records how the book is looked at now as the view `name`, in place
    /// of one of that name whatever its case. The book must have been
    /// told where its sheets were left ([`Book::set_sheet_view`]).
    pub fn add_custom_view(
        &mut self,
        name: &str,
        print: bool,
        hidden: bool,
        other: Vec<(String, String)>,
    ) {
        let same = |v: &&CustomView| v.name.to_lowercase() == name.to_lowercase();
        if let Some(old) = self.custom_views.iter().find(same).map(|v| v.id.clone()) {
            self.delete_custom_view(&old);
        }
        let id = new_guid();
        for sheet in self.sheet_ids() {
            if let Some(view) = self.capture_view(sheet, print, hidden) {
                self.set_sheet_custom_view(sheet, &id, view);
            }
        }
        let view = CustomView {
            name: name.to_owned(),
            id,
            print,
            hidden,
            active: self.active_sheet(),
            other,
        };
        self.custom_views.insert(0, view);
    }

    pub fn delete_custom_view(&mut self, id: &str) {
        self.custom_views.retain(|v| v.id != id);
        for data in &mut self.sheets {
            data.grid.custom_views.remove(id);
        }
    }

    /// Shows the book as the view `id` has it, and says whether all of it
    /// could be: a protected workbook keeps the sheets it shows, and a
    /// protected sheet its hidden rows and columns.
    pub fn show_custom_view(&mut self, id: &str) -> bool {
        let Some(shown) = self.custom_views.iter().find(|v| v.id == id).cloned() else {
            return false;
        };
        let mut whole = true;
        let mut sheets: Vec<(SheetId, SheetCustomView)> = self
            .sheets
            .iter()
            .filter_map(|s| Some((s.id, s.grid.custom_views.get(id)?.clone())))
            .collect();
        // Those that show first: a book is never without one.
        sheets.sort_by_key(|(_, v)| v.visibility != SheetVisibility::Visible);
        for (sheet, view) in sheets {
            if self.sheet_visibility(sheet) != view.visibility {
                whole &= !self.structure_locked()
                    && self.set_sheet_visibility(sheet, view.visibility).is_ok();
            }
            self.look_at(sheet, &view);
            if shown.print
                && let Some(setup) = &view.print
            {
                let mut setup = (**setup).clone();
                // The pictures of headers are the sheet's in every view:
                // one put in since the view was made stays.
                let pictures = &self.page_setup(sheet).header_footer.pictures;
                let now = pictures.iter().map(|(slot, p)| (*slot, p.clone()));
                setup.header_footer.pictures.extend(now);
                self.change_print_setup(sheet, setup);
            }
            match view.hidden.filter(|_| shown.hidden) {
                Some(_) if self.active_protection(sheet).is_some() => whole = false,
                Some(hidden) => self.hide_as(sheet, hidden),
                None => {}
            }
            // The bars go after so many lines, of those shown now.
            let split = view.split.map(|s| self.split_at_lines(sheet, &s));
            self.set_sheet_split(sheet, split);
        }
        self.hidden_rows_changed();
        if let Some(active) = shown.active {
            self.set_active_sheet(Some(active));
        }
        whole
    }

    /// Hides and filters what `hidden` does and nothing else.
    fn hide_as(&mut self, sheet: SheetId, hidden: HiddenView) {
        let filtered = hidden
            .filter
            .as_ref()
            .is_some_and(|f| !f.columns.is_empty());
        if let Some(grid) = self.grid_mut(sheet) {
            grid.hidden_rows = hidden.rows;
            grid.hidden_cols = hidden.cols;
            grid.filter = hidden.filter;
        }
        if filtered {
            self.filter_rows(sheet);
        }
    }

    /// Takes up the part of `view` that every custom view has, but for
    /// the split.
    fn look_at(&mut self, sheet: SheetId, view: &SheetCustomView) {
        self.set_sheet_view(sheet, Some(view.view));
        self.set_selection_areas(sheet, view.areas.clone());
        if let Some(grid) = self.grid_mut(sheet) {
            grid.frozen = view.frozen;
            grid.zoom = Some(view.zoom);
            grid.gridlines_hidden = !view.gridlines;
            grid.headings_hidden = !view.headings;
            grid.zeros_hidden = !view.zeros;
            grid.show_formulas = view.formulas;
        }
    }

    /// The views, and with `shown` all of the book that showing one
    /// changes.
    pub fn views_snapshot(&self, shown: bool) -> ViewsSnapshot {
        let sheets = self.sheets.iter().map(|s| SheetSnapshot {
            id: s.id,
            now: shown
                .then(|| self.capture_view(s.id, true, true))
                .flatten()
                .map(|look| LookSnapshot {
                    look: SheetCustomView {
                        print: Some(Box::new(self.page_setup(s.id).clone())),
                        ..look
                    },
                    print_names: self.print_names(s.id),
                    split: s.grid.split,
                    hidden_rows: s.grid.hidden_rows.clone(),
                }),
            views: s.grid.custom_views.clone(),
        });
        ViewsSnapshot {
            views: self.custom_views.clone(),
            active: shown.then_some(self.active_sheet),
            sheets: sheets.collect(),
        }
    }

    /// Puts a snapshot back and returns one like it of what was there.
    pub fn swap_views(&mut self, snapshot: ViewsSnapshot) -> ViewsSnapshot {
        let before = self.views_snapshot(snapshot.active.is_some());
        self.custom_views = snapshot.views;
        if let Some(active) = snapshot.active {
            self.active_sheet = active;
        }
        for sheet in snapshot.sheets {
            if let Some(grid) = self.grid_mut(sheet.id) {
                grid.custom_views = sheet.views;
            }
            let Some(LookSnapshot {
                look: now,
                split,
                hidden_rows,
                print_names,
            }) = sheet.now
            else {
                continue;
            };
            self.look_at(sheet.id, &now);
            if let Some(setup) = now.print {
                self.set_page_setup(sheet.id, *setup);
            }
            self.set_print_names(sheet.id, print_names);
            if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet.id) {
                let hidden = now.hidden.unwrap_or_default();
                data.visibility = now.visibility;
                data.grid.split = split;
                data.grid.hidden_rows = hidden_rows;
                data.grid.hidden_cols = hidden.cols;
                data.grid.filter = hidden.filter;
            }
        }
        self.hidden_rows_changed();
        before
    }
}

/// Moves what the custom views have of a sheet with its rows or columns.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    for view in grid.custom_views.values_mut() {
        view.frozen = view.frozen.after(edit);
        let from = &mut view.frozen_from;
        let (line, frozen) = match edit.axis {
            Axis::Rows => (&mut from.row, view.frozen.rows),
            Axis::Cols => (&mut from.col, view.frozen.cols),
        };
        *line = match edit.map_line(*line) {
            Some(to) if *line > 0 && to < frozen => to,
            _ => 0,
        };
        if let Some(print) = &mut view.print {
            **print = print.after(edit);
        }
        if let Some(hidden) = &mut view.hidden {
            let lines = match edit.axis {
                Axis::Rows => &mut hidden.rows,
                Axis::Cols => &mut hidden.cols,
            };
            *lines = super::hidden::shifted(lines, edit);
            hidden.filter = hidden.filter.take().and_then(|f| f.after(edit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColumnFilter;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn hidden(book: &Book, sheet: SheetId) -> (Vec<u32>, Vec<u32>) {
        (
            book.hidden_rows(sheet).collect(),
            book.hidden_cols(sheet).collect(),
        )
    }

    /// A book of two sheets, the first with a heading and three rows.
    fn book() -> (Book, SheetId, SheetId) {
        let mut book = Book::new();
        let one = book.first_sheet();
        for (cell, input) in [("A1", "n"), ("A2", "1"), ("A3", "2"), ("A4", "3")] {
            book.set_input(one, at(cell), input).unwrap();
        }
        let two = book.add_sheet(None, None).unwrap();
        (book, one, two)
    }

    #[test]
    fn a_view_puts_back_what_it_was_made_with() {
        let (mut book, one, two) = book();
        book.set_active_sheet(Some(one));
        book.add_custom_view("Plain", true, true, Vec::new());
        book.set_row_hidden(one, 7, true);
        book.set_col_hidden(one, 2, true);
        book.set_show_gridlines(one, false);
        book.set_sheet_zoom(one, Some(70));
        book.set_page_setup(
            one,
            PageSetup {
                scale: 80,
                ..PageSetup::default()
            },
        );
        book.set_sheet_visibility(two, SheetVisibility::Hidden)
            .unwrap();
        book.add_custom_view("Look", false, false, Vec::new());
        book.add_custom_view("Lines", false, true, Vec::new());
        let id = |book: &Book, name: &str| {
            let of = book.custom_views().iter().find(|v| v.name == name);
            of.unwrap().id.clone()
        };
        let (plain, look, lines) = (id(&book, "Plain"), id(&book, "Look"), id(&book, "Lines"));
        assert!(plain != look && look != lines);

        let before = book.views_snapshot(true);
        assert!(book.show_custom_view(&plain));
        assert_eq!(hidden(&book, one), (vec![], vec![]));
        assert!(book.show_gridlines(one));
        assert_eq!(book.sheet_zoom(one), Some(100));
        assert_eq!(book.page_setup(one).scale, 100);
        assert_eq!(book.sheet_visibility(two), SheetVisibility::Visible);
        // Without them the lines and the print settings stay.
        assert!(book.show_custom_view(&look));
        assert_eq!(hidden(&book, one), (vec![], vec![]));
        assert_eq!(book.sheet_zoom(one), Some(70));
        assert_eq!(book.page_setup(one).scale, 100);
        assert_eq!(book.sheet_visibility(two), SheetVisibility::Hidden);
        assert!(book.show_custom_view(&lines));
        assert_eq!(hidden(&book, one), (vec![7], vec![2]));
        assert_eq!(book.page_setup(one).scale, 100);

        let after = book.swap_views(before);
        assert_eq!(book.page_setup(one).scale, 80);
        book.swap_views(after);
        assert_eq!(book.page_setup(one).scale, 100);
    }

    #[test]
    fn a_view_filters_as_it_was_filtered() {
        let (mut book, one, _) = book();
        book.add_auto_filter(one, crate::print::parse_range("A1:A4").unwrap());
        book.set_column_filter(one, 0, Some(ColumnFilter::values(vec!["2".into()], false)));
        assert_eq!(hidden(&book, one).0, [1, 3]);
        book.add_custom_view("f", true, true, Vec::new());
        let id = book.custom_views()[0].id.clone();
        let of = book.sheet_custom_view(one, &id).unwrap();
        assert!(of.hidden.as_ref().unwrap().rows.is_empty());
        book.remove_auto_filter(one);
        assert_eq!(hidden(&book, one).0, [0u32; 0]);
        book.set_input(one, at("A4"), "2").unwrap();
        assert!(book.show_custom_view(&id));
        assert_eq!(hidden(&book, one).0, [1], "by what the cells hold now");
    }

    #[test]
    fn a_name_is_used_once_and_a_view_follows_the_rows() {
        let (mut book, one, two) = book();
        book.set_row_hidden(one, 7, true);
        book.add_custom_view("View", true, true, Vec::new());
        book.add_custom_view("other", true, true, Vec::new());
        book.add_custom_view("VIEW", true, true, Vec::new());
        let names: Vec<&str> = book.custom_views().iter().map(|v| &*v.name).collect();
        assert_eq!(names, ["VIEW", "other"]);
        let id = book.custom_views()[0].id.clone();
        let rows = |book: &Book| {
            let of = book.sheet_custom_view(one, &id).unwrap();
            of.hidden.as_ref().unwrap().rows.clone()
        };
        let undo = book
            .edit_lines(one, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(rows(&book), [9].into());
        book.undo_lines(undo);
        assert_eq!(rows(&book), [7].into());
        // A sheet that has gone is not missed.
        book.remove_sheet(two).unwrap();
        assert!(book.show_custom_view(&id));
        book.delete_custom_view(&id);
        assert!(book.sheet_custom_view(one, &id).is_none());
    }

    #[test]
    fn protection_keeps_what_it_covers() {
        let (mut book, one, two) = book();
        book.add_custom_view("v", true, true, Vec::new());
        let id = book.custom_views()[0].id.clone();
        book.set_row_hidden(one, 7, true);
        book.set_sheet_visibility(two, SheetVisibility::Hidden)
            .unwrap();
        book.set_sheet_protection(
            one,
            Some(crate::SheetProtection {
                on: true,
                ..Default::default()
            }),
        );
        book.set_show_gridlines(one, false);
        assert!(!book.show_custom_view(&id));
        assert_eq!(hidden(&book, one).0, [7]);
        assert!(book.show_gridlines(one));
        assert_eq!(book.sheet_visibility(two), SheetVisibility::Visible);
    }
}
