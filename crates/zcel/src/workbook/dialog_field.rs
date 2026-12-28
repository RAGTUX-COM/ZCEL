//! The text field and the spin box of a dialog, made once for every
//! dialog: the shared look (`controls::text_field`), the role, name and
//! keyboard stop (`dialog::field`, `widgets::spin`), the caret and the
//! selection while the field is the dialog's current one, and the press
//! of the mouse that enters it or places the caret. A dialog says which
//! text it holds (`TextTarget`) and what makes a field its current one.
//!
//! The set is for every dialog, so a piece may wait here for the first
//! dialog that uses it.
#![allow(dead_code)]

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, MouseButton, MouseDownEvent, ScrollHandle, SharedString, Stateful, Window, div,
    point, prelude::*, px,
};

use super::a11y_shell::{Access, Press};
use super::dialog_keys::Kind;
use super::text_input::{Surface, TextTarget};
use super::{LINE_H, Workbook, colors, controls, dialog, widgets};
use crate::workbook::tokens::TokenStyle;

/// The lines of a text drawn whole in a box of a few: two fit in Insert
/// Function's, as in Excel's.
pub(super) const WHOLE_LINE_H: f32 = 16.;

/// A group of a dialog as Excel frames one: its caption over a frame
/// round `content`.
pub(super) fn framed(caption: impl IntoElement, content: impl IntoElement) -> Div {
    div().flex().flex_col().gap_0p5().child(caption).child(
        div()
            .p_2()
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .child(content),
    )
}

/// The line under a dialog's body that says why OK was refused. Read out
/// as it appears.
pub(super) fn error_line(error: Option<&str>) -> Option<Div> {
    error.map(|e| {
        let error = SharedString::from(e.to_owned());
        let said = Access::new(Role::Alert, error.clone()).apply(div().id("dialog-error"));
        div()
            .mt_1()
            .text_color(colors::danger_fg())
            .child(said.child(error))
    })
}

