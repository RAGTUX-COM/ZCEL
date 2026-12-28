//! What form controls do: each shows what the cell it is linked to holds,
//! and puts what is chosen in it there, as Excel does
//! (`tools/oracle/windows/make-form-controls.ps1` and
//! `click-form-controls.ps1` print Excel's answers).

use std::sync::Arc;

use super::{Addr, Book, Cell, CellInput, Content};
use crate::control::{Checked, Control, ControlKind, Picks};
use crate::formula::{self, Expr};
use crate::print::Measure;
use crate::shape::mark::Mark;
use crate::shape::{Object, Scene};
use crate::{CellError, CellRange, CellRef, CellValue, Drawing, DrawingId, DrawingKind, SheetId};

/// The most items a list offers.
const MAX_ITEMS: usize = 32_767;

/// How many items a list of the cells of `range` offers: every row is
/// one, the empty ones too.
fn item_count(range: CellRange) -> usize {
    ((range.end.row - range.start.row) as usize + 1).min(MAX_ITEMS)
}

/// How a press on an item of a list that takes several counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// It alone.
    Only,
    /// Put in or taken out.
    Toggle,
    /// Everything from the one pressed last.
    Through,
}

/// What is done with a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// A press on a check box or an option button.
    Press,
    /// An item of a list, counted from one.
    Item(i32, Pick),
    /// A spin button or a scroll bar given a value.
    Value(i32),
}

/// What cells held, for [`Book::apply_inputs`] to put back.
type Held = Vec<(SheetId, CellRef, CellInput)>;

impl Book {
    /// A control as it is now: what is chosen in it is what its linked
    /// cell says. A cell holding text that is no number, or an error other
    /// than #N/A, says nothing, and the control stays as it was.
    pub fn control(&self, sheet: SheetId, id: DrawingId) -> Option<Control> {
        let DrawingKind::Control(control) = &self.drawing(sheet, id)?.kind else {
            return None;
        };
        let mut now = Control::clone(control);
        if now.kind == ControlKind::Option {
            if let Some((group, place)) = self.grid(sheet)?.drawings.list().option_group(id)
                && let Some(n) = group
                    .link
                    .as_deref()
                    .and_then(|f| self.linked_number(sheet, f))
            {
                now.checked = if n == place as f64 + 1. {
                    Checked::On
                } else {
                    Checked::Off
                };
            }
            return Some(now);
        }
        let Some(link) = now.link.clone() else {
            return Some(now);
        };
        match now.kind {
            ControlKind::Check => {
                let held = self
                    .control_target(sheet, &link)
                    .map(|(s, r)| self.get(s, r.start));
                now.checked = if held == Some(Some(&CellValue::Error(CellError::NA))) {
                    Checked::Mixed
                } else {
                    match self.linked_number(sheet, &link) {
                        Some(0.) => Checked::Off,
                        Some(_) => Checked::On,
                        None => now.checked,
                    }
                };
            }
            ControlKind::Spin | ControlKind::Scroll => {
                if let Some(n) = self.linked_number(sheet, &link) {
                    now.value = now.clamped(n as i32);
                }
            }
            // A list that takes several is not read from its cell.
            ControlKind::List | ControlKind::Drop if now.picks == Picks::Single => {
                if let Some(n) = self.linked_number(sheet, &link) {
                    let count = self.control_item_count(sheet, &now);
                    now.value = (n as i32).clamp(0, count as i32);
                }
            }
            _ => {}
        }
        Some(now)
    }

    /// The whole number at or below what the first cell of `link` holds:
    /// nothing and #N/A count as 0; another error, and text that is no
    /// number, as none, and leave a control as it was.
    fn linked_number(&self, sheet: SheetId, link: &str) -> Option<f64> {
        let (s, range) = self.control_target(sheet, link)?;
        match self.get(s, range.start) {
            None | Some(CellValue::Error(CellError::NA) | CellValue::Picture(_)) => Some(0.),
            Some(CellValue::Error(_)) => None,
            Some(CellValue::Number(n)) => Some(n.floor()),
            Some(CellValue::Bool(b)) => Some(f64::from(u8::from(*b))),
            Some(CellValue::Text(text)) => match CellValue::parse_input(text) {
                Some(CellValue::Number(n)) => Some(n.floor()),
                _ => None,
            },
        }
    }

