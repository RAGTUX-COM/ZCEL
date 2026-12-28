//! A set of a sheet's rows or columns, held as the runs of neighbours in
//! it: a sheet with all but its first rows hidden has a million lines in
//! one run.

use std::collections::BTreeMap;
use std::ops::{Bound, RangeBounds};

/// A set of rows or columns, by zero-based index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineSet {
    /// The first line of each run and its last. Runs neither overlap nor
    /// touch.
    runs: BTreeMap<u32, u32>,
}

impl LineSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// How many lines are in the set.
    pub fn len(&self) -> usize {
        self.count_in(..)
    }

    /// The first and last line of the run `line` is in.
    pub fn run_at(&self, line: u32) -> Option<(u32, u32)> {
        let (first, last) = self.runs.range(..=line).next_back()?;
        (*last >= line).then_some((*first, *last))
    }

    /// The runs of neighbouring lines, in order, each its first and last.
    pub fn runs(&self) -> impl DoubleEndedIterator<Item = (u32, u32)> + '_ {
        self.runs.iter().map(|(first, last)| (*first, *last))
    }

    pub fn contains(&self, line: &u32) -> bool {
        self.run_at(*line).is_some()
    }

    /// Whether every line of `lines` is in the set.
    pub fn contains_all(&self, lines: impl RangeBounds<u32>) -> bool {
        let Some((from, to)) = ends(lines) else {
            return true;
        };
        self.run_at(from).is_some_and(|(_, last)| last >= to)
    }

    /// Adds `line`; `false` when it was there.
    pub fn insert(&mut self, line: u32) -> bool {
        let new = !self.contains(&line);
        if new {
            self.insert_run(line, line);
        }
        new
    }

    /// Adds the lines from `first` to `last`.
    pub fn insert_run(&mut self, first: u32, last: u32) {
        if first > last {
            return;
        }
        let (mut first, mut last) = (first, last);
        // Runs that overlap this one or touch it become part of it.
        while let Some((&from, &to)) = self.runs.range(..=last.saturating_add(1)).next_back()
            && to >= first.saturating_sub(1)
        {
            self.runs.remove(&from);
            first = first.min(from);
            last = last.max(to);
        }
        self.runs.insert(first, last);
    }

    /// Takes `line` out; `false` when it was not there.
    pub fn remove(&mut self, line: &u32) -> bool {
        let there = self.contains(line);
        if there {
            self.remove_all(*line..=*line);
        }
        there
    }

    /// Takes out every line of `lines`.
    pub fn remove_all(&mut self, lines: impl RangeBounds<u32>) {
        let Some((from, to)) = ends(lines) else {
            return;
        };
        while let Some((&first, &last)) = self.runs.range(..=to).next_back()
            && last >= from
        {
            self.runs.remove(&first);
            if last > to {
                self.runs.insert(to + 1, last);
            }
            if first < from {
                self.runs.insert(first, from - 1);
            }
        }
    }

    /// How many of `lines` are in the set.
    pub fn count_in(&self, lines: impl RangeBounds<u32>) -> usize {
        self.parts(lines)
            .map(|(first, last)| (last - first) as usize + 1)
            .sum()
    }

    /// The first and the last line from `first` to `last` that are not in
    /// the set, going by its runs; `None` when all of them are in it.
    pub(crate) fn ends_outside(&self, first: u32, last: u32) -> Option<(u32, u32)> {
        let from = self
            .run_at(first)
            .map_or(Some(first), |(_, l)| l.checked_add(1));
        let to = self
            .run_at(last)
            .map_or(Some(last), |(f, _)| f.checked_sub(1));
        from.zip(to).filter(|(from, to)| from <= to)
    }

    /// The lines of the set among `lines`, in order.
    pub fn range(&self, lines: impl RangeBounds<u32>) -> impl DoubleEndedIterator<Item = u32> + '_ {
        self.parts(lines).flat_map(|(first, last)| first..=last)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        self.range(..)
    }

    /// The parts of the runs that lie in `lines`.
    fn parts(
        &self,
        lines: impl RangeBounds<u32>,
    ) -> impl DoubleEndedIterator<Item = (u32, u32)> + '_ {
        let (from, to) = ends(lines).unwrap_or((1, 0));
        let start = self.run_at(from).map_or(from, |(first, _)| first);
        let runs = (from <= to).then(|| self.runs.range(start..=to));
        runs.into_iter()
            .flatten()
            .map(move |(first, last)| ((*first).max(from), (*last).min(to)))
    }
}

