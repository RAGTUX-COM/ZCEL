//! File commands for a workbook window: new, open, save, and closing or
//! quitting with unsaved changes. Files load and save off the UI thread;
//! a file that changes on disk behind the window is offered for reload.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{
    App, Bounds, Context, ExternalPaths, Focusable, PathPromptOptions, Pixels, PromptLevel, Task,
    Window, WindowBounds, WindowHandle, WindowOptions, prelude::*, px, size,
};
use std::sync::Arc;
use zcel_core::Book;

use zcel_io::delimited::{self, ImportOptions};
use zcel_io::{Expected, Format, Loaded, Look, Password, Stamp, Written};

use super::arrange::bring_forward;
use super::elsewhere::{self, Access, OnChanged, ask_changed};
use super::encryption::{Asked, Keys};
use super::{Workbook, recent, recovery, styling, templates};
use crate::state::GridState;

/// How often a window looks at its file for changes made elsewhere.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// How much a notice should stand out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    /// Something the user should know before saving, such as content the
    /// file holds that zcel will drop.
    Warning,
    Error,
}

/// A one-line message in the status bar, cleared by the next edit.
#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    pub level: Level,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: Level::Info,
        }
    }

    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: Level::Warning,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: Level::Error,
        }
    }
}

/// What to do once a window with unsaved changes has been dealt with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterClose {
    Nothing,
    /// Keep quitting: ask about the next window with unsaved changes.
    ContinueQuit,
}

/// The desktop entry and AppStream id on Linux, and the macOS bundle id.
/// Wayland and X11 match a window to its `.desktop` file through this, so
/// the dock shows zcel's name and icon.
const APP_ID: &str = "org.zcel.zcel";

/// How every workbook window opens: centred, 1200 by 800.
fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    let mut options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some(APP_ID.into()),
        ..Default::default()
    };
    // zcel draws the title bar (see `title_bar.rs`).
    super::title_bar::window_options(&mut options);
    options
}

/// Opens a window for `book`, which came from `path` if it was loaded.
pub fn open_window(cx: &mut App, book: Book, path: Option<PathBuf>, notice: Option<Notice>) {
    open_window_with(cx, None, move |cx| {
        let mut wb = Workbook::new(book, path, notice, cx);
        wb.file_seen = wb.path.as_deref().and_then(Stamp::of);
        if let (Some(path), Some(user)) = (wb.path.as_deref(), elsewhere::user()) {
            wb.access = Access::take(path, &user, false);
        }
        wb
    });
}

/// Opens a window for the workbook `make` builds, at `bounds` or in the
/// middle of the screen.
pub(super) fn open_window_with(
    cx: &mut App,
    bounds: Option<Bounds<Pixels>>,
    make: impl FnOnce(&mut Context<Workbook>) -> Workbook + 'static,
) {
    let mut options = window_options(cx);
    if let Some(bounds) = bounds {
        options.window_bounds = Some(WindowBounds::Windowed(bounds));
    }
    let opened = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| {
            // Redraw in the other colours when the system switches modes
            // or contrast themes, and move as it asks.
            super::system::follow_system(window, cx);
            make(cx)
        });
        window.focus(&view.focus_handle(cx), cx);
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |wb, cx| {
                wb.confirm_close(AfterClose::Nothing, window, cx)
            })
            .unwrap_or(true)
        });
        view.update(cx, |wb, cx| {
            wb.watch_file(window, cx);
            wb.start_autosave(window, cx);
        });
        view
    });
    if let Err(e) = opened {
        eprintln!("zcel: could not open a window: {e}");
    }
}

/// Opens a recovery copy left by an earlier launch, as unsaved changes
/// to the file it belongs to.
pub(super) fn open_recovered(cx: &mut App, recovered: super::recovery::Recovered) {
    let super::recovery::Recovered { copy, original } = recovered;
    let opened = cx.open_window(window_options(cx), |window, cx| {
        let view = cx.new(|cx| {
            super::system::follow_system(window, cx);
            Workbook::new(Book::new(), None, None, cx)
        });
        window.focus(&view.focus_handle(cx), cx);
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |wb, cx| {
                wb.confirm_close(AfterClose::Nothing, window, cx)
            })
            .unwrap_or(true)
        });
        view.update(cx, |wb, cx| {
            wb.restoring = Some((original, copy.clone()));
            wb.load_in_place(copy, window, cx);
            wb.start_autosave(window, cx);
        });
        view
    });
    if let Err(e) = opened {
        eprintln!("zcel: could not open a window: {e}");
    }
}

/// Opens `path` in a new window: the window appears at once and the file
/// loads behind it.
///
/// A template starts a workbook made from it, as Excel's "New" verb for
/// the file does; so do those `open_handed_off` is given.
pub fn open_path_in_new_window(cx: &mut App, path: PathBuf) {
    if templates::is_template(&path) {
        templates::new_from(cx, path, None);
        return;
    }
    open_file(cx, path, None);
}

/// Whether `a` and `b` name the same file: the recent list keeps paths
/// Windows has made canonical (`\\?\C:\…`), a file opened from the
/// command line has the path it was given, a mapped drive and its UNC
/// path, a short 8.3 name, a symbolic link and its target are one file,
/// and Windows does not tell upper case from lower.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    // Files that are there are compared by what the system says each is
    // (on Windows its volume and file index), which no spelling of their
    // paths can tell apart; paths are compared only when one is not.
    if let Ok(same) = same_file::is_same_file(a, b) {
        return same;
    }
    let key = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let shown = super::backstage::shown_folder(&p.display().to_string());
        if cfg!(windows) {
            shown.to_lowercase()
        } else {
            shown
        }
    };
    key(a) == key(b)
}

