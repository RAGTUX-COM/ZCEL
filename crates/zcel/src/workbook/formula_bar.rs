//! The formula bar (`docs/design.md`, 3.5): a band under the ribbon
//! with three rounded boxes, the name box (`name_box.rs`), the Cancel,
//! Enter and Insert Function buttons, and the formula field, which shows
//! the active cell's input or the entry being typed. A grip between the
//! first two drags the name box wider. The band grows with an entry of
//! several lines, and the chevron at the field's right end (Ctrl+Shift+U,
//! as in Excel) keeps it tall.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, CursorStyle, Div, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Window, actions, div, prelude::*, px,
};

use super::a11y_shell::{self, Access, Press, on_expand};
use super::chrome::{BarButton, icon, icon_of};
use super::text_input::Surface;
use super::tokens::{self, TokenStyle};
use super::{CONTEXT, LINE_H, MAX_BAR_LINES, Workbook, colors, primary};
use crate::icons::Set;
use crate::state::GridState;

actions!(zcel, [ExpandFormulaBar]);

/// Height of the band with one line of text.
pub(super) const BAR_H: f32 = 38.;
/// Height of each of its three boxes with one line, and how far below
/// the band's top they start.
pub(super) const BOX_H: f32 = 23.;
pub(super) const BOX_TOP: f32 = 8.;
/// The band's padding at its left and right ends.
pub(super) const BAND_PAD: f32 = 8.;
/// Width of the name box until it is dragged, and the least and the most
/// (as a part of the window's width) it is dragged to.
const NAME_W: f32 = 101.;
const NAME_MIN_W: f32 = 60.;
const NAME_MAX_PART: f32 = 0.5;
/// The gap after the name box, which holds the grip; the grip's dots.
const GRIP_W: f32 = 20.;
const GRIP_DOT: f32 = 2.;
/// The box of the three buttons, and each button in it.
const BUTTONS_W: f32 = 85.;
const BUTTON_W: f32 = 26.;
/// The gap between the buttons and the formula field.
const FIELD_GAP: f32 = 4.;
/// Where text starts in a box.
pub(super) const TEXT_PAD: f32 = 4.;
/// The chevron that keeps the bar tall: its side and its button's width.
const EXPAND: f32 = 14.;
const EXPAND_W: f32 = 22.;
/// The lines the bar shows at least while it is kept tall.
const TALL_LINES: usize = 3;

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        primary("shift-u"),
        ExpandFormulaBar,
        Some(CONTEXT),
    )]
}

/// The lines the bar shows for text of `lines` lines: as many, up to
/// [`MAX_BAR_LINES`], and while it is kept `tall` at least
/// [`TALL_LINES`].
pub(super) fn lines_shown(lines: usize, tall: bool) -> usize {
    let least = if tall { TALL_LINES } else { 1 };
    lines.clamp(least, MAX_BAR_LINES)
}

/// The width the name box takes when its grip is dragged `by` pixels
/// from where it was `from` wide, in a window `window` wide.
pub(super) fn dragged_name_width(from: f32, by: f32, window: f32) -> f32 {
    let most = (window * NAME_MAX_PART).max(NAME_MIN_W);
    (from + by).clamp(NAME_MIN_W, most)
}

/// The formula bar's state.
pub(super) struct FormulaBarUi {
    /// Width of the name box.
    pub(super) name_w: f32,
    /// The grip being dragged: where the pointer took hold and how wide
    /// the name box was then.
    grip: Option<(f32, f32)>,
    /// The bar is kept tall.
    tall: bool,
    /// The bar is in the window (View > Formula Bar).
    pub(super) shown: bool,
}

impl Default for FormulaBarUi {
    fn default() -> Self {
        Self {
            name_w: NAME_W,
            grip: None,
            tall: false,
            shown: super::settings::formula_bar(),
        }
    }
}

