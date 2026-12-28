//! The clipboard in the window: what Copy puts on the system clipboard,
//! how Paste tells its own copies (from this or another window) from
//! text written by other apps, and the Paste Special dialog.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use gpui::{
    App, ClipboardItem, Context, Div, FocusHandle, Global, KeyBinding, MenuItem, PromptLevel,
    Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::CellRef;

use super::dialog_field::{disabled_choice, heading};
use super::document::Notice;
use super::office_clipboard::{self, Held};
use super::{CONTEXT, Cancel, Confirm, Workbook, clipboard_text, copy_picture, dialog, primary};
use crate::state::{Again, Clip, Copied, Operation, PasteSpecial, PasteWhat};

actions!(
    zcel,
    [
        PasteSpecialDialog,
        PasteValues,
        PasteFormats,
        PasteTranspose
    ]
);

/// What Excel asks before dragged cells are dropped on cells that hold
/// something.
pub(super) const REPLACE_QUESTION: &str =
    "There\u{2019}s already data here. Do you want to replace it?";

/// A number that stands for what is on the clipboard: another copy, even of
/// the same text, has another.
pub(super) fn mark_of(item: Option<&ClipboardItem>) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mark = item.and_then(clipboard_text::mark_on);
    mark.hash(&mut hasher);
    // What a mark stands for is one copy, though its text may still be made.
    if mark.is_none() {
        item.and_then(ClipboardItem::text).hash(&mut hasher);
    }
    hasher.finish()
}

impl Workbook {
    /// Drops the dragged selection at `to` (its top-left corner), moved
    /// or with `copy` copied: at once, or after Excel's question when
    /// cells there hold something. The question is asked from the next
    /// frame, which has the window.
    pub(super) fn drop_selection(&mut self, to: CellRef, copy: bool, cx: &mut Context<Self>) {
        if self.state.drop_replaces(to, copy) {
            self.asking_drop = Some((to, copy));
            cx.notify();
        } else {
            self.refusable(cx, |s| s.move_selection(to, copy));
        }
    }

    /// Asks before the drop that waits replaces cells, and drops on OK.
    pub(super) fn ask_before_drop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((to, copy)) = self.asking_drop.take() else {
            return;
        };
        cx.defer_in(window, move |_, window, cx| {
            let answers = ["OK", "Cancel"];
            let answer = window.prompt(PromptLevel::Warning, REPLACE_QUESTION, None, &answers, cx);
            cx.spawn_in(window, async move |this, cx| {
                if answer.await == Ok(0) {
                    let _ = this.update(cx, |wb, cx| {
                        wb.refusable(cx, |s| s.move_selection(to, copy));
                        cx.notify();
                    });
                }
            })
            .detach();
        });
    }
}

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
    /// The copy the clipboard held when the dialog opened.
    clip: Option<Clip>,
    pub(super) focus: FocusHandle,
}

impl PasteSpecialUi {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            dialog: None,
            clip: None,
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

/// An image of the clipboard as a picture for a sheet.
pub(super) fn picture_of(image: &gpui::Image) -> Option<zcel_core::Picture> {
    let kind = match image.format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Jpeg => "jpeg",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Svg => "svg",
        gpui::ImageFormat::Bmp => "bmp",
        gpui::ImageFormat::Tiff => "tiff",
        gpui::ImageFormat::Ico => "ico",
        gpui::ImageFormat::Pnm => "pnm",
    };
    zcel_core::Picture::from_bytes(image.bytes.clone(), Some(kind))
}

