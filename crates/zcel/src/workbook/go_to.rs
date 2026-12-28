//! The Go To dialog (F5, Ctrl+G): Excel's list of the names to go to and
//! its Reference box. The grid does the going (`state/names.rs`). The
//! Watch Window's Add Watch is the same box of a reference with other
//! words, so it is drawn here too.

use gpui::{Context, Div, FocusHandle, SharedString, Window, div, prelude::*};
use zcel_core::TextBuffer;

use super::dialog_field::{column, error_line};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, GoTo, Workbook, controls, dialog, widgets};
use crate::state::BoxStyle;

/// Excel's Go To is 294 wide, its list of names 145 high.
const DIALOG_W: f32 = 294.;
const LIST_H: f32 = 145.;
const DIALOG_CONTEXT: &str = "GoToDialog";
/// Add Watch: wide enough for its one line of words, which are Excel's.
const WATCH_W: f32 = 380.;
const WATCH_LABEL: &str = "&Select the cells that you would like to watch the value of:";

pub(super) struct GoToDialog {
    /// The names that stand for cells, as Excel lists them, or the
    /// places a trace arrow leads to on other sheets.
    names: Vec<String>,
    /// The name chosen in the list.
    picked: Option<usize>,
    text: TextBuffer,
    error: Option<String>,
    /// It is Add Watch: the cells are watched, not gone to.
    watch: bool,
}

pub(super) struct GoToUi {
    pub(super) dialog: Option<GoToDialog>,
    pub(super) focus: FocusHandle,
}

impl GoToUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.text)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.text)
    }
}

