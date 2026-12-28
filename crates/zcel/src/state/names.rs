//! The name box: showing where the selection is, going to a reference or
//! a name typed there, and defining a name for the selection.

use zcel_core::formula::{self, Expr};
use zcel_core::{CellRange, CellRef, SheetId, column_name};

use super::{Change, GridState};

/// A defined name as the Name Manager lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameInfo {
    pub name: String,
    pub scope: Option<SheetId>,
    /// `Workbook`, or the sheet's name.
    pub scope_label: String,
    /// The definition without its `=`.
    pub formula: String,
    pub comment: Option<String>,
}

/// Reversing a name being defined or removed.
#[derive(Debug, Clone)]
pub(super) struct NameStep {
    name: String,
    scope: Option<SheetId>,
    /// The definition to put back; `None` removes the name.
    formula: Option<String>,
    /// Whether it was hidden, and its comment, of a name that was there.
    details: Option<(bool, Option<String>)>,
}

impl NameStep {
    /// The step that puts back `formula` as what `name` stands for, or
    /// removes it.
    pub(super) fn new(name: String, scope: Option<SheetId>, formula: Option<String>) -> Self {
        Self {
            name,
            scope,
            formula,
            details: None,
        }
    }

    /// The same for a name with these details ([`GridState::name_details`]).
    pub(super) fn with(self, details: Option<(bool, Option<String>)>) -> Self {
        Self { details, ..self }
    }

    /// What the step's name stands for now.
    pub(super) fn definition_in<'a>(&self, book: &'a zcel_core::Book) -> Option<&'a str> {
        book.name_formula(&self.name, self.scope)
    }
}

/// A range with `$` on every part, as definitions are written.
pub(super) fn absolute(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    if range.is_single() {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    }
}

/// Whether `name` is what a sheet's print area or titles are called.
fn is_print(name: &str) -> bool {
    let print = [zcel_core::PRINT_AREA_NAME, zcel_core::PRINT_TITLES_NAME];
    print.iter().any(|p| p.eq_ignore_ascii_case(name))
}

/// What Excel says of a reference that is none.
const INVALID: &str = "Reference isn't valid.";

impl GridState {
    /// What the name box shows: a name standing for exactly the selection,
    /// else the selection itself (`B2`, `A1:C3`, `B:D`, `2:5` or `All`).
    /// Nothing on a chart sheet, which has no cells.
    pub fn name_box_text(&self) -> String {
        if self.on_chart_sheet() {
            return String::new();
        }
        // Of several areas Excel shows the active cell.
        if self.several_areas() {
            return self.cell_name(self.active);
        }
        let selection = self.selection();
        if let Some(name) = self.book.name_for_range(self.sheet, selection) {
            return name.to_owned();
        }
        // A merged cell is named by its anchor.
        if self.selection_is_cell() {
            return self.cell_name(self.active);
        }
        match self.whole_lines() {
            (true, true) => "All".to_owned(),
            // Excel writes `C2:C4`, `R2:R5` and `R1C1:R3C3` in R1C1.
            (columns, rows) if self.is_r1c1() => {
                let r = selection;
                let ends = match (columns, rows) {
                    (true, _) => [r.start.col, r.end.col].map(|c| format!("C{}", c + 1)),
                    (_, true) => [r.start.row, r.end.row].map(|r| format!("R{}", r + 1)),
                    _ => [r.start, r.end].map(|at| self.cell_name(at)),
                };
                let [first, last] = ends;
                if first == last {
                    first
                } else {
                    format!("{first}:{last}")
                }
            }
            (true, false) => format!(
                "{}:{}",
                column_name(selection.start.col),
                column_name(selection.end.col)
            ),
            (false, true) => format!("{}:{}", selection.start.row + 1, selection.end.row + 1),
            (false, false) => selection.to_string(),
        }
    }

    /// What `text` parses to, and the cells it stands for when it is a
    /// reference or a name of cells.
    pub(super) fn reference_target(
        &self,
        text: &str,
    ) -> (
        Result<Expr, zcel_core::FormulaError>,
        Option<(SheetId, CellRange)>,
    ) {
        let parsed = self.parse_typed(text);
        let target = match &parsed {
            Ok(Expr::Ref(at)) => Some((self.sheet, CellRange::single(*at))),
            Ok(Expr::Range(r)) => Some((self.sheet, *r)),
            Ok(Expr::SheetRef(sheet, r)) => Some((*sheet, *r)),
            Ok(Expr::Name(name)) => self.book.name_target(self.sheet, name),
            _ => None,
        };
        (parsed, target)
    }

