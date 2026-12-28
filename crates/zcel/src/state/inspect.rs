//! Inspect Document's Remove All, one kind of thing at a time
//! (`zcel_core`'s `inspect.rs` finds them). Each is one undo step but for
//! hidden sheets, and headers and footers, which cannot be undone, as
//! deleting a sheet and Page Setup cannot anywhere.

use zcel_core::print::HeaderFooter;
use zcel_core::{Axis, CellRange, DocProperties, InspectItem, LineEdit, MAX_ROWS, SheetId};

use super::drawings::DrawingStep;
use super::notes::NoteStep;
use super::{GridState, SizeStep};

/// The most separate runs of hidden lines taken out at once: each is a
/// deletion that rewrites the book's formulas.
const MAX_RUNS: usize = 2000;
const TOO_MANY: &str = "There are too many separate groups of hidden rows or columns to remove \
                        at once. Clear the filters that hide them, or delete some, first.";

/// `lines`, in order, as runs of neighbours: where each starts and how
/// many it has.
fn runs(lines: &[u32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for &line in lines {
        match out.last_mut() {
            Some((start, count)) if *start + *count == line => *count += 1,
            _ => out.push((line, 1)),
        }
    }
    out
}

impl GridState {
    /// Takes every `item` out of the workbook; the error says why not.
    pub fn remove_inspected(&mut self, item: InspectItem) -> Result<(), String> {
        if !self.commit() {
            return Err("Finish the entry in the cell first.".to_owned());
        }
        if self.refuse_final() {
            return Err(self.take_refusal().unwrap_or_default());
        }
        let refusals = self.refusal_count();
        let result = match item {
            InspectItem::Comments => {
                self.remove_all_notes();
                Ok(())
            }
            InspectItem::Properties => {
                self.remove_personal();
                Ok(())
            }
            InspectItem::CustomXml => {
                self.set_doc_properties(DocProperties {
                    drop_custom_xml: true,
                    ..self.book.properties().clone()
                });
                Ok(())
            }
            InspectItem::HeadersFooters => {
                self.remove_headers();
                Ok(())
            }
            InspectItem::HiddenLines => self.remove_hidden_lines(),
            InspectItem::HiddenSheets => {
                self.remove_hidden_sheets();
                Ok(())
            }
            InspectItem::Invisible => {
                self.remove_hidden_drawings();
                Ok(())
            }
            _ => Err("This can\u{2019}t be removed here.".to_owned()),
        };
        if self.refusal_count() != refusals {
            return Err(self.take_refusal().unwrap_or_default());
        }
        result
    }

    /// Runs `run` on each of `sheets` as the current one, in one undo
    /// step, and comes back to the sheet shown. Sheets grouped with it are
    /// done one by one with the others: a deletion that went to the whole
    /// group would be done again on each.
    fn on_sheets(&mut self, sheets: &[SheetId], mut run: impl FnMut(&mut Self) -> bool) -> bool {
        let here = self.sheet;
        let group = self.grouped_sheets();
        self.ungroup_sheets();
        let done = self.one_step(|s| {
            sheets.iter().all(|sheet| {
                s.switch_sheet(*sheet);
                s.sheet == *sheet && run(s)
            })
        });
        self.switch_sheet(here);
        self.set_group(group);
        done
    }

    fn remove_all_notes(&mut self) {
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        for sheet in self.book.sheet_ids() {
            self.book
                .take_notes(sheet, CellRange::rows_span(0, MAX_ROWS - 1));
        }
        self.record_notes(before, undo_len);
    }

    /// Empties the document properties, and signs notes, threads and
    /// scenarios by no one; from now on a save leaves out who made it.
    fn remove_personal(&mut self) {
        self.one_step(|s| s.unsign_sheets() && s.empty_properties());
    }

    fn unsign_sheets(&mut self) -> bool {
        let sheets = self.book.sheet_ids();
        self.on_sheets(&sheets, |s| {
            let before = NoteStep::capture(s);
            let undo_len = s.undo.len();
            let signed: Vec<_> = s
                .book
                .notes(s.sheet)
                .into_iter()
                .flatten()
                .filter_map(|(at, note)| Some((*at, note.unsigned()?)))
                .collect();
            for (at, note) in signed {
                s.book.set_note(s.sheet, at, Some(note));
            }
            s.record_notes(before, undo_len);
            s.unsign_scenarios().is_ok()
        })
    }

    fn empty_properties(&mut self) -> bool {
        let was = self.book.properties();
        let properties = DocProperties {
            created: was.created.clone(),
            modified: was.modified.clone(),
            printed: was.printed.clone(),
            is_final: was.is_final,
            drop_custom_xml: was.drop_custom_xml,
            remove_personal: true,
            ..DocProperties::default()
        };
        self.set_doc_properties(properties);
        true
    }

    fn remove_headers(&mut self) {
        let views: Vec<String> = (self.book.custom_views().iter())
            .map(|v| v.id.clone())
            .collect();
        for sheet in self.book.sheet_ids() {
            let mut setup = self.book.page_setup(sheet).clone();
            let h = &mut setup.header_footer;
            for text in [
                &mut h.odd_header,
                &mut h.odd_footer,
                &mut h.even_header,
                &mut h.even_footer,
                &mut h.first_header,
                &mut h.first_footer,
            ] {
                text.clear();
            }
            h.pictures.clear();
            h.different_first = false;
            h.different_odd_even = false;
            self.book.set_page_setup(sheet, setup);
            // Custom views with the print settings have headers too.
            for id in views.iter() {
                let Some(mut view) = self.book.sheet_custom_view(sheet, id).cloned() else {
                    continue;
                };
                if let Some(page) = &mut view.print {
                    page.header_footer = HeaderFooter::default();
                    self.book.set_sheet_custom_view(sheet, id, view);
                }
            }
        }
        self.revision += 1;
    }

    fn remove_hidden_lines(&mut self) -> Result<(), String> {
        let sheets: Vec<SheetId> = self
            .book
            .sheet_ids()
            .into_iter()
            .filter(|s| {
                [Axis::Rows, Axis::Cols]
                    .iter()
                    .any(|axis| !self.book.inspected_lines(*s, *axis).is_empty())
            })
            .collect();
        let groups: usize = sheets
            .iter()
            .flat_map(|s| [Axis::Rows, Axis::Cols].map(|axis| (*s, axis)))
            .map(|(s, axis)| runs(&self.book.inspected_lines(s, axis)).len())
            .sum();
        if groups > MAX_RUNS {
            return Err(TOO_MANY.to_owned());
        }
        self.on_sheets(&sheets, |s| {
            for axis in [Axis::Rows, Axis::Cols] {
                let lines = s.book.inspected_lines(s.sheet, axis);
                let (kept, gone): (Vec<u32>, Vec<u32>) =
                    lines.into_iter().partition(|line| s.holds_up(axis, *line));
                s.show_these(axis, &kept);
                for (start, count) in runs(&gone).into_iter().rev() {
                    if s.edit_lines(LineEdit::delete(axis, start, count)).is_err() {
                        s.show_these(axis, &(start..start + count).collect::<Vec<_>>());
                    }
                }
            }
            true
        });
        Ok(())
    }

    /// Whether a line cannot go without what stands on it: one of a pivot
    /// table, or a table's header row. Those are shown instead, as in
    /// Excel.
    fn holds_up(&self, axis: Axis, line: u32) -> bool {
        let pivots = self.book.pivot_tables().iter();
        let in_pivot = pivots
            .filter(|p| p.sheet == self.sheet)
            .any(|p| match axis {
                Axis::Rows => p.range.contains_row(line),
                Axis::Cols => p.range.contains_col(line),
            });
        let in_header = axis == Axis::Rows
            && self
                .book
                .tables()
                .iter()
                .filter(|t| t.sheet == self.sheet && t.header_rows > 0)
                .any(|t| t.range.start.row == line);
        in_pivot || in_header
    }

    /// Shows hidden lines of the current sheet, as one step.
    fn show_these(&mut self, axis: Axis, lines: &[u32]) {
        if lines.is_empty() {
            return;
        }
        for line in lines {
            self.book.set_line_hidden(self.sheet, axis, *line, false);
        }
        self.revision += 1;
        self.record_size(SizeStep::Hidden(
            axis,
            lines.iter().map(|line| (*line, true)).collect(),
        ));
    }

    fn remove_hidden_sheets(&mut self) {
        if self.refuse_structure() {
            return;
        }
        for sheet in self.book.hidden_sheets() {
            if self.book.remove_sheet(sheet).is_ok() {
                self.views.remove(&sheet);
                self.fitted.remove(&sheet);
                self.settled.remove(&sheet);
                self.forget_sheet_history(sheet);
            }
        }
    }

    fn remove_hidden_drawings(&mut self) {
        let before = DrawingStep::capture(self);
        let undo_len = self.undo.len();
        for sheet in self.book.sheet_ids() {
            let hidden: Vec<_> = self
                .book
                .drawings(sheet)
                .filter(|d| d.hidden)
                .map(|d| d.id)
                .collect();
            for id in hidden {
                self.book.remove_drawing(sheet, id);
            }
        }
        self.drawing = None;
        self.record_drawings_since(before, undo_len);
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::print::Orientation;
    use zcel_core::{Book, CellRef, Note, PackageParts, SheetProtection, SheetVisibility};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn found(s: &GridState, item: InspectItem) -> Vec<String> {
        s.book.inspect(item, &PackageParts::default())
    }

    /// Rows 2, 3 and 5 and column B hidden, on the sheet shown and on a
    /// hidden one that sums the first.
    fn hidden() -> (GridState, SheetId, SheetId) {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Two"), None).unwrap();
        for sheet in [first, second] {
            for row in 0..6 {
                for col in 0..3 {
                    let value = (row * 10 + col).to_string();
                    book.set_input(sheet, CellRef::new(row, col), &value)
                        .unwrap();
                }
            }
            book.set_lines_hidden(sheet, Axis::Rows, [1, 2, 4], true);
            book.set_lines_hidden(sheet, Axis::Cols, [1], true);
        }
        book.set_input(second, at("E1"), "=SUM(Sheet1!A1:A6)")
            .unwrap();
        book.set_input(second, at("F1"), "=Sheet1!A3").unwrap();
        book.set_sheet_visibility(second, SheetVisibility::Hidden)
            .unwrap();
        (GridState::new(book), first, second)
    }

    #[test]
    fn hidden_rows_and_columns_go_from_every_sheet_in_one_step() {
        let (mut s, first, second) = hidden();
        s.remove_inspected(InspectItem::HiddenLines).unwrap();
        assert!(found(&s, InspectItem::HiddenLines).is_empty());
        assert_eq!(s.sheet(), first);
        let input = |s: &GridState, sheet, cell| {
            s.book
                .input(sheet, at(cell))
                .unwrap_or_default()
                .into_owned()
        };
        assert_eq!(input(&s, first, "A2"), "30");
        assert_eq!(input(&s, first, "B1"), "2");
        // E1 and F1 moved into D1 and E1 with the column before them.
        assert_eq!(input(&s, second, "D1"), "=SUM(Sheet1!A1:A3)");
        assert_eq!(input(&s, second, "E1"), "=#REF!");
        s.undo();
        assert_eq!(s.sheet(), first);
        assert_eq!(input(&s, first, "A2"), "10");
        assert_eq!(input(&s, second, "F1"), "=Sheet1!A3");
        assert_eq!(
            found(&s, InspectItem::HiddenLines),
            ["6 hidden rows", "2 hidden columns"]
        );
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(input(&s, first, "A2"), "30");
    }

    #[test]
    fn a_protected_sheet_keeps_its_hidden_rows() {
        let (mut s, first, _) = hidden();
        s.protect_sheet(SheetProtection::default(), "");
        assert!(s.remove_inspected(InspectItem::HiddenLines).is_err());
        assert_eq!(s.book.input(first, at("A2")).as_deref(), Some("10"));
        assert_eq!(s.sheet(), first);
    }

    #[test]
    fn hidden_sheets_go() {
        let (mut s, first, _) = hidden();
        s.remove_inspected(InspectItem::HiddenSheets).unwrap();
        assert_eq!(s.book.sheet_ids(), [first]);
        assert_eq!(s.sheet(), first);
    }

    #[test]
    fn people_and_properties_go_and_undo_brings_them_back() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_note(sheet, at("A1"), Some(Note::new("n", Some("Ann"))));
        book.set_properties(DocProperties {
            title: "T".into(),
            author: "Ann".into(),
            created: "2026-01-01T00:00:00Z".into(),
            ..DocProperties::default()
        });
        let mut s = GridState::new(book);
        s.remove_inspected(InspectItem::Properties).unwrap();
        assert!(found(&s, InspectItem::Properties).is_empty());
        assert!(s.book.properties().remove_personal);
        assert_eq!(s.book.properties().created, "2026-01-01T00:00:00Z");
        assert_eq!(found(&s, InspectItem::Comments), ["1 note"]);
        s.undo();
        assert_eq!(found(&s, InspectItem::Properties).len(), 3);
        assert!(!s.can_undo());

        s.remove_inspected(InspectItem::Comments).unwrap();
        assert!(found(&s, InspectItem::Comments).is_empty());
        s.undo();
        assert_eq!(found(&s, InspectItem::Comments), ["1 note"]);
    }

    #[test]
    fn headers_go_and_the_rest_of_the_page_stays() {
        let mut s = GridState::new(Book::new());
        let mut page = s.page_setup().clone();
        page.orientation = Orientation::Landscape;
        page.header_footer.odd_header = "&LName".into();
        s.set_page_setup(page);
        assert_eq!(found(&s, InspectItem::HeadersFooters), ["Headers"]);
        s.remove_inspected(InspectItem::HeadersFooters).unwrap();
        assert!(found(&s, InspectItem::HeadersFooters).is_empty());
        assert_eq!(s.page_setup().orientation, Orientation::Landscape);
    }

    #[test]
    fn grouped_sheets_lose_their_own_hidden_lines_only() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Two"), None).unwrap();
        book.add_sheet(Some("Three"), None).unwrap();
        for sheet in [first, second] {
            for row in 0..6 {
                let value = (row + 1).to_string();
                book.set_input(sheet, CellRef::new(row, 0), &value).unwrap();
            }
        }
        book.set_lines_hidden(first, Axis::Rows, [1], true);
        book.set_lines_hidden(second, Axis::Rows, [3], true);
        let mut s = GridState::new(book);
        s.ctrl_click_sheet(second);
        assert!(s.is_grouped());
        s.remove_inspected(InspectItem::HiddenLines).unwrap();
        let left = |s: &GridState, sheet| -> String {
            (0..6)
                .filter_map(|row| s.book.input(sheet, CellRef::new(row, 0)))
                .collect()
        };
        assert_eq!(left(&s, first), "13456");
        assert_eq!(left(&s, second), "12356");
        assert_eq!(s.grouped_sheets(), [first, second]);
        s.undo();
        assert_eq!(left(&s, first), "123456");
        assert_eq!(left(&s, second), "123456");
    }

    /// A custom view that keeps the print settings has the headers too,
    /// and showing it would bring them back.
    #[test]
    fn headers_go_from_custom_views() {
        let mut s = GridState::new(Book::new());
        let mut page = s.page_setup().clone();
        page.header_footer.odd_header = "&LName".into();
        s.set_page_setup(page);
        s.add_custom_view("Mine", true, true, Vec::new());
        s.remove_inspected(InspectItem::HeadersFooters).unwrap();
        let id = s.book.custom_views()[0].id.clone();
        let view = s.book.sheet_custom_view(s.sheet(), &id).unwrap();
        let print = view.print.as_ref().expect("the view has print settings");
        assert_eq!(print.header_footer, HeaderFooter::default());
    }

    #[test]
    fn personal_information_goes_from_threads_in_the_same_step() {
        let mut s = GridState::new(Book::new());
        s.start_thread("Hello").unwrap();
        let author = |s: &GridState| {
            let (_, note) = s.book.notes(s.sheet()).into_iter().flatten().next()?;
            note.author.clone()
        };
        let was = author(&s);
        s.remove_inspected(InspectItem::Properties).unwrap();
        assert_eq!(author(&s).as_deref(), Some(zcel_core::NO_ONE));
        assert!(found(&s, InspectItem::Properties).is_empty());
        s.undo();
        assert_eq!(author(&s), was);
    }
}
