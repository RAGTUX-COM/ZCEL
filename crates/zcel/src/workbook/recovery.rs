//! Autosave: a window with unsaved changes writes them to a recovery
//! copy every so often, deleted once the changes are saved or given up.
//! Copies left behind by a crash are opened at the next launch as
//! unsaved changes to their files.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Context, Window};

use super::document::Notice;
use super::{Workbook, recent};

/// How often unsaved changes are written to the recovery copy, and
/// whether they are: AutoRecover as Options > Save has it, unless
/// `ZCEL_AUTOSAVE_SECS` in the environment says otherwise. Read at every
/// turn: a new interval counts from the next wait, AutoRecover turned
/// off from the end of this one.
fn autosave_every() -> (Duration, bool) {
    let env = std::env::var("ZCEL_AUTOSAVE_SECS")
        .ok()
        .and_then(|s| s.parse().ok());
    super::settings::resolve_autosave(env, super::settings::autorecover())
}

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A token that tells one window's recovery copy from another's, across
/// launches.
pub(super) fn new_recovery_id() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    nanos ^ NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn recovery_dir() -> Option<PathBuf> {
    recent::config_dir().map(|d| d.join("recovery"))
}

/// A recovery copy found at launch.
pub(super) struct Recovered {
    pub copy: PathBuf,
    /// The file the changes belong to, if it had one.
    pub original: Option<PathBuf>,
}

/// The sidecar naming the original file beside a recovery copy.
fn meta_path(copy: &Path) -> PathBuf {
    copy.with_extension("meta")
}

/// Recovery copies left behind, oldest first.
fn pending() -> Vec<Recovered> {
    let Some(dir) = recovery_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, Recovered)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "xlsx"))
        .map(|copy| {
            let original = std::fs::read_to_string(meta_path(&copy))
                .ok()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .map(PathBuf::from);
            let when = std::fs::metadata(&copy)
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            (when, Recovered { copy, original })
        })
        .collect();
    found.sort_by_key(|(when, _)| *when);
    found.into_iter().map(|(_, r)| r).collect()
}

/// Removes a recovery copy and its sidecar.
fn remove(copy: &Path) {
    let _ = std::fs::remove_file(copy);
    let _ = std::fs::remove_file(meta_path(copy));
}

/// Opens every recovery copy left behind as unsaved changes to its file.
pub fn restore_all(cx: &mut App) {
    for recovered in pending() {
        super::document::open_recovered(cx, recovered);
    }
}

impl Workbook {
    /// Where this window's unsaved changes are kept.
    fn recovery_path(&self) -> Option<PathBuf> {
        recovery_dir().map(|d| d.join(format!("{:016x}.xlsx", self.recovery_id)))
    }

    /// Starts writing unsaved changes to the recovery copy every so
    /// often.
    pub(super) fn start_autosave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let timer = cx.background_executor().clone();
        self.autosave = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let (wait, _) = autosave_every();
                timer.timer(wait).await;
                // Whether to write is asked when the time comes: AutoRecover
                // turned off during the wait writes nothing more.
                if autosave_every().1 {
                    let _ = this.update(cx, |wb, cx| wb.autosave_now(cx));
                }
            }
        }));
    }

    /// Writes the recovery copy if there are changes it does not hold.
    fn autosave_now(&mut self, cx: &mut Context<Self>) {
        if !self.is_dirty() || self.is_busy() || self.autosaved_revision == self.state.revision() {
            return;
        }
        let Some(copy) = self.recovery_path() else {
            return;
        };
        let Some(dir) = copy.parent().map(Path::to_path_buf) else {
            return;
        };
        self.state.store_views();
        let book = self.state.book.clone();
        let sheet = self.state.sheet();
        let source = self.path.clone();
        let revision = self.state.revision();
        self.autosaved_revision = revision;
        cx.background_executor()
            .spawn(async move {
                let _ = std::fs::create_dir_all(&dir);
                let meta = source
                    .as_deref()
                    .map_or_else(String::new, |p| p.display().to_string());
                let _ = std::fs::write(meta_path(&copy), meta);
                let _ = zcel_io::save_as(&book, sheet, &copy, source.as_deref());
            })
            .detach();
    }

    /// Drops the recovery copy: the changes were saved or given up.
    pub(super) fn clear_recovery(&mut self) {
        if let Some(copy) = self.recovery_path() {
            remove(&copy);
        }
        self.autosaved_revision = self.state.revision();
    }

    /// What a restored window shows about where its changes came from.
    pub(super) fn recovered_notice(original: Option<&Path>) -> Notice {
        match original {
            Some(p) => Notice::warning(format!(
                "Recovered unsaved changes to {}. Save to keep them, or close without saving to discard them.",
                p.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned()
                )
            )),
            None => Notice::warning(
                "Recovered an unsaved workbook. Save to keep it, or close without saving to discard it.",
            ),
        }
    }

    /// Removes a recovery copy left by an earlier launch, once restored.
    pub(super) fn remove_recovered(copy: &Path) {
        remove(copy);
    }
}
