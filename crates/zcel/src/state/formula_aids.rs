//! Help while typing: the references of a formula for colouring, F4 on
//! the reference at the caret, completing a function name and showing
//! its arguments, and completing an entry from the values above and
//! below it in the column.

use std::ops::Range;

use zcel_core::formula::{A1Text, FormulaLocale, function_info, to_r1c1};
use zcel_core::{CellRange, CellRef, CellValue, SheetId};

use super::GridState;

/// A reference in the entry being typed: where it sits in the text (the
/// `=` included), the sheet it is on (`None` when the name is not a
/// sheet) and its cells. References are numbered for their colours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefHighlight {
    pub span: Range<usize>,
    pub sheet: Option<SheetId>,
    pub range: CellRange,
    pub index: usize,
}

/// A function name being typed and the names it could be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The typed prefix, in the entry's text.
    pub span: Range<usize>,
    pub names: Vec<&'static str>,
}

/// The function call the caret is in, as the argument hint shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallHint {
    /// The function's name in the formula language.
    pub name: String,
    pub args: Vec<&'static str>,
    /// The argument the caret is at.
    pub arg: usize,
    /// What the function gives, in one sentence (in English).
    pub description: &'static str,
}

/// The most rows AutoComplete looks through above and below the entry.
const AUTOCOMPLETE_ROWS: u32 = 10_000;

impl GridState {
    /// The references in the formula being typed, for colouring them and
    /// outlining their cells.
    pub fn reference_highlights(&self) -> Vec<RefHighlight> {
        let Some(e) = self.editor.as_ref().filter(|e| e.may_be_formula()) else {
            return Vec::new();
        };
        let typed = &e.buffer.text()[1..];
        let a1 = self.typed_a1(typed);
        let place = |at: usize| a1.as_ref().map_or(at, |a1| a1.typed_place(at)) + 1;
        self.formula_locale
            .reference_spans(a1.as_ref().map_or(typed, |a1| &a1.text))
            .into_iter()
            .enumerate()
            .map(|(index, r)| RefHighlight {
                span: place(r.span.start)..place(r.span.end),
                sheet: match r.sheet {
                    Some(name) => self.book.sheet_by_name(&name),
                    None => Some(e.home.0),
                },
                range: r.range,
                index,
            })
            .collect()
    }

    /// F4: cycles the `$` markers of the reference at the caret.
    /// In R1C1 a reference goes round the same way: `RC[1]`, `R1C2`,
    /// `R1C[1]`, `RC2`.
    pub fn toggle_absolute(&mut self) {
        if self.is_r1c1() {
            self.toggle_absolute_r1c1();
            return;
        }
        let Some(e) = self.editor.as_mut().filter(|e| e.may_be_formula()) else {
            return;
        };
        let cursor = e.buffer.cursor().saturating_sub(1);
        if let Some((src, caret)) = self
            .formula_locale
            .toggle_absolute(&e.buffer.text()[1..], cursor)
        {
            let begins = &e.buffer.text()[..1];
            let text = format!("{begins}{src}");
            e.buffer.rewrite(text, caret + 1);
            e.point = None;
        }
    }

    fn toggle_absolute_r1c1(&mut self) {
        let home = self.entry_cell();
        let Some(e) = self.editor.as_mut().filter(|e| e.may_be_formula()) else {
            return;
        };
        let (begins, typed) = e.buffer.text().split_at(1);
        let cursor = e.buffer.cursor().saturating_sub(1);
        let a1 = A1Text::of(typed, home);
        let Some((typed_at, a1_at)) = a1.reference_at(cursor) else {
            return;
        };
        let toggled = self.formula_locale.toggle_absolute(&a1.text, a1_at.end);
        let Some((toggled, _)) = toggled else {
            return;
        };
        // Only the reference changed: what follows it is as long as it was.
        let end = toggled.len() - (a1.text.len() - a1_at.end);
        let reference = to_r1c1(&toggled[a1_at.start..end], home);
        let caret = typed_at.start + reference.len() + 1;
        let text = format!(
            "{begins}{}{reference}{}",
            &typed[..typed_at.start],
            &typed[typed_at.end..]
        );
        e.buffer.rewrite(text, caret);
        e.point = None;
    }

