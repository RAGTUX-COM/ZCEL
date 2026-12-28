//! Formulas > Define Name > Apply Names: what the formulas of a sheet
//! become when names take the place of the references they stand for.
//! The rewriting itself is `formula/apply_names.rs`; its cases against
//! Excel are `tests/apply_names_oracle.rs`.

use std::collections::HashSet;

use super::{Book, CellInput};
use crate::formula::{self, NameChoices, NamedReference};
use crate::{CellRange, CellRef, SheetId};

impl Book {
    /// The formulas in `areas` of `sheet` that change when `names` are
    /// put in for the references they stand for, with what they become.
    /// Of two names for the same cells the later one given is used. A name
    /// the sheet and the workbook both have is the sheet's, as formulas
    /// read it.
    pub fn apply_names(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        names: &[String],
        choices: NameChoices,
    ) -> Vec<(CellRef, CellInput)> {
        let here = self.sheet_name(sheet).to_lowercase();
        let names: Vec<NamedReference> = names
            .iter()
            .filter_map(|name| {
                let definition = self
                    .name_formula(name, Some(sheet))
                    .or_else(|| self.name_formula(name, None))?;
                NamedReference::new(name, definition, |on| {
                    on.is_none_or(|on| on.to_lowercase() == here)
                })
            })
            .collect();
        let mut out: Vec<(CellRef, CellInput)> = Vec::new();
        let mut done = HashSet::new();
        for (at, input) in areas.iter().flat_map(|area| self.inputs_in(sheet, *area)) {
            // Text that starts with `=` is no formula, and a cell two
            // areas share is rewritten once.
            if !self.is_formula(sheet, at) || areas.len() > 1 && !done.insert(at) {
                continue;
            }
            let Some(changed) = input
                .strip_prefix('=')
                .and_then(|src| formula::with_names(src, at, &names, choices))
            else {
                continue;
            };
            let formula = format!("={changed}");
            let input = match self.fixed_array(sheet, at) {
                Some(block) => CellInput::Array {
                    formula,
                    rows: block.rows(),
                    cols: block.cols(),
                },
                None => CellInput::Typed(formula),
            };
            // It computes what it did, and keeps the format it gave.
            let format = self.implied_format(sheet, at).cloned();
            out.push((at, input.formatted(format)));
        }
        out
    }
}