impl Workbook {
    pub(super) fn go_to_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &GoTo, window, cx| this.open_go_to(window, cx)))
    }

    /// Going somewhere waits for no calculation, and an entry taken first
    /// starts one as it does without the dialog.
    fn open_go_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut taken = false;
        self.update_at_once(cx, |s| taken = s.commit());
        if !taken {
            cx.notify();
            return;
        }
        self.go_to_ui.dialog = Some(GoToDialog {
            names: self.state.go_to_names(),
            picked: None,
            text: TextBuffer::default(),
            error: None,
            watch: false,
        });
        window.focus(&self.go_to_ui.focus, cx);
        cx.notify();
    }

    /// Go To listing `places` in place of the names: where an arrow
    /// from or to other sheets leads, as Excel lists it when the arrow
    /// is double-clicked.
    pub(super) fn open_go_to_list(
        &mut self,
        places: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.go_to_ui.dialog = Some(GoToDialog {
            names: places,
            picked: None,
            text: TextBuffer::default(),
            error: None,
            watch: false,
        });
        window.focus(&self.go_to_ui.focus, cx);
        cx.notify();
    }

    /// Add Watch: asks for the cells to watch, the selection offered as
    /// Excel offers it.
    pub(super) fn open_add_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let mut text = TextBuffer::new(self.state.watch_reference());
        text.select_all();
        self.go_to_ui.dialog = Some(GoToDialog {
            names: Vec::new(),
            picked: None,
            text,
            error: None,
            watch: true,
        });
        window.focus(&self.go_to_ui.focus, cx);
        cx.notify();
    }

    fn close_go_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let watch = self.go_to_ui.dialog.take().is_some_and(|d| d.watch);
        if watch && self.has_task_pane() {
            // Back to the Watch Window it was asked from.
            self.focus_task_pane(window, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// OK: selects the cells Reference stands for, on their sheet, or
    /// says why it cannot and keeps the dialog.
    fn confirm_go_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.go_to_ui.dialog.as_ref() else {
            return;
        };
        let text = d.text.text().to_owned();
        let watch = d.watch;
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = if watch {
                s.add_watches(&text).map(|_| ())
            } else {
                s.go_to_reference(&text)
            };
        });
        match result {
            Ok(()) => self.close_go_to(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.go_to_ui.dialog {
                    d.error = Some(e);
                    d.text.select_all();
                }
                cx.notify();
            }
        }
    }

    /// Chooses a name of the list, which fills Reference as Excel does.
    pub(super) fn pick_go_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.go_to_ui.dialog
            && let Some(name) = d.names.get(at)
        {
            d.picked = Some(at);
            d.text = TextBuffer::new(name.clone());
            d.text.select_all();
            d.error = None;
        }
        cx.notify();
    }

    /// Add Watch: Excel's words over the box of the reference, and Add
    /// for OK.
    fn render_add_watch(
        &self,
        d: &GoToDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let label = dialog::label(WATCH_LABEL);
        let reference = self.dialog_ref_field(
            TextTarget::GoTo,
            &WATCH_LABEL.replace('&', ""),
            d.text.text(),
            true,
            BoxStyle::REFERENCE.named(),
            window,
            cx,
            |_, _, _| {},
        );
        let buttons = dialog::buttons([
            dialog::default_button("&Add", cx, Self::confirm_go_to),
            dialog::button("Cancel", cx, Self::close_go_to),
        ]);
        let panel = dialog::panel("Add Watch", WATCH_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.go_to_ui.focus)
            .child(column().gap_1().child(label).child(reference))
            .children(error_line(d.error.as_deref()))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm_go_to(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_go_to(window, cx)));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::GoTo, cx)),
        )
    }

    pub(super) fn render_go_to(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.go_to_ui.dialog.as_ref()?;
        if d.watch {
            return self.render_add_watch(d, window, cx);
        }
        // A label is made before its control, which takes its access key.
        let list_label = dialog::label("&Go to:");
        let rows = d.names.iter().enumerate().map(|(i, name)| {
            let picked = d.picked == Some(i);
            widgets::row(
                i,
                SharedString::from(name.clone()),
                picked,
                false,
                cx,
                move |this, _, cx| this.pick_go_to(i, cx),
            )
        });
        let list = widgets::list_box("Go to", LIST_H).children(rows);
        let reference_label = dialog::label("&Reference:");
        let reference = self.dialog_field(
            TextTarget::GoTo,
            "Reference",
            d.text.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        let special = dialog::button("&Special...", cx, |this, window, cx| {
            this.close_go_to(window, cx);
            this.open_special(window, cx);
        });
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(special.min_w(gpui::px(controls::BUTTON_W)))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_go_to),
                dialog::button("Cancel", cx, Self::close_go_to),
            ]));
        let panel = dialog::panel("Go To", DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.go_to_ui.focus)
            .child(
                column()
                    .gap_1()
                    .child(list_label)
                    .child(list)
                    .child(reference_label)
                    .child(reference),
            )
            .children(error_line(d.error.as_deref()))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm_go_to(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_go_to(window, cx)));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::GoTo, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRange, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn f5_opens_excels_go_to_and_a_reference_or_a_name_selects_its_cells(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            wb.state
                .define_name("Totals", None, "Sheet1!$C$3:$D$4")
                .unwrap();
        });
        vcx.simulate_keystrokes("f5");
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Go To");
        of(Role::ListBox, "Go to");
        of(Role::ListBoxOption, "Totals");
        let reference = of(Role::TextInput, "Reference");
        assert!(reference.current);
        assert_eq!(reference.shortcut.as_deref(), Some("Alt+R"));
        assert!(!of(Role::Button, "Special...").disabled);
        // A reference that is none keeps the dialog and says so.
        vcx.simulate_input("no such place");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let error = wb.read_with(vcx, |wb, _| {
            wb.go_to_ui.dialog.as_ref().and_then(|d| d.error.clone())
        });
        assert_eq!(error.as_deref(), Some("Reference isn't valid."));
        // Said to a screen reader as it appears.
        let frame = seen::last_frame();
        let alert = frame.iter().find(|a| a.role == Role::Alert);
        assert_eq!(alert.unwrap().label, "Reference isn't valid.");
        // Typing takes its place: a reference selects its cells.
        vcx.simulate_input("B2:C5");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let range = |a: (u32, u32), b: (u32, u32)| {
            CellRange::new(CellRef::new(a.0, a.1), CellRef::new(b.0, b.1))
        };
        let (open, selection) = wb.read_with(vcx, |wb, _| {
            (wb.go_to_ui.dialog.is_some(), wb.state.selection())
        });
        assert!(!open);
        assert_eq!(selection, range((1, 1), (4, 2)));
        // Several with commas select them all, from the Name Box too.
        for keys in ["ctrl-g", "alt-f3"] {
            if cfg!(target_os = "macos") && keys == "ctrl-g" {
                continue;
            }
            wb.update(vcx, |wb, _| wb.state.select(CellRef::new(8, 8), false));
            vcx.simulate_keystrokes(keys);
            vcx.simulate_input("A1,C3:D4,Totals");
            vcx.simulate_keystrokes("enter");
            vcx.run_until_parked();
            let areas = wb.read_with(vcx, |wb, _| wb.state.areas());
            let totals = range((2, 2), (3, 3));
            assert_eq!(areas, [range((0, 0), (0, 0)), totals, totals], "{keys}");
        }
        // A name of the list fills Reference, and OK goes to its cells.
        vcx.simulate_keystrokes("f5");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.pick_go_to(0, cx));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let selection = wb.read_with(vcx, |wb, _| wb.state.selection());
        assert_eq!(selection, range((2, 2), (3, 3)));
        // Escape closes it and nothing moves.
        vcx.simulate_keystrokes("f5 escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.go_to_ui.dialog.is_none()));
    }
}
