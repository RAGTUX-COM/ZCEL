//! The shape of the selected diagram that is selected, known by the line it
//! stands for. A click picks it, the arrow keys walk from one to the next,
//! Esc steps out to the whole diagram and Delete takes it out. What is done
//! to it, or by it, is done to its line, and the diagram is laid out again:
//! one undoable step each.

use std::collections::HashSet;
use std::sync::Arc;

use zcel_core::diagram::{NodeEdit, Outline, added_to, edited};
use zcel_core::{Diagram, DrawingId, DrawingKind};
use zcel_io::FontBook;
use zcel_io::diagrams::{DesignNow, Shown, design_of, shown_in, with_outline};

use super::diagrams::why;
use super::{Direction, GridState};

/// What the parts of a diagram say, read once for each diagram.
#[derive(Debug, Default)]
pub struct DiagramRead {
    pub design: DesignNow,
    pub shown: Shown,
}

/// It, with the diagram it was read from.
pub(super) type ReadFor = (Arc<Diagram>, Arc<DiagramRead>);

impl GridState {
    /// The selected diagram with what its parts say.
    pub fn read_diagram(&self) -> Option<(DrawingId, Arc<Diagram>, Arc<DiagramRead>)> {
        let (id, diagram) = self.selected_diagram()?;
        let mut kept = self.diagram_read.borrow_mut();
        if let Some((of, read)) = &*kept
            && Arc::ptr_eq(of, &diagram)
        {
            return Some((id, diagram, Arc::clone(read)));
        }
        let read = Arc::new(DiagramRead {
            design: design_of(&diagram),
            shown: shown_in(&diagram),
        });
        *kept = Some((Arc::clone(&diagram), Arc::clone(&read)));
        Some((id, diagram, read))
    }

    /// The place in its outline of the selected diagram's line whose shape
    /// is selected; `None` when the diagram is selected as a whole.
    pub fn diagram_node(&self) -> Option<usize> {
        let (of, node) = self.diagram_node.as_ref()?;
        let (id, diagram) = self.selected_diagram()?;
        if id != *of {
            return None;
        }
        place_of(&diagram.outline, node)
    }

    /// Selects the shape for the line `node` of the selected diagram, or
    /// with `None` the diagram as a whole.
    pub fn select_diagram_node(&mut self, node: Option<&str>) {
        let on = self.selected_diagram();
        self.diagram_node = match (on, node) {
            (Some((id, _)), Some(node)) => Some((id, node.to_owned())),
            _ => None,
        };
    }

    /// The lines that have a shape of their own, as places in the outline.
    fn lines_with_shapes(&self) -> Vec<usize> {
        let Some((_, diagram, read)) = self.read_diagram() else {
            return Vec::new();
        };
        let own: HashSet<&str> = read
            .shown
            .lines
            .iter()
            .filter_map(|lines| lines.first().map(String::as_str))
            .collect();
        let has = |id: &Option<String>| id.as_deref().is_some_and(|id| own.contains(id));
        let lines = diagram.outline.iter().enumerate();
        lines.filter(|(_, e)| has(&e.id)).map(|(n, _)| n).collect()
    }

    fn select_line(&mut self, at: usize) {
        let line = self
            .selected_diagram()
            .and_then(|(_, d)| d.outline.get(at)?.id.clone());
        self.select_diagram_node(line.as_deref());
    }

    /// Enter on a diagram selected as a whole: its first shape is selected.
    /// Says whether a diagram took the key.
    pub(super) fn enter_diagram(&mut self) -> bool {
        if self.selected_diagram().is_none() {
            return false;
        }
        if self.diagram_node().is_none() {
            let Some(first) = self.lines_with_shapes().first().copied() else {
                return false;
            };
            self.select_line(first);
        }
        true
    }

    /// An arrow key while a shape of a diagram is selected: the next or the
    /// one before, in the order of the lines. Says whether it was taken.
    pub(super) fn walk_diagram_node(&mut self, dir: Direction) -> bool {
        let Some(at) = self.diagram_node() else {
            return false;
        };
        let all = self.lines_with_shapes();
        let to = match dir {
            Direction::Up | Direction::Left => all.iter().rev().find(|n| **n < at),
            Direction::Down | Direction::Right => all.iter().find(|n| **n > at),
        };
        if let Some(to) = to {
            self.select_line(*to);
        }
        true
    }

    /// Esc: from a shape of a diagram to the whole of it.
    pub(super) fn leave_diagram_node(&mut self) -> bool {
        let was = self.editor.is_none() && self.diagram_node().is_some();
        if was {
            self.diagram_node = None;
        }
        was
    }

