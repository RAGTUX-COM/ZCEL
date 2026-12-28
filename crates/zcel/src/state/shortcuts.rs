//! Keyboard commands beyond plain navigation: filling the selection with
//! one entry (Ctrl+Enter), entering today's date or the time, selecting
//! whole rows and columns from the keyboard, going to the end of the
//! data, and the Clear commands.

use zcel_core::format::local_now;
use zcel_core::formula::shift_references;
use zcel_core::{Axis, CellRef, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, StylePatch};

use super::links::LinkStep;
use super::notes::NoteStep;
use super::styling::FormatLayers;
use super::validation::Resume;
use super::{GridState, MAX_TILED_EDITS, PART_OF_ARRAY};

impl GridState {
    /// Ctrl+Enter: writes the entry being typed into every selected cell
    /// and keeps the selection. Relative references in a formula shift
    /// from the active cell as they do when it is copied. Cells of merged
    /// cells other than their anchors are passed over. Without an edit in
    /// progress nothing happens, as in other spreadsheets.
    pub fn confirm_all(&mut self) {
        self.go_home_to_edit();
        self.correct_entry();
        let Some(text) = self.entered_input() else {
            return;
        };
        let Some(text) = self.mended_entry(text) else {
            self.refused(Resume::All);
            return;
        };
        // Every area selected is filled, as in Excel, and of a filtered
        // list what shows.
        let areas = self.areas_taken();
        let cells: u64 = areas
            .iter()
            .map(|a| u64::from(a.rows()) * u64::from(a.cols()))
            .sum();
        if cells > MAX_TILED_EDITS {
            self.error = Some("The selection is too large to fill at once".to_owned());
            return;
        }
        // Nor does an entry over part of an array go in.
        if self.splits_arrays(&areas) {
            self.refuse_typed(PART_OF_ARRAY);
            return;
        }
        if !self.passes_validation(&text) {
            self.refused(Resume::All);
            return;
        }
        let (sheet, active) = (self.sheet, self.active);
        let others = self.entered_on_others(&text);
        let quoted = self.apostrophe_typed();
        let input_at = |text: &str, to: CellRef| match text.strip_prefix('=') {
            Some(src) => {
                let (dr, dc) = (
                    i64::from(to.row) - i64::from(active.row),
                    i64::from(to.col) - i64::from(active.col),
                );
                format!("={}", shift_references(src, dr, dc))
            }
            None => text.to_owned(),
        };
        let mut cells: Vec<CellRef> = Vec::new();
        let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
        let each = areas.iter().flat_map(|a| {
            (a.start.row..=a.end.row)
                .flat_map(move |row| (a.start.col..=a.end.col).map(move |col| (row, col)))
        });
        let mut seen = std::collections::HashSet::new();
        for (row, col) in each {
            {
                let to = CellRef::new(row, col);
                if self.merge_anchor(to) != to || (areas.len() > 1 && !seen.insert(to)) {
                    continue;
                }
                let input = input_at(&text, to);
                let holds = self.holds_typed(sheet, to, &input, quoted)
                    && (others.iter())
                        .all(|(s, t)| self.holds_typed(*s, to, &input_at(t, to), quoted));
                if !holds {
                    cells.push(to);
                    edits.push((sheet, to, input));
                }
            }
        }
        self.editor = None;
        self.error = None;
        self.clip = None;
        // The sheets grouped with this one take the entries too.
        for (sheet, text) in others {
            edits.extend(cells.iter().map(|at| (sheet, *at, input_at(&text, *at))));
        }
        let edits = edits
            .into_iter()
            .map(|(sheet, at, input)| (sheet, at, super::entered(input, quoted)))
            .collect();
        let refusals = self.refusal_count();
        self.apply_entry(edits, None);
        self.all_entered(&cells);
        // Over several cells a table's column keeps its other cells.
        if let [at] = cells[..]
            && self.selection_is_cell()
            && self.refusal_count() == refusals
        {
            self.after_table_edit(self.sheet, at);
        }
    }

    /// Ctrl+; and Ctrl+Shift+;: types today's date (`11/9/2026`) or the
    /// time of day (`2:05 PM`) at the caret, starting an entry if none is
    /// in progress. Typed, not computed: the cell holds a fixed value, as
    /// in other spreadsheets.
    pub fn insert_now(&mut self, time: bool) {
        let now = local_now();
        let text = if time {
            let (hour, meridiem) = match now.hour {
                0 => (12, "AM"),
                1..=11 => (now.hour, "AM"),
                12 => (12, "PM"),
                _ => (now.hour - 12, "PM"),
            };
            format!("{hour}:{:02} {meridiem}", now.minute)
        } else {
            format!("{}/{}/{}", now.month, now.day, now.year)
        };
        self.type_text(&text);
    }

