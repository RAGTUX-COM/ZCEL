//! New workbooks made from a template (`.xltx`, `.xltm`): File > New's
//! personal templates and its "From a template file", and a template
//! opened from Explorer or the command line, which starts a workbook
//! from it as Excel's "New" verb for the file does. File > Open opens
//! the template itself, to be changed.
//!
//! The workbook made has no file. It is named after the template and
//! numbered (`Budget1`), is not changed until something is typed, and
//! keeps what the template holds that zcel does not model until its
//! first save writes it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{App, Context, PathPromptOptions, Window, WindowHandle, actions};
use zcel_core::{Book, SheetId};
use zcel_io::{Format, SaveOptions};

use super::Workbook;

actions!(zcel, [NewFromTemplate]);

/// Where a workbook without a file came from, or one recovered whose file
/// is gone.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Template {
    /// The workbook's name while it has no file: `Budget1`.
    pub name: String,
    /// The template's own macros go with the workbook.
    pub macros: bool,
    /// The template's bytes, which the first save writes into, whatever
    /// has become of its file.
    pub package: Arc<Vec<u8>>,
}

/// What a workbook made of nothing is called.
pub(super) const UNTITLED: &str = "Untitled";

/// What a save carries over what the book does not model from.
#[derive(Debug, Clone)]
pub(super) enum Source {
    File(PathBuf),
    Package(Arc<Vec<u8>>),
}

impl Source {
    pub(super) fn file(&self) -> Option<&Path> {
        match self {
            Self::File(path) => Some(path),
            Self::Package(_) => None,
        }
    }
}

/// Makes the file for `book` at `path` over what `source` holds.
pub(super) fn prepare(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: Option<&Source>,
    options: SaveOptions,
) -> Result<zcel_io::Prepared, zcel_io::Error> {
    match source {
        Some(Source::Package(bytes)) => zcel_io::prepare_from(book, sheet, path, bytes, options),
        _ => zcel_io::prepare_with(book, sheet, path, source.and_then(Source::file), options),
    }
}

/// The name of the next workbook made from the template at `path` in
/// this run: its own name and a number, counted for each template.
fn next_name(path: &Path) -> String {
    static MADE: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let Ok(mut made) = MADE.lock() else {
        return stem;
    };
    let count = made
        .get_or_insert_with(HashMap::new)
        .entry(stem.clone())
        .or_insert(0);
    *count += 1;
    format!("{stem}{count}")
}

/// Whether the file at `path` is a template by its name.
pub(super) fn is_template(path: &Path) -> bool {
    Format::from_path(path).is_ok_and(Format::is_template)
}

/// The folder Office keeps a person's templates in, which Save As offers
/// for a template and New lists.
pub(super) fn folder() -> Option<PathBuf> {
    Some(
        super::recent::home_dir()?
            .join("Documents")
            .join("Custom Office Templates"),
    )
}

/// The templates in `folder`, by name.
pub(super) fn templates_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        // Not the lock files Excel leaves beside an open one.
        .filter(|p| {
            is_template(p)
                && !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("~$"))
        })
        .collect();
    found.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    found
}

/// Makes a workbook from the template at `path`, in `reuse` when that is
/// an untouched window, else in a new one. Returns the window.
pub(super) fn new_from(
    cx: &mut App,
    path: PathBuf,
    reuse: Option<WindowHandle<Workbook>>,
) -> Option<WindowHandle<Workbook>> {
    super::document::open_as(cx, path, reuse, true)
}

impl Workbook {
    /// The workbook's template, while it has no file, for the read of
    /// `package`, the bytes of the file at `path`, and its password.
    pub(super) fn made_from(
        path: &Path,
        package: Arc<Vec<u8>>,
        password: Option<&zcel_io::Password>,
    ) -> Template {
        Template {
            name: next_name(path),
            macros: zcel_io::has_macros(&package, password),
            package,
        }
    }

    /// What the workbook is called without a file: after its template,
    /// or Untitled.
    pub(super) fn unsaved_name(&self) -> String {
        // What links to it call it, it goes on being called.
        if let Some(called) = &self.links_ui.called {
            return called.clone();
        }
        self.template
            .as_ref()
            .map_or_else(|| UNTITLED.to_owned(), |t| t.name.clone())
    }

    /// The name of the workbook's file without its extension, or what it
    /// is called without one.
    pub(super) fn stem(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(|| self.unsaved_name(), |s| s.to_string_lossy().into_owned())
    }

    /// What the next save carries the parts zcel does not model from.
    pub(super) fn save_source(&self) -> Option<Source> {
        if let Some(template) = self.stand_in() {
            return Some(Source::Package(template.package.clone()));
        }
        self.path.clone().map(Source::File)
    }

    /// What the workbook has in place of a file: the template it was made
    /// from, or the copy it was recovered from while its own file is gone.
    fn stand_in(&self) -> Option<&Template> {
        let gone = |path: &PathBuf| !path.exists();
        (self.template.as_ref()).filter(|_| self.path.as_ref().is_none_or(gone))
    }

    /// Whether the workbook came from a file or template with macros in
    /// it, which saving can keep. A macro-enabled file may have none.
    pub(super) fn has_macros(&self) -> bool {
        if let Some(template) = self.stand_in() {
            return template.macros;
        }
        match &self.path {
            Some(path) => {
                Format::from_path(path).is_ok_and(|f| f.keeps_macros())
                    && zcel_io::file_has_macros(path, self.keys.file.as_ref())
            }
            None => false,
        }
    }

    /// Makes a workbook from the template at `path`, here if the window
    /// is untouched, else in a new one.
    pub(super) fn new_from_template(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reuse = window.window_handle().downcast::<Workbook>();
        cx.defer(move |cx| {
            new_from(cx, path, reuse);
        });
    }

    /// Asks for a template with the system's dialog and makes a workbook
    /// from it.
    pub(super) fn browse_for_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("New".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update_in(cx, |wb, window, cx| {
                for path in paths {
                    wb.new_from_template(path, window, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workbooks_from_one_template_are_numbered() {
        let path = Path::new("a/numbered here.xltx");
        assert_eq!(next_name(path), "numbered here1");
        assert_eq!(next_name(path), "numbered here2");
        assert_eq!(next_name(Path::new("other one.xltx")), "other one1");
    }

    #[test]
    fn a_folders_templates_are_listed_by_name() {
        let dir = crate::test_folder::Folder::new("templates");
        for name in ["b.xltx", "A.xltm", "book.xlsx", "~$b.xltx", "c.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(templates_in(&dir), [dir.join("A.xltm"), dir.join("b.xltx")]);
        assert!(templates_in(&dir.join("none")).is_empty());
    }
}
