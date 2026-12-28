//! Hyperlinks in the window: the Insert Hyperlink dialog that puts one on
//! the selection, the look of linked cells, and following a link with Cmd+click (Ctrl
//! elsewhere) or Open Hyperlink.

use gpui::{
    App, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, CellStyle, Color, TextBuffer, Underline};

use super::dialog_field::{column, row};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, controls, dialog};
use crate::state::{Followed, GridState};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [InsertHyperlink, OpenHyperlink, RemoveHyperlink]);

/// Excel's Insert Hyperlink is 682 wide, with a bar of what to link to
/// and a file browser. zcel's has the two fields of it that it uses, as
/// wide as Excel draws them (403) after labels 75 wide.
const DIALOG_W: f32 = 500.;
const LABEL_W: f32 = 75.;
const DIALOG_CONTEXT: &str = "LinkDialog";

/// The colour Excel gives a link that has no colour of its own.
const LINK_COLOR: u32 = 0x0563C1;

/// One of the dialog's text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Address,
    Text,
}

/// Insert Hyperlink (Edit Hyperlink on a cell that has a link).
pub(super) struct LinkDialog {
    open: bool,
    address: TextBuffer,
    /// What the active cell should show.
    text: TextBuffer,
    /// The field typing goes to.
    field: Field,
    focus: FocusHandle,
}

