//! Auto Outline: the groups Excel works out from a sheet's formulas.
//!
//! A formula that reads cells of its own column above it makes its row a
//! summary row and the rows from the first one it reads down to the row
//! before it a group; one that reads cells of its own row to its left does
//! the same for columns. Groups nest by counting: a row is as deep as the
//! number of groups it is in.
//!
//! The rules were found by running `Range.AutoOutline` over the cases in
//! `tests/fixtures/outline-auto.txt`
//! (`tools/oracle/windows/outline-auto.ps1`), which the tests here run
//! again:
//!
//! - Only references to cells of the formula's own column count for rows
//!   (of its own row, for columns): single cells and ranges one column
//!   wide. A formula that reads its column both above and below itself
//!   counts for neither.
//! - A formula counts when two or more of the cells it reads lie in one
//!   unbroken stretch. A cell it reads that holds a formula stands for
//!   the stretch that formula reads as well, which is how `=A3+A6` joins
//!   two subtotals into a total, and why `=A1+A3` over plain numbers
//!   does not count.
//! - Its group starts at the first cell it reads, through the formulas it
//!   reads, and ends beside it, whatever lies between.
//! - The first formula that counts, in reading order, decides whether
//!   summary rows are below or above their groups for the whole sheet;
//!   formulas the other way round are then left out. Likewise for
//!   columns.
//! - For rows alone, a summary row right under another row whose formulas
//!   start at the same row is left out: a total of a subtotal and its own
//!   rows makes no further level. Columns have no such rule.

use std::collections::BTreeMap;

use super::Book;
use super::outline::MAX_OUTLINE_LEVEL;
use crate::{Axis, CellRange, CellRef, SheetId};

/// The groups worked out along one axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AxisPlan {
    /// Each grouped line's level.
    pub levels: BTreeMap<u32, u8>,
    /// Summary lines come before their groups (above, or to the left).
    pub summary_before: bool,
}

/// What one formula reads along an axis, in its own column or row.
struct Reads {
    /// The formula's line along the axis, and its line across it.
    along: u32,
    across: u32,
    /// The stretches it reads on one side of itself, as first and last
    /// line; empty when it reads none or reads both sides.
    pieces: Vec<(u32, u32)>,
    /// Those stretches are after the formula (below, or to the right).
    after: bool,
    /// Where it stands among the formulas in reading order.
    order: usize,
}

/// A formula that reads its own column or row, once worked out.
struct Reader {
    along: u32,
    order: usize,
    /// The far end of what it reads, through the formulas it reads.
    far: u32,
    /// Two or more cells it reads lie in one stretch.
    counts: bool,
}

/// The formulas of `side` (reading before or after themselves) with what
/// each reads in the end.
fn readers(reads: &[Reads], after: bool) -> Vec<Reader> {
    // A formula reads formulas nearer its far end, so those go first.
    let mut side: Vec<&Reads> = reads
        .iter()
        .filter(|r| r.after == after && !r.pieces.is_empty())
        .collect();
    side.sort_by_key(|r| r.along);
    if after {
        side.reverse();
    }
    // Each formula's far end, by its line across the axis and along it.
    let mut far_of: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut out = Vec::with_capacity(side.len());
    for read in side {
        let towards = |a: u32, b: u32| if after { a.max(b) } else { a.min(b) };
        let mut far = read.pieces[0].0;
        // What it reads, and what the formulas it reads read: stretches
        // as (first, last), and the cells read directly.
        let mut covered: Vec<(u32, u32)> = read.pieces.clone();
        for &(first, last) in &read.pieces {
            far = towards(far, if after { last } else { first });
            for (&(_, at), &theirs) in far_of.range((read.across, first)..=(read.across, last)) {
                far = towards(far, theirs);
                covered.push((at.min(theirs), at.max(theirs)));
            }
        }
        let mut direct = read.pieces.clone();
        direct.sort_unstable();
        covered.sort_unstable();
        // Joins the covered stretches and counts the cells read directly
        // in each.
        let mut counts = false;
        let mut stretch: Option<(u32, u32)> = None;
        let mut joined = Vec::new();
        for (first, last) in covered {
            match &mut stretch {
                Some((_, end)) if first <= end.saturating_add(1) => *end = (*end).max(last),
                _ => {
                    joined.extend(stretch);
                    stretch = Some((first, last));
                }
            }
        }
        joined.extend(stretch);
        for (first, last) in joined {
            let mut cells = 0u64;
            let mut counted_to: Option<u32> = None;
            for &(a, b) in &direct {
                if b < first || a > last {
                    continue;
                }
                let from = counted_to.map_or(a, |c| a.max(c + 1));
                if b >= from {
                    cells += u64::from(b - from) + 1;
                    counted_to = Some(b);
                }
            }
            counts |= cells >= 2;
        }
        far_of.insert((read.across, read.along), far);
        out.push(Reader {
            along: read.along,
            order: read.order,
            far,
            counts,
        });
    }
    out
}