/// The window that has the file at `path` open, or is reading it.
fn window_with_file(cx: &App, path: &Path) -> Option<WindowHandle<Workbook>> {
    cx.windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Workbook>())
        .find(|h| {
            h.read(cx).is_ok_and(|wb| {
                wb.path
                    .as_deref()
                    .or(wb.loading.as_deref())
                    .or(wb.asking_to_open())
                    .is_some_and(|p| same_file(p, path))
            })
        })
}

/// Every open of a file comes here: Browse and the system's dialog, the
/// recent list, a drop, the command line, and Explorer through another
/// launch (`single_instance.rs`). A file a window has open already is
/// not read a second time, which would make two copies whose saves
/// overwrite each other: that window comes forward, as Excel switches to
/// a workbook it has open, and when it has changes asks, as Excel does,
/// whether to read the file again and drop them. Otherwise the file
/// loads into `reuse`, an untouched window, or a new one. Returns the
/// window that has it.
fn open_file(
    cx: &mut App,
    path: PathBuf,
    reuse: Option<WindowHandle<Workbook>>,
) -> Option<WindowHandle<Workbook>> {
    if let Some(handle) = window_with_file(cx, &path) {
        bring_forward(handle, cx);
        let _ = handle.update(cx, |wb, window, cx| {
            if wb.is_dirty() && wb.loading.is_none() {
                wb.offer_reopen(window, cx);
            }
        });
        return Some(handle);
    }
    open_as(cx, path, reuse, false)
}

/// Loads `path` into `reuse`, an untouched window, or a new one: the
/// file itself, or with `from_template` a new workbook made from it.
pub(super) fn open_as(
    cx: &mut App,
    path: PathBuf,
    reuse: Option<WindowHandle<Workbook>>,
    from_template: bool,
) -> Option<WindowHandle<Workbook>> {
    let reusable = reuse.filter(|h| h.read(cx).is_ok_and(|wb| wb.is_pristine()));
    match reusable {
        Some(handle) => handle
            .update(cx, |wb, window, cx| {
                wb.from_template = from_template;
                wb.load_in_place(path, window, cx);
            })
            .ok()
            .map(|()| handle),
        None => open_path_window(cx, path, from_template),
    }
}

/// Opens files another launch handed to this process (Windows starts one
/// per file opened from Explorer), as files given at launch open: the
/// first in an untouched Untitled window if there is one, the others in
/// new windows, and brings the last of them forward. A launch with no
/// files brings forward an untouched window, or opens a new one, as
/// starting zcel does.
#[cfg(windows)]
pub fn open_handed_off(cx: &mut App, paths: Vec<PathBuf>) {
    let mut pristine = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Workbook>())
        .find(|h| h.read(cx).is_ok_and(|wb| wb.is_pristine()));
    if paths.is_empty() {
        match pristine {
            Some(handle) => bring_forward(handle, cx),
            None => open_window(cx, Book::new(), None, None),
        }
        return;
    }
    let mut last = None;
    for path in paths {
        let template = templates::is_template(&path);
        let reuse = pristine.filter(|_| template || window_with_file(cx, &path).is_none());
        let handle = if template {
            templates::new_from(cx, path, reuse)
        } else {
            open_file(cx, path, reuse)
        };
        if handle.is_some() && handle == reuse {
            pristine = None;
        }
        last = handle.or(last);
    }
    if let Some(handle) = last {
        bring_forward(handle, cx);
    }
}

fn open_path_window(
    cx: &mut App,
    path: PathBuf,
    from_template: bool,
) -> Option<WindowHandle<Workbook>> {
    let notice = Notice::info(format!("Opening {}\u{2026}", file_name(&path)));
    let opened = cx.open_window(window_options(cx), |window, cx| {
        let view = cx.new(|cx| {
            super::system::follow_system(window, cx);
            Workbook::new(Book::new(), None, Some(notice), cx)
        });
        window.focus(&view.focus_handle(cx), cx);
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |wb, cx| {
                wb.confirm_close(AfterClose::Nothing, window, cx)
            })
            .unwrap_or(true)
        });
        view.update(cx, |wb, cx| {
            wb.from_template = from_template;
            wb.load_in_place(path, window, cx);
            wb.start_autosave(window, cx);
        });
        view
    });
    opened
        .inspect_err(|e| eprintln!("zcel: could not open a window: {e}"))
        .ok()
}

/// Quits, first asking about each window with unsaved changes in turn.
pub fn quit(cx: &mut App) {
    // A question already on screen is answered first.
    for handle in cx.windows() {
        let Some(handle) = handle.downcast::<Workbook>() else {
            continue;
        };
        if handle.read(cx).is_ok_and(|wb| wb.closing) {
            bring_forward(handle, cx);
            return;
        }
    }
    for handle in cx.windows() {
        let Some(handle) = handle.downcast::<Workbook>() else {
            continue;
        };
        if handle.read(cx).is_ok_and(|wb| wb.is_dirty()) {
            // The question is asked of a window that can be seen.
            bring_forward(handle, cx);
            let _ = handle.update(cx, |wb, window, cx| {
                // Another window on the same book closes at once; the
                // question waits for the last.
                if wb.confirm_close(AfterClose::ContinueQuit, window, cx) {
                    window.remove_window();
                    cx.defer(quit);
                }
            });
            return;
        }
    }
    // Their files are free from now on, however the process ends.
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<Workbook>() {
            let _ = handle.update(cx, |wb, _, _| wb.access = Access::default());
        }
    }
    cx.quit();
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn open_error(path: &Path, e: &zcel_io::Error) -> Notice {
    Notice::error(format!("Couldn't open {}: {e}", file_name(path)))
}

