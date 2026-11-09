//! Hyperlinks in the window: the link bar that puts one on the selection,
//! the look of linked cells, and following a link with Cmd+click (Ctrl
//! elsewhere) or Open Hyperlink.

use gpui::{
    App, Context, Div, FocusHandle, KeyBinding, KeyDownEvent, MenuItem, MouseButton,
    MouseDownEvent, SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, CellStyle, Color, TextBuffer, Underline};

use super::document::Notice;
use super::{
    Backspace, CONTEXT, Cancel, Confirm, Copy, Cut, Delete, End, Home, JumpLeft, JumpRight,
    MoveLeft, MoveRight, Paste, SelectAll, TabNext, TabPrev, Workbook, colors, with_caret,
};
use crate::state::{Followed, GridState};

actions!(zcel, [InsertHyperlink, OpenHyperlink, RemoveHyperlink]);

const ROW_H: f32 = 32.;
const FIELD_W: f32 = 280.;
const FIELD_CONTEXT: &str = "LinkField";

/// The colour Excel gives a link that has no colour of its own.
const LINK_COLOR: u32 = 0x0563C1;

/// One of the link bar's text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Address,
    Text,
}

/// The bar under the formula bar for inserting or editing a link.
pub(super) struct LinkBar {
    open: bool,
    address: TextBuffer,
    /// What the active cell should show.
    text: TextBuffer,
    address_focus: FocusHandle,
    text_focus: FocusHandle,
}

impl LinkBar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            open: false,
            address: TextBuffer::default(),
            text: TextBuffer::default(),
            address_focus: cx.focus_handle(),
            text_focus: cx.focus_handle(),
        }
    }

    /// Height the bar takes from the grid.
    pub(super) fn height(&self) -> f32 {
        if self.open { ROW_H } else { 0. }
    }

    fn buffer(&mut self, field: Field) -> &mut TextBuffer {
        match field {
            Field::Address => &mut self.address,
            Field::Text => &mut self.text,
        }
    }

    fn focus_handle(&self, field: Field) -> &FocusHandle {
        match field {
            Field::Address => &self.address_focus,
            Field::Text => &self.text_focus,
        }
    }
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Hyperlink…", InsertHyperlink),
        MenuItem::action("Open Hyperlink", OpenHyperlink),
        MenuItem::action("Remove Hyperlink", RemoveHyperlink),
    ]
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    ["cmd", "ctrl"]
        .into_iter()
        .map(|m| KeyBinding::new(&format!("{m}-k"), InsertHyperlink, Some(CONTEXT)))
        .collect()
}

/// `style` as a linked cell is drawn: in link blue and underlined, unless
/// the cell's own style says otherwise.
pub(super) fn link_look(mut style: CellStyle, linked: bool) -> CellStyle {
    if linked {
        if style.font_color.is_none() {
            style.font_color = Some(Color::rgb(LINK_COLOR));
        }
        if style.underline == Underline::None {
            style.underline = Underline::Single;
        }
    }
    style
}

impl Workbook {
    /// The cell's style as drawn, link look included.
    pub(super) fn shown_style(&self, cell: CellRef) -> CellStyle {
        link_look(
            self.state.style_at(cell),
            self.state.link_target(cell).is_some(),
        )
    }

