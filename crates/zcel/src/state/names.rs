//! The name box: showing where the selection is, going to a reference or
//! a name typed there, and defining a name for the selection.

use zcel_core::formula::{self, Expr};
use zcel_core::{CellRange, CellRef, SheetId, column_name};

use super::{Change, GridState};

/// Reversing a name being defined or removed.
#[derive(Debug, Clone)]
pub(super) struct NameStep {
    name: String,
    scope: Option<SheetId>,
    /// The definition to put back; `None` removes the name.
    formula: Option<String>,
}

/// A range with `$` on every part, as definitions are written.
fn absolute(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    if range.is_single() {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    }
}

impl GridState {
    /// What the name box shows: a name standing for exactly the selection,
    /// else the selection itself (`B2`, `A1:C3`, `B:D`, `2:5` or `All`).
    pub fn name_box_text(&self) -> String {
        let selection = self.selection();
        if let Some(name) = self.book.name_for_range(self.sheet, selection) {
            return name.to_owned();
        }
        // A merged cell is named by its anchor.
        if self.selection_is_cell() {
            return self.active.to_string();
        }
        match self.whole_lines() {
            (true, true) => "All".to_owned(),
            (true, false) => format!(
                "{}:{}",
                column_name(selection.start.col),
                column_name(selection.end.col)
            ),
            (false, true) => format!("{}:{}", selection.start.row + 1, selection.end.row + 1),
            (false, false) => selection.to_string(),
        }
    }

    /// Acts on text typed in the name box: a reference (`C7`, `B2:D9`,
    /// `Sheet2!A1`) or a name standing for cells selects them, on their
    /// sheet; a name not yet defined is defined, for the whole book, as the
    /// selection. Returns why nothing happened otherwise.
    pub fn name_box_enter(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || !self.commit() {
            return Ok(());
        }
        let parsed = formula::parse_with(text, &|name| self.book.sheet_by_name(name));
        let target = match &parsed {
            Ok(Expr::Ref(at)) => Some((self.sheet, CellRange::single(*at))),
            Ok(Expr::Range(r)) => Some((self.sheet, *r)),
            Ok(Expr::SheetRef(sheet, r)) => Some((*sheet, *r)),
            Ok(Expr::Name(name)) => self.book.name_target(self.sheet, name),
            _ => None,
        };
        if let Some((sheet, range)) = target {
            self.switch_sheet(sheet);
            self.select_range(range);
            return Ok(());
        }
        let exists = [Some(self.sheet), None]
            .into_iter()
            .any(|scope| self.book.name_formula(text, scope).is_some());
        if exists {
            return Err(format!("\"{text}\" does not stand for cells"));
        }
        // A sheet-qualified reference that does not parse is not a name.
        if let Err(e) = &parsed
            && text.contains('!')
        {
            return Err(e.to_string());
        }
        self.define_name_for_selection(text)
    }

    /// Defines `name` for the whole book as the selection, as one undoable
    /// step.
    fn define_name_for_selection(&mut self, name: &str) -> Result<(), String> {
        let definition = format!(
            "{}!{}",
            formula::quote_sheet_name(self.book.sheet_name(self.sheet)),
            absolute(self.selection())
        );
        let previous = self
            .book
            .define_name(name, None, &definition)
            .map_err(|e| e.to_string())?;
        self.push_change(Change {
            edits: Vec::new(),
            formats: None,
            lines: None,
            data: None,
            names: Some(NameStep {
                name: name.to_owned(),
                scope: None,
                formula: previous,
            }),
            validation: None,
            links: None,
            notes: None,
            size: None,
            sheet: None,
            view: self.view(),
        });
        self.revision += 1;
        Ok(())
    }

    /// Selects `range` on the current sheet, with the active cell at its
    /// top-left, and scrolls to it.
    pub(super) fn select_range(&mut self, range: CellRange) {
        self.active = self.merge_anchor(range.start);
        self.anchor = range.start;
        self.extent = range.end;
        self.tab_origin = None;
        self.scroll_into_view(range.start);
    }

