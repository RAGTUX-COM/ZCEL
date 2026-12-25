//! Typing in a shape: the text is laid out in the shape as it is typed,
//! wrapped and turned as it will stay, with the caret and the selection
//! drawn where the letters are. Each letter typed changes the shape, and
//! all that is typed at once is one step to undo.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, CursorStyle, FocusHandle, MouseButton, MouseDownEvent, Pixels, Point,
    Window, canvas, div, point, prelude::*, px,
};
use zcel_core::math::linear;
use zcel_core::shape::mark::{Affine, Mark};
use zcel_core::{Drawing, DrawingId, TextBuffer, print::Measure};
use zcel_io::FontBook;
use zcel_io::shapes::ShapeEdit;

use super::a11y_shell::{Access, Press, on_set_text};
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, Drag, MoveDown, MoveUp, NewLine, Redo, SelectDown, SelectUp};
use super::{TabNext, TabPrev, Undo, Workbook, colors};
use crate::state::Rect;

type Spot = (f64, f64);

/// The shape being typed in.
pub(super) struct Typing {
    pub(super) id: DrawingId,
    pub(super) text: TextBuffer,
    /// The shape's text when this was last made it: an equation is there
    /// as what it was built up to, here as it was typed. Another text
    /// there was made by something else, an undo, and is taken over.
    model: String,
    /// Where the letters are, for the text and the size they were found
    /// at.
    lines: Vec<Piece>,
    found: Option<(String, usize, (f32, f32))>,
}

/// A piece of the text on a line: where in the text each of its letters
/// begins, how far along the piece that is, and the way from the piece to
/// the shape.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    stops: Vec<(usize, f64)>,
    place: Affine,
    /// How far the letters reach above the baseline and below it.
    above: f64,
    below: f64,
    /// The colour of its letters, which the caret takes: it shows on
    /// whatever they show on.
    color: u32,
}

impl Piece {
    fn caret(&self, along: f64) -> [Spot; 2] {
        [
            self.place.apply((along, -self.above)),
            self.place.apply((along, self.below)),
        ]
    }
}

/// Finds the letters of `text` among what a shape draws. What is drawn and
/// not in the text (a bullet, a number) is passed over; the spaces a line
/// breaks at are not drawn, and stand after the letters before them.
fn pieces(marks: &[Mark], text: &str, measure: &dyn Measure) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut at = 0;
    for mark in marks {
        let Mark::Text {
            text: drawn,
            font,
            spacing,
            place,
            color,
            ..
        } = mark
        else {
            continue;
        };
        let rest = &text[at..];
        let skipped = rest.len() - rest.trim_start_matches(char::is_whitespace).len();
        // What is drawn may itself begin with a space.
        let same = |from: usize| {
            let there = text[from..].chars().flat_map(char::to_uppercase);
            let drawn = drawn.chars().flat_map(char::to_uppercase);
            there.take(drawn.clone().count()).eq(drawn)
        };
        let Some(from) = rest
            .char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= skipped)
            .map(|i| at + i)
            .find(|from| same(*from))
        else {
            continue;
        };
        let along = |upto: &str| {
            f64::from(measure.width(upto, font)) + spacing * upto.chars().count() as f64
        };
        let end = text[from..]
            .char_indices()
            .nth(drawn.chars().count())
            .map_or(text.len(), |(i, _)| from + i);
        let ends = text[from..end].char_indices().map(|(i, _)| from + i);
        let stops = ends.chain([end]).map(|i| (i, along(&text[from..i])));
        // The spaces before it, up to a new paragraph, go on from the piece
        // before.
        let spaces = text[at..from].split('\n').next().unwrap_or_default();
        spaces_after(&mut out, at, spaces, font, measure);
        out.push(Piece {
            stops: stops.collect(),
            place: *place,
            above: f64::from(measure.ascent(font)),
            below: f64::from(measure.descent(font)),
            color: color.rgb,
        });
        at = end;
    }
    if let Some(font) = marks.iter().rev().find_map(|m| match m {
        Mark::Text { font, .. } => Some(font),
        _ => None,
    }) {
        let spaces = text[at..].split('\n').next().unwrap_or_default();
        spaces_after(&mut out, at, spaces, font, measure);
    }
    out
}

