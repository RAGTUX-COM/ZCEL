//! The Sort dialog: several keys, each by values or by a fill colour,
//! ascending or descending, with a header row left out and a case option.

use gpui::{
    Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRange, Color, SheetId, SortKey};

use super::{Cancel, Confirm, Workbook, colors, dialog};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [SortDialog]);

const DIALOG_W: f32 = 620.;
const DIALOG_CONTEXT: &str = "SortDialog";
const MAX_KEYS: usize = 5;

/// One level of the sort.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Level {
    col: u32,
    descending: bool,
    /// `None` sorts by values.
    color: Option<Color>,
}

pub(super) struct SortDialogState {
    sheet: SheetId,
    range: CellRange,
    header: bool,
    case_sensitive: bool,
    levels: Vec<Level>,
    error: Option<String>,
}

pub(super) struct SortUi {
    pub(super) dialog: Option<SortDialogState>,
    pub(super) focus: FocusHandle,
}

impl SortUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![MenuItem::action("Sort…", SortDialog)]
}

impl Workbook {
    pub(super) fn open_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((range, header)) = self.state.sort_scope() else {
            self.notice = Some(super::document::Notice::error(
                "Select a cell in the data to sort",
            ));
            cx.notify();
            return;
        };
        self.sort_ui.dialog = Some(SortDialogState {
            sheet: self.state.sheet(),
            range,
            header,
            case_sensitive: false,
            levels: vec![Level {
                col: self.state.active().col,
                descending: false,
                color: None,
            }],
            error: None,
        });
        window.focus(&self.sort_ui.focus, cx);
        cx.notify();
    }

    fn close_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sort_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_sort_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SortDialogState)) {
        if let Some(d) = &mut self.sort_ui.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sort_ui.dialog.as_ref() else {
            return;
        };
        let keys: Vec<SortKey> = d
            .levels
            .iter()
            .map(|l| {
                let key = if l.descending {
                    SortKey::descending(l.col)
                } else {
                    SortKey::ascending(l.col)
                }
                .with_case(d.case_sensitive);
                match l.color {
                    Some(c) => key.by_color(c),
                    None => key,
                }
            })
            .collect();
        let (range, header) = (d.range, d.header);
        let mut result = Ok(());
        self.apply(cx, |s| result = s.sort_with_keys(range, header, keys));
        match result {
            Ok(()) => self.close_sort_dialog(window, cx),
            Err(e) => self.edit_sort_dialog(cx, |d| d.error = Some(e.to_owned())),
        }
    }

    pub(super) fn render_sort_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let still_open = self
            .sort_ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.sheet == self.state.sheet());
        if !still_open {
            self.sort_ui.dialog = None;
            return None;
        }
        let d = self.sort_ui.dialog.as_ref()?;
        let (range, header) = (d.range, d.header);
        let columns: Vec<(u32, String)> = (range.start.col..=range.end.col)
            .take(64)
            .map(|col| (col, self.state.sort_column_label(range, col, header)))
            .collect();

        let mut levels = div().flex().flex_col().gap_2();
        for (i, level) in d.levels.iter().enumerate() {
            // The controls are made in the order they are drawn, which is
            // the order Tab takes them in.
            let remove = (d.levels.len() > 1).then(|| {
                dialog::button("\u{d7}", cx, move |this, _, cx| {
                    this.edit_sort_dialog(cx, |d| {
                        if d.levels.len() > 1 {
                            d.levels.remove(i);
                        }
                    });
                })
            });
            let column_choices: Vec<Stateful<Div>> = columns
                .iter()
                .map(|(col, label)| {
                    let col = *col;
                    dialog::choice(label.clone(), col == level.col, cx, move |this, _, cx| {
                        this.edit_sort_dialog(cx, |d| {
                            if let Some(l) = d.levels.get_mut(i) {
                                l.col = col;
                                l.color = None;
                            }
                        });
                    })
                })
                .collect();
            let order = [("Ascending", false), ("Descending", true)].map(|(label, desc)| {
                dialog::choice(label, level.descending == desc, cx, move |this, _, cx| {
                    this.edit_sort_dialog(cx, |d| {
                        if let Some(l) = d.levels.get_mut(i) {
                            l.descending = desc;
                        }
                    });
                })
            });
            let colors_here = self.state.sort_colors(range, level.col, header);
            let mut on = div().flex().items_center().gap_1().child(dialog::choice(
                "Values",
                level.color.is_none(),
                cx,
                move |this, _, cx| {
                    this.edit_sort_dialog(cx, |d| {
                        if let Some(l) = d.levels.get_mut(i) {
                            l.color = None;
                        }
                    });
                },
            ));
            for color in colors_here {
                let chosen = level.color.is_some_and(|c| c.to_rgb() == color.to_rgb());
                on = on.child(
                    div()
                        .size(px(18.))
                        .radius_medium()
                        .bg(super::styling::color(color))
                        .border_2()
                        .border_color(if chosen {
                            colors::stroke_focus()
                        } else {
                            colors::stroke_control()
                        })
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.edit_sort_dialog(cx, |d| {
                                    if let Some(l) = d.levels.get_mut(i) {
                                        l.color = Some(color);
                                    }
                                });
                            }),
                        ),
                );
            }
            levels = levels.child(
                // An id of its own, so that the levels' controls, made
                // alike, are told apart.
                div()
                    .id(("sort-level", i))
                    .p_2()
                    .border_1()
                    .border_color(colors::stroke_control())
                    .radius_medium()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_color(colors::fg3()).child(if i == 0 {
                                "Sort by"
                            } else {
                                "Then by"
                            }))
                            .children(remove),
                    )
                    .child(dialog::group("Column", column_choices).flex_wrap())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(dialog::group("Order", order))
                            .child(div().text_color(colors::fg3()).child("Sort on"))
                            .child(on),
                    ),
            );
        }
        let options = div()
            .mt_2()
            .flex()
            .gap_3()
            .child(dialog::checkbox(
                "My data has headers",
                d.header,
                cx,
                |this, _, cx| this.edit_sort_dialog(cx, |d| d.header ^= true),
            ))
            .child(dialog::checkbox(
                "Case sensitive",
                d.case_sensitive,
                cx,
                |this, _, cx| this.edit_sort_dialog(cx, |d| d.case_sensitive ^= true),
            ));
        let add = (d.levels.len() < MAX_KEYS).then(|| {
            let next_col = range.start.col;
            dialog::button("Add Level", cx, move |this, _, cx| {
                this.edit_sort_dialog(cx, |d| {
                    d.levels.push(Level {
                        col: next_col,
                        descending: false,
                        color: None,
                    });
                });
            })
        });
        let buttons = div().mt_3().flex().justify_between().children(add).child(
            div()
                .flex()
                .gap_2()
                .child(dialog::button("Cancel", cx, Self::close_sort_dialog))
                .child(dialog::button("OK", cx, Self::apply_sort_dialog)),
        );
        let panel = dialog::panel("Sort", DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.sort_ui.focus)
            .child(dialog::title("Sort"))
            .child(
                div()
                    .mt_1()
                    .text_color(colors::fg3())
                    .child(SharedString::from(format!("Sorting {range}"))),
            )
            .child(div().mt_2().child(levels))
            .child(options)
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(buttons)
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_sort_dialog(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_sort_dialog(window, cx)),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_sort_dialog))
                .child(panel),
        )
    }
}
