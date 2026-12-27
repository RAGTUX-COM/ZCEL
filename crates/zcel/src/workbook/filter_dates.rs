//! The tree of dates in the AutoFilter's list: Excel groups a column's
//! dates by year, month, day, hour, minute and second, later years first,
//! each with a box that ticks all the dates in it.

use std::ops::Range;

use zcel_core::DateGroup;

/// Whether what a box stands for is ticked: all of it, none or some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tick {
    On,
    Off,
    Some,
}

impl Tick {
    /// The box over boxes that are ticked or not.
    pub(super) fn of(ticks: impl IntoIterator<Item = bool>) -> Self {
        let (mut on, mut off) = (false, false);
        for tick in ticks {
            *(if tick { &mut on } else { &mut off }) = true;
        }
        match (on, off) {
            (true, true) => Self::Some,
            (false, true) => Self::Off,
            _ => Self::On,
        }
    }
}

/// A year, or a month and so on in it.
#[derive(Debug, Clone)]
struct Node {
    group: DateGroup,
    /// Its dates, by place in [`DateTree::dates`].
    dates: Range<usize>,
    open: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct DateTree {
    /// The column's dates to the second, each with its tick.
    dates: Vec<(DateGroup, bool)>,
    /// Each group before the groups in it.
    nodes: Vec<Node>,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl DateTree {
    /// The tree over `dates`, as `Book::filter_list_in` gives them, closed.
    pub(super) fn new(dates: Vec<(DateGroup, bool)>) -> Self {
        let mut nodes: Vec<Node> = Vec::new();
        // The open path's nodes, the year's first.
        let mut path: Vec<usize> = Vec::new();
        for (i, (date, _)) in dates.iter().enumerate() {
            let same = path
                .iter()
                .take_while(|n| nodes[**n].group.contains(date))
                .count();
            path.truncate(same);
            for level in same..=date.level() {
                path.push(nodes.len());
                nodes.push(Node {
                    group: date.up_to(level),
                    dates: i..i,
                    open: false,
                });
            }
            for n in &path {
                nodes[*n].dates.end = i + 1;
            }
        }
        Self { dates, nodes }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.dates.is_empty()
    }

    /// Whether a search for `needle`, in lower case, finds the date: in its
    /// year, its month's name or its day.
    fn found(date: &DateGroup, needle: &str) -> bool {
        needle.is_empty()
            || (0..=2).any(|level| label(&date.up_to(level)).to_lowercase().contains(needle))
    }

    /// The nodes to list: those under open ones, and with something
    /// searched for those holding a date it finds.
    pub(super) fn shown(&self, needle: &str) -> Vec<usize> {
        let mut shown = Vec::new();
        // The level under which a closed node hides all.
        let mut closed: Option<usize> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            let level = node.group.level();
            if closed.is_some_and(|c| level > c) {
                continue;
            }
            closed = None;
            let finds = |date: &(DateGroup, bool)| Self::found(&date.0, needle);
            if !self.dates[node.dates.clone()].iter().any(finds) {
                closed = Some(level);
                continue;
            }
            shown.push(i);
            if !node.open {
                closed = Some(level);
            }
        }
        shown
    }

    /// The ticks of the dates a search for `needle` finds.
    pub(super) fn ticks<'a>(&'a self, needle: &'a str) -> impl Iterator<Item = bool> + 'a {
        self.dates
            .iter()
            .filter(move |(d, _)| Self::found(d, needle))
            .map(|(_, on)| *on)
    }

    pub(super) fn set_all(&mut self, needle: &str, on: bool) {
        for (date, tick) in &mut self.dates {
            if Self::found(date, needle) {
                *tick = on;
            }
        }
    }

    pub(super) fn tick(&self, node: usize) -> Tick {
        Tick::of(
            self.dates[self.nodes[node].dates.clone()]
                .iter()
                .map(|d| d.1),
        )
    }

    /// Ticks all of a node, or clears it when it is ticked.
    pub(super) fn toggle(&mut self, node: usize) {
        let on = self.tick(node) != Tick::On;
        for (_, tick) in &mut self.dates[self.nodes[node].dates.clone()] {
            *tick = on;
        }
    }

    pub(super) fn level(&self, node: usize) -> usize {
        self.nodes[node].group.level()
    }

    /// Whether the node is open; `None` for one with nothing in it.
    pub(super) fn is_open(&self, node: usize) -> Option<bool> {
        let node = &self.nodes[node];
        (node.group.level() + 1 < DateGroup::LEVELS.len()).then_some(node.open)
    }

    pub(super) fn set_open(&mut self, node: usize, open: bool) {
        self.nodes[node].open = open;
    }

    /// The node `node` is in.
    pub(super) fn parent(&self, node: usize) -> Option<usize> {
        let level = self.level(node);
        (0..node).rev().find(|n| self.level(*n) < level)
    }

    pub(super) fn label(&self, node: usize) -> String {
        label(&self.nodes[node].group)
    }

    /// The groups the ticks make, each as wide as it can be.
    pub(super) fn ticked(&self) -> Vec<DateGroup> {
        let mut groups: Vec<DateGroup> = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let covered = groups.last().is_some_and(|g| g.contains(&node.group));
            if !covered && self.tick(i) == Tick::On {
                groups.push(node.group.clone());
            }
        }
        groups
    }
}

