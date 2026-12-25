//! Form controls worked and set in the grid: what a press changes, in the
//! control and in the cell it is linked to, is one undoable step.

use zcel_core::control::Control;
use zcel_core::{DrawingId, DrawingKind, SheetId, Work};

use super::drawings::DrawingStep;
use super::{Change, GridState};

impl GridState {
    /// A form control of the sheet shown, as its linked cell has it now.
    pub fn control(&self, id: DrawingId) -> Option<Control> {
        self.book.control(self.sheet, id)
    }

    /// Whether a drawing of the sheet shown is a form control.
    pub fn is_control(&self, id: DrawingId) -> bool {
        self.book
            .drawing(self.sheet, id)
            .is_some_and(|d| matches!(d.kind, DrawingKind::Control(_)))
    }

    /// Does something with a form control, as one step to undo. With
    /// `more` it goes on with the step before, as a spin button held down
    /// does. Says whether a step stands that more can go on with; `None`
    /// when the sheet's protection refused it.
    pub fn work_control(&mut self, id: DrawingId, work: Work, more: bool) -> Option<bool> {
        let sheet = self.sheet;
        // A control without a cell changes only itself, and the step that
        // holds how it was takes all that comes after.
        let alone = self.book.control_link(sheet, id).is_none();
        let stands = self.change_control(more, |book| book.work_control(sheet, id, work))?;
        Some(stands || (alone && self.undo.last().is_some_and(|c| c.drawings.is_some())))
    }

    /// Gives a form control other settings, and the place it follows its
    /// cells by, as one step to undo.
    pub fn format_control(
        &mut self,
        id: DrawingId,
        control: Control,
        anchor: zcel_core::Anchor,
    ) -> Option<bool> {
        let sheet = self.sheet;
        self.change_control(false, |book| {
            book.set_drawing_anchor(sheet, id, anchor);
            book.format_control(sheet, id, control)
        })
    }

    fn change_control(
        &mut self,
        more: bool,
        change: impl FnOnce(
            &mut zcel_core::Book,
        ) -> Vec<(SheetId, zcel_core::CellRef, zcel_core::CellInput)>,
    ) -> Option<bool> {
        let (view, refusals) = (self.view(), self.refusal_count());
        let before = DrawingStep::capture(self);
        let edits = change(&mut self.book);
        let same = self.book.drawing_snapshot() == before.0;
        if edits.is_empty() && same {
            return Some(more);
        }
        self.revision += 1;
        if more {
            return Some(true);
        }
        let linked = !edits.is_empty();
        self.push_change(Change {
            edits,
            drawings: (!same).then_some(before),
            ..Change::at(view)
        });
        // Without the cell's old value in it, the step cannot take what
        // comes after.
        (self.refusal_count() == refusals).then_some(linked)
    }

    /// Scrolls a list that is a form control so that `top` items are above
    /// the first it shows. Nothing to undo.
    pub fn scroll_control(&mut self, id: DrawingId, top: i32) {
        let Some(DrawingKind::Control(control)) =
            self.book.drawing(self.sheet, id).map(|d| &d.kind)
        else {
            return;
        };
        if control.top != top {
            let control = Control {
                top,
                ..Control::clone(control)
            };
            self.book.set_control(self.sheet, id, control);
            self.revision += 1;
        }
    }

