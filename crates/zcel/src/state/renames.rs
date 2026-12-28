//! Renaming names and tables, with everything that uses them, and what
//! the other workbooks open have to be told of it.

use zcel_core::{NameError, Rewritten, SheetId};

use super::names::NameStep;
use super::{Change, GridState};

/// A name or a table that is called something else now, for the workbooks
/// whose formulas read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    /// The sheet a name belongs to, by its name.
    pub sheet: Option<String>,
    pub old: String,
    pub new: String,
}

/// A renaming to take back.
#[derive(Debug, Clone)]
pub(super) struct RenameStep {
    was: Rewritten,
    scope: Option<SheetId>,
    /// What it is called, and what it is called once taken back.
    now: String,
    before: String,
}

impl GridState {
    /// Renames the name `old` of `scope`, with everything that uses it,
    /// and has it stand for `formula`. The new name is one that can be
    /// given.
    pub(super) fn rename_name(
        &mut self,
        old: &str,
        scope: Option<SheetId>,
        new: &str,
        formula: &str,
    ) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let refused = |e: NameError| e.to_string();
        self.book
            .check_name_change(old, scope, new)
            .map_err(refused)?;
        if scope.is_none()
            && let Some(table) = self.book.table_named(new)
        {
            return Err(format!("\"{}\" is already the name of a table", table.name));
        }
        let undo_len = self.undo.len();
        // The definition first: what it says by the old name follows too.
        if self.book.name_formula(old, scope) != Some(formula) {
            self.define_name(old, scope, formula)?;
            if self.undo.len() == undo_len {
                // It was refused, and said.
                return Ok(());
            }
        }
        let file = self.own_file().map(str::to_owned);
        let was = match self.book.rename_name(old, scope, new, file.as_deref()) {
            Ok(was) => was,
            Err(e) => {
                // The definition is as it was too.
                for step in self.undo.split_off(undo_len).into_iter().rev() {
                    let _ = self.revert(step);
                }
                return Err(refused(e));
            }
        };
        self.record_rename(RenameStep {
            was,
            scope,
            now: new.to_owned(),
            before: old.to_owned(),
        });
        self.merge_changes_since(undo_len);
        Ok(())
    }

    /// After a table was renamed: what its step does not hold follows, as a
    /// step of its own to be made one with it.
    pub(super) fn rename_table_elsewhere(&mut self, old: &str, new: &str) {
        let was = self.book.rename_table_elsewhere(old, new);
        self.record_rename(RenameStep {
            was: was.unwrap_or_default(),
            scope: None,
            now: new.to_owned(),
            before: old.to_owned(),
        });
    }

    fn record_rename(&mut self, step: RenameStep) {
        self.tell_renamed(&step);
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            renamed: Some(Box::new(step)),
            ..Change::at(self.view())
        });
    }

    /// Takes a renaming back, returning the step that does it again.
    pub(super) fn revert_rename(&mut self, step: RenameStep) -> RenameStep {
        let step = RenameStep {
            was: self.book.swap_rewritten(step.was),
            scope: step.scope,
            now: step.before,
            before: step.now,
        };
        self.tell_renamed(&step);
        step
    }

    fn tell_renamed(&mut self, step: &RenameStep) {
        let sheet = step.scope.map(|s| self.book.sheet_name(s).to_owned());
        self.renamed.push(Renamed {
            sheet,
            old: step.before.clone(),
            new: step.now.clone(),
        });
    }

    /// What was renamed since this was last asked, in order.
    pub fn take_renamed(&mut self) -> Vec<Renamed> {
        std::mem::take(&mut self.renamed)
    }

    /// Has the formulas that read the open workbook at `path` follow what
    /// was renamed in it. No step to undo here: taking the renaming back
    /// there takes this back. Returns whether anything changed.
    pub fn follow_renamed(&mut self, path: &str, renamed: &[Renamed]) -> bool {
        let mut any = false;
        for r in renamed {
            let sheet = r.sheet.as_deref();
            any |= self.book.follow_name_of(path, sheet, &r.old, &r.new);
        }
        if any {
            self.revision += 1;
            self.clip = None;
        }
        any
    }

    /// What New Name and Edit Name save, as one undoable step: `old` is
    /// the name being edited.
    pub fn save_name(
        &mut self,
        old: Option<(&str, Option<SheetId>)>,
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
        comment: &str,
    ) -> Result<(), String> {
        let undo_len = self.undo.len();
        let refused = self.refusals;
        match old {
            Some(old) => self.edit_name(old, name, scope, formula)?,
            None => self.define_name(name, scope, formula)?,
        }
        if self.refusals == refused {
            self.set_name_comment(name, self.scope_given(name, scope), comment);
            self.merge_changes_since(undo_len);
        }
        Ok(())
    }

    /// Gives a name its comment, as one undoable step; an empty one takes
    /// it away. Nothing happens when it has that comment.
    pub fn set_name_comment(&mut self, name: &str, scope: Option<SheetId>, comment: &str) {
        // A print area that is plain ranges becomes a name to have one.
        let plain = match self.name_details(name, scope) {
            Some(_) => None,
            None => match self.book.definition(name, scope) {
                Some(formula) => Some(formula.into_owned()),
                None => return,
            },
        };
        let (hidden, was) = self.name_details(name, scope).unwrap_or_default();
        if was.as_deref().unwrap_or_default() == comment {
            return;
        }
        let given = (!comment.is_empty()).then_some(comment);
        if let Some(plain) = &plain
            && self.book.define_name(name, scope, plain).is_err()
        {
            return;
        }
        self.book.set_name_details(name, scope, hidden, given);
        if let Some(plain) = &plain {
            let _ = self.book.redefine(name, scope, plain);
        }
        let formula = self.book.name_formula(name, scope).map(str::to_owned);
        let step = NameStep::new(name.to_owned(), scope, formula);
        self.record_name(step.with(Some((hidden, was))));
    }
}
