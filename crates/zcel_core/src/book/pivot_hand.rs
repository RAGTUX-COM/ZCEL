//! Items of a pivot field grouped by hand, as Excel's Group Selection
//! makes and changes them from the labels selected: a field above the
//! items' own ("City2") whose items are the groups ("Group1") and each
//! item left out under its own name; more groups in that field; groups
//! grouped again in a field above it ("City3"); a group ungrouped; and
//! a label typed over. Every rule here is what Excel 365 did with the
//! tables of `tools/oracle/windows/make-pivot-hand-groups.ps1`.

use std::borrow::Cow;

use super::Book;
use super::pivot_groups::{FieldGroup, GroupBy, remove_group_fields};
use super::pivots::{PivotDim, PivotField, PivotLine, PivotTable, is_pivot_item};
use crate::{CellRange, CellRef};

/// The keys of an axis: a table's own, or worked out.
pub(super) type Keys<'a> = Cow<'a, [Vec<String>]>;

/// What Excel answers when the labels selected cannot be grouped or
/// ungrouped.
pub const CANNOT_GROUP: &str = "Cannot group that selection.";

impl PivotTable {
    /// Whether field `field` groups another's items by hand.
    fn groups_by_hand(&self, field: usize) -> Option<usize> {
        match self.fields.get(field)?.group.as_ref()? {
            FieldGroup {
                base,
                by: GroupBy::Items(_),
            } if *base != field => Some(*base),
            _ => None,
        }
    }

    /// The field `field` with the fields grouping its items by hand, the
    /// field whose values they group first and each field grouping the
    /// one before it after. A field nothing groups is alone.
    pub fn hand_chain(&self, field: usize) -> Vec<usize> {
        let base = self.groups_by_hand(field).unwrap_or(field);
        let mut chain = vec![base];
        chain.extend((0..self.fields.len()).filter(|f| self.groups_by_hand(*f) == Some(base)));
        chain
    }

    /// The field grouping field `field`'s items by hand, if one does (the
    /// `par` of its `fieldGroup`).
    pub fn hand_parent(&self, field: usize) -> Option<usize> {
        let chain = self.hand_chain(field);
        let at = chain.iter().position(|f| *f == field)?;
        chain.get(at + 1).copied()
    }

