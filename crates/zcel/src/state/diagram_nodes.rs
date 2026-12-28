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
    /// has it: another above or under it in a hierarchy alone, and beside a
    /// line that is written in the shape of another, one beside that shape.
    pub fn diagram_node_edits(&self) -> Vec<NodeEdit> {
        let (Some(at), Some((_, diagram, read))) = (self.diagram_node(), self.read_diagram())
        else {
            return Vec::new();
        };
        let outline = &diagram.outline;
        let is_hierarchy = read.shown.is_hierarchy;
        let beside = shape_of_line(outline, &read.shown, at);
        let can = |edit: &NodeEdit| match edit {
            NodeEdit::AddAfter | NodeEdit::AddBefore => is_hierarchy || beside.is_some(),
            NodeEdit::AddAbove | NodeEdit::AddBelow => is_hierarchy,
            _ => edited(outline, at, *edit).is_some(),
        };
        NodeEdit::ALL.into_iter().filter(can).collect()
    }

    /// Does `edit` to the selected shape of the selected diagram, which
    /// then has the shape that was made or moved selected. A protected
    /// sheet refuses.
    pub fn edit_diagram_node(&mut self, edit: NodeEdit) -> Result<(), &'static str> {
        let (Some(mut at), Some((id, diagram, read))) = (self.diagram_node(), self.read_diagram())
        else {
            return Ok(());
        };
        if matches!(edit, NodeEdit::AddAfter | NodeEdit::AddBefore) && !read.shown.is_hierarchy {
            match shape_of_line(&diagram.outline, &read.shown, at) {
                Some(shape) => at = shape,
                None => return Ok(()),
            }
        }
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

    /// Add Bullet: a line written in the selected shape, after all that are
    /// there, also when one of those is selected.
    pub fn add_diagram_bullet(&mut self) -> Result<(), &'static str> {
        let (Some(at), Some((id, diagram))) = (self.diagram_node(), self.selected_diagram()) else {
            return Ok(());
        };
        let outline = &diagram.outline;
        match edited(outline, top_of(outline, at), NodeEdit::AddBelow) {
            Some((outline, now)) => self.set_diagram_lines(id, &outline, Some(now)),
            None => Ok(()),
        }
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
        // The shape is part of the step, which selects it again when it is
        // undone or done again. A step that is refused leaves it selected.
        self.drawing_step(|s| {
            s.book.set_drawing(s.sheet, new);
            s.select_diagram_node(line.as_deref());
        });
        Ok(())
    }

    /// Delete with a shape of a diagram selected: that alone goes. Says
    /// whether one was selected. One that has gone since, in another window
    /// or with the text typed anew, takes the key too: it was not for the
    /// whole diagram.
    pub(super) fn delete_diagram_node(&mut self) -> bool {
        let on = self.selected_diagram().map(|(id, _)| id);
        let of = self.diagram_node.as_ref().map(|(id, _)| *id);
        if on.is_none() || of != on {
            return false;
        }
        if self.diagram_node().is_none() {
            self.diagram_node = None;
            return true;
        }
        if let Err(why) = self.edit_diagram_node(NodeEdit::Remove) {
            self.refuse(why);
        }
        true
    }
}

/// The first line at or before `at` that is under none.
fn top_of(outline: &Outline, at: usize) -> usize {
    let top = outline[..=at].iter().rposition(|e| e.level == 0);
    top.unwrap_or(at)
}

