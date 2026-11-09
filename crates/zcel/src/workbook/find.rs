//! The find bar under the formula bar: searching the book, stepping
//! through matches, and replacing.

use gpui::{
    App, Context, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, SharedString,
    Window, div, prelude::*, px,
};
use zcel_core::{Found, LookIn, Search, SearchOptions, SearchOrder, TextBuffer};

use super::document::Notice;
use super::{
    Backspace, Cancel, Confirm, ConfirmUp, Copy, Cut, Delete, End, Find, FindNext, FindPrevious,
    Home, JumpLeft, JumpRight, MoveLeft, MoveRight, Paste, Replace, SelectAll, TabNext, TabPrev,
    Workbook, colors, with_caret,
};
use crate::state::Replaced;

/// Height of each row of the find bar.
const ROW_H: f32 = 32.;
const LABEL_W: f32 = 64.;
const FIELD_W: f32 = 240.;
const FIELD_CONTEXT: &str = "FindField";

/// One of the find bar's text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Query,
    Replacement,
}

/// The matches last found, and what they were found for.
struct Matches {
    search: Search,
    all_sheets: bool,
    revision: u64,
    sheet: zcel_core::SheetId,
    found: Vec<Found>,
}

pub(super) struct FindBar {
    open: bool,
    /// Showing the replace field and buttons.
    replacing: bool,
    query: TextBuffer,
    replacement: TextBuffer,
    query_focus: FocusHandle,
    replacement_focus: FocusHandle,
    options: SearchOptions,
    all_sheets: bool,
    /// Kept between frames for the match count.
    matches: Option<Matches>,
}

impl FindBar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            open: false,
            replacing: false,
            query: TextBuffer::default(),
            replacement: TextBuffer::default(),
            query_focus: cx.focus_handle(),
            replacement_focus: cx.focus_handle(),
            options: SearchOptions::default(),
            all_sheets: false,
            matches: None,
        }
    }

    /// Height the bar takes from the grid.
    pub(super) fn height(&self) -> f32 {
        match (self.open, self.replacing) {
            (false, _) => 0.,
            (true, false) => ROW_H,
            (true, true) => 2. * ROW_H,
        }
    }

    /// The search the bar describes, or `None` with no query. Replacing
    /// works on what was typed, so the replace bar always looks in formulas.
    fn search(&self) -> Option<Search> {
        let mut options = self.options;
        if self.replacing {
            options.look_in = LookIn::Formulas;
        }
        Search::new(self.query.text(), options)
    }

    fn buffer(&mut self, field: Field) -> &mut TextBuffer {
        match field {
            Field::Query => &mut self.query,
            Field::Replacement => &mut self.replacement,
        }
    }

    fn focus_handle(&self, field: Field) -> &FocusHandle {
        match field {
            Field::Query => &self.query_focus,
            Field::Replacement => &self.replacement_focus,
        }
    }
}