    /// The function name being typed at the caret and the functions it
    /// could start, when there are any, named in the formula language.
    pub fn function_completion(&self) -> Option<Completion> {
        let e = self.editor.as_ref().filter(|e| e.is_formula())?;
        if e.buffer.selection().is_some() {
            return None;
        }
        let text = e.buffer.text();
        let span = self
            .formula_locale
            .name_prefix_at(&text[1..], e.buffer.cursor().checked_sub(1)?)?;
        let span = span.start + 1..span.end + 1;
        let prefix = FormulaLocale::fold_name(&text[span.clone()]);
        let names: Vec<&'static str> = self
            .formula_locale
            .function_names()
            .iter()
            .copied()
            .filter(|n| FormulaLocale::fold_name(n).starts_with(&prefix))
            .collect();
        (!names.is_empty()).then_some(Completion { span, names })
    }

    /// Puts `name(` in place of the function name being typed.
    pub fn accept_completion(&mut self, name: &str) {
        let Some(span) = self.function_completion().map(|c| c.span) else {
            return;
        };
        self.edit_text(|b| {
            b.end_step();
            b.replace(span, &format!("{name}("));
        });
    }

    /// The function call the caret is in: its name (in the formula
    /// language), its arguments, which one the caret is at and what the
    /// function does.
    pub fn call_hint(&self) -> Option<CallHint> {
        let e = self.editor.as_ref().filter(|e| e.may_be_formula())?;
        let locale = self.formula_locale;
        let call = locale.call_context(&e.buffer.text()[1..], e.buffer.cursor().checked_sub(1)?)?;
        let info = function_info(&call.name)?;
        let args = info.arg_list();
        // Past the named arguments, a repeating last one takes the rest.
        let arg = call.arg.min(args.len().saturating_sub(1));
        Some(CallHint {
            name: locale.function_name(&call.name).to_owned(),
            args,
            arg,
            description: info.description,
        })
    }

    /// What goes between a function's arguments as formulas are typed:
    /// `", "`, or `"; "` where decimals take the comma.
    pub fn argument_separator(&self) -> String {
        format!("{} ", self.formula_locale.list_separator())
    }