    /// What can be done now with the selected shape of a diagram, as Excel
    /// has it: another above or under it in a hierarchy alone, and none
    /// beside a line that is written in the shape of another.
    pub fn diagram_node_edits(&self) -> Vec<NodeEdit> {
        let (Some(at), Some((_, diagram, read))) = (self.diagram_node(), self.read_diagram())
        else {
            return Vec::new();
        };
        let outline = &diagram.outline;
        let is_hierarchy = read.shown.is_hierarchy;
        let can = |edit: &NodeEdit| match edit {
            NodeEdit::AddAfter | NodeEdit::AddBefore => is_hierarchy || outline[at].level == 0,
            NodeEdit::AddAbove | NodeEdit::AddBelow => is_hierarchy,
            _ => edited(outline, at, *edit).is_some(),
        };
        NodeEdit::ALL.into_iter().filter(can).collect()
    }

    /// Does `edit` to the selected shape of the selected diagram, which
    /// then has the shape that was made or moved selected. A protected
    /// sheet refuses.
    pub fn edit_diagram_node(&mut self, edit: NodeEdit) -> Result<(), &'static str> {
        let (Some(at), Some((id, diagram))) = (self.diagram_node(), self.selected_diagram()) else {
            return Ok(());
        };
        match edited(&diagram.outline, at, edit) {
            Some((outline, now)) => self.set_diagram_lines(id, &outline, Some(now)),
            None => Ok(()),
        }
    }

    /// Add Shape: after the selected shape, or where the layout has room
    /// for another when the diagram is selected as a whole.
    pub fn add_diagram_shape(&mut self) -> Result<(), &'static str> {
        if self.diagram_node().is_some() {
            return self.edit_diagram_node(NodeEdit::AddAfter);
        }
        let Some((id, diagram, read)) = self.read_diagram() else {
            return Ok(());
        };
        let (outline, now) = added_to(&diagram.outline, read.shown.is_hierarchy);
        self.set_diagram_lines(id, &outline, Some(now))
    }

    /// Add Bullet: a line written in the selected shape, after those there,
    /// or after the line selected when that is one.
    pub fn add_diagram_bullet(&mut self) -> Result<(), &'static str> {
        let (Some(at), Some((_, diagram))) = (self.diagram_node(), self.selected_diagram()) else {
            return Ok(());
        };
        self.edit_diagram_node(match diagram.outline[at].level {
            0 => NodeEdit::AddBelow,
            _ => NodeEdit::AddAfter,
        })
    }

    /// Gives the diagram `id` the lines `outline` as one step, the shape of
    /// the line `hand` selected.
    fn set_diagram_lines(
        &mut self,
        id: DrawingId,
        outline: &Outline,
        hand: Option<usize>,
    ) -> Result<(), &'static str> {
        if !self.may_change_all(&[id]) {
            return Ok(());
        }
        let Some(drawing) = self.book.drawing(self.sheet, id) else {
            return Ok(());
        };
        let fonts = FontBook::system();
        let new = with_outline(&self.book, self.sheet, drawing, outline, fonts).map_err(why)?;
        let line = match (&new.kind, hand) {
            (DrawingKind::Diagram(new), Some(at)) => new.outline.get(at).and_then(|e| e.id.clone()),
            _ => None,
        };
        self.drawing_step(|s| {
            s.book.set_drawing(s.sheet, new);
        });
        self.select_diagram_node(line.as_deref());
        Ok(())
    }

    /// Delete with a shape of a diagram selected: that alone goes. Says
    /// whether one was selected.
    pub(super) fn delete_diagram_node(&mut self) -> bool {
        if self.diagram_node().is_none() {
            return false;
        }
        if let Err(why) = self.edit_diagram_node(NodeEdit::Remove) {
            self.refuse(why);
        }
        true
    }
}