    /// Reads a reference or a name typed where one is asked for.
    fn parse_typed(&self, text: &str) -> Result<Expr, zcel_core::FormulaError> {
        formula::parse_with(&self.typed_in_a1(text), &|name| {
            self.book.worksheet_by_name(name)
        })
    }

    /// The cells `text` stands for when it is references or names of
    /// cells, several joined as a formula joins its arguments
    /// (`A1,C3:D4,Totals`).
    fn typed_areas(&self, text: &str) -> Option<(SheetId, Vec<CellRange>)> {
        // Only in parentheses is a list of references one expression.
        let list = self.formula_locale.delocalize_list(text);
        let expr = self
            .parse_typed(text)
            .or_else(|_| self.parse_typed(&format!("({list})")))
            .ok()?;
        self.book.areas_meant_by(self.sheet, &expr)
    }

    /// Goes to `areas` of `sheet`, the first cell of the first the active
    /// one.
    fn go_to_typed(&mut self, (sheet, areas): (SheetId, Vec<CellRange>)) -> Result<(), String> {
        match areas[..] {
            [] => Err(INVALID.to_owned()),
            [_] if self.book.sheet_visibility(sheet) != zcel_core::SheetVisibility::Visible => {
                Err(INVALID.to_owned())
            }
            [range] => {
                self.switch_sheet(sheet);
                self.select_range(range);
                Ok(())
            }
            [first, ..] => Ok(self.go_to_areas(sheet, areas, first.start)?),
        }
    }

    /// Go To: selects the cells `text` stands for, references or names, on
    /// their sheet. Anything else is refused in Excel's words.
    pub fn go_to_reference(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if !self.commit() {
            return Ok(());
        }
        match self.typed_areas(text) {
            Some(target) => self.go_to_typed(target),
            None => Err(INVALID.to_owned()),
        }
    }

