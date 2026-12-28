//! Cells picked on the sheet for a box of a dialog. A box that takes a
//! reference is made with [`Workbook::dialog_ref_field`]; while it is the
//! current one the sheet stays in reach under the dialog, and a press on a
//! cell, a header or a sheet's tab, a drag, and the arrows write into it
//! (`state/range_pick.rs` says what). F2 gives the arrows to the caret and
//! back. The button in the box folds the dialog away to that one box, as
//! Excel's does, until Enter, Escape or the button again.
//!
//! No dialog knows of any of this: the box drawn as current says how it
//! takes cells ([`Offer`]), and the presses go to it.

use gpui::accesskit::Role;
use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use zcel_core::{CellRange, Direction, DrawingId, SheetId};

use super::a11y_shell::{Access, Press, on_press};
use super::controls::{self, Glyph};
use super::formula_aids::ToggleAbsolute;
use super::text_input::TextTarget;
use super::{
    Cancel, Confirm, EditCell, JumpDown, JumpLeft, JumpRight, JumpSelectDown, JumpSelectLeft,
    JumpSelectRight, JumpSelectUp, JumpUp, MoveDown, MoveLeft, MoveRight, MoveUp, SelectDown,
    SelectLeft, SelectRight, SelectUp, Workbook, dialog,
};
use crate::state::{BoxStyle, Home, Picked, RangePick, Reach};

/// The key context of a dialog folded away.
const FOLDED_CONTEXT: &str = "FoldedDialog";

/// A dialog's panel as it was drawn: its title, width and distance from
/// the window's top.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shown {
    pub dialog: usize,
    pub title: SharedString,
    pub width: f32,
    pub top: f32,
}

/// The box that takes the cells picked now.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Offer {
    pub target: TextTarget,
    pub name: SharedString,
    pub style: BoxStyle,
    /// The dialog it is in, of those the frame drew; none for a box of a
    /// bar.
    pub dialog: Option<usize>,
}

/// A dialog folded away to one box.
struct Folded {
    offer: Offer,
    panel: Shown,
    /// The box's text before, for Escape.
    before: String,
    home: Home,
    drawings: Vec<DrawingId>,
    /// The control of the dialog that had the keyboard's focus.
    held: Option<(ElementId, bool)>,
}

#[derive(Default)]
pub(super) struct PickUi {
    offer: Option<Offer>,
    last: Option<RangePick>,
    folded: Option<Folded>,
    /// F2 was pressed: the arrows move the caret.
    typing: bool,
}

impl PickUi {
    /// The box the frame just drawn has current, if it takes cells;
    /// whether the sheet has come into reach or gone out of it.
    pub(super) fn set_offer(&mut self, offer: Option<Offer>) -> bool {
        let same = match (&self.offer, &offer) {
            (Some(a), Some(b)) => a.target == b.target && a.name == b.name,
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            self.last = None;
            self.typing = false;
        }
        let turned = self.offer.is_some() != offer.is_some();
        self.offer = offer;
        turned
    }

    /// Whether a press on the sheet goes into a dialog's box.
    pub(super) fn takes_cells(&self) -> bool {
        self.offer.is_some()
    }

    /// The arrows pick again, for a box entered that is told from the last
    /// by neither its text nor its name.
    pub(super) fn begin(&mut self) {
        self.last = None;
        self.typing = false;
    }

    pub(super) fn is_folded(&self) -> bool {
        self.folded.is_some()
    }
}

