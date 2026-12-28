//! The backstage's Save As page: a file name, one of the types zcel
//! writes and a folder of this computer, or Browse for the system's
//! dialog. What file a name, a type and a folder make is a plain
//! function ([`target`]), tested without a window.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, MouseButton, MouseDownEvent, PromptLevel, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use zcel_core::TextBuffer;
use zcel_io::Format;

use super::super::a11y_shell::{Access, Press};
use super::super::chrome::icon;
use super::super::dialog::{self, Extra};
use super::super::dialog_keys::Kind;
use super::super::templates;
use super::super::text_input::{Surface, TextTarget};
use super::super::tokens::{self, TokenStyle};
use super::super::{LINE_H, Workbook, colors, controls, widgets};
use super::pages::{PLACES_GAP, PLACES_W, heading, note, place, titled};
use super::shown_folder;

/// The most the file name and the type under it are wide: Excel's 622
/// at 1280, which is the column's width there.
const FIELD_W: f32 = 622.;
/// Width of the type's combo box, with Save beside it.
const TYPE_W: f32 = 320.;
/// Height of a folder of the list.
const FOLDER_ROW_H: f32 = 44.;

/// A type Save As writes, in Excel's words for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::workbook) enum SaveFormat {
    #[default]
    Xlsx,
    Xlsm,
    Xlsb,
    Xls,
    Xltx,
    Xltm,
    CsvUtf8,
    Csv,
    Tsv,
    Pdf,
    Ods,
}

impl SaveFormat {
    pub(super) const ALL: [SaveFormat; 11] = [
        Self::Xlsx,
        Self::Xlsm,
        Self::Xlsb,
        Self::Xls,
        Self::Xltx,
        Self::Xltm,
        Self::CsvUtf8,
        Self::Csv,
        Self::Tsv,
        Self::Pdf,
        Self::Ods,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Xlsx => "Excel Workbook (*.xlsx)",
            Self::Xlsm => "Excel Macro-Enabled Workbook (*.xlsm)",
            Self::Xlsb => "Excel Binary Workbook (*.xlsb)",
            Self::Xls => "Excel 97-2003 Workbook (*.xls)",
            Self::Xltx => "Excel Template (*.xltx)",
            Self::Xltm => "Excel Macro-Enabled Template (*.xltm)",
            Self::CsvUtf8 => "CSV UTF-8 (Comma delimited) (*.csv)",
            Self::Csv => "CSV (Comma delimited) (*.csv)",
            Self::Tsv => "Text (Tab delimited) (*.tsv)",
            Self::Pdf => "PDF (*.pdf)",
            Self::Ods => "OpenDocument Spreadsheet (*.ods)",
        }
    }

    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Xlsx => "xlsx",
            Self::Xlsm => "xlsm",
            Self::Xlsb => "xlsb",
            Self::Xls => "xls",
            Self::Xltx => "xltx",
            Self::Xltm => "xltm",
            Self::CsvUtf8 | Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Pdf => "pdf",
            Self::Ods => "ods",
        }
    }

    /// Whether a file of the type keeps the macros of the workbook.
    fn keeps_macros(self) -> bool {
        matches!(self, Self::Xlsm | Self::Xlsb | Self::Xls | Self::Xltm)
    }

    fn is_template(self) -> bool {
        matches!(self, Self::Xltx | Self::Xltm)
    }

    /// Whether a delimited file starts with a byte order mark; `None`
    /// for a type that is not delimited text.
    fn mark(self) -> Option<bool> {
        match self {
            Self::CsvUtf8 => Some(true),
            Self::Csv | Self::Tsv => Some(false),
            _ => None,
        }
    }

    /// The type a file at `path` is saved as again; `mark` is whether a
    /// delimited file had a byte order mark.
    pub(super) fn of(path: &Path, mark: bool) -> Self {
        let tabs = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
        match Format::from_path(path) {
            Ok(Format::Xlsm) => Self::Xlsm,
            Ok(Format::Xlsb) => Self::Xlsb,
            Ok(Format::Xls) => Self::Xls,
            Ok(Format::Xltx) => Self::Xltx,
            Ok(Format::Xltm) => Self::Xltm,
            Ok(Format::Ods) => Self::Ods,
            Ok(Format::Csv) if tabs => Self::Tsv,
            Ok(Format::Csv) if mark => Self::CsvUtf8,
            Ok(Format::Csv) => Self::Csv,
            _ => Self::Xlsx,
        }
    }
}

/// What Save on the page asks before it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Question {
    /// The workbook has macros and the type keeps none: Excel asks
    /// whether to go on without them.
    DropMacros,
    /// Another file has the name.
    Replace,
}