    /// AutoComplete: when the text typed so far starts exactly one of the
    /// text values in the same column's run of data, the rest of that
    /// value is added, selected, so typing on replaces it and Enter keeps
    /// it. Numbers, formulas and entries edited in the middle are left
    /// alone.
    pub(super) fn autocomplete_from_column(&mut self) {
        let Some(e) = &self.editor else {
            return;
        };
        let typed = e.buffer.text();
        if typed.is_empty()
            || e.is_formula()
            // Excel suggests nothing after a sign, which would make a
            // formula of the text suggested.
            || typed.starts_with(['\'', '+', '-'])
            || e.buffer.cursor() != typed.len()
            || e.buffer.selection().is_some()
            || !matches!(CellValue::parse_input(typed), Some(CellValue::Text(_)))
        {
            return;
        }
        let (sheet, at) = e.home;
        let lower = typed.to_lowercase();
        let mut found: Option<String> = None;
        let mut consider = |value: &str| -> bool {
            if value.len() <= typed.len() || !value.to_lowercase().starts_with(&lower) {
                return true;
            }
            match &found {
                Some(f) if f.eq_ignore_ascii_case(value) => true,
                Some(_) => false,
                None => {
                    found = Some(value.to_owned());
                    true
                }
            }
        };
        let text_at = |row: u32| -> Option<Option<String>> {
            let cell = CellRef::new(row, at.col);
            if !self.book.is_occupied(sheet, cell) {
                return None;
            }
            let is_formula = self
                .book
                .input(sheet, cell)
                .is_some_and(|i| i.starts_with('='));
            Some(match self.book.get(sheet, cell) {
                Some(CellValue::Text(t)) if !is_formula => Some(t.clone()),
                _ => None,
            })
        };
        let mut unique = true;
        for row in (at.row.saturating_sub(AUTOCOMPLETE_ROWS)..at.row).rev() {
            let Some(text) = text_at(row) else { break };
            if let Some(text) = text
                && !consider(&text)
            {
                unique = false;
                break;
            }
        }
        for row in at.row + 1..=at.row.saturating_add(AUTOCOMPLETE_ROWS) {
            if !unique {
                break;
            }
            let Some(text) = text_at(row) else { break };
            if let Some(text) = text
                && !consider(&text)
            {
                unique = false;
                break;
            }
        }
        let Some(value) = found.filter(|_| unique) else {
            return;
        };
        let rest: String = value.chars().skip(typed.chars().count()).collect();
        if let Some(e) = &mut self.editor {
            e.buffer.suggest(&rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, Direction};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    #[test]
    fn references_in_the_entry_are_numbered_and_resolved() {
        let mut s = state();
        s.add_sheet();
        let second = s.sheet();
        s.cycle_sheet(-1);
        s.type_text("=A1+Sheet2!B2:C3+Nowhere!D4");
        let refs = s.reference_highlights();
        assert_eq!(refs.len(), 3);
        assert_eq!(refs[0].span, 1..3);
        assert_eq!(refs[0].sheet, Some(s.sheet()));
        assert_eq!(refs[1].sheet, Some(second));
        assert_eq!(refs[1].range, CellRange::new(at("B2"), at("C3")));
        assert_eq!(refs[2].sheet, None);
        assert_eq!(refs[2].index, 2);
        s.cancel();
        s.type_text("plain");
        assert!(s.reference_highlights().is_empty());
    }

    #[test]
    fn f4_cycles_the_reference_at_the_caret() {
        let mut s = state();
        s.type_text("=A1+B2");
        s.toggle_absolute();
        assert_eq!(s.formula_text(), "=A1+$B$2");
        s.toggle_absolute();
        assert_eq!(s.formula_text(), "=A1+B$2");
        assert_eq!(s.editor().unwrap().buffer.cursor(), 7);
        s.cancel();
        s.type_text("text");
        s.toggle_absolute();
        assert_eq!(s.formula_text(), "text");
    }

    #[test]
    fn function_names_complete_and_arguments_are_hinted() {
        let mut s = state();
        s.type_text("=1+su");
        let c = s.function_completion().unwrap();
        assert_eq!(c.span, 3..5);
        assert_eq!(
            c.names,
            [
                "SUBSTITUTE",
                "SUBTOTAL",
                "SUM",
                "SUMIF",
                "SUMIFS",
                "SUMPRODUCT",
                "SUMSQ",
                "SUMX2MY2",
                "SUMX2PY2",
                "SUMXMY2"
            ]
        );
        s.accept_completion("SUM");
        assert_eq!(s.formula_text(), "=1+SUM(");
        assert!(s.function_completion().is_none());
        let hint = s.call_hint().unwrap();
        assert_eq!((hint.name.as_str(), hint.arg), ("SUM", 0));
        assert_eq!(hint.args[0], "number1");
        assert_eq!(hint.description, "Adds the numbers.");
        s.type_text("A1,B1,");
        assert_eq!(s.call_hint().unwrap().arg, 2); // clamped to the last argument
        s.type_text("xy");
        assert!(
            s.function_completion().is_none(),
            "no function starts with xy"
        );
        s.cancel();
        s.type_text("=A1");
        assert!(
            s.function_completion().is_none(),
            "a reference is not a name"
        );
    }

    #[test]
    fn autocomplete_offers_the_one_matching_value_in_the_column() {
        let mut s = state();
        s.set_cell(at("A1"), "Apples").unwrap();
        s.set_cell(at("A2"), "Apricots").unwrap();
        s.set_cell(at("A3"), "Bananas").unwrap();
        s.set_cell(at("A4"), "42").unwrap();
        s.set_cell(at("B1"), "Cherries").unwrap();
        s.select(at("A5"), false);
        s.type_text("b");
        let e = s.editor().unwrap();
        assert_eq!(e.buffer.text(), "bananas");
        assert_eq!(e.buffer.selected_text(), "ananas");
        // Typing on replaces the suggestion.
        s.type_text("e");
        assert_eq!(s.editor().unwrap().buffer.text(), "be");
        s.cancel();
        s.type_text("ap"); // two matches: nothing offered
        assert_eq!(s.editor().unwrap().buffer.text(), "ap");
        s.type_text("r");
        assert_eq!(s.editor().unwrap().buffer.text(), "apricots");
        s.confirm(true);
        assert_eq!(s.input(at("A5")).as_deref(), Some("apricots"));
        // Numbers and formulas are not completed; a gap ends the run.
        s.select(at("A6"), false);
        s.type_text("4");
        assert_eq!(s.editor().unwrap().buffer.text(), "4");
        s.cancel();
        s.type_text("=b");
        assert_eq!(s.editor().unwrap().buffer.text(), "=b");
        s.cancel();
        s.select(at("A8"), false);
        s.type_text("b");
        assert_eq!(s.editor().unwrap().buffer.text(), "b");
        s.cancel();
        // Backspace drops just the suggestion.
        s.select(at("A6"), false);
        s.type_text("ch");
        assert_eq!(
            s.editor().unwrap().buffer.text(),
            "ch",
            "other columns do not count"
        );
        s.cancel();
        s.select(at("B2"), false);
        s.type_text("c");
        assert_eq!(s.editor().unwrap().buffer.text(), "cherries");
        s.backspace();
        assert_eq!(s.editor().unwrap().buffer.text(), "c");
    }

    #[test]
    fn a_formula_points_at_another_sheet_and_comes_home() {
        let mut s = state();
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        s.set_cell(at("B2"), "5").unwrap();
        s.switch_sheet(first);
        s.type_text("=1+");
        s.switch_sheet(second);
        assert_eq!(s.sheet(), second);
        assert!(s.editing_away());
        s.click(at("B2"), false);
        assert_eq!(s.formula_text(), "=1+Sheet2!B2");
        assert_eq!(s.point_range(), Some(CellRange::single(at("B2"))));
        s.arrow(Direction::Down, true);
        assert_eq!(s.formula_text(), "=1+Sheet2!B2:B3");
        s.confirm(true);
        assert_eq!(s.sheet(), first);
        assert_eq!(s.input(at("A1")).as_deref(), Some("=1+Sheet2!B2:B3"));
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(6.)));
        assert_eq!(s.active(), at("A2"));
        assert!(!s.editing_away());

        // Escape comes home too, dropping the entry; plain text commits
        // when the sheet changes.
        s.type_text("=");
        s.switch_sheet(second);
        s.cancel();
        assert_eq!(s.sheet(), first);
        assert_eq!(s.input(at("A2")), None);
        s.type_text("hello");
        s.switch_sheet(second);
        assert_eq!(s.sheet(), second);
        assert!(s.editor().is_none());
        s.switch_sheet(first);
        assert_eq!(s.input(at("A2")).as_deref(), Some("hello"));
    }

