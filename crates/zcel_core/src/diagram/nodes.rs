//! What is done to a single shape of a diagram, or to the line it stands
//! for: another beside, above or under it, a level up or down, before or
//! after its neighbour, taken out. Each makes another [`Outline`], which
//! the diagram is then laid out by. What each does to the lines under the
//! one it is about was read from Excel.

use std::ops::Range;

use super::{Entry, Outline};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeEdit {
    /// A new line at its level, after all that is under it.
    AddAfter,
    /// A new line at its level, before it.
    AddBefore,
    /// A new line in its place, with it under that.
    AddAbove,
    /// A new line under it, after those there.
    AddBelow,
    /// A level higher, with all that is under it.
    Promote,
    /// A level lower, under what was before it. What was under it is then
    /// beside it.
    Demote,
    /// Before what is before it at its level.
    MoveUp,
    /// After what is after it.
    MoveDown,
    /// Out of the diagram. The first line under it goes a level higher,
    /// with what is under that; the others stay at theirs.
    Remove,
}

impl NodeEdit {
    pub const ALL: [Self; 9] = [
        Self::AddAfter,
        Self::AddBefore,
        Self::AddAbove,
        Self::AddBelow,
        Self::Promote,
        Self::Demote,
        Self::MoveUp,
        Self::MoveDown,
        Self::Remove,
    ];

    /// Whether it makes a line that is not there yet.
    pub fn adds(self) -> bool {
        matches!(
            self,
            Self::AddAfter | Self::AddBefore | Self::AddAbove | Self::AddBelow
        )
    }
}

/// A line and all that is under it.
fn branch(outline: &Outline, at: usize) -> Range<usize> {
    let level = outline[at].level;
    let under = outline[at + 1..].iter().take_while(|e| e.level > level);
    at..at + 1 + under.count()
}

/// The line before `at` at its level under the same one.
fn before(outline: &Outline, at: usize) -> Option<usize> {
    let level = outline[at].level;
    let above = outline[..at].iter().rposition(|e| e.level <= level)?;
    (outline[above].level == level).then_some(above)
}

/// The line after `at` at its level under the same one.
fn after(outline: &Outline, at: usize) -> Option<usize> {
    let next = branch(outline, at).end;
    let is_beside = |e: &Entry| e.level == outline[at].level;
    outline.get(next).is_some_and(is_beside).then_some(next)
}

/// `outline` with `edit` done to its line `at`, and where the line is that
/// is then in hand: the new one, or the one that was. `None` where there is
/// nothing to do, as for the first line that cannot go further up.
pub fn edited(outline: &Outline, at: usize, edit: NodeEdit) -> Option<(Outline, usize)> {
    let level = outline.get(at)?.level;
    let own = branch(outline, at);
    let mut out = outline.clone();
    let new = |level: usize| Entry {
        level,
        ..Entry::default()
    };
    let now = match edit {
        NodeEdit::AddAfter => {
            out.insert(own.end, new(level));
            own.end
        }
        NodeEdit::AddBefore => {
            out.insert(at, new(level));
            at
        }
        NodeEdit::AddAbove => {
            out[own].iter_mut().for_each(|e| e.level += 1);
            out.insert(at, new(level));
            at
        }
        NodeEdit::AddBelow => {
            out.insert(own.end, new(level + 1));
            own.end
        }
        NodeEdit::Promote => {
            if level == 0 {
                return None;
            }
            out[own].iter_mut().for_each(|e| e.level -= 1);
            at
        }
        NodeEdit::Demote => {
            before(outline, at)?;
            out[at].level += 1;
            at
        }
        NodeEdit::MoveUp => {
            let to = before(outline, at)?;
            let moved = own.len();
            out[to..own.end].rotate_right(moved);
            to
        }
        NodeEdit::MoveDown => {
            let next = branch(outline, after(outline, at)?);
            out[at..next.end].rotate_left(own.len());
            at + next.len()
        }
        NodeEdit::Remove => {
            if at + 1 < own.end {
                let first = branch(outline, at + 1);
                out[first].iter_mut().for_each(|e| e.level -= 1);
            }
            out.remove(at);
            at.min(out.len().saturating_sub(1))
        }
    };
    Some((out, now))
}