impl Workbook {
    pub(super) fn formula_bar_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ExpandFormulaBar, _, cx| {
            this.formula_bar.tall ^= true;
            cx.notify();
        }))
    }

    /// Lines the formula bar shows: those of the entry, or of the active
    /// cell's input, up to a few.
    pub(super) fn bar_lines(&self) -> usize {
        let lines = match self.state.editor() {
            Some(e) => e.buffer.line_count(),
            None => self.state.formula_text().split('\n').count(),
        };
        lines_shown(lines, self.formula_bar.tall)
    }

    /// Height of the formula bar, which grows with a multi-line entry;
    /// nothing while it is not shown.
    pub(super) fn bar_height(&self) -> f32 {
        if !self.formula_bar.shown {
            return 0.;
        }
        BAR_H + (self.bar_lines() as f32 - 1.) * LINE_H
    }

    /// Where the formula bar starts, from the top of the window.
    pub(super) fn formula_bar_top(&self) -> f32 {
        self.title_bar_height() + self.menu_bar_height() + self.ribbon_height()
    }

    /// One of the three buttons between the name box and the formula
    /// field.
    fn formula_button(
        &self,
        name: &'static str,
        glyph: AnyElement,
        enabled: bool,
        press: Press,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let button = BarButton::new(
            Access::new(Role::Button, name),
            (BUTTON_W, BOX_H - 2. * GRIP_DOT),
        )
        .enabled(enabled);
        self.chrome_button(name, button, press, cx).child(glyph)
    }

    /// The grip between the name box and the buttons: three dots, which
    /// drag the name box wider or narrower.
    fn name_box_grip(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(GRIP_W))
            .h(px(BOX_H))
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(GRIP_DOT))
            .cursor(CursorStyle::ResizeLeftRight)
            .children((0..3).map(|_| div().size(px(GRIP_DOT)).radius_circular().bg(colors::fg2())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.formula_bar.grip =
                        Some((f32::from(event.position.x), this.formula_bar.name_w));
                    cx.notify();
                }),
            )
    }

    /// While the grip is dragged: a layer over the window that follows
    /// the pointer wherever it goes and ends the drag when the button
    /// comes up.
    pub(super) fn name_box_grip_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.formula_bar.grip?;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    let Some((from_x, from_w)) = this.formula_bar.grip else {
                        return;
                    };
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.formula_bar.grip = None;
                    } else {
                        let by = f32::from(event.position.x) - from_x;
                        let window_w = f32::from(window.viewport_size().width);
                        this.formula_bar.name_w = dragged_name_width(from_w, by, window_w);
                    }
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        cx.stop_propagation();
                        this.formula_bar.grip = None;
                        cx.notify();
                    }),
                ),
        )
    }

    /// The formula bar's text field, without its text: the active cell's
    /// input, or the entry being typed, which has the focus (see
    /// `a11y_shell.rs`).
    fn formula_field(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let el = Access::new(Role::MultilineTextInput, "Formula Bar")
            .value(self.state.formula_text().into_owned())
            .description(self.state.cell_name(self.state.active()))
            .editable()
            .current(self.root_focus() == a11y_shell::RootFocus::Entry)
            .apply(div().id("formula-bar"));
        // A text set in it is an entry begun, for Enter to keep.
        let set: a11y_shell::SetText = Rc::new(|this, text, window, cx| {
            window.focus(&this.focus, cx);
            let text = text.replace("\r\n", "\n");
            let set = move |s: &mut GridState| {
                s.begin_edit();
                s.edit_text(|b| {
                    b.select_all();
                    b.insert(&text);
                });
            };
            this.edit_active(set, window, cx);
        });
        a11y_shell::on_set(el, cx, set)
    }

    pub(super) fn render_formula_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        if !self.formula_bar.shown {
            // The field stays for a screen reader, which follows the
            // entry in it, and takes no room.
            return div().h_0().overflow_hidden().child(self.formula_field(cx));
        }
        let editing = self.state.editor().is_some();
        let lines = self.bar_lines();
        let content = self.text_view(Surface::FormulaBar, LINE_H, window, cx);
        let boxed = |d: Div| {
            d.bg(colors::bg1())
                .hairline(window)
                .border_color(colors::stroke1())
                .radius_medium()
        };

        // Cancel and Enter act on the entry in progress; without one they
        // are there, greyed.
        let entry_color = if editing {
            colors::fg2()
        } else {
            colors::fg_disabled()
        };
        let act = |act: fn(&mut GridState)| -> Press {
            Rc::new(move |this, window, cx| {
                window.focus(&this.focus, cx);
                this.update_at_once(cx, act);
            })
        };
        let insert_function: Press = Rc::new(|this, window, cx| {
            window.focus(&this.focus, cx);
            this.open_function(window, cx);
        });
        let buttons = boxed(div())
            .w(px(BUTTONS_W))
            .h(px(BOX_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .child(self.formula_button(
                "Cancel",
                icon("dismiss", tokens::ICON, entry_color).into_any_element(),
                editing,
                act(GridState::cancel),
                cx,
            ))
            .child(self.formula_button(
                "Enter",
                icon("checkmark", tokens::ICON, entry_color).into_any_element(),
                editing,
                act(|s| {
                    s.commit();
                }),
                cx,
            ))
            .child(self.formula_button(
                "Insert Function",
                icon_of(Set::Zcel, "fx", tokens::ICON, colors::fg2()).into_any_element(),
                true,
                insert_function,
                cx,
            ));

        let tall = self.formula_bar.tall;
        let toggle: Press = Rc::new(|this, _, cx| {
            this.formula_bar.tall ^= true;
            cx.notify();
        });
        let expand = Access::new(Role::Button, "Expand Formula Bar")
            .expanded(tall)
            .shortcut(Some(if cfg!(target_os = "macos") {
                "Cmd+Shift+U"
            } else {
                "Ctrl+Shift+U"
            }))
            .apply(div().id("expand-formula-bar"));
        let expand = on_expand(expand, tall, cx, toggle.clone())
            .w(px(EXPAND_W))
            .h(px(BOX_H - 2. * GRIP_DOT))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .radius_medium()
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(icon(
                if tall { "chevron_up" } else { "chevron_down" },
                EXPAND,
                colors::fg2(),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    toggle(this, window, cx);
                }),
            );

        let field = self
            .formula_field(cx)
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(TEXT_PAD))
            .py(px((BOX_H - LINE_H) / 2. - 1.))
            .overflow_hidden()
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    if this.state.editor().is_none() {
                        this.edit_active(GridState::begin_edit, window, cx);
                    }
                    if this.state.editor().is_some() {
                        this.text_mouse_down(Surface::FormulaBar, event, window, cx);
                    }
                }),
            )
            .child(content);

        div()
            .h(px(self.bar_height()))
            .flex()
            .flex_none()
            .items_start()
            .pt(px(BOX_TOP))
            .px(px(BAND_PAD))
            .bg(colors::bg4())
            .child(self.render_name_box(window, cx))
            .child(self.name_box_grip(cx))
            .child(buttons)
            .child(
                boxed(div())
                    .ml(px(FIELD_GAP))
                    .flex_1()
                    .min_w_0()
                    .h(px(BOX_H + (lines as f32 - 1.) * LINE_H))
                    .flex()
                    .items_start()
                    .child(field)
                    .child(expand.mt(px(GRIP_DOT - 1.)).mr(px(GRIP_DOT - 1.))),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[test]
    fn the_band_and_its_boxes_are_the_measured_sizes() {
        assert_eq!((BAR_H, BOX_H, BOX_TOP), (38., 23., 8.));
        // The boxes end 7 above the headers.
        assert_eq!(BAR_H - BOX_TOP - BOX_H, 7.);
        assert_eq!((NAME_W, GRIP_W, BUTTONS_W, FIELD_GAP), (101., 20., 85., 4.));
        const { assert!(3. * BUTTON_W <= BUTTONS_W) };
    }

    #[test]
    fn the_bar_shows_the_entrys_lines_up_to_a_few_and_more_when_kept_tall() {
        assert_eq!(lines_shown(1, false), 1);
        assert_eq!(lines_shown(2, false), 2);
        assert_eq!(lines_shown(40, false), MAX_BAR_LINES);
        assert_eq!(lines_shown(1, true), TALL_LINES);
        assert_eq!(lines_shown(4, true), 4);
        assert_eq!(lines_shown(40, true), MAX_BAR_LINES);
    }

    #[test]
    fn the_grip_drags_the_name_box_between_its_limits() {
        assert_eq!(dragged_name_width(101., 50., 1280.), 151.);
        assert_eq!(dragged_name_width(101., -500., 1280.), NAME_MIN_W);
        assert_eq!(dragged_name_width(101., 5000., 1280.), 640.);
        // A window too narrow for the rule still leaves the least.
        assert_eq!(dragged_name_width(101., 5000., 80.), NAME_MIN_W);
    }

    /// A workbook in a headless window, its grid with the keyboard.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn find(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("nothing named {name:?}"))
    }

    #[gpui::test]
    fn cancel_and_enter_wait_for_an_entry_and_the_chevron_keeps_the_bar_tall(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        for name in ["Cancel", "Enter"] {
            let button = find(name);
            assert_eq!(button.role, Role::Button);
            assert!(button.disabled, "{name} without an entry");
        }
        assert!(!find("Insert Function").disabled);
        vcx.simulate_input("12");
        assert!(!find("Cancel").disabled && !find("Enter").disabled);
        vcx.simulate_keystrokes("escape");
        assert!(find("Enter").disabled);

        // One line, 38 high; kept tall, three lines.
        let expand = find("Expand Formula Bar");
        assert_eq!(expand.expanded, Some(false));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.bar_height()), BAR_H);
        vcx.simulate_keystrokes(primary("shift-u"));
        assert_eq!(find("Expand Formula Bar").expanded, Some(true));
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.bar_height()),
            BAR_H + 2. * LINE_H
        );
        vcx.dispatch_action(ExpandFormulaBar);
        assert_eq!(wb.read_with(vcx, |wb, _| wb.bar_height()), BAR_H);
    }

    /// The middle of the first line of the formula bar's boxes, `x` from
    /// the window's left edge.
    fn on_boxes(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        x: f32,
    ) -> gpui::Point<gpui::Pixels> {
        let top = wb.read_with(vcx, |wb, _| wb.formula_bar_top());
        gpui::point(px(x), px(top + BOX_TOP + BOX_H / 2.))
    }

    #[gpui::test]
    fn the_chevron_keeps_the_entrys_caret_and_selection(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // In Edit mode, where the arrows move the caret.
        vcx.simulate_input("abcd");
        vcx.simulate_keystrokes("f2 left shift-left");
        let before = wb.read_with(vcx, |wb, _| {
            let e = wb.state.editor().expect("an entry");
            (e.buffer.cursor(), e.buffer.selection())
        });
        assert_eq!(before, (2, Some(2..3)));
        let width = vcx.update(|window, _| f32::from(window.viewport_size().width));
        let chevron = on_boxes(&wb, vcx, width - BAND_PAD - EXPAND_W / 2. - 1.);
        vcx.simulate_click(chevron, gpui::Modifiers::none());
        assert_eq!(find("Expand Formula Bar").expanded, Some(true));
        wb.read_with(vcx, |wb, _| {
            let e = wb.state.editor().expect("the entry still open");
            assert_eq!(e.buffer.text(), "abcd");
            assert_eq!((e.buffer.cursor(), e.buffer.selection()), before);
        });
        // And typing goes on where it was.
        vcx.simulate_input("X");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "abXd");
        });
    }

    #[gpui::test]
    fn the_name_box_takes_a_reference_and_enter_goes_there(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        fn a1(wb: &Workbook) -> Option<String> {
            let input = wb.state.book.input(wb.state.sheet(), CellRef::new(0, 0));
            input.map(|s| s.to_string())
        }
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        let name_box = on_boxes(&wb, vcx, BAND_PAD + NAME_W / 3.);
        vcx.simulate_click(name_box, gpui::Modifiers::none());
        assert!(vcx.update(|window, cx| wb.read(cx).name_box_focus.is_focused(window)));
        vcx.simulate_input("C5");
        // Undo is of the box's text and does not reach past it.
        for _ in 0..2 {
            vcx.simulate_keystrokes(primary("z"));
            wb.read_with(vcx, |wb, _| assert_eq!(a1(wb).as_deref(), Some("5")));
        }
        vcx.simulate_keystrokes(primary("y"));
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.active(), CellRef::new(4, 2));
            assert!(wb.name_box.is_none());
        });
        assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
    }
}