/// A group as Excel's tree names it: `2024`, `February`, `02`, `06`, `:30`.
fn label(group: &DateGroup) -> String {
    match (group.level(), group.within().last()) {
        (1, Some(month)) => MONTHS
            .get((*month as usize).wrapping_sub(1))
            .map_or_else(|| month.to_string(), |m| (*m).to_owned()),
        (2 | 3, Some(n)) => format!("{n:02}"),
        (_, Some(n)) => format!(":{n:02}"),
        (_, None) => group.year.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> DateTree {
        let date = |year, month, day, hour, minute| {
            (
                DateGroup::new(year, vec![month, day, hour, minute, 0]),
                true,
            )
        };
        DateTree::new(vec![
            date(2025, 1, 1, 0, 0),
            date(2024, 1, 1, 0, 0),
            date(2024, 1, 2, 6, 0),
            date(2024, 1, 2, 12, 30),
            date(2024, 2, 29, 0, 0),
        ])
    }

    fn labels(tree: &DateTree, needle: &str) -> Vec<String> {
        let shown = tree.shown(needle);
        shown.into_iter().map(|n| tree.label(n)).collect()
    }

    #[test]
    fn the_tree_opens_as_excels() {
        let mut t = tree();
        assert_eq!(labels(&t, ""), ["2025", "2024"]);
        let open = |t: &mut DateTree, at: usize| {
            let node = t.shown("")[at];
            assert_eq!(t.is_open(node), Some(false));
            t.set_open(node, true);
        };
        open(&mut t, 1);
        assert_eq!(labels(&t, ""), ["2025", "2024", "January", "February"]);
        open(&mut t, 2);
        open(&mut t, 4);
        open(&mut t, 6);
        open(&mut t, 7);
        assert_eq!(
            labels(&t, ""),
            [
                "2025", "2024", "January", "01", "02", "06", "12", ":30", ":00", "February"
            ]
        );
        let shown = t.shown("");
        assert_eq!(t.is_open(shown[8]), None, "a second holds nothing");
        assert_eq!(t.parent(shown[4]), Some(shown[2]));
        assert_eq!(t.parent(shown[1]), None);
        // A search leaves the years and months that hold what it finds.
        assert_eq!(labels(&t, "febr"), ["2024", "February"]);
        assert!(labels(&t, "march").is_empty());
    }

    #[test]
    fn ticks_make_the_widest_groups() {
        let mut t = tree();
        let year = |y| DateGroup::new(y, vec![]);
        assert_eq!(t.ticked(), [year(2025), year(2024)]);
        t.set_open(t.shown("")[1], true);
        let february = t.shown("")[3];
        t.toggle(february);
        assert_eq!(t.tick(february), Tick::Off);
        assert_eq!(t.tick(t.shown("")[1]), Tick::Some);
        assert_eq!(t.ticked(), [year(2025), DateGroup::new(2024, vec![1])]);
        // A box ticked in part is ticked whole by a press, then cleared.
        t.toggle(t.shown("")[1]);
        assert_eq!(t.ticked(), [year(2025), year(2024)]);
        t.toggle(t.shown("")[1]);
        assert_eq!(t.ticked(), [year(2025)]);
        t.set_all("", false);
        assert!(t.ticked().is_empty() && t.ticks("").all(|on| !on));
    }
}
