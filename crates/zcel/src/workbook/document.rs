//! File commands for a workbook window: new, open, save, and closing or
//! quitting with unsaved changes.

use std::path::{Path, PathBuf};

use gpui::{
    App, Bounds, Context, Focusable, PathPromptOptions, PromptLevel, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, prelude::*, px, size,
};
use zcel_core::Book;
use zcel_io::{Format, Loaded};

use super::Workbook;
use crate::state::GridState;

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

/// Opens a window for `book`, which came from `path` if it was loaded.
pub fn open_window(cx: &mut App, book: Book, path: Option<PathBuf>, notice: Option<Notice>) {
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("zcel".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| {
            // Redraw in the other colours when the system switches modes.
            cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                .detach();
            Workbook::new(book, path, notice, cx)
        });
        window.focus(&view.focus_handle(cx));
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |wb, cx| {
                wb.confirm_close(AfterClose::Nothing, window, cx)
            })
            .unwrap_or(true)
        });
        view
    });
    if let Err(e) = opened {
        eprintln!("zcel: could not open a window: {e}");
    }
}

/// Opens `path` in a new window, or an empty window explaining the failure.
pub fn open_path_in_new_window(cx: &mut App, path: PathBuf) {
    match zcel_io::load(&path) {
        Ok(Loaded { book, report }) => {
            let notice = load_notice(&path, &report);
            open_window(cx, book, Some(path), notice);
        }
        Err(e) => open_window(cx, Book::new(), None, Some(open_error(&path, &e))),
    }
}

/// Quits, first asking about each window with unsaved changes in turn.
pub fn quit(cx: &mut App) {
    for handle in cx.windows() {
        let Some(handle) = handle.downcast::<Workbook>() else {
            continue;
        };
        if handle.read(cx).is_ok_and(|wb| wb.is_dirty()) {
            let _ = handle.update(cx, |wb, window, cx| {
                window.activate_window();
                wb.confirm_close(AfterClose::ContinueQuit, window, cx);
            });
            return;
        }
    }
    cx.quit();
}

fn file_name(path: &Path) -> String {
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
fn load_notice(path: &Path, report: &zcel_io::LoadReport) -> Option<Notice> {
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
        self.state.revision() != self.saved_revision
    }

    /// A fresh untitled window nobody has typed into, which Open may reuse.
    fn is_pristine(&self) -> bool {
        self.path.is_none() && self.state.revision() == 0 && self.state.book.is_empty()
    }

    pub(super) fn display_name(&self) -> String {
        self.path
            .as_deref()
            .map_or_else(|| "Untitled".to_owned(), file_name)
    }

    pub(super) fn window_title(&self) -> String {
        let edited = if self.is_dirty() { " — Edited" } else { "" };
        format!("{}{edited}", self.display_name())
    }

    pub(super) fn new_window(&mut self, cx: &mut Context<Self>) {
        cx.defer(|cx| open_window(cx, Book::new(), None, None));
    }

    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            let _ = this.update(cx, |wb, cx| {
                for path in paths {
                    wb.open_path(path, cx);
                }
            });
        })
        .detach();
    }

    /// Loads `path` into this window if it is untouched, else a new one.
    fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_pristine() {
            cx.defer(move |cx| open_path_in_new_window(cx, path));
            return;
        }
        match zcel_io::load(&path) {
            Ok(Loaded { book, report }) => {
                self.state = GridState::new(book);
                self.notice = load_notice(&path, &report);
                self.path = Some(path);
                self.saved_revision = self.state.revision();
            }
            Err(e) => self.notice = Some(open_error(&path, &e)),
        }
        cx.notify();
    }

    /// Saves to the current file, or asks for one. Resolves to whether the
    /// workbook was saved.
    pub(super) fn save(
        &mut self,
        choose_path: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        // A file in a format zcel only reads is saved as .xlsx instead.
        let read_only = |path: &Path| Format::from_path(path).is_ok_and(Format::is_read_only);
        if !choose_path
            && let Some(path) = self.path.clone()
            && !read_only(&path)
        {
            return Task::ready(self.save_to(path, cx));
        }
        let directory = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let suggested = match &self.path {
            Some(path) if read_only(path) => {
                format!(
                    "{}.xlsx",
                    path.file_stem().unwrap_or_default().to_string_lossy()
                )
            }
            Some(path) => file_name(path),
            None => "Untitled.xlsx".to_owned(),
        };
        let chosen = cx.prompt_for_new_path(&directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return false;
            };
            this.update(cx, |wb, cx| wb.save_to(with_default_extension(path), cx))
                .unwrap_or(false)
        })
    }

    fn save_to(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        let name = file_name(&path);
        self.state.store_views();
        let (book, sheet) = (&self.state.book, self.state.sheet());
        // Macros in the open file are carried over to the saved one.
        let saved = match zcel_io::save_as(book, sheet, &path, self.path.as_deref()) {
            Ok(()) => {
                let csv = Format::from_path(&path).is_ok_and(|f| f == Format::Csv);
                let mut text = format!("Saved {name}.");
                if csv && book.sheet_count() > 1 {
                    text += &format!(
                        " CSV holds one sheet, so only \u{201c}{}\u{201d} was saved.",
                        book.sheet_name(sheet)
                    );
                }
                if csv && book.has_formulas(sheet) {
                    text += " CSV keeps values only, so formulas were saved as their results.";
                }
                self.notice = Some(Notice::info(text));
                self.path = Some(path);
                self.saved_revision = self.state.revision();
                true
            }
            Err(e) => {
                self.notice = Some(Notice::error(format!("Couldn't save {name}: {e}")));
                false
            }
        };
        cx.notify();
        saved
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
        if !self.is_dirty() {
            return true;
        }
        if self.closing {
            return false;
        }
        self.closing = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "Do you want to save the changes you made to “{}”?",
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
                    .update(cx, |wb, _| wb.saved_revision = wb.state.revision())
                    .is_ok(),
                _ => false,
            };
            let _ = this.update(cx, |wb, _| wb.closing = false);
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