/// The groups along `axis` that the formulas given make, or none when no
/// formula counts.
fn plan_axis(axis: Axis, formulas: &[(CellRef, Vec<CellRange>)]) -> Option<AxisPlan> {
    let reads: Vec<Reads> = formulas
        .iter()
        .enumerate()
        .map(|(order, (at, refs))| {
            let (along, across) = (axis.of(*at), axis.other().of(*at));
            let mut before = Vec::new();
            let mut after = Vec::new();
            for r in refs {
                let (first, last) = (axis.of(r.start), axis.of(r.end));
                if axis.other().of(r.start) != across || axis.other().of(r.end) != across {
                    continue;
                }
                if last < along {
                    before.push((first, last));
                } else if first > along {
                    after.push((first, last));
                }
            }
            let (pieces, is_after) = match (before.is_empty(), after.is_empty()) {
                (false, true) => (before, false),
                (true, false) => (after, true),
                _ => (Vec::new(), false),
            };
            Reads {
                along,
                across,
                pieces,
                after: is_after,
                order,
            }
        })
        .collect();
    let sides = [readers(&reads, false), readers(&reads, true)];
    // The first formula that counts, in reading order, picks the side.
    let first = |side: &[Reader]| side.iter().filter(|r| r.counts).map(|r| r.order).min();
    let summary_before = match (first(&sides[0]), first(&sides[1])) {
        (None, None) => return None,
        (Some(_), None) => false,
        (None, Some(_)) => true,
        (Some(below), Some(above)) => above < below,
    };
    let side = &sides[usize::from(summary_before)];
    let towards = |a: u32, b: u32| if summary_before { a.max(b) } else { a.min(b) };
    // Per line: the far end of its formulas that count, and of all of them.
    let mut counted: BTreeMap<u32, u32> = BTreeMap::new();
    let mut any: BTreeMap<u32, u32> = BTreeMap::new();
    for reader in side {
        let merge = |map: &mut BTreeMap<u32, u32>| {
            map.entry(reader.along)
                .and_modify(|far| *far = towards(*far, reader.far))
                .or_insert(reader.far);
        };
        merge(&mut any);
        if reader.counts {
            merge(&mut counted);
        }
    }
    let mut levels: BTreeMap<u32, u8> = BTreeMap::new();
    for (&line, &far) in &counted {
        // The line beside this one, where its group ends.
        let beside = if summary_before {
            line.checked_add(1)
        } else {
            line.checked_sub(1)
        };
        let Some(beside) = beside else { continue };
        if axis == Axis::Rows && any.get(&beside) == Some(&far) {
            continue;
        }
        for member in far.min(beside)..=far.max(beside) {
            let level = levels.entry(member).or_insert(0);
            *level = (*level + 1).min(MAX_OUTLINE_LEVEL);
        }
    }
    (!levels.is_empty()).then_some(AxisPlan {
        levels,
        summary_before,
    })
}