/// What the status bar says about a file just opened: nothing for a file
/// zcel holds in full, else what it does not keep or did not understand.
/// That the workbook is signed is said by the bar above the sheet.
fn load_notice(path: &Path, report: &zcel_io::LoadReport) -> Option<Notice> {
    if report.warnings() == [zcel_io::Warning::Signed] {
        return None;
    }
    let summary = report.summary()?;
    Some(Notice::warning(format!(
        "Opened {} with warnings. {summary}",
        file_name(path)
    )))
}

/// Adds `.xlsx` when the chosen name has no extension at all.
fn with_default_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.with_extension("xlsx")
    } else {
        path
    }
}

impl Workbook {
    pub(super) fn is_dirty(&self) -> bool {
        self.state.kept_revision() != self.saved_revision
    }

    /// A fresh untitled window nobody has typed into, which Open may reuse.
    fn is_pristine(&self) -> bool {
        self.path.is_none()
            && self.template.is_none()
            && self.state.revision() == 0
            && self.state.book.is_empty()
            && self.loading.is_none()
            && self.asked.is_none()
    }

    /// A file is being read or written for this window.
    pub(super) fn is_busy(&self) -> bool {
        self.loading.is_some() || self.saving
    }

    pub(super) fn display_name(&self) -> String {
        self.path
            .as_deref()
            .or(self.loading.as_deref())
            .map_or_else(|| self.unsaved_name(), file_name)
    }

