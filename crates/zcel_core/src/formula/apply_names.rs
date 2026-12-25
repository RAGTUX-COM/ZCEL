//! Apply Names' rewriting of formula text: references written as the
//! names that stand for them, and a cell in the row of one name and the
//! column of another as the two with a space between them.

use super::parse::{RangeText, Token, rewrite_tokens};
use crate::{CellRange, CellRef};

/// What Apply Names puts names in for, and how it writes them: the
/// choices of Excel's dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameChoices {
    /// `B1` is the name for `$B$1` too: the `$` markers do not count.
    pub ignore_dollars: bool,
    /// A cell no name stands for is written with the names of its row and
    /// of its column, `South Feb`.
    pub row_and_column: bool,
    /// The column's name is left out where the formula is in that column,
    pub omit_column: bool,
    /// and the row's where it is in that row.
    pub omit_row: bool,
    /// The column's name comes first.
    pub column_first: bool,
}

impl Default for NameChoices {
    /// The choices the dialog opens with.
    fn default() -> Self {
        Self {
            ignore_dollars: true,
            row_and_column: true,
            omit_column: true,
            omit_row: true,
            column_first: false,
        }
    }
}

/// A name to put in, and the reference it stands for as read from A1.
#[derive(Debug, Clone)]
pub(crate) struct NamedReference {
    name: String,
    reference: RangeText,
}

impl NamedReference {
    /// `name` for its `definition` (without its `=`), when that is one
    /// reference to cells of the sheet `on_sheet` knows.
    pub(crate) fn new(
        name: &str,
        definition: &str,
        on_sheet: impl Fn(Option<&str>) -> bool,
    ) -> Option<Self> {
        let tokens = rewrite_tokens(definition);
        let (sheet, at) = match tokens.first() {
            Some((Token::Sheet(sheet), _, _)) => (Some(sheet.as_str()), 1),
            _ => (None, 0),
        };
        let (reference, last) = RangeText::at(&tokens, at)?;
        (last + 1 == tokens.len() && on_sheet(sheet)).then(|| Self {
            name: name.to_owned(),
            reference,
        })
    }
}

/// The `$` markers of a reference's first and last cell, as
/// `(column, row)`.
fn markers(reference: RangeText) -> [(bool, bool); 2] {
    let (first, second) = reference.ends();
    let first = first.markers();
    [first, second.map_or(first, |e| e.markers())]
}

/// The names as the formula in one cell reads them.
struct Names<'a> {
    names: Vec<(&'a str, RangeText, CellRange)>,
    choices: NameChoices,
    at: CellRef,
}

impl Names<'_> {
    fn dollars_match(&self, name: RangeText, reference: RangeText) -> bool {
        self.choices.ignore_dollars || markers(name) == markers(reference)
    }

    /// The name for exactly these cells: the last given, of several.
    fn exact(&self, reference: RangeText) -> Option<String> {
        let cells = reference.range();
        self.names
            .iter()
            .rev()
            .find(|(_, name, of)| *of == cells && self.dollars_match(*name, reference))
            .map(|(name, _, _)| (*name).to_owned())
    }

    /// The names of the row and of the column `cell` is in, when there
    /// are both. The end of a range has them in brackets, and whole.
    fn crossing(&self, cell: RangeText, end: bool) -> Option<String> {
        let c = self.choices;
        if !c.row_and_column {
            return None;
        }
        let at = cell.range().start;
        let through = |fits: fn(&CellRange) -> bool| {
            self.names
                .iter()
                .rev()
                .find(|(_, name, of)| {
                    fits(of) && of.contains(at) && self.dollars_match(*name, cell)
                })
                .map(|(name, _, _)| *name)
        };
        let row = through(|r| r.start.row == r.end.row)?;
        let column = through(|r| r.start.col == r.end.col)?;
        let both = match c.column_first {
            true => format!("{column} {row}"),
            false => format!("{row} {column}"),
        };
        if end {
            return Some(format!("({both})"));
        }
        if c.omit_column && self.at.col == at.col {
            return Some(row.to_owned());
        }
        if c.omit_row && self.at.row == at.row {
            return Some(column.to_owned());
        }
        Some(both)
    }
}

/// Formula text (without its `=`) of the cell `at` with `names` put in
/// for the references they stand for, or `None` when there are none. Like
/// Excel it leaves a reference that names a sheet, be it the formula's.
pub(crate) fn with_names(
    src: &str,
    at: CellRef,
    names: &[NamedReference],
    choices: NameChoices,
) -> Option<String> {
    let names = Names {
        names: names
            .iter()
            .map(|n| {
                let here = n
                    .reference
                    .shifted_wrapping(i64::from(at.row), i64::from(at.col));
                (n.name.as_str(), here, here.range())
            })
            .collect(),
        choices,
        at,
    };
    let tokens = rewrite_tokens(src);
    let colon = |i: Option<usize>| {
        i.and_then(|i| tokens.get(i))
            .is_some_and(|t| t.0 == Token::Colon)
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut put = |start: usize, end: usize, text: String| {
        out.push_str(&src[copied..start]);
        out.push_str(&text);
        copied = end;
    };
    let mut i = 0;
    let mut found = false;
    while i < tokens.len() {
        if matches!(tokens[i].0, Token::Sheet(_)) {
            i = RangeText::at(&tokens, i + 1).map_or(i + 1, |(_, last)| last + 1);
            continue;
        }
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        let end = colon(i.checked_sub(1)) || colon(Some(last + 1));
        if let Some(name) = names.exact(reference) {
            put(tokens[i].1, tokens[last].2, name);
            found = true;
        } else {
            // Each end by itself; whole lines have no cell at theirs.
            let cells = reference.cells();
            let range = cells.len() > 1;
            for (k, cell) in cells.into_iter().enumerate() {
                // `B1:B1` is one cell written as two.
                let until = if range { i + 2 * k } else { last };
                let name = names.exact(cell);
                if let Some(name) = name.or_else(|| names.crossing(cell, end || range)) {
                    put(tokens[i + 2 * k].1, tokens[until].2, name);
                    found = true;
                }
            }
        }
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    found.then_some(out)
}
