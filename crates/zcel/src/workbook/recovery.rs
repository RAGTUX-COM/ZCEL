//! Autosave: a window with unsaved changes writes them to a recovery
//! copy every so often, deleted once the changes are saved or given up.
//! Copies left behind by a crash are opened at the next launch as
//! unsaved changes to their files.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Context, Window};
use zcel_core::{Book, SheetId};
use zcel_io::SaveOptions;

use super::document::Notice;
use super::templates::{Source, prepare};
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

/// The last order given for each recovery copy: to write it, by a number
/// of its own, or `None` to have none. Copies are written away from the
/// main thread, and one ordered before is not to end up over one ordered
/// after, which may be the first under a password, nor to come back once
/// the changes are saved.
static ORDERS: Mutex<BTreeMap<u64, Option<u64>>> = Mutex::new(BTreeMap::new());

/// Held while a copy is written, so that one is at a time.
static WRITING: Mutex<()> = Mutex::new(());

fn order(id: u64, number: Option<u64>) {
    let mut orders = ORDERS.lock().unwrap_or_else(|e| e.into_inner());
    orders.insert(id, number);
}

fn ordered(id: u64) -> Option<u64> {
    let orders = ORDERS.lock().unwrap_or_else(|e| e.into_inner());
    orders.get(&id).copied().flatten()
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

/// A window's unsaved changes as it last drew them, for a crash to
/// write (see [`guard_against_crashes`]).
pub(super) struct AtRisk {
    revision: u64,
    book: Book,
    sheet: SheetId,
    source: Option<Source>,
    copy: PathBuf,
    /// The copy is encrypted as the workbook is.
    options: SaveOptions,
}

/// The unsaved changes of every window, by its recovery id. The book is
/// copy-on-write, so keeping it costs a copy of what is changed next.
static AT_RISK: Mutex<Option<HashMap<u64, AtRisk>>> = Mutex::new(None);

/// Writes each window's unsaved changes to its recovery copy when zcel
/// panics, before the process ends, so that the next launch opens them
/// as it opens what AutoRecover wrote. A panic anywhere on the main
/// thread (drawing, a command, GPUI's own checks) ends the process: a
/// panic in a function the system calls cannot unwind, and the release
/// build ends here on any, on any thread. Only one while an SVG is drawn
/// passes, which `zcel_io` catches. The book kept is the one last drawn: a
/// change made by the command that panicked is not in it. Nothing is written
/// with AutoRecover off, nor when the panic came while the books were
/// being kept. What happened goes to `crash.log` beside the copies.
pub fn guard_against_crashes() {
    let report = std::panic::take_hook();
    let keep_changes = move |info: &std::panic::PanicHookInfo| {
        report(info);
        let at_risk = match AT_RISK.try_lock() {
            Ok(kept) => kept,
            Err(std::sync::TryLockError::Poisoned(kept)) => kept.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        let Some(windows) = at_risk.as_ref() else {
            return;
        };
        if let Some(dir) = recovery_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let line = format!("{stamp} {}\n", without_text(&info.to_string()));
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
                .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        }
        if autosave_every().1 {
            write_at_risk(windows.values());
        }
    };
    std::panic::set_hook(Box::new(move |info| {
        if zcel_io::raster::is_guarded() {
            return;
        }
        keep_changes(info);
        // Nothing else catches a panic: a thread that ended with one would
        // leave zcel waiting for what it was to do.
        if !cfg!(debug_assertions) {
            std::process::abort();
        }
    }));
}

/// What a panic says without the text it was about, which the standard
/// library quotes when text is cut inside a character: it could be a
/// cell's of an encrypted workbook, or a password.
fn without_text(said: &str) -> &str {
    said.split_once(" of `").map_or(said, |(before, _)| before)
}

/// What the sidecar of a recovery copy says: the file its changes belong
/// to, nothing for a workbook that has none.
fn meta_of(source: Option<&Source>) -> String {
    source
        .and_then(Source::file)
        .map_or_else(String::new, |p| p.display().to_string())
}

/// Writes a recovery copy, under the password of a workbook that has one:
/// what is encrypted is nowhere on the disk as plain cells. When the file
/// the workbook came from opens with none of its passwords, the copy holds
/// what the book does and leaves the rest to the file.
fn write_copy(
    book: &Book,
    sheet: SheetId,
    copy: &Path,
    source: Option<&Source>,
    options: SaveOptions,
) {
    use zcel_io::Error;
    let made = prepare(book, sheet, copy, source, options.clone());
    if let Err(Error::Encrypted | Error::WrongPassword) = made.and_then(|file| file.write(copy)) {
        let _ = zcel_io::save_from(book, sheet, copy, &[], options);
    }
}

/// Whether no window has the unsaved changes `id` is of any more.
fn given_up(id: u64) -> bool {
    let kept = AT_RISK.lock().unwrap_or_else(|e| e.into_inner());
    !kept
        .as_ref()
        .is_some_and(|windows| windows.contains_key(&id))
}

/// Writes `windows`' unsaved changes to their recovery copies, at once.
fn write_at_risk<'a>(windows: impl IntoIterator<Item = &'a AtRisk>) {
    for w in windows {
        if let Some(dir) = w.copy.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(meta_path(&w.copy), meta_of(w.source.as_ref()));
        let options = w.options.clone();
        write_copy(&w.book, w.sheet, &w.copy, w.source.as_ref(), options);
    }
}

