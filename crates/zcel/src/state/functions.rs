//! Insert Function and Function Arguments on the grid: the entry the
//! dialogs write the call into, which call of it they open on, and the
//! values they show. Formulas pass in their invariant form; the entry
//! holds them in the formula language.

use zcel_core::formula::{CallText, call_text, call_to_edit};
use zcel_core::{ArgumentValue, CellRange, CellRef};

use super::{EditKind, GridState};

/// The entry a call is being written into, with the text on both sides
/// of the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallPlace {
    before: String,
    after: String,
    /// The formula as it was, which stays as long as no argument changes.
    original: Option<(Vec<String>, String)>,
    pub name: String,
}

impl GridState {
    /// Opens the active cell's entry for a function: as F2 does when the
    /// cell holds a formula or is being edited, else with `=` in place of
    /// what it holds. `false` when the cell cannot be typed in.
    pub fn begin_function_entry(&mut self) -> bool {
        // An entry begun with a sign is taken for the formula it makes.
        if let Some(e) = self.editor.as_mut().filter(|e| e.may_be_formula())
            && !e.is_formula()
        {
            let text = e.buffer.text();
            let typed = text.strip_prefix('@').unwrap_or(text);
            let caret = (e.buffer.cursor() + 1 - (text.len() - typed.len())).max(1);
            let text = format!("={typed}");
            e.buffer.rewrite(text, caret);
        }
        let formula = self
            .editor
            .as_ref()
            .map(|e| e.buffer.text().starts_with('='))
            .unwrap_or_else(|| {
                self.input(self.active)
                    .is_some_and(|input| input.starts_with('='))
            });
        if formula {
            self.begin_edit();
        } else {
            self.editor = None;
            self.type_text("=");
        }
        self.editor.is_some()
    }

    /// The call the entry's caret is in, or its last one, to show in
    /// Function Arguments.
    pub fn call_in_entry(&self, at_caret: bool) -> Option<(CallPlace, Vec<String>)> {
        let input = self.entry_input()?;
        let src = input.strip_prefix('=')?;
        // The caret is in the text as typed; its place among the calls is
        // the same from the front as it is in the invariant form.
        let caret = at_caret.then(|| {
            let e = self.editor.as_ref()?;
            let typed = e.buffer.text().get(1..e.buffer.cursor().max(1))?;
            let typed = self.typed_in_a1(typed);
            Some(self.formula_locale.delocalize(&typed).len())
        });
        let CallText { name, span, args } = call_to_edit(src, caret.flatten())?;
        Some((
            CallPlace {
                before: src[..span.start].to_owned(),
                after: src[span.end..].to_owned(),
                original: Some((args.clone(), src[span].to_owned())),
                name,
            },
            args,
        ))
    }

    /// Puts the function `name` at the entry's caret, in place of what is
    /// selected, and says where it is.
    pub fn insert_call(&mut self, name: &str) -> Option<CallPlace> {
        let e = self.editor.as_ref()?;
        let text = e.buffer.text();
        let range = e
            .buffer
            .selection()
            .unwrap_or(e.buffer.cursor()..e.buffer.cursor());
        let side = |text: &str| {
            let text = self.typed_in_a1(text);
            self.formula_locale.delocalize(&text).into_owned()
        };
        let mut before = side(text.get(1..range.start.max(1))?);
        // After a value Excel adds the call to it.
        if before
            .trim_end()
            .ends_with(|c: char| !"(,+-*/^&=<>{;".contains(c))
        {
            before.push('+');
        }
        let place = CallPlace {
            before,
            after: side(&text[range.end.max(1)..]),
            original: None,
            name: name.to_owned(),
        };
        self.write_call(&place, &[]);
        Some(place)
    }

    /// Writes the call with `args` into the entry.
    pub fn write_call(&mut self, place: &CallPlace, args: &[String]) {
        let call = self.call_source(place, args);
        let locale = self.formula_locale;
        let home = self.entry_cell();
        let text = format!("={}{call}{}", place.before, place.after);
        let text = locale
            .localize_input(&self.in_style(&text, home))
            .into_owned();
        // The caret stays after the call, inside its parenthesis.
        let after = locale.localize(&self.in_style(&place.after, home)).len();
        if let Some(e) = &mut self.editor {
            let caret = text.len().saturating_sub(after);
            e.buffer.rewrite(text, caret);
            e.kind = EditKind::Edit;
            e.point = None;
        }
    }