impl Workbook {
    /// A box of a dialog that takes a reference, and writes the cells
    /// picked for it in `style`: [`Workbook::dialog_field`] with the
    /// button that folds the dialog away. Without a style it takes no
    /// cells and is that field alone: a number among references.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dialog_ref_field(
        &self,
        target: TextTarget,
        name: &str,
        text: &str,
        current: bool,
        style: impl Into<Option<BoxStyle>>,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let Some(style) = style.into() else {
            return self.dialog_field(target, name, text, current, false, window, cx, enter);
        };
        let enter: Press = std::rc::Rc::new(enter);
        let entered = enter.clone();
        let field = self
            .dialog_field(target, name, text, current, false, window, cx, {
                move |this, window, cx| enter(this, window, cx)
            })
            .flex_1()
            .min_w(px(0.));
        let offer = Offer {
            target,
            name: dialog::field_name(name),
            style,
            dialog: dialog::drawn_now(),
        };
        if current && self.focus_of(target).is_focused(window) {
            dialog::offer(offer.clone());
        }
        let folded = self.range_pick.is_folded();
        let (says, glyph) = if folded {
            ("Expand Dialog", Glyph::ChevronDown)
        } else {
            ("Collapse Dialog", Glyph::ChevronUp)
        };
        let press: Press = std::rc::Rc::new(move |this, window, cx| {
            if folded {
                this.unfold_dialog(true, window, cx);
                return;
            }
            let focus = this.focus_of(target).clone();
            window.focus(&focus, cx);
            entered(this, window, cx);
            this.fold_dialog(offer.clone(), window, cx);
        });
        // Not a stop of Tab, as in Excel: the arrows pick without it.
        let label = format!("{says}: {}", dialog::field_name(name));
        let button = Access::new(Role::Button, label).apply(div().id("fold"));
        let button = on_press(button, cx, press.clone()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                press(this, window, cx);
            }),
        );
        let button = controls::button(button, controls::Button::Standard, false, false)
            .px_1()
            .child(controls::glyph(glyph, 10.));
        div()
            .id(SharedString::from(format!("reference: {name}")))
            .w_full()
            .flex()
            .items_center()
            .gap_0p5()
            .child(field)
            .child(controls::tooltip(button, says))
    }

    /// Folds the dialog of `offer` away to that box.
    fn fold_dialog(&mut self, offer: Offer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.dialog_keys.shown(offer.dialog) else {
            return;
        };
        let before = self.text_of(offer.target).map(|b| b.text().to_owned());
        self.range_pick.folded = Some(Folded {
            panel,
            before: before.unwrap_or_default(),
            home: self.state.pick_home(),
            drawings: self.state.selected_drawings(),
            held: self.dialog_keys.held(),
            offer: offer.clone(),
        });
        self.dialog_keys.enter_field();
        self.range_pick.set_offer(Some(offer));
        cx.defer_in(window, |_, _, cx| cx.notify());
        cx.notify();
    }

    /// Back to the dialog on its own sheet, with what was picked or, with
    /// `keep` false, the box as it was.
    pub(super) fn unfold_dialog(
        &mut self,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folded) = self.range_pick.folded.take() else {
            return;
        };
        let target = folded.offer.target;
        if !keep {
            self.range_pick.last = None;
            self.edit_text_of(target, cx, |b| {
                if b.text() != folded.before {
                    b.select_all();
                    b.insert(&folded.before);
                }
            });
        }
        self.apply(cx, |s| {
            if s.sheet() != folded.home.0 {
                s.show_for_picking(folded.home.0);
                s.select_drawings(&folded.drawings);
            }
        });
        self.dialog_keys.hold(folded.held);
        let focus = self.focus_of(target).clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Whether the dialog folded away is open still: one closed meanwhile
    /// is forgotten.
    pub(super) fn keep_folded(&mut self) -> bool {
        let target = self.range_pick.folded.as_ref().map(|f| f.offer.target);
        let open = target.is_some_and(|target| self.text_of(target).is_some());
        if !open {
            self.range_pick.folded = None;
        }
        open
    }

    /// The dialog folded away: its title, the box and the button that
    /// brings it back.
    pub(super) fn render_folded_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let folded = self.range_pick.folded.as_ref()?;
        let Offer {
            target,
            name,
            style,
            ..
        } = folded.offer.clone();
        let text = self.text_of(target).map_or("", |b| b.text());
        let Shown {
            title, width, top, ..
        } = folded.panel.clone();
        let field =
            self.dialog_ref_field(target, &name, text, true, style, window, cx, |_, _, _| {});
        let panel = dialog::panel(title, width, top, window, cx)
            .key_context(FOLDED_CONTEXT)
            .track_focus(self.focus_of(target))
            .child(field)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.unfold_dialog(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.unfold_dialog(false, window, cx);
            }));
        Some(div().child(self.text_keys(panel, target, cx)))
    }

    /// Where the references of the open dialog's box of `style` are
    /// counted from.
    fn pick_home(&self, style: BoxStyle) -> Home {
        style.home(match &self.range_pick.folded {
            Some(folded) => folded.home,
            None => self.state.pick_home(),
        })
    }

    /// Runs `pick` on the text of the box that takes cells, and leaves the
    /// keyboard there. False without such a box.
    fn pick_into(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        pick: impl FnOnce(
            &crate::state::GridState,
            &mut Option<RangePick>,
            &mut zcel_core::TextBuffer,
            BoxStyle,
            Home,
        ),
    ) -> bool {
        let Some(offer) = self.range_pick.offer.clone() else {
            return false;
        };
        let Some(mut buffer) = self.text_of(offer.target).cloned() else {
            return false;
        };
        let mut last = self.range_pick.last.take();
        let home = self.pick_home(offer.style);
        pick(&self.state, &mut last, &mut buffer, offer.style, home);
        self.range_pick.last = last;
        self.edit_text_of(offer.target, cx, |b| *b = buffer);
        self.dialog_keys.enter_field();
        let focus = self.focus_of(offer.target).clone();
        window.focus(&focus, cx);
        // The press does not give the keyboard to the sheet.
        window.prevent_default();
        cx.notify();
        true
    }

    /// Picks what was pressed on the sheet for the box that takes cells.
    /// False when no box does, and the press is the sheet's own.
    pub(super) fn pick_on_sheet(
        &mut self,
        picked: Picked,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A drag that has not left the cell changes nothing.
        let still = self.range_pick.last.as_ref().map(RangePick::picked) == Some(picked);
        if still && reach == Reach::Extend && self.range_pick.takes_cells() {
            return true;
        }
        self.pick_into(window, cx, |s, last, buffer, style, home| {
            s.pick_reference(last, buffer, style, home, picked, reach);
        })
    }

    /// The tab of `sheet` pressed while a box takes cells: the dialog
    /// folds away and the sheet shows. False when no box of a dialog does.
    pub(super) fn pick_sheet(
        &mut self,
        sheet: SheetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(offer) = self.range_pick.offer.clone() else {
            return false;
        };
        if offer.dialog.is_none() {
            return false;
        }
        let focus = self.focus_of(offer.target).clone();
        if !self.range_pick.is_folded() {
            self.fold_dialog(offer, window, cx);
        }
        self.apply(cx, |s| s.show_for_picking(sheet));
        window.focus(&focus, cx);
        true
    }

    /// An arrow while a box takes cells: picks the next cell. False when
    /// the arrow is the caret's, or another control's.
    pub(super) fn pick_key(
        &mut self,
        dir: Direction,
        extend: bool,
        jump: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.range_pick.typing || self.dialog_keys.on_control() {
            return false;
        }
        let mut to = None;
        let taken = self.pick_into(window, cx, |s, last, buffer, style, home| {
            to = s.pick_step(last, buffer, style, home, dir, extend, jump);
        });
        if let Some(to) = to {
            self.apply(cx, |s| s.show_cell(to));
        }
        taken
    }

    /// F4 while a box takes cells: its `$` signs go round. False without
    /// such a box.
    fn pick_cycle(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        !self.dialog_keys.on_control()
            && self.pick_into(window, cx, |s, last, buffer, _, home| {
                s.cycle_picked(last, buffer, home);
            })
    }

    /// The cells of the sheet shown that the current box names, for the
    /// grid to outline.
    pub(super) fn picked_ranges(&self) -> Vec<CellRange> {
        let Some(offer) = &self.range_pick.offer else {
            return Vec::new();
        };
        let text = self.text_of(offer.target).map_or("", |b| b.text());
        // A list or a text typed out is no reference.
        if offer.style.equals && !text.starts_with('=') {
            return Vec::new();
        }
        let sheet = self.state.sheet();
        let found = self.state.references_in(text, self.pick_home(offer.style));
        let here = found.into_iter().filter(|(on, _)| *on == sheet);
        here.map(|(_, range)| range).collect()
    }
}