impl Workbook {
    /// Copy or Cut: the selection to the system clipboard as text, with
    /// the copy's id as metadata, and the copy itself shared with the
    /// app's other windows.
    pub(super) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        // A selected drawing is what is copied.
        if self.copy_selected_drawing(cut, cx) {
            return;
        }
        let held = match (self.state.copy_selection(cut), self.state.clip()) {
            (Some(Copied::Cells), Some(clip)) => {
                clipboard_text::copy_out(clip, cx);
                cx.set_global(SharedClip(clip.clone()));
                Held::Cells(Arc::new(clip.clone()), cx.entity_id())
            }
            // Text selected in the entry: plain text.
            (Some(Copied::Text(text)), _) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Held::Text(text.into())
            }
            _ => {
                // Several areas that Excel will not copy either: said.
                self.apply(cx, |_| {});
                return;
            }
        };
        office_clipboard::keep(held, cx);
        cx.notify();
    }

    /// Pastes the clipboard as `special` says: this window's own copy
    /// while the clipboard still holds its text, another window's copy
    /// when the text is that copy's, else the text itself.
    pub(super) fn paste_with(&mut self, special: PasteSpecial, cx: &mut Context<Self>) {
        if self.state.editor().is_some() {
            // Into the text of the entry.
            clipboard_text::finish(cx);
        }
        let item = cx.read_from_clipboard();
        if self.paste_copied_drawing(item.as_ref(), cx) {
            return;
        }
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
            && let Some(picture) = picture_of(image)
        {
            // One made here is as large as what it is of.
            let size = item.as_ref().and_then(|i| copy_picture::size_of(i, cx));
            self.update(cx, |s| {
                match size {
                    Some(size) => s.insert_picture_sized(picture, size),
                    None => s.insert_picture(picture, None),
                };
            });
            return;
        }
        let clip = self.copy_on(item.as_ref(), cx);
        if clip.is_none() && item.as_ref().is_some_and(clipboard_text::is_unfinished) {
            self.notice = Some(Notice::info(
                "The cells copied in the other zcel are not ready yet. Paste again in a moment.",
            ));
            cx.notify();
            return;
        }
        if self.is_calculating() && self.state.editor().is_some() {
            // Into the text of the entry.
            self.update_at_once(cx, |s| {
                let _ = s.try_paste_from(clip, text.as_deref(), &special);
            });
            return;
        }
        // Cells cut go to one place only, and what a drawing took up is
        // nothing to put on cells.
        let once =
            clip.as_ref().is_some_and(Clip::is_cut) || self.state.selected_drawing().is_some();
        let mark = mark_of(item.as_ref());
        self.refusable_in_a_moment(cx, |s| {
            let steps = s.steps_made();
            let result = s.paste_offering(clip, text.as_deref(), &special);
            if !once && result.is_ok() && s.steps_made() != steps {
                s.can_be_repeated(Again::Paste(special, mark));
            }
            result
        });
    }

    /// The copy of cells the clipboard's `item` is: this window's own, or
    /// another window's; `None` for text from elsewhere.
    pub(super) fn copy_on(&self, item: Option<&ClipboardItem>, cx: &App) -> Option<Clip> {
        let own = self.state.clip();
        let marked = |clip: &&Clip| item.is_some_and(|i| clipboard_text::is_marked(i, clip));
        if let Some(clip) = own.filter(marked) {
            return Some(clip.clone());
        }
        if let Some(shared) = cx.try_global::<SharedClip>().map(|s| &s.0)
            && marked(&shared)
        {
            return Some(shared.clone().foreign());
        }
        // Another zcel's.
        if item.is_some_and(clipboard_text::is_unfinished) {
            return None;
        }
        // Without the mark: a program that keeps what was copied puts the
        // text back alone. Something else than text is not the copy.
        let Some(item) = item else {
            return own.cloned();
        };
        let text = |e: &gpui::ClipboardEntry| matches!(e, gpui::ClipboardEntry::String(_));
        let same = |clip: &&Clip| match item.text() {
            Some(text) => clip.text_made() == Some(text.as_str()),
            None => item.entries().iter().all(text),
        };
        own.filter(same).cloned()
    }

    pub(super) fn open_paste_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let clip = self.copy_on(cx.read_from_clipboard().as_ref(), cx);
        self.paste_special.clip = clip;
        self.paste_special.dialog = Some(PasteSpecial::default());
        window.focus(&self.paste_special.focus, cx);
        cx.notify();
    }

    fn close_paste_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_special.dialog = None;
        self.paste_special.clip = None;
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

    fn apply_paste_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clip = self.paste_special.clip.take();
        self.close_paste_special(window, cx);
        if let Some(clip) = clip {
            self.update(cx, |s| s.paste_link(&clip));
        }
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
        let clip = self.paste_special.clip.as_ref();
        // Excel's twelve, down its two columns; `None` is one that has
        // nothing to paste now.
        let conditional = clip
            .is_some_and(Clip::has_conditional)
            .then_some(PasteWhat::MergeConditional);
        let whats: [(&str, Option<PasteWhat>); 12] = [
            ("&All", Some(PasteWhat::All)),
            ("&Formulas", Some(PasteWhat::Formulas)),
            ("&Values", Some(PasteWhat::Values)),
            ("Forma&ts", Some(PasteWhat::Formats)),
            ("&Comments and Notes", Some(PasteWhat::Notes)),
            ("Validatio&n", Some(PasteWhat::Validation)),
            ("All using Source t&heme", Some(PasteWhat::SourceTheme)),
            ("All e&xcept borders", Some(PasteWhat::ExceptBorders)),
            ("Column &widths", Some(PasteWhat::ColumnWidths)),
            (
                "Fo&rmulas and number formats",
                Some(PasteWhat::FormulasAndFormats),
            ),
            (
                "Val&ues and number formats",
                Some(PasteWhat::ValuesAndFormats),
            ),
            ("All mer&ging conditional formats", conditional),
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
            if !special.operates() {
                return disabled_choice(label, op == special.operation);
            }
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
        // Paste Link stands at the left, apart.
        let link = match clip.is_some_and(Clip::links) && special.links() {
            true => dialog::button("Paste &Link", cx, Self::apply_paste_link),
            false => dialog::disabled_button("Paste &Link"),
        };
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(link)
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
                .child(dialog::modal_backdrop(cx))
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

    /// Dragged cells dropped where cells hold something wait for Excel's
    /// question; Cancel leaves everything, OK moves them.
    #[gpui::test]
    fn a_drop_on_cells_that_hold_something_asks_first(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        let at = |cell: &str| -> CellRef { cell.parse().unwrap() };
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_cell(at("A1"), "1").unwrap();
                s.set_cell(at("C1"), "3").unwrap();
                s.set_cell(at("E1"), "=C1").unwrap();
                s.select(at("A1"), false);
            });
        });
        let cells = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let input = |cell: &str| wb.state.input(at(cell)).unwrap_or_default().into_owned();
                [input("A1"), input("B1"), input("C1"), input("E1")]
            })
        };
        // Onto an empty cell: no question.
        wb.update(vcx, |wb, cx| wb.drop_selection(at("B1"), false, cx));
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt());
        assert_eq!(cells(vcx), ["", "1", "3", "=C1"]);
        // Onto C1, which holds 3: asked, and Cancel leaves it.
        wb.update(vcx, |wb, cx| wb.drop_selection(at("C1"), false, cx));
        vcx.run_until_parked();
        assert_eq!(vcx.pending_prompt().unwrap().0, REPLACE_QUESTION);
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert_eq!(cells(vcx), ["", "1", "3", "=C1"]);
        // OK replaces it, and the formula that read the cell replaced
        // reads nothing now, as in Excel.
        wb.update(vcx, |wb, cx| wb.drop_selection(at("C1"), false, cx));
        vcx.run_until_parked();
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert_eq!(cells(vcx), ["", "", "1", "=#REF!"]);
        // A copy onto the cell it came from's neighbour asks too.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.set_cell(at("D1"), "4").unwrap());
            wb.update(cx, |s| s.select(at("C1"), false));
            wb.drop_selection(at("D1"), true, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb
                .state
                .input(at("D1"))
                .map(|i| i.into_owned())),
            Some("1".to_owned())
        );
    }

    fn radio(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::RadioButton && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    #[gpui::test]
    fn the_dialog_lists_excels_choices(cx: &mut TestAppContext) {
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
        // Nothing copied has conditional formats to merge.
        assert!(radio("All merging conditional formats").disabled);
        assert!(!radio("Comments and Notes").disabled);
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
        // The arrows go down the set: from Values to Formats, then to
        // Comments and Notes and to Validation.
        vcx.simulate_keystrokes("alt-v down down down");
        vcx.run_until_parked();
        let special = wb.read_with(vcx, |wb, _| wb.paste_special.dialog.unwrap());
        assert_eq!(special.what, PasteWhat::Validation);
    }

    /// Paste Link is there for a copy of cells, with everything chosen.
    #[gpui::test]
    fn paste_link_writes_formulas_reading_the_copied_cells(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            let a1 = "A1".parse().unwrap();
            wb.state.set_cell(a1, "5").unwrap();
            wb.copy(false, cx);
            wb.state.select("C3".parse().unwrap(), false);
            wb.open_paste_special(window, cx);
        });
        vcx.run_until_parked();
        let link = || {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == Role::Button && a.label == "Paste Link")
                .unwrap()
        };
        assert!(!link().disabled);
        vcx.simulate_keystrokes("alt-v");
        vcx.run_until_parked();
        assert!(link().disabled);
        vcx.simulate_keystrokes("alt-a alt-l");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.paste_special.dialog.is_none());
            let c3 = wb.state.input("C3".parse().unwrap());
            assert_eq!(c3.as_deref(), Some("=$A$1"));
        });
    }
}