    /// Go To Special: selects the cells of the kind `what` among those
    /// selected (among every area, when several are), each run of them an
    /// area. The active cell stays if it is one of them, and is else the
    /// first found.
    pub fn select_special(
        &mut self,
        what: zcel_core::SpecialCells,
    ) -> Result<Option<String>, &'static str> {
        if !self.commit() {
            return Ok(None);
        }
        let (sheet, active) = (self.sheet, self.active);
        let areas = self
            .book
            .special_cells_among(sheet, &self.areas(), active, what);
        let Some(first) = areas.first().copied() else {
            return Err("No cells were found.");
        };
        let active = if areas.iter().any(|a| a.contains(active)) {
            active
        } else {
            first.start
        };
        self.drop_areas();
        self.select_areas(areas, active);
        self.scroll_into_view(self.active);
        Ok(None)
    }

    /// The names Go To lists: those that stand for cells, by name.
    pub fn go_to_names(&self) -> Vec<String> {
        let sheet = self.sheet;
        self.name_list()
            .into_iter()
            .filter(|n| n.scope.is_none_or(|s| s == sheet))
            .filter(|n| {
                let name = Expr::Name(n.name.as_str().into());
                self.book.areas_meant_by(self.sheet, &name).is_some()
            })
            .map(|n| n.name)
            .collect()
    }

    /// Acts on text typed in the name box: a reference (`C7`, `B2:D9`,
    /// `Sheet2!A1`), a name standing for cells, or several of them with
    /// commas (`A1,C3`) selects them, on their sheet; a name not yet
    /// defined is defined, for the whole book, as the selection. Returns
    /// why nothing happened otherwise.
    pub fn name_box_enter(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || !self.commit() {
            return Ok(());
        }
        if let Some(target) = self.typed_areas(text) {
            return self.go_to_typed(target);
        }
        let (parsed, _) = self.reference_target(text);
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
        let definition = self.selection_definition();
        self.define_name(name, None, &definition)
    }

    /// The selection as a definition: `Sheet1!$A$1:$B$2`.
    pub fn selection_definition(&self) -> String {
        // Several areas are a union, each naming its sheet, as Excel
        // writes them: `Sheet1!$A$1:$A$2,Sheet1!$C$1`.
        let sheet = formula::quote_sheet_name(self.book.sheet_name(self.sheet));
        let areas: Vec<String> = self
            .areas()
            .into_iter()
            .map(|area| format!("{sheet}!{}", absolute(area)))
            .collect();
        areas.join(",")
    }

    /// The names the Name Manager shows: every visible name, by name, with
    /// every print area and titles, as Excel lists them.
    pub fn name_list(&self) -> Vec<NameInfo> {
        let label = |scope: Option<SheetId>| {
            scope.map_or_else(
                || "Workbook".to_owned(),
                |s| self.book.sheet_name(s).to_owned(),
            )
        };
        let print = self.book.plain_print_names().into_iter();
        let print = print.map(|(name, sheet, formula)| NameInfo {
            name: name.to_owned(),
            scope: Some(sheet),
            scope_label: label(Some(sheet)),
            formula,
            comment: None,
        });
        let mut names: Vec<NameInfo> = self
            .book
            .names()
            .iter()
            .filter(|n| !n.hidden())
            .map(|n| NameInfo {
                name: n.name().to_owned(),
                scope: n.scope(),
                scope_label: label(n.scope()),
                formula: n.formula().to_owned(),
                comment: n.comment().map(str::to_owned),
            })
            .chain(print)
            .collect();
        names.sort_by_key(|n| n.name.to_lowercase());
        names
    }

    /// Defines (or redefines) `name` in `scope` as `formula`, as one
    /// undoable step.
    pub fn define_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
    ) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        if scope.is_none()
            && self.book.name_formula(name, None).is_none()
            && let Some(table) = self.book.table_named(name)
        {
            // A file with both is one Excel says is damaged.
            return Err(format!("\"{}\" is already the name of a table", table.name));
        }
        let formula = &formula::from_either_style(formula, CellRef::new(0, 0));
        self.type_links(&format!("={formula}"))?;
        // Excel makes one for the whole workbook the sheet's.
        let scope = self.scope_given(name, scope);
        let previous = self
            .book
            .redefine(name, scope, formula)
            .map_err(|e| e.to_string())?;
        self.record_name(NameStep::new(name.to_owned(), scope, previous));
        Ok(())
    }

    /// The sheet `name` belongs to when it is defined for `scope`: a print
    /// area or titles are always of one.
    pub(super) fn scope_given(&self, name: &str, scope: Option<SheetId>) -> Option<SheetId> {
        match is_print(name) {
            true => scope.or(Some(self.sheet)),
            false => scope,
        }
    }

    /// Removes `name` from `scope`, as one undoable step. Says whether
    /// there was such a name.
    pub fn delete_name(&mut self, name: &str, scope: Option<SheetId>) -> bool {
        if !self.commit() {
            return false;
        }
        let details = self.name_details(name, scope);
        let Some(formula) = self.book.undefine(name, scope) else {
            return false;
        };
        self.record_name(NameStep::new(name.to_owned(), scope, Some(formula)).with(details));
        true
    }

    /// Changes a name's name, scope or definition, as one undoable step.
    /// What uses a renamed name follows it.
    pub fn edit_name(
        &mut self,
        old: (&str, Option<SheetId>),
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
    ) -> Result<(), String> {
        // A print area that is plain ranges is no name of the book's, and
        // one that comes to be a print area, or was one, is made anew.
        let had = self.book.name_formula(old.0, old.1);
        if old.1 == scope && had.is_some() && !is_print(old.0) && !is_print(name) {
            if old.0 != name {
                return self.rename_name(old.0, scope, name, formula);
            }
            if had == Some(formula) {
                return Ok(());
            }
        }
        let same_slot = old.0.eq_ignore_ascii_case(name) && old.1 == scope;
        if same_slot {
            return self.define_name(name, scope, formula);
        }
        let undo_len = self.undo.len();
        let kept = self.book.definition(old.0, old.1).is_some();
        let details = self.name_details(old.0, old.1);
        self.define_name(name, scope, formula)?;
        if let Some((hidden, comment)) = details {
            self.book
                .set_name_details(name, scope, hidden, comment.as_deref());
        }
        if kept {
            self.delete_name(old.0, old.1);
        }
        self.merge_changes_since(undo_len);
        Ok(())
    }

    /// What there is of a name besides its definition: whether lists leave
    /// it out, and its comment.
    pub(super) fn name_details(
        &self,
        name: &str,
        scope: Option<SheetId>,
    ) -> Option<(bool, Option<String>)> {
        let mut names = self.book.names().iter();
        let found = names.find(|n| n.scope() == scope && n.name().eq_ignore_ascii_case(name))?;
        Some((found.hidden(), found.comment().map(str::to_owned)))
    }

    pub(super) fn record_name(&mut self, step: NameStep) {
        self.push_change(Change {
            names: vec![step],
            ..Change::at(self.view())
        });
        self.revision += 1;
    }

    /// Selects `range` on the current sheet, with the active cell at its
    /// top-left, and scrolls to it.
    pub(super) fn select_range(&mut self, range: CellRange) {
        self.drop_areas();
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
            details,
        } = step;
        let had = self.name_details(&name, scope);
        let current = self
            .book
            .definition(&name, scope)
            .map(std::borrow::Cow::into_owned);
        match &formula {
            Some(f) => {
                // Of a comment alone, nothing is worked out again.
                if current.as_ref() != Some(f) {
                    let _ = self.book.redefine(&name, scope, f);
                }
                if let Some((hidden, comment)) = details {
                    self.book
                        .set_name_details(&name, scope, hidden, comment.as_deref());
                }
            }
            None => {
                self.book.undefine(&name, scope);
            }
        }
        NameStep::new(name, scope, current).with(had)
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

    fn typed(s: &GridState, cell: &str) -> String {
        let input = s.book.input(s.sheet(), at(cell));
        input.unwrap_or_default().into_owned()
    }

    /// As in Excel 16: one step takes back the name, its definition and
    /// everything that used it.
    #[test]
    fn renaming_a_name_takes_what_uses_it_along() {
        let mut s = state();
        s.define_name("Rate", None, "2").unwrap();
        s.define_name("Twice", None, "Rate*2").unwrap();
        s.set_cell(at("C1"), "=Rate+1").unwrap();
        s.set_cell(at("C2"), "=Twice").unwrap();
        let steps = s.undo.len();
        s.edit_name(("Rate", None), "Tax", None, "2").unwrap();
        assert_eq!(s.undo.len(), steps + 1);
        assert_eq!(typed(&s, "C1"), "=Tax+1");
        assert_eq!(s.book.name_formula("Twice", None), Some("Tax*2"));
        assert_eq!(s.book.display(s.sheet(), at("C1")).unwrap(), "3");
        s.undo();
        assert_eq!(typed(&s, "C1"), "=Rate+1");
        assert_eq!(s.book.name_formula("Tax", None), None);
        assert_eq!(s.book.name_formula("Twice", None), Some("Rate*2"));
        s.redo();
        assert_eq!(typed(&s, "C1"), "=Tax+1");
        assert_eq!(s.book.display(s.sheet(), at("C2")).unwrap(), "4");

        // With another definition, still one step.
        s.edit_name(("Tax", None), "Levy", None, "5").unwrap();
        assert_eq!(s.undo.len(), steps + 2);
        assert_eq!(s.book.display(s.sheet(), at("C1")).unwrap(), "6");
        assert_eq!(s.book.display(s.sheet(), at("C2")).unwrap(), "10");
        s.undo();
        assert_eq!(typed(&s, "C1"), "=Tax+1");
        assert_eq!(s.book.display(s.sheet(), at("C1")).unwrap(), "3");
        s.redo();
        assert_eq!(typed(&s, "C1"), "=Levy+1");
        assert_eq!(s.book.name_formula("Levy", None), Some("5"));
        assert_eq!(s.book.name_formula("Tax", None), None);
        assert_eq!(s.book.display(s.sheet(), at("C1")).unwrap(), "6");

        // The case alone, and nothing at all.
        s.edit_name(("Levy", None), "LEVY", None, "5").unwrap();
        assert_eq!(typed(&s, "C1"), "=LEVY+1");
        let steps = s.undo.len();
        s.edit_name(("LEVY", None), "LEVY", None, "5").unwrap();
        assert_eq!(s.undo.len(), steps);
    }

    #[test]
    fn a_renaming_that_is_refused_changes_nothing() {
        let mut s = state();
        s.define_name("Rate", None, "2").unwrap();
        s.define_name("Other", None, "3").unwrap();
        s.set_cell(at("C1"), "=Rate").unwrap();
        let steps = s.undo.len();
        for name in ["other", "A1", "a b", ""] {
            assert!(s.edit_name(("Rate", None), name, None, "9").is_err());
        }
        assert!(s.edit_name(("Rate", None), "Tax", None, "1+").is_err());
        assert_eq!(s.undo.len(), steps);
        assert_eq!(typed(&s, "C1"), "=Rate");
        assert_eq!(s.book.name_formula("Rate", None), Some("2"));
        // Nor is the definition when a formula would grow too long.
        let long = format!("=Rate{}", "+Rate".repeat(1200));
        s.set_cell(at("C2"), &long).unwrap();
        let steps = s.undo.len();
        let e = s.edit_name(("Rate", None), "Rates_of_tax", None, "9");
        assert!(e.unwrap_err().contains("8192"));
        assert_eq!(s.undo.len(), steps);
        assert_eq!(s.book.name_formula("Rate", None), Some("2"));
        assert_eq!(typed(&s, "C1"), "=Rate");
        // Nothing of a workbook marked as final is changed.
        s.set_final(true);
        let _ = s.edit_name(("Rate", None), "Tax", None, "2");
        assert_eq!(typed(&s, "C1"), "=Rate");
        assert_eq!(s.book.name_formula("Rate", None), Some("2"));
    }

    #[test]
    fn a_names_comment_is_changed_in_one_step() {
        let mut s = state();
        s.define_name("Rate", None, "2").unwrap();
        s.set_name_comment("Rate", None, "of tax");
        let comment = |s: &GridState| s.name_list()[0].comment.clone();
        assert_eq!(comment(&s).as_deref(), Some("of tax"));
        let steps = s.undo.len();
        s.set_name_comment("rate", None, "of tax");
        assert_eq!(s.undo.len(), steps);
        s.undo();
        assert_eq!(comment(&s), None);
        s.redo();
        assert_eq!(comment(&s).as_deref(), Some("of tax"));
        assert_eq!(s.book.name_formula("Rate", None), Some("2"));
        s.set_name_comment("Rate", None, "");
        assert_eq!(comment(&s), None);
        s.edit_name(("Rate", None), "Tax", None, "2").unwrap();
        s.undo();
        s.undo();
        assert_eq!(comment(&s).as_deref(), Some("of tax"));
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
    fn several_areas_are_gone_to_with_names_among_them() {
        let mut s = state();
        let other = s.book.add_sheet(Some("Data"), None).unwrap();
        s.define_name("Totals", None, "Sheet1!$F$2:$F$9").unwrap();
        s.define_name("Apart", None, "Sheet1!$H$1,Sheet1!$J$1:$J$3")
            .unwrap();
        s.define_name("There", None, "Data!$B$2,Data!$D$2").unwrap();
        s.go_to_reference("A1,C3:D4").unwrap();
        let areas = [range("A1", "A1"), range("C3", "D4")];
        assert_eq!(s.areas(), areas);
        assert_eq!(s.active(), at("A1"));
        s.name_box_enter("c5, totals,Apart").unwrap();
        assert_eq!(
            s.areas(),
            [
                range("C5", "C5"),
                range("F2", "F9"),
                range("H1", "H1"),
                range("J1", "J3")
            ]
        );
        assert_eq!(s.active(), at("C5"));
        assert!(s.go_to_names().contains(&"Apart".to_owned()));
        s.go_to_reference("2:2,D:D").unwrap();
        assert!(s.areas()[0].is_whole_rows() && s.areas()[1].is_whole_columns());
        // On another sheet, and never on two.
        s.go_to_reference("There").unwrap();
        assert_eq!(s.sheet(), other);
        assert_eq!(s.areas(), [range("B2", "B2"), range("D2", "D2")]);
        for wrong in ["A1,Sheet1!B2", "A1,,B2", "A1,Nowhere", "A1,5", ""] {
            assert_eq!(s.go_to_reference(wrong).unwrap_err(), INVALID, "{wrong}");
        }
        assert_eq!(s.areas(), [range("B2", "B2"), range("D2", "D2")]);
        assert!(s.name_box_enter("A1,Nowhere").is_err());
        // One area alone leaves no others behind.
        s.go_to_reference("B7").unwrap();
        assert_eq!(s.areas(), [range("B7", "B7")]);
    }

    #[test]
    fn a_table_is_gone_to_by_its_name_alone_and_in_a_list() {
        let mut s = state();
        for (cell, input) in [("F1", "Region"), ("G1", "Units"), ("F2", "North")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.insert_table(range("F1", "G3"), true).unwrap();
        let name = s.book.tables()[0].name.clone();
        let steps = s.undo_len();
        s.define_name("Data", None, &name).unwrap();
        s.select(at("A9"), false);
        s.name_box_enter(&name.to_lowercase()).unwrap();
        assert_eq!(s.areas(), [range("F2", "G3")]);
        assert_eq!(s.undo_len(), steps + 1, "no name is defined");
        s.go_to_reference(&format!("A1,{name}")).unwrap();
        assert_eq!(s.areas(), [range("A1", "A1"), range("F2", "G3")]);
        s.go_to_reference(&format!("{name}[Units]")).unwrap();
        assert_eq!(s.areas(), [range("G2", "G3")]);
        s.go_to_reference("Data").unwrap();
        assert_eq!(s.areas(), [range("F2", "G3")]);
        assert!(s.go_to_names().contains(&"Data".to_owned()));
    }

    #[test]
    fn names_that_multiply_are_given_up_on() {
        let mut s = state();
        s.define_name("N_0", None, "Sheet1!$A$1,Sheet1!$C$1")
            .unwrap();
        for i in 1..60 {
            let of = format!("N_{},N_{}", i - 1, i - 1);
            s.define_name(&format!("N_{i}"), None, &of).unwrap();
        }
        assert!(s.go_to_reference("N_59").is_err());
        s.go_to_reference("N_3").unwrap();
        assert_eq!(s.areas().len(), 16);
        assert!(!s.go_to_names().contains(&"N_59".to_owned()));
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
    fn the_name_manager_lists_defines_edits_and_deletes() {
        let mut s = state();
        s.set_cell(at("A1"), "5").unwrap();
        s.set_cell(at("B1"), "=Rate*2").unwrap();
        s.define_name("Rate", None, "0.5").unwrap();
        s.define_name("Here", Some(s.sheet()), "Sheet1!$A$1")
            .unwrap();
        let list = s.name_list();
        assert_eq!(list.len(), 2);
        assert_eq!(
            (list[0].name.as_str(), list[0].scope_label.as_str()),
            ("Here", "Sheet1")
        );
        assert_eq!(
            (list[1].name.as_str(), list[1].formula.as_str()),
            ("Rate", "0.5")
        );
        assert_eq!(s.display(at("B1")).as_deref(), Some("1"));
        // Editing renames and redefines in one step.
        s.edit_name(("Rate", None), "Factor", None, "3").unwrap();
        assert_eq!(s.book.name_formula("Rate", None), None);
        assert_eq!(s.book.name_formula("Factor", None), Some("3"));
        s.undo();
        assert_eq!(s.book.name_formula("Rate", None), Some("0.5"));
        assert_eq!(s.book.name_formula("Factor", None), None);
        s.redo();
        assert!(s.delete_name("Factor", None));
        assert!(!s.delete_name("Factor", None));
        assert_eq!(s.name_list().len(), 1);
        s.undo();
        assert_eq!(s.book.name_formula("Factor", None), Some("3"));
        assert_eq!(
            s.define_name("bad name", None, "1").unwrap_err(),
            "A name cannot contain \" \""
        );
        assert!(s.define_name("Oops", None, "=1+").is_err());
    }

    /// Read from Excel 365's `Names` and `PageSetup`.
    #[test]
    fn print_areas_and_titles_are_names_of_their_sheets() {
        let mut s = state();
        let sheet = s.sheet();
        let other = s.book.add_sheet(Some("My Data"), None).unwrap();
        let mut setup = s.book.page_setup(other).clone();
        setup.print_area = vec![range("A1", "B2"), range("D1", "E2")];
        setup.title_rows = Some((0, 1));
        setup.title_cols = Some((0, 1));
        s.book.set_page_setup(other, setup);
        let list = |s: &GridState| -> Vec<(String, String, String)> {
            let names = s.name_list().into_iter();
            names.map(|n| (n.name, n.scope_label, n.formula)).collect()
        };
        let row = |name: &str, on: &str, is: &str| (name.into(), on.into(), is.into());
        let area = "'My Data'!$A$1:$B$2,'My Data'!$D$1:$E$2";
        let titles = "'My Data'!$A:$B,'My Data'!$1:$2";
        assert_eq!(
            list(&s),
            [
                row("Print_Area", "My Data", area),
                row("Print_Titles", "My Data", titles)
            ]
        );
        let prints = |s: &GridState| {
            let setup = s.book.print_setup(other).into_owned();
            let area: Vec<String> = setup.print_area.iter().map(ToString::to_string).collect();
            (area.join(","), setup.title_rows, setup.title_cols)
        };
        let whole = Some((0, 1));
        // Editing one changes what prints, and undo puts it back.
        let slot = ("Print_Area", Some(other));
        s.edit_name(slot, "Print_Area", slot.1, "'My Data'!$B$2:$D$4")
            .unwrap();
        assert_eq!(prints(&s), ("B2:D4".into(), whole, whole));
        assert!(s.book.names().is_empty(), "plain ranges stay the setup's");
        s.undo();
        assert_eq!(prints(&s).0, "A1:B2,D1:E2");
        s.redo();
        assert_eq!(prints(&s).0, "B2:D4");
        // One that is no range of the sheet is kept, and none prints.
        for formula in ["Sheet1!$B$2:$D$4", "5"] {
            s.edit_name(slot, "Print_Area", slot.1, formula).unwrap();
            assert_eq!(prints(&s).0, "", "{formula}");
            assert_eq!(list(&s)[0], row("Print_Area", "My Data", formula));
        }
        s.edit_name(slot, "Print_Area", slot.1, "OFFSET('My Data'!$A$1,0,0,3,2)")
            .unwrap();
        assert_eq!(prints(&s).0, "A1:B3");
        // Titles of rows only, and a block, which is no titles.
        let slot = ("Print_Titles", Some(other));
        s.edit_name(slot, "Print_Titles", slot.1, "'My Data'!$3:$3")
            .unwrap();
        assert_eq!((prints(&s).1, prints(&s).2), (Some((2, 2)), None));
        s.edit_name(slot, "Print_Titles", slot.1, "'My Data'!$A$1:$B$2")
            .unwrap();
        assert_eq!((prints(&s).1, prints(&s).2), (None, None));
        s.undo();
        assert_eq!(prints(&s).1, Some((2, 2)));
        // Renamed, it is a name like any other; deleted, it is gone.
        s.edit_name(slot, "Mine", slot.1, "'My Data'!$3:$3")
            .unwrap();
        assert_eq!((prints(&s).1, list(&s).len()), (None, 2));
        assert_eq!(list(&s)[0], row("Mine", "My Data", "'My Data'!$3:$3"));
        assert!(s.delete_name("Print_Area", Some(other)));
        assert_eq!(prints(&s).0, "");
        s.undo();
        assert_eq!(prints(&s).0, "A1:B3");
        // One made for the workbook is the sheet's.
        s.define_name("print_area", None, "Sheet1!$C$3:$D$4")
            .unwrap();
        assert_eq!(s.book.page_setup(sheet).print_area, [range("C3", "D4")]);
        assert_eq!(s.go_to_names(), ["Print_Area"]);
        s.go_to_reference("Print_Area").unwrap();
        assert_eq!(s.selection(), range("C3", "D4"));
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

    #[test]
    fn a_name_keeps_its_comment_when_it_is_renamed_and_comes_back_with_it() {
        let mut s = state();
        let sheet = s.sheet();
        s.define_name("Rate", None, "Sheet1!$B$2").unwrap();
        s.book.set_name_details("Rate", None, false, Some("of tax"));
        let comment = |s: &GridState, name: &str| {
            let found = s.name_list().into_iter().find(|n| n.name == name);
            found.and_then(|n| n.comment)
        };
        s.edit_name(("Rate", None), "Tax", Some(sheet), "Sheet1!$B$3")
            .unwrap();
        assert_eq!(comment(&s, "Tax").as_deref(), Some("of tax"));
        s.undo();
        assert_eq!(comment(&s, "Rate").as_deref(), Some("of tax"));
        s.redo();
        assert_eq!(comment(&s, "Tax").as_deref(), Some("of tax"));
        assert!(s.delete_name("Tax", Some(sheet)));
        s.undo();
        assert_eq!(comment(&s, "Tax").as_deref(), Some("of tax"));
    }
}
