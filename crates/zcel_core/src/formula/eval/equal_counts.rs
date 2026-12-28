//! How many cells of a list equal each of its cells, as COUNTIF counts
//! them, which is how conditional formats find duplicate and unique
//! values.

use std::collections::HashMap;
use std::sync::Arc;

use super::criteria::{Glob, glob, glob_match_folded, text_as_number};
use crate::{CellError, CellPicture, CellValue, DateSystem};

/// The most texts compared with patterns; past it, text with wildcards
/// only equals itself.
const MAX_MATCHES: usize = 20_000_000;

/// The cells of a list, counted by value: numbers (and text that reads as
/// one) to 15 digits, text ignoring case, each kind of error, and empty
/// text along with blank cells.
#[derive(Debug, Default)]
pub(crate) struct EqualCounts {
    numbers: HashMap<u64, u32>,
    /// By lower-cased text.
    texts: HashMap<String, u32>,
    bools: [u32; 2],
    errors: HashMap<CellError, u32>,
    pictures: Vec<(Arc<CellPicture>, u32)>,
    blanks: u32,
    /// What a date in text counts from.
    dates: DateSystem,
    /// How many texts each text with wildcards in it matches.
    patterns: HashMap<String, u32>,
}

/// A number as it counts: to 15 significant digits.
fn digits(n: f64) -> u64 {
    let exact = n.fract() == 0. && n.abs() < 1e15;
    let n = if exact {
        n
    } else {
        format!("{n:.14e}").parse().unwrap_or(n)
    };
    (n + 0.).to_bits()
}

impl EqualCounts {
    pub(crate) fn of(dates: DateSystem) -> Self {
        Self {
            dates,
            ..Self::default()
        }
    }

    pub(crate) fn add(&mut self, value: &CellValue) {
        let count = match value {
            CellValue::Number(n) => self.numbers.entry(digits(*n)).or_default(),
            CellValue::Text(t) if t.is_empty() => &mut self.blanks,
            CellValue::Text(t) => {
                if let Some(n) = text_as_number(t, self.dates) {
                    *self.numbers.entry(digits(n)).or_default() += 1;
                }
                self.texts.entry(t.to_lowercase()).or_default()
            }
            CellValue::Bool(b) => &mut self.bools[usize::from(*b)],
            CellValue::Error(e) => self.errors.entry(*e).or_default(),
            CellValue::Picture(p) => {
                let i = match self.pictures.iter().position(|(q, _)| q == p) {
                    Some(i) => i,
                    None => {
                        self.pictures.push((p.clone(), 0));
                        self.pictures.len() - 1
                    }
                };
                &mut self.pictures[i].1
            }
        };
        *count = count.saturating_add(1);
    }

    /// Once every value is added: `blanks` cells more hold nothing.
    pub(crate) fn finish(&mut self, blanks: u32) {
        self.blanks = self.blanks.saturating_add(blanks);
        let patterns: Vec<(&String, Vec<Glob>)> = self
            .texts
            .keys()
            .filter(|t| t.contains(['*', '?', '~']))
            .map(|t| (t, glob(t)))
            .collect();
        if patterns.len().saturating_mul(self.texts.len()) > MAX_MATCHES {
            return;
        }
        let matches = |glob: &[Glob]| {
            self.texts
                .iter()
                .filter(|(text, _)| glob_match_folded(glob, text))
                .fold(0, |n: u32, (_, count)| n.saturating_add(*count))
        };
        self.patterns = patterns
            .iter()
            .map(|(text, glob)| ((*text).clone(), matches(glob)))
            .collect();
    }

    /// How many cells equal `value`, one of the list's.
    pub(crate) fn count(&self, value: &CellValue) -> u32 {
        let of = |count: Option<&u32>| count.copied().unwrap_or(0);
        match value {
            CellValue::Number(n) => of(self.numbers.get(&digits(*n))),
            CellValue::Text(t) if t.is_empty() => self.blanks,
            CellValue::Text(t) => {
                if let Some(n) = text_as_number(t, self.dates) {
                    return of(self.numbers.get(&digits(n)));
                }
                let text = t.to_lowercase();
                of(self.patterns.get(&text).or_else(|| self.texts.get(&text)))
            }
            CellValue::Bool(b) => self.bools[usize::from(*b)],
            CellValue::Error(e) => of(self.errors.get(e)),
            CellValue::Picture(p) => {
                let found = self.pictures.iter().find(|(q, _)| q == p);
                of(found.map(|(_, count)| count))
            }
        }
    }
}