impl Question {
    /// Puts the question; resolves to whether the answer is to go on.
    fn ask(
        self,
        name: &str,
        format: SaveFormat,
        window: &mut Window,
        cx: &mut Context<Workbook>,
    ) -> impl std::future::Future<Output = bool> + use<> {
        let answer = match self {
            Self::DropMacros => window.prompt(
                PromptLevel::Warning,
                &format!(
                    "The macros of this workbook can\u{2019}t be saved in \u{201c}{name}\u{201d}."
                ),
                Some(&format!(
                    "{} keeps no macros. To keep them, choose {}. To go on without them, save.",
                    format.label(),
                    if format.is_template() {
                        SaveFormat::Xltm.label()
                    } else {
                        SaveFormat::Xlsm.label()
                    }
                )),
                &["Save Without Macros", "Cancel"],
                cx,
            ),
            Self::Replace => window.prompt(
                PromptLevel::Warning,
                &format!("\u{201c}{name}\u{201d} already exists. Do you want to replace it?"),
                Some("Replacing it overwrites what it holds now."),
                &["Replace", "Cancel"],
                cx,
            ),
        };
        async move { answer.await == Ok(0) }
    }
}

/// The questions Save asks, in order, for a workbook that `has_macros`
/// saved as `format` over another file or not (`replaces`). A PDF is
/// pages, not the workbook: it leaves nothing behind.
pub(super) fn questions(has_macros: bool, format: SaveFormat, replaces: bool) -> Vec<Question> {
    let drops = has_macros && !format.keeps_macros() && format != SaveFormat::Pdf;
    [(drops, Question::DropMacros), (replaces, Question::Replace)]
        .into_iter()
        .filter_map(|(asked, q)| asked.then_some(q))
        .collect()
}

/// The longest full path Excel saves a workbook to, in characters: it
/// refuses one of 256 (measured with Excel 365, which saves and opens
/// one of 255).
pub(super) const MAX_PATH_CHARS: usize = 255;

/// The file that `name` typed for a file of `format` in `folder` is:
/// the name with the type's extension, unless it already ends in it.
/// Dots and spaces at its end are dropped first, as Windows drops them
/// from a file's name: `foo.` is `foo.xlsx`, not `foo..xlsx`. An error
/// when there is no name, it holds a character no file name may, or the
/// whole path is longer than Excel saves to ([`MAX_PATH_CHARS`]), which
/// also keeps it within what Windows programs open.
pub(super) fn target(folder: &Path, name: &str, format: SaveFormat) -> Result<PathBuf, String> {
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return Err("Type a name for the file.".to_owned());
    }
    if let Some(bad) = name
        .chars()
        .find(|c| r#"<>:"/\|?*"#.contains(*c) || c.is_control())
    {
        return Err(format!("A file name can't contain {bad:?}."));
    }
    let ext = format.extension();
    let has_ext = Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext));
    let file = if has_ext {
        name.to_owned()
    } else {
        format!("{name}.{ext}")
    };
    let path = folder.join(file);
    let chars = super::shown_folder(&path.display().to_string())
        .encode_utf16()
        .count();
    if chars > MAX_PATH_CHARS {
        return Err(format!(
            "The file's path is {chars} characters long; Excel saves to a path of \
             {MAX_PATH_CHARS} at most. Choose a shorter name or another folder."
        ));
    }
    Ok(path)
}

/// The folders the page lists: the workbook's own first, then `known`
/// (the user's Documents and Desktop), then those of the recent files,
/// each once. A folder Windows has made canonical (`\\?\C:\…`) is
/// the same folder as its plain path.
pub(super) fn folders(
    own: Option<&Path>,
    known: &[PathBuf],
    recent: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let candidates = own
        .map(Path::to_path_buf)
        .into_iter()
        .chain(known.iter().cloned())
        .chain(recent);
    for folder in candidates {
        let shown = shown_folder(&folder.display().to_string());
        if !shown.is_empty() && !seen.contains(&shown) {
            seen.push(shown);
            out.push(folder);
        }
    }
    out
}

/// The user's Documents and Desktop folders, those that exist.
fn known_folders() -> Vec<PathBuf> {
    let Some(home) = crate::workbook::recent::home_dir() else {
        return Vec::new();
    };
    ["Documents", "Desktop"]
        .into_iter()
        .map(|name| home.join(name))
        .filter(|p| p.is_dir())
        .collect()
}

/// The Save As page's form.
#[derive(Default)]
pub(in crate::workbook) struct Form {
    pub(in crate::workbook) name: TextBuffer,
    format: SaveFormat,
    folder: PathBuf,
    /// The folders listed, read when the page is shown.
    folders: Vec<PathBuf>,
    /// The folder chosen before a template's type moved to the
    /// templates' folder.
    folder_before: Option<PathBuf>,
    pub(in super::super) error: Option<String>,
}

