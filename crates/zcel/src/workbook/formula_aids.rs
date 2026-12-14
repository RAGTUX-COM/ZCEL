//! Help drawn while a formula is typed: references coloured in the text
//! and outlined on the grid, a list of function names to complete, and
//! the arguments and description of the function the caret is in.

use std::ops::Range;

use gpui::{
    Context, Div, KeyBinding, MouseButton, MouseDownEvent, Rgba, SharedString, actions, div,
    prelude::*, px, rgb,
};

use super::{CONTEXT, Workbook, colors};
use crate::state::{Completion, GridState};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [ToggleAbsolute]);

/// Colours for the references of a formula, in turn, as other
/// spreadsheets colour them.
const REF_COLORS: [u32; 6] = [0x1e6fd9, 0xd3382a, 0x7b3fb5, 0x1e8e3e, 0xc27500, 0x0e8a8a];

const LIST_ITEM_H: f32 = 22.;
const LIST_MAX_ITEMS: usize = 8;
const LIST_W: f32 = 200.;

/// The colour of the `index`th reference.
pub(super) fn ref_color(index: usize) -> Rgba {
    rgb(REF_COLORS[index % REF_COLORS.len()])
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("f4", ToggleAbsolute, Some(CONTEXT))]
}

/// The function names offered for the prefix being typed, and which
/// one is highlighted. The highlight starts over when the prefix moves.
#[derive(Default)]
pub(super) struct CompletionUi {
    span: Option<Range<usize>>,
    highlighted: usize,
}

impl Workbook {
    /// The spans of the entry's text to colour as references.
    pub(super) fn reference_colors(&self) -> Vec<(Range<usize>, Rgba)> {
        self.state
            .reference_highlights()
            .into_iter()
            .map(|r| (r.span, ref_color(r.index)))
            .collect()
    }

    /// The list offered for the function name being typed, if any,
    /// with the highlight kept in step with the prefix.
    fn completion(&mut self) -> Option<Completion> {
        let completion = self.state.function_completion();
        let span = completion.as_ref().map(|c| c.span.clone());
        if span != self.completion.span {
            self.completion.span = span;
            self.completion.highlighted = 0;
        }
        completion
    }

    /// Where popups under the active cell go: the cell's left edge and
    /// bottom, from the window's top-left, or `None` when the cell is
    /// off screen or the entry is on another sheet.
    pub(super) fn below_active_cell(&self) -> Option<(f32, f32)> {
        if self.state.editing_away() {
            return None;
        }
        let at = self.state.active();
        if !self.cell_on_screen(at) {
            return None;
        }
        let (row, col) = match self.state.merge_at(at) {
            Some(m) => (m.end.row, m.start.col),
            None => (at.row, at.col),
        };
        Some((
            self.state.header_width() + self.col_x(col),
            self.grid_top()
                + self.state.header_height()
                + self.row_y(row)
                + self.state.row_height(row),
        ))
    }

    /// The function list or the argument hint under the active cell.
    pub(super) fn render_formula_popups(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        self.state.editor()?;
        let (left, top) = self.below_active_cell()?;
        if let Some(completion) = self.completion() {
            return Some(self.render_completion_list(&completion, (left, top), cx));
        }
        self.completion.span = None;
        let call = self.state.call_hint()?;
        let separator = self.state.argument_separator();
        let mut hint = div()
            .flex()
            .items_center()
            .whitespace_nowrap()
            .child(SharedString::from(format!("{}(", call.name)));
        for (i, a) in call.args.iter().enumerate() {
            let sep = if i + 1 < call.args.len() {
                separator.as_str()
            } else {
                ""
            };
            hint = hint.child(
                div()
                    .when(i == call.arg, |d| {
                        d.semibold().text_color(colors::brand_fg())
                    })
                    .child(SharedString::from(format!("{a}{sep}"))),
            );
        }
        // The description on a line of its own under the signature.
        let description = div()
            .whitespace_nowrap()
            .text_color(colors::fg1())
            .child(SharedString::from(call.description));
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top + 2.))
                .px_2()
                .py_1()
                .bg(colors::bg1())
                .border_1()
                .border_color(colors::stroke1())
                .radius_medium()
                .elevation(tokens::SHADOW8)
                .type_body()
                .text_color(colors::fg3())
                .flex()
                .flex_col()
                .gap_0p5()
                .child(hint.child(")"))
                .child(description),
        )
    }

    fn render_completion_list(
        &self,
        completion: &Completion,
        (left, top): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Div {
        let highlighted = self.completion.highlighted.min(completion.names.len() - 1);
        // Keep the highlighted name among the few shown.
        let first = highlighted.saturating_sub(LIST_MAX_ITEMS - 1);
        let items = completion
            .names
            .iter()
            .enumerate()
            .skip(first)
            .take(LIST_MAX_ITEMS)
            .map(|(i, name)| {
                let name: &'static str = name;
                div()
                    .h(px(LIST_ITEM_H))
                    .px_2()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .when(i == highlighted, |d| d.bg(colors::bg1_hover()))
                    .hover(|d| d.bg(colors::bg1_hover()))
                    .child(SharedString::from(name))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            this.update(cx, |s| s.accept_completion(name));
                        }),
                    )
            });
        div()
            .absolute()
            .left(px(left))
            .top(px(top + 2.))
            .w(px(LIST_W))
            .py_1()
            .flex()
            .flex_col()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_accessible())
            .radius_medium()
            .elevation(tokens::SHADOW16)
            .text_color(colors::fg1())
            .type_body()
            .children(items)
    }

    /// Up and Down move through the function list while it shows;
    /// otherwise `f` runs on the grid.
    pub(super) fn step_completion_or(
        &mut self,
        delta: isize,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState),
    ) {
        match self.completion() {
            Some(c) => {
                let n = c.names.len() as isize;
                let i = self.completion.highlighted as isize;
                self.completion.highlighted = (i + delta).rem_euclid(n) as usize;
                cx.notify();
            }
            None => self.update(cx, f),
        }
    }

    /// Tab takes the highlighted function while the list shows;
    /// otherwise `f` runs on the grid.
    pub(super) fn accept_completion_or(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState),
    ) {
        match self.completion() {
            Some(c) => {
                let name = c.names[self.completion.highlighted.min(c.names.len() - 1)];
                self.update(cx, |s| s.accept_completion(name));
            }
            None => self.update(cx, f),
        }
    }
}