    /// Puts a name back as `step` had it, returning the step that redoes
    /// what this undid.
    pub(super) fn revert_name(&mut self, step: NameStep) -> NameStep {
        let NameStep {
            name,
            scope,
            formula,
        } = step;
        let current = self.book.name_formula(&name, scope).map(str::to_owned);
        match &formula {
            Some(f) => {
                let _ = self.book.define_name(&name, scope, f);
            }
            None => {
                self.book.remove_name(&name, scope);
            }
        }
        NameStep {
            name,
            scope,
            formula: current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    #[test]
    fn going_to_references() {
        let mut s = state();
        let other = s.book.add_sheet(Some("My Data"), None).unwrap();
        s.name_box_enter("c7").unwrap();
        assert_eq!((s.active(), s.selection()), (at("C7"), range("C7", "C7")));
        s.name_box_enter(" B2:D9 ").unwrap();
        assert_eq!((s.active(), s.selection()), (at("B2"), range("B2", "D9")));
        assert_eq!(s.name_box_text(), "B2:D9");
        s.name_box_enter("'My Data'!E5").unwrap();
        assert_eq!(s.sheet(), other);
        assert_eq!(s.selection(), range("E5", "E5"));
        assert_eq!(
            s.name_box_enter("Nope!A1").unwrap_err(),
            "There is no sheet named \"Nope\""
        );
        assert!(!s.can_undo(), "going somewhere is not an edit");
    }

    #[test]
    fn typing_a_new_name_defines_it_for_the_selection() {
        let mut s = state();
        s.set_cell(at("A1"), "3").unwrap();
        s.set_cell(at("A2"), "4").unwrap();
        s.set_cell(at("C1"), "=SUM(Pair)").unwrap();
        s.name_box_enter("A1:A2").unwrap();
        let revision = s.revision();
        s.name_box_enter("Pair").unwrap();
        assert_eq!(s.book.name_formula("Pair", None), Some("Sheet1!$A$1:$A$2"));
        assert_eq!(s.display(at("C1")).as_deref(), Some("7"));
        assert_eq!(s.name_box_text(), "Pair", "the selection shows its name");
        assert!(s.revision() > revision, "defining a name is an edit");

        // Going to the name selects its cells.
        s.name_box_enter("E5").unwrap();
        assert_eq!(s.name_box_text(), "E5");
        s.name_box_enter("pair").unwrap();
        assert_eq!(s.selection(), range("A1", "A2"));

        s.undo();
        assert_eq!(s.book.name_formula("Pair", None), None);
        assert_eq!(s.display(at("C1")).as_deref(), Some("#NAME?"));
        s.redo();
        assert_eq!(s.display(at("C1")).as_deref(), Some("7"));
    }

    #[test]
    fn names_that_cannot_be_gone_to_or_defined() {
        let mut s = state();
        s.book.define_name("Rate", None, "0.2").unwrap();
        assert_eq!(
            s.name_box_enter("Rate").unwrap_err(),
            "\"Rate\" does not stand for cells"
        );
        assert_eq!(
            s.book.name_formula("Rate", None),
            Some("0.2"),
            "not replaced"
        );
        assert_eq!(
            s.name_box_enter("my name").unwrap_err(),
            "A name cannot contain \" \""
        );
        assert_eq!(
            s.name_box_enter("TRUE").unwrap_err(),
            "\"TRUE\" cannot be a name"
        );
        assert!(!s.can_undo());
    }

    #[test]
    fn whole_lines_show_as_lines() {
        let mut s = state();
        s.select_columns(1, false);
        s.select_columns(3, true);
        assert_eq!(s.name_box_text(), "B:D");
        s.select_rows(1, false);
        assert_eq!(s.name_box_text(), "2:2");
        s.select_all();
        assert_eq!(s.name_box_text(), "All");
    }
}