impl Form {
    /// The folder the file goes to.
    #[cfg(test)]
    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Chooses the type. As in Excel, a template goes to the folder of
    /// templates, and another type back to where the form was.
    pub(super) fn choose_format(&mut self, format: SaveFormat, templates: Option<PathBuf>) {
        let (was, is) = (self.format.is_template(), format.is_template());
        self.format = format;
        if is
            && !was
            && let Some(templates) = templates
        {
            if !self.folders.contains(&templates) {
                self.folders.push(templates.clone());
            }
            self.folder_before = Some(std::mem::replace(&mut self.folder, templates));
        } else if was
            && !is
            && let Some(before) = self.folder_before.take()
        {
            self.folder = before;
        }
    }
}

impl Workbook {
    /// Makes the Save As page ready: the workbook's name, type and
    /// folder, or Documents for one not saved yet.
    pub(super) fn enter_save_as(&mut self) {
        let own = self.path.as_deref().and_then(Path::parent);
        let known = known_folders();
        let recent = self
            .backstage
            .recent
            .iter()
            .filter_map(|r| r.path.parent().map(Path::to_path_buf));
        let folders = folders(own, &known, recent);
        let folder = folders
            .first()
            .cloned()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let mut name = TextBuffer::new(self.stem());
        name.select_all();
        let format = match &self.path {
            Some(path) => SaveFormat::of(path, self.text_files.bom),
            None if self.has_macros() => SaveFormat::Xlsm,
            None => SaveFormat::Xlsx,
        };
        self.backstage.save = Form {
            name,
            format,
            folder,
            folders,
            folder_before: None,
            error: None,
        };
    }