    /// Ctrl+Enter, Ctrl+Shift+Enter and Enter all enter a formula where it
    /// was begun, in the cells selected there, wherever it points.
    #[test]
    fn a_formula_pointing_at_another_sheet_fills_the_cells_it_began_in() {
        let filled = |confirm: fn(&mut GridState)| {
            let mut s = state();
            let first = s.sheet();
            s.add_sheet();
            let second = s.sheet();
            for (cell, value) in [("B2", "5"), ("B3", "6")] {
                s.set_cell(at(cell), value).unwrap();
            }
            s.switch_sheet(first);
            s.select(at("A1"), false);
            s.select(at("A2"), true);
            s.type_text("=");
            s.switch_sheet(second);
            s.click(at("B2"), false);
            s.click(at("B3"), true);
            confirm(&mut s);
            assert_eq!(s.sheet(), first);
            assert!(s.editor().is_none(), "{:?}", s.error());
            assert_eq!(s.selection(), CellRange::new(at("A1"), at("A2")));
            assert_eq!(s.book.input(second, at("A1")), None);
            assert_eq!(s.book.input(second, at("B2")).as_deref(), Some("5"));
            let inputs = ["A1", "A2"].map(|c| s.input(at(c)).unwrap_or_default().into_owned());
            s.undo();
            assert_eq!((s.sheet(), s.input(at("A1"))), (first, None));
            inputs
        };
        let copied = filled(GridState::confirm_all);
        assert_eq!(copied, ["=Sheet2!B2:B3", "=Sheet2!B3:B4"]);
        let array = filled(GridState::confirm_array);
        assert_eq!(array, ["=Sheet2!B2:B3", ""]);
        let entered = filled(|s| s.confirm(true));
        assert_eq!(entered, ["=Sheet2!B2:B3", ""]);
    }

