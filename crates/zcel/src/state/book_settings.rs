//! The settings a workbook carries for all its cells: precision as
//! displayed, the reference style and the date system. Options changes
//! them, together as one step to undo.

use std::borrow::Cow;

use zcel_core::formula::{A1Text, from_either_style, from_r1c1, to_r1c1};
use zcel_core::{CellInput, CellRange, CellRef, DateSystem, RefStyle, SheetId};

use super::{Change, GridState};

/// The workbook's settings, as Options shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookSettings {
    /// "Set precision as displayed".
    pub as_displayed: bool,
    /// "R1C1 reference style".
    pub style: RefStyle,
    /// "Use 1904 date system".
    pub dates: DateSystem,
}

/// The settings to put back, and the numbers that precision as displayed
/// rounded as it was turned on.
#[derive(Debug, Clone)]
pub(super) struct SettingsStep {
    was: BookSettings,
    numbers: Vec<(SheetId, CellRef, CellInput)>,
}

/// The numbers a change of number formats rounded, and where the formats
/// changed, on one sheet.
#[derive(Debug, Clone)]
pub(super) struct RoundedStep {
    sheet: SheetId,
    areas: Vec<CellRange>,
    numbers: Vec<(SheetId, CellRef, CellInput)>,
}

impl GridState {
    pub fn book_settings(&self) -> BookSettings {
        BookSettings {
            as_displayed: self.book.precision_as_displayed(),
            style: self.book.reference_style(),
            dates: self.book.date_system(),
        }
    }

    /// Changes the workbook's settings, as one undoable step. Undoing it
    /// brings back the digits that precision as displayed took, which
    /// Excel cannot.
    pub fn set_book_settings(&mut self, settings: BookSettings) {
        if settings == self.book_settings() || !self.commit() {
            return;
        }
        let was = self.book_settings();
        self.put_style_and_dates(settings);
        let numbers = self.book.set_precision_as_displayed(settings.as_displayed);
        let step = SettingsStep { was, numbers };
        self.revision += 1;
        self.push_change(Change {
            settings: Some(step),
            ..Change::at(self.view())
        });
    }

    fn put_style_and_dates(&mut self, to: BookSettings) {
        self.book.set_reference_style(to.style);
        self.book.set_date_system(to.dates);
    }

    pub(super) fn revert_settings(&mut self, step: SettingsStep) -> SettingsStep {
        let was = self.book_settings();
        self.put_style_and_dates(step.was);
        let numbers = (self.book).restore_precision(step.was.as_displayed, &step.numbers);
        SettingsStep { was, numbers }
    }

    /// Changes the number formats of `areas` by `change`: with precision as
    /// displayed the numbers there that get another are rounded to it, for
    /// the same step to undo.
    pub(super) fn round_to_formats(
        &mut self,
        areas: Vec<CellRange>,
        change: impl FnOnce(&mut Self, &[CellRange]),
    ) -> Option<RoundedStep> {
        let formats = self.book.formats_of_numbers(self.sheet, &areas);
        change(self, &areas);
        if !self.book.precision_as_displayed() {
            return None;
        }
        let sheet = self.sheet;
        let numbers = self.book.round_to_formats(sheet, &areas, &formats);
        Some(RoundedStep {
            sheet,
            areas,
            numbers,
        })
    }

    /// Puts back what a change of formats rounded, once the formats are
    /// back.
    pub(super) fn revert_rounded(&mut self, step: RoundedStep) -> RoundedStep {
        let numbers = (self.book).restore_rounded(step.sheet, &step.areas, &step.numbers);
        RoundedStep { numbers, ..step }
    }

    // ---- R1C1 --------------------------------------------------------------

    /// Whether formulas and references are shown and typed in R1C1.
    pub fn is_r1c1(&self) -> bool {
        self.book.reference_style() == RefStyle::R1C1
    }

    /// The cell a formula shown or typed now belongs to.
    pub(super) fn entry_cell(&self) -> CellRef {
        self.editor.as_ref().map_or(self.active, |e| e.home.1)
    }

    /// What a cell shows while the sheet shows formulas: its input, as
    /// the formula bar has it.
    pub fn formula_in_cell(&self, at: CellRef) -> Option<String> {
        let input = self.input(at)?;
        Some(self.shown_input(&input, at).into_owned())
    }

    /// What writes A1 text in the workbook's reference style, for a
    /// formula in the cell given.
    pub(super) fn style_writer(&self) -> fn(&str, CellRef) -> String {
        if self.is_r1c1() {
            to_r1c1
        } else {
            |text, _| text.to_owned()
        }
    }