impl Book {
    /// The groups Auto Outline makes of the formulas in `range` of a
    /// sheet, or of the whole sheet: for rows, then for columns, each
    /// `None` when no formula there makes one.
    pub(super) fn plan_auto_outline(
        &self,
        sheet: SheetId,
        range: Option<CellRange>,
    ) -> [Option<AxisPlan>; 2] {
        let Some(grid) = self.grid(sheet) else {
            return [None, None];
        };
        let cells = match range {
            Some(range) => grid.cells.range(range),
            None => grid.cells.iter(),
        };
        let formulas: Vec<(CellRef, Vec<CellRange>)> = cells
            .filter_map(|(at, cell)| {
                let expr = cell.formula()?.expr();
                let refs: Vec<CellRange> = expr
                    .references()
                    .into_iter()
                    .filter(|(on, _)| on.is_none_or(|s| s == sheet))
                    .map(|(_, r)| r)
                    .collect();
                (!refs.is_empty()).then_some((at, refs))
            })
            .collect();
        [
            plan_axis(Axis::Rows, &formulas),
            plan_axis(Axis::Cols, &formulas),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutlineError;

    const S: SheetId = SheetId(0);

    /// A sheet's groups the way the fixture writes them.
    fn levels(book: &Book, axis: Axis) -> String {
        book.outline_levels(S, axis)
            .map(|(line, level)| format!("{}:{level}", line + 1))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// A range the way the fixture writes one: cells, whole rows (`10:12`)
    /// or whole columns (`B:C`).
    fn lines(text: &str) -> (Axis, u32, u32) {
        let (a, b) = text.split_once(':').unwrap();
        match a.parse::<u32>() {
            Ok(first) => (Axis::Rows, first - 1, b.parse::<u32>().unwrap() - 1),
            Err(_) => {
                let col = |s: &str| format!("{s}1").parse::<CellRef>().unwrap().col;
                (Axis::Cols, col(a), col(b))
            }
        }
    }

    #[test]
    fn auto_outline_groups_what_excel_groups() {
        let fixture = include_str!("../../tests/fixtures/outline-auto.txt");
        let mut cases = 0;
        for case in fixture.split("\n\n").filter(|c| !c.trim().is_empty()) {
            let mut book = Book::new();
            let mut name = "";
            let mut on = None;
            let mut expected = Vec::new();
            for line in case.lines() {
                let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
                match word {
                    "case" => name = rest,
                    "set" => {
                        let (cell, input) = rest.split_once(' ').unwrap();
                        book.set_input(S, cell.parse().unwrap(), input).unwrap();
                    }
                    "group" => {
                        let (axis, first, last) = lines(rest);
                        book.group_lines(S, axis, first..=last).unwrap();
                    }
                    "on" => {
                        on = rest
                            .split_once(':')
                            .map(|(a, b)| CellRange::new(a.parse().unwrap(), b.parse().unwrap()));
                    }
                    _ => expected.push(line.to_owned()),
                }
            }
            let before = (levels(&book, Axis::Rows), levels(&book, Axis::Cols));
            let result = book.auto_outline(S, on);
            let got = match &result {
                Err(_) => vec!["refused".to_owned()],
                Ok(_) => vec![
                    format!("rows {}", levels(&book, Axis::Rows))
                        .trim_end()
                        .to_owned(),
                    format!("cols {}", levels(&book, Axis::Cols))
                        .trim_end()
                        .to_owned(),
                    format!(
                        "sides {} {}",
                        !book.outline_summary_before(S, Axis::Rows),
                        !book.outline_summary_before(S, Axis::Cols)
                    ),
                ],
            };
            assert_eq!(got, expected, "{name}");
            // Undone, the sheet has the groups it had.
            if let Ok(undo) = result {
                book.undo_outline(undo);
                assert_eq!(
                    (levels(&book, Axis::Rows), levels(&book, Axis::Cols)),
                    before,
                    "{name}, undone"
                );
            } else {
                assert_eq!(result.unwrap_err(), OutlineError::NoOutline, "{name}");
            }
            cases += 1;
        }
        assert_eq!(cases, 79);
    }
}