/// Whether byte `at` of `text` is in an equation.
pub(super) fn in_equation(text: &str, at: usize) -> bool {
    let before = &text[..at];
    match (
        before.rfind(linear::ZONE_START),
        before.rfind(linear::ZONE_END),
    ) {
        (Some(start), Some(end)) => start > end,
        (start, _) => start.is_some(),
    }
}

/// A space typed after a name in an equation makes the name the sign it
/// stands for, as Excel does: `\alpha` and a space are α. `was` is the
/// text before the last thing typed.
fn name_typed(buffer: &mut TextBuffer, was: &str) {
    let (text, cursor) = (buffer.text(), buffer.cursor());
    let Some(before) = text[..cursor].strip_suffix(' ') else {
        return;
    };
    let typed =
        text.len() == was.len() + 1 && was.starts_with(before) && was.ends_with(&text[cursor..]);
    if !typed || !in_equation(text, cursor) {
        return;
    }
    let name = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let (Some(start), name) = (name.len().checked_sub(1), &before[name.len()..]) else {
        return;
    };
    if !before[..start + 1].ends_with('\\') {
        return;
    }
    if let Some(sign) = linear::named(name) {
        buffer.replace(start..cursor, &sign);
    }
}

/// Takes pieces found in a text without the marks of its equations to
/// `text`, which has them: a mark is as wide as nothing, so the caret
/// stands at the same place before it and after.
fn with_marks(pieces: &mut [Piece], text: &str) {
    if !text.contains(linear::is_mark) {
        return;
    }
    // For each byte of the text without marks, the bytes of `text` there.
    let mut there: Vec<Vec<usize>> = vec![Vec::new()];
    for (at, c) in text.char_indices() {
        if let Some(here) = there.last_mut() {
            here.push(at);
        }
        if !linear::is_mark(c) {
            there.extend(std::iter::repeat_n(Vec::new(), c.len_utf8()));
        }
    }
    if let Some(here) = there.last_mut() {
        here.push(text.len());
    }
    for piece in pieces {
        let stops = std::mem::take(&mut piece.stops);
        piece.stops = stops
            .into_iter()
            .flat_map(|(at, x)| {
                let all = there.get(at).cloned().unwrap_or_default();
                all.into_iter().map(move |at| (at, x))
            })
            .collect();
    }
}

/// Makes the last piece reach over `spaces`, which begin at byte `at`.
fn spaces_after(
    out: &mut [Piece],
    at: usize,
    spaces: &str,
    font: &zcel_core::print::Font,
    measure: &dyn Measure,
) {
    let Some(last) = out.last_mut() else {
        return;
    };
    if spaces.is_empty() || last.stops.last().is_none_or(|(end, _)| *end != at) {
        return;
    }
    let from = last.stops.last().map_or(0., |(_, x)| *x);
    for (i, c) in spaces.char_indices() {
        let end = i + c.len_utf8();
        let x = from + f64::from(measure.width(&spaces[..end], font));
        last.stops.push((at + end, x));
    }
}

/// The piece and the place along it of byte `offset`: at a break between
/// two lines, the start of the second.
fn stop_of(pieces: &[Piece], offset: usize) -> Option<(&Piece, f64)> {
    pieces.iter().rev().find_map(|piece| {
        let stop = piece.stops.iter().find(|(at, _)| *at == offset);
        stop.map(|(_, x)| (piece, *x))
    })
}

