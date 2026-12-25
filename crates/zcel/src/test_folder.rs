//! Folders for tests to write in: each a test's own, and gone after it,
//! whether it passed or not.

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A new, empty folder, removed with what is in it when this is dropped.
pub struct Folder(tempfile::TempDir);

impl Folder {
    /// `name` tells whose it is while the test runs.
    pub fn new(name: &str) -> Self {
        let made = tempfile::Builder::new()
            .prefix(&format!("zcel-{name}-"))
            .tempdir();
        Self(made.expect("a folder for the test"))
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.0.path()
    }
}

thread_local! {
    /// What the test on this thread has for the person's own folders. A
    /// test runs on a thread of its own, which ends with it and drops this.
    static PERSON: Folder = {
        let folder = Folder::new("tests");
        for name in ["config", "home/Documents"] {
            std::fs::create_dir_all(folder.join(name)).expect("a folder for the test");
        }
        folder
    };
}

/// This test's stand-in for the folder zcel keeps its settings, recent
/// files and recovery copies in.
pub fn config() -> PathBuf {
    PERSON.with(|f| f.join("config"))
}

/// This test's stand-in for the person's home folder, with an empty
/// Documents.
pub fn home() -> PathBuf {
    PERSON.with(|f| f.join("home"))
}