/// The first and last line of a range; `None` for an empty one.
fn ends(lines: impl RangeBounds<u32>) -> Option<(u32, u32)> {
    let from = match lines.start_bound() {
        Bound::Included(line) => *line,
        Bound::Excluded(line) => line.checked_add(1)?,
        Bound::Unbounded => 0,
    };
    let to = match lines.end_bound() {
        Bound::Included(line) => *line,
        Bound::Excluded(line) => line.checked_sub(1)?,
        Bound::Unbounded => u32::MAX,
    };
    (from <= to).then_some((from, to))
}

impl Extend<u32> for LineSet {
    fn extend<I: IntoIterator<Item = u32>>(&mut self, lines: I) {
        // Lines that follow each other are added as one run.
        let mut run: Option<(u32, u32)> = None;
        for line in lines {
            match &mut run {
                Some((_, last)) if last.checked_add(1) == Some(line) => *last = line,
                _ => {
                    if let Some((first, last)) = run.replace((line, line)) {
                        self.insert_run(first, last);
                    }
                }
            }
        }
        if let Some((first, last)) = run {
            self.insert_run(first, last);
        }
    }
}

impl FromIterator<u32> for LineSet {
    fn from_iter<I: IntoIterator<Item = u32>>(lines: I) -> Self {
        let mut out = Self::new();
        out.extend(lines);
        out
    }
}

impl<const N: usize> From<[u32; N]> for LineSet {
    fn from(lines: [u32; N]) -> Self {
        lines.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::book::spatial::tests::Rng;

    /// It does what a set of single lines does.
    #[test]
    fn it_is_the_set_of_its_lines() {
        let mut rng = Rng::new(7);
        for _ in 0..200 {
            let (mut runs, mut single) = (LineSet::new(), BTreeSet::new());
            for _ in 0..40 {
                let line = rng.below(30);
                let to = line + rng.below(6);
                match rng.below(5) {
                    0 => assert_eq!(runs.insert(line), single.insert(line)),
                    1 => assert_eq!(runs.remove(&line), single.remove(&line)),
                    2 => {
                        runs.insert_run(line, to);
                        single.extend(line..=to);
                    }
                    3 => {
                        runs.remove_all(line..to);
                        single.retain(|l| !(line..to).contains(l));
                    }
                    _ => {
                        let mixed = [to, line, line + 1, to + 3];
                        runs.extend(mixed);
                        single.extend(mixed);
                    }
                }
                assert!(runs.iter().eq(single.iter().copied()));
                assert!(runs.iter().rev().eq(single.iter().rev().copied()));
                assert_eq!(runs.len(), single.len());
                let part: Vec<u32> = single.range(line..=to).copied().collect();
                assert_eq!(runs.range(line..=to).collect::<Vec<_>>(), part);
                assert_eq!(runs.count_in(line..=to), part.len());
                assert_eq!(
                    runs.contains_all(line..=to),
                    part.len() as u32 == to - line + 1
                );
                let outside = |l: &u32| !single.contains(l);
                assert_eq!(
                    runs.ends_outside(line, to),
                    (line..=to).find(outside).zip((line..=to).rfind(outside))
                );
                assert_eq!(runs.contains(&line), single.contains(&line));
                // Equal sets are held alike.
                assert_eq!(runs, single.iter().copied().collect());
            }
        }
    }

    #[test]
    fn a_long_run_is_held_as_one() {
        let mut set: LineSet = (4..1_048_576).collect();
        assert_eq!(set.runs().collect::<Vec<_>>(), [(4, 1_048_575)]);
        set.remove(&9);
        assert_eq!(set.runs().count(), 2);
        assert_eq!(set.len(), 1_048_571);
        set.insert(9);
        assert_eq!(set.runs().count(), 1);
        set.insert(u32::MAX);
        set.remove_all(..);
        assert!(set.is_empty());
        assert_eq!(set.range(5..5).count(), 0);
    }
}