    /// The cells a control's formula names, a reference or a name.
    pub fn control_target(&self, sheet: SheetId, formula: &str) -> Option<(SheetId, CellRange)> {
        let formula = formula.strip_prefix('=').unwrap_or(formula);
        let target = match formula::parse_with(formula, &|n| self.worksheet_by_name(n)).ok()? {
            Expr::Ref(at) => (sheet, CellRange::single(at)),
            Expr::Range(range) => (sheet, range),
            Expr::SheetRef(s, range) => (s, range),
            Expr::Name(name) => self.name_target(sheet, &name)?,
            _ => return None,
        };
        self.contains_sheet(target.0).then_some(target)
    }

    /// How many items a list offers, told without making them.
    pub fn control_item_count(&self, sheet: SheetId, control: &Control) -> usize {
        if !matches!(control.kind, ControlKind::List | ControlKind::Drop) {
            return 0;
        }
        let range = control.range.as_deref();
        match range.and_then(|f| self.control_target(sheet, f)) {
            Some((_, range)) => item_count(range),
            None => control.items.len(),
        }
    }

    /// The items a list offers: what the cells of its range show, its
    /// first column if there are more.
    pub fn control_items(&self, sheet: SheetId, control: &Control) -> Vec<String> {
        if !matches!(control.kind, ControlKind::List | ControlKind::Drop) {
            return Vec::new();
        }
        let Some((s, range)) = control
            .range
            .as_deref()
            .and_then(|f| self.control_target(sheet, f))
        else {
            return control.items.clone();
        };
        // Every cell of the range is one, the empty ones too; past the
        // sheet's cells they need no looking up.
        let count = item_count(range);
        let last = self.used_range(s).map(|u| u.end.row);
        let mut items: Vec<String> = (range.start.row..=range.end.row)
            .take(count)
            .take_while(|row| last.is_some_and(|last| *row <= last))
            .map(|row| {
                self.display(s, CellRef::new(row, range.start.col))
                    .unwrap_or_default()
            })
            .collect();
        items.resize(count, String::new());
        items
    }

    /// The option buttons that go together with `id`, itself among them,
    /// in the order they are numbered: those in the same group box, or
    /// those in none.
    fn option_group(&self, sheet: SheetId, id: DrawingId) -> Vec<(DrawingId, Arc<Control>)> {
        let Some((group, _)) = self
            .grid(sheet)
            .and_then(|g| g.drawings.list().option_group(id))
        else {
            return Vec::new();
        };
        let control = |id: &DrawingId| match &self.drawing(sheet, *id)?.kind {
            DrawingKind::Control(control) => Some((*id, control.clone())),
            _ => None,
        };
        group.members.iter().filter_map(control).collect()
    }

    /// The formula of the cell a control is linked to; the option buttons
    /// of a group have one between them.
    pub fn control_link(&self, sheet: SheetId, id: DrawingId) -> Option<String> {
        let DrawingKind::Control(control) = &self.drawing(sheet, id)?.kind else {
            return None;
        };
        if control.kind != ControlKind::Option {
            return control.link.clone();
        }
        let (group, _) = self.grid(sheet)?.drawings.list().option_group(id)?;
        group.link.clone()
    }

    /// Whether a drawing is the first option button of its group.
    pub fn starts_option_group(&self, sheet: SheetId, id: DrawingId) -> bool {
        self.grid(sheet)
            .and_then(|g| g.drawings.list().option_group(id))
            .is_some_and(|(_, place)| place == 0)
    }