    /// The item of field `field`, one of `chain`, that each of the base
    /// field's values is in, in the order of `base_items`.
    fn level(&self, chain: &[usize], field: usize, base_items: &[String]) -> Vec<String> {
        if field == chain[0] {
            return base_items.to_vec();
        }
        let f = &self.fields[field];
        let of: &[usize] = match &f.group {
            Some(FieldGroup {
                by: GroupBy::Items(of),
                ..
            }) => of,
            _ => &[],
        };
        (0..base_items.len())
            .map(|b| {
                of.get(b)
                    .and_then(|g| f.cache_items.get(*g))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    }
}

/// The different texts of `all`, in the order of `order` and then as
/// met.
fn distinct_in(all: impl Iterator<Item = String>, order: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in all {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    let place = |i: &String| order.iter().position(|o| o == i).unwrap_or(usize::MAX);
    out.sort_by_key(place);
    out
}

/// The first of "Group1", "Group2"… that is not among `names`.
fn fresh_group(names: &[String]) -> String {
    (1..)
        .map(|n| format!("Group{n}"))
        .find(|g| !names.iter().any(|i| i.eq_ignore_ascii_case(g)))
        .unwrap_or_default()
}

/// The groups `names` in the order a table lists them: each where the
/// first of its items is among `below`, the items of the field under
/// it as that field shows them (`members` are each group's).
fn shown_order(names: &[String], members: &[Vec<String>], below: &[String]) -> Vec<String> {
    let first = |n: &String| {
        names
            .iter()
            .position(|m| m == n)
            .and_then(|at| {
                members[at]
                    .iter()
                    .filter_map(|m| below.iter().position(|b| b == m))
                    .min()
            })
            .unwrap_or(usize::MAX)
    };
    let mut order = names.to_vec();
    order.sort_by_key(first);
    order
}

/// The field and item the cell `at` of `pivot` labels, by what each
/// line and column of the table sums (`lines`, `columns`).
pub(super) fn label_in(
    pivot: &PivotTable,
    lines: &[Vec<String>],
    columns: &[Vec<String>],
    at: CellRef,
) -> Option<(usize, String)> {
    let (row, col) = (
        at.row - pivot.range.start.row,
        at.col - pivot.range.start.col,
    );
    let item = |dim: Option<PivotDim>, key: Option<&String>| match (dim, key) {
        (Some(PivotDim::Field(f)), Some(item)) if is_pivot_item(item) => Some((f, item.clone())),
        _ => None,
    };
    if col < pivot.label_cols && row >= pivot.header_rows {
        let line = (row - pivot.header_rows) as usize;
        let PivotLine::Item { level } = *pivot.lines.get(line)? else {
            return None;
        };
        // The innermost level up to the line's own with its labels in
        // this column.
        let level = (0..=usize::from(level))
            .rev()
            .find(|l| pivot.label_place(*l).is_some_and(|(c, _)| c == col))?;
        item(
            pivot.row_dims().get(level).copied(),
            lines.get(line)?.get(level),
        )
    } else if col >= pivot.label_cols && row >= pivot.caption_rows() && row < pivot.header_rows {
        let column = (col - pivot.label_cols) as usize;
        let level = (row - pivot.caption_rows()) as usize;
        let PivotLine::Item { level: own } = *pivot.columns.get(column)? else {
            return None;
        };
        if level > usize::from(own) {
            return None;
        }
        item(
            pivot.col_dims().get(level).copied(),
            columns.get(column)?.get(level),
        )
    } else {
        None
    }
}

/// A chain of fields grouped by hand, worked on by the base field's
/// values.
struct Hand {
    chain: Vec<usize>,
    /// The base field's values, as its cache lists them.
    base_items: Vec<String>,
}

impl Hand {
    /// The items of `field` in the order its cache lists them.
    fn cache_order(&self, pivot: &PivotTable, field: usize) -> Vec<String> {
        if field == self.chain[0] {
            self.base_items.clone()
        } else {
            pivot.fields[field].cache_items.clone()
        }
    }

    /// The items of `field` in the order the table shows them.
    fn shown(&self, pivot: &PivotTable, field: usize) -> Vec<String> {
        let mut shown = pivot.fields[field].items.clone();
        for item in self.cache_order(pivot, field) {
            if !shown.contains(&item) {
                shown.push(item);
            }
        }
        shown
    }

    /// Gives group field `field`, over field `below`, the groups `names`
    /// with each base value in the group `group_of` names for it, and
    /// lists them as a table does.
    fn set_groups(
        &self,
        pivot: &mut PivotTable,
        field: usize,
        below: usize,
        names: Vec<String>,
        group_of: &[String],
    ) {
        let under = pivot.level(&self.chain, below, &self.base_items);
        let members: Vec<Vec<String>> = names
            .iter()
            .map(|n| {
                distinct_in(
                    (0..group_of.len())
                        .filter(|b| group_of[*b] == *n)
                        .map(|b| under[b].clone()),
                    &[],
                )
            })
            .collect();
        let order = shown_order(&names, &members, &self.shown(pivot, below));
        let of = group_of
            .iter()
            .map(|g| names.iter().position(|n| n == g).unwrap_or(0))
            .collect();
        let f = &mut pivot.fields[field];
        f.item_names.retain(|(i, _)| names.contains(i));
        f.hidden.retain(|i| names.contains(i));
        f.collapsed.retain(|i| names.contains(i));
        f.items = order;
        f.cache_items = names;
        f.group = Some(FieldGroup {
            base: self.chain[0],
            by: GroupBy::Items(of),
        });
    }

    /// Whether `name` in group field `field` over `below` is a group,
    /// not an item left on its own under its own name.
    fn is_group(&self, pivot: &PivotTable, field: usize, below: usize, name: &str) -> bool {
        let (over, under) = (
            pivot.level(&self.chain, field, &self.base_items),
            pivot.level(&self.chain, below, &self.base_items),
        );
        (0..over.len()).any(|b| over[b] == name && under[b] != name)
    }
}

impl Book {
    /// The chain of fields grouped by hand that `field` of `pivot` is in,
    /// with the base field's values as the cache lists them (or, for a
    /// table not yet saved, as the table and then the data have them).
    fn hand(&self, index: usize, pivot: &PivotTable, field: usize) -> Hand {
        let chain = pivot.hand_chain(field);
        let base = &pivot.fields[chain[0]];
        let mut base_items = if base.cache_items.is_empty() {
            base.items.clone()
        } else {
            base.cache_items.clone()
        };
        if base.cache_items.is_empty() {
            for value in self.pivot_field_values(index, chain[0]) {
                let text = super::pivots::item_text(Some(&value));
                if !base_items.contains(&text) {
                    base_items.push(text);
                }
            }
        }
        Hand { chain, base_items }
    }

    /// The field and item whose label the cell `at` of pivot table
    /// `index` holds, down the side or across the top; `None` for a
    /// heading, a total, a summary or an empty cell.
    pub fn pivot_label_at(&self, index: usize, at: CellRef) -> Option<(usize, String)> {
        self.pivot_labels_in(index, CellRange::single(at)).pop()
    }

    /// What each line and column of pivot table `index` sums. A table
    /// read from a file says what kind each line is, not what it sums:
    /// that is worked out as a refresh would, and nothing where a refresh
    /// would lay it out otherwise.
    pub(super) fn pivot_keys(&self, index: usize) -> Option<(Keys<'_>, Keys<'_>)> {
        let pivot = self.pivots.get(index)?;
        if pivot.line_keys.len() == pivot.lines.len()
            && pivot.column_keys.len() == pivot.columns.len()
        {
            return Some((
                Cow::Borrowed(&pivot.line_keys),
                Cow::Borrowed(&pivot.column_keys),
            ));
        }
        let worked = self.pivot_output(index).ok()?;
        (worked.range == pivot.range
            && worked.lines == pivot.lines
            && worked.columns == pivot.columns)
            .then_some((Cow::Owned(worked.line_keys), Cow::Owned(worked.column_keys)))
    }

    /// The items whose labels the cells of `range` hold in pivot table
    /// `index`, each with its field, in the order met and once each.
    pub fn pivot_labels_in(&self, index: usize, range: CellRange) -> Vec<(usize, String)> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let Some(within) = range.intersection(&pivot.range) else {
            return Vec::new();
        };
        let Some((lines, columns)) = self.pivot_keys(index) else {
            return Vec::new();
        };
        let mut labels: Vec<(usize, String)> = Vec::new();
        for row in within.start.row..=within.end.row {
            for col in within.start.col..=within.end.col {
                let at = CellRef::new(row, col);
                if self.get(pivot.sheet, at).is_some()
                    && let Some(label) = label_in(pivot, &lines, &columns, at)
                    && !labels.contains(&label)
                {
                    labels.push(label);
                }
            }
        }
        labels
    }

    /// Groups the items `picks` of pivot table `index`, each a field and
    /// one of its items, as Excel's Group Selection does with their
    /// labels selected. Items of a field nothing groups go into "Group1"
    /// in a new field above it, named for it ("City2"), where every
    /// other item is under its own name. Items of a field so grouped go
    /// into a further group of the field above ("Group2"), any group
    /// they were in coming apart first, the fields higher up left as they
    /// were. Items of the topmost field, groups among them, go into a
    /// group in a new field above that ("City3"). Fewer than two items
    /// cannot be grouped.
    pub fn group_pivot_items(
        &mut self,
        index: usize,
        picks: &[(usize, String)],
    ) -> Result<(), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        let (first, _) = picks.first().ok_or_else(|| CANNOT_GROUP.to_owned())?;
        if pivot.fields.get(*first).is_none() {
            return Err(CANNOT_GROUP.to_owned());
        }
        let hand = self.hand(index, pivot, *first);
        let base = hand.chain[0];
        let target = &pivot.fields[base];
        // A field with calculated items is not grouped here: Excel groups
        // it, the calculated items each a group of its own, which the
        // refresh does not work out (`docs/limitations.md`).
        if picks.iter().any(|(f, _)| !hand.chain.contains(f))
            || target.formula.is_some()
            || !target.database
            || target.group.is_some()
            || !target.calculated_items.is_empty()
        {
            return Err(CANNOT_GROUP.to_owned());
        }
        let levels: Vec<Vec<String>> = hand
            .chain
            .iter()
            .map(|f| pivot.level(&hand.chain, *f, &hand.base_items))
            .collect();
        let level = |f: usize| &levels[hand.chain.iter().position(|c| *c == f).unwrap_or(0)];
        // The base field's values the labels picked stand for.
        let picked_base: Vec<bool> = (0..hand.base_items.len())
            .map(|b| picks.iter().any(|(f, item)| level(*f)[b] == *item))
            .collect();
        // Excel puts the group in the field above the labels' (with labels
        // of several fields, the highest of them), any group of that field
        // holding an item picked coming apart, and leaves the fields above
        // it grouping each value as they did; labels of the topmost field
        // make a field above it. Labels that are each an item on its own
        // (holding only the item of its name under it) stand for those
        // items, a field lower. With labels of several fields, one such of
        // the highest, or a lower label whose item there holds values not
        // picked, Excel cannot group. Probed over COM across some 70
        // selections under two and three fields (`pivot-hand-levels*.xlsx`
        // from `make-pivot-hand-groups.ps1` keep three of them).
        let top_at = hand.chain.len() - 1;
        let place = |f: usize| hand.chain.iter().position(|c| *c == f).unwrap_or(0);
        let mut at = picks.iter().map(|(f, _)| place(*f)).max().unwrap_or(0);
        let one_field = picks.iter().all(|(f, _)| place(*f) == at);
        if at > 0 {
            let alone = picks
                .iter()
                .filter(|(f, _)| place(*f) == at)
                .map(|(f, item)| !hand.is_group(pivot, *f, hand.chain[at - 1], item))
                .collect::<Vec<bool>>();
            if one_field && alone.iter().all(|a| *a) {
                at -= 1;
            } else if !one_field && alone.iter().any(|a| *a) {
                return Err(CANNOT_GROUP.to_owned());
            }
        }
        let above = at == top_at;
        let below = hand.chain[at];
        let top = if above { below } else { hand.chain[at + 1] };
        // Each item of `below` holds values all picked or none.
        let split = {
            let at = level(below);
            (0..at.len())
                .any(|b| !picked_base[b] && (0..at.len()).any(|p| picked_base[p] && at[p] == at[b]))
        };
        if split {
            return Err(CANNOT_GROUP.to_owned());
        }
        let under = level(below).clone();
        let picked: Vec<String> = distinct_in(
            (0..under.len())
                .filter(|b| picked_base[*b])
                .map(|b| under[b].clone()),
            &hand.cache_order(pivot, below),
        );
        if picked.len() < 2 {
            return Err(CANNOT_GROUP.to_owned());
        }
        // Items that are a group already, and only they: Excel leaves the
        // table be, or with labels of several fields cannot group.
        if !above {
            let over = level(top);
            let same = (0..over.len()).find(|b| picked_base[*b]).is_some_and(|p| {
                hand.is_group(pivot, top, below, &over[p])
                    && (0..over.len()).all(|b| (over[b] == over[p]) == picked_base[b])
            });
            if same {
                return if one_field {
                    Ok(())
                } else {
                    Err(CANNOT_GROUP.to_owned())
                };
            }
        }
        let mut pivot = pivot.clone();
        // The groups name the values by where the cache lists them.
        pivot.fields[base].cache_items.clone_from(&hand.base_items);
        if above {
            let names = hand.cache_order(&pivot, top);
            let group = fresh_group(&names);
            let names: Vec<String> = names
                .into_iter()
                .filter(|n| !picked.contains(n))
                .chain(std::iter::once(group.clone()))
                .collect();
            let group_of: Vec<String> = under
                .iter()
                .map(|u| {
                    if picked.contains(u) {
                        group.clone()
                    } else {
                        u.clone()
                    }
                })
                .collect();
            let stem = pivot.fields[base].name.clone();
            let fresh = (2..)
                .map(|n| format!("{stem}{n}"))
                .find(|n| !pivot.fields.iter().any(|f| f.name.eq_ignore_ascii_case(n)))
                .unwrap_or_default();
            let at = pivot.fields.len();
            pivot.fields.push(PivotField {
                name: fresh,
                database: false,
                ..PivotField::default()
            });
            let mut hand = hand;
            hand.chain.push(at);
            hand.set_groups(&mut pivot, at, top, names, &group_of);
            for axis in [&mut pivot.rows, &mut pivot.cols] {
                if let Some(p) = axis.iter().position(|f| *f == top) {
                    axis.insert(p, at);
                }
            }
        } else {
            let over = level(top).clone();
            // A group one of the items is in comes apart, the items left
            // in it going back under their own names after the others.
            let apart: Vec<String> = pivot.fields[top]
                .cache_items
                .iter()
                .filter(|n| {
                    hand.is_group(&pivot, top, below, n)
                        && (0..over.len()).any(|b| over[b] == **n && picked.contains(&under[b]))
                })
                .cloned()
                .collect();
            let left = distinct_in(
                (0..over.len())
                    .filter(|b| apart.contains(&over[*b]) && !picked.contains(&under[*b]))
                    .map(|b| under[b].clone()),
                &hand.cache_order(&pivot, below),
            );
            let mut names: Vec<String> = pivot.fields[top]
                .cache_items
                .iter()
                .filter(|n| !apart.contains(n) && !picked.contains(n))
                .cloned()
                .chain(left)
                .collect();
            // Not the name of an item it takes in either (Excel's group of
            // City2's Group1 and Oslo in City3 is "Group2").
            let taken: Vec<String> = names.iter().chain(&picked).cloned().collect();
            let group = fresh_group(&taken);
            names.push(group.clone());
            let group_of: Vec<String> = (0..over.len())
                .map(|b| {
                    if picked.contains(&under[b]) {
                        group.clone()
                    } else if apart.contains(&over[b]) {
                        under[b].clone()
                    } else {
                        over[b].clone()
                    }
                })
                .collect();
            // A name given to a group that came apart is not the new
            // group's.
            let f = &mut pivot.fields[top];
            f.item_names
                .retain(|(i, _)| !apart.contains(i) && *i != group);
            f.hidden.retain(|i| !apart.contains(i) && *i != group);
            hand.set_groups(&mut pivot, top, below, names, &group_of);
        }
        self.arrange_pivot(index, |p| *p = pivot);
        Ok(())
    }

    /// Ungroups the items `picks` of pivot table `index`, each a field
    /// and one of its items, as Excel's Ungroup does with their labels
    /// selected. A group made by hand comes apart, its items going back
    /// under their own names, and the field goes with its last group. An
    /// item that is in a group takes every group of its field away, and
    /// so does a label of a field grouped by dates or in ranges. Labels
    /// that are in no group change nothing, as in Excel: `Ok(false)`.
    pub fn ungroup_pivot_items(
        &mut self,
        index: usize,
        picks: &[(usize, String)],
    ) -> Result<bool, String> {
        let mut pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?
            .clone();
        let mut changed = false;
        // Fields to take away whole, with every field grouping the same
        // values.
        let mut whole: Vec<usize> = Vec::new();
        for (field, item) in picks {
            if pivot.fields.get(*field).is_none() {
                continue;
            }
            let hand = self.hand(index, &pivot, *field);
            let place = hand.chain.iter().position(|f| f == field).unwrap_or(0);
            if place > 0 {
                // A group made by hand.
                let below = hand.chain[place - 1];
                if !hand.is_group(&pivot, *field, below, item) {
                    continue;
                }
                let over = pivot.level(&hand.chain, *field, &hand.base_items);
                let under = pivot.level(&hand.chain, below, &hand.base_items);
                let left = distinct_in(
                    (0..over.len())
                        .filter(|b| over[*b] == *item)
                        .map(|b| under[b].clone()),
                    &hand.cache_order(&pivot, below),
                );
                let names: Vec<String> = pivot.fields[*field]
                    .cache_items
                    .iter()
                    .filter(|n| *n != item)
                    .cloned()
                    .chain(left)
                    .collect();
                let group_of: Vec<String> = (0..over.len())
                    .map(|b| {
                        if over[b] == *item {
                            under[b].clone()
                        } else {
                            over[b].clone()
                        }
                    })
                    .collect();
                let f = &mut pivot.fields[*field];
                f.item_names.retain(|(i, _)| i != item);
                f.hidden.retain(|i| i != item);
                hand.set_groups(&mut pivot, *field, below, names, &group_of);
                changed = true;
            } else if let Some(above) = hand.chain.get(1) {
                // An item of the field the groups are of: in a group, it
                // takes them all.
                let over = pivot.level(&hand.chain, *above, &hand.base_items);
                let group = hand
                    .base_items
                    .iter()
                    .position(|b| b == item)
                    .map(|b| &over[b]);
                if group.is_some_and(|g| hand.is_group(&pivot, *above, *field, g)) {
                    whole.push(*above);
                }
            } else {
                // Grouped by dates or in ranges, itself or by others.
                let grouped = (0..pivot.fields.len()).rev().find(|f| {
                    pivot.fields[*f]
                        .group
                        .as_ref()
                        .is_some_and(|g| g.base == *field || *f == *field)
                });
                if let Some(grouped) = grouped {
                    whole.push(grouped);
                }
            }
        }
        // A field left with no group goes, the topmost first so that the
        // others keep their places meanwhile.
        if changed {
            let empty: Vec<usize> = (0..pivot.fields.len())
                .rev()
                .filter(|f| {
                    pivot.groups_by_hand(*f).is_some() && {
                        let hand = self.hand(index, &pivot, *f);
                        let place = hand.chain.iter().position(|c| c == f).unwrap_or(1);
                        let below = hand.chain[place - 1];
                        !pivot.fields[*f]
                            .cache_items
                            .iter()
                            .any(|n| hand.is_group(&pivot, *f, below, n))
                    }
                })
                .collect();
            for field in empty {
                let base = pivot.groups_by_hand(field).unwrap_or(field);
                remove_group_fields(&mut pivot, &[field], base);
            }
        }
        if changed {
            self.arrange_pivot(index, |p| *p = pivot);
            return Ok(true);
        }
        match whole.first() {
            Some(field) => self.ungroup_pivot_field(index, *field).map(|()| true),
            None => Ok(false),
        }
    }

    /// Shows item `item` of field `field` of pivot table `index` under
    /// the name `text`, as typing over its label does in Excel (the
    /// item's `n`); the item's own name takes the other away. A name
    /// another item of the field has or shows is refused.
    pub fn rename_pivot_item(
        &mut self,
        index: usize,
        field: usize,
        item: &str,
        text: &str,
    ) -> Result<(), String> {
        let target = self
            .pivots
            .get(index)
            .and_then(|p| p.fields.get(field))
            .ok_or_else(|| "There is no such field".to_owned())?;
        let text = text.trim();
        if text.is_empty() {
            return Err("Enter a name for the item".to_owned());
        }
        let taken = target
            .items
            .iter()
            .chain(&target.cache_items)
            .filter(|i| *i != item)
            .any(|i| {
                i.eq_ignore_ascii_case(text) || target.item_caption(i).eq_ignore_ascii_case(text)
            });
        if taken {
            return Err("Another item of the field already has that name".to_owned());
        }
        let item = item.to_owned();
        let name = text.to_owned();
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            f.item_names.retain(|(i, _)| *i != item);
            if name != item {
                f.item_names.push((item, name));
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SheetId;
    use crate::book::pivots::{Aggregate, DataField, PivotSource};

    // The data of Excel's hand-grouping fixtures (`pivot-hand-*.xlsx`).
    const ROWS: [(&str, &str, f64); 13] = [
        ("North", "Oslo", 120.),
        ("North", "Kiel", 80.),
        ("South", "Lyon", 95.),
        ("South", "Nice", 40.),
        ("North", "Riga", 150.),
        ("East", "Bern", 60.),
        ("East", "Lyon", 70.),
        ("South", "Nice", 110.),
        ("North", "Oslo", 30.),
        ("East", "Bern", 25.),
        ("South", "Lyon", 105.),
        ("North", "Kiel", 90.),
        ("East", "Riga", 45.),
    ];

    /// Sales by region and city on "Data" and a pivot table of them by
    /// city at A3 of "Pivot", the cities listed as Excel's cache lists
    /// them, in the order met.
    fn book() -> (Book, SheetId, usize) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        for (col, name) in ["Region", "City", "Amount"].iter().enumerate() {
            book.set_input(data, CellRef::new(0, col as u32), name)
                .unwrap();
        }
        for (i, (region, city, amount)) in ROWS.iter().enumerate() {
            let row = i as u32 + 1;
            book.set_input(data, CellRef::new(row, 0), region).unwrap();
            book.set_input(data, CellRef::new(row, 1), city).unwrap();
            book.set_input(data, CellRef::new(row, 2), &amount.to_string())
                .unwrap();
        }
        let field = |name: &str| PivotField {
            name: name.to_owned(),
            subtotal: true,
            ..PivotField::default()
        };
        let mut fields = ["Region", "City", "Amount"].map(field).to_vec();
        fields[1].cache_items = ["Oslo", "Kiel", "Lyon", "Nice", "Riga", "Bern"]
            .map(str::to_owned)
            .to_vec();
        // And shown A to Z, as Excel lists them in the table.
        fields[1].items = ["Bern", "Kiel", "Lyon", "Nice", "Oslo", "Riga"]
            .map(str::to_owned)
            .to_vec();
        let index = book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: Some("Data".to_owned()),
                range: Some(CellRange::new(at("A1"), at("C14"))),
                name: None,
            },
            fields,
            rows: vec![1],
            data: vec![DataField {
                field: 2,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                num_fmt: None,
                ..Default::default()
            }],
            ..PivotTable::new("Sales", sheet, at("A3"))
        });
        book.refresh_pivot(index).unwrap();
        (book, sheet, index)
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn picks(field: usize, items: &[&str]) -> Vec<(usize, String)> {
        items.iter().map(|i| (field, (*i).to_owned())).collect()
    }