impl LinkDialog {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            open: false,
            address: TextBuffer::default(),
            text: TextBuffer::default(),
            field: Field::Address,
            focus: cx.focus_handle(),
        }
    }

    /// Whether the dialog is open over the grid.
    pub(super) fn is_modal(&self) -> bool {
        self.open
    }

    /// The field typing goes to. The two share the dialog's focus, so
    /// whichever is asked for stands for the current one.
    pub(super) fn buffer(&mut self, _field: Field) -> &mut TextBuffer {
        match self.field {
            Field::Address => &mut self.address,
            Field::Text => &mut self.text,
        }
    }

    pub(super) fn buffer_ref(&self, _field: Field) -> &TextBuffer {
        match self.field {
            Field::Address => &self.address,
            Field::Text => &self.text,
        }
    }

    pub(super) fn focus_handle(&self, _field: Field) -> &FocusHandle {
        &self.focus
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
    vec![KeyBinding::new(
        super::primary("k"),
        InsertHyperlink,
        Some(CONTEXT),
    )]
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
        let style = link_look(
            self.state.style_at(cell),
            self.state.link_target(cell).is_some(),
        );
        self.sided(cell, style)
    }

    /// Opens Insert Hyperlink on the active cell's link, or empty for a
    /// new one, with the caret in Address, as Excel's opens.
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
        self.links.field = Field::Address;
        self.links.address.select_all();
        self.links.open = true;
        window.focus(&self.links.focus, cx);
        cx.notify();
    }

    fn close_link_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.links.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// OK: puts the link on the selection and closes the dialog; a
    /// problem keeps it open with the reason in the status bar.
    fn insert_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.links.address.text().to_owned();
        let text = self.links.text.text().to_owned();
        let mut result = Ok(());
        self.apply(cx, |s| result = s.set_hyperlink(&address, Some(&text)));
        match result {
            Ok(()) => self.close_link_bar(window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn remove_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply(cx, GridState::clear_hyperlink);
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
                // Windows may have another program open the address for
                // zcel, on the person's own desktop, which no job of
                // `shots/desk.rs` keeps from it.
                if !cfg!(feature = "shots") {
                    cx.open_url(&url);
                }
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

    /// Excel's Insert Hyperlink, as far as zcel links: Text to display
    /// and Address with Excel's access keys, Remove Link where Excel's
    /// Edit Hyperlink has it, and OK and Cancel. OK waits for an address,
    /// as Excel's does.
    pub(super) fn render_link_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.links.open {
            return None;
        }
        Some(dialog::scope(|| self.link_dialog(window, cx)))
    }

    fn link_dialog(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let d = &self.links;
        let has_link = self.state.hyperlink_at(self.state.active()).is_some();
        let field = |this: &Self, field: Field, name: &str, cx: &mut Context<Self>| {
            let buffer = match field {
                Field::Address => &d.address,
                Field::Text => &d.text,
            };
            this.dialog_field(
                TextTarget::Link(field),
                name,
                buffer.text(),
                d.field == field,
                false,
                window,
                cx,
                move |this, _, cx| {
                    this.links.field = field;
                    cx.notify();
                },
            )
            .flex_1()
        };
        let labelled = |label: Div, control: Stateful<Div>| {
            row()
                .items_center()
                .child(label.w(px(LABEL_W)).flex_none())
                .child(control)
        };
        // A label is made before its control, which takes its access key.
        let text_label = dialog::label("&Text to display:");
        let text = field(self, Field::Text, "Text to display", cx);
        let address_label = dialog::label("Addr&ess:");
        let address = field(self, Field::Address, "Address", cx);
        let hint = div()
            .pl(px(LABEL_W))
            .type_caption()
            .text_color(colors::fg3())
            .child("A web address, a mail address, or a place in this workbook such as Sheet2!A1");
        let remove = if has_link {
            dialog::button("&Remove Link", cx, Self::remove_link)
        } else {
            dialog::disabled_button("&Remove Link")
        };
        let ok = if d.address.text().trim().is_empty() {
            dialog::disabled_button("OK")
        } else {
            dialog::default_button("OK", cx, Self::insert_link)
        };
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(remove.min_w(px(controls::BUTTON_W)))
            .child(dialog::buttons([
                ok,
                dialog::button("Cancel", cx, Self::close_link_bar),
            ]));
        let title = if has_link {
            "Edit Hyperlink"
        } else {
            "Insert Hyperlink"
        };
        let panel = dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.links.focus)
            .child(
                column()
                    .gap_1()
                    .child(labelled(text_label, text))
                    .child(labelled(address_label, address))
                    .child(hint),
            )
            .child(buttons)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.links.focus, cx);
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.insert_link(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_link_bar(window, cx)));
        let panel = self.text_keys(panel, TextTarget::Link(Field::Address), cx);
        dialog::backdrop(cx, |_, _, _| {}).child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod window {
        use gpui::accesskit::Role;
        use gpui::{Entity, TestAppContext, VisualTestContext};
        use zcel_core::Book;

        use super::super::*;
        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;

        fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            wb.update_in(vcx, |wb, _, _| {
                wb.state.set_cell(CellRef::new(0, 0), "zcel").unwrap();
            });
            vcx.dispatch_action(InsertHyperlink);
            vcx.run_until_parked();
            (wb, vcx)
        }

        fn of(role: Role, name: &str) -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        }

        fn has(role: Role, name: &str) -> bool {
            seen::last_frame()
                .iter()
                .any(|a| a.role == role && a.label == name)
        }

        #[gpui::test]
        fn insert_hyperlink_is_a_dialog_that_links_the_cell_in_one_step(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx);
            assert!(has(Role::Dialog, "Insert Hyperlink"));
            // It opens in Address, with the cell's text to display.
            let address = of(Role::TextInput, "Address");
            assert!(address.current);
            assert_eq!(address.shortcut.as_deref(), Some("Alt+E"));
            let text = of(Role::TextInput, "Text to display");
            assert_eq!(text.value.as_deref(), Some("zcel"));
            assert_eq!(text.shortcut.as_deref(), Some("Alt+T"));
            // With no address OK waits, and there is no link to remove.
            assert!(of(Role::Button, "OK").disabled);
            assert!(of(Role::Button, "Remove Link").disabled);
            vcx.simulate_input("https://zcel.org");
            vcx.simulate_keystrokes("alt-t");
            vcx.simulate_input("home");
            vcx.simulate_keystrokes("enter");
            vcx.run_until_parked();
            assert!(!has(Role::Dialog, "Insert Hyperlink"));
            let read = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    let at = CellRef::new(0, 0);
                    (
                        wb.state.hyperlink_at(at).map(|l| l.target.address()),
                        wb.state.display(at),
                    )
                })
            };
            assert_eq!(
                read(&wb, vcx),
                (Some("https://zcel.org".to_owned()), Some("home".to_owned()))
            );
            // On a linked cell it is Edit Hyperlink, and Remove Link works.
            vcx.dispatch_action(InsertHyperlink);
            vcx.run_until_parked();
            assert!(has(Role::Dialog, "Edit Hyperlink"));
            assert_eq!(
                of(Role::TextInput, "Address").value.as_deref(),
                Some("https://zcel.org")
            );
            vcx.simulate_keystrokes("alt-r");
            vcx.run_until_parked();
            assert!(!has(Role::Dialog, "Edit Hyperlink"));
            assert_eq!(read(&wb, vcx).0, None);
            // Escape leaves the cell alone.
            vcx.dispatch_action(InsertHyperlink);
            vcx.run_until_parked();
            vcx.simulate_input("x");
            vcx.simulate_keystrokes("escape");
            vcx.run_until_parked();
            assert_eq!(read(&wb, vcx).0, None);
        }
    }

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
