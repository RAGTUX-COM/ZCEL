//! Subtotal (Excel's Data > Subtotal): a list whose rows are in order of
//! one column gets, at each change in that column, a row holding a
//! SUBTOTAL formula under each column chosen and a label ("East Total"),
//! a grand total at the end, and an outline over the rows: the list's
//! rows two levels in, each group's subtotal one.
//!
//! What Excel does was read from `Range.Subtotal` and
//! `Range.RemoveSubtotal` over the cases of
//! `tests/fixtures/subtotal.txt` (`tools/oracle/windows/data-tools.ps1`
//! with `subtotal-cases.txt`), which the tests here run again:
//!
//! - The first row of the list is its headings. Rows whose cells in the
//!   chosen column show the same text, letter case and spaces at the ends
//!   aside, are one group while they follow each other; rows with nothing
//!   there get no subtotal.
//! - The label goes in the chosen column, or when that column is totalled
//!   itself in the nearest column to its left that is not; when there is
//!   none, a new column is put in at the list's left for it. It is bold.
//! - A row of the list with a SUBTOTAL formula is a subtotal row. Replace
//!   current subtotals takes those out first; without it they stay, the
//!   new subtotals go inside them a level deeper, and a grand total is
//!   added only when none has the function in the same columns (and not
//!   at all for subtotals put inside others above their rows).
//! - With summary below data unticked, each subtotal is above its rows
//!   and the grand total under the headings. Subtotals added to others
//!   go the way those went; above, they go inside the others only when
//!   their groups divide the others' further, and over them otherwise.
//!   (Where the two sets of groups cross, Excel also puts some rows a
//!   level deeper, by no rule that was found; zcel does not.)
//! - Remove All takes the list's rows out of their groups and every
//!   column of the sheet, wherever it is, out of its own; so does
//!   Replace current subtotals.
//! - Page break between groups puts a manual break after each group's
//!   subtotal, the last one's after the grand total (above: before each
//!   group's subtotal but the first).
//!
//! The functions here plan the change as [`SheetEdit`]s for
//! [`Book::apply_batch`].

use std::collections::BTreeSet;
use std::fmt;

use super::outline::MAX_OUTLINE_LEVEL;
use super::{Book, SheetEdit};
use crate::{Axis, CellRange, CellRef, LineEdit, SheetId, StylePatch, column_name};

/// What a subtotal works out, in the order of Excel's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubtotalFunction {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNumbers,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl SubtotalFunction {
    pub const ALL: [Self; 11] = [
        Self::Sum,
        Self::Count,
        Self::Average,
        Self::Max,
        Self::Min,
        Self::Product,
        Self::CountNumbers,
        Self::StdDev,
        Self::StdDevP,
        Self::Var,
        Self::VarP,
    ];

    /// Its name in the dialog's list.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count => "Count",
            Self::Average => "Average",
            Self::Max => "Max",
            Self::Min => "Min",
            Self::Product => "Product",
            Self::CountNumbers => "Count Numbers",
            Self::StdDev => "StdDev",
            Self::StdDevP => "StdDevp",
            Self::Var => "Var",
            Self::VarP => "Varp",
        }
    }

    /// The word after a group's name in its label, and after "Grand".
    pub const fn word(self) -> &'static str {
        match self {
            Self::Sum => "Total",
            Self::Count | Self::CountNumbers => "Count",
            Self::Average => "Average",
            Self::Max => "Max",
            Self::Min => "Min",
            Self::Product => "Product",
            Self::StdDev => "StdDev",
            Self::StdDevP => "StdDevp",
            Self::Var => "Var",
            Self::VarP => "Varp",
        }
    }

    /// The first argument of its SUBTOTAL formula.
    pub const fn number(self) -> u8 {
        match self {
            Self::Average => 1,
            Self::CountNumbers => 2,
            Self::Count => 3,
            Self::Max => 4,
            Self::Min => 5,
            Self::Product => 6,
            Self::StdDev => 7,
            Self::StdDevP => 8,
            Self::Sum => 9,
            Self::Var => 10,
            Self::VarP => 11,
        }
    }
}