    /// Opens the link bar on the active cell's link, or empty for a new
    /// one, with the caret in the address field.
    pub(super) fn open_link_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let active = self.state.active();
        let address = self
            .state
            .hyperlink_at(active)
            .map(|link| link.target.address())
            .unwrap_or_default();
        self.links.address = TextBuffer::new(address);
        self.links.text = TextBuffer::new(self.state.display(active).unwrap_or_default());
        self.links.open = true;
        window.focus(&self.links.address_focus);
        cx.notify();
    }

    fn close_link_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.links.open = false;
        window.focus(&self.focus);
        cx.notify();
    }

    /// Puts the bar's link on the selection and closes the bar; a problem
    /// keeps it open with the reason in the status bar.
    fn insert_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.links.address.text().to_owned();
        let text = self.links.text.text().to_owned();
        let mut result = Ok(());
        self.update(cx, |s| result = s.set_hyperlink(&address, Some(&text)));
        match result {
            Ok(()) => self.close_link_bar(window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn remove_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update(cx, GridState::clear_hyperlink);
        if self.links.open {
            self.close_link_bar(window, cx);
        }
    }

    /// Follows the link on `cell`, if it has one: selecting cells in the
    /// workbook or opening an address outside it. Says whether there was
    /// one.
    pub(super) fn follow_link(&mut self, cell: CellRef, cx: &mut Context<Self>) -> bool {
        let mut followed = Followed::None;
        self.update(cx, |s| followed = s.follow_link(cell));
        match followed {
            Followed::None => false,
            Followed::Moved => true,
            Followed::Open(url) => {
                cx.open_url(&url);
                true
            }
            Followed::Lost(location) => {
                self.notice = Some(Notice::error(format!(
                    "Can\u{2019}t find \u{201c}{location}\u{201d} in this workbook"
                )));
                cx.notify();
                true
            }
        }
    }

    /// The status bar's word on the active cell's link.
    pub(super) fn link_hint(&self) -> Option<String> {
        if self.state.editor().is_some() {
            return None;
        }
        let active = self.state.active();
        let target = self.state.link_target(active)?;
        let tooltip = self
            .state
            .hyperlink_at(active)
            .and_then(|link| link.tooltip.clone())
            .map(|tip| format!("{tip}: "))
            .unwrap_or_default();
        let open = if cfg!(target_os = "macos") {
            "\u{2318}-click"
        } else {
            "Ctrl+click"
        };
        Some(format!("{tooltip}{} ({open} to open)", target.address()))
    }

    /// The link actions, which work wherever the focus is.
    pub(super) fn link_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertHyperlink, window, cx| {
            this.open_link_bar(window, cx);
        }))
        .on_action(cx.listener(|this, _: &OpenHyperlink, _, cx| {
            let active = this.state.active();
            if !this.follow_link(active, cx) {
                this.notice = Some(Notice::info("The active cell has no hyperlink".to_owned()));
                cx.notify();
            }
        }))
        .on_action(cx.listener(|this, _: &RemoveHyperlink, window, cx| {
            this.remove_link(window, cx);
        }))
    }

    // ---- Rendering -------------------------------------------------------

    pub(super) fn render_link_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.links.open {
            return None;
        }
        let has_link = self.state.hyperlink_at(self.state.active()).is_some();
        let row = Self::row("Link")
            .child(self.render_link_field(Field::Address, window, cx))
            .child(
                div()
                    .px_2()
                    .text_color(colors::muted())
                    .whitespace_nowrap()
                    .child("Text"),
            )
            .child(self.render_link_field(Field::Text, window, cx))
            .child(div().w(px(8.)))
            .child(self.find_button("Insert", true, cx, |this, window, cx| {
                this.insert_link(window, cx)
            }))
            .child(
                self.find_button("Remove", has_link, cx, |this, window, cx| {
                    this.remove_link(window, cx)
                }),
            )
            .child(div().flex_1())
            .child(self.find_button("\u{d7}", true, cx, |this, window, cx| {
                this.close_link_bar(window, cx)
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .bg(colors::header_bg())
                .border_b_1()
                .border_color(colors::header_border())
                .child(row),
        )
    }

    fn render_link_field(&self, field: Field, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = self.links.focus_handle(field).clone();
        let focused = focus.is_focused(window);
        let buffer = match field {
            Field::Address => &self.links.address,
            Field::Text => &self.links.text,
        };
        let content = if focused {
            with_caret(buffer.split_at_cursor())
        } else if buffer.text().is_empty() {
            div().text_color(colors::muted()).child(match field {
                Field::Address => "Web address, mail address or Sheet2!A1",
                Field::Text => "Text to show",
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
            .child(content)
            .on_action(Self::link_edit_listener::<Backspace>(
                field,
                TextBuffer::backspace,
                cx,
            ))
            .on_action(Self::link_edit_listener::<Delete>(
                field,
                TextBuffer::delete,
                cx,
            ))
            .on_action(Self::link_edit_listener::<MoveLeft>(
                field,
                TextBuffer::move_left,
                cx,
            ))
            .on_action(Self::link_edit_listener::<MoveRight>(
                field,
                TextBuffer::move_right,
                cx,
            ))
            .on_action(Self::link_edit_listener::<Home>(
                field,
                TextBuffer::move_home,
                cx,
            ))
            .on_action(Self::link_edit_listener::<JumpLeft>(
                field,
                TextBuffer::move_home,
                cx,
            ))
            .on_action(Self::link_edit_listener::<End>(
                field,
                TextBuffer::move_end,
                cx,
            ))
            .on_action(Self::link_edit_listener::<JumpRight>(
                field,
                TextBuffer::move_end,
                cx,
            ));
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(this.links.focus_handle(field));
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            this.link_field_key_down(field, event, cx)
        }))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| this.insert_link(window, cx)))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_link_bar(window, cx)))
        .on_action(cx.listener(move |this, _: &TabNext, window, cx| {
            this.switch_link_field(field, window, cx)
        }))
        .on_action(cx.listener(move |this, _: &TabPrev, window, cx| {
            this.switch_link_field(field, window, cx)
        }))
        .on_action(cx.listener(move |this, _: &Paste, _, cx| {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            if let Some(line) = text.as_deref().and_then(|t| t.lines().next()) {
                this.links.buffer(field).insert(line.trim());
                cx.notify();
            }
        }))
        // Keep these from reaching the grid while typing here.
        .on_action(cx.listener(|_, _: &Copy, _, _| {}))
        .on_action(cx.listener(|_, _: &Cut, _, _| {}))
        .on_action(cx.listener(|_, _: &SelectAll, _, _| {}))
    }

    /// A listener that edits `field` with `f` when action `A` fires.
    fn link_edit_listener<A: gpui::Action>(
        field: Field,
        f: fn(&mut TextBuffer),
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, _, cx| {
            f(this.links.buffer(field));
            cx.notify();
        })
    }

    /// Tab moves between the two fields.
    fn switch_link_field(&mut self, from: Field, window: &mut Window, cx: &mut Context<Self>) {
        let to = match from {
            Field::Address => Field::Text,
            Field::Text => Field::Address,
        };
        window.focus(self.links.focus_handle(to));
        cx.notify();
    }

    fn link_field_key_down(&mut self, field: Field, event: &KeyDownEvent, cx: &mut Context<Self>) {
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
        self.links.buffer(field).insert(text);
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_cells_take_the_link_look_unless_styled() {
        let plain = link_look(CellStyle::default(), true);
        assert_eq!(plain.font_color, Some(Color::rgb(LINK_COLOR)));
        assert_eq!(plain.underline, Underline::Single);
        let own = CellStyle {
            font_color: Some(Color::rgb(0xC00000)),
            underline: Underline::Double,
            ..CellStyle::default()
        };
        assert_eq!(link_look(own, true), own);
        assert_eq!(link_look(CellStyle::default(), false), CellStyle::default());
    }
}
