//! The prompt that opens a delimited text file, after Excel's Text Import
//! Wizard: the file's origin (encoding), its delimiter, the decimal and
//! thousands separators and the order of typed dates, over a preview of
//! the first lines as the sheet would show them. Saving as CSV asks
//! whether to start the file with a UTF-8 byte order mark, as Excel's
//! "CSV UTF-8" type does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Div, FocusHandle, SharedString, Stateful, Window, div, prelude::*, px};
use zcel_io::delimited::{self, DateOrder, Encoding, ImportOptions};

use super::dialog_field::{column, framed, row};
use super::{Cancel, Confirm, Workbook, colors, controls, dialog, widgets};

const DIALOG_W: f32 = 640.;
/// The labels, the combo boxes after them and the preview's box.
const LABEL_W: f32 = 132.;
const COMBO_W: f32 = 150.;
const ORIGIN_W: f32 = 320.;
const PREVIEW_H: f32 = 200.;
const DIALOG_CONTEXT: &str = "TextImportDialog";
/// Lines the preview shows.
const PREVIEW_ROWS: usize = 8;
/// Columns the preview shows.
const PREVIEW_COLS: usize = 8;

/// The import prompt while open.
pub(super) struct TextImport {
    pub(super) path: PathBuf,
    bytes: Arc<Vec<u8>>,
    pub(super) options: ImportOptions,
    /// The encoding and delimiter found, which the prompt marks.
    detected: ImportOptions,
    preview: Vec<Vec<String>>,
}

impl TextImport {
    pub(super) fn new(path: PathBuf, bytes: Arc<Vec<u8>>) -> Self {
        let options = ImportOptions::detect(&bytes);
        let mut import = Self {
            path,
            bytes,
            options,
            detected: options,
            preview: Vec::new(),
        };
        import.refresh();
        import
    }

    fn refresh(&mut self) {
        self.preview = delimited::preview(&self.bytes, &self.options, PREVIEW_ROWS);
    }

    /// Changes the options and the preview with them.
    pub(super) fn edit(&mut self, f: impl FnOnce(&mut ImportOptions)) {
        f(&mut self.options);
        self.refresh();
    }

    pub(super) fn bytes(&self) -> Arc<Vec<u8>> {
        self.bytes.clone()
    }
}

/// The text file prompts' state.
pub(super) struct TextFiles {
    pub(super) dialog: Option<TextImport>,
    pub(super) focus: FocusHandle,
    /// The file the window shows and the options it was read with, so
    /// that reloading it reads it the same way without asking.
    pub(super) read_with: Option<(PathBuf, ImportOptions)>,
    /// The window's CSV file starts with a UTF-8 byte order mark, which
    /// saving it keeps.
    pub(super) bom: bool,
}

impl TextFiles {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            read_with: None,
            bom: false,
        }
    }

    /// The options `path` was last read with in this window.
    pub(super) fn options_for(&self, path: &Path) -> Option<ImportOptions> {
        self.read_with
            .as_ref()
            .filter(|(p, _)| p == path)
            .map(|(_, o)| *o)
    }
}

/// The encoding's short name for the prompt's choices.
fn encoding_name(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Utf8 => "UTF-8",
        Encoding::Utf16Le => "UTF-16 LE",
        Encoding::Utf16Be => "UTF-16 BE",
        Encoding::Windows1252 => "Windows-1252",
    }
}

impl Workbook {
    /// Shows the import prompt for `path`, whose `bytes` have been read.
    pub(super) fn ask_text_import(
        &mut self,
        path: PathBuf,
        bytes: Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_files.dialog = Some(TextImport::new(path, Arc::new(bytes)));
        window.focus(&self.text_files.focus, cx);
        cx.notify();
    }