fn place_of(outline: &Outline, id: &str) -> Option<usize> {
    outline.iter().position(|e| e.id.as_deref() == Some(id))
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;
    use zcel_io::diagrams::{Design, OwnLayout};

    use super::*;
    use crate::state::typed_lines;

    fn with(layout: OwnLayout, lines: &str) -> GridState {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(layout, lines).unwrap();
        s
    }

    fn lines(s: &GridState) -> String {
        let typed = typed_lines(&s.selected_diagram().unwrap().1.outline);
        typed.replace("    ", ".").replace('\n', " ")
    }

    fn hand(s: &GridState) -> Option<String> {
        let (_, diagram) = s.selected_diagram().unwrap();
        s.diagram_node().map(|n| diagram.outline[n].text.clone())
    }

    #[test]
    fn the_keys_go_into_a_diagram_through_it_and_out() {
        let mut s = with(OwnLayout::Blocks, "One\n    in it\nTwo");
        assert_eq!(hand(&s), None);
        s.confirm(true);
        assert_eq!(hand(&s).as_deref(), Some("One"));
        // A line written in another's shape has none to go to.
        s.arrow(Direction::Right, false);
        assert_eq!(hand(&s).as_deref(), Some("Two"));
        s.arrow(Direction::Down, false);
        assert_eq!(hand(&s).as_deref(), Some("Two"));
        s.arrow(Direction::Up, false);
        assert_eq!(hand(&s).as_deref(), Some("One"));
        s.escape();
        assert_eq!(hand(&s), None);
        assert!(s.selected_diagram().is_some());
        s.escape();
        assert!(s.selected_diagram().is_none());
    }

    #[test]
    fn each_edit_is_a_step_and_keeps_its_shape_in_hand() {
        let mut s = with(OwnLayout::Hierarchy, "1\n    2\n        3\n    5");
        s.confirm(true);
        s.arrow(Direction::Down, false);
        assert_eq!(hand(&s).as_deref(), Some("2"));
        assert_eq!(
            s.diagram_node_edits(),
            [
                NodeEdit::AddAfter,
                NodeEdit::AddBefore,
                NodeEdit::AddAbove,
                NodeEdit::AddBelow,
                NodeEdit::Promote,
                NodeEdit::MoveDown,
                NodeEdit::Remove
            ]
        );
        s.edit_diagram_node(NodeEdit::MoveDown).unwrap();
        assert_eq!(lines(&s), "1 .5 .2 ..3");
        assert_eq!(hand(&s).as_deref(), Some("2"));
        s.edit_diagram_node(NodeEdit::Demote).unwrap();
        assert_eq!(lines(&s), "1 .5 ..2 ..3");
        s.edit_diagram_node(NodeEdit::Promote).unwrap();
        assert_eq!(lines(&s), "1 .5 .2 ..3");
        s.edit_diagram_node(NodeEdit::AddBelow).unwrap();
        assert_eq!(lines(&s), "1 .5 .2 ..3 ..");
        assert_eq!(hand(&s).as_deref(), Some(""));
        for want in ["1 .5 .2 ..3", "1 .5 ..2 ..3", "1 .5 .2 ..3", "1 .2 ..3 .5"] {
            s.undo();
            assert_eq!(lines(&s), want);
        }
    }

    #[test]
    fn delete_takes_the_shape_and_then_the_diagram() {
        let mut s = with(OwnLayout::Steps, "One\nTwo");
        s.confirm(true);
        s.clear_contents();
        assert_eq!(lines(&s), "Two");
        assert_eq!(hand(&s).as_deref(), Some("Two"));
        // The last one stays: a diagram has a line at least.
        s.clear_contents();
        assert_eq!(lines(&s), "Two");
        s.escape();
        s.clear_contents();
        assert_eq!(s.drawings().count(), 0);
    }

    #[test]
    fn a_shape_is_added_where_the_layout_has_room() {
        let mut s = with(OwnLayout::Bars, "One\nTwo");
        s.add_diagram_shape().unwrap();
        assert_eq!(s.selected_diagram().unwrap().1.outline.len(), 3);
        s.edit_diagram_node(NodeEdit::MoveUp).unwrap();
        s.edit_diagram_node(NodeEdit::MoveUp).unwrap();
        assert_eq!(s.diagram_node(), Some(0));
        s.arrow(Direction::Down, false);
        s.add_diagram_bullet().unwrap();
        s.add_diagram_bullet().unwrap();
        let levels = |s: &GridState| -> Vec<usize> {
            let (_, diagram) = s.selected_diagram().unwrap();
            diagram.outline.iter().map(|e| e.level).collect()
        };
        assert_eq!(levels(&s), [0, 0, 1, 1, 0]);
        assert_eq!(s.diagram_node(), Some(3));
        // No shape goes beside a line written in one.
        assert!(!s.diagram_node_edits().contains(&NodeEdit::AddAfter));
        let mut s = with(OwnLayout::Hierarchy, "One\nTwo");
        s.add_diagram_shape().unwrap();
        assert_eq!(levels(&s), [0, 1, 0]);
    }

    #[test]
    fn another_diagram_or_none_has_no_shape_selected() {
        let mut s = with(OwnLayout::Blocks, "One\nTwo");
        let (id, _) = s.selected_diagram().unwrap();
        s.confirm(true);
        s.select_drawing(None);
        s.select_drawing(Some(id));
        assert_eq!(hand(&s), None);
        // A design keeps the shape in hand.
        s.confirm(true);
        s.design_diagram(Design::Layout(OwnLayout::Cycle)).unwrap();
        assert_eq!(hand(&s).as_deref(), Some("One"));
        let read = s.read_diagram().unwrap().2;
        assert_eq!(read.design.layout, Some(OwnLayout::Cycle));
        // It is read once for a diagram.
        assert!(Arc::ptr_eq(&read, &s.read_diagram().unwrap().2));
    }

    #[test]
    fn a_protected_sheet_keeps_the_lines() {
        let mut s = with(OwnLayout::Blocks, "One\nTwo");
        s.confirm(true);
        s.set_final(true);
        s.edit_diagram_node(NodeEdit::MoveDown).unwrap();
        s.add_diagram_shape().unwrap();
        assert_eq!(lines(&s), "One Two");
    }
}