    /// What the title says after the name while sheets are grouped.
    pub(super) fn group_title(&self) -> &'static str {
        if self.state.is_grouped() {
            super::sheet_group::GROUP_TITLE
        } else {
            ""
        }
    }

    pub(super) fn window_title(&self) -> String {
        // macOS shows a dot in the close button for an edited document.
        let edited = if self.is_dirty() && !cfg!(target_os = "macos") {
            " \u{2014} Edited"
        } else {
            ""
        };
        let read_only = if self.state.is_final() || self.access.is_read_only() {
            " \u{2014} Read-Only"
        } else {
            ""
        };
        let group = self.group_title();
        format!(
            "{}{}{group}{read_only}{edited}",
            self.display_name(),
            self.window_number()
        )
    }

    pub(super) fn new_window(&mut self, cx: &mut Context<Self>) {
        cx.defer(|cx| open_window(cx, Book::new(), None, None));
    }

    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI's dialog cannot be limited to spreadsheet types; a file of
        // another kind is reported when it fails to load.
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update_in(cx, |wb, window, cx| {
                for path in paths {
                    wb.open_path(path, window, cx);
                }
            });
        })
        .detach();
    }

    /// Files dropped on the window open, each in its own window (or this
    /// one, if it is untouched).
    pub(super) fn open_dropped(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Dropped images go on the sheet together; anything else opens.
        let files = paths.paths().iter().filter(|path| path.is_file()).cloned();
        let (pictures, others): (Vec<_>, Vec<_>) =
            files.partition(|path| super::drawings::is_picture_file(path));
        self.insert_picture_files(&pictures, false, cx);
        for path in others {
            self.open_path(path, window, cx);
        }
    }

    /// Loads `path` into this window if it is untouched, else a new one,
    /// unless a window has it open already (see [`open_file`]).
    pub(super) fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let reuse = window.window_handle().downcast::<Workbook>();
        cx.defer(move |cx| {
            open_file(cx, path, reuse);
        });
    }

    /// Asks, in a window whose file is opened again while it has
    /// changes, whether to read the file again and drop them: Excel's
    /// question.
    fn offer_reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if window.has_active_prompt() {
            return;
        }
        let name = file_name(&path);
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "{name} is already open. Reopening will cause any changes you made to be \
                 discarded. Do you want to reopen {name}?"
            ),
            None,
            &["Yes", "No"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| wb.reload(window, cx));
            }
        })
        .detach();
    }

    /// Reads `path` off the UI thread and shows it here when it arrives.
    /// The grid waits meanwhile. A delimited text file first asks how to
    /// read it, unless it is the window's own file being read again.
    pub(super) fn load_in_place(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text =
            self.restoring.is_none() && Format::from_path(&path).is_ok_and(|f| f == Format::Csv);
        if !text {
            return self.load_with(path, None, window, cx);
        }
        if let Some(options) = self.text_files.options_for(&path) {
            return self.load_text_file(path, options, None, window, cx);
        }
        self.loading = Some(path.clone());
        cx.notify();
        let read = cx.background_executor().spawn({
            let path = path.clone();
            // Looked at before it is read, so that a change meanwhile is one.
            async move {
                let seen = Stamp::of(&path);
                let bytes = std::fs::read(&path)?;
                Ok::<_, std::io::Error>((seen.map(|seen| seen.holding(&bytes)), bytes))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let bytes = read.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                if wb.loading.as_deref() != Some(path.as_path()) {
                    return;
                }
                wb.loading = None;
                match bytes {
                    Ok((seen, bytes)) => {
                        wb.text_files.seen = seen;
                        wb.ask_text_import(path, bytes, window, cx);
                    }
                    Err(e) => wb.notice = Some(open_error(&path, &e.into())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the delimited file at `path` with `options` (from `bytes`
    /// when they have been read already).
    pub(super) fn load_text_file(
        &mut self,
        path: PathBuf,
        options: ImportOptions,
        bytes: Option<Arc<Vec<u8>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_with(path, Some((options, bytes)), window, cx);
    }

    fn load_with(
        &mut self,
        path: PathBuf,
        text: Option<(ImportOptions, Option<Arc<Vec<u8>>>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The window's own file is read again with the password it had.
        let password = (self.path.as_deref() == Some(path.as_path()))
            .then(|| self.keys.file.clone())
            .flatten();
        self.load_opened(path, text, password, window, cx);
    }

    /// Reads the workbook at `path` with the `password` typed for it.
    pub(super) fn load_encrypted(
        &mut self,
        path: PathBuf,
        password: Option<Password>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_opened(path, None, password, window, cx);
    }

    pub(super) fn load_opened(
        &mut self,
        path: PathBuf,
        text: Option<(ImportOptions, Option<Arc<Vec<u8>>>)>,
        password: Option<Password>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading = Some(path.clone());
        self.notice = Some(Notice::info(format!(
            "Opening {}\u{2026}",
            file_name(&path)
        )));
        cx.notify();
        let run = zcel_core::CalcRun::new();
        self.loading_run = Some(run.clone());
        let options = text.as_ref().map(|(o, _)| o.clone());
        let again = text.clone();
        let from_template = std::mem::take(&mut self.from_template);
        // Bytes read already were looked at then.
        let seen = (text.as_ref())
            .and_then(|(_, bytes)| bytes.as_ref())
            .and(self.text_files.seen.take());
        // A workbook recovered that has no file, or whose file is gone,
        // saves into its copy, for what that holds of the file or of a
        // template it was made from.
        let original = (self.restoring.as_ref()).map(|(original, _)| original.clone());
        let keep_bytes =
            move || from_template || original.is_some_and(|o| o.is_none_or(|file| !file.exists()));
        // The file to have, if it is not had already: the workbook's, which
        // for changes recovered is not the one read.
        let file = match &self.restoring {
            Some((original, _)) => original.clone(),
            None => (!from_template).then(|| path.clone()),
        };
        let taking = self.taking(file.as_deref());
        let restoring = self.restoring.is_some();
        let load = cx.background_executor().spawn({
            let path = path.clone();
            let password = password.clone();
            let run = run.clone();
            async move {
                let access = match taking.take(file.as_deref(), restoring) {
                    Ok(access) => access,
                    Err(by) => return Err(by),
                };
                let read = || match text {
                    None => zcel_io::load_seen(&path, password.as_ref())
                        .map(|(l, seen)| (l, false, seen)),
                    Some((options, bytes)) => {
                        // Before it is read, so that a change meanwhile is one.
                        let seen = seen.or_else(|| Stamp::of(&path));
                        bytes
                            .map_or_else(|| std::fs::read(&path).map(Arc::new), Ok)
                            .map_err(zcel_io::Error::from)
                            .and_then(|bytes| {
                                let bom = delimited::has_utf8_bom(&bytes);
                                let seen = seen.map(|seen| seen.holding(&bytes));
                                zcel_io::load_delimited(&path, &bytes, &options)
                                    .map(|l| (l, bom, seen))
                            })
                    }
                };
                Ok(run.watch(read).and_then(|(l, bom, seen)| {
                    let package = keep_bytes().then(|| std::fs::read(&path)).transpose()?;
                    Ok((l, bom, package.map(Arc::new), seen, access))
                }))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            // The status bar says how far a long calculation is.
            let _telling = this.update(cx, |_, cx| Self::tell_of_loading(cx));
            let loaded = load.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                if wb.loading.as_deref() != Some(path.as_path()) {
                    return;
                }
                let loaded = match loaded {
                    Ok(loaded) => loaded,
                    Err(by) => {
                        wb.text_files.seen = seen;
                        return wb.ask_in_use((path, again, password), by, window, cx);
                    }
                };
                wb.loading = None;
                wb.loading_run = None;
                match loaded {
                    Ok((loaded, bom, package, seen, access)) => {
                        wb.read_only_anyway = None;
                        let Loaded {
                            mut book,
                            report,
                            encrypted,
                        } = loaded;
                        // What Esc ended waits for F9 or a change.
                        book.leave_calculation();
                        wb.calculating = None;
                        let password = password.filter(|_| encrypted);
                        wb.keys = Keys {
                            next: password.clone(),
                            file: password,
                        };
                        wb.text_files.bom = bom;
                        wb.text_files.read_with = options.map(|o| (path.clone(), o));
                        // The loaded book keeps the formula language
                        // the window had.
                        let locale = wb.state.formula_locale();
                        let revision = wb.state.revision();
                        wb.state = GridState::new(book);
                        wb.final_bar_closed = false;
                        if wb.path.as_deref() != Some(path.as_path()) {
                            wb.books_opened += 1;
                        }
                        // What was worked out for the book before, here
                        // and in the other windows, is by its revision.
                        wb.state.count_on_from(revision);
                        wb.task_panes.nav.forget();
                        wb.state.set_formula_locale(locale);
                        if let Some((original, copy)) = wb.restoring.take() {
                            // Recovered changes: they belong to the original
                            // file and are unsaved until saved there.
                            wb.notice =
                                Some(Self::recovered_notice(original.as_deref(), &copy, &report));
                            wb.path = original.clone();
                            wb.access = access;
                            wb.template = package.map(|package| templates::Template {
                                name: "Untitled".to_owned(),
                                macros: zcel_io::has_macros(&package, wb.keys.file.as_ref()),
                                package,
                            });
                            wb.file_seen = recovery::seen_of(&copy)
                                .or_else(|| original.as_deref().and_then(Stamp::of));
                            wb.saved_revision = u64::MAX;
                            // The copy does not say that custom XML data
                            // was taken out, only has none; the file would
                            // put it back.
                            if wb.path.is_some()
                                && zcel_io::package_parts(&copy, wb.keys.file.as_ref()).custom_xml
                                    == 0
                            {
                                let mut properties = wb.state.book.properties().clone();
                                properties.drop_custom_xml = true;
                                wb.state.book.set_properties(properties);
                            }
                            // Nor that the file is signed, which a save
                            // over it asks about.
                            let signed = wb.path.as_deref().is_some_and(|original| {
                                zcel_io::is_signed(original, wb.keys.file.as_ref())
                            });
                            wb.state.book.set_signed(signed);
                            // The notes read are the copy's, not the
                            // original's the next save carries parts from.
                            wb.state.book.forget_loaded_notes();
                            wb.keep_recovered(&copy);
                        } else if let Some(package) = package {
                            // A new workbook, which has no file yet and
                            // nothing to save.
                            wb.notice = load_notice(&path, &report);
                            // The signatures are over the template.
                            wb.state.book.set_signed(false);
                            wb.template =
                                Some(Self::made_from(&path, package, wb.keys.file.as_ref()));
                            wb.path = None;
                            wb.access = Access::default();
                            wb.file_seen = None;
                            wb.saved_revision = wb.state.revision();
                        } else {
                            wb.notice = load_notice(&path, &report);
                            // Pivot tables set to be are refreshed, which
                            // leaves the book as saved.
                            let kept = wb.state.refresh_pivots_on_open();
                            wb.state.fit_pivots(|text, style| {
                                styling::styled_text_width(window, text, style)
                            });
                            if !kept.is_empty() && wb.notice.is_none() {
                                wb.notice = Some(Notice::warning(kept.join(" ")));
                            }
                            wb.file_seen = seen;
                            wb.path = Some(path.clone());
                            wb.access = access;
                            wb.template = None;
                            wb.saved_revision = wb.state.revision();
                            // The changes there were are given up.
                            wb.clear_recovery();
                            recent::remember(&path, cx);
                        }
                        wb.say_read_only();
                        wb.watch_file(window, cx);
                        wb.links_on_open(window, cx);
                        wb.sync_siblings(cx);
                    }
                    Err(e @ (zcel_io::Error::Encrypted | zcel_io::Error::WrongPassword)) => {
                        let wrong = matches!(e, zcel_io::Error::WrongPassword)
                            .then(|| e.to_string())
                            // The file has another password than it had when
                            // the window read it: none was typed yet.
                            .filter(|_| wb.path.as_deref() != Some(path.as_path()));
                        let asked = Asked::Open {
                            path: path.clone(),
                            from_template,
                            restoring: wb.restoring.take(),
                        };
                        wb.ask_password(asked, wrong, window, cx);
                    }
                    Err(e) => {
                        wb.restoring = None;
                        wb.notice = Some(open_error(&path, &e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reloads the file from disk, dropping any unsaved changes.
    pub(super) fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.load_in_place(path, window, cx);
    }

    /// Watches the window's file for changes made by other programs, and
    /// offers to reload when it changes.
    pub(super) fn watch_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.watcher = None;
            return;
        };
        let timer = cx.background_executor().clone();
        self.watcher = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                timer.timer(WATCH_EVERY).await;
                let look = this
                    .update_in(cx, |wb, window, _| {
                        if !wb.may_ask_of_file(window) {
                            return None;
                        }
                        Some((wb.file_seen, wb.access.clone()))
                    })
                    .unwrap_or_default();
                let Some((seen, access)) = look else {
                    continue;
                };
                // A server that does not answer is waited for here, not in
                // the window.
                let awaiting = access.is_awaited().then(elsewhere::user).flatten();
                let file = path.clone();
                let looked = timer.spawn(async move {
                    access.keep();
                    let look = Stamp::look(seen, &file);
                    (look, awaiting.map(|user| Access::take(&file, &user, false)))
                });
                let (look, taken) = looked.await;
                // What was seen may have been saved over, or read again,
                // meanwhile.
                let changed = this.update_in(cx, |wb, window, _| {
                    if !wb.may_ask_of_file(window) || wb.file_seen != seen {
                        return None;
                    }
                    match look {
                        Look::Same => Some(None),
                        Look::Touched(now) => {
                            wb.file_seen = Some(now);
                            Some(None)
                        }
                        Look::Changed(now) => Some(Some(now)),
                    }
                });
                let Ok(Some(changed)) = changed else {
                    continue;
                };
                if let Some(taken) = taken
                    && !taken.is_read_only()
                {
                    let _ = this.update_in(cx, |wb, window, cx| {
                        wb.offer_editing(taken, changed.is_some(), window, cx);
                    });
                    continue;
                }
                if let Some(now) = changed {
                    let _ = this.update_in(cx, |wb, window, cx| wb.offer_reload(now, window, cx));
                }
            }
        }));
    }

    /// Whether this window may ask about its file now. One window on a book
    /// asks for them all. A question already on screen is answered first:
    /// one drawn in the window would be replaced, and its asker told nothing
    /// was chosen. So is a dialog, in this window or another: it speaks of
    /// the cells of the book it was opened on.
    fn may_ask_of_file(&self, window: &Window) -> bool {
        !(self.is_busy()
            || self.reload_prompt_open
            || window.has_active_prompt()
            || self.modal_dialog_open()
            || self.waits_for_sibling()
            || !self.leads_siblings())
    }

    /// Asks whether to reload a file that changed on disk and is as `now`
    /// says.
    fn offer_reload(&mut self, now: Stamp, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.reload_prompt_open = true;
        let name = file_name(&path);
        let detail = if self.is_dirty() {
            "Reloading will lose the changes made here since the last save."
        } else {
            "Reload to see the changes."
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("\u{201c}{name}\u{201d} was changed by another program."),
            Some(detail),
            &["Reload", "Keep This Version"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.reload_prompt_open = false;
                if choice == Ok(0) {
                    wb.reload(window, cx);
                } else {
                    // Keeping this version: the next change is what counts.
                    wb.file_seen = Some(now);
                }
            });
        })
        .detach();
    }

    /// Saves to the current file, or asks for one. Resolves to whether the
    /// workbook was saved.
    pub(super) fn save(
        &mut self,
        choose_path: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.is_busy() || self.save_waits {
            return Task::ready(false);
        }
        // A file in a format zcel only reads is saved as .xlsx instead.
        let read_only = |path: &Path| Format::from_path(path).is_ok_and(Format::is_read_only);
        if !choose_path
            && let Some(path) = self.path.clone()
            && !read_only(&path)
        {
            // Which says so when the file is not this window's to write.
            return self.save_to(path, window, cx);
        }
        self.save_as(&self.suggested_name(), window, cx)
    }

    /// The name Save As offers: the file's own, in a format zcel writes.
    pub(super) fn suggested_name(&self) -> String {
        let read_only = |path: &Path| Format::from_path(path).is_ok_and(Format::is_read_only);
        match &self.path {
            Some(path) if read_only(path) => {
                format!(
                    "{}.xlsx",
                    path.file_stem().unwrap_or_default().to_string_lossy()
                )
            }
            Some(path) => file_name(path),
            None if self.has_macros() => format!("{}.xlsm", self.unsaved_name()),
            None => format!("{}.xlsx", self.unsaved_name()),
        }
    }

    /// Asks for a file to save to, beside the workbook's own, offering the
    /// name `suggested`. Resolves to whether the workbook was saved.
    pub(super) fn save_as(
        &mut self,
        suggested: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let directory = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&directory, Some(suggested));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return false;
            };
            let named = with_default_extension(path.clone());
            // Whoever chose the name was asked about the file that has it,
            // but not about the one it leads to with its extension.
            if named != path && named.exists() {
                let Ok(answer) = this.update_in(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Warning,
                        &format!("{} already exists.", file_name(&named)),
                        Some("Do you want to replace it?"),
                        &["Yes", "No"],
                        cx,
                    )
                }) else {
                    return false;
                };
                if answer.await != Ok(0) {
                    return false;
                }
            }
            let path = named;
            if Format::from_path(&path).is_ok_and(|f| f == Format::Csv) {
                // Excel's "CSV UTF-8" starts the file with a byte order
                // mark; its plain "CSV" writes the system code page, which
                // zcel does not: it writes UTF-8 either way.
                let Ok(answer) = this.update_in(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Info,
                        &format!(
                            "Save \u{201c}{}\u{201d} as CSV UTF-8, with a byte order mark?",
                            file_name(&path)
                        ),
                        Some(
                            "The mark tells Excel and other programs that the text is UTF-8, \
                             as Excel's CSV UTF-8 type does. Without it the file is still \
                             UTF-8, which some programs then read as another encoding.",
                        ),
                        &["CSV UTF-8 (with mark)", "CSV (no mark)", "Cancel"],
                        cx,
                    )
                }) else {
                    return false;
                };
                let bom = match answer.await {
                    Ok(0) => true,
                    Ok(1) => false,
                    _ => return false,
                };
                let _ = this.update(cx, |wb, _| wb.text_files.bom = bom);
            }
            let saving = this.update_in(cx, |wb, window, cx| wb.save_to(path, window, cx));
            match saving {
                Ok(task) => task.await,
                Err(_) => false,
            }
        })
    }

    /// Writes the book to `path` off the UI thread. Edits made meanwhile
    /// stay unsaved. The workbook's own file is looked at first and again
    /// just before it is replaced: when another program has written it since
    /// this window read or saved it, the person is asked. Resolves to
    /// whether the save worked.
    pub(super) fn save_to(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.is_calculating() {
            return self.when_calculated(window, cx, |wb, window, cx| wb.save_to(path, window, cx));
        }
        let name = file_name(&path);
        let own_file = self.path.clone();
        let in_place = own_file
            .as_deref()
            .is_some_and(|own| own == path || same_file(own, &path));
        if in_place && self.access.is_read_only() {
            return self.refuse_read_only(window, cx);
        }
        let mut book = self.book_to_save(cx);
        // The file says who saved it; the time is put in as it is written.
        let mut properties = self.doc_properties();
        properties.last_modified_by = if properties.remove_personal {
            String::new()
        } else {
            crate::state::account_name().unwrap_or_default()
        };
        book.set_properties(properties.clone());
        let is_signed = self.state.is_signed();
        let sheet = self.state.sheet();
        let source = self.save_source();
        let revision = self.state.revision();
        let not_calculated = self.state.has_pending_calculation();
        let options = self.keys.save_options(self.text_files.bom);
        let password = options.password.clone();
        self.saving = true;
        self.notice = Some(Notice::info(format!("Saving {name}\u{2026}")));
        cx.notify();
        let user = elsewhere::user();
        let had = match in_place {
            true => self.access.clone(),
            false => Access::default(),
        };
        let mut expected = match in_place {
            true => Expected::Seen(self.file_seen),
            // Whoever chose the name was asked about what is there.
            false => Expected::Anything,
        };
        let copy = self.recovery_path();
        let make = {
            let path = path.clone();
            move || {
                // Macros in the open file are carried over to the saved one.
                let result =
                    templates::prepare(&book, sheet, &path, source.as_ref(), options.clone());
                // What of that file has gone with it may be in the recovery
                // copy, which has all the file had.
                let (result, lacks) = match result {
                    Ok(file) if file.without_source() => copy
                        .and_then(|c| recovery::prepare_over(&book, sheet, &path, &c, options))
                        .map_or((Ok(file), Vec::new()), |(file, lacks)| (Ok(file), lacks)),
                    result => (result, Vec::new()),
                };
                // The file written is what the next save carries the
                // comment parts over from, so its notes are these.
                let saved_notes = result.is_ok().then(|| book.note_snapshot());
                let csv = Format::from_path(&path).is_ok_and(|f| f == Format::Csv);
                let more_sheets = csv && book.sheet_count() > 1;
                let formulas = csv && book.has_formulas(sheet);
                let kept = book.sheet_name(sheet).to_owned();
                (result, lacks, saved_notes, more_sheets, formulas, kept)
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            // Before the file is made, as what zcel does not show of the
            // workbook comes from the one that is there.
            if let Expected::Seen(seen) = expected {
                let own = path.clone();
                let look = cx
                    .background_executor()
                    .spawn(async move { Stamp::look(seen, &own) })
                    .await;
                match look {
                    Look::Same => {}
                    Look::Touched(now) => expected = Expected::Seen(Some(now)),
                    Look::Changed(now) => match ask_changed(&this, &path, cx).await {
                        OnChanged::Overwrite => expected = Expected::Seen(Some(now)),
                        other => return Self::save_elsewhere(&this, other, cx).await,
                    },
                }
            }
            let made = cx.background_executor().spawn(async move { make() }).await;
            let (made, lacks, saved_notes, more_sheets, formulas, kept) = made;
            let result = match made {
                Ok(file) => {
                    let unsigned = is_signed.then(|| unsigned_question(&path));
                    let own = own_file.as_deref().unwrap_or(&path);
                    let lost = loss_question((&path, own), in_place, &file, &lacks);
                    for (question, detail) in unsigned.into_iter().chain(lost) {
                        let answer = this.update_in(cx, |_, window, cx| {
                            window.prompt(
                                PromptLevel::Warning,
                                &question,
                                detail.as_deref(),
                                &["Yes", "No"],
                                cx,
                            )
                        });
                        let go_on = match answer {
                            Ok(answer) => answer.await == Ok(0),
                            Err(_) => false,
                        };
                        if !go_on {
                            let _ = this.update(cx, |wb, cx| {
                                wb.saving = false;
                                wb.notice = None;
                                cx.notify();
                            });
                            return false;
                        }
                    }
                    let file = Arc::new(file);
                    loop {
                        let (file, to) = (file.clone(), path.clone());
                        let (had, user) = (had.clone(), user.clone());
                        let written = cx
                            .background_executor()
                            .spawn(async move { had.write(&file, &to, expected, user) })
                            .await;
                        let now = match written {
                            Ok((Written::Changed(now), _)) => now,
                            Ok((Written::Done { stamp, kept }, access)) => {
                                break Ok((stamp, kept, access));
                            }
                            Err(e) => break Err(e),
                        };
                        match ask_changed(&this, &path, cx).await {
                            OnChanged::Overwrite => expected = Expected::Seen(Some(now)),
                            other => return Self::save_elsewhere(&this, other, cx).await,
                        }
                    }
                }
                Err(e) => Err(e),
            };
            this.update_in(cx, |wb, window, cx| {
                wb.saving = false;
                let saved = match result {
                    Ok((stamp, rights_kept, access)) => {
                        let mut text = format!("Saved {name}.");
                        if more_sheets {
                            text += &format!(
                                " CSV holds one sheet, so only \u{201c}{kept}\u{201d} was saved."
                            );
                        }
                        if formulas {
                            text +=
                                " CSV keeps values only, so formulas were saved as their results.";
                        }
                        // Any other file is calculated when it is opened.
                        if formulas && not_calculated {
                            text += " Some were not calculated and have the results they had \
                                     before: press F9 and save again.";
                        }
                        // Only a workbook's file can be under a password.
                        let csv = Format::from_path(&path).is_ok_and(|f| f == Format::Csv);
                        if csv && password.is_some() {
                            text += " CSV can't be encrypted: the file opens without the password.";
                        }
                        wb.keys.file = password.filter(|_| !csv);
                        // Its file has none, whatever it was read from had.
                        wb.state.book.set_signed(false);
                        wb.notice = Some(match rights_kept {
                            true => Notice::info(text),
                            false => Notice::warning(
                                text + " This disk did not let the file keep its own access \
                                        rights: it has those of its folder.",
                            ),
                        });
                        wb.file_seen = stamp;
                        wb.access = access;
                        let new_path = wb.path.as_deref() != Some(path.as_path());
                        wb.path = Some(path.clone());
                        wb.template = None;
                        wb.saved_revision = revision;
                        wb.properties_saved(properties);
                        if let Some(notes) = saved_notes {
                            wb.remember_saved_notes(&notes, cx);
                        }
                        wb.clear_recovery();
                        recent::remember(&path, cx);
                        if new_path {
                            wb.watch_file(window, cx);
                        }
                        true
                    }
                    // What the workbook's own file holds goes into the save,
                    // and its password is another than the ones known: that
                    // of recovered changes, say, was changed before.
                    Err(zcel_io::Error::Encrypted | zcel_io::Error::WrongPassword)
                        if own_file.is_some() =>
                    {
                        let wrong = wb
                            .keys
                            .file
                            .is_some()
                            .then(|| zcel_io::Error::WrongPassword.to_string());
                        let file = own_file.unwrap_or_default();
                        wb.ask_password(Asked::Save { to: path, file }, wrong, window, cx);
                        false
                    }
                    Err(e) => {
                        wb.notice = Some(Notice::error(format!("Couldn't save {name}: {e}")));
                        false
                    }
                };
                cx.notify();
                saved
            })
            .unwrap_or(false)
        })
    }

    /// Cmd/Ctrl+W.
    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_close(AfterClose::Nothing, window, cx) {
            window.remove_window();
        }
    }

    /// Whether the window may close right away. With unsaved changes this
    /// asks Save / Don't Save / Cancel, closes the window itself once that is
    /// settled, and returns `false`.
    pub(super) fn confirm_close(
        &mut self,
        then: AfterClose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Closing one of several windows on a book leaves the others
        // open with its changes. Quitting asks here, once, for them all.
        if then == AfterClose::Nothing && self.leave_siblings(cx) {
            return true;
        }
        if !self.is_dirty() {
            self.clear_recovery();
            return true;
        }
        if self.closing {
            return false;
        }
        self.closing = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "Do you want to save the changes you made to \u{201c}{}\u{201d}?",
                self.display_name()
            ),
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let close = match answer.await {
                Ok(0) => match this.update_in(cx, |wb, window, cx| wb.save(false, window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => false,
                },
                Ok(1) => this
                    .update(cx, |wb, _| {
                        wb.saved_revision = wb.state.kept_revision();
                        wb.clear_recovery();
                    })
                    .is_ok(),
                _ => false,
            };
            // The other windows on the book learn it is saved (or its
            // changes let go), so quitting does not ask them again.
            let _ = this.update(cx, |wb, cx| {
                wb.closing = false;
                if close {
                    wb.sync_siblings(cx);
                }
            });
            if close {
                let _ = cx.update(|window, cx| {
                    window.remove_window();
                    if then == AfterClose::ContinueQuit {
                        cx.defer(quit);
                    }
                });
            }
        })
        .detach();
        false
    }
}

