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

use super::{Cancel, Confirm, Workbook, colors, dialog};

const DIALOG_W: f32 = 640.;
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
        let row = |label: &'static str, choices: Vec<Stateful<Div>>| {
            div()
                .mt_1()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(130.)).flex_none().child(label))
                .child(div().flex().flex_wrap().gap_1().children(choices))
        };
        let marked = |name: &str, detected: bool| -> SharedString {
            if detected {
                format!("{name} (detected)").into()
            } else {
                name.to_owned().into()
            }
        };
        let origins: Vec<Stateful<Div>> = Encoding::ALL
            .into_iter()
            .map(|e| {
                dialog::choice(
                    marked(encoding_name(e), e == found.encoding),
                    o.encoding == e,
                    cx,
                    move |this, _, cx| this.edit_text_import(cx, |o| o.encoding = e),
                )
            })
            .collect();
        let delimiters: Vec<Stateful<Div>> = delimited::DELIMITERS
            .into_iter()
            .map(|(c, name)| {
                dialog::choice(
                    marked(name, c == found.delimiter),
                    o.delimiter == c,
                    cx,
                    move |this, _, cx| this.edit_text_import(cx, |o| o.delimiter = c),
                )
            })
            .collect();
        let decimals: Vec<Stateful<Div>> = [('.', "Period"), (',', "Comma")]
            .into_iter()
            .map(|(c, name)| {
                dialog::choice(name, o.decimal == c, cx, move |this, _, cx| {
                    this.edit_text_import(cx, |o| o.set_decimal(c));
                })
            })
            .collect();
        let thousands: Vec<Stateful<Div>> = delimited::THOUSANDS
            .into_iter()
            .map(|(c, name)| {
                dialog::choice(name, o.thousands == c, cx, move |this, _, cx| {
                    this.edit_text_import(cx, |o| o.set_thousands(c));
                })
            })
            .collect();
        let dates: Vec<Stateful<Div>> = DateOrder::ALL
            .into_iter()
            .map(|order| {
                dialog::choice(
                    order.label(),
                    o.date_order == order,
                    cx,
                    move |this, _, cx| {
                        this.edit_text_import(cx, |o| o.date_order = order);
                    },
                )
            })
            .collect();
        let preview_rows: Vec<Div> = d
            .preview
            .iter()
            .map(|cells| {
                div()
                    .flex()
                    .children(cells.iter().take(PREVIEW_COLS).map(|c| {
                        div()
                            .w(px(76.))
                            .flex_none()
                            .px_1()
                            .border_r_1()
                            .border_b_1()
                            .border_color(colors::header_border())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(c.clone()))
                    }))
            })
            .collect();
        let preview = div()
            .mt_1()
            .flex()
            .flex_col()
            .border_l_1()
            .border_t_1()
            .border_color(colors::header_border())
            .bg(colors::header_bg())
            .overflow_hidden()
            .children(preview_rows);
        let buttons = div().mt_3().flex().justify_end().gap_2().children([
            dialog::button("Cancel", cx, Self::cancel_text_import),
            dialog::button("Load", cx, Self::accept_text_import),
        ]);
        let name = d
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let panel = dialog::panel("Text Import", DIALOG_W, self.bar_height() + 24., window)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.text_files.focus)
            .child(dialog::title("Text Import"))
            .child(
                div()
                    .text_color(colors::muted())
                    .child(SharedString::from(format!("Opening {name}"))),
            )
            .child(row("File origin", origins))
            .child(row("Delimiter", delimiters))
            .child(row("Decimal separator", decimals))
            .child(row("Thousands separator", thousands))
            .child(row("Dates", dates))
            .child(dialog::section("Preview"))
            .child(preview)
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
}