/// The line the shape is for that line `at` is written in, where the layout
/// makes a shape for each line under none. `None` for a line whose shape is
/// for lines of its own level, beside which no other can be put.
fn shape_of_line(outline: &Outline, shown: &Shown, at: usize) -> Option<usize> {
    if outline[at].level == 0 {
        return Some(at);
    }
    let top = top_of(outline, at);
    let (line, over) = (outline[at].id.as_ref()?, outline[top].id.as_ref()?);
    let is_in = |lines: &&Vec<String>| lines.first() == Some(over) && lines.contains(line);
    shown.lines.iter().find(is_in).map(|_| top)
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

    /// As in Excel, where Undo of Add Shape selects the shape it was done
    /// from again: Delete then takes that one, and never the diagram.
    #[test]
    fn undo_and_redo_select_the_shape_that_was() {
        let mut s = with(OwnLayout::Blocks, "One\nTwo\nThree");
        s.confirm(true);
        s.arrow(Direction::Right, false);
        for edit in [NodeEdit::AddAfter, NodeEdit::MoveUp, NodeEdit::Remove] {
            let was = hand(&s);
            assert_eq!(was.as_deref(), Some("Two"));
            s.edit_diagram_node(edit).unwrap();
            let now = hand(&s);
            s.undo();
            assert_eq!(hand(&s), was, "{edit:?}");
            s.redo();
            assert_eq!(hand(&s), now, "{edit:?}");
            s.undo();
        }
        s.add_diagram_shape().unwrap();
        s.undo();
        s.delete();
        assert_eq!(lines(&s), "One Three");
        s.undo();
        assert_eq!(lines(&s), "One Two Three");
    }

    /// A shape that went by another way, as in another window or in the
    /// dialog of the text, takes no key along to the whole diagram.
    #[test]
    fn the_keys_of_a_shape_that_went_leave_the_diagram() {
        for key in [
            GridState::delete,
            GridState::backspace,
            GridState::clear_contents,
        ] {
            let mut s = with(OwnLayout::Blocks, "One\nTwo");
            let (id, _) = s.selected_diagram().unwrap();
            s.confirm(true);
            s.retype_diagram(id, "Two").unwrap();
            assert_eq!(s.diagram_node(), None);
            key(&mut s);
            assert_eq!(lines(&s), "Two");
            key(&mut s);
            assert_eq!(s.drawings().count(), 0);
        }
    }

    /// What Excel does with a line that is written in another's shape:
    /// Add Bullet puts one after all that are there, and Add Shape a shape
    /// after the one it is in.
    #[test]
    fn a_line_in_a_shape_is_added_to_as_excel_does() {
        for layout in [OwnLayout::Blocks, OwnLayout::Steps, OwnLayout::Cycle] {
            let made = || {
                let mut s = with(layout, "1\n    2\n    3\n    4\n5");
                let (_, diagram) = s.selected_diagram().unwrap();
                s.select_diagram_node(diagram.outline[1].id.as_deref());
                s
            };
            let mut s = made();
            s.add_diagram_bullet().unwrap();
            assert_eq!(lines(&s), "1 .2 .3 .4 . 5", "{layout:?}");
            assert_eq!(s.diagram_node(), Some(4));
            let mut s = made();
            assert!(s.diagram_node_edits().contains(&NodeEdit::AddAfter));
            s.add_diagram_shape().unwrap();
            assert_eq!(lines(&s), "1 .2 .3 .4  5", "{layout:?}");
            assert_eq!(s.diagram_node(), Some(4));
            let mut s = made();
            s.edit_diagram_node(NodeEdit::Promote).unwrap();
            assert_eq!(lines(&s), "1 2 .3 .4 5");
        }
    }

    /// What a marked or protected workbook refuses leaves the shape in
    /// hand, on a copy of a sheet as on the first.
    #[test]
    fn a_refused_edit_keeps_the_shape_in_hand() {
        let mut s = with(OwnLayout::Blocks, "One\nTwo");
        let copy = s.book.duplicate_sheet(s.sheet()).unwrap();
        let first = s.sheet();
        s.switch_sheet(copy);
        let id = s.drawings().next().unwrap().id;
        s.select_drawing(Some(id));
        s.confirm(true);
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        for edit in [NodeEdit::AddAfter, NodeEdit::MoveDown, NodeEdit::Remove] {
            s.edit_diagram_node(edit).unwrap();
            assert_eq!((&*lines(&s), hand(&s).as_deref()), ("One Two", Some("One")));
        }
        s.delete();
        s.backspace();
        assert_eq!(lines(&s), "One Two");
        s.unprotect_sheet("").unwrap();
        s.set_final(true);
        s.add_diagram_shape().unwrap();
        assert_eq!((&*lines(&s), hand(&s).as_deref()), ("One Two", Some("One")));
        s.set_final(false);
        s.delete();
        assert_eq!(lines(&s), "Two");
        s.switch_sheet(first);
        let id = s.drawings().next().unwrap().id;
        s.select_drawing(Some(id));
        assert_eq!((&*lines(&s), hand(&s)), ("One Two", None));
    }

    /// What is asked of the selected diagram for every frame does not take
    /// long for the largest there can be.
    #[test]
    fn a_diagram_of_many_lines_is_quick_to_ask() {
        let words: Vec<String> = (0..999).map(|n| format!("Line {n}")).collect();
        let mut s = with(OwnLayout::Blocks, &words.join("\n"));
        s.confirm(true);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert!(s.diagram_node_edits().len() > 3);
        }
        let took = start.elapsed();
        eprintln!("asked in {took:?}");
        assert!(took.as_millis() < 400, "{took:?}");
        let start = std::time::Instant::now();
        s.edit_diagram_node(NodeEdit::MoveDown).unwrap();
        eprintln!("moved in {:?}", start.elapsed());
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

    /// Every diagram Excel made and one in each of zcel's layouts, after
    /// each of the commands on a shape, for Excel to open and read: a file
    /// and what its diagrams should say, a command.
    #[test]
    #[ignore = "writes files for Excel"]
    fn write_shape_commands_for_excel() {
        let out = std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture = dir.join("../zcel_io/tests/fixtures/excel-oracle/smartart.xlsx");
        let edits = NodeEdit::ALL.into_iter().map(Some).chain([None]);
        for edit in edits {
            let name = edit.map_or("Bullet".to_owned(), |e| format!("{e:?}"));
            println!("== shape-{name}.xlsx");
            let mut s = GridState::new(zcel_io::load(&fixture).unwrap().book);
            for layout in OwnLayout::ALL {
                let lines = "One\n    a\n    b\nTwo\n    c\nThree";
                s.select_drawing(None);
                s.insert_diagram(layout, lines).unwrap();
            }
            let ids: Vec<DrawingId> = s.book.drawings(s.sheet()).map(|d| d.id).collect();
            for id in ids {
                s.select_drawing(Some(id));
                let count = s.selected_diagram().unwrap().1.outline.len();
                let mut is_done = false;
                for n in 0..count {
                    let node = s.selected_diagram().unwrap().1.outline[n].id.clone();
                    s.select_diagram_node(node.as_deref());
                    is_done = match edit {
                        Some(edit) if s.diagram_node_edits().contains(&edit) => {
                            s.edit_diagram_node(edit).is_ok()
                        }
                        None => s.add_diagram_bullet().is_ok(),
                        _ => false,
                    };
                    if is_done {
                        break;
                    }
                }
                let drawing = s.selected_drawing().unwrap().name.clone();
                let outline = &s.selected_diagram().unwrap().1.outline;
                let said = outline
                    .iter()
                    .map(|e| format!("{}:{}", e.level + 1, e.text));
                let said = said.collect::<Vec<_>>().join(" / ");
                println!("{drawing} | {is_done} | {said}");
            }
            let to = std::path::Path::new(&out).join(format!("shape-{name}.xlsx"));
            zcel_io::save_as(&s.book, s.sheet(), &to, Some(&fixture)).unwrap();
        }
    }
}