/// What is asked before a signed workbook is written to `path`, which
/// makes a file without the signatures.
fn unsigned_question(path: &Path) -> (String, Option<String>) {
    let question = format!(
        "Saving {} removes the signatures of this workbook. Do you want to continue?",
        file_name(path)
    );
    let detail = "A signature is over the file as it was signed, and zcel does not sign.";
    (question, Some(detail.to_owned()))
}

/// What is asked before `file` is written to `path`, for the workbook that
/// came from the file `own`, and what it says under the question: in Excel's words, before an OpenDocument
/// spreadsheet is saved where it is (`in_place`), which Excel asks each
/// time. Excel does not ask when Save As makes one, nor before it writes
/// an .xlsb, which holds all of a workbook of Excel's; zcel does when the
/// workbook has something its file will not hold, and says what. `lacks`
/// is what the recovery copy the file was made over is without.
fn loss_question(
    (path, own): (&Path, &Path),
    in_place: bool,
    file: &zcel_io::Prepared,
    lacks: &[String],
) -> Option<(String, Option<String>)> {
    let left_out = file.left_out();
    let damaged: Vec<&str> = (file.damaged().iter().chain(lacks))
        .map(String::as_str)
        .collect();
    // Excel has no such question: it opens a damaged file repaired, or not
    // at all, and says so then.
    if left_out.is_empty() && (file.without_source() || !lacks.is_empty()) {
        let question = format!(
            "zcel can no longer read {}, the file this workbook came from.  Do you want to save \
             it without what only that file held?",
            file_name(own)
        );
        let detail = format!("The file will not hold: {}.", damaged.join("; "));
        return Some((question, Some(detail)));
    }
    if left_out.is_empty() && !damaged.is_empty() {
        let question = format!(
            "Parts of {} are damaged, and zcel could not read all they hold.  Do you want to \
             save it without that?",
            file_name(path)
        );
        let detail = format!("The file will not hold: {}.", damaged.join("; "));
        return Some((question, Some(detail)));
    }
    let ods = Format::from_path(path).is_ok_and(|f| f == Format::Ods);
    let asks = !left_out.is_empty() || (ods && in_place);
    let all: Vec<&str> = left_out.iter().copied().chain(damaged).collect();
    asks.then(|| {
        let question = format!(
            "{} may contain features that are not compatible with this format.  Do you want to \
             continue to save in this format?",
            file_name(path)
        );
        let detail =
            (!all.is_empty()).then(|| format!("The file will not hold: {}.", all.join("; ")));
        (question, detail)
    })
}

#[cfg(test)]
mod tests;