    /// The formula a control keeps for the cells `text` names: a name as
    /// it is, a reference with `$` signs, and with its sheet when that is
    /// not the one shown. `None` when it names no cells.
    pub fn control_formula(&self, text: &str) -> Option<String> {
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        let (parsed, target) = self.reference_target(text);
        let (sheet, range) = target?;
        if matches!(parsed, Ok(zcel_core::formula::Expr::Name(_))) {
            return Some(text.to_owned());
        }
        let cell =
            |at: zcel_core::CellRef| format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
        let cells = if range.is_single() {
            cell(range.start)
        } else {
            format!("{}:{}", cell(range.start), cell(range.end))
        };
        Some(if sheet == self.sheet {
            cells
        } else {
            let name = zcel_core::formula::quote_sheet_name(self.book.sheet_name(sheet));
            format!("{name}!{cells}")
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use zcel_core::control::Checked;

    use super::*;

    fn state() -> GridState {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/form-controls.xlsx");
        GridState::new(zcel_io::load(&file).unwrap().book)
    }

    fn id(s: &GridState, name: &str) -> DrawingId {
        s.drawings().find(|d| d.name == name).unwrap().id
    }

    fn shown(s: &GridState, cell: &str) -> String {
        s.display(cell.parse().unwrap()).unwrap_or_default()
    }

    /// A spin button without a cell, held down, is one step too, and not
    /// one for each value it passes.
    #[test]
    fn a_control_without_a_cell_held_is_one_step() {
        let mut s = state();
        let spin = id(&s, "Spin");
        let anchor = s.drawings().find(|d| d.id == spin).unwrap().anchor;
        let alone = Control {
            link: None,
            ..s.control(spin).unwrap()
        };
        s.format_control(spin, alone, anchor).unwrap();
        let (steps, was) = (s.undo_len(), s.control(spin).unwrap().value);
        let mut more = false;
        for value in [25, 30, 35] {
            more = s.work_control(spin, Work::Value(value), more).unwrap();
        }
        assert_eq!(s.control(spin).unwrap().value, 35);
        assert_eq!(s.undo_len(), steps + 1);
        s.undo();
        assert_eq!(s.control(spin).unwrap().value, was);
    }

    #[test]
    fn a_control_worked_is_one_step_with_its_cell() {
        let mut s = state();
        let active = s.active();
        let check = id(&s, "Check mixed");
        assert_eq!(s.work_control(check, Work::Press, false), Some(true));
        assert_eq!(shown(&s, "K3"), "FALSE");
        s.undo();
        assert_eq!(s.control(check).unwrap().checked, Checked::Mixed);
        assert_eq!(shown(&s, "K3"), "#N/A");
        s.redo();
        assert_eq!(s.control(check).unwrap().checked, Checked::Off);
        // One that is held goes on with its step.
        let spin = id(&s, "Spin");
        let mut more = false;
        for value in [25, 30, 35] {
            more = s.work_control(spin, Work::Value(value), more).unwrap();
        }
        assert_eq!(shown(&s, "K12"), "35");
        s.undo();
        assert_eq!(shown(&s, "K12"), "20");
        s.redo();
        assert_eq!(shown(&s, "K12"), "35");
        assert_eq!(s.active(), active);
    }

    #[test]
    fn a_protected_sheet_lets_controls_be_worked_but_not_moved() {
        let mut s = state();
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        // Its linked cell is locked.
        let check = id(&s, "Check on");
        assert_eq!(s.work_control(check, Work::Press, false), None);
        assert_eq!(shown(&s, "K2"), "TRUE");
        assert_eq!(s.control(check).unwrap().checked, Checked::On);
        // One linked to no cell can be worked.
        let free = id(&s, "Check raised");
        assert!(s.work_control(free, Work::Press, false).is_some());
        assert_eq!(s.control(free).unwrap().checked, Checked::On);
        // It is locked: not selected, and not moved.
        s.select_drawing(Some(free));
        assert!(s.selected_drawing().is_none());
        let to = |s: &GridState, id| {
            let rect = s.anchor_rect(&s.book.drawing(s.sheet, id).unwrap().anchor);
            crate::state::Rect {
                x: rect.x + 30.,
                ..rect
            }
        };
        let was = s.book.drawing(s.sheet, free).unwrap().anchor;
        s.place_drawing(free, to(&s, free));
        assert_eq!(s.book.drawing(s.sheet, free).unwrap().anchor, was);
        assert!(s.take_refusal().is_some());
        // One that Excel's user unlocked is.
        let unlocked = id(&s, "Locked off");
        s.select_drawing(Some(unlocked));
        assert!(s.move_drawings(30., 0.));
        assert!(s.delete_drawing());
        assert!(s.control(unlocked).is_none() && s.take_refusal().is_none());
    }

    /// The eye beside a control in the Selection Pane.
    #[test]
    fn a_control_is_hidden_and_shown() {
        let mut s = state();
        let spin = id(&s, "Spin");
        let hidden = |s: &GridState| s.book.drawing(s.sheet, spin).unwrap().hidden;
        assert!(s.show_drawing(spin, false) && hidden(&s));
        s.undo();
        assert!(!hidden(&s));
        s.show_drawings(false);
        assert!(s.drawings().all(|d| d.hidden));
        assert!(s.show_drawing(spin, true) && !hidden(&s));
    }

    #[test]
    fn a_control_keeps_references_as_excel_writes_them() {
        let s = state();
        assert_eq!(s.control_formula("k5").as_deref(), Some("$K$5"));
        assert_eq!(s.control_formula("=A1:B2").as_deref(), Some("$A$1:$B$2"));
        assert_eq!(s.control_formula("1+1"), None);
        assert_eq!(s.control_formula("nosuchname"), None);
    }
}