/// The keys of a box that takes cells, on the panel or the bar it is in:
/// Shift and Ctrl with the arrows, F2 and F4; with `arrows` the bare
/// arrows too, which a panel hands on itself. They pass on what is not the
/// box's.
pub(super) fn keys<E: InteractiveElement>(el: E, arrows: bool, cx: &mut Context<Workbook>) -> E {
    macro_rules! moves {
        ($el:expr, { $($action:ty => ($dir:ident, $extend:expr, $jump:expr)),* $(,)? }) => {
            $el$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                if !this.pick_key(Direction::$dir, $extend, $jump, window, cx) {
                    cx.propagate();
                }
            })))*
        };
    }
    let el = moves!(el, {
        SelectUp => (Up, true, false),
        SelectDown => (Down, true, false),
        SelectLeft => (Left, true, false),
        SelectRight => (Right, true, false),
        JumpUp => (Up, false, true),
        JumpDown => (Down, false, true),
        JumpLeft => (Left, false, true),
        JumpRight => (Right, false, true),
        JumpSelectUp => (Up, true, true),
        JumpSelectDown => (Down, true, true),
        JumpSelectLeft => (Left, true, true),
        JumpSelectRight => (Right, true, true),
    });
    let el = if arrows {
        moves!(el, {
            MoveUp => (Up, false, false),
            MoveDown => (Down, false, false),
            MoveLeft => (Left, false, false),
            MoveRight => (Right, false, false),
        })
    } else {
        el
    };
    el.on_action(cx.listener(|this, _: &EditCell, _, cx| {
        if this.range_pick.takes_cells() {
            this.range_pick.typing = !this.range_pick.typing;
        } else {
            cx.propagate();
        }
    }))
    .on_action(cx.listener(|this, _: &ToggleAbsolute, window, cx| {
        if !this.pick_cycle(window, cx) {
            cx.propagate();
        }
    }))
}

/// Picks `range` of the sheet shown for the current box, as a drag from
/// its first cell to its last does.
#[cfg(test)]
pub(super) fn pick(wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext, range: &str) {
    let range = zcel_core::print::parse_range(range).unwrap();
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, window, cx| {
        let from = Picked::Cell(range.start);
        assert!(wb.pick_on_sheet(from, Reach::New, window, cx));
        if !range.is_single() {
            wb.pick_on_sheet(Picked::Cell(range.end), Reach::Extend, window, cx);
        }
    });
    vcx.run_until_parked();
}

/// The same on the sheet named `sheet`, and back to the dialog.
#[cfg(test)]
pub(super) fn pick_on(
    wb: &gpui::Entity<Workbook>,
    vcx: &mut gpui::VisualTestContext,
    sheet: &str,
    range: &str,
) {
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, window, cx| {
        let sheet = wb.state.book.sheet_by_name(sheet).unwrap();
        assert!(wb.pick_sheet(sheet, window, cx));
    });
    pick(wb, vcx, range);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
}
