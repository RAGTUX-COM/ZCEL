//! SmartArt made and changed: a new diagram of one of zcel's layouts, and
//! the lines of one there is. Each is one undoable step.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use zcel_core::diagram::{Outline, matched};
use zcel_core::{
    Anchor, Diagram, Drawing, DrawingId, DrawingKind, DrawingSnapshot, Follows, Marker, SheetId,
};
use zcel_io::FontBook;
use zcel_io::diagrams::{
    Design, DiagramError, OwnLayout, design_of, follows, new_diagram, resized, size_at,
    with_design, with_outline,
};

use super::drawings::{DrawingStep, Rect};
use super::{GridState, SizeStep};

/// A width and a height in EMU.
type Size = (f64, f64);

/// Diagrams by their ids, each with how large it is, unless it is hidden
/// whole.
pub(super) type DiagramSizes = Vec<(DrawingId, Option<Size>)>;

/// The diagrams over columns or rows that were sized.
#[derive(Debug, Clone, Default)]
pub(super) struct Sized {
    /// Those to be laid out anew, each with how large it was before the
    /// first of the steps that are to be one.
    waiting: Vec<(SheetId, DrawingId, Option<Size>)>,
    /// What size the shapes of a diagram are laid out for, where that is
    /// known: the size of its cells does not say so while they are hidden.
    drawn: HashMap<(SheetId, DrawingId), (Weak<Diagram>, Size)>,
}

/// The size Excel makes a diagram at, in EMU: five inches by three.
const SIZE: (i64, i64) = (4_572_000, 2_743_200);
/// What a level is typed as at the start of a line.
pub const LEVEL: &str = "    ";
/// What a break within a line is typed as.
const BREAK: &str = "\u{21b5}";

/// A diagram's lines as they are typed: one to a line, each level set in.
pub fn typed_lines(outline: &Outline) -> String {
    let line = |(level, text): (usize, String)| LEVEL.repeat(level) + &text;
    let lines = outline.iter().map(|e| line((e.level, shown(&e.text))));
    lines.collect::<Vec<_>>().join("\n")
}

/// The text of a point as its line shows it.
fn shown(text: &str) -> String {
    text.trim().replace('\n', BREAK)
}

/// The lines `typed` over `was`. What is set in further is a level lower,
/// and a tab is as good as four spaces. Empty lines at the end are none,
/// but for as many as `was` ends with, which are shapes yet to be typed in.
pub fn lines_of(typed: &str, was: &Outline) -> Outline {
    let is_empty = |line: &&str| line.trim().is_empty();
    let all: Vec<&str> = typed.split('\n').collect();
    let empty = all.iter().rev().take_while(|l| is_empty(l)).count();
    let had = was.iter().rev().take_while(|e| is_empty(&&*e.text)).count();
    let mut lines: Vec<(usize, String)> = all[..all.len() - empty + empty.min(had)]
        .iter()
        .map(|line| {
            let text = line.trim_start();
            let set_in = &line[..line.len() - text.len()];
            let columns: usize = set_in
                .chars()
                .map(|c| if c == '\t' { LEVEL.len() } else { 1 })
                .sum();
            (columns.div_ceil(LEVEL.len()), text.trim_end().to_owned())
        })
        .collect();
    if lines.is_empty() {
        lines.push((0, String::new()));
    }
    let mut old = was.clone();
    for entry in &mut old {
        entry.text = shown(&entry.text);
    }
    let mut new = matched(&old, &lines);
    for entry in &mut new {
        // One not retyped says what it did, spaces and all.
        let same = was
            .iter()
            .find(|e| entry.id.is_some() && e.id == entry.id && shown(&e.text) == entry.text);
        entry.text = match same {
            Some(same) => same.text.clone(),
            None => entry.text.replace(BREAK, "\n"),
        };
    }
    new
}

pub(super) fn why(error: DiagramError) -> &'static str {
    match error {
        DiagramError::Damaged => "Part of this SmartArt is missing or damaged",
        DiagramError::Layout => {
            "zcel does not follow this layout: its lines can be retyped, but not added, \
             removed or moved"
        }
        DiagramError::TooLarge => "SmartArt cannot have so many lines",
        DiagramError::Empty => "SmartArt has one line at least",
    }
}

