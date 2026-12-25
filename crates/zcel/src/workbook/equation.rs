//! Insert > Equation: an empty equation where text is being typed in a
//! shape, in the selected shape, or in a text box made for it. An equation
//! is typed in linear form (`a/b`, `x^2`, `\sqrt x`) and built up at each
//! space, the caret in what was built (`zcel_core::math::edit`).

use gpui::{Context, Div, Window, actions, prelude::*};
use zcel_core::math::edit::ZONE_TREE;
use zcel_core::math::linear::ZONE_END;
use zcel_core::shape::gallery::TEXT_BOX;

use super::Workbook;
use super::shape_text::in_equation;
use crate::state::Rect;

actions!(
    zcel,
    [
        /// Put an empty equation in the text of a shape.
        InsertEquation,
    ]
);

/// The size of the text box made for an equation, in pixels at 100%.
const BOX: (f32, f32) = (220., 48.);

impl Workbook {
    pub(super) fn equation_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertEquation, window, cx| {
            this.insert_equation(window, cx);
        }))
    }

    fn insert_equation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        if self.is_modal() || self.state.editor().is_some() {
            return;
        }
        if self.typing_shape().is_none() {
            let selected = self.state.selected_drawing().map(|d| d.id);
            let id = match selected.filter(|id| self.state.takes_text(*id)) {
                Some(id) => id,
                None => {
                    // A text box of its own, in the middle of what shows.
                    let zoom = self.state.zoom();
                    let (w, h) = (BOX.0 * zoom, BOX.1 * zoom);
                    let rect = Rect {
                        x: ((self.state.viewport_width() - w) / 2.).max(0.),
                        y: ((self.state.viewport_height() - h) / 3.).max(0.),
                        w,
                        h,
                    };
                    let mut made = false;
                    self.update(cx, |s| {
                        made = s.insert_shape(TEXT_BOX, rect, (false, false))
                    });
                    match self.state.selected_drawing().filter(|_| made) {
                        Some(new) => new.id,
                        None => return,
                    }
                }
            };
            if !self.type_in_shape(id, None, window, cx) {
                return;
            }
        }
        self.edit_shape_text(cx, |b| {
            // One equation is not put in another.
            if in_equation(b.text(), b.cursor()) || b.selection().is_some() {
                return;
            }
            b.insert(&format!("{ZONE_TREE}{ZONE_END}"));
            b.move_to(b.cursor() - ZONE_END.len_utf8(), false);
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;
    use zcel_core::math::Element;
    use zcel_core::math::linear::ZONE_START;
    use zcel_core::shape::ObjectKind;
    use zcel_core::{DrawingKind, math::Equation};

    use super::*;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| window.focus(&wb.focus, cx));
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The text of the only shape, and its equations.
    fn shape(wb: &Workbook) -> (String, Vec<Equation>) {
        let drawing = wb.state.drawings().next().unwrap();
        let DrawingKind::Shape(object) = &drawing.kind else {
            panic!("{:?}", drawing.kind);
        };
        let ObjectKind::Shape(shape) = &object.kind else {
            panic!("{:?}", object.kind);
        };
        let text = shape.text.as_ref().unwrap();
        let runs = text.paragraphs.iter().flat_map(|p| &p.runs);
        let equations = runs.filter_map(|r| r.math.as_deref().cloned()).collect();
        (text.plain(), equations)
    }

    #[gpui::test]
    fn an_equation_is_typed_in_a_text_box_made_for_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        // A text box is there, typed in, the caret in its empty equation.
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}{ZONE_END}"));
        assert!(equations[0].is_empty() && equations[0].display);
        assert!(wb.read_with(vcx, |wb, _| wb.typing_shape().is_some()));

        // What is typed is its linear form; a space builds up what is
        // before it: a name to its sign, and nothing else yet.
        vcx.simulate_input("x=");
        vcx.simulate_input("\\alpha");
        vcx.simulate_input(" ");
        vcx.simulate_input("/2");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/2{ZONE_END}"));
        let fractions = |equation: &Equation| {
            let all = equation.row.iter();
            all.filter(|e| matches!(e, Element::Fraction { .. }))
                .count()
        };
        assert_eq!(fractions(&equations[0]), 0);
        // The next space builds the fraction, in place: the shape holds
        // it built, and so does the text being typed, the caret after it.
        vcx.simulate_input(" ");
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [.., Element::Fraction { num, den, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert_eq!((num.len(), den.len()), (1, 1));
        vcx.simulate_input("+1");
        vcx.run_until_parked();
        let (typed, model) = wb.read_with(vcx, |wb, _| {
            let typing = wb.shape_tools.typing.as_ref().unwrap();
            let model = wb.state.shape_typed_text(typing.id).unwrap();
            (typing.text.text().to_owned(), model)
        });
        assert_eq!(typed, model);
        assert!(typed.starts_with(ZONE_TREE) && typed.ends_with(ZONE_END));
        let (text, _) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/2+1{ZONE_END}"));

        // The arrow keys go into the fraction: before the 1, before the
        // plus, then the end of the denominator, where a 3 is typed.
        vcx.simulate_keystrokes("left left left");
        vcx.simulate_input("3");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/23+1{ZONE_END}"));
        assert_eq!(fractions(&equations[0]), 1);
        // Backspace after the fraction selects it, and then takes it out.
        vcx.simulate_keystrokes("right backspace");
        vcx.run_until_parked();
        let (text, selected) = wb.read_with(vcx, |wb, _| {
            let typing = wb.shape_tools.typing.as_ref().unwrap();
            (shape(wb).0, typing.text.selection().is_some())
        });
        assert_eq!(text, format!("{ZONE_START}x=α/23+1{ZONE_END}"));
        assert!(selected);
        vcx.simulate_keystrokes("backspace");
        vcx.simulate_input("y");
        vcx.run_until_parked();
        let (text, _) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=y+1{ZONE_END}"));

        // Past the mark at its end, text goes on after it.
        vcx.simulate_keystrokes("right right right");
        vcx.simulate_input(" so");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=y+1{ZONE_END} so"));
        assert!(!equations[0].display);

        // All of it is one step.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!((text.as_str(), equations.len()), ("", 0));
    }

    #[gpui::test]
    fn an_equation_goes_where_text_is_typed_in_a_shape(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("right");
        vcx.simulate_input(" and ");
        vcx.run_until_parked();
        // In the shape being typed in, at the caret; not within another.
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("a^2");
        vcx.simulate_input(" ");
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let empty = format!("{ZONE_START}{ZONE_END}");
        assert_eq!(text, format!("{empty} and {ZONE_START}a^2{ZONE_END}"));
        assert_eq!(equations.len(), 2);
        assert!(matches!(equations[1].row[..], [Element::Script { .. }]));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 1);
        // A screen reader is told the text, the equations in linear form
        // and without the marks about them.
        let words = wb.read_with(vcx, |wb, _| {
            crate::workbook::drawings::shape_words(wb.state.drawings().next().unwrap())
        });
        assert_eq!(words.as_deref(), Some(" and a^2"));
    }
}