/// The choices of the Subtotal dialog. Columns are counted from the
/// list's first, from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtotal {
    /// At each change in this column.
    pub group_by: u32,
    pub function: SubtotalFunction,
    /// Add subtotal to these columns.
    pub totals: Vec<u32>,
    pub replace: bool,
    pub page_breaks: bool,
    pub below: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtotalError {
    /// The range has no rows under its headings, or names a column it
    /// does not have.
    NoList,
    /// No column was chosen to add subtotals to.
    NoColumns,
}

impl fmt::Display for SubtotalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoList => {
                "This can't be applied to the selected range. Select a single cell in a range \
                 and try again."
            }
            Self::NoColumns => "Choose at least one column to add subtotals to.",
        })
    }
}

impl std::error::Error for SubtotalError {}

/// A row of the list as it is before the change.
#[derive(Debug, Clone, Copy)]
struct Old {
    row: u32,
    /// It holds a SUBTOTAL formula.
    sub: bool,
    level: u8,
}

/// A row of the list as it will be.
#[derive(Debug, Clone)]
enum Item {
    /// A row there already, by its place among the rows kept, with the
    /// level it gets.
    Old(usize, u8),
    /// A subtotal of the rows kept from `first` to `last`, or the grand
    /// total when `label` is none.
    New {
        label: Option<String>,
        first: usize,
        last: usize,
        level: u8,
    },
}

impl Book {
    /// The number of the SUBTOTAL formula in a cell, if it holds one.
    fn subtotal_in(&self, sheet: SheetId, at: CellRef) -> Option<u8> {
        let input = self.input(sheet, at)?;
        let rest = input.trim_start().strip_prefix('=')?.trim_start();
        let (name, rest) = rest.split_at_checked(8)?;
        if !name.eq_ignore_ascii_case("SUBTOTAL") {
            return None;
        }
        let rest = rest.trim_start().strip_prefix('(')?;
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        Some(digits.parse().unwrap_or(0))
    }

    /// The rows of `list` under its headings.
    fn list_rows(&self, sheet: SheetId, list: CellRange) -> Vec<Old> {
        (list.start.row + 1..=list.end.row)
            .map(|row| Old {
                row,
                sub: (list.start.col..=list.end.col)
                    .any(|col| self.subtotal_in(sheet, CellRef::new(row, col)).is_some()),
                level: self.outline_level(sheet, Axis::Rows, row),
            })
            .collect()
    }

    /// Whether `list` has subtotal rows, which Remove All takes out.
    pub fn has_subtotals(&self, sheet: SheetId, list: CellRange) -> bool {
        self.list_rows(sheet, list).iter().any(|r| r.sub)
    }

    /// What takes the subtotal rows `rows` out of a list: the page
    /// breaks beside them first, then the rows from the last up.
    fn remove_rows(rows: &[u32]) -> Vec<SheetEdit> {
        let mut edits = Vec::new();
        if rows.is_empty() {
            return edits;
        }
        edits.push(SheetEdit::RowBreaks {
            remove: rows.iter().flat_map(|r| [*r, r + 1]).collect(),
            add: Vec::new(),
        });
        let mut end = rows.len();
        while end > 0 {
            let mut start = end - 1;
            while start > 0 && rows[start - 1] + 1 == rows[start] {
                start -= 1;
            }
            let count = (end - start) as u32;
            edits.push(SheetEdit::Lines(LineEdit::delete(
                Axis::Rows,
                rows[start],
                count,
            )));
            end = start;
        }
        edits
    }

    /// Remove All: the edits that take every subtotal row out of `list`
    /// (its headings in its first row). As in Excel the list's rows leave
    /// their groups, and the sheet's columns theirs, subtotals or none.
    pub fn remove_subtotal_edits(&self, sheet: SheetId, list: CellRange) -> Vec<SheetEdit> {
        let rows = self.list_rows(sheet, list);
        let subs: Vec<u32> = rows.iter().filter(|r| r.sub).map(|r| r.row).collect();
        let mut edits = Self::remove_rows(&subs);
        let left = (rows.len() - subs.len()) as u32;
        let ungroup = |axis, lines| SheetEdit::Outline {
            axis,
            clear: Some(lines),
            levels: Vec::new(),
            summary_before: None,
        };
        if left > 0 {
            let top = list.start.row + 1;
            edits.push(ungroup(Axis::Rows, top..=top + left - 1));
        }
        edits.push(ungroup(Axis::Cols, 0..=Axis::Cols.size() - 1));
        edits
    }