    /// Does something with a control: what is chosen in it changes, and
    /// the cell it is linked to holds it. Returns what that cell held.
    pub fn work_control(&mut self, sheet: SheetId, id: DrawingId, work: Work) -> Held {
        let Some(mut control) = self.control(sheet, id) else {
            return Vec::new();
        };
        let mut link = control.link.clone();
        let count = self.control_item_count(sheet, &control) as i32;
        // The number a list that takes several has from its cell.
        let number = link.as_deref().and_then(|f| self.linked_number(sheet, f));
        let number = number.map_or(0., |n| n.clamp(0., f64::from(count)));
        let value = match (control.kind, work) {
            (ControlKind::Check, Work::Press) => {
                let on = control.checked == Checked::Off;
                control.checked = if on { Checked::On } else { Checked::Off };
                CellValue::Bool(on)
            }
            (ControlKind::Option, Work::Press) => {
                let group = self.option_group(sheet, id);
                let Some(place) = group.iter().position(|(d, _)| *d == id) else {
                    return Vec::new();
                };
                link = group.iter().find_map(|(_, c)| c.link.clone());
                for (other, c) in &group {
                    if *other != id && c.checked != Checked::Off {
                        let mut off = Control::clone(c);
                        off.checked = Checked::Off;
                        self.set_control(sheet, *other, off);
                    }
                }
                control.checked = Checked::On;
                CellValue::number(place as f64 + 1.)
            }
            (ControlKind::List | ControlKind::Drop, Work::Item(item, pick))
                if (1..=count).contains(&item) =>
            {
                if control.picks == Picks::Single {
                    control.value = item;
                    CellValue::number(f64::from(item))
                } else {
                    match pick {
                        Pick::Only => control.picked = vec![item],
                        Pick::Toggle if control.is_picked(item) => {
                            control.picked.retain(|i| *i != item);
                        }
                        Pick::Toggle => control.picked.push(item),
                        Pick::Through => {
                            let from = control.value.clamp(1, count);
                            control.picked = (from.min(item)..=from.max(item)).collect();
                        }
                    }
                    control.picked.sort_unstable();
                    // Where a run of them with Shift starts.
                    if pick != Pick::Through {
                        control.value = item;
                    }
                    // Its cell never says which: it keeps its number.
                    CellValue::number(number)
                }
            }
            (ControlKind::Spin | ControlKind::Scroll, Work::Value(value)) => {
                control.value = control.clamped(value);
                CellValue::number(f64::from(control.value))
            }
            _ => return Vec::new(),
        };
        self.set_control(sheet, id, control);
        self.tell_linked(sheet, link.as_deref(), value)
    }

    /// Puts `value` in the cell a control is linked to, and returns what
    /// that held.
    fn tell_linked(&mut self, sheet: SheetId, link: Option<&str>, value: CellValue) -> Held {
        let Some((s, range)) = link.and_then(|f| self.control_target(sheet, f)) else {
            return Vec::new();
        };
        let addr = Addr {
            sheet: s,
            at: range.start,
        };
        let is_formula = self
            .cell(addr)
            .is_some_and(|c| !matches!(c.content, Content::Value(_)));
        if !is_formula && self.get(s, range.start) == Some(&value) {
            return Vec::new();
        }
        let old = self
            .cell(addr)
            .map_or_else(|| CellInput::Typed(String::new()), Cell::to_input);
        let text = value.to_string();
        self.write(addr, &text, Some((Content::Value(value), None)));
        self.recalculate_written(&[addr]);
        vec![(s, range.start, old)]
    }