    /// Shift+Space (rows) and Ctrl+Space (columns): grows the selection
    /// to the whole rows or columns it spans. While an entry is being
    /// typed, Shift+Space types a space.
    pub fn select_whole(&mut self, axis: Axis) {
        if self.editor.is_some() {
            if axis == Axis::Rows {
                self.type_text(" ");
            }
            return;
        }
        match axis {
            Axis::Rows => {
                self.anchor.col = 0;
                self.extent.col = MAX_COLS - 1;
            }
            Axis::Cols => {
                self.anchor.row = 0;
                self.extent.row = MAX_ROWS - 1;
            }
        }
        self.tab_origin = None;
    }

    /// Ctrl+End: goes to the last cell of the used range, the one in the
    /// last row and last column anything occupies, or extends the
    /// selection to it. An empty sheet goes to A1.
    pub fn go_end(&mut self, extend: bool) {
        if self.is_editing_in_place() || !self.commit() {
            return;
        }
        let to = self
            .book
            .used_range(self.sheet)
            .map_or(CellRef::new(0, 0), |r| r.end);
        self.select(to, extend);
    }

    /// Ctrl+Shift+Home: extends the selection to the start of the sheet.
    pub fn select_to_start(&mut self) {
        if self.is_editing_in_place() || !self.commit() {
            return;
        }
        self.select(self.frozen().split(), true);
    }

    /// Clear Contents: empties the selected cells, keeping their
    /// formatting, checkboxes among it.
    pub fn clear_contents(&mut self) {
        if self.repeated(Self::clear_contents).is_some() {
            return;
        }
        if self.editor.is_some() {
            return;
        }
        if self.delete_drawn() || self.over_group(|s| s.delete_cells(None)) {
            return;
        }
        self.delete_cells(None);
    }

    /// Clear All: empties the selected cells and takes off their
    /// formatting, number formats, merged cells, conditional formats,
    /// notes, threaded comments and hyperlinks, as one undoable step.
    pub fn clear_all(&mut self) {
        if self.repeated(Self::clear_all).is_some() {
            return;
        }
        if self.editor.is_some() || !self.commit() {
            return;
        }
        if self.over_group(Self::clear_all) {
            return;
        }
        let (sheet, areas) = (self.sheet, self.areas_to_format());
        let edits: Vec<(SheetId, CellRef, String)> = (areas.iter())
            .flat_map(|range| self.book.inputs_in(sheet, *range))
            .map(|(at, _)| (sheet, at, String::new()))
            .collect();
        let undo_len = self.undo.len();
        let (links_before, notes_before) = (LinkStep::capture(self), NoteStep::capture(self));
        let layers = FormatLayers::capture(&self.book, sheet);
        self.book.set_style_on(sheet, &areas, StylePatch::clear());
        (self.book).set_format_on(sheet, &areas, NumberFormat::general());
        for range in &areas {
            self.book.unmerge(sheet, *range);
            self.book.clear_conditional_rules(sheet, Some(*range));
        }
        self.apply_with(edits, Some(layers));
        for range in &areas {
            self.book.clear_hyperlink(sheet, *range);
        }
        let noted: Vec<CellRef> = self
            .book
            .notes(sheet)
            .map(|notes| {
                notes
                    .keys()
                    .filter(|at| areas.iter().any(|a| a.contains(**at)))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        for at in noted {
            self.book.set_note(sheet, at, None);
        }
        self.record_links(links_before, undo_len);
        self.record_notes(notes_before, undo_len);
        self.clip = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRange, CellValue};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    #[test]
    fn ctrl_enter_fills_the_selection_shifting_formulas_from_the_active_cell() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "2").unwrap();
        s.set_cell(at("A3"), "3").unwrap();
        s.select(at("B1"), false);
        s.select(at("B3"), true);
        s.type_text("=A1*10");
        s.confirm_all();
        assert_eq!(s.input(at("B1")).as_deref(), Some("=A1*10"));
        assert_eq!(s.input(at("B2")).as_deref(), Some("=A2*10"));
        assert_eq!(s.input(at("B3")).as_deref(), Some("=A3*10"));
        assert_eq!(s.value(at("B3")), Some(&CellValue::Number(30.)));
        // The selection stays and the active cell does not move.
        assert_eq!(s.selection(), CellRange::new(at("B1"), at("B3")));
        assert_eq!(s.active(), at("B1"));
        assert!(s.editor().is_none());
        s.undo();
        assert_eq!(s.input(at("B2")), None);
    }