/// Opens every recovery copy left behind as unsaved changes to its file.
pub fn restore_all(cx: &mut App) {
    for recovered in pending() {
        super::document::open_recovered(cx, recovered);
    }
}

impl Workbook {
    /// Where this window's unsaved changes are kept.
    pub(super) fn recovery_path(&self) -> Option<PathBuf> {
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
    pub(super) fn autosave_now(&mut self, cx: &mut Context<Self>) {
        // What is only shown is not written: the next time will do.
        if self.state.is_previewing_theme() {
            return;
        }
        if !self.is_dirty() || self.is_busy() || self.autosaved_revision == self.state.revision() {
            return;
        }
        let Some(copy) = self.recovery_path() else {
            return;
        };
        let Some(dir) = copy.parent().map(Path::to_path_buf) else {
            return;
        };
        self.keep_for_crash();
        self.state.store_views();
        let book = self.state.book.clone();
        let sheet = self.state.sheet();
        let source = self.save_source();
        let options = self.keys.recovery_options();
        let revision = self.state.revision();
        self.autosaved_revision = revision;
        let id = self.recovery_id;
        let number = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        order(id, Some(number));
        cx.background_executor()
            .spawn(async move {
                let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
                if ordered(id) != Some(number) {
                    return;
                }
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(meta_path(&copy), meta_of(source.as_ref()));
                write_copy(&book, sheet, &copy, source.as_ref(), options);
                // Saved or given up while it was written: nothing would
                // remove it any more, and the next launch would open it.
                if given_up(id) || ordered(id).is_none() {
                    remove(&copy);
                }
            })
            .detach();
    }

    /// Writes the recovery copy again at once, if there is one, when the
    /// workbook's password has changed: one written before the workbook
    /// had a password can be read by anybody.
    pub(super) fn rewrite_recovery(&mut self, cx: &mut Context<Self>) {
        let Some(copy) = self.recovery_path().filter(|_| {
            // One may be on its way.
            ordered(self.recovery_id).is_some()
        }) else {
            return;
        };
        if autosave_every().1 {
            self.autosave_now(cx);
        }
        if self.autosaved_revision != self.state.revision() {
            order(self.recovery_id, None);
            remove(&copy);
        }
    }

    /// Drops the recovery copy: the changes were saved or given up.
    pub(super) fn clear_recovery(&mut self) {
        order(self.recovery_id, None);
        if let Some(copy) = self.recovery_path() {
            remove(&copy);
        }
        // What was changed while the file was written is in no copy yet.
        self.autosaved_revision = self.saved_revision;
        if let Ok(mut kept) = AT_RISK.lock()
            && let Some(windows) = kept.as_mut()
        {
            windows.remove(&self.recovery_id);
        }
    }

    /// Keeps the book for [`guard_against_crashes`] as the frame is
    /// drawn: once for each change while there are unsaved ones, and
    /// none once they are saved or undone.
    pub(super) fn keep_for_crash(&self) {
        if self.state.is_previewing_theme() {
            return;
        }
        let Ok(mut kept) = AT_RISK.lock() else {
            return;
        };
        let windows = kept.get_or_insert_with(HashMap::new);
        let revision = self.state.revision();
        if !self.is_dirty() || self.loading.is_some() {
            windows.remove(&self.recovery_id);
            return;
        }
        if windows
            .get(&self.recovery_id)
            .is_some_and(|w| w.revision == revision)
        {
            return;
        }
        let Some(copy) = self.recovery_path() else {
            return;
        };
        windows.insert(
            self.recovery_id,
            AtRisk {
                revision,
                book: self.state.book.clone(),
                sheet: self.state.sheet(),
                source: self.save_source(),
                copy,
                options: self.keys.recovery_options(),
            },
        );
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

    /// Takes over a recovery copy left by an earlier launch, once
    /// restored: it is this window's from now on and stays until the
    /// changes are saved or given up, or a second crash before the first
    /// new copy would lose them.
    pub(super) fn keep_recovered(&mut self, copy: &Path) {
        let id = copy.file_stem().and_then(|name| name.to_str());
        let before = self.recovery_id;
        if let Some(id) = id.and_then(|name| u64::from_str_radix(name, 16).ok()) {
            self.recovery_id = id;
            if self.recovery_path().as_deref() == Some(copy) {
                self.autosaved_revision = self.state.revision();
                return;
            }
        }
        // Not a name zcel gives: the next copy is written afresh.
        self.recovery_id = before;
        self.autosaved_revision = u64::MAX;
        remove(copy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_noted_without_the_text_it_was_about() {
        let said = "panicked at src/a.rs:1:2:\nbyte index 1 is not a char boundary; it is inside \
                    'é' (bytes 0..2) of `é-zcel-test-1`";
        assert!(without_text(said).ends_with("(bytes 0..2)"));
        assert_eq!(without_text("panicked at 1:2"), "panicked at 1:2");
    }

    #[test]
    fn a_crash_writes_the_changes_kept_to_the_recovery_copy() {
        let dir = std::env::temp_dir().join(format!("zcel-crash-{}", std::process::id()));
        let mut book = Book::new();
        let sheet = book.first_visible_sheet();
        book.set_input(sheet, zcel_core::CellRef::new(0, 0), "kept")
            .unwrap();
        let copy = dir.join("0000000000000001.xlsx");
        let source = PathBuf::from(r"C:\books\Budget.xlsx");
        let at_risk = AtRisk {
            revision: 1,
            book,
            sheet,
            source: Some(Source::File(source.clone())),
            copy: copy.clone(),
            options: SaveOptions::default(),
        };
        write_at_risk([&at_risk]);
        let loaded = zcel_io::load(&copy).unwrap();
        let first = loaded.book.first_visible_sheet();
        assert_eq!(
            loaded.book.display(first, zcel_core::CellRef::new(0, 0)),
            Some("kept".to_owned())
        );
        let meta = std::fs::read_to_string(meta_path(&copy)).unwrap();
        assert_eq!(PathBuf::from(meta), source);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A window with an unsaved change.
    fn changed(cx: &mut gpui::TestAppContext) -> gpui::WindowHandle<Workbook> {
        let window = cx.add_window(|_, cx| Workbook::new(Book::new(), None, None, cx));
        window
            .update(cx, |wb, _, cx| {
                wb.apply(cx, |s| {
                    s.type_text("kept");
                    s.commit();
                });
            })
            .unwrap();
        window
    }

    #[gpui::test]
    fn a_copy_still_being_written_when_the_changes_go_goes_too(cx: &mut gpui::TestAppContext) {
        let window = changed(cx);
        let copy = window
            .update(cx, |wb, _, cx| {
                wb.autosave_now(cx);
                wb.saved_revision = wb.state.revision();
                wb.clear_recovery();
                wb.recovery_path().unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        assert!(!copy.exists() && !meta_path(&copy).exists());
    }

    /// What is typed while a save is under way is in no copy, so the next
    /// one is due.
    #[gpui::test]
    fn a_change_made_during_a_save_is_written_to_the_next_copy(cx: &mut gpui::TestAppContext) {
        let window = changed(cx);
        let copy = window
            .update(cx, |wb, _, cx| {
                wb.saved_revision = wb.state.revision() - 1;
                wb.clear_recovery();
                wb.autosave_now(cx);
                wb.recovery_path().unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        assert!(copy.exists());
        remove(&copy);
    }

    /// The copy is all there is of the changes until they are saved.
    #[gpui::test]
    fn a_recovered_copy_stays_until_its_changes_are_saved(cx: &mut gpui::TestAppContext) {
        let window = changed(cx);
        let copy = window
            .update(cx, |wb, _, cx| {
                wb.autosave_now(cx);
                wb.recovery_path().unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.restoring = Some((None, copy.clone()));
            wb.load_in_place(copy.clone(), window, cx);
        });
        vcx.run_until_parked();
        assert!(copy.exists());
        wb.update(vcx, |wb, _| {
            assert!(wb.is_dirty());
            assert_eq!(wb.recovery_path().as_ref(), Some(&copy));
            wb.saved_revision = wb.state.revision();
            wb.clear_recovery();
        });
        assert!(!copy.exists());
    }

    /// Custom XML data taken out before a crash is in the original still,
    /// and saving the recovered workbook there must not keep it.
    #[gpui::test]
    fn a_recovered_copy_without_custom_xml_drops_the_originals(cx: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("zcel-recover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (original, copy) = (dir.join("book.xlsx"), dir.join("copy.xlsx"));
        let book = Book::new();
        zcel_io::save(&book, book.first_visible_sheet(), &copy).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.restoring = Some((Some(original.clone()), copy.clone()));
            wb.load_in_place(copy.clone(), window, cx);
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.path.as_ref(), Some(&original));
            assert!(wb.state.book.properties().drop_custom_xml);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