    /// The labels and summaries of the table's body, a line each.
    fn body(book: &Book, index: usize) -> Vec<String> {
        let pivot = &book.pivot_tables()[index];
        let r = pivot.range;
        (r.start.row + 1..=r.end.row)
            .map(|row| {
                (r.start.col..=r.end.col)
                    .map(|col| {
                        book.display(pivot.sheet, CellRef::new(row, col))
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    /// A group field's names and the group of each of the base's values,
    /// as the cache's `groupItems` and `discretePr` have them.
    fn groups(book: &Book, index: usize, field: usize) -> (Vec<String>, Vec<usize>) {
        let f = &book.pivot_tables()[index].fields[field];
        let Some(FieldGroup {
            by: GroupBy::Items(of),
            ..
        }) = &f.group
        else {
            panic!("field {field} is not grouped by hand");
        };
        (f.cache_items.clone(), of.clone())
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn items_go_into_groups_of_a_field_above_theirs_as_excel_puts_them() {
        let (mut book, _, index) = book();
        // Excel's pivot-hand-one.xlsx.
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.refresh_pivot(index).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(
            (pivot.fields[3].name.as_str(), &pivot.rows),
            ("City2", &vec![3, 1])
        );
        assert!(!pivot.fields[3].database);
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Oslo", "Kiel", "Riga", "Bern", "Group1"]),
                vec![0, 1, 4, 4, 2, 3]
            )
        );
        assert_eq!(
            body(&book, index),
            [
                "Bern 85",
                "Bern 85",
                "Kiel 170",
                "Kiel 170",
                "Group1 420",
                "Lyon 270",
                "Nice 150",
                "Oslo 150",
                "Oslo 150",
                "Riga 195",
                "Riga 195",
                "Grand Total 1020"
            ]
        );
        // A second group goes in the same field (pivot-hand-two.xlsx).
        book.group_pivot_items(index, &picks(1, &["Oslo", "Bern"]))
            .unwrap();
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].fields.len(), 4);
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Kiel", "Riga", "Group1", "Group2"]),
                vec![3, 0, 2, 2, 1, 3]
            )
        );
        assert_eq!(
            body(&book, index),
            [
                "Group2 235",
                "Bern 85",
                "Oslo 150",
                "Kiel 170",
                "Kiel 170",
                "Group1 420",
                "Lyon 270",
                "Nice 150",
                "Riga 195",
                "Riga 195",
                "Grand Total 1020"
            ]
        );
        // A name typed over a group's label is the item's own, the
        // cache's staying, so the next group is the third
        // (pivot-hand-rename.xlsx, pivot-hand-third.xlsx).
        book.rename_pivot_item(index, 3, "Group1", "Coast").unwrap();
        book.group_pivot_items(index, &picks(1, &["Kiel", "Riga"]))
            .unwrap();
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Group1", "Group2", "Group3"]),
                vec![1, 2, 0, 0, 2, 1]
            )
        );
        assert_eq!(
            body(&book, index),
            [
                "Group2 235",
                "Bern 85",
                "Oslo 150",
                "Group3 365",
                "Kiel 170",
                "Riga 195",
                "Coast 420",
                "Lyon 270",
                "Nice 150",
                "Grand Total 1020"
            ]
        );
        // One item, or one group, is not grouped.
        assert_eq!(
            book.group_pivot_items(index, &picks(1, &["Kiel"])),
            Err(CANNOT_GROUP.to_owned())
        );
        assert_eq!(
            book.group_pivot_items(index, &picks(3, &["Group2"])),
            Err(CANNOT_GROUP.to_owned())
        );
    }

    #[test]
    fn an_item_of_a_group_grouped_elsewhere_takes_its_group_apart() {
        // Excel's three-item group, then one of it with an item outside.
        let (mut book, _, index) = book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice", "Kiel"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Oslo", "Riga", "Bern", "Group1"]),
                vec![0, 3, 3, 3, 1, 2]
            )
        );
        book.group_pivot_items(index, &picks(1, &["Nice", "Oslo"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Riga", "Bern", "Kiel", "Lyon", "Group1"]),
                vec![4, 2, 3, 4, 0, 1]
            )
        );
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            body(&book, index),
            [
                "Bern 85",
                "Bern 85",
                "Kiel 170",
                "Kiel 170",
                "Lyon 270",
                "Lyon 270",
                "Group1 300",
                "Nice 150",
                "Oslo 150",
                "Riga 195",
                "Riga 195",
                "Grand Total 1020"
            ]
        );
    }

    #[test]
    fn groups_are_grouped_again_in_a_field_above() {
        // Excel's pivot-hand-again.xlsx.
        let (mut book, _, index) = book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.group_pivot_items(index, &picks(1, &["Oslo", "Bern"]))
            .unwrap();
        book.group_pivot_items(index, &picks(3, &["Group1", "Group2"]))
            .unwrap();
        book.refresh_pivot(index).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(
            (pivot.fields[4].name.as_str(), &pivot.rows),
            ("City3", &vec![4, 3, 1])
        );
        assert_eq!(
            (pivot.hand_chain(3), pivot.hand_parent(1)),
            (vec![1, 3, 4], Some(3))
        );
        assert_eq!(
            (pivot.hand_parent(3), pivot.hand_parent(4)),
            (Some(4), None)
        );
        assert_eq!(
            groups(&book, index, 4),
            (names(&["Kiel", "Riga", "Group3"]), vec![2, 0, 2, 2, 1, 2])
        );
        assert_eq!(
            body(&book, index),
            [
                "Group3 655",
                "Group2 235",
                "Bern 85",
                "Oslo 150",
                "Group1 420",
                "Lyon 270",
                "Nice 150",
                "Kiel 170",
                "Kiel 170",
                "Kiel 170",
                "Riga 195",
                "Riga 195",
                "Riga 195",
                "Grand Total 1020"
            ]
        );
        // Ungrouping a group under it leaves the field above as it is,
        // the items its own (Excel's probe of the same).
        let mut inner = book.clone();
        inner
            .ungroup_pivot_items(index, &picks(3, &["Group1"]))
            .unwrap();
        assert_eq!(
            groups(&inner, index, 3),
            (
                names(&["Kiel", "Riga", "Group2", "Lyon", "Nice"]),
                vec![2, 0, 3, 4, 1, 2]
            )
        );
        assert_eq!(groups(&inner, index, 4), groups(&book, index, 4));
        // Ungrouping the one group above takes that field alone.
        book.ungroup_pivot_items(index, &picks(4, &["Group3"]))
            .unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!((pivot.fields.len(), &pivot.rows), (4, &vec![3, 1]));
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Kiel", "Riga", "Group1", "Group2"]),
                vec![3, 0, 2, 2, 1, 3]
            )
        );
        // A group with an item beside it, and then items of the field
        // under both: they go into a group of the field above theirs,
        // City3 left grouping each city as it did (Excel's probe of the
        // same).
        let (mut book, _, index) = self::book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.group_pivot_items(index, &picks(3, &["Group1", "Kiel"]))
            .unwrap();
        let city3 = (
            names(&["Oslo", "Riga", "Bern", "Group2"]),
            vec![0, 3, 3, 3, 1, 2],
        );
        assert_eq!(groups(&book, index, 4), city3);
        book.group_pivot_items(index, &picks(1, &["Oslo", "Riga"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Kiel", "Bern", "Group1", "Group2"]),
                vec![3, 0, 2, 2, 3, 1]
            )
        );
        assert_eq!(groups(&book, index, 4), city3);
    }

    #[test]
    fn under_three_fields_items_are_grouped_in_the_field_above_theirs() {
        // City2 with Group1 (Lyon, Nice), City3 with Group2 (Group1,
        // Kiel), as Excel 365 made them; what it did next with each
        // selection, read back from its files (`pivot-hand-levels*.xlsx`
        // and probes like them).
        let (mut setup, _, index) = book();
        setup
            .group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        setup
            .group_pivot_items(index, &picks(3, &["Group1", "Kiel"]))
            .unwrap();
        let city3 = groups(&setup, index, 4);
        // Cities go into a group of City2, a group one of them was in
        // coming apart; City3 groups each city as it did, Oslo on its own
        // and Kiel in Group2 though they share a group of City2 now.
        for (picked, city2) in [
            (
                &["Lyon", "Oslo"][..],
                (
                    names(&["Kiel", "Riga", "Bern", "Nice", "Group1"]),
                    vec![4, 0, 4, 3, 1, 2],
                ),
            ),
            (
                &["Kiel", "Oslo"],
                (
                    names(&["Riga", "Bern", "Group1", "Group2"]),
                    vec![3, 3, 2, 2, 0, 1],
                ),
            ),
            (
                &["Lyon", "Nice", "Kiel", "Oslo"],
                (names(&["Riga", "Bern", "Group1"]), vec![2, 2, 2, 2, 0, 1]),
            ),
        ] {
            let mut book = setup.clone();
            book.group_pivot_items(index, &picks(1, picked)).unwrap();
            assert_eq!(groups(&book, index, 3), city2, "{picked:?}");
            assert_eq!(groups(&book, index, 4), city3, "{picked:?}");
            book.refresh_pivot(index).unwrap();
        }
        // Group1 and Oslo of City2: Group2 comes apart, Kiel on its own,
        // and the new group is "Group2", not the name of Group1 it takes
        // in.
        let mut book = setup.clone();
        book.group_pivot_items(index, &picks(3, &["Group1", "Oslo"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 4),
            (
                names(&["Riga", "Bern", "Kiel", "Group2"]),
                vec![3, 2, 3, 3, 0, 1]
            )
        );
        // Labels each an item on its own stand for the items under them:
        // Kiel and Oslo of City2 are grouped in City2, and Oslo, Riga and
        // Bern of City3 in City3, not in a field above.
        let mut book = setup.clone();
        book.group_pivot_items(index, &picks(3, &["Kiel", "Oslo"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Riga", "Bern", "Group1", "Group2"]),
                vec![3, 3, 2, 2, 0, 1]
            )
        );
        let mut book = setup.clone();
        book.group_pivot_items(index, &picks(4, &["Oslo", "Riga", "Bern"]))
            .unwrap();
        assert_eq!(book.pivot_tables()[index].fields.len(), 5);
        assert_eq!(
            groups(&book, index, 4),
            (names(&["Group2", "Group1"]), vec![1, 0, 0, 0, 1, 1])
        );
        // Group2 and Oslo of City3 make City4.
        let mut book = setup.clone();
        book.group_pivot_items(index, &picks(4, &["Group2", "Oslo"]))
            .unwrap();
        assert_eq!(book.pivot_tables()[index].fields[5].name, "City4");
        // Lyon and Nice of City, Group1 and Kiel of City2: a group already,
        // the table left be.
        for (field, picked) in [(1, ["Lyon", "Nice"]), (3, ["Group1", "Kiel"])] {
            let mut book = setup.clone();
            book.group_pivot_items(index, &picks(field, &picked))
                .unwrap();
            assert_eq!(book.pivot_tables(), setup.pivot_tables());
        }
        // Labels of several fields where the highest is an item on its
        // own, or a lower one's item there holds others, or that are a
        // group already: Excel cannot.
        for picked in [
            vec![(1, "Kiel".to_owned()), (3, "Oslo".to_owned())],
            vec![(3, "Kiel".to_owned()), (4, "Oslo".to_owned())],
            vec![(1, "Kiel".to_owned()), (3, "Group1".to_owned())],
        ] {
            let mut book = setup.clone();
            assert_eq!(
                book.group_pivot_items(index, &picked),
                Err(CANNOT_GROUP.to_owned()),
                "{picked:?}"
            );
            assert_eq!(book.pivot_tables(), setup.pivot_tables());
        }
        // Oslo of City and Group1 of City2 where Oslo is in a group of
        // City2 with Bern: Excel cannot.
        let (mut book, _, index) = self::book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.group_pivot_items(index, &picks(1, &["Oslo", "Bern"]))
            .unwrap();
        let before = book.pivot_tables().to_vec();
        assert_eq!(
            book.group_pivot_items(index, &[(1, "Oslo".to_owned()), (3, "Group1".to_owned())]),
            Err(CANNOT_GROUP.to_owned())
        );
        assert_eq!(book.pivot_tables(), &before[..]);
        // Under two fields too: Oslo and Bern of City2, each on its own,
        // go into a group of City2 (Excel's probe of the same).
        let (mut book, _, index) = self::book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.group_pivot_items(index, &picks(3, &["Oslo", "Bern"]))
            .unwrap();
        assert_eq!(book.pivot_tables()[index].fields.len(), 4);
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Kiel", "Riga", "Group1", "Group2"]),
                vec![3, 0, 2, 2, 1, 3]
            )
        );
    }

    #[test]
    fn a_field_with_calculated_items_is_not_grouped() {
        // Excel groups it, "Both" a group of its own in City2; the
        // refresh would sum the calculated item under every group.
        let (mut book, _, index) = book();
        book.add_calculated_item(index, 1, "Both", "=Oslo+Kiel")
            .unwrap();
        let before = book.pivot_tables()[index].clone();
        assert_eq!(
            book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"])),
            Err(CANNOT_GROUP.to_owned())
        );
        assert_eq!(book.pivot_tables()[index], before);
    }

    #[test]
    fn a_group_ungrouped_gives_its_items_back_and_the_last_takes_the_field() {
        let (mut book, _, index) = book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.group_pivot_items(index, &picks(1, &["Oslo", "Bern"]))
            .unwrap();
        let two = book.clone();
        // Excel's pivot-hand-ungroup.xlsx.
        book.ungroup_pivot_items(index, &picks(3, &["Group1"]))
            .unwrap();
        assert_eq!(
            groups(&book, index, 3),
            (
                names(&["Kiel", "Riga", "Group2", "Lyon", "Nice"]),
                vec![2, 0, 3, 4, 1, 2]
            )
        );
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            body(&book, index),
            [
                "Group2 235",
                "Bern 85",
                "Oslo 150",
                "Kiel 170",
                "Kiel 170",
                "Lyon 270",
                "Lyon 270",
                "Nice 150",
                "Nice 150",
                "Riga 195",
                "Riga 195",
                "Grand Total 1020"
            ]
        );
        // An item on its own is in no group, nor is one of the field
        // under that no group holds: nothing changes, as in Excel.
        let before = book.pivot_tables()[index].clone();
        assert_eq!(
            book.ungroup_pivot_items(index, &picks(3, &["Kiel"])),
            Ok(false)
        );
        assert_eq!(
            book.ungroup_pivot_items(index, &picks(1, &["Kiel"])),
            Ok(false)
        );
        assert_eq!(book.pivot_tables()[index], before);
        // The last group takes the field (pivot-hand-ungroup-all.xlsx).
        book.ungroup_pivot_items(index, &picks(3, &["Group2"]))
            .unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!((pivot.fields.len(), &pivot.rows), (3, &vec![1]));
        book.refresh_pivot(index).unwrap();
        assert_eq!(body(&book, index).len(), 7);
        // Both at once (pivot-hand-field.xlsx), and an item that is in a
        // group, which takes every group as Excel does.
        for picked in [picks(3, &["Group1", "Group2"]), picks(1, &["Lyon"])] {
            let mut book = two.clone();
            book.ungroup_pivot_items(index, &picked).unwrap();
            let pivot = &book.pivot_tables()[index];
            assert_eq!((pivot.fields.len(), &pivot.rows), (3, &vec![1]));
        }
    }

    #[test]
    fn a_label_says_which_item_it_is_and_takes_a_name_typed_over_it() {
        let (mut book, sheet, index) = book();
        book.group_pivot_items(index, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        book.refresh_pivot(index).unwrap();
        // Row Labels, Bern, Bern, Kiel, Kiel, Group1, Lyon, Nice…
        assert_eq!(book.pivot_label_at(index, at("A3")), None);
        assert_eq!(
            book.pivot_label_at(index, at("A4")),
            Some((3, "Bern".to_owned()))
        );
        assert_eq!(
            book.pivot_label_at(index, at("A5")),
            Some((1, "Bern".to_owned()))
        );
        assert_eq!(
            book.pivot_label_at(index, at("A8")),
            Some((3, "Group1".to_owned()))
        );
        assert_eq!(
            book.pivot_label_at(index, at("A10")),
            Some((1, "Nice".to_owned()))
        );
        assert_eq!(book.pivot_label_at(index, at("B8")), None);
        assert_eq!(book.pivot_label_at(index, at("A15")), None);
        book.rename_pivot_item(index, 3, "Group1", "Coast").unwrap();
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.display(sheet, at("A8")).unwrap(), "Coast");
        assert_eq!(
            book.pivot_label_at(index, at("A8")),
            Some((3, "Group1".to_owned()))
        );
        assert_eq!(
            book.pivot_tables()[index].fields[3].item_names,
            [("Group1".to_owned(), "Coast".to_owned())]
        );
        // Not a name another item has or shows, nor none.
        assert!(book.rename_pivot_item(index, 3, "Kiel", "coast").is_err());
        assert!(book.rename_pivot_item(index, 3, "Group1", "Kiel").is_err());
        assert!(book.rename_pivot_item(index, 3, "Group1", " ").is_err());
        // Its own name again takes the other away.
        book.rename_pivot_item(index, 3, "Group1", "Group1")
            .unwrap();
        assert!(book.pivot_tables()[index].fields[3].item_names.is_empty());
        // Across the top.
        book.arrange_pivot(index, |p| {
            p.cols = std::mem::take(&mut p.rows);
            p.rows = vec![0];
        });
        book.refresh_pivot(index).unwrap();
        // Bern under Bern in B4:B5, its total in C4.
        assert_eq!(
            book.pivot_label_at(index, at("B4")),
            Some((3, "Bern".to_owned()))
        );
        assert_eq!(
            book.pivot_label_at(index, at("B5")),
            Some((1, "Bern".to_owned()))
        );
        assert_eq!(book.pivot_label_at(index, at("C4")), None);
        assert_eq!(
            book.pivot_label_at(index, at("A6")),
            Some((0, "East".to_owned()))
        );
    }
}