    /// Gives a control the settings `new` has. The option buttons of a
    /// group have one linked cell between them. A cell newly linked takes
    /// what is chosen in the control, not the other way round. Returns
    /// what that cell held.
    pub fn format_control(&mut self, sheet: SheetId, id: DrawingId, mut new: Control) -> Held {
        let link = new.link.clone();
        new.value = match new.kind {
            ControlKind::Spin | ControlKind::Scroll => new.clamped(new.value),
            ControlKind::List | ControlKind::Drop => {
                let count = self.control_item_count(sheet, &new) as i32;
                new.picked.retain(|i| *i <= count);
                new.value.min(count)
            }
            _ => new.value,
        };
        let value = match new.kind {
            ControlKind::Check => Some(match new.checked {
                Checked::Off => CellValue::Bool(false),
                Checked::On => CellValue::Bool(true),
                Checked::Mixed => CellValue::Error(CellError::NA),
            }),
            ControlKind::Option => {
                let group = self.option_group(sheet, id);
                // As they are before any of them has the new link.
                let chosen = self
                    .control_link(sheet, id)
                    .and_then(|f| self.linked_number(sheet, &f));
                let mut on = 0;
                for (place, (other, c)) in group.iter().enumerate() {
                    let is = *other == id;
                    let now = match chosen {
                        Some(n) if n == place as f64 + 1. => Checked::On,
                        Some(_) => Checked::Off,
                        None => c.checked,
                    };
                    let checked = match (is, new.checked) {
                        (true, now) => now,
                        (false, Checked::On) => Checked::Off,
                        (false, _) => now,
                    };
                    if checked == Checked::On {
                        on = place + 1;
                    }
                    if !is {
                        let mut other_new = Control::clone(c);
                        // The first of them holds the link.
                        other_new.link = link.clone().filter(|_| place == 0);
                        other_new.checked = checked;
                        self.set_control(sheet, *other, other_new);
                    } else if place > 0 {
                        new.link = None;
                    }
                }
                Some(CellValue::number(on as f64))
            }
            ControlKind::Spin | ControlKind::Scroll => {
                Some(CellValue::number(f64::from(new.value)))
            }
            ControlKind::List | ControlKind::Drop if new.picks == Picks::Single => {
                Some(CellValue::number(f64::from(new.value)))
            }
            _ => None,
        };
        // A list that shows what its cell says leaves the cell alone, a
        // formula in it too; the other controls write theirs, as in Excel.
        let lists = matches!(new.kind, ControlKind::List | ControlKind::Drop);
        self.set_control(sheet, id, new);
        if lists
            && let (Some(link), Some(CellValue::Number(n))) = (link.as_deref(), &value)
            && self.linked_number(sheet, link) == Some(*n)
        {
            return Vec::new();
        }
        // An empty cell says off, none and nothing already.
        let empty = link
            .as_deref()
            .and_then(|f| self.control_target(sheet, f))
            .is_some_and(|(s, range)| self.get(s, range.start).is_none());
        match value {
            Some(CellValue::Bool(false)) if empty => Vec::new(),
            Some(CellValue::Number(0.)) if empty => Vec::new(),
            Some(value) => self.tell_linked(sheet, link.as_deref(), value),
            None => Vec::new(),
        }
    }

    /// Puts `control` in place of the one drawing `id` is. Says whether it
    /// is one.
    pub fn set_control(&mut self, sheet: SheetId, id: DrawingId, control: Control) -> bool {
        match self.drawing_mut(sheet, id) {
            Some(drawing) if matches!(drawing.kind, DrawingKind::Control(_)) => {
                drawing.kind = DrawingKind::Control(Arc::new(control));
                true
            }
            _ => false,
        }
    }

    /// The size in pixels at 100% the shape `drawing` of `size` has when it
    /// is made to fit its text, if it is to be (see [`Object::grown`]).
    pub fn grown_shape(
        &self,
        sheet: SheetId,
        drawing: &Drawing,
        size: (f64, f64),
        measure: &dyn Measure,
    ) -> Option<(f64, f64)> {
        let DrawingKind::Shape(object) = &drawing.kind else {
            return None;
        };
        self.with_scene(sheet, measure, |scene| object.grown(size, scene))
    }