/// `outline` with a new line, where none is chosen to put it by, and where
/// that is: at the end, or in a hierarchy the last under the first line, as
/// it has one at its top.
pub fn added_to(outline: &Outline, is_hierarchy: bool) -> (Outline, usize) {
    if is_hierarchy && let Some(made) = edited(outline, 0, NodeEdit::AddBelow) {
        return made;
    }
    let mut out = outline.clone();
    out.push(Entry::default());
    let at = out.len() - 1;
    (out, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines written as Excel's text pane has them, a dot for each level
    /// and `_` for a new one.
    fn lines(written: &str) -> Outline {
        let line = |word: &str| {
            let text = word.trim_start_matches('.');
            Entry {
                id: (text != "_").then(|| text.to_owned()),
                level: word.len() - text.len(),
                text: text.replace('_', ""),
                assistant: false,
            }
        };
        written.split(' ').map(line).collect()
    }

    fn written(outline: &Outline) -> String {
        let word = |e: &Entry| {
            let text = if e.id.is_some() { &*e.text } else { "_" };
            ".".repeat(e.level) + text
        };
        outline.iter().map(word).collect::<Vec<_>>().join(" ")
    }

    fn done(to: &str, name: &str, edit: NodeEdit) -> Option<(String, String)> {
        let outline = lines(to);
        let at = outline.iter().position(|e| e.text == name).unwrap();
        let (new, now) = edited(&outline, at, edit)?;
        // What comes of it can be: no line is two levels below the last.
        assert_eq!(super::super::levelled(new.clone()), new, "{to} {edit:?}");
        let word = written(&vec![new[now].clone()]);
        Some((written(&new), word.trim_start_matches('.').to_owned()))
    }

    #[test]
    fn each_edit_does_what_excel_does() {
        const TREE: &str = "1 .2 ..3 ..4 .5 ..6";
        for (to, name, edit, want, hand) in [
            (TREE, "2", NodeEdit::AddAfter, "1 .2 ..3 ..4 ._ .5 ..6", "_"),
            (
                TREE,
                "5",
                NodeEdit::AddBefore,
                "1 .2 ..3 ..4 ._ .5 ..6",
                "_",
            ),
            (
                TREE,
                "2",
                NodeEdit::AddAbove,
                "1 ._ ..2 ...3 ...4 .5 ..6",
                "_",
            ),
            (
                TREE,
                "2",
                NodeEdit::AddBelow,
                "1 .2 ..3 ..4 .._ .5 ..6",
                "_",
            ),
            (TREE, "2", NodeEdit::Promote, "1 2 .3 .4 .5 ..6", "2"),
            (TREE, "5", NodeEdit::Demote, "1 .2 ..3 ..4 ..5 ..6", "5"),
            (TREE, "5", NodeEdit::MoveUp, "1 .5 ..6 .2 ..3 ..4", "5"),
            (TREE, "2", NodeEdit::MoveDown, "1 .5 ..6 .2 ..3 ..4", "2"),
            (TREE, "3", NodeEdit::MoveDown, "1 .2 ..4 ..3 .5 ..6", "3"),
            (TREE, "1", NodeEdit::Remove, "2 .3 .4 .5 ..6", "2"),
            (TREE, "6", NodeEdit::Remove, "1 .2 ..3 ..4 .5", "5"),
            ("1 2 3", "3", NodeEdit::Demote, "1 2 .3", "3"),
        ] {
            let done = done(to, name, edit);
            let want = (want.to_owned(), hand.to_owned());
            assert_eq!(done, Some(want), "{edit:?} of {name}");
        }
    }

    #[test]
    fn what_has_no_neighbour_that_way_stays() {
        const TREE: &str = "1 .2 ..3 .4";
        for (name, edit) in [
            ("1", NodeEdit::Promote),
            ("1", NodeEdit::Demote),
            ("2", NodeEdit::Demote),
            ("2", NodeEdit::MoveUp),
            ("3", NodeEdit::MoveDown),
            ("4", NodeEdit::MoveDown),
        ] {
            assert_eq!(done(TREE, name, edit), None, "{edit:?} of {name}");
        }
        assert_eq!(edited(&lines("1"), 1, NodeEdit::AddAfter), None);
        // The only line taken out leaves none, for the caller to refuse.
        assert_eq!(edited(&lines("1"), 0, NodeEdit::Remove).unwrap().0, []);
    }

    #[test]
    fn a_line_added_to_the_whole_goes_last_or_under_the_top() {
        let added = |to: &str, is_hierarchy| {
            let (new, at) = added_to(&lines(to), is_hierarchy);
            assert!(new[at].id.is_none());
            written(&new)
        };
        assert_eq!(added("1 .2 3", false), "1 .2 3 _");
        assert_eq!(added("1 .2 ..3 .4", true), "1 .2 ..3 .4 ._");
        assert_eq!(added("1 .2 3", true), "1 .2 ._ 3");
    }
}
