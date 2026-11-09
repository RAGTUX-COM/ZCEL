//! The sheet tab bar: switching, adding, renaming in place and deleting.

use gpui::{
    Context, KeyDownEvent, MouseButton, MouseDownEvent, PromptLevel, SharedString, Window, div,
    prelude::*, px,
};
use zcel_core::{SheetId, TextBuffer};

use super::document::Notice;
use super::{
    Backspace, Cancel, Confirm, Delete, End, Home, MoveLeft, MoveRight, Workbook, colors,
    with_caret,
};

pub(super) const TAB_BAR_H: f32 = 28.;
const TAB_CONTEXT: &str = "SheetTab";

impl Workbook {
    pub(super) fn render_tabs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Clicking anywhere else ends a rename, keeping the new name.
        if self.renaming.is_some() && !self.rename_focus.is_focused(window) {
            self.finish_rename(true, window, cx);
        }
        let current = self.state.sheet();
        let tabs: Vec<_> = self
            .state
            .book
            .visible_sheet_ids()
            .into_iter()
            .map(|sheet| self.render_tab(sheet, sheet == current, cx))
            .collect();
        let add = div()
            .id("add-sheet")
            .px_3()
            .h_full()
            .flex()
            .items_center()
            .text_color(colors::muted())
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child("+")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus);
                    this.update(cx, |s| s.add_sheet());
                }),
            );
        div()
            .h(px(TAB_BAR_H))
            .flex()
            .bg(colors::header_bg())
            .border_t_1()
            .border_color(colors::header_border())
            .overflow_hidden()
            .children(tabs)
            .child(add)
    }

    fn render_tab(&self, sheet: SheetId, active: bool, cx: &mut Context<Self>) -> gpui::Div {
        let tab = div()
            .px_3()
            .flex()
            .items_center()
            .border_r_1()
            .border_color(colors::header_border())
            .when(active, |d| {
                d.bg(gpui::white())
                    .text_color(colors::accent())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .when(!active, |d| d.text_color(colors::muted()))
            .relative()
            .when_some(
                self.state.book.tab_color(sheet).map(super::styling::color),
                |d, c| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(3.))
                            .bg(c),
                    )
                },
            );

        if active && let Some(buffer) = &self.renaming {
            return tab
                .key_context(TAB_CONTEXT)
                .track_focus(&self.rename_focus)
                .min_w(px(60.))
                .child(with_caret(buffer.split_at_cursor()))
                .on_key_down(cx.listener(Self::rename_key_down))
                .on_action(
                    cx.listener(|this, _: &Confirm, window, cx| {
                        this.finish_rename(true, window, cx)
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| {
                        this.finish_rename(false, window, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &Backspace, _, cx| {
                    this.edit_name(cx, TextBuffer::backspace)
                }))
                .on_action(
                    cx.listener(|this, _: &Delete, _, cx| this.edit_name(cx, TextBuffer::delete)),
                )
                .on_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                    this.edit_name(cx, TextBuffer::move_left)
                }))
                .on_action(cx.listener(|this, _: &MoveRight, _, cx| {
                    this.edit_name(cx, TextBuffer::move_right)
                }))
                .on_action(
                    cx.listener(|this, _: &Home, _, cx| this.edit_name(cx, TextBuffer::move_home)),
                )
                .on_action(
                    cx.listener(|this, _: &End, _, cx| this.edit_name(cx, TextBuffer::move_end)),
                );
        }

        let name = SharedString::from(self.state.book.sheet_name(sheet).to_owned());
        tab.cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child(name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // Keep the root from refocusing itself after we choose focus.
                    cx.stop_propagation();
                    window.focus(&this.focus);
                    this.update(cx, |s| s.switch_sheet(sheet));
                    if event.click_count >= 2 {
                        this.start_rename(window, cx);
                    }
                }),
            )
    }

    /// Starts renaming the current sheet in its tab.
    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            return;
        }
        let name = self.state.book.sheet_name(self.state.sheet()).to_owned();
        self.renaming = Some(TextBuffer::new(name));
        window.focus(&self.rename_focus);
        cx.notify();
    }

    /// Ends a rename, applying the new name if `keep`. An invalid name keeps
    /// the editor open with the reason in the status bar.
    fn finish_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buffer) = self.renaming.take() else {
            return;
        };
        if keep && let Err(e) = self.state.rename_sheet(buffer.text().trim()) {
            self.notice = Some(Notice::error(e.to_string()));
            self.renaming = Some(buffer);
            window.focus(&self.rename_focus);
            cx.notify();
            return;
        }
        if keep {
            self.notice = None;
        }
        window.focus(&self.focus);
        cx.notify();
    }

    fn edit_name(&mut self, cx: &mut Context<Self>, edit: fn(&mut TextBuffer)) {
        if let Some(buffer) = &mut self.renaming {
            edit(buffer);
            cx.notify();
        }
    }

    fn rename_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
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
        if let Some(buffer) = &mut self.renaming {
            buffer.insert(text);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Deletes the current sheet, asking first unless it is empty.
    pub(super) fn delete_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.state.sheet();
        if self.state.book.sheet_count() == 1 {
            self.notice = Some(Notice::error(zcel_core::SheetError::LastSheet.to_string()));
            cx.notify();
            return;
        }
        if self.state.book.len(sheet) == 0 {
            self.remove_current_sheet(cx);
            return;
        }
        let name = self.state.book.sheet_name(sheet).to_owned();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete the sheet \u{201c}{name}\u{201d}?"),
            Some("Its contents will be deleted, and this cannot be undone."),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |wb, cx| {
                    // Only delete if the same sheet is still showing.
                    if wb.state.sheet() == sheet {
                        wb.remove_current_sheet(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn remove_current_sheet(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.state.remove_sheet() {
            self.notice = Some(Notice::error(e.to_string()));
        }
        cx.notify();
    }
}