/// The byte of the text nearest to `to`.
fn nearest(pieces: &[Piece], to: Spot) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for piece in pieces {
        let Some((x, y)) = piece.place.inverse().map(|back| back.apply(to)) else {
            continue;
        };
        let down = (-piece.above - y).max(y - piece.below).max(0.);
        for (at, along) in &piece.stops {
            // The right line first, then the nearest letter on it.
            let far = down * 1000. + (along - x).abs();
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, *at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// The byte a line above or below `offset`.
fn line_over(pieces: &[Piece], offset: usize, up: bool) -> Option<usize> {
    let (piece, along) = stop_of(pieces, offset)?;
    let tall = piece.above + piece.below;
    let back = piece.place.inverse()?;
    // How far each other line is, in the plane of this one.
    let far = pieces.iter().filter_map(|other| {
        let (_, y) = back.apply(other.place.apply((0., 0.)));
        let y = if up { -y } else { y };
        (y > tall * 0.3).then_some(y)
    });
    let next = far.fold(f64::INFINITY, f64::min);
    if !next.is_finite() {
        return None;
    }
    let y = if up { -next } else { next };
    nearest(pieces, piece.place.apply((along, y)))
}

impl Workbook {
    /// The shape being typed in.
    pub(super) fn typing_shape(&self) -> Option<DrawingId> {
        self.shape_tools.typing.as_ref().map(|t| t.id)
    }

    /// Puts the keyboard in the text of a shape: at its end, with `typed`
    /// put there, or where it is pressed. Says whether it takes text.
    pub(super) fn type_in_shape(
        &mut self,
        id: DrawingId,
        typed: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_modal() || !self.state.takes_text(id) || !self.state.may_type_in_drawing(id) {
            self.apply(cx, |_| {});
            return false;
        }
        if self.typing_shape() != Some(id) {
            let text = self.state.shape_text(id).unwrap_or_default();
            self.state.begin_shape_text();
            self.shape_tools.typing = Some(Typing {
                id,
                model: text.clone(),
                text: TextBuffer::new(text),
                lines: Vec::new(),
                found: None,
            });
        }
        self.dialog_keys.enter_field();
        let focus = self.shape_tools.text_focus.clone();
        window.focus(&focus, cx);
        if let Some(typed) = typed {
            self.edit_shape_text(cx, |b| b.insert(typed));
        }
        cx.notify();
        true
    }

    /// The shape being typed in as it shows meanwhile, when that is not as
    /// it is: its equations as the letters typed, to be built up when the
    /// typing ends.
    pub(super) fn typed_view(&self, id: DrawingId) -> Option<Drawing> {
        let typing = self.shape_tools.typing.as_ref().filter(|t| t.id == id)?;
        let text = typing.text.text();
        if !text.contains(linear::is_mark) {
            return None;
        }
        let unmarked: String = text.chars().filter(|c| !linear::is_mark(*c)).collect();
        self.state.shape_with(id, &[ShapeEdit::Text(unmarked)])
    }

    /// Ends typing; the shape stays selected.
    pub(super) fn leave_shape_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shape_tools.typing.take().is_some() {
            if self.shape_tools.text_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
            cx.notify();
        }
    }

    /// Changes the text being typed, and the shape with it.
    pub(super) fn edit_shape_text(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut TextBuffer),
    ) {
        let Some(typing) = &mut self.shape_tools.typing else {
            return;
        };
        let was = typing.text.text().to_owned();
        f(&mut typing.text);
        name_typed(&mut typing.text, &was);
        let (id, now) = (typing.id, typing.text.text().to_owned());
        if now != was {
            let mut typed = false;
            self.apply(cx, |s| typed = s.type_in_shape(id, &now));
            let model = self.state.shape_text(id).unwrap_or_default();
            if let Some(typing) = &mut self.shape_tools.typing {
                if !typed {
                    // What may not be typed is not there.
                    typing.text = TextBuffer::new(model.clone());
                }
                typing.model = model;
            }
        }
        cx.notify();
    }

    /// Finds where the letters are, if the text, the caret or the shape's
    /// size (in pixels at 100%) changed. What an undo did to the text is
    /// taken over.
    fn find_letters(&mut self, drawing: &Drawing, size: (f32, f32)) {
        let sheet = self.state.sheet();
        let revision = self.state.revision();
        let Some(typing) = &mut self.shape_tools.typing else {
            return;
        };
        let model = self.state.shape_text(drawing.id).unwrap_or_default();
        if typing.model != model {
            let at = typing.text.cursor().min(model.len());
            typing.text = TextBuffer::new(model.clone());
            if model.is_char_boundary(at) {
                typing.text.move_to(at, false);
            }
            typing.model = model;
        }
        let text = typing.text.text().to_owned();
        let cursor = typing.text.cursor();
        let key = (format!("{revision} {text}"), cursor, size);
        if typing.found.as_ref() == Some(&key) {
            return;
        }
        // An empty line draws nothing to put the caret at: a letter shows
        // where one would go.
        // The marks about an equation are not drawn, and count for nothing.
        let letter = |c: &char| !linear::is_mark(*c);
        let before = text[..cursor].chars().rev().find(letter);
        let after = text[cursor..].chars().find(letter);
        let empty = before.is_none_or(|c| c == '\n') && after.is_none_or(|c| c == '\n');
        let marked = text.contains(linear::is_mark);
        let mut shown = text;
        if empty {
            shown.insert(cursor, 'x');
        }
        // Equations show as the letters typed, without the marks.
        let unmarked: String = shown.chars().filter(letter).collect();
        let view = (empty || marked).then(|| {
            self.state
                .shape_with(drawing.id, &[ShapeEdit::Text(unmarked.clone())])
        });
        let drawing = view.as_ref().and_then(|d| d.as_ref());
        let drawing = drawing.or(self.state.book.drawing(sheet, typing.id));
        let size = (f64::from(size.0), f64::from(size.1));
        let fonts = FontBook::system();
        let marks =
            drawing.and_then(|drawing| self.state.book.drawing_marks(sheet, drawing, size, fonts));
        let mut lines = pieces(&marks.unwrap_or_default(), &unmarked, fonts);
        with_marks(&mut lines, &shown);
        if empty {
            // The letter is not there: what follows is one byte sooner.
            for piece in &mut lines {
                piece.stops.retain(|(at, _)| *at != cursor + 1);
                for (at, _) in &mut piece.stops {
                    *at -= usize::from(*at > cursor);
                }
            }
        }
        typing.lines = lines;
        typing.found = Some(key);
    }

    /// Where a place in the window is in the shape being typed in, in its
    /// pixels at 100%.
    fn in_typed_shape(&self, position: Point<Pixels>) -> Option<Spot> {
        let id = self.typing_shape()?;
        let drawing = self.state.book.drawing(self.state.sheet(), id)?;
        let rect = self.state.drawing_rect(&drawing.anchor);
        let (x, y) = self.in_cells(position);
        let zoom = self.state.zoom();
        Some((
            f64::from((x - rect.x) / zoom),
            f64::from((y - rect.y) / zoom),
        ))
    }

    /// Puts the caret where the pointer is, or selects up to there.
    pub(super) fn point_shape_text(
        &mut self,
        position: Point<Pixels>,
        clicks: usize,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(to) = self.in_typed_shape(position) else {
            return;
        };
        if let Some(typing) = &mut self.shape_tools.typing
            && let Some(at) = nearest(&typing.lines, to)
        {
            match clicks {
                0 | 1 => typing.text.move_to(at, extend),
                2 => typing.text.select_word_at(at),
                _ => typing.text.select_all(),
            }
            cx.notify();
        }
    }

    fn shape_text_line(&mut self, up: bool, extend: bool, cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.shape_tools.typing {
            let cursor = typing.text.cursor();
            let to = line_over(&typing.lines, cursor, up);
            let end = if up { 0 } else { typing.text.text().len() };
            typing.text.move_to(to.unwrap_or(end), extend);
            cx.notify();
        }
    }

    /// What a shape being typed in has over it: the caret, the selection,
    /// and the keys and the pointer.
    pub(super) fn shape_text_layer(
        &mut self,
        drawing: &Drawing,
        rect: Rect,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.typing_shape() != Some(drawing.id) {
            return None;
        }
        let zoom = self.state.zoom();
        self.find_letters(drawing, (rect.w / zoom, rect.h / zoom));
        let typing = self.shape_tools.typing.as_ref()?;
        let focused = self.shape_tools.text_focus.is_focused(window);
        let caret =
            stop_of(&typing.lines, typing.text.cursor()).map(|(p, x)| (p.caret(x), p.color));
        let selected: Vec<[Spot; 4]> = typing
            .text
            .selection()
            .map(|range| {
                let of = |piece: &Piece| {
                    let mut inside = piece
                        .stops
                        .iter()
                        .filter(|(at, _)| (range.start..=range.end).contains(at));
                    let first = inside.next()?;
                    let last = inside.next_back()?;
                    let ([a, d], [b, c]) = (piece.caret(first.1), piece.caret(last.1));
                    Some([a, b, c, d])
                };
                typing.lines.iter().filter_map(of).collect()
            })
            .unwrap_or_default();
        let paint = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let at =
                    |(x, y): Spot| bounds.origin + point(px(x as f32 * zoom), px(y as f32 * zoom));
                for corners in &selected {
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(at(corners[0]));
                    corners[1..].iter().for_each(|p| path.line_to(at(*p)));
                    path.close();
                    if let Ok(path) = path.build() {
                        let color = gpui::Hsla::from(colors::cell_text_selection());
                        window.paint_path(path, color.opacity(0.5));
                    }
                }
                if let Some(([top, bottom], color)) = caret.filter(|_| focused) {
                    let mut path = gpui::PathBuilder::stroke(px(1.5));
                    path.move_to(at(top));
                    path.line_to(at(bottom));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, gpui::rgb(color));
                    }
                }
            },
        );
        let text = typing.text.text().to_owned();
        let name = drawing.name.clone();
        let el = Access::new(Role::MultilineTextInput, format!("Text of {name}"))
            .value(text)
            .editable()
            .current(focused)
            .apply(div().id("shape-text"));
        let enter: Press =
            Rc::new(|this, window, cx| window.focus(&this.shape_tools.text_focus, cx));
        let el = on_set_text(el, cx, enter)
            .track_focus(&self.shape_tools.text_focus)
            .absolute()
            .inset_0()
            .occlude()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|this, _: &Confirm, _, cx| {
                this.edit_shape_text(cx, |b| b.insert("\n"));
            }))
            .on_action(cx.listener(|this, _: &NewLine, _, cx| {
                this.edit_shape_text(cx, |b| b.insert("\n"));
            }))
            .on_action(cx.listener(|this, _: &TabNext, _, cx| {
                this.edit_shape_text(cx, |b| b.insert("\t"));
            }))
            .on_action(cx.listener(|_, _: &TabPrev, _, _| {}))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_shape_text(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo_in_shape(true, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.undo_in_shape(false, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.shape_text_line(true, false, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.shape_text_line(false, false, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.shape_text_line(true, true, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.shape_text_line(false, true, cx);
            }));
        let el = self
            .text_keys(el, TextTarget::Shape, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let focus: FocusHandle = this.shape_tools.text_focus.clone();
                    window.focus(&focus, cx);
                    let extend = event.modifiers.shift;
                    this.point_shape_text(event.position, event.click_count, extend, cx);
                    this.drag = Drag::ShapeText;
                }),
            )
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    this.end_drag((event.modifiers.control, event.modifiers.alt), cx);
                }),
            )
            .child(paint.absolute().size_full())
            .child(self.text_layer(Surface::Field(TextTarget::Shape), cx));
        Some(el.into_any_element())
    }

    /// Undo or Redo while a shape is typed in, which stays selected.
    fn undo_in_shape(&mut self, undo: bool, cx: &mut Context<Self>) {
        let Some(id) = self.typing_shape() else {
            return;
        };
        self.update(cx, |s| {
            if undo {
                s.undo()
            } else {
                s.redo()
            }
            s.select_drawing(Some(id));
        });
    }

    /// Ends typing when the shape is gone from the selection, or the
    /// keyboard from the text.
    pub(super) fn sync_shape_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.shape_tools.starts.take() {
            self.type_in_shape(id, None, window, cx);
        }
        let Some(id) = self.typing_shape() else {
            return;
        };
        let selected = self.state.selected_drawing().map(|d| d.id) == Some(id);
        let held = self.shape_tools.text_focus.is_focused(window)
            || self.menu_open()
            || self.is_modal()
            || !window.is_window_active();
        if !selected || !held {
            self.shape_tools.typing = None;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;
    use zcel_core::print::Font;
    use zcel_core::shape::color::Rgba;
    use zcel_core::shape::gallery::by_label;

    use super::*;

    struct Tens;

    impl Measure for Tens {
        fn width(&self, text: &str, _: &Font) -> f32 {
            text.chars().count() as f32 * 10.
        }
    }

    fn mark(text: &str, x: f64, y: f64) -> Mark {
        Mark::Text {
            text: text.into(),
            font: Font {
                family: "Any".into(),
                size: 10.,
                bold: false,
                italic: false,
            },
            color: Rgba::BLACK,
            spacing: 0.,
            place: Affine::translate(x, y),
            clip: None,
        }
    }

    /// As in Excel: text typed, left and gone on with later is two steps.
    #[gpui::test]
    fn each_time_a_shape_is_typed_in_is_a_step(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let rect = Rect {
            x: 100.,
            y: 60.,
            w: 200.,
            h: 90.,
        };
        let id = wb.update_in(vcx, |wb, window, cx| {
            let oval = by_label("Oval").unwrap();
            wb.update(cx, |s| {
                assert!(s.insert_shape(oval, rect, (false, false)));
            });
            let id = wb.state.selected_drawing().unwrap().id;
            for typed in [["a", "b"], ["c", "d"]] {
                assert!(wb.type_in_shape(id, None, window, cx));
                for letter in typed {
                    wb.edit_shape_text(cx, |b| b.insert(letter));
                }
                wb.leave_shape_text(window, cx);
            }
            id
        });
        let text = |wb: &Workbook| wb.state.shape_text(id).unwrap();
        wb.read_with(vcx, |wb, _| assert_eq!(text(wb), "abcd"));
        for then in ["ab", ""] {
            wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
            wb.read_with(vcx, |wb, _| assert_eq!(text(wb), then));
        }
    }

    #[test]
    fn the_caret_is_at_the_letters_of_a_wrapped_text() {
        // "ab cd" broken after "ab", then a paragraph with a bullet.
        let text = "ab cd\n\nef ";
        let marks = [
            mark("ab", 0., 10.),
            mark("cd", 0., 30.),
            mark("\u{2022}", 0., 70.),
            mark("ef", 20., 70.),
        ];
        let pieces = pieces(&marks, text, &Tens);
        assert_eq!(pieces.len(), 3);
        // After "ab" and its space, which stands at the end of the line.
        let ends: Vec<_> = pieces.iter().map(|p| *p.stops.last().unwrap()).collect();
        assert_eq!(ends, [(3, 30.), (5, 20.), (10, 30.)]);
        // At the break the caret is on the second line.
        assert_eq!(stop_of(&pieces, 3).unwrap().1, 0.);
        assert_eq!(nearest(&pieces, (12., 28.)), Some(4));
        assert_eq!(nearest(&pieces, (500., 9.)), Some(3));
        assert_eq!(line_over(&pieces, 4, true), Some(1));
        assert_eq!(line_over(&pieces, 4, false), Some(7));
        assert_eq!(line_over(&pieces, 1, true), None);
    }

    #[test]
    fn the_marks_about_an_equation_are_as_wide_as_nothing() {
        // The equation is drawn as its letters, without the marks.
        let text = "a \u{fff9}x+1\u{fffb} b";
        let mut found = pieces(&[mark("a x+1 b", 0., 10.)], "a x+1 b", &Tens);
        with_marks(&mut found, text);
        let stops = &found[0].stops;
        // Before the first mark and after it the caret is at one place,
        // and so about the second.
        let at = |byte: usize| stops.iter().find(|s| s.0 == byte).unwrap().1;
        assert_eq!((at(1), at(2), at(5), at(6)), (10., 20., 20., 30.));
        assert_eq!((at(8), at(11), at(12), at(13)), (50., 50., 60., 70.));
        assert_eq!(stops.len(), text.chars().count() + 1);
    }
}
