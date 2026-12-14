//! The clipboard in the window: what Copy puts on the system clipboard,
//! how Paste tells its own copies (from this or another window) from
//! text written by other apps, and the Paste Special dialog.

use gpui::{
    ClipboardItem, Context, Div, FocusHandle, Global, KeyBinding, MenuItem, Stateful, Window,
    actions, div, prelude::*, px,
};

use super::dialog_field::{disabled_choice, heading};
use super::{CONTEXT, Cancel, Confirm, Workbook, dialog, primary};
use crate::state::{Clip, Operation, PasteSpecial, PasteWhat};

actions!(
    zcel,
    [
        PasteSpecialDialog,
        PasteValues,
        PasteFormats,
        PasteTranspose
    ]
);

/// Excel's dialog is 450 wide with its frame; its choices stand in two
/// columns 209 apart, 25 from one row to the next.
const DIALOG_W: f32 = 450.;
const COLUMN_W: f32 = 209.;
const ROW_H: f32 = 25.;
const DIALOG_CONTEXT: &str = "PasteSpecial";

/// The last copy made in any window of this app. Its id travels with the
/// text on the system clipboard, so a paste can tell whether the text is
/// still that copy's.
pub(super) struct SharedClip(pub Clip);

impl Global for SharedClip {}

/// The Paste Special dialog's choices while it is open.
pub(super) struct PasteSpecialUi {
    pub(super) dialog: Option<PasteSpecial>,
    pub(super) focus: FocusHandle,
}

impl PasteSpecialUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    let mut bindings = vec![
        KeyBinding::new(primary("shift-v"), PasteValues, ctx),
        KeyBinding::new(primary("alt-v"), PasteSpecialDialog, ctx),
    ];
    // Cmd+Ctrl+V is Excel for Mac's Paste Special. Elsewhere the primary
    // key is Ctrl itself, so the same pattern would take Ctrl+V from Paste.
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("cmd-ctrl-v", PasteSpecialDialog, ctx));
    }
    bindings
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Paste Special…", PasteSpecialDialog),
        MenuItem::action("Paste Values", PasteValues),
        MenuItem::action("Paste Formats", PasteFormats),
        MenuItem::action("Paste Transposed", PasteTranspose),
    ]
}