    #[test]
    fn formulas_are_typed_and_shown_in_the_formula_language() {
        use zcel_core::formula::FormulaLocale;
        let mut s = state();
        s.set_formula_locale(FormulaLocale::DeDe);
        s.type_text("=SUMME(1,5;{1.2};WAHR;\"a;b\")");
        assert!(s.commit());
        // Cells keep the invariant form, which is what files save.
        assert_eq!(
            s.input(at("A1")).as_deref(),
            Some("=SUM(1.5,{1,2},TRUE,\"a;b\")")
        );
        assert_eq!(s.formula_text(), "=SUMME(1,5;{1.2};WAHR;\"a;b\")");
        s.begin_edit();
        assert_eq!(
            s.editor().unwrap().buffer.text(),
            "=SUMME(1,5;{1.2};WAHR;\"a;b\")"
        );
        s.cancel();

        // A syntax error is found in the invariant form and kept open.
        s.select(at("B1"), false);
        s.type_text("=SUMME(");
        assert!(!s.commit());
        assert!(s.editor().is_some());
        s.cancel();

        // Completion, hints and F4 work on the localised text.
        s.type_text("=1;sve");
        let c = s.function_completion().unwrap();
        assert_eq!(c.names, ["SVERWEIS"]);
        s.accept_completion("SVERWEIS");
        s.type_text("A1;B1:C2;");
        let hint = s.call_hint().unwrap();
        assert_eq!((hint.name.as_str(), hint.arg), ("SVERWEIS", 2));
        assert_eq!(hint.args[0], "lookup_value");
        assert!(hint.description.contains("first column"));
        assert_eq!(s.argument_separator(), "; ");
        s.cancel();
        s.type_text("=WENN(1,5;A1");
        s.toggle_absolute();
        assert_eq!(s.formula_text(), "=WENN(1,5;$A$1");
        let refs = s.reference_highlights();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].span, 10..14);
        s.cancel();

        // Ctrl+Enter and array formulas commit the invariant form too.
        s.select(at("C1"), false);
        s.select(at("C2"), true);
        s.type_text("=ZEILE(A1)*1,5");
        s.confirm_all();
        assert_eq!(s.input(at("C2")).as_deref(), Some("=ROW(A2)*1.5"));
        s.select(at("D1"), false);
        s.select(at("D2"), true);
        s.type_text("=MTRANS({1.2})");
        s.confirm_array();
        assert_eq!(s.input(at("D1")).as_deref(), Some("=TRANSPOSE({1,2})"));
        s.select(at("D1"), false);
        assert_eq!(s.formula_text(), "{=MTRANS({1.2})}");

        // Switching language mid-entry carries the entry over.
        s.type_text("=SUMME(1,5;2)");
        s.set_formula_locale(FormulaLocale::FrFr);
        assert_eq!(s.formula_text(), "=SOMME(1,5;2)");
        s.set_formula_locale(FormulaLocale::EnUs);
        assert_eq!(s.formula_text(), "=SUM(1.5,2)");
        s.cancel();
        assert_eq!(s.formula_text(), "{=TRANSPOSE({1,2})}");
    }

    #[test]
    fn turkish_names_complete_whichever_i_is_typed() {
        let mut s = state();
        s.set_formula_locale(FormulaLocale::TrTr);
        // `ind` starts İNDİS, as Turkish Excel takes it.
        s.type_text("=ind");
        let c = s.function_completion().unwrap();
        assert!(c.names.contains(&"İNDİS"), "{:?}", c.names);
        s.accept_completion("İNDİS");
        s.type_text("A1:B2;");
        let hint = s.call_hint().unwrap();
        assert_eq!((hint.name.as_str(), hint.arg), ("İNDİS", 1));
        s.cancel();
        s.type_text("=eğer(doğru;1,5)");
        assert!(s.commit());
        assert_eq!(s.input(at("A1")).as_deref(), Some("=IF(TRUE,1.5)"));
        s.select(at("A1"), false);
        assert_eq!(s.formula_text(), "=EĞER(DOĞRU;1,5)");
    }

    #[test]
    fn error_values_are_typed_and_shown_in_the_formula_language() {
        use zcel_core::formula::FormulaLocale;
        let mut s = state();
        s.set_formula_locale(FormulaLocale::FiFi);
        s.type_text("=JOS(TOSI;#PUUTTUU!;1)");
        assert!(s.commit());
        assert_eq!(s.input(at("A1")).as_deref(), Some("=IF(TRUE,#N/A,1)"));
        let value = s.value(at("A1")).cloned().unwrap();
        assert_eq!(value, CellValue::Error(zcel_core::CellError::NA));
        // The cell shows it as Finnish Excel does, the formula bar too.
        assert_eq!(s.value_text(&value), "#PUUTTUU!");
        s.select(at("A1"), false);
        assert_eq!(s.formula_text(), "=JOS(TOSI;#PUUTTUU!;1)");
        // English values typed there are taken as well.
        s.select(at("A2"), false);
        s.type_text("=1/0+#REF!");
        assert!(s.commit());
        assert_eq!(s.input(at("A2")).as_deref(), Some("=1/0+#REF!"));
        let value = s.value(at("A2")).cloned().unwrap();
        assert_eq!(s.value_text(&value), "#JAKO/0!");
        s.set_formula_locale(FormulaLocale::EnUs);
        assert_eq!(s.value_text(&value), "#DIV/0!");
        assert_eq!(s.value_text(&CellValue::Bool(true)), "TRUE");
    }

    #[test]
    fn files_get_the_invariant_form_whatever_the_formula_language() {
        use zcel_core::formula::FormulaLocale;
        let mut s = state();
        s.set_formula_locale(FormulaLocale::FrFr);
        s.type_text("=SI(VRAI;NB.SI(B1:B3;\">0,5\");{1.2;3.4})");
        assert!(s.commit());
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Book.xlsx");
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let loaded = zcel_io::load(&path).unwrap();
        let sheet = loaded.book.first_visible_sheet();
        assert_eq!(
            loaded.book.input(sheet, at("A1")).as_deref(),
            Some("=IF(TRUE,COUNTIF(B1:B3,\">0,5\"),{1,2;3,4})")
        );
    }
}