    /// The call with `args`, as written before while they are the same.
    pub fn call_source(&self, place: &CallPlace, args: &[String]) -> String {
        fn given(list: &[String]) -> &[String] {
            let end = list.iter().rposition(|a| !a.trim().is_empty());
            &list[..end.map_or(0, |i| i + 1)]
        }
        match &place.original {
            Some((was, text)) if given(was) == given(args) => text.clone(),
            _ => call_text(&place.name, args),
        }
    }

    /// Why the entry was refused, taken from the grid's own line.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    /// The value beside an argument's box.
    pub fn argument_value(&self, src: &str) -> ArgumentValue {
        let (sheet, at) = self.entry_home();
        self.book.argument_value(sheet, at, src)
    }

    /// What the cell would show with the entry as it is.
    pub fn entry_result(&self) -> ArgumentValue {
        let (sheet, at) = self.entry_home();
        match self.entry_input() {
            Some(input) => {
                self.book
                    .formula_result(sheet, at, input.strip_prefix('=').unwrap_or_default())
            }
            None => ArgumentValue::Empty,
        }
    }

    /// Words typed for an argument that takes them, in quotes.
    pub fn argument_quoted(&self, src: &str) -> Option<String> {
        self.book.argument_quoted(self.entry_home().0, src)
    }

    /// The cells from `anchor` to `extent` of the sheet shown, as a
    /// reference in the entry.
    pub fn entry_reference(&self, anchor: CellRef, extent: CellRef) -> String {
        let cells = CellRange::new(anchor, extent);
        if self.entry_home().0 == self.sheet {
            return cells.to_string();
        }
        let sheet = zcel_core::formula::quote_sheet_name(self.book.sheet_name(self.sheet));
        format!("{sheet}!{cells}")
    }

    fn entry_home(&self) -> (zcel_core::SheetId, CellRef) {
        self.editor
            .as_ref()
            .map_or((self.sheet, self.active), |e| e.home)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;
    use zcel_core::formula::FormulaLocale;

    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn entry(s: &GridState) -> &str {
        s.editor().unwrap().buffer.text()
    }

    #[test]
    fn a_function_goes_to_the_caret_and_its_arguments_into_the_entry() {
        let mut s = GridState::new(Book::new());
        s.set_cell("A1".parse().unwrap(), "4").unwrap();
        s.select("B1".parse().unwrap(), false);
        assert!(s.begin_function_entry());
        let place = s.insert_call("PMT").unwrap();
        assert_eq!(entry(&s), "=PMT()");
        s.write_call(&place, &args(&["1", "A1", "", ""]));
        assert_eq!(entry(&s), "=PMT(1,A1)");
        assert_eq!(s.argument_value("A1"), ArgumentValue::Value("4".into()));
        s.cancel();
        assert_eq!(s.input("B1".parse().unwrap()), None);
    }

    #[test]
    fn a_function_is_added_to_the_value_before_it() {
        let mut s = GridState::new(Book::new());
        for (input, want) in [("=1+2", "=1+2+PI()"), ("5", "=PI()"), ("", "=PI()")] {
            s.set_cell("A1".parse().unwrap(), input).unwrap();
            assert!(s.begin_function_entry());
            s.insert_call("PI").unwrap();
            assert_eq!(entry(&s), want);
            s.cancel();
        }
    }

    #[test]
    fn a_call_not_changed_stays_as_it_was_written() {
        let mut s = GridState::new(Book::new());
        s.set_cell("A1".parse().unwrap(), "=1+IF(B1, 2,)*3")
            .unwrap();
        assert!(s.begin_function_entry());
        let was = entry(&s).to_owned();
        let (place, mut list) = s.call_in_entry(false).unwrap();
        assert_eq!(list, ["B1", "2", ""]);
        s.write_call(&place, &list);
        assert_eq!(entry(&s), was);
        list[2] = "5".into();
        s.write_call(&place, &list);
        assert_eq!(entry(&s), "=1+IF(B1,2,5)*3");
        list[2].clear();
        list[1] = "7".into();
        s.write_call(&place, &list);
        assert_eq!(entry(&s), "=1+IF(B1,7)*3");
    }

    #[test]
    fn the_entry_is_written_in_the_formula_language() {
        let mut s = GridState::new(Book::new());
        s.set_formula_locale(FormulaLocale::DeDe);
        assert!(s.begin_function_entry());
        let place = s.insert_call("SUM").unwrap();
        s.write_call(&place, &args(&["1.5", "2"]));
        assert_eq!(entry(&s), "=SUMME(1,5;2)");
        let (_, list) = s.call_in_entry(true).unwrap();
        assert_eq!(list, ["1.5", "2"]);
    }
}