impl Workbook {
    /// Shows the find bar (with the replace row when `replace`) and puts
    /// the caret in its search field.
    pub(super) fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.find.open = true;
        self.find.replacing = replace;
        window.focus(&self.find.query_focus);
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        window.focus(&self.focus);
        cx.notify();
    }

    fn query_text(&self) -> String {
        self.find.query.text().to_owned()
    }

    /// Goes to the next (or previous) match. With nothing to search for,
    /// opens the find bar instead.
    pub(super) fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.find.search() else {
            self.open_find(self.find.replacing, window, cx);
            return;
        };
        let within = self.state.search_scope(self.find.all_sheets);
        self.notice = match self.state.find_step(&search, within, forward) {
            Some(_) => None,
            None if self.state.error().is_some() => None,
            None => Some(Notice::info(format!(
                "No matches for \u{201c}{}\u{201d}",
                self.query_text()
            ))),
        };
        cx.notify();
    }

    fn replace(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(search) = self.find.search() else {
            return;
        };
        let within = self.state.search_scope(self.find.all_sheets);
        let with = self.find.replacement.text().to_owned();
        let mut done = Replaced::default();
        self.update(cx, |s| {
            done = if all {
                s.replace_all(&search, within, &with)
            } else {
                s.replace_current(&search, within, &with)
            };
        });
        let Replaced { cells, invalid } = done;
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let skipped = (invalid > 0).then(|| {
            format!(
                "{invalid} cell{} left alone: the result would not be a valid formula",
                plural(invalid)
            )
        });
        self.notice = match (cells, skipped) {
            (0, Some(skipped)) => Some(Notice::error(skipped)),
            (n, Some(skipped)) => Some(Notice::error(format!(
                "Replaced {n} cell{}; {skipped}",
                plural(n)
            ))),
            (0, None) => {
                let here = self.state.here();
                let any = search.find_next(&self.state.book, within, here, true);
                any.is_none().then(|| {
                    Notice::info(format!(
                        "No matches for \u{201c}{}\u{201d}",
                        self.query_text()
                    ))
                })
            }
            (n, None) if all => Some(Notice::info(format!("Replaced {n} cell{}", plural(n)))),
            (_, None) => None,
        };
        cx.notify();
    }

    /// The find bar's actions, which work wherever the focus is.
    pub(super) fn find_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Find, window, cx| this.open_find(false, window, cx)))
            .on_action(
                cx.listener(|this, _: &Replace, window, cx| this.open_find(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FindNext, window, cx| this.find_step(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FindPrevious, window, cx| this.find_step(false, window, cx)),
            )
    }

    /// "3 of 12": where the active cell is among the matches.
    fn match_count(&mut self) -> String {
        let Some(search) = self.find.search() else {
            return String::new();
        };
        let (revision, sheet) = (self.state.revision(), self.state.sheet());
        let all_sheets = self.find.all_sheets;
        let stale = self.find.matches.as_ref().is_none_or(|m| {
            m.search != search
                || m.all_sheets != all_sheets
                || m.revision != revision
                || (!all_sheets && m.sheet != sheet)
        });
        if stale {
            let found = search.find_all(&self.state.book, self.state.search_scope(all_sheets));
            self.find.matches = Some(Matches {
                search,
                all_sheets,
                revision,
                sheet,
                found,
            });
        }
        let Some(m) = &self.find.matches else {
            return String::new();
        };
        let here = self.state.here();
        match (
            m.found.len(),
            m.search.position(&self.state.book, &m.found, here),
        ) {
            (0, _) => "No matches".to_owned(),
            (n, Some(i)) => format!("{} of {n}", i + 1),
            (1, None) => "1 match".to_owned(),
            (n, None) => format!("{n} matches"),
        }
    }

    // ---- Rendering -------------------------------------------------------

    pub(super) fn render_find_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.find.open {
            return None;
        }
        let count = self.match_count();
        let options = self.find.options;
        let replacing = self.find.replacing;

        let find_row = Self::row("Find")
            .child(self.render_field(Field::Query, window, cx))
            .child(
                div()
                    .w(px(84.))
                    .px_2()
                    .text_xs()
                    .text_color(colors::muted())
                    .whitespace_nowrap()
                    .child(count),
            )
            .child(self.find_button("Previous", true, cx, |this, window, cx| {
                this.find_step(false, window, cx)
            }))
            .child(self.find_button("Next", true, cx, |this, window, cx| {
                this.find_step(true, window, cx)
            }))
            .child(div().w(px(8.)))
            .child(
                self.toggle("Match case", options.match_case, true, cx, |bar| {
                    bar.options.match_case ^= true;
                }),
            )
            .child(
                self.toggle("Whole cell", options.whole_cell, true, cx, |bar| {
                    bar.options.whole_cell ^= true;
                }),
            )
            .child(self.toggle(
                match (replacing, options.look_in) {
                    (false, LookIn::Values) => "In values",
                    _ => "In formulas",
                },
                false,
                !replacing,
                cx,
                |bar| {
                    bar.options.look_in = match bar.options.look_in {
                        LookIn::Formulas => LookIn::Values,
                        LookIn::Values => LookIn::Formulas,
                    };
                },
            ))
            .child(self.toggle(
                if self.find.all_sheets {
                    "All sheets"
                } else {
                    "This sheet"
                },
                false,
                true,
                cx,
                |bar| bar.all_sheets ^= true,
            ))
            .child(self.toggle(
                match options.order {
                    SearchOrder::ByRows => "By rows",
                    SearchOrder::ByColumns => "By columns",
                },
                false,
                true,
                cx,
                |bar| {
                    bar.options.order = match bar.options.order {
                        SearchOrder::ByRows => SearchOrder::ByColumns,
                        SearchOrder::ByColumns => SearchOrder::ByRows,
                    };
                },
            ))
            .child(div().flex_1())
            .child(self.find_button("\u{d7}", true, cx, |this, window, cx| {
                this.close_find(window, cx)
            }));

        let replace_row = replacing.then(|| {
            let can_replace = !self.find.query.text().is_empty();
            Self::row("Replace")
                .child(self.render_field(Field::Replacement, window, cx))
                .child(div().w(px(84.)))
                .child(self.find_button("Replace", can_replace, cx, |this, _, cx| {
                    this.replace(false, cx)
                }))
                .child(
                    self.find_button("Replace All", can_replace, cx, |this, _, cx| {
                        this.replace(true, cx)
                    }),
                )
        });

        Some(
            div()
                .flex()
                .flex_col()
                .bg(colors::header_bg())
                .border_b_1()
                .border_color(colors::header_border())
                .child(find_row)
                .children(replace_row),
        )
    }

    pub(super) fn row(label: &'static str) -> Div {
        div()
            .h(px(ROW_H))
            .flex()
            .items_center()
            .gap_1()
            .pr_2()
            .child(
                div()
                    .w(px(LABEL_W))
                    .px_2()
                    .text_color(colors::muted())
                    .child(label),
            )
    }

    /// A clickable label. Clicks keep the focus where it is.
    pub(super) fn find_button(
        &self,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let button = div()
            .px_2()
            .py(px(2.))
            .rounded_sm()
            .border_1()
            .border_color(colors::header_border())
            .bg(gpui::white())
            .whitespace_nowrap()
            .text_xs()
            .child(label);
        if !enabled {
            return button.text_color(colors::muted()).opacity(0.5);
        }
        button
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_click(this, window, cx);
                }),
            )
    }

    /// A button for a search option, highlighted while `on`.
    fn toggle(
        &self,
        label: &'static str,
        on: bool,
        enabled: bool,
        cx: &mut Context<Self>,
        flip: impl Fn(&mut FindBar) + 'static,
    ) -> Div {
        self.find_button(label, enabled, cx, move |this, _, cx| {
            flip(&mut this.find);
            cx.notify();
        })
        .when(on, |d| {
            d.bg(colors::header_active_bg())
                .border_color(colors::accent())
                .text_color(colors::accent())
        })
    }

    fn render_field(&self, field: Field, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = self.find.focus_handle(field).clone();
        let focused = focus.is_focused(window);
        let buffer = match field {
            Field::Query => &self.find.query,
            Field::Replacement => &self.find.replacement,
        };
        let content = if focused {
            with_caret(buffer.split_at_cursor())
        } else if buffer.text().is_empty() {
            div().text_color(colors::muted()).child(match field {
                Field::Query => "Find",
                Field::Replacement => "Replace with",
            })
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };

        let el = div()
            .key_context(FIELD_CONTEXT)
            .track_focus(&focus)
            .w(px(FIELD_W))
            .h(px(ROW_H - 8.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(gpui::white())
            .border_1()
            .border_color(if focused {
                colors::accent()
            } else {
                colors::header_border()
            })
            .cursor_text()
            .child(content);
        let el = el
            .on_action(Self::edit_listener::<Backspace>(
                field,
                TextBuffer::backspace,
                cx,
            ))
            .on_action(Self::edit_listener::<Delete>(field, TextBuffer::delete, cx))
            .on_action(Self::edit_listener::<MoveLeft>(
                field,
                TextBuffer::move_left,
                cx,
            ))
            .on_action(Self::edit_listener::<MoveRight>(
                field,
                TextBuffer::move_right,
                cx,
            ))
            .on_action(Self::edit_listener::<Home>(
                field,
                TextBuffer::move_home,
                cx,
            ))
            .on_action(Self::edit_listener::<JumpLeft>(
                field,
                TextBuffer::move_home,
                cx,
            ))
            .on_action(Self::edit_listener::<End>(field, TextBuffer::move_end, cx))
            .on_action(Self::edit_listener::<JumpRight>(
                field,
                TextBuffer::move_end,
                cx,
            ));
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(this.find.focus_handle(field));
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            this.field_key_down(field, event, cx)
        }))
        .on_action(
            cx.listener(move |this, _: &Confirm, window, cx| match field {
                Field::Query => this.find_step(true, window, cx),
                Field::Replacement => this.replace(false, cx),
            }),
        )
        .on_action(cx.listener(|this, _: &ConfirmUp, window, cx| this.find_step(false, window, cx)))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_find(window, cx)))
        .on_action(cx.listener(|this, _: &TabNext, window, cx| this.switch_field(window, cx)))
        .on_action(cx.listener(|this, _: &TabPrev, window, cx| this.switch_field(window, cx)))
        .on_action(cx.listener(move |this, _: &Paste, _, cx| {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            if let Some(line) = text.as_deref().and_then(|t| t.lines().next()) {
                this.find.buffer(field).insert(line);
                cx.notify();
            }
        }))
        // Keep these from reaching the grid while typing here.
        .on_action(cx.listener(|_, _: &Copy, _, _| {}))
        .on_action(cx.listener(|_, _: &Cut, _, _| {}))
        .on_action(cx.listener(|_, _: &SelectAll, _, _| {}))
    }

    /// A listener that edits `field` with `f` when action `A` fires.
    fn edit_listener<A: gpui::Action>(
        field: Field,
        f: fn(&mut TextBuffer),
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, _, cx| {
            f(this.find.buffer(field));
            cx.notify();
        })
    }

    /// Tab moves between the search and replace fields.
    fn switch_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.replacing {
            let to = if self.find.query_focus.is_focused(window) {
                Field::Replacement
            } else {
                Field::Query
            };
            window.focus(self.find.focus_handle(to));
            cx.notify();
        }
    }

    fn field_key_down(&mut self, field: Field, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.platform {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        self.find.buffer(field).insert(text);
        cx.stop_propagation();
        cx.notify();
    }
}