    /// Save on the page, and Enter in its file name: writes the file the
    /// form names, asking first what Excel asks ([`questions`]): before
    /// the macros are left behind, and before another file is replaced.
    pub(in crate::workbook) fn save_from_backstage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = &self.backstage.save;
        let path = match target(&form.folder, form.name.text(), form.format) {
            Ok(path) => path,
            Err(e) => {
                self.backstage.save.error = Some(e);
                cx.notify();
                return;
            }
        };
        let format = form.format;
        let replaces = path.exists() && self.path.as_deref() != Some(path.as_path());
        let asks = questions(self.has_macros(), format, replaces);
        if asks.is_empty() {
            self.write_from_backstage(path, format, window, cx);
            return;
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        cx.spawn_in(window, async move |this, cx| {
            for question in asks {
                let Ok(answer) =
                    this.update_in(cx, |_, window, cx| question.ask(&name, format, window, cx))
                else {
                    return;
                };
                if !answer.await {
                    return;
                }
            }
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.write_from_backstage(path, format, window, cx);
            });
        })
        .detach();
    }

    /// Writes the file. While the workbook is being read or written the
    /// page says so and stays: a second write could finish first. A
    /// delimited type's byte order mark is the workbook's from now on,
    /// unless the write fails.
    fn write_from_backstage(
        &mut self,
        path: PathBuf,
        format: SaveFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            self.backstage.save.error =
                Some("The workbook is being read or saved. Save again when that is done.".into());
            cx.notify();
            return;
        }
        // Office makes the folder of templates when the first is saved.
        if format.is_template()
            && let (Some(folder), Some(templates)) = (path.parent(), templates::folder())
            && folder == templates
        {
            let _ = std::fs::create_dir_all(folder);
        }
        self.close_backstage(window, cx);
        if format == SaveFormat::Pdf {
            self.export_to(path, None, window, cx);
            return;
        }
        let before = self.text_files.bom;
        if let Some(mark) = format.mark() {
            self.text_files.bom = mark;
        }
        let saving = self.save_to(path, window, cx);
        cx.spawn(async move |this, cx| {
            if !saving.await {
                let _ = this.update(cx, |wb, _| wb.text_files.bom = before);
            }
        })
        .detach();
    }

    fn edit_save_form(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Form)) {
        f(&mut self.backstage.save);
        self.backstage.save.error = None;
        cx.notify();
    }

    /// The file name's field.
    fn save_name_field(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let form = &self.backstage.save;
        let active = self.backstage.focus.is_focused(window) && !self.dialog_keys.on_control();
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Backstage), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(form.name.text().to_owned()))
        };
        let content = div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.backstage.focus, cx);
                this.dialog_keys.enter_field();
                this.text_mouse_down(Surface::Field(TextTarget::Backstage), event, window, cx);
                cx.notify();
            }),
        );
        let el = dialog::field(
            content,
            "File name",
            form.name.text(),
            false,
            true,
            cx,
            |this, window, cx| window.focus(&this.backstage.focus, cx),
        );
        controls::text_field(el, active, false).w_full()
    }

    /// Save As: the places at the left (this computer, and Browse for
    /// the system's dialog); beside them the folder, the name, the type
    /// and Save, and the folders to choose from.
    pub(super) fn save_as_page(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let form = &self.backstage.save;
        let places = div()
            .w(px(PLACES_W))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .child(place("This PC", "save", Some(true), cx, |_, _, _| {}))
            .child(place("Browse", "search", None, cx, |this, window, cx| {
                this.close_backstage(window, cx);
                this.save(true, window, cx).detach();
            }));
        let offered = SaveFormat::ALL;
        let labels: Vec<SharedString> = offered.iter().map(|f| f.label().into()).collect();
        let selected = offered.iter().position(|f| *f == form.format);
        let folder_line = div()
            .mb(px(tokens::SPACE_8))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_8))
            .child(icon("book_open", tokens::ICON, colors::fg2()))
            .child(
                Access::new(Role::Label, "Folder")
                    .value(shown_folder(&form.folder.display().to_string()))
                    .apply(div().id("backstage-save-folder"))
                    .truncate()
                    .child(SharedString::from(shown_folder(
                        &form.folder.display().to_string(),
                    ))),
            );
        let name = self.save_name_field(window, cx);
        let kind = {
            widgets::combo(
                "Save as type",
                &labels,
                selected,
                &[],
                TYPE_W,
                cx,
                move |this, i, _, cx| {
                    if let Some(format) = offered.get(i).copied() {
                        this.edit_save_form(cx, |f| {
                            f.choose_format(format, templates::folder());
                        });
                    }
                },
            )
        };
        let save = dialog::default_button("&Save", cx, |this, window, cx| {
            this.save_from_backstage(window, cx);
        })
        .min_w(px(controls::BUTTON_W));
        dialog::new_set();
        let count = form.folders.len();
        let rows = form.folders.iter().enumerate().map(|(i, folder)| {
            let chosen = *folder == form.folder;
            let to = folder.clone();
            let press: Press = Rc::new(move |this, _, cx| {
                let to = to.clone();
                this.edit_save_form(cx, |f| {
                    f.folder = to;
                    f.folder_before = None;
                });
            });
            let id = gpui::ElementId::from(("backstage-folder", i));
            let kind = Kind::Cell {
                chosen,
                grid: 0,
                columns: 1,
            };
            let (focused, stop_id) =
                dialog::stop_with(&id, kind, false, press.clone(), Extra::default());
            let shown = shown_folder(&folder.display().to_string());
            let el = Access::new(Role::ListBoxOption, shown.clone())
                .selected(chosen)
                .place(i, count)
                .current(focused)
                .apply(div().id(id));
            dialog::revealed(
                dialog::focus_ring(dialog::pressed(el, &stop_id, cx, press), focused),
                focused,
            )
            .h(px(FOLDER_ROW_H))
            .px(px(tokens::SPACE_8))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_8))
            .radius_medium()
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .when(chosen, |d| {
                d.bg(colors::bg1_pressed())
                    .border_color(colors::stroke_accessible())
            })
            .when(!chosen, |d| d.hover(|d| d.bg(colors::bg1_selected())))
            .child(icon("book_open", tokens::ICON, colors::fg2()))
            .child(div().truncate().child(SharedString::from(shown)))
        });
        let list = Access::new(Role::ListBox, "Folders")
            .apply(div().id("backstage-folders"))
            .flex()
            .flex_col()
            .children(rows);
        let form_el = div()
            .flex_1()
            .min_w_0()
            .ml(px(PLACES_GAP))
            .pl(px(PLACES_GAP))
            .border_l_1()
            .border_color(colors::stroke1())
            .flex()
            .flex_col()
            .child(folder_line)
            .child(
                div()
                    .max_w(px(FIELD_W))
                    .mb(px(tokens::SPACE_6))
                    .flex()
                    .child(name),
            )
            .child(
                div()
                    .mb(px(tokens::SPACE_6))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_8))
                    .child(kind)
                    .child(save),
            )
            .children(form.error.clone().map(|e| {
                // Read out when it appears, as a screen reader reads the
                // message Excel's dialog shows.
                Access::new(Role::Alert, e.clone())
                    .apply(div().id("save-as-error"))
                    .mb(px(tokens::SPACE_6))
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(
                note("CSV and text keep the values of the sheet shown; PDF writes its pages.")
                    .mb(px(tokens::SPACE_24)),
            )
            .child(heading("Folders"))
            .child(list);
        titled("Save As").child(div().flex().child(places).child(form_el))
    }
}