    /// What Excel for Windows leaves of a cell's format when these are
    /// typed into it one after the other. Over a percentage, a date typed
    /// gets a `%` and is text; begun with F2 it stays a date.
    #[test]
    fn an_entry_keeps_the_format_of_the_one_before() {
        const MONEY: &str = "$#,##0_);[Red]($#,##0)";
        for (typed, format) in [
            (&["12%", "5"][..], "0%"),
            (&["12%", "abc", "5"], "0%"),
            (&["12%", "", "5"], "0%"),
            (&["1/2/2024", "5"], "m/d/yyyy"),
            (&["1/2/2024", "12%"], "0%"),
            (&["$5", "7"], MONEY),
            (&["=Z1", "5"], "0%"),
            (&["12%", "1/2/2024"], "0%"),
            (&["12%", "F2 1/2/2024"], "m/d/yyyy"),
            (&["12%", "5", "F2 1/2/2024"], "m/d/yyyy"),
            (&["12%", "$5"], MONEY),
            (&["5.5%", "12%"], "0.00%"),
            (&["1E+05", "5"], "0.00E+00"),
            (&["1,234", "5"], "#,##0"),
            (&["10:30", "5"], "h:mm"),
            (&["10:30", "1/2/2024"], "m/d/yyyy"),
            (&["12%", "=1+1"], "0%"),
            (&["12%", "=Z2"], "m/d/yyyy"),
            (&["1/2/2024", "10:30"], "h:mm"),
            (&["1 1/2", "5"], "# ?/?"),
            (&["12%", "1,234"], "0%"),
            (&["$5.25", "$7"], "$#,##0.00_);[Red]($#,##0.00)"),
        ] {
            let mut s = state();
            s.set_cell(at("Z1"), "12%").unwrap();
            s.set_cell(at("Z2"), "1/2/2024").unwrap();
            for entry in typed {
                s.select(at("A1"), false);
                if entry.is_empty() {
                    s.delete();
                } else {
                    let edited = entry.strip_prefix("F2 ");
                    if edited.is_some() {
                        s.toggle_edit();
                        while !s.editor().unwrap().buffer.text().is_empty() {
                            s.backspace();
                        }
                    }
                    s.type_text(edited.unwrap_or(entry));
                    s.confirm_all();
                }
            }
            let shown = |s: &GridState| {
                let format = s.book.format_at(s.sheet, at("A1"));
                format.map_or("General", |f| f.code()).to_owned()
            };
            assert_eq!(shown(&s), format, "{typed:?}");
            // Each entry is a step, with its format.
            for _ in typed {
                s.undo();
            }
            assert_eq!(shown(&s), "General", "{typed:?}");
            assert_eq!(s.input(at("A1")), None);
        }
        // A format chosen for the cells stays, whatever is typed.
        let mut s = state();
        s.select(at("A1"), false);
        s.set_number_format(NumberFormat::new("0.0%"));
        s.type_text("1/2/2024");
        assert!(s.commit());
        let code = s.book.format_at(s.sheet, at("A1")).map(|f| f.code());
        assert_eq!(code, Some("0.0%"));
    }

    #[test]
    fn ctrl_enter_changes_an_array_only_as_a_whole() {
        let mut s = state();
        let sheet = s.sheet;
        let block = CellRange::new(at("C2"), at("C4"));
        s.book
            .set_array_formula(sheet, block, "=ROW(A1:A3)")
            .unwrap();
        let refused = Some("You can't change part of an array");
        for (from, to) in [("C3", "D3"), ("C1", "C3"), ("C3", "C3")] {
            s.select(at(from), false);
            s.select(at(to), true);
            s.type_text("=7");
            s.confirm_all();
            assert_eq!(s.error(), refused, "{from}:{to}");
            assert!(s.editor().is_some(), "the entry stays open");
            s.confirm_array();
            assert_eq!(s.error(), refused, "{from}:{to} as an array");
            s.cancel();
        }
        assert_eq!(s.book.fixed_array(sheet, at("C3")), Some(block));
        assert!(!s.can_undo());
        // Every cell of it, and more, may be written over.
        s.select(at("B1"), false);
        s.select(at("C5"), true);
        s.type_text("7");
        s.confirm_all();
        assert_eq!(s.error(), None);
        for cell in ["B1", "C2", "C3", "C4", "C5"] {
            assert_eq!(s.input(at(cell)).as_deref(), Some("7"), "{cell}");
        }
        s.undo();
        assert_eq!(s.book.fixed_array(sheet, at("C3")), Some(block));
        assert_eq!(s.display(at("C4")).as_deref(), Some("3"));
    }