impl Workbook {
    /// Copy or Cut: the selection to the system clipboard as text, with
    /// the copy's id as metadata, and the copy itself shared with the
    /// app's other windows.
    pub(super) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        // A selected picture is what is copied, as an image any
        // application can paste.
        if let Some(image) = self.selected_picture_image() {
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
            if cut {
                self.update(cx, |s| {
                    s.delete_drawing();
                });
            }
            cx.notify();
            return;
        }
        let Some(text) = self.state.copy(cut) else {
            return;
        };
        match self.state.clip().filter(|c| c.text() == text) {
            Some(clip) => {
                cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                    text,
                    clip.id.to_string(),
                ));
                cx.set_global(SharedClip(clip.clone()));
            }
            // Text selected in the entry: plain text.
            None => cx.write_to_clipboard(ClipboardItem::new_string(text)),
        }
        cx.notify();
    }

    /// Pastes the clipboard as `special` says: this window's own copy
    /// while the clipboard still holds its text, another window's copy
    /// when the text is that copy's, else the text itself.
    pub(super) fn paste_with(&mut self, special: PasteSpecial, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let text = item.as_ref().and_then(ClipboardItem::text);
        // An image on the clipboard, with no text beside it, goes on the
        // sheet as a picture at the active cell.
        if text.is_none()
            && let Some(image) = item.as_ref().and_then(|i| {
                i.entries().iter().find_map(|e| match e {
                    gpui::ClipboardEntry::Image(image) => Some(image),
                    gpui::ClipboardEntry::String(_) => None,
                    gpui::ClipboardEntry::ExternalPaths(_) => None,
                })
            })
            && let Some(picture) = zcel_core::Picture::from_bytes(
                image.bytes.clone(),
                Some(match image.format {
                    gpui::ImageFormat::Png => "png",
                    gpui::ImageFormat::Jpeg => "jpeg",
                    gpui::ImageFormat::Webp => "webp",
                    gpui::ImageFormat::Gif => "gif",
                    gpui::ImageFormat::Svg => "svg",
                    gpui::ImageFormat::Bmp => "bmp",
                    gpui::ImageFormat::Tiff => "tiff",
                    gpui::ImageFormat::Ico => "ico",
                    gpui::ImageFormat::Pnm => "pnm",
                }),
            )
        {
            self.update(cx, |s| {
                s.insert_picture(picture, None);
            });
            return;
        }
        let id: Option<u64> = item
            .as_ref()
            .and_then(|i| i.metadata().and_then(|m| m.parse().ok()));
        let own = match (self.state.clip(), text.as_deref()) {
            (Some(clip), Some(text)) if clip.text() == text => Some(clip.clone()),
            (Some(clip), None) => Some(clip.clone()),
            _ => None,
        };
        let clip = own.or_else(|| {
            let shared = cx.try_global::<SharedClip>()?;
            (Some(shared.0.id) == id).then(|| shared.0.clone().foreign())
        });
        self.refusable(cx, |s| s.try_paste_from(clip, text.as_deref(), &special));
    }

    pub(super) fn open_paste_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.paste_special.dialog = Some(PasteSpecial::default());
        window.focus(&self.paste_special.focus, cx);
        cx.notify();
    }

    fn close_paste_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_special.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn apply_paste_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(special) = self.paste_special.dialog else {
            return;
        };
        self.close_paste_special(window, cx);
        self.paste_with(special, cx);
    }

    fn edit_paste_special(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut PasteSpecial)) {
        if let Some(d) = &mut self.paste_special.dialog {
            f(d);
            cx.notify();
        }
    }

    pub(super) fn render_paste_special(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let special = self.paste_special.dialog?;
        // Excel's twelve, down its two columns; `None` is one zcel does
        // not paste, shown as Excel shows what it cannot do now.
        let whats: [(&str, Option<PasteWhat>); 12] = [
            ("&All", Some(PasteWhat::All)),
            ("&Formulas", Some(PasteWhat::Formulas)),
            ("&Values", Some(PasteWhat::Values)),
            ("Forma&ts", Some(PasteWhat::Formats)),
            ("&Comments and Notes", None),
            ("Validatio&n", Some(PasteWhat::Validation)),
            ("All using Source t&heme", None),
            ("All e&xcept borders", None),
            ("Column &widths", Some(PasteWhat::ColumnWidths)),
            (
                "Fo&rmulas and number formats",
                Some(PasteWhat::FormulasAndFormats),
            ),
            (
                "Val&ues and number formats",
                Some(PasteWhat::ValuesAndFormats),
            ),
            ("All mer&ging conditional formats", None),
        ];
        let whats = whats.map(|(label, what)| match what {
            Some(w) => dialog::choice(label, w == special.what, cx, move |this, _, cx| {
                this.edit_paste_special(cx, |d| d.what = w);
            }),
            None => disabled_choice(label, false),
        });
        let ops = [
            ("N&one", Operation::None),
            ("A&dd", Operation::Add),
            ("&Subtract", Operation::Subtract),
            ("&Multiply", Operation::Multiply),
            ("D&ivide", Operation::Divide),
        ]
        .map(|(label, op)| {
            dialog::choice(label, op == special.operation, cx, move |this, _, cx| {
                this.edit_paste_special(cx, |d| d.operation = op);
            })
        });
        // A set stands in two columns: its first half down the left, the
        // rest down the right, `rows` to a column.
        let columns = |name: &'static str, choices: Vec<Stateful<Div>>, rows: f32| {
            dialog::group(
                name,
                choices.into_iter().map(|c| c.w(px(COLUMN_W)).h(px(ROW_H))),
            )
            .mt_1()
            .pl_2()
            .h(px(rows * ROW_H + 2.))
            .flex_col()
            .flex_wrap()
            .items_start()
            .gap_y_0()
            .gap_x_0()
        };
        let boxes = div()
            .mt_2()
            .pl_2()
            .flex()
            .child(
                dialog::checkbox("Skip &blanks", special.skip_blanks, cx, |this, _, cx| {
                    this.edit_paste_special(cx, |d| d.skip_blanks ^= true)
                })
                .w(px(COLUMN_W)),
            )
            .child(dialog::checkbox(
                "Transpos&e",
                special.transpose,
                cx,
                |this, _, cx| this.edit_paste_special(cx, |d| d.transpose ^= true),
            ));
        let body = div()
            .flex()
            .flex_col()
            .child(heading("Paste"))
            .child(columns("Paste", whats.into(), 6.))
            .child(heading("Operation").mt_1())
            .child(columns("Operation", ops.into(), 3.))
            .child(boxes);
        // Paste Link stands at the left, apart; zcel does not link.
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(dialog::disabled_button("Paste &Link"))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_paste_special),
                dialog::button("Cancel", cx, Self::close_paste_special),
            ]));
        let panel = dialog::panel(
            "Paste Special",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.paste_special.focus)
        .child(body)
        .child(buttons)
        .on_action(
            cx.listener(|this, _: &Confirm, window, cx| this.apply_paste_special(window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &Cancel, window, cx| this.close_paste_special(window, cx)),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, |_, _, _| {}))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(PasteSpecialDialog);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn radio(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::RadioButton && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    #[gpui::test]
    fn the_dialog_lists_excels_choices_with_what_zcel_lacks_disabled(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let names: Vec<String> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::RadioButton)
            .map(|a| a.label.to_string())
            .collect();
        assert_eq!(
            names,
            [
                "All",
                "Formulas",
                "Values",
                "Formats",
                "Comments and Notes",
                "Validation",
                "All using Source theme",
                "All except borders",
                "Column widths",
                "Formulas and number formats",
                "Values and number formats",
                "All merging conditional formats",
                "None",
                "Add",
                "Subtract",
                "Multiply",
                "Divide"
            ]
        );
        for name in [
            "Comments and Notes",
            "All using Source theme",
            "All except borders",
            "All merging conditional formats",
        ] {
            assert!(radio(name).disabled, "{name}");
        }
        assert_eq!(radio("All").toggled, Some(Toggled::True));
        assert_eq!(radio("None").toggled, Some(Toggled::True));
        let paste_link = seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::Button && a.label == "Paste Link")
            .unwrap();
        assert!(paste_link.disabled);
        // Excel's access keys choose: Values, Multiply, Transpose.
        assert_eq!(radio("Values").shortcut.as_deref(), Some("Alt+V"));
        vcx.simulate_keystrokes("alt-v alt-m alt-e");
        vcx.run_until_parked();
        let special = wb.read_with(vcx, |wb, _| wb.paste_special.dialog.unwrap());
        assert_eq!(special.what, PasteWhat::Values);
        assert_eq!(special.operation, Operation::Multiply);
        assert!(special.transpose && !special.skip_blanks);
        // The arrows go down the set past what is disabled: from Values
        // to Formats, then to Validation.
        vcx.simulate_keystrokes("alt-v down down");
        vcx.run_until_parked();
        let special = wb.read_with(vcx, |wb, _| wb.paste_special.dialog.unwrap());
        assert_eq!(special.what, PasteWhat::Validation);
    }
}