    /// What draws the shape or the control `drawing` is, `size` pixels big
    /// at 100%; `None` for any other drawing.
    pub fn drawing_marks(
        &self,
        sheet: SheetId,
        drawing: &Drawing,
        size: (f64, f64),
        measure: &dyn Measure,
    ) -> Option<Vec<Mark>> {
        match &drawing.kind {
            DrawingKind::Shape(object) | DrawingKind::Picture(object) => {
                Some(self.shape_marks(sheet, object, size, measure))
            }
            DrawingKind::Diagram(diagram) => {
                let object = &diagram.object;
                let draw = |scene: &Scene<'_>| object.in_box(size, scene).draw(size, scene);
                Some(self.with_scene(sheet, measure, draw))
            }
            DrawingKind::Control(control) => {
                let now = self.control(sheet, drawing.id);
                let control = now.as_ref().unwrap_or(control);
                let items = self.control_items(sheet, control);
                Some(self.with_scene(sheet, measure, |scene| control.draw(size, &items, scene)))
            }
            DrawingKind::Embedded(embedded) => {
                let object = Object::of_picture(embedded.picture.clone()?);
                Some(self.shape_marks(sheet, &object, size, measure))
            }
            DrawingKind::Signature(line) => Some(match &line.picture {
                Some(picture) => {
                    let object = Object::of_picture(picture.clone());
                    self.shape_marks(sheet, &object, size, measure)
                }
                None => crate::signature::signature_marks(&line.setup, size),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Anchor, Follows, LoadedDrawing, Marker};

    fn anchor(col: u32, row: u32, cols: u32, rows: u32) -> Anchor {
        Anchor::TwoCell {
            from: Marker::new(col, 0, row, 0),
            to: Marker::new(col + cols, 0, row + rows, 0),
            follows: Follows::Move,
            size: None,
        }
    }

    /// A book whose first sheet has these controls, numbered from one.
    fn book(controls: Vec<(Control, Anchor)>) -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..5 {
            let name = ["Apple", "Banana", "Cherry", "Damson", "Fig"][row as usize];
            book.set_input(sheet, CellRef::new(row, 25), name).unwrap();
        }
        let loaded = controls
            .into_iter()
            .map(|(control, anchor)| LoadedDrawing {
                name: String::new(),
                description: None,
                anchor,
                kind: DrawingKind::Control(Arc::new(control)),
                hidden: false,
                xml: Arc::from(""),
            })
            .collect();
        book.load_drawings(sheet, loaded);
        (book, sheet)
    }

    fn linked(kind: ControlKind, link: &str) -> Control {
        Control {
            link: Some(link.to_owned()),
            range: matches!(kind, ControlKind::List | ControlKind::Drop)
                .then(|| "$Z$1:$Z$5".to_owned()),
            ..Control::new(kind)
        }
    }

    fn shown(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.display(sheet, cell.parse().unwrap())
            .unwrap_or_default()
    }

    #[test]
    fn a_check_box_and_its_cell_say_the_same() {
        let check = linked(ControlKind::Check, "$K$1");
        let (mut book, sheet) = book(vec![(check, anchor(0, 0, 1, 1))]);
        let id = DrawingId(1);
        let is = |book: &Book| book.control(sheet, id).unwrap().checked;
        assert_eq!(is(&book), Checked::Off);
        let held = book.work_control(sheet, id, Work::Press);
        assert_eq!(held.len(), 1);
        assert_eq!(
            (is(&book), &*shown(&book, sheet, "K1")),
            (Checked::On, "TRUE")
        );
        // What Excel makes of a cell set by hand.
        for (input, then) in [
            ("=NA()", Checked::Mixed),
            ("5", Checked::On),
            ("0.4", Checked::Off),
            ("TRUE", Checked::On),
            ("0.9", Checked::Off),
            ("-0.4", Checked::On),
            ("'-0.4", Checked::On),
            // Another error leaves it as it was.
            ("=1/0", Checked::On),
            ("0", Checked::Off),
            ("", Checked::Off),
        ] {
            book.set_input(sheet, "K1".parse().unwrap(), input).unwrap();
            assert_eq!(is(&book), then, "{input}");
        }
        // A mixed one is taken off.
        book.set_input(sheet, "K1".parse().unwrap(), "=NA()")
            .unwrap();
        book.work_control(sheet, id, Work::Press);
        assert_eq!(
            (is(&book), &*shown(&book, sheet, "K1")),
            (Checked::Off, "FALSE")
        );
        // Text says nothing.
        book.work_control(sheet, id, Work::Press);
        book.set_input(sheet, "K1".parse().unwrap(), "x").unwrap();
        assert_eq!(is(&book), Checked::On);
    }

    #[test]
    fn option_buttons_are_numbered_in_their_group() {
        let option = |link: Option<&str>| Control {
            link: link.map(str::to_owned),
            ..Control::new(ControlKind::Option)
        };
        let (mut book, sheet) = book(vec![
            (Control::new(ControlKind::GroupBox), anchor(0, 0, 4, 10)),
            (option(Some("$K$5")), anchor(1, 1, 1, 1)),
            (option(Some("$K$7")), anchor(6, 1, 1, 1)),
            (option(None), anchor(1, 3, 1, 1)),
            (option(None), anchor(6, 3, 1, 1)),
        ]);
        let on = |book: &Book| -> Vec<u32> {
            (2..=5)
                .filter(|n| {
                    let control = book.control(sheet, DrawingId(*n)).unwrap();
                    control.checked == Checked::On
                })
                .collect()
        };
        assert!(on(&book).is_empty());
        book.work_control(sheet, DrawingId(4), Work::Press);
        assert_eq!((on(&book), &*shown(&book, sheet, "K5")), (vec![4], "2"));
        book.work_control(sheet, DrawingId(3), Work::Press);
        assert_eq!((on(&book), &*shown(&book, sheet, "K7")), (vec![3, 4], "1"));
        // Pressed again it stays, and nothing is written.
        assert!(
            book.work_control(sheet, DrawingId(3), Work::Press)
                .is_empty()
        );
        book.set_input(sheet, "K5".parse().unwrap(), "1").unwrap();
        assert_eq!(on(&book), [2, 3]);
        book.set_input(sheet, "K5".parse().unwrap(), "9").unwrap();
        assert_eq!(on(&book), [3]);
    }

    /// A group box has the option buttons wholly in it, one with its very
    /// place too, and none it cuts.
    #[test]
    fn an_option_button_as_large_as_its_box_is_in_it() {
        let option = || Control {
            link: Some("$K$1".to_owned()),
            ..Control::new(ControlKind::Option)
        };
        let (mut book, sheet) = book(vec![
            (option(), anchor(6, 0, 1, 1)),
            (option(), anchor(0, 0, 5, 1)),
            (Control::new(ControlKind::GroupBox), anchor(0, 0, 4, 1)),
            (option(), anchor(0, 0, 4, 1)),
        ]);
        book.work_control(sheet, DrawingId(4), Work::Press);
        assert_eq!(shown(&book, sheet, "K1"), "1");
        book.work_control(sheet, DrawingId(2), Work::Press);
        assert_eq!(shown(&book, sheet, "K1"), "2");
    }

    #[test]
    fn a_cell_newly_linked_takes_what_the_control_says() {
        let mut on = linked(ControlKind::Check, "$K$1");
        on.checked = Checked::On;
        let option = linked(ControlKind::Option, "$K$2");
        let plain = Control::new(ControlKind::Option);
        let (mut book, sheet) = book(vec![
            (on, anchor(0, 0, 1, 1)),
            (option, anchor(0, 1, 1, 1)),
            (plain, anchor(0, 2, 1, 1)),
            (linked(ControlKind::Spin, "$K$3"), anchor(0, 3, 1, 1)),
        ]);
        book.set_input(sheet, "K1".parse().unwrap(), "TRUE")
            .unwrap();
        let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
        let relink = |book: &mut Book, id, link: &str, checked| {
            let mut new = book.control(sheet, id).unwrap();
            new.link = Some(link.to_owned());
            new.checked = checked;
            book.format_control(sheet, id, new)
        };
        relink(&mut book, ids[0], "$M$1", Checked::On);
        assert_eq!(shown(&book, sheet, "M1"), "TRUE");
        relink(&mut book, ids[0], "$M$1", Checked::Mixed);
        assert_eq!(shown(&book, sheet, "M1"), "#N/A");
        relink(&mut book, ids[0], "$M$9", Checked::Off);
        assert_eq!(shown(&book, sheet, "M9"), "");
        // Linked through the second, the group has the new cell.
        relink(&mut book, ids[2], "$M$2", Checked::On);
        assert_eq!(shown(&book, sheet, "M2"), "2");
        book.work_control(sheet, ids[1], Work::Press);
        assert_eq!(shown(&book, sheet, "M2"), "1");
        let mut bar = book.control(sheet, ids[3]).unwrap();
        (bar.min, bar.max, bar.value) = (5, 20, 40);
        book.format_control(sheet, ids[3], bar);
        assert_eq!(shown(&book, sheet, "K3"), "20");
    }

    /// Read from Excel with CHECKBOX.PROPERTIES, SCROLLBAR.PROPERTIES and
    /// LISTBOX.PROPERTIES on controls whose cell holds a formula.
    #[test]
    fn a_list_formatted_as_it_was_leaves_the_formula_in_its_cell() {
        for (kind, stays) in [
            (ControlKind::Drop, true),
            (ControlKind::List, true),
            (ControlKind::Spin, false),
            (ControlKind::Check, false),
        ] {
            let (mut book, sheet) = book(vec![(linked(kind, "$K$1"), anchor(0, 0, 1, 1))]);
            book.set_input(sheet, "K1".parse().unwrap(), "=1+1")
                .unwrap();
            let id = DrawingId(1);
            let control = book.control(sheet, id).unwrap();
            let edits = book.format_control(sheet, id, control.clone());
            assert_eq!(edits.is_empty(), stays, "{kind:?}");
            // Another item is written.
            if stays {
                let other = Control {
                    value: 3,
                    ..control
                };
                assert_eq!(book.format_control(sheet, id, other).len(), 1);
                assert_eq!(shown(&book, sheet, "K1"), "3");
            }
        }
    }

    #[test]
    fn lists_put_the_number_of_the_item_in_their_cell() {
        let multi = Control {
            picks: Picks::Extended,
            ..linked(ControlKind::List, "$K$9")
        };
        let (mut book, sheet) = book(vec![
            (linked(ControlKind::Drop, "$K$8"), anchor(0, 0, 1, 1)),
            (multi, anchor(0, 5, 1, 5)),
        ]);
        let (drop, list) = (DrawingId(1), DrawingId(2));
        book.work_control(sheet, drop, Work::Item(4, Pick::Only));
        assert_eq!(shown(&book, sheet, "K8"), "4");
        let control = book.control(sheet, drop).unwrap();
        let items = book.control_items(sheet, &control);
        assert_eq!(items[control.value as usize - 1], "Damson");
        for (input, item) in [("20", 5), ("-3", 0), ("2.9", 2), ("'3", 3), ("=NA()", 0)] {
            book.set_input(sheet, "K8".parse().unwrap(), input).unwrap();
            assert_eq!(book.control(sheet, drop).unwrap().value, item, "{input}");
        }
        assert!(
            book.work_control(sheet, drop, Work::Item(6, Pick::Only))
                .is_empty()
        );
        // One that takes several leaves the number its cell has, made one
        // a list of its length can have.
        let picked = |book: &Book| book.control(sheet, list).unwrap().picked;
        book.work_control(sheet, list, Work::Item(2, Pick::Only));
        assert_eq!((picked(&book), &*shown(&book, sheet, "K9")), (vec![2], "0"));
        book.work_control(sheet, list, Work::Item(4, Pick::Through));
        assert_eq!(picked(&book), [2, 3, 4]);
        book.work_control(sheet, list, Work::Item(3, Pick::Toggle));
        assert_eq!(picked(&book), [2, 4]);
        for (input, then) in [
            ("3", "3"),
            ("7", "5"),
            ("2.7", "2"),
            ("-1", "0"),
            ("x", "0"),
        ] {
            book.set_input(sheet, "K9".parse().unwrap(), input).unwrap();
            book.work_control(sheet, list, Work::Item(1, Pick::Only));
            assert_eq!(shown(&book, sheet, "K9"), then, "{input}");
        }
    }

    #[test]
    fn a_list_has_an_item_for_every_cell_of_its_range() {
        let list = |range: &str| Control {
            range: Some(range.to_owned()),
            ..linked(ControlKind::List, "$K$1")
        };
        let ranges = ["$Z$1:$Z$20", "$Z:$Z", "$Y$1:$Y$10", "$Z$4:$AA$6"];
        let controls = ranges.map(|r| (list(r), anchor(0, 0, 1, 1)));
        let (mut book, sheet) = book(controls.into());
        for (id, count) in [(1, 20), (2, 32_767), (3, 10), (4, 3)] {
            let control = book.control(sheet, DrawingId(id)).unwrap();
            assert_eq!(book.control_items(sheet, &control).len(), count, "{id}");
            assert_eq!(book.control_item_count(sheet, &control), count, "{id}");
        }
        // An empty one can be chosen.
        book.work_control(sheet, DrawingId(1), Work::Item(12, Pick::Only));
        assert_eq!(shown(&book, sheet, "K1"), "12");
    }

    #[test]
    fn bars_keep_to_their_ends() {
        let spin = Control {
            min: 5,
            max: 50,
            step: 5,
            value: 20,
            ..linked(ControlKind::Spin, "$K$12")
        };
        let (mut book, sheet) = book(vec![(spin, anchor(0, 0, 1, 1))]);
        let id = DrawingId(1);
        let value = |book: &Book| book.control(sheet, id).unwrap().value;
        assert_eq!(value(&book), 5, "an empty cell is 0");
        book.work_control(sheet, id, Work::Value(60));
        assert_eq!((value(&book), &*shown(&book, sheet, "K12")), (50, "50"));
        for (input, then) in [("7.9", 7), ("500", 50), ("-4", 5), ("'9", 9)] {
            book.set_input(sheet, "K12".parse().unwrap(), input)
                .unwrap();
            assert_eq!(value(&book), then, "{input}");
        }
        // Rows put in above the cell take the link along.
        book.edit_lines(sheet, crate::LineEdit::insert(crate::Axis::Rows, 0, 2))
            .unwrap();
        let control = book.control(sheet, id).unwrap();
        assert_eq!(control.link.as_deref(), Some("$K$14"));
    }

    /// A sheet with thousands of option buttons in boxes is drawn many
    /// times a second, and each of them asks which go together.
    #[test]
    fn many_option_buttons_are_told_apart_at_once() {
        let mut book = Book::new();
        let sheet = book.sheet_ids()[0];
        let control = |kind| DrawingKind::Control(Arc::new(Control::new(kind)));
        let one = |n: u32, kind, size| LoadedDrawing {
            name: format!("D{n}"),
            description: None,
            anchor: anchor(1, n * 10 + 5 - size, 1 + size, 1 + 2 * size),
            kind: control(kind),
            hidden: false,
            xml: "<a/>".into(),
        };
        let all = (0..3000).flat_map(|n| {
            [
                one(n, ControlKind::GroupBox, 2),
                one(n, ControlKind::Option, 0),
            ]
        });
        book.load_drawings(sheet, all.collect());
        let ids: Vec<DrawingId> = book.drawings(sheet).map(|d| d.id).collect();
        let started = std::time::Instant::now();
        for id in &ids {
            book.control(sheet, *id).unwrap();
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        // Each is alone in its box, until they are all in none.
        assert!(book.starts_option_group(sheet, ids[5999]));
        for id in ids.iter().step_by(2) {
            book.remove_drawing(sheet, *id);
        }
        assert!(!book.starts_option_group(sheet, ids[5999]));
        assert!(book.starts_option_group(sheet, ids[1]));
    }
}