    fn edit_text_import(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ImportOptions)) {
        if let Some(d) = &mut self.text_files.dialog {
            d.edit(f);
            cx.notify();
        }
    }

    fn cancel_text_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.text_files.dialog.take() {
            self.notice = Some(super::Notice::info(format!(
                "Did not open {}.",
                d.path.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn accept_text_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.text_files.dialog.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        let bytes = d.bytes();
        self.load_text_file(d.path, d.options, Some(bytes), window, cx);
    }

    pub(super) fn render_text_import(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.text_files.dialog.as_ref()?;
        let o = d.options;
        let found = d.detected;
        let marked = |name: &str, detected: bool| -> SharedString {
            if detected {
                format!("{name} (detected)").into()
            } else {
                name.to_owned().into()
            }
        };
        let lead = |label: Div| label.w(px(LABEL_W));
        // Each label is made just before its combo box, which takes its
        // access key; the rows are put together after.
        let origins: Vec<SharedString> = Encoding::ALL
            .into_iter()
            .map(|e| marked(encoding_name(e), e == found.encoding))
            .collect();
        let at = Encoding::ALL.iter().position(|e| *e == o.encoding);
        let origin_label = lead(dialog::label("File &origin:"));
        let origin = widgets::combo("File origin", &origins, at, &[], ORIGIN_W, cx, {
            |this, at, _, cx| {
                this.edit_text_import(cx, |o| o.encoding = Encoding::ALL[at]);
            }
        });
        let delimiters: Vec<SharedString> = delimited::DELIMITERS
            .into_iter()
            .map(|(c, name)| marked(name, c == found.delimiter))
            .collect();
        let at = delimited::DELIMITERS
            .iter()
            .position(|(c, _)| *c == o.delimiter);
        let delimiter_label = lead(dialog::label("&Delimiter:"));
        let delimiter = widgets::combo("Delimiter", &delimiters, at, &[], COMBO_W, cx, {
            |this, at, _, cx| {
                this.edit_text_import(cx, |o| o.delimiter = delimited::DELIMITERS[at].0);
            }
        });
        const DECIMALS: [(char, &str); 2] = [('.', "Period"), (',', "Comma")];
        let decimals: Vec<SharedString> = DECIMALS.iter().map(|(_, n)| (*n).into()).collect();
        let at = DECIMALS.iter().position(|(c, _)| *c == o.decimal);
        let decimal_label = lead(dialog::label("D&ecimal separator:"));
        let decimal = widgets::combo("Decimal separator", &decimals, at, &[], COMBO_W, cx, {
            |this, at, _, cx| {
                this.edit_text_import(cx, |o| o.set_decimal(DECIMALS[at].0));
            }
        });
        let thousands: Vec<SharedString> = delimited::THOUSANDS
            .iter()
            .map(|(_, n)| (*n).into())
            .collect();
        let at = delimited::THOUSANDS
            .iter()
            .position(|(c, _)| *c == o.thousands);
        let thousands_label = lead(dialog::label("&Thousands separator:"));
        let thousand = widgets::combo(
            "Thousands separator",
            &thousands,
            at,
            &[],
            COMBO_W,
            cx,
            |this, at, _, cx| {
                this.edit_text_import(cx, |o| o.set_thousands(delimited::THOUSANDS[at].0));
            },
        );
        let dates: Vec<SharedString> = DateOrder::ALL.iter().map(|d| d.label().into()).collect();
        let at = DateOrder::ALL.iter().position(|d| *d == o.date_order);
        let date_label = lead(dialog::label("D&ate:"));
        let date = widgets::combo("Date", &dates, at, &[], COMBO_W, cx, |this, at, _, cx| {
            this.edit_text_import(cx, |o| o.date_order = DateOrder::ALL[at]);
        });
        // The preview is a list of the file's first lines, a row each,
        // as Excel's Data preview; a screen reader reads a row's cells.
        let list = widgets::list_box("Data preview", PREVIEW_H).bg(colors::bg1());
        let rows: Vec<Stateful<Div>> = d
            .preview
            .iter()
            .enumerate()
            .map(|(i, cells)| {
                let row = dialog::option(div(), i, cells.join(", "), false, false, cx, {
                    |_, _, _| {}
                });
                controls::list_row(row, false, false).px_0().children(
                    cells.iter().take(PREVIEW_COLS).map(|c| {
                        div()
                            .w(px(76.))
                            .flex_none()
                            .px_1()
                            .border_r_1()
                            .border_color(colors::stroke2())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(c.clone()))
                    }),
                )
            })
            .collect();
        let buttons = dialog::buttons([
            dialog::default_button("Load", cx, Self::accept_text_import),
            dialog::button("Cancel", cx, Self::cancel_text_import),
        ]);
        let name = d
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let panel = dialog::panel("Text Import", DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.text_files.focus)
            .child(SharedString::from(format!("Opening {name}")))
            .child(
                column()
                    .mt_1()
                    .gap_1()
                    .child(row().child(origin_label).child(origin))
                    .child(
                        row()
                            .child(delimiter_label)
                            .child(delimiter)
                            .child(div().w_4())
                            .child(decimal_label)
                            .child(decimal),
                    )
                    .child(
                        row()
                            .child(date_label)
                            .child(date)
                            .child(div().w_4())
                            .child(thousands_label)
                            .child(thousand),
                    ),
            )
            .child(framed("Data preview", list.children(rows)).mt_2())
            .child(buttons)
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.accept_text_import(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.cancel_text_import(window, cx)),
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
    use std::path::PathBuf;
    use std::sync::Arc;

    use zcel_io::delimited::{DateOrder, Encoding};

    use super::TextImport;

    #[test]
    fn the_prompt_starts_from_what_the_file_looks_like_and_previews_each_change() {
        let bytes = b"\xEF\xBB\xBFname;when;amount\nx;15/03/2024;1,5\n".to_vec();
        let mut import = TextImport::new(PathBuf::from("d.csv"), Arc::new(bytes));
        assert_eq!(import.options.delimiter, ';');
        assert_eq!(import.options.encoding, Encoding::Utf8);
        assert_eq!(import.preview[1], ["x", "15/03/2024", "1,5"]);
        import.edit(|o| {
            o.date_order = DateOrder::Dmy;
            o.set_decimal(',');
        });
        assert_eq!(import.preview[1], ["x", "3/15/2024", "1.5"]);
        assert_eq!(import.options.thousands, '.');
    }

    #[gpui::test]
    fn the_choices_are_combo_boxes_and_the_preview_a_list(cx: &mut gpui::TestAppContext) {
        use gpui::accesskit::Role;

        use crate::workbook::a11y_shell::seen;
        use crate::workbook::{Workbook, key_bindings};

        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            let bytes = b"name;when\nx;15/03/2024\n".to_vec();
            wb.text_files.dialog = Some(TextImport::new(PathBuf::from("d.csv"), Arc::new(bytes)));
            window.focus(&wb.text_files.focus, cx);
            cx.notify();
        });
        vcx.run_until_parked();
        let of = |role: Role, name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        let delimiter = of(Role::ComboBox, "Delimiter");
        assert_eq!(delimiter.value.as_deref(), Some("Semicolon (detected)"));
        assert_eq!(delimiter.shortcut.as_deref(), Some("Alt+D"));
        assert_eq!(
            of(Role::ComboBox, "File origin").shortcut.as_deref(),
            Some("Alt+O")
        );
        for name in ["Decimal separator", "Thousands separator", "Date"] {
            of(Role::ComboBox, name);
        }
        of(Role::ListBox, "Data preview");
        of(Role::ListBoxOption, "x, 15/03/2024");
        // The arrows step a combo box, and the preview follows.
        vcx.simulate_keystrokes("alt-a down");
        vcx.run_until_parked();
        assert_eq!(of(Role::ComboBox, "Date").value.as_deref(), Some("DMY"));
        of(Role::ListBoxOption, "x, 3/15/2024");
    }
}