impl Workbook {
    /// What a field of the dialog that holds `target` shows: its `text`,
    /// with the caret and the selection while it is the `active` one. A
    /// press enters it with `enter`, or places the caret when it is the
    /// current one already.
    #[allow(clippy::too_many_arguments)]
    fn dialog_field_text(
        &self,
        target: TextTarget,
        text: &str,
        secret: bool,
        active: bool,
        tall: bool,
        window: &Window,
        cx: &mut Context<Self>,
        enter: Press,
    ) -> Div {
        // A text of one line that is selected whole is drawn as it is when
        // nobody types in it, on as many lines as it needs: typing takes
        // its place.
        let whole = tall
            && active
            && !text.contains('\n')
            && self.text_of(target).is_some_and(|b| {
                let (all, is) = (0..b.text().len(), b.selection());
                !all.is_empty() && is == Some(all)
            });
        let content = if whole {
            div()
                .w_full()
                .relative()
                .line_height(px(WHOLE_LINE_H))
                .child(
                    div()
                        .bg(colors::text_selection())
                        .debug_selector(|| "whole-text".to_owned())
                        .child(SharedString::from(text.to_owned())),
                )
                .child(self.text_layer(Surface::Field(target), cx))
        } else if active {
            self.text_view(Surface::Field(target), LINE_H, window, cx)
        } else {
            let shown = if secret {
                "\u{2022}".repeat(text.chars().count())
            } else {
                text.to_owned()
            };
            if tall {
                // Line by line, where the lines stand with the caret. One
                // too long for the box goes on below while nobody types in
                // it: the entry itself keeps each on one line.
                div()
                    .w_full()
                    .line_height(px(LINE_H))
                    .children(shown.split('\n').map(|line| {
                        div()
                            .min_h(px(LINE_H))
                            .debug_selector(|| "idle-line".to_owned())
                            .child(SharedString::from(line.to_owned()))
                    }))
            } else {
                div().whitespace_nowrap().child(SharedString::from(shown))
            }
        };
        let focus = self.focus_of(target).clone();
        div()
            .w_full()
            .h_full()
            .flex()
            .when(!tall, |d| d.items_center())
            .when(tall, |d| d.items_start().pt_0p5())
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let was = focus.is_focused(window);
                    window.focus(&focus, cx);
                    if active && was {
                        this.text_mouse_down(Surface::Field(target), event, window, cx);
                    } else {
                        enter(this, window, cx);
                        cx.notify();
                    }
                }),
            )
    }

    /// `enter` with the keyboard brought to the dialog that holds
    /// `target` first: a screen reader enters a field of a pane, or of a
    /// dialog that leaves the grid free, from anywhere.
    fn entering(
        &self,
        target: TextTarget,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Press {
        let focus = self.focus_of(target).clone();
        Rc::new(move |this, window, cx| {
            window.focus(&focus, cx);
            enter(this, window, cx);
        })
    }

    /// A text field of the dialog that holds `target`, named `name` (a
    /// row's label, its colon dropped) and showing `text`. `current` is
    /// whether it is the dialog's current field, and `enter` makes it
    /// that. With `secret` it is a password field.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dialog_field(
        &self,
        target: TextTarget,
        name: &str,
        text: &str,
        current: bool,
        secret: bool,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let enter = self.entering(target, enter);
        let active = current && self.focus_of(target).is_focused(window);
        let el = self.dialog_field_text(
            target,
            text,
            secret,
            active,
            false,
            window,
            cx,
            enter.clone(),
        );
        let el = dialog::field(el, name, text, secret, active, cx, move |this, w, cx| {
            enter(this, w, cx)
        });
        controls::text_field(el, active, false)
    }

    /// A text field `height` high, where Excel has a box of several
    /// lines: a message. zcel's holds one line, at its top.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dialog_text_box(
        &self,
        target: TextTarget,
        name: &str,
        text: &str,
        current: bool,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let enter = self.entering(target, enter);
        let active = current && self.focus_of(target).is_focused(window);
        let el =
            self.dialog_field_text(target, text, false, active, true, window, cx, enter.clone());
        let el = dialog::field(el, name, text, false, active, cx, move |this, w, cx| {
            enter(this, w, cx)
        });
        controls::text_field(el, active, false)
            .h(px(height))
            .items_start()
            .pt_0p5()
    }

    /// [`Self::dialog_lines`] of the editing dialog open (`forms.rs`),
    /// where [`super::forms::FormsUi::lines_active`] says so.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn form_lines(
        &self,
        name: &str,
        buffer: &zcel_core::TextBuffer,
        current: bool,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let lines = &self.forms.lines;
        self.dialog_lines(
            TextTarget::Form,
            lines,
            name,
            buffer,
            current,
            height,
            window,
            cx,
            enter,
        )
    }

    /// A text box of several lines of the dialog that holds `target`,
    /// `height` high: Enter breaks the line and Up and Down go from line
    /// to line while it is the current field, for which the dialog's
    /// panel sees. It scrolls to the line with the caret.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dialog_lines(
        &self,
        target: TextTarget,
        scroll: &LinesScroll,
        name: &str,
        buffer: &zcel_core::TextBuffer,
        current: bool,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let enter = self.entering(target, enter);
        let active = current && self.focus_of(target).is_focused(window);
        let text = buffer.text();
        let lines = text.split('\n').count();
        let content = self
            .dialog_field_text(target, text, false, active, true, window, cx, enter.clone())
            .min_h(px(lines as f32 * LINE_H));
        let line = text[..buffer.cursor()].matches('\n').count();
        scroll.show(line, (height / LINE_H) as usize);
        let el = dialog::field_of(
            Kind::Lines,
            div().child(content),
            name,
            text,
            false,
            active,
            cx,
            move |this, w, cx| enter(this, w, cx),
        );
        controls::text_field(el, active, false)
            .h(px(height))
            .items_start()
            .pt_0p5()
            .overflow_y_scroll()
            .track_scroll(&scroll.handle)
    }

    /// A spin box of the dialog that holds `target` (see
    /// [`Self::dialog_field`]), `width` wide: `step` runs with whether its
    /// value goes up.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dialog_spin(
        &self,
        target: TextTarget,
        name: &str,
        text: &str,
        current: bool,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
        enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
        step: impl Fn(&mut Workbook, bool, &mut Window, &mut Context<Workbook>) + 'static,
    ) -> Stateful<Div> {
        let enter = self.entering(target, enter);
        let active = current && self.focus_of(target).is_focused(window);
        let content = self.dialog_field_text(
            target,
            text,
            false,
            active,
            false,
            window,
            cx,
            enter.clone(),
        );
        widgets::spin(
            name,
            text,
            content,
            active,
            width,
            cx,
            move |this, w, cx| enter(this, w, cx),
            step,
        )
    }
}