    #[test]
    fn ctrl_enter_with_a_syntax_error_keeps_the_editor_open() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.type_text("=1+");
        s.confirm_all();
        assert!(s.editor().is_some());
        assert!(s.error().is_some());
        assert_eq!(s.input(at("A1")), None);
    }

    #[test]
    fn ctrl_enter_without_an_edit_does_nothing() {
        let mut s = state();
        s.set_cell(at("A1"), "x").unwrap();
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.confirm_all();
        assert_eq!(s.input(at("A2")), None);
        assert!(!s.can_undo());
    }

    #[test]
    fn date_and_time_are_typed_as_entries_that_parse() {
        let mut s = state();
        s.insert_now(false);
        let date = s.editor().unwrap().buffer.text().to_owned();
        assert_eq!(date.split('/').count(), 3, "{date}");
        s.confirm(true);
        let (value, format) = CellValue::parse_input_with_format(&date).unwrap();
        assert!(matches!(value, CellValue::Number(n) if n > 40_000.));
        assert_eq!(format.unwrap().code(), "m/d/yyyy");
        assert_eq!(s.format_at(at("A1")).unwrap().code(), "m/d/yyyy");

        s.insert_now(true);
        let time = s.editor().unwrap().buffer.text().to_owned();
        assert!(time.ends_with(" AM") || time.ends_with(" PM"), "{time}");
        let (value, format) = CellValue::parse_input_with_format(&time).unwrap();
        assert!(matches!(value, CellValue::Number(n) if (0. ..1.).contains(&n)));
        assert_eq!(format.unwrap().code(), "h:mm AM/PM");
    }

    #[test]
    fn insert_date_while_editing_goes_at_the_caret() {
        let mut s = state();
        s.type_text("Due ");
        s.insert_now(false);
        let text = s.editor().unwrap().buffer.text().to_owned();
        assert!(text.starts_with("Due ") && text.contains("/20"), "{text}");
    }

    #[test]
    fn shift_and_ctrl_space_select_whole_lines_or_type_a_space() {
        let mut s = state();
        s.select(at("B2"), false);
        s.select(at("C3"), true);
        s.select_whole(Axis::Rows);
        assert_eq!(
            s.selection(),
            CellRange::new(at("A2"), CellRef::new(2, MAX_COLS - 1))
        );
        assert_eq!(s.active(), at("B2"));
        s.select_whole(Axis::Cols);
        assert_eq!(s.whole_lines(), (true, true));

        s.select(at("D4"), false);
        s.type_text("a");
        s.select_whole(Axis::Rows);
        assert_eq!(s.editor().unwrap().buffer.text(), "a ");
        s.select_whole(Axis::Cols);
        assert_eq!(s.editor().unwrap().buffer.text(), "a ");
        assert_eq!(s.selection(), CellRange::single(at("D4")));
    }

    #[test]
    fn ctrl_end_goes_to_the_corner_of_the_used_range() {
        let mut s = state();
        s.go_end(false);
        assert_eq!(s.active(), at("A1"));
        s.set_cell(at("C7"), "x").unwrap();
        s.set_cell(at("F2"), "y").unwrap();
        s.go_end(false);
        assert_eq!(s.active(), at("F7"));
        s.select(at("B2"), false);
        s.go_end(true);
        assert_eq!(s.selection(), CellRange::new(at("B2"), at("F7")));
        assert_eq!(s.active(), at("B2"));
        s.select_to_start();
        assert_eq!(s.selection(), CellRange::new(at("A1"), at("B2")));
    }

    #[test]
    fn clear_all_takes_contents_formats_notes_and_links_in_one_step() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("B2"), "2").unwrap();
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        s.set_number_format(NumberFormat::new("0%"));
        s.toggle_font(crate::state::FontToggle::Bold);
        s.set_note("hello").unwrap();
        s.set_hyperlink("https://example.com", None).unwrap();
        let steps_before = s.revision();
        s.clear_all();
        assert_eq!(s.input(at("A1")), None);
        assert_eq!(s.input(at("B2")), None);
        assert!(!s.style_at(at("A1")).bold);
        assert_eq!(s.format_at(at("A1")), None);
        assert!(s.note_at(at("A1")).is_none());
        assert!(s.hyperlink_at(at("A1")).is_none());
        assert!(s.revision() > steps_before);
        s.undo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("100%"));
        assert!(s.style_at(at("A1")).bold);
        assert_eq!(s.format_at(at("A1")).unwrap().code(), "0%");
        assert!(s.note_at(at("A1")).is_some());
        assert!(s.hyperlink_at(at("A1")).is_some());
    }

    #[test]
    fn clear_contents_keeps_formats() {
        let mut s = state();
        s.set_cell(at("A1"), "1").unwrap();
        s.select(at("A1"), false);
        s.toggle_font(crate::state::FontToggle::Bold);
        s.clear_contents();
        assert_eq!(s.input(at("A1")), None);
        assert!(s.style_at(at("A1")).bold);
    }
}