    /// Subtotal: the edits that put subtotals in `list`, whose first row
    /// is its headings, as [`Subtotal`] says.
    pub fn subtotal_edits(
        &self,
        sheet: SheetId,
        list: CellRange,
        options: &Subtotal,
    ) -> Result<Vec<SheetEdit>, SubtotalError> {
        let width = list.cols();
        if options.totals.is_empty() {
            return Err(SubtotalError::NoColumns);
        }
        if options.group_by >= width || options.totals.iter().any(|c| *c >= width) {
            return Err(SubtotalError::NoList);
        }
        let rows = self.list_rows(sheet, list);
        let (removed, kept): (Vec<Old>, Vec<Old>) =
            rows.iter().partition(|r| r.sub && options.replace);
        if !kept.iter().any(|r| !r.sub) {
            return Err(SubtotalError::NoList);
        }
        let nested = kept.iter().any(|r| r.sub);
        // Subtotals added to others go the way those went.
        let below = if nested {
            !self.outline_summary_before(sheet, Axis::Rows)
        } else {
            options.below
        };
        let number = options.function.number();
        let (left, group) = (list.start.col, list.start.col + options.group_by);
        let totals: BTreeSet<u32> = options.totals.iter().map(|c| left + c).collect();
        // The label's column, and whether a column is put in for it.
        let label = (left..=group).rev().find(|c| !totals.contains(c));
        let shift = u32::from(label.is_none());
        let label = label.unwrap_or(left);
        let key = |old: &Old| {
            self.display(sheet, CellRef::new(old.row, group))
                .map(|text| text.trim().to_lowercase())
                .unwrap_or_default()
        };
        // Grand totals there already: the subtotal rows in no group at
        // the end of an outlined list (at its start, above).
        let outlined = kept.iter().any(|r| r.level > 0);
        let is_grand = |old: &Old| outlined && old.sub && old.level == 0;
        let grands = if below {
            kept.iter().rev().take_while(|r| is_grand(r)).count()
        } else {
            kept.iter().take_while(|r| is_grand(r)).count()
        };
        let body = if below {
            0..kept.len() - grands
        } else {
            grands..kept.len()
        };
        let old_grands = if below {
            kept.len() - grands..kept.len()
        } else {
            0..grands
        };
        let has_grand = old_grands.clone().any(|i| {
            totals
                .iter()
                .all(|col| self.subtotal_in(sheet, CellRef::new(kept[i].row, *col)) == Some(number))
        });
        // Summary above, a new subtotal goes under those there when its
        // groups divide theirs further, and otherwise over them, at their
        // level.
        let over = !below && nested && {
            let data: Vec<usize> = body.clone().filter(|i| !kept[*i].sub).collect();
            let pairs = || data.windows(2).map(|w| (w[0], w[1]));
            let old = |(a, b): (usize, usize)| a + 1 < b;
            let new = |(a, b): (usize, usize)| key(&kept[a]) != key(&kept[b]);
            !(pairs().all(|p| !old(p) || new(p)) && pairs().any(|p| new(p) && !old(p)))
        };
        // The rows between the grand totals, with the new subtotals.
        let mut middle = Vec::new();
        let mut at = body.start;
        while at < body.end {
            let mut subs = at..at;
            while at < body.end && kept[at].sub {
                at += 1;
            }
            subs.end = at;
            let subs = subs.map(|i| Item::Old(i, kept[i].level.max(1)));
            if at == body.end {
                middle.extend(subs);
                break;
            }
            let old = kept[at];
            let this = key(&old);
            let mut end = at + 1;
            while end < body.end && !kept[end].sub && key(&kept[end]) == this {
                end += 1;
            }
            let outer = if options.replace {
                1
            } else if over {
                old.level.max(2) - 1
            } else {
                old.level.max(1)
            };
            let inner = (outer + 1).min(MAX_OUTLINE_LEVEL);
            if this.is_empty() {
                middle.extend(subs);
                middle.extend((at..end).map(|i| Item::Old(i, if over { inner } else { outer })));
                at = end;
                continue;
            }
            let text = self
                .display(sheet, CellRef::new(old.row, group))
                .unwrap_or_default();
            let new = Item::New {
                label: Some(format!("{} {}", text.trim(), options.function.word())),
                first: at,
                last: end - 1,
                level: outer.min(inner - 1),
            };
            let run = (at..end).map(|i| Item::Old(i, inner));
            if over {
                middle.push(new);
                middle.extend(subs);
                middle.extend(run);
            } else if below {
                middle.extend(subs);
                middle.extend(run);
                middle.push(new);
            } else {
                middle.extend(subs);
                middle.push(new);
                middle.extend(run);
            }
            at = end;
        }
        // A subtotal after the last new one, in no group before, stays so.
        if below {
            for item in middle.iter_mut().rev() {
                match item {
                    Item::Old(i, level) if kept[*i].sub => *level = kept[*i].level,
                    _ => break,
                }
            }
        }
        let data: Vec<usize> = (0..kept.len()).filter(|i| !kept[*i].sub).collect();
        // Subtotals put under those above their rows get no grand total.
        let under = !below && nested && !over;
        let grand = (!has_grand && !under).then(|| Item::New {
            label: None,
            first: data[0],
            last: data[data.len() - 1],
            level: 0,
        });
        let olds = old_grands.map(|i| Item::Old(i, 0));
        let items: Vec<Item> = if below {
            middle.into_iter().chain(grand).chain(olds).collect()
        } else {
            grand.into_iter().chain(olds).chain(middle).collect()
        };
        // Where each row kept ends up.
        let top = list.start.row + 1;
        let mut place = vec![0u32; kept.len()];
        for (i, item) in items.iter().enumerate() {
            if let Item::Old(old, _) = item {
                place[*old] = top + i as u32;
            }
        }

        let removed: Vec<u32> = removed.iter().map(|r| r.row).collect();
        let mut edits = Self::remove_rows(&removed);
        if options.replace {
            edits.push(SheetEdit::Outline {
                axis: Axis::Cols,
                clear: Some(0..=Axis::Cols.size() - 1),
                levels: Vec::new(),
                summary_before: None,
            });
        }
        if shift > 0 {
            edits.push(SheetEdit::Lines(LineEdit::insert(Axis::Cols, left, 1)));
        }
        let mut inputs = Vec::new();
        let mut levels = Vec::new();
        let mut new_rows = Vec::new();
        let mut i = 0;
        while i < items.len() {
            let row = top + i as u32;
            match &items[i] {
                Item::Old(_, level) => levels.push((row, *level)),
                Item::New {
                    label: text,
                    first,
                    last,
                    level,
                } => {
                    // Rows put in one after another go in together.
                    let run = items[i..]
                        .iter()
                        .take_while(|item| matches!(item, Item::New { .. }))
                        .count();
                    if new_rows.last().is_none_or(|last: &u32| *last + 1 != row) || i == 0 {
                        edits.push(SheetEdit::Lines(LineEdit::insert(
                            Axis::Rows,
                            row,
                            run as u32,
                        )));
                    }
                    let text = text
                        .clone()
                        .unwrap_or_else(|| format!("Grand {}", options.function.word()));
                    inputs.push((CellRef::new(row, label), text));
                    for col in &totals {
                        let name = column_name(col + shift);
                        inputs.push((
                            CellRef::new(row, col + shift),
                            format!(
                                "=SUBTOTAL({number},{name}{}:{name}{})",
                                place[*first] + 1,
                                place[*last] + 1
                            ),
                        ));
                    }
                    levels.push((row, *level));
                    new_rows.push(row);
                }
            }
            i += 1;
        }
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        let styles: Vec<SheetEdit> = inputs
            .iter()
            .filter(|(at, _)| at.col == label)
            .map(|(at, _)| SheetEdit::Style(CellRange::single(*at), bold))
            .collect();
        edits.push(SheetEdit::Inputs(inputs));
        edits.extend(styles);
        let last = top + items.len() as u32 - 1;
        edits.push(SheetEdit::Outline {
            axis: Axis::Rows,
            clear: Some(top..=last),
            levels: levels.into_iter().filter(|(_, level)| *level > 0).collect(),
            summary_before: Some(!below),
        });
        if options.page_breaks {
            let groups: Vec<u32> = items
                .iter()
                .enumerate()
                .filter(|(_, item)| matches!(item, Item::New { label: Some(_), .. }))
                .map(|(i, _)| top + i as u32)
                .collect();
            let add: Vec<u32> = if below {
                // After each group's subtotal; the last one's break is
                // after the grand total.
                groups
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        if i + 1 == groups.len() {
                            last + 1
                        } else {
                            row + 1
                        }
                    })
                    .collect()
            } else {
                groups.iter().skip(1).copied().collect()
            };
            edits.push(SheetEdit::RowBreaks {
                remove: Vec::new(),
                add,
            });
        }
        Ok(edits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    /// `Range.Subtotal`'s numbers for the functions.
    fn function(number: &str) -> SubtotalFunction {
        match number {
            "-4157" => SubtotalFunction::Sum,
            "-4112" => SubtotalFunction::Count,
            "-4106" => SubtotalFunction::Average,
            "-4136" => SubtotalFunction::Max,
            "-4139" => SubtotalFunction::Min,
            "-4149" => SubtotalFunction::Product,
            "-4113" => SubtotalFunction::CountNumbers,
            "-4155" => SubtotalFunction::StdDev,
            "-4156" => SubtotalFunction::StdDevP,
            "-4164" => SubtotalFunction::Var,
            "-4165" => SubtotalFunction::VarP,
            other => panic!("function {other}"),
        }
    }

    /// The sheet as the fixture writes what Excel left.
    fn dump(book: &Book) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(used) = book.used_range(S) {
            for row in used.start.row..=used.end.row {
                for col in used.start.col..=used.end.col {
                    let at = CellRef::new(row, col);
                    if let Some(input) = book.input(S, at) {
                        // Text kept as text has no mark in `Range.Formula`.
                        let input = input.strip_prefix('\'').unwrap_or(&input);
                        out.push(format!("= {at} {input}"));
                    }
                }
            }
        }
        let rows: Vec<String> = (0..40)
            .map(|row| (row, book.outline_level(S, Axis::Rows, row)))
            .filter(|(_, level)| *level > 0)
            .map(|(row, level)| format!("{}:{level}", row + 1))
            .collect();
        if !rows.is_empty() {
            out.push(format!("rows {}", rows.join(" ")));
        }
        let cols: Vec<String> = (0..30)
            .map(|col| (col, book.outline_level(S, Axis::Cols, col)))
            .filter(|(_, level)| *level > 0)
            .map(|(col, level)| format!("{}:{level}", col + 1))
            .collect();
        if !cols.is_empty() {
            out.push(format!("cols {}", cols.join(" ")));
        }
        let breaks: Vec<String> = book
            .page_setup(S)
            .row_breaks
            .iter()
            .map(|row| (row + 1).to_string())
            .collect();
        if !breaks.is_empty() {
            out.push(format!("breaks {}", breaks.join(" ")));
        }
        out
    }

    /// Runs a `do` line, returning what undoes it or Excel's refusal.
    fn run(book: &mut Book, line: &str) -> Result<Option<crate::BatchUndo>, String> {
        let words: Vec<&str> = line.split(' ').collect();
        let ends = words[0].split_once(':');
        match words[1] {
            "Group" => {
                let (a, b) = ends.unwrap();
                let (axis, a, b) = match (a.parse::<u32>(), b.parse::<u32>()) {
                    (Ok(a), Ok(b)) => (Axis::Rows, a - 1, b - 1),
                    _ => {
                        let col = |s: &str| format!("{s}1").parse::<CellRef>().unwrap().col;
                        (Axis::Cols, col(a), col(b))
                    }
                };
                book.group_lines(S, axis, a..=b).unwrap();
                return Ok(None);
            }
            "ClearOutline" => {
                book.clear_outline(S, None).unwrap();
                return Ok(None);
            }
            "PageBreak" => {
                let row = words[0].parse::<CellRef>().unwrap().row;
                let add = SheetEdit::RowBreaks {
                    remove: vec![],
                    add: vec![row],
                };
                return Ok(Some(book.apply_batch(S, vec![add]).unwrap()));
            }
            _ => {}
        }
        let list = match ends {
            Some((a, b)) => CellRange::new(a.parse().unwrap(), b.parse().unwrap()),
            None => book.current_region(S, words[0].parse().unwrap()),
        };
        let edits = match words[1] {
            "RemoveSubtotal" => book.remove_subtotal_edits(S, list),
            "Subtotal" => {
                let options = Subtotal {
                    group_by: words[2].parse::<u32>().unwrap() - 1,
                    function: function(words[3]),
                    totals: words[4]
                        .split(',')
                        .map(|c| c.parse::<u32>().unwrap() - 1)
                        .collect(),
                    replace: words[5] == "true",
                    page_breaks: words[6] == "true",
                    below: words[7] == "1",
                };
                book.subtotal_edits(S, list, &options)
                    .map_err(|e| e.to_string())?
            }
            other => panic!("command {other}"),
        };
        Ok(Some(book.apply_batch(S, edits).unwrap()))
    }

    #[test]
    fn subtotals_are_the_rows_formulas_and_groups_excel_makes() {
        let fixture = include_str!("../../tests/fixtures/subtotal.txt").replace('\r', "");
        let mut wrong = Vec::new();
        let mut cases = 0;
        for case in fixture.split("\n\n").filter(|c| !c.trim().is_empty()) {
            let mut book = Book::new();
            let mut name = "";
            let mut expected = Vec::new();
            let mut got = Vec::new();
            for line in case.trim_matches('\n').split('\n') {
                let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
                match word {
                    "case" => name = rest,
                    "set" => {
                        let (cell, input) = rest.split_once(' ').unwrap();
                        book.set_input(S, cell.parse().unwrap(), input).unwrap();
                    }
                    "do" => {
                        let before = dump(&book);
                        match run(&mut book, rest) {
                            Err(refusal) => got.push(format!("error {refusal}")),
                            Ok(None) => {}
                            // Undone the sheet is as it was, and the
                            // command made again gives the same.
                            Ok(Some(undo)) => {
                                let after = dump(&book);
                                let redo = book.undo_batch(undo);
                                assert_eq!(dump(&book), before, "{name}, undone");
                                book.undo_batch(redo);
                                assert_eq!(dump(&book), after, "{name}, made again");
                            }
                        }
                    }
                    _ => expected.push(line.to_owned()),
                }
            }
            got.extend(dump(&book));
            if got != expected {
                wrong.push(format!("{name}\n  zcel  {got:?}\n  Excel {expected:?}"));
            }
            cases += 1;
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(cases, 80);
    }

    #[test]
    fn the_labels_are_bold_and_their_side_is_set() {
        let mut book = Book::new();
        for (cell, input) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "East"),
            ("B2", "1"),
        ] {
            book.set_input(S, cell.parse().unwrap(), input).unwrap();
        }
        let options = Subtotal {
            group_by: 0,
            function: SubtotalFunction::Sum,
            totals: vec![1],
            replace: true,
            page_breaks: false,
            below: false,
        };
        let list = book.current_region(S, CellRef::new(0, 0));
        assert!(!book.has_subtotals(S, list));
        let edits = book.subtotal_edits(S, list, &options).unwrap();
        book.apply_batch(S, edits).unwrap();
        assert!(book.style_at(S, CellRef::new(1, 0)).bold);
        assert!(!book.style_at(S, CellRef::new(1, 1)).bold);
        assert!(book.outline_summary_before(S, Axis::Rows));
        let list = book.current_region(S, CellRef::new(0, 0));
        assert!(book.has_subtotals(S, list));
        assert_eq!(
            book.subtotal_edits(
                S,
                list,
                &Subtotal {
                    totals: vec![],
                    ..options
                }
            ),
            Err(SubtotalError::NoColumns)
        );
    }
}