/// How far a text box of several lines is scrolled, and the line its
/// caret was on when it last moved.
#[derive(Default)]
pub(super) struct LinesScroll {
    pub(super) handle: ScrollHandle,
    caret: Cell<usize>,
}

impl LinesScroll {
    /// Scrolls the box, `shown` lines of which fit, to `line`, when the
    /// caret has come to it since the last frame.
    fn show(&self, line: usize, shown: usize) {
        if self.caret.replace(line) == line {
            return;
        }
        let top = (-f32::from(self.handle.offset().y) / LINE_H).ceil() as usize;
        let first = top.clamp((line + 1).saturating_sub(shown), line);
        if first != top {
            self.handle
                .set_offset(point(px(0.), px(-(first as f32) * LINE_H)));
        }
    }
}

/// A text field that cannot be typed in now, showing `text`: what Excel
/// shows greyed. It is no stop of the keyboard.
#[track_caller]
pub(super) fn disabled_field(name: &str, text: impl Into<SharedString>) -> Stateful<Div> {
    use gpui::accesskit::Role;

    use super::a11y_shell::{Access, widget_id};
    let (name, text) = (dialog::field_name(name), text.into());
    dialog::drop_access();
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let el = Access::new(Role::TextInput, name)
        .value(text.clone())
        .disabled(true)
        .apply(div().id(id));
    controls::text_field(el, false, true).child(text)
}

/// A radio button that cannot be chosen now: what Excel shows greyed.
#[track_caller]
pub(super) fn disabled_choice(label: &str, chosen: bool) -> Stateful<Div> {
    use gpui::accesskit::Role;

    use super::a11y_shell::{Access, widget_id};
    let (text, key) = controls::access_label(label);
    dialog::drop_access();
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let el = Access::new(Role::RadioButton, text.clone())
        .toggled(chosen)
        .disabled(true)
        .apply(div().id(id));
    controls::marked(
        el,
        controls::radio_mark(chosen, true),
        controls::underlined(&text, key),
        false,
        true,
    )
}

/// The width of a spin box where a dialog has no reason for another.
pub(super) const SPIN_W: f32 = 64.;

/// A fixed width for the label column of a dialog's rows.
pub(super) fn labelled(label: Div, width: f32) -> Div {
    label.w(px(width))
}

/// A button of a dialog that shows a mark, not its name: Move Up of the
/// Sort dialog. `name` is what a screen reader and its tooltip call it;
/// without a `press` it is shown disabled and is no stop of the keyboard.
#[track_caller]
pub(super) fn glyph_button(
    name: &'static str,
    glyph: controls::Glyph,
    cx: &mut Context<Workbook>,
    press: Option<Press>,
) -> Stateful<Div> {
    use gpui::accesskit::Role;

    use super::a11y_shell::{Access, widget_id};
    use super::dialog_keys::Kind;
    let id = widget_id(std::panic::Location::caller(), name);
    let mark = controls::glyph(glyph, 10.);
    let Some(press) = press else {
        dialog::drop_access();
        let el = Access::new(Role::Button, name)
            .disabled(true)
            .apply(div().id(id));
        return controls::button(el, controls::Button::Standard, false, true)
            .px_1()
            .child(mark);
    };
    let (focused, stop_id) = dialog::stop(&id, Kind::Button, false, press.clone());
    let el = Access::new(Role::Button, name)
        .current(focused)
        .apply(div().id(id));
    let el = dialog::revealed(dialog::pressed(el, &stop_id, cx, press), focused);
    controls::tooltip(
        controls::button(el, controls::Button::Standard, focused, false)
            .px_1()
            .child(mark),
        name,
    )
}

/// The heading of a part of a dialog's page, with a line to the page's
/// edge, as Excel's group headings have.
pub(super) fn heading(text: &'static str) -> Div {
    div().flex().items_center().gap_2().child(text).child(
        div()
            .flex_1()
            .h(px(super::tokens::STROKE_THIN))
            .bg(colors::stroke1()),
    )
}

/// Things one under another: a label over its control.
pub(super) fn column() -> Div {
    div().flex().flex_col().gap_0p5()
}

/// A label beside its control.
pub(super) fn row() -> Div {
    div().flex().items_center().gap_2()
}