impl GridState {
    /// The diagram that is selected, alone.
    pub fn selected_diagram(&self) -> Option<(DrawingId, Arc<Diagram>)> {
        if self.selected_drawings().len() != 1 {
            return None;
        }
        let drawing = self.selected_drawing()?;
        match &drawing.kind {
            DrawingKind::Diagram(diagram) => Some((drawing.id, Arc::clone(diagram))),
            _ => None,
        }
    }

    /// A new diagram that says the lines `typed`, in the middle of what
    /// shows of the sheet.
    pub fn new_diagram(&self, layout: OwnLayout, typed: &str) -> Result<Drawing, &'static str> {
        let (w, h) = (self.emu_to_pixels(SIZE.0), self.emu_to_pixels(SIZE.1));
        let (sx, sy) = self.scrolled();
        let rect = Rect {
            x: (sx + (self.viewport_width() - w) / 2.).max(0.),
            y: (sy + (self.viewport_height() - h) / 2.).max(0.),
            w,
            h,
        };
        // It moves and sizes with its cells, as Excel's do.
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::MoveAndSize,
            size: None,
        };
        let named = ("Diagram 0".to_owned(), self.anchor_at(&like, rect));
        let lines = lines_of(typed, &Outline::new());
        let fonts = FontBook::system();
        new_diagram(&self.book, self.sheet, layout, &lines, named, fonts).map_err(why)
    }

    /// Puts [`Self::new_diagram`] on the sheet and selects it.
    pub fn insert_diagram(&mut self, layout: OwnLayout, typed: &str) -> Result<(), &'static str> {
        if !self.commit() {
            return Err("Finish the entry first");
        }
        let new = self.new_diagram(layout, typed)?;
        self.drawing_step(|s| {
            let id = s.book.paste_drawing(s.sheet, new);
            s.select_drawing(id);
        });
        Ok(())
    }

    /// The diagram `id` as it is with the lines `typed`.
    pub fn retyped_diagram(&self, id: DrawingId, typed: &str) -> Result<Drawing, &'static str> {
        let drawing = self.book.drawing(self.sheet, id);
        let Some((drawing, DrawingKind::Diagram(diagram))) = drawing.map(|d| (d, &d.kind)) else {
            return Err(why(DiagramError::Damaged));
        };
        let lines = lines_of(typed, &diagram.outline);
        if lines == diagram.outline {
            return Ok(drawing.clone());
        }
        with_outline(&self.book, self.sheet, drawing, &lines, FontBook::system()).map_err(why)
    }

    /// Gives the diagram `id` the lines `typed`. The same lines change
    /// nothing, and a protected sheet refuses.
    pub fn retype_diagram(&mut self, id: DrawingId, typed: &str) -> Result<(), &'static str> {
        if !self.may_change_all(&[id]) {
            return Ok(());
        }
        let new = self.retyped_diagram(id, typed)?;
        self.drawing_step(|s| {
            s.book.set_drawing(s.sheet, new);
        });
        Ok(())
    }

    /// Whether zcel lays the diagram `id` out as its file has it.
    pub fn follows_diagram(&self, id: DrawingId) -> bool {
        let drawing = self.book.drawing(self.sheet, id);
        drawing.is_some_and(|d| follows(&self.book, self.sheet, d, FontBook::system()))
    }

    /// Gives the selected diagram other colours, another style, the other
    /// way or another layout, as one step. A protected sheet refuses.
    pub fn design_diagram(&mut self, design: Design) -> Result<(), &'static str> {
        let Some((id, was)) = self.selected_diagram() else {
            return Ok(());
        };
        if !self.may_change_all(&[id]) {
            return Ok(());
        }
        let Some(drawing) = self.book.drawing(self.sheet, id) else {
            return Ok(());
        };
        if matches!(design, Design::Layout(l) if design_of(&was).layout == Some(l)) {
            return Ok(());
        }
        let fonts = FontBook::system();
        let new = with_design(&self.book, self.sheet, drawing, design, fonts);
        let new = new.map_err(|error| match error {
            DiagramError::Layout => {
                "zcel does not follow this layout, so only its lines can be retyped"
            }
            other => why(other),
        })?;
        // What shows nothing new is no step.
        if !matches!(&new.kind, DrawingKind::Diagram(now) if *now == was) {
            self.drawing_step(|s| {
                s.book.set_drawing(s.sheet, new);
            });
        }
        Ok(())
    }

    /// Lays out anew the diagrams of the sheet that are larger or smaller
    /// than they were in `before`, as Excel does. Those of a layout zcel
    /// does not follow keep their shapes.
    pub(super) fn lay_out_sized(&mut self, before: &DrawingSnapshot) {
        let zoom = self.zoom();
        let size = |anchor: &Anchor| {
            let rect = self.anchor_rect(anchor);
            (rect.w / zoom, rect.h / zoom)
        };
        let sized = before.drawings(self.sheet).filter_map(|was| {
            let now = self.book.drawing(self.sheet, was.id)?;
            let (DrawingKind::Diagram(old), DrawingKind::Diagram(new)) = (&was.kind, &now.kind)
            else {
                return None;
            };
            let (from, to) = (size(&was.anchor), size(&now.anchor));
            // One moved is over other cells, which may round it otherwise.
            let is_sized = (from.0 - to.0).abs() > 1. || (from.1 - to.1).abs() > 1.;
            if !is_sized || !Arc::ptr_eq(old, new) {
                return None;
            }
            let old = size_at(&self.book, self.sheet, &was.anchor)?;
            resized(&self.book, self.sheet, now, old, FontBook::system())
        });
        let sized: Vec<Drawing> = sized.collect();
        for new in sized {
            self.book.set_drawing(self.sheet, new);
        }
    }

    /// The diagrams of `sheet`, each with its size.
    pub(super) fn diagram_sizes(&self, sheet: SheetId) -> DiagramSizes {
        let all = self.book.drawings(sheet);
        let diagrams = all.filter(|d| matches!(d.kind, DrawingKind::Diagram(_)));
        diagrams
            .map(|d| (d.id, size_at(&self.book, sheet, &d.anchor)))
            .collect()
    }

    /// Notes the diagrams of `sheet` over the columns or rows that `size`, a
    /// step just taken, sized, hid or showed, for [`Self::lay_out_noted`].
    /// Gives the step back.
    pub(super) fn note_sized(&mut self, size: SizeStep, sheet: SheetId) -> SizeStep {
        if size.axes().is_empty() || self.diagram_sizes(sheet).is_empty() {
            return size;
        }
        // How large they were: with the lines put back for a moment.
        let again = self.revert_size(size, sheet);
        let before = self.diagram_sizes(sheet);
        let size = self.revert_size(again, sheet);
        self.note_diagrams(sheet, before);
        size
    }

    /// Notes those of the diagrams of `sheet`, whose sizes were `before`,
    /// that are of another size now.
    pub(super) fn note_diagrams(&mut self, sheet: SheetId, before: DiagramSizes) {
        for (id, old) in before {
            let drawing = self.book.drawing(sheet, id);
            let new = drawing.and_then(|d| size_at(&self.book, sheet, &d.anchor));
            let waiting = &mut self.sized_diagrams.waiting;
            if old != new && !waiting.iter().any(|(s, i, _)| (*s, *i) == (sheet, id)) {
                waiting.push((sheet, id, old));
            }
        }
    }

    /// Lays out anew the diagrams that were noted, as Excel does, each once
    /// however many steps sized it. Gives the drawings to put back when that
    /// is undone, if any changed.
    pub(super) fn lay_out_noted(&mut self) -> Option<DrawingStep> {
        let fonts = FontBook::system();
        let mut sized = Vec::new();
        for (sheet, id, old) in std::mem::take(&mut self.sized_diagrams.waiting) {
            let Some(drawing) = self.book.drawing(sheet, id) else {
                continue;
            };
            let DrawingKind::Diagram(diagram) = &drawing.kind else {
                continue;
            };
            let known = self.sized_diagrams.drawn.get(&(sheet, id));
            let known = known.filter(|(of, _)| of.as_ptr() == Arc::as_ptr(diagram));
            let drawn = known.map(|(_, size)| *size).or(old);
            let Some(new) = size_at(&self.book, sheet, &drawing.anchor) else {
                // Hidden whole: the shapes stay, and what size they are for
                // is kept, as nothing else says it once some of it shows.
                if let Some(size) = drawn {
                    let of = (Arc::downgrade(diagram), size);
                    self.sized_diagrams.drawn.insert((sheet, id), of);
                }
                continue;
            };
            if drawn == Some(new) {
                continue;
            }
            let made = resized(&self.book, sheet, drawing, drawn.unwrap_or(new), fonts);
            sized.extend(made.map(|made| (sheet, made, new)));
        }
        if sized.is_empty() {
            return None;
        }
        let mut step = DrawingStep::capture(self);
        step.2.clone_from(&step.1);
        step.3[1] = step.3[0].clone();
        for (sheet, made, size) in sized {
            if let DrawingKind::Diagram(diagram) = &made.kind {
                let of = (Arc::downgrade(diagram), size);
                self.sized_diagrams.drawn.insert((sheet, made.id), of);
            }
            self.book.set_drawing(sheet, made);
        }
        self.revision += 1;
        Some(step)
    }

    /// Once steps that are to be one are: lays out what they sized, as part
    /// of the last of them.
    pub(super) fn lay_out_after_steps(&mut self) {
        if self.areas.taking_steps() || self.group.spreading() {
            return;
        }
        let Some(before) = self.lay_out_noted() else {
            return;
        };
        let mut last = self.undo.last_mut();
        while let Some(change) = last {
            if change.parts.is_empty() {
                change.drawings.get_or_insert(before);
                return;
            }
            last = change.parts.last_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Axis, Book, CellRange, CellRef};

    use super::*;

    fn outline(s: &GridState) -> Outline {
        s.selected_diagram().unwrap().1.outline.clone()
    }

    #[test]
    fn lines_are_typed_with_their_levels_set_in() {
        let lines = lines_of(
            "One\n\tTwo\n        Three\n    a\u{21b5}b\n\n\n",
            &Vec::new(),
        );
        let said: Vec<(usize, &str)> = lines.iter().map(|e| (e.level, &*e.text)).collect();
        assert_eq!(said, [(0, "One"), (1, "Two"), (2, "Three"), (1, "a\nb")]);
        assert_eq!(
            typed_lines(&lines),
            "One\n    Two\n        Three\n    a\u{21b5}b"
        );
        // Nothing typed is one line that says nothing.
        assert_eq!(lines_of("", &Vec::new()).len(), 1);
    }

    #[test]
    fn empty_shapes_at_the_end_stay_unless_they_are_taken_out() {
        let mut was = lines_of("One", &Vec::new());
        was[0].id = Some("1".to_owned());
        for (id, level) in [("2", 0), ("3", 1)] {
            was.push(zcel_core::diagram::Entry {
                id: Some(id.to_owned()),
                level,
                ..Default::default()
            });
        }
        // OK with nothing typed changes nothing.
        assert_eq!(lines_of(&typed_lines(&was), &was), was);
        let now = lines_of(&typed_lines(&was).replace("One", "Two"), &was);
        assert_eq!(now.len(), 3);
        assert_eq!(now[2], was[2]);
        assert_eq!(lines_of("One", &was).len(), 1);
        assert_eq!(lines_of("One\n\n\n\n\n", &was).len(), 3);
    }

    #[test]
    fn a_line_not_retyped_keeps_its_spaces() {
        let mut was = lines_of("One\nTwo", &Vec::new());
        for (n, entry) in was.iter_mut().enumerate() {
            entry.id = Some(n.to_string());
        }
        was[0].text = "  One ".to_owned();
        assert_eq!(lines_of(&typed_lines(&was), &was), was);
        let now = lines_of("One\nThree", &was);
        assert_eq!((&*now[0].text, &*now[1].text), ("  One ", "Three"));
        assert_eq!(now[1].id, was[1].id);
    }

    #[test]
    fn a_diagram_is_made_and_retyped_in_a_step_each() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Steps, "Plan\nBuild").unwrap();
        let (id, _) = s.selected_diagram().unwrap();
        let drawing = s.selected_drawing().unwrap().clone();
        assert_eq!(drawing.name, "Diagram 1");
        s.retype_diagram(id, "Plan\n    Ask\nBuild").unwrap();
        assert_eq!(typed_lines(&outline(&s)), "Plan\n    Ask\nBuild");
        // The same again is no step.
        s.retype_diagram(id, "Plan\n    Ask\nBuild").unwrap();
        s.undo();
        s.select_drawing(Some(id));
        assert_eq!(typed_lines(&outline(&s)), "Plan\nBuild");
        s.redo();
        s.select_drawing(Some(id));
        assert_eq!(outline(&s).len(), 3);
        s.undo();
        s.undo();
        assert_eq!(s.drawings().count(), 0);
    }

    /// How far the shapes of the one diagram reach, in EMU.
    fn reach(s: &GridState) -> (f64, f64) {
        let drawing = s.drawings().next().unwrap();
        let DrawingKind::Diagram(diagram) = &drawing.kind else {
            panic!("{:?}", drawing.kind);
        };
        let zcel_core::shape::ObjectKind::Group { members, .. } = &diagram.object.kind else {
            panic!("no shapes");
        };
        members.iter().fold((0., 0.), |(x, y): (f64, f64), m| {
            (x.max(m.place.x + m.place.w), y.max(m.place.y + m.place.h))
        })
    }

    #[test]
    fn a_sized_diagram_is_laid_out_in_its_size_in_the_same_step() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Bars, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        let old = reach(&s);
        let (w, h) = s.object_size().unwrap();
        s.size_drawings(Some(w * 2.), Some(h * 1.5));
        let new = reach(&s);
        assert!((new.0 / old.0 - 2.).abs() < 0.02, "{old:?} {new:?}");
        assert!(new.1 > old.1 * 1.2, "{old:?} {new:?}");
        // By a corner, and by so little that a retyped line would not.
        let mut rect = s.anchor_rect(&s.selected_drawing().unwrap().anchor);
        rect.w *= 1.1;
        s.place_drawing(id, rect);
        assert!((reach(&s).0 / new.0 - 1.1).abs() < 0.02);
        s.undo();
        assert_eq!(reach(&s), new);
        s.undo();
        s.select_drawing(Some(id));
        assert_eq!(s.selected_diagram().unwrap().1, was);
        // One moved stays as it is drawn.
        s.move_drawings(40., 40.);
        s.select_drawing(Some(id));
        assert!(Arc::ptr_eq(&s.selected_diagram().unwrap().1, &was));
        assert_eq!(s.drawings().count(), 1);
    }

    #[test]
    fn columns_and_rows_under_a_diagram_lay_it_out_anew() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Bars, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        let (old, steps) = (reach(&s), s.undo.len());
        let drawn = |s: &GridState| match &s.book.drawing(s.sheet(), id).unwrap().kind {
            DrawingKind::Diagram(d) => Arc::clone(d),
            _ => unreachable!(),
        };
        let widen = |s: &mut GridState, col, by| {
            let before = s.col_width_setting(col);
            s.set_col_width(col, s.col_width(col) + by);
            s.record_col_resize(col, before);
        };
        widen(&mut s, 1, 200.);
        s.select_drawing(Some(id));
        let wide = reach(&s);
        assert!(wide.0 > old.0 * 1.3, "{old:?} {wide:?}");
        assert_eq!(s.undo.len(), steps + 1, "one step");
        s.undo();
        assert_eq!(drawn(&s), was);
        s.redo();
        s.select_drawing(Some(id));
        assert_eq!(reach(&s), wide);
        // As wide as before is as it was.
        widen(&mut s, 1, -200.);
        s.select_drawing(Some(id));
        assert!((reach(&s).0 / old.0 - 1.).abs() < 0.01);
        // A row, and one hidden.
        let height = s.book.row_height(s.sheet(), 2);
        s.set_row_height(2, 120.);
        s.record_row_resize(2, height);
        s.select_drawing(Some(id));
        assert!(reach(&s).1 > old.1 * 1.1);
        // A column beside it changes nothing.
        let now = drawn(&s);
        widen(&mut s, 40, 100.);
        assert!(Arc::ptr_eq(&drawn(&s), &now));
    }

    /// The columns the selected diagram is over.
    fn columns(s: &GridState) -> std::ops::Range<u32> {
        match &s.selected_drawing().unwrap().anchor {
            Anchor::TwoCell { from, to, .. } => from.col..to.col + 1,
            other => panic!("{other:?}"),
        }
    }

    /// Hides or shows columns as one step.
    fn hide(s: &mut GridState, cols: std::ops::Range<u32>, hidden: bool) {
        s.select(CellRef::new(0, cols.start), false);
        s.select(CellRef::new(0, cols.end - 1), true);
        match hidden {
            true => s.hide_lines(Axis::Cols).unwrap(),
            false => s.unhide_lines(Axis::Cols),
        }
    }

    /// Excel lays a diagram out in the size it comes to, whatever was
    /// hidden before, a piece at a time or all at once.
    #[test]
    fn a_diagram_hidden_and_shown_is_as_it_was() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Bars, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        let (cols, old) = (columns(&s), reach(&s));
        let now = |s: &mut GridState| {
            s.select_drawing(Some(id));
            reach(s)
        };
        // All but the last, that one too, and all again.
        hide(&mut s, cols.start..cols.end - 1, true);
        assert!(now(&mut s).0 < old.0 * 0.5);
        hide(&mut s, cols.end - 1..cols.end, true);
        hide(&mut s, 0..cols.end + 1, false);
        let back = now(&mut s);
        assert!((back.0 / old.0 - 1.).abs() < 0.01, "{old:?} {back:?}");
        for _ in 0..3 {
            s.undo();
        }
        s.select_drawing(Some(id));
        assert_eq!(s.selected_diagram().unwrap().1, was);
        // All at once, then one, then the rest.
        hide(&mut s, cols.clone(), true);
        hide(&mut s, cols.start + 1..cols.start + 2, false);
        let some = now(&mut s);
        assert!(some.0 < old.0 * 0.5, "{old:?} {some:?}");
        hide(&mut s, 0..cols.end + 1, false);
        let back = now(&mut s);
        assert!((back.0 / old.0 - 1.).abs() < 0.01, "{old:?} {back:?}");
        // What was hidden whole and shown whole was not touched.
        let was = s.selected_diagram().unwrap().1;
        hide(&mut s, cols.clone(), true);
        hide(&mut s, 0..cols.end + 1, false);
        s.select_drawing(Some(id));
        assert!(Arc::ptr_eq(&s.selected_diagram().unwrap().1, &was));
    }

    /// Sheets sized as a group each have their own diagrams laid out, and
    /// one step takes all of it back.
    #[test]
    fn grouped_sheets_lay_out_their_own_diagrams() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Bars, "Plan\nBuild").unwrap();
        let one = s.sheet();
        let two = s.book.duplicate_sheet(one).unwrap();
        let kinds = |s: &GridState| -> Vec<DrawingKind> {
            let on = |sheet| s.book.drawings(sheet).map(|d| d.kind.clone());
            [one, two].into_iter().flat_map(on).collect()
        };
        let was = kinds(&s);
        s.set_group(vec![one, two]);
        assert!(s.is_grouped());
        s.select(CellRef::new(0, 1), false);
        let steps = s.undo.len();
        s.set_selected_col_chars(60.);
        let now = kinds(&s);
        assert_eq!(now.len(), 2);
        assert_ne!(now[0], was[0], "the sheet shown");
        assert_ne!(now[1], was[1], "the other");
        assert_eq!(s.undo.len(), steps + 1);
        s.undo();
        assert_eq!(kinds(&s), was);
        s.redo();
        assert_eq!(kinds(&s), now);
    }

    /// Several columns apart are sized as one step, and each diagram is laid
    /// out for that once, whatever their number.
    #[test]
    fn many_columns_lay_many_diagrams_out_once() {
        let mut s = GridState::new(Book::new());
        for _ in 0..20 {
            s.insert_diagram(OwnLayout::Blocks, &"Word\n".repeat(40))
                .unwrap();
        }
        s.select_drawing(None);
        let areas = (0..30).map(|c| {
            let col = c * 2;
            CellRange::new(CellRef::new(0, col), CellRef::new(5, col))
        });
        let start = std::time::Instant::now();
        s.select(CellRef::new(0, 0), false);
        assert!(s.over_these(areas.collect(), |s| {
            s.set_selected_col_chars(12.);
            true
        }));
        let took = start.elapsed();
        eprintln!("sized in {took:?}");
        assert!(took.as_secs() < 5, "{took:?}");
    }

    #[test]
    fn a_diagram_that_does_not_size_with_cells_stays_as_it_is() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Bars, "Plan\nBuild").unwrap();
        let id = s.selected_diagram().unwrap().0;
        s.set_follows(Follows::Move);
        s.select_drawing(Some(id));
        let was = s.selected_diagram().unwrap().1;
        let before = s.col_width_setting(1);
        s.set_col_width(1, 300.);
        s.record_col_resize(1, before);
        s.select_drawing(Some(id));
        assert!(Arc::ptr_eq(&s.selected_diagram().unwrap().1, &was));
    }

    #[test]
    fn a_diagram_is_given_a_design_in_a_step() {
        use zcel_io::diagrams::{DesignNow, OwnColors, OwnStyle};
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Steps, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        for design in [
            Design::Colors(OwnColors::Colorful),
            Design::Style(OwnStyle::Strong),
            Design::RightToLeft(true),
            Design::Layout(OwnLayout::Cycle),
        ] {
            let before = s.selected_diagram().unwrap().1;
            s.design_diagram(design).unwrap();
            let after = s.selected_diagram().unwrap().1;
            assert_ne!(before, after, "{design:?}");
            // The same again is no step.
            s.design_diagram(design).unwrap();
            assert!(Arc::ptr_eq(&after, &s.selected_diagram().unwrap().1));
        }
        // As in Excel another layout goes the usual way, with the rest kept.
        let now = design_of(&s.selected_diagram().unwrap().1);
        let made = DesignNow {
            layout: Some(OwnLayout::Cycle),
            colors: Some(OwnColors::Colorful),
            style: Some(OwnStyle::Strong),
            right_to_left: false,
        };
        assert_eq!(now, made);
        for _ in 0..4 {
            s.undo();
        }
        s.select_drawing(Some(id));
        assert_eq!(s.selected_diagram().unwrap().1, was);
        s.undo();
        assert_eq!(s.drawings().count(), 0);
    }

    #[test]
    fn a_final_workbook_keeps_its_diagrams() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Cycle, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        let anchor = s.selected_drawing().unwrap().anchor;
        s.set_final(true);
        let _ = s.retype_diagram(id, "Other");
        let _ = s.insert_diagram(OwnLayout::Cycle, "More");
        s.select_drawing(Some(id));
        let _ = s.design_diagram(Design::RightToLeft(true));
        s.size_drawings(Some(900.), None);
        s.delete_drawing();
        assert_eq!(s.drawings().count(), 1);
        let now = s.book.drawing(s.sheet(), id).unwrap();
        assert_eq!(
            (&now.kind, now.anchor),
            (&DrawingKind::Diagram(was), anchor)
        );
    }

    #[test]
    fn a_protected_sheet_keeps_its_diagrams() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(OwnLayout::Cycle, "Plan\nBuild").unwrap();
        let (id, was) = s.selected_diagram().unwrap();
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        s.retype_diagram(id, "Other").unwrap();
        assert!(s.take_refusal().is_some());
        s.select_drawing(Some(id));
        s.design_diagram(Design::RightToLeft(true)).unwrap();
        s.size_drawings(Some(900.), None);
        let now = s.book.drawing(s.sheet(), id).unwrap();
        assert_eq!(now.kind, DrawingKind::Diagram(was));
        s.insert_diagram(OwnLayout::Cycle, "More").unwrap();
        assert_eq!(s.drawings().count(), 1);
    }
}