    /// Formula text in the workbook's reference style, for a formula in
    /// `at`.
    pub(super) fn in_style<'a>(&self, formula: &'a str, at: CellRef) -> Cow<'a, str> {
        if self.is_r1c1() {
            Cow::Owned(to_r1c1(formula, at))
        } else {
            Cow::Borrowed(formula)
        }
    }

    /// Text typed in the workbook's reference style, in A1. Either style is
    /// understood in both.
    pub(super) fn typed_in_a1<'a>(&self, typed: &'a str) -> Cow<'a, str> {
        self.typed_in_a1_at(typed, self.entry_cell())
    }

    pub(super) fn typed_in_a1_at<'a>(&self, typed: &'a str, at: CellRef) -> Cow<'a, str> {
        if self.is_r1c1() {
            Cow::Owned(from_r1c1(typed, at))
        } else {
            Cow::Owned(from_either_style(typed, at))
        }
    }

    /// The formula being typed, without its `=`, as it reads in A1.
    pub(super) fn typed_a1(&self, typed: &str) -> Option<A1Text> {
        self.is_r1c1().then(|| A1Text::of(typed, self.entry_cell()))
    }

    /// A column's heading: its letters, or its number in R1C1.
    pub fn column_heading(&self, col: u32) -> String {
        if self.is_r1c1() {
            (col + 1).to_string()
        } else {
            zcel_core::column_name(col)
        }
    }

    /// A cell by name: `B2`, or `R2C2`.
    pub fn cell_name(&self, at: CellRef) -> String {
        if self.is_r1c1() {
            format!("R{}C{}", at.row + 1, at.col + 1)
        } else {
            at.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::formula::FormulaLocale;
    use zcel_core::{Book, CellValue, Direction, NumberFormat};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(400., 800.);
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn number(s: &GridState, cell: &str) -> f64 {
        match s.value(at(cell)) {
            Some(CellValue::Number(n)) => *n,
            other => panic!("{cell}: {other:?}"),
        }
    }

    fn r1c1(cells: &[(&str, &str)]) -> GridState {
        let mut s = state(cells);
        s.set_book_settings(BookSettings {
            style: RefStyle::R1C1,
            ..s.book_settings()
        });
        s
    }

    #[test]
    fn the_settings_are_one_step_and_undo_brings_the_digits_back() {
        let mut s = state(&[("A1", "1.26"), ("A2", "=A1*2")]);
        s.select(at("A1"), false);
        s.set_number_format(NumberFormat::new("0.0"));
        let (steps, was) = (s.undo_len(), s.book_settings());
        let new = BookSettings {
            as_displayed: true,
            style: RefStyle::R1C1,
            dates: DateSystem::From1904,
        };
        s.set_book_settings(new);
        assert_eq!(s.undo_len(), steps + 1);
        for _ in 0..2 {
            assert_eq!(s.book_settings(), new);
            assert_eq!((number(&s, "A1"), number(&s, "A2")), (1.3, 2.6));
            s.undo();
            assert_eq!(s.book_settings(), was);
            assert_eq!((number(&s, "A1"), number(&s, "A2")), (1.26, 2.52));
            s.redo();
        }
        // Turned off again they stay rounded, as in Excel.
        s.set_book_settings(BookSettings {
            as_displayed: false,
            ..new
        });
        assert_eq!(number(&s, "A1"), 1.3);
        let steps = s.undo_len();
        s.set_book_settings(s.book_settings());
        assert_eq!(s.undo_len(), steps, "nothing changed");
    }

    #[test]
    fn with_precision_as_displayed_a_new_format_rounds_at_once() {
        let mut s = state(&[("A1", "1.26"), ("A2", "=A1*2")]);
        s.set_book_settings(BookSettings {
            as_displayed: true,
            ..s.book_settings()
        });
        s.select(at("A1"), false);
        s.set_number_format(NumberFormat::new("0.0"));
        for _ in 0..2 {
            assert_eq!((number(&s, "A1"), number(&s, "A2")), (1.3, 2.6));
            s.undo();
            assert_eq!((number(&s, "A1"), number(&s, "A2")), (1.26, 2.52));
            s.redo();
        }
        // More decimals bring nothing back.
        s.set_number_format(NumberFormat::new("0.00"));
        assert_eq!(number(&s, "A1"), 1.3);
        // A formula's own format rounds its result, there and back.
        s.select(at("A2"), false);
        s.set_number_format(NumberFormat::new("0"));
        assert_eq!(number(&s, "A2"), 3.);
        s.undo();
        assert_eq!(number(&s, "A2"), 2.6);
    }

    /// A file's numbers may have more digits than they show. Undo gives
    /// them back as they were, whatever was done to them.
    #[test]
    fn undo_rounds_nothing_a_file_left_whole() {
        let mut s = state(&[("A1", "1.26"), ("A2", "=A1*2"), ("B1", "7")]);
        s.select(at("A1"), false);
        s.set_number_format(NumberFormat::new("0.0"));
        s.book.read_precision_as_displayed();
        let off = BookSettings {
            as_displayed: false,
            ..s.book_settings()
        };
        type Step = fn(&mut GridState, BookSettings);
        let steps: [(&str, Step); 5] = [
            ("typed over", |s, _| {
                s.type_text("5.55");
                assert!(s.commit());
            }),
            ("cleared", |s, _| s.delete()),
            ("another format", |s, _| {
                s.set_number_format(NumberFormat::new("0"));
            }),
            ("a style", |s, _| {
                s.set_number_format(NumberFormat::general());
            }),
            ("the setting", |s, off| s.set_book_settings(off)),
        ];
        for (what, step) in steps {
            s.select(at("A1"), false);
            step(&mut s, off);
            let after = s.value(at("A1")).cloned();
            for _ in 0..2 {
                s.undo();
                assert_eq!(number(&s, "A1"), 1.26, "{what}");
                assert_eq!(number(&s, "A2"), 2.52, "{what}");
                assert!(s.book_settings().as_displayed, "{what}");
                s.redo();
                assert_eq!(s.value(at("A1")).cloned(), after, "{what}");
            }
            s.undo();
        }
    }

    /// As Excel has it: what is moved, copied, filled or sorted, and a
    /// format that is the one there was, leave a file's numbers whole.
    #[test]
    fn only_typing_and_a_new_format_round() {
        let mut s = state(&[("A1", "2.26"), ("A2", "1.26"), ("D1", "7.77")]);
        let formatted = CellRange::new(at("A1"), at("F9"));
        s.book
            .set_format(s.sheet, formatted, NumberFormat::new("0.0"));
        s.book.read_precision_as_displayed();
        s.select(at("A1"), false);
        s.set_number_format(NumberFormat::new("0.0"));
        assert_eq!(number(&s, "A1"), 2.26);
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.sort_by_active(false, false).unwrap();
        assert_eq!((number(&s, "A1"), number(&s, "A2")), (1.26, 2.26));
        s.fill_to(CellRange::new(at("A1"), at("A4")));
        assert_eq!((number(&s, "A3"), number(&s, "A4")), (3.26, 4.26));

        s.select(at("D1"), false);
        let text = s.copy(false);
        s.select(at("E1"), false);
        s.paste(text.as_deref());
        assert_eq!(number(&s, "E1"), 7.77);
        s.select(at("D1"), false);
        let text = s.copy(true);
        s.select(at("F1"), false);
        s.paste(text.as_deref());
        assert_eq!(number(&s, "F1"), 7.77);
        s.insert_lines(zcel_core::Axis::Rows).unwrap();
        assert_eq!(number(&s, "F2"), 7.77);

        // And typing rounds, to a format the cell had from typing too.
        s.set_cell(at("B2"), "1.268").unwrap();
        assert_eq!(number(&s, "B2"), 1.3);
        s.set_cell(at("H1"), "$2.50").unwrap();
        s.select(at("H1"), false);
        s.type_text("1.268");
        assert!(s.commit());
        assert_eq!(number(&s, "H1"), 1.27);
        s.undo();
        assert_eq!(number(&s, "H1"), 2.5);
    }

    #[test]
    fn formulas_are_shown_edited_and_typed_in_r1c1() {
        let mut s = r1c1(&[("A1", "4"), ("B2", "=A1*2+$A$1")]);
        s.select(at("B2"), false);
        assert_eq!(s.formula_text(), "=R[-1]C[-1]*2+R1C1");
        s.begin_edit();
        assert_eq!(s.editor().unwrap().buffer.text(), "=R[-1]C[-1]*2+R1C1");
        s.edit_text(|b| b.insert("+rc1"));
        assert!(s.commit());
        assert_eq!(s.input(at("B2")).as_deref(), Some("=A1*2+$A$1+$A2"));
        // Unchanged it is no change.
        let steps = s.undo_len();
        s.begin_edit();
        assert!(s.commit());
        assert_eq!(s.undo_len(), steps);
        // Text that looks like a reference is text.
        s.select(at("C1"), false);
        s.type_text("R1C1");
        assert!(s.commit());
        assert_eq!(s.input(at("C1")).as_deref(), Some("R1C1"));
    }

    /// Excel takes these for formulas, in either style.
    #[test]
    fn an_entry_that_starts_with_a_sign_is_read_in_r1c1() {
        for (typed, input) in [
            ("+RC[-1]*2", "=+A2*2"),
            ("-R1C1", "=-$A$1"),
            // A1 has a cell of this name.
            ("+RC1", "=+$A2"),
            ("@SUM(C1)", "=SUM($A:$A)"),
            ("-5", "-5"),
            // The same in both styles, and left to what A1 does with it.
            ("-Rate", "=-Rate"),
            ("-5 R", "-5 R"),
        ] {
            let mut s = r1c1(&[]);
            s.select(at("B2"), false);
            s.type_text(typed);
            assert!(s.commit(), "{typed}");
            assert_eq!(s.input(at("B2")).as_deref(), Some(input), "{typed}");
        }
    }

    /// What a formula lacks is added to it in R1C1 too.
    #[test]
    fn an_unclosed_entry_is_closed_in_r1c1() {
        for (typed, input) in [
            ("=SUM(RC[-1]", "=SUM(A2)"),
            ("+SUM(RC[-1]", "=+SUM(A2)"),
            ("+RC1*(1+2", "=+$A2*(1+2)"),
        ] {
            let mut s = r1c1(&[]);
            s.select(at("B2"), false);
            s.type_text(typed);
            assert!(s.commit(), "{typed}");
            assert_eq!(s.input(at("B2")).as_deref(), Some(input), "{typed}");
        }
    }

    #[test]
    fn f4_goes_round_after_a_sign_in_r1c1() {
        let mut s = r1c1(&[]);
        s.select(at("B2"), false);
        s.type_text("+RC[-1]");
        s.toggle_absolute();
        assert_eq!(s.editor.as_ref().unwrap().buffer.text(), "+R2C1");
        assert!(s.commit());
        assert_eq!(s.input(at("B2")).as_deref(), Some("=+$A$2"));
    }

    #[test]
    fn a_list_of_areas_is_gone_to_in_r1c1() {
        let mut s = r1c1(&[]);
        s.go_to_reference("R1C1,R3C3:R4C4").unwrap();
        assert_eq!(s.active, at("A1"));
        assert!(s.several_areas());
        let areas = [
            CellRange::single(at("A1")),
            CellRange::new(at("C3"), at("D4")),
        ];
        assert_eq!(s.areas(), areas);
    }

    /// Opened and closed again, a formula is what it was.
    #[test]
    fn the_names_of_a_lambda_are_edited_in_r1c1() {
        let formula = "=SUM(MAKEARRAY(2,3,LAMBDA(r,c,r*c)))";
        let mut s = r1c1(&[("B2", formula)]);
        s.select(at("B2"), false);
        assert_eq!(s.formula_text(), formula);
        s.begin_edit();
        s.edit_text(|b| b.insert("+1"));
        assert!(s.commit());
        assert_eq!(s.input(at("B2")).unwrap(), format!("{formula}+1"));
        assert_eq!(number(&s, "B2"), 19.);
    }

    #[test]
    fn pointing_writes_r1c1_and_the_references_are_found() {
        let mut s = r1c1(&[]);
        s.select(at("C3"), false);
        s.type_text("=SUM(");
        s.arrow(Direction::Up, false);
        s.arrow(Direction::Left, true);
        let text = |s: &GridState| s.editor().unwrap().buffer.text().to_owned();
        assert_eq!(text(&s), "=SUM(R[-1]C[-1]:R[-1]C");
        s.type_text(",");
        s.click(at("A1"), false);
        s.drag_to(at("A2"));
        assert_eq!(text(&s), "=SUM(R[-1]C[-1]:R[-1]C,R[-2]C[-2]:R[-1]C[-2]");
        let found = s.reference_highlights();
        let found: Vec<_> = found
            .iter()
            .map(|h| {
                (
                    &text(&s)[h.span.clone()] == "R[-1]C[-1]:R[-1]C",
                    h.range.to_string(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(true, "B2:C2".to_owned()), (false, "A1:A2".to_owned())]
        );
        s.type_text(")");
        assert!(s.commit());
        assert_eq!(s.input(at("C3")).as_deref(), Some("=SUM(B2:C2,A1:A2)"));
    }

    #[test]
    fn autosum_proposes_in_r1c1() {
        let mut s = r1c1(&[("B1", "1"), ("B2", "2")]);
        s.select(at("B3"), false);
        s.auto_sum(zcel_core::autosum::AutoSumFunction::Sum)
            .unwrap();
        let e = s.editor().unwrap();
        assert_eq!(e.buffer.text(), "=SUM(R[-2]C:R[-1]C)");
        assert_eq!(
            &e.buffer.text()[e.buffer.selection().unwrap()],
            "R[-2]C:R[-1]C"
        );
        // Pointing elsewhere takes its place.
        s.click(at("A1"), false);
        assert_eq!(s.editor().unwrap().buffer.text(), "=SUM(R[-2]C[-1])");
        assert!(s.commit());
        assert_eq!(
            s.formula_in_cell(at("B3")).as_deref(),
            Some("=SUM(R[-2]C[-1])")
        );
    }

    #[test]
    fn f4_goes_round_the_four_kinds_of_reference() {
        let mut s = r1c1(&[]);
        s.select(at("C3"), false);
        s.type_text("=RC[-1]*2+R1C1");
        s.edit_text(|b| b.move_to(3, false));
        let mut seen = Vec::new();
        for _ in 0..4 {
            s.toggle_absolute();
            seen.push(s.editor().unwrap().buffer.text().to_owned());
        }
        let expected = ["=R3C2", "=R3C[-1]", "=RC2", "=RC[-1]"].map(|r| format!("{r}*2+R1C1"));
        assert_eq!(seen, expected);
    }

    /// Excel does not open a file with `R2C2` or `R` left as a name.
    #[test]
    fn a_workbook_in_a1_takes_r1c1_references_too() {
        let mut s = GridState::new(Book::new());
        for (typed, held) in [
            ("=R2C2+1", "=$B$2+1"),
            ("=SUM(R[1]C:R[2]C)", "=SUM(D5:D6)"),
            ("=LET(c,A1,c*2)", "=LET(c,A1,c*2)"),
        ] {
            s.select(at("D4"), false);
            s.type_text(typed);
            s.confirm(true);
            assert_eq!(s.input(at("D4")).as_deref(), Some(held));
        }
        assert_eq!(s.typed_input("=R3C1:R4C1", at("A1")), "=$A$3:$A$4");
        s.define_name("Both", None, "Sheet1!R3C1:R4C1").unwrap();
        assert_eq!(s.book.name_formula("Both", None), Some("Sheet1!$A$3:$A$4"));
    }

    #[test]
    fn the_formula_language_and_r1c1_go_together() {
        let mut s = r1c1(&[("A1", "4")]);
        for locale in FormulaLocale::ALL {
            s.set_formula_locale(locale);
            s.select(at("B2"), false);
            let formula = "=SUM(A1,1.5,$A:$A)+IF(A1>1,\"R1C1\",2:2)";
            s.set_cell(at("B2"), formula).unwrap();
            let shown = s.formula_text().into_owned();
            assert!(shown.contains("R[-1]C[-1]"), "{locale:?}: {shown}");
            assert_eq!(
                s.typed_input(&shown, at("B2")),
                formula,
                "{locale:?}: {shown}"
            );
            s.begin_edit();
            let ranges: Vec<_> = s.reference_highlights().iter().map(|h| h.range).collect();
            assert_eq!(ranges.len(), 4, "{locale:?}: {shown}");
            s.cancel();
        }
    }

    #[test]
    fn the_name_box_shows_and_takes_r1c1() {
        let mut s = r1c1(&[]);
        s.select(at("B2"), false);
        assert_eq!(s.name_box_text(), "R2C2");
        s.name_box_enter("R3C4:R5C6").unwrap();
        assert_eq!(s.selection().to_string(), "D3:F5");
        assert_eq!(s.name_box_text(), "R3C4:R5C6");
        s.go_to_reference("C2").unwrap();
        assert_eq!(s.selection().to_string(), "B:B");
        assert_eq!(s.name_box_text(), "C2");
        assert_eq!(s.column_heading(27), "28");
    }

    #[test]
    fn a_call_from_insert_function_goes_in_in_r1c1() {
        let mut s = r1c1(&[]);
        s.select(at("B2"), false);
        assert!(s.begin_function_entry());
        s.edit_text(|b| b.insert("RC[1]+"));
        let place = s.insert_call("SUM").unwrap();
        s.write_call(&place, &["A1:A3".to_owned()]);
        assert_eq!(
            s.editor().unwrap().buffer.text(),
            "=RC[1]+SUM(R[-1]C[-1]:R[1]C[-1])"
        );
        let (_, args) = s.call_in_entry(true).unwrap();
        assert_eq!(args, ["A1:A3"]);
    }
}
