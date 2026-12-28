//! Autosave: a window with unsaved changes writes them to a recovery
//! copy every so often, deleted once the changes are saved or given up.
//! Copies left behind by a crash are opened at the next launch as
//! unsaved changes to their files.
//!
//! A copy is an `.xlsm` file whatever the workbook is: that is the format
//! that keeps all a workbook's file holds, macros too, and one without
//! macros is as good. Copies of versions before are `.xlsx`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Context, Window};
use zcel_core::{Book, SheetId};
use zcel_io::{SaveOptions, Stamp};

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

/// The sidecar saying what a recovery copy lacks of the workbook, one thing
/// a line. There is none for a copy that lacks nothing.
fn lacks_path(copy: &Path) -> PathBuf {
    copy.with_extension("lacks")
}

/// The sidecar saying which state of the original file the changes in a
/// recovery copy were made to: somebody may write that file before the
/// changes are opened again.
fn seen_path(copy: &Path) -> PathBuf {
    copy.with_extension("seen")
}

fn note_seen(copy: &Path, seen: Option<Stamp>) {
    let path = seen_path(copy);
    let _ = match seen {
        Some(seen) => std::fs::write(path, seen.to_line()),
        None => std::fs::remove_file(path),
    };
}

/// The state of the original file [`note_seen`] wrote down for `copy`.
pub(super) fn seen_of(copy: &Path) -> Option<Stamp> {
    Stamp::from_line(&std::fs::read_to_string(seen_path(copy)).ok()?)
}

/// Most things a copy lacks that are written down.
const MOST_LACKS: usize = 100;

/// What a copy lacks when the file the workbook came from could not be
/// written into it.
const THE_REST: &str = "whatever the workbook's file holds that zcel does not show, such as macros";

/// Writes down what `copy` lacks, or that it lacks nothing. Of an encrypted
/// workbook not even its parts are named.
fn note_lacks(copy: &Path, lacks: &[String], encrypted: bool) {
    let path = lacks_path(copy);
    if lacks.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let text = if encrypted && lacks != [THE_REST] {
        "what could not be read in the workbook's file, which is damaged".to_owned()
    } else {
        let line = |l: &String| l.replace(char::is_control, " ");
        let lines: Vec<String> = lacks.iter().take(MOST_LACKS).map(line).collect();
        lines.join("\n")
    };
    let _ = std::fs::write(path, text);
}

/// What `copy` lacks, as [`note_lacks`] wrote it.
fn lacks_of(copy: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(lacks_path(copy)).unwrap_or_default();
    let lines = text.lines().filter(|l| !l.is_empty());
    lines.take(MOST_LACKS).map(str::to_owned).collect()
}

/// Recovery copies left behind, oldest first.
fn pending() -> Vec<Recovered> {
    recovery_dir().map_or_else(Vec::new, |dir| pending_in(&dir))
}

fn pending_in(dir: &Path) -> Vec<Recovered> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, Recovered)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "xlsm" || x == "xlsx"))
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
    // Of the copies of one window, an `.xlsx` of a version before and an
    // `.xlsm`, the last written is the one to open.
    let mut seen = std::collections::HashSet::new();
    let mut last: Vec<Recovered> = (found.into_iter().rev())
        .map(|(_, r)| r)
        .filter(|r| seen.insert(r.copy.with_extension("")))
        .collect();
    last.reverse();
    last
}

/// Removes a recovery copy and its sidecars, and the copy a version before
/// wrote for the same window.
fn remove(copy: &Path) {
    let _ = std::fs::remove_file(copy);
    let _ = std::fs::remove_file(copy.with_extension("xlsx"));
    let _ = std::fs::remove_file(meta_path(copy));
    let _ = std::fs::remove_file(lacks_path(copy));
    let _ = std::fs::remove_file(seen_path(copy));
}

/// A window's unsaved changes as it last drew them, for a crash to
/// write (see [`guard_against_crashes`]).
pub(super) struct AtRisk {
    revision: u64,
    book: Book,
    sheet: SheetId,
    source: Option<Source>,
    /// That file as the window read or saved it last.
    seen: Option<Stamp>,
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
/// or an image in JPEG XR is read passes, which `zcel_io` catches. The
/// book kept is the one last drawn: a change made by the command that
/// panicked is not in it. Nothing is written with AutoRecover off, nor
/// when the panic came while the books were being kept. What happened goes to `crash.log` beside the copies.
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

/// Makes the file for `book` at `path` over what its recovery copy at `copy`
/// holds, as when the file it came from is gone, with what the copy lacks.
pub(super) fn prepare_over(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    copy: &Path,
    options: SaveOptions,
) -> Option<(zcel_io::Prepared, Vec<String>)> {
    let before = Source::Package(std::sync::Arc::new(std::fs::read(copy).ok()?));
    let made = prepare(book, sheet, path, Some(&before), options).ok()?;
    (!made.without_source()).then(|| (made, lacks_of(copy)))
}

/// Writes a recovery copy, under the password of a workbook that has one:
/// what is encrypted is nowhere on the disk as plain cells. When the file
/// the workbook came from opens with none of its passwords, the copy holds
/// what the book does and leaves the rest to the file, which a save asks
/// for. When the file is gone, cannot be read or is no workbook any more, the
/// copy there is already stands in for it, and when neither can be written
/// into, the book is kept all the same. What the copy lacks is noted beside
/// it.
fn write_copy(
    book: &Book,
    sheet: SheetId,
    copy: &Path,
    source: Option<&Source>,
    options: SaveOptions,
) {
    use zcel_io::Error;
    let encrypted = options.password.is_some();
    let made = prepare(book, sheet, copy, source, options.clone());
    let mut lacks = Vec::new();
    // A file that is there is asked for its password when it is saved.
    let asked = matches!(made, Err(Error::Encrypted | Error::WrongPassword))
        && matches!(source, Some(Source::File(_)));
    let made = made.ok().filter(|file| !file.without_source());
    let made = made.or_else(|| {
        let (made, before) = prepare_over(book, sheet, copy, copy, options.clone())?;
        lacks = before;
        Some(made)
    });
    let file = match made {
        Some(file) => {
            for lost in file.damaged() {
                if !lacks.contains(lost) {
                    lacks.push(lost.clone());
                }
            }
            Ok(file)
        }
        None => {
            lacks = match asked {
                true => Vec::new(),
                false => vec![THE_REST.to_owned()],
            };
            zcel_io::prepare_from(book, sheet, copy, &[], options)
        }
    };
    let Ok(file) = file else { return };
    note_lacks(copy, &lacks, encrypted);
    // The copy of a version before has served once there is this one.
    let older = copy.with_extension("xlsx");
    if file.write(copy).is_ok() && older != copy {
        let _ = std::fs::remove_file(older);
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
        note_seen(&w.copy, w.seen);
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
        recovery_dir().map(|d| d.join(format!("{:016x}.xlsm", self.recovery_id)))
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
        let seen = self.file_seen;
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
                note_seen(&copy, seen);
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
        let Some(copy) = self.recovery_path().filter(|copy| {
            // One may be on its way, or be there from an earlier launch, in
            // which a version before may have written it.
            ordered(self.recovery_id).is_some()
                || copy.exists()
                || copy.with_extension("xlsx").exists()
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
                seen: self.file_seen,
                copy,
                options: self.keys.recovery_options(),
            },
        );
    }

    /// What a restored window shows about where its changes came from, with
    /// what its `copy` lacks and what reading that found.
    pub(super) fn recovered_notice(
        original: Option<&Path>,
        copy: &Path,
        report: &zcel_io::LoadReport,
    ) -> Notice {
        let mut text = match original {
            Some(p) => format!(
                "Recovered unsaved changes to {}. Save to keep them, or close without saving to discard them.",
                super::document::file_name(p)
            ),
            None => "Recovered an unsaved workbook. Save to keep it, or close without saving to discard it.".to_owned(),
        };
        let lacks = lacks_of(copy);
        if !lacks.is_empty() {
            const NAMED: usize = 3;
            let mut list = lacks[..lacks.len().min(NAMED)].join("; ");
            if lacks.len() > NAMED {
                list += &format!("; and {} more", lacks.len() - NAMED);
            }
            text += &format!(" The recovery copy is without this: {list}.");
            if original.is_some_and(Path::exists) {
                text += " The file has it still, until you save over it.";
            }
        }
        if let Some(found) = report.summary() {
            text += &format!(" {found}");
        }
        Notice::warning(text)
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
            if (self.recovery_path())
                .is_some_and(|own| own == copy || own.with_extension("xlsx") == copy)
            {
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
        let dir = crate::test_folder::Folder::new("crash");
        let mut book = Book::new();
        let sheet = book.first_visible_sheet();
        book.set_input(sheet, zcel_core::CellRef::new(0, 0), "kept")
            .unwrap();
        // Its folder is made when the first copy is.
        let copy = dir.join("recovery").join("0000000000000001.xlsx");
        let source = PathBuf::from(r"C:\books\Budget.xlsx");
        let at_risk = AtRisk {
            revision: 1,
            book,
            sheet,
            source: Some(Source::File(source.clone())),
            seen: None,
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
        let dir = crate::test_folder::Folder::new("recover");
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
    }

    /// A file of the ones `zcel_io` is tested with.
    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures")
            .join(name)
    }

    fn password(text: &str) -> Option<zcel_io::Password> {
        zcel_io::Password::new(text.to_owned())
    }

    /// Opens `copy` as a copy of `original`'s changes in a new window.
    fn recover(
        cx: &mut gpui::TestAppContext,
        copy: &Path,
        original: Option<&Path>,
    ) -> (gpui::Entity<Workbook>, gpui::VisualTestContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.restoring = Some((original.map(Path::to_path_buf), copy.to_path_buf()));
            wb.load_in_place(copy.to_path_buf(), window, cx);
        });
        vcx.run_until_parked();
        let vcx = vcx.clone();
        (wb, vcx)
    }

    fn notice(wb: &gpui::Entity<Workbook>, cx: &mut gpui::VisualTestContext) -> String {
        wb.read_with(cx, |wb, _| wb.notice.as_ref().unwrap().text.to_string())
    }

    /// Types into the window, writes the copy and gives where it is.
    fn change(wb: &gpui::Entity<Workbook>, cx: &mut gpui::VisualTestContext) -> PathBuf {
        let copy = wb.update(cx, |wb, cx| {
            wb.apply(cx, |s| {
                s.type_text("changed");
                s.commit();
            });
            wb.autosave_now(cx);
            wb.recovery_path().unwrap()
        });
        cx.run_until_parked();
        assert!(copy.exists());
        copy
    }

    /// The macros of a template are in no file but the copy.
    #[gpui::test]
    fn a_workbook_from_a_macro_template_is_recovered_with_its_macros(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = crate::test_folder::Folder::new("recover-macros");
        let (template, saved) = (dir.join("Budget.xltm"), dir.join("Saved.xlsm"));
        let from = fixture("corpus/macros.xlsm");
        let book = zcel_io::load(&from).unwrap().book;
        zcel_io::save_as(&book, book.first_sheet(), &template, Some(&from)).unwrap();

        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.from_template = true;
            wb.load_in_place(template.clone(), window, cx);
        });
        vcx.run_until_parked();
        let copy = change(&wb, vcx);
        assert!(zcel_io::file_has_macros(&copy, None));
        assert!(!lacks_path(&copy).exists());
        std::fs::remove_file(&template).unwrap();

        // Recovered twice, as after a second crash.
        for _ in 0..2 {
            let (wb, mut vcx) = recover(cx, &copy, None);
            wb.read_with(&vcx, |wb, _| assert!(wb.has_macros()));
            assert_eq!(change(&wb, &mut vcx), copy);
            assert!(zcel_io::file_has_macros(&copy, None));
        }

        // Under a password the copy is as closed as any, macros and all.
        let (wb, mut vcx) = recover(cx, &copy, None);
        wb.update(&mut vcx, |wb, cx| {
            wb.set_password(password("zcel-test-1"), cx).unwrap();
        });
        vcx.run_until_parked();
        assert!(matches!(
            zcel_io::load(&copy),
            Err(zcel_io::Error::Encrypted)
        ));
        assert!(!zcel_io::file_has_macros(&copy, None));
        let key = password("zcel-test-1");
        assert!(zcel_io::file_has_macros(&copy, key.as_ref()));

        let to = saved.clone();
        wb.update_in(&mut vcx, |wb, window, cx| {
            wb.save_to(to, window, cx).detach()
        });
        vcx.run_until_parked();
        assert!(zcel_io::file_has_macros(&saved, key.as_ref()));
        assert!(!copy.exists() && !meta_path(&copy).exists());
    }

    /// The file a workbook came from may be gone when it is recovered, or
    /// before: what it held is in the copy, and goes into the file again.
    #[gpui::test]
    fn a_recovered_workbook_whose_file_is_gone_saves_what_the_copy_holds(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = crate::test_folder::Folder::new("recover-gone");
        let file = dir.join("Book.xlsm");
        std::fs::copy(fixture("corpus/macros.xlsm"), &file).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let from = file.clone();
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
        vcx.run_until_parked();
        let copy = change(&wb, vcx);
        std::fs::remove_file(&file).unwrap();
        // The next copy is made over the one before.
        assert_eq!(change(&wb, vcx), copy);
        assert!(zcel_io::file_has_macros(&copy, None));
        assert!(!lacks_path(&copy).exists());

        let (wb, mut vcx) = recover(cx, &copy, Some(&file));
        wb.read_with(&vcx, |wb, _| {
            assert_eq!(wb.path.as_ref(), Some(&file));
            assert!(wb.has_macros());
        });
        wb.update_in(&mut vcx, |wb, window, cx| {
            wb.save(false, window, cx).detach()
        });
        vcx.run_until_parked();
        assert!(zcel_io::file_has_macros(&file, None));
        // From here on the file is what counts again.
        wb.read_with(&vcx, |wb, _| {
            assert!(matches!(wb.save_source(), Some(Source::File(_))));
        });
    }

    /// `corpus/values.xlsx` with its first sheet cut short.
    fn damaged_file(to: &Path) {
        use std::io::{Read, Write};
        let file = std::fs::File::open(fixture("corpus/values.xlsx")).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if name == "xl/worksheets/sheet1.xml" {
                bytes.truncate(bytes.len() / 2);
            }
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(&bytes).unwrap();
        }
        out.finish().unwrap();
    }

    #[gpui::test]
    fn recovery_says_what_the_copy_of_a_damaged_file_lacks(cx: &mut gpui::TestAppContext) {
        let dir = crate::test_folder::Folder::new("recover-damaged");
        let file = dir.join("Book.xlsx");
        damaged_file(&file);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let from = file.clone();
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
        vcx.run_until_parked();
        let copy = change(&wb, vcx);
        assert_eq!(
            lacks_of(&copy),
            ["what could not be read in xl/worksheets/sheet1.xml, which is damaged"]
        );
        let (restored, mut rcx) = recover(cx, &copy, Some(&file));
        let said = notice(&restored, &mut rcx);
        assert!(
            said.ends_with(
                " The recovery copy is without this: what could not be read in \
                 xl/worksheets/sheet1.xml, which is damaged. The file has it still, until you \
                 save over it."
            ),
            "{said}"
        );
        // Not even that much is written of an encrypted one.
        restored.update(&mut rcx, |wb, cx| {
            wb.set_password(password("zcel-test-1"), cx).unwrap();
        });
        rcx.run_until_parked();
        let lacks = lacks_of(&copy);
        assert_eq!(lacks.len(), 1);
        assert!(!lacks[0].contains("sheet1"), "{lacks:?}");
        restored.update(&mut rcx, |wb, _| wb.clear_recovery());
        assert!(!lacks_path(&copy).exists() && !copy.exists());
    }

    /// What the workbook came from can no longer be written into: the cells
    /// are kept all the same, and the rest is said to be missing.
    #[test]
    fn a_copy_is_written_when_the_file_cannot_be_carried_over() {
        let dir = crate::test_folder::Folder::new("recover-rest");
        let copy = dir.join("0000000000000001.xlsm");
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, zcel_core::CellRef::new(0, 0), "kept")
            .unwrap();
        book.set_file_sheet_id(sheet, Some(1));
        // The start of a package and no more.
        let bytes = b"PK\x03\x04 and the rest is gone".to_vec();
        let source = Source::Package(std::sync::Arc::new(bytes));
        for source in [Some(&source), None] {
            let _ = std::fs::remove_file(&copy);
            write_copy(&book, sheet, &copy, source, SaveOptions::default());
            let read = zcel_io::load(&copy).unwrap().book;
            let first = read.display(read.first_sheet(), zcel_core::CellRef::new(0, 0));
            assert_eq!(first.as_deref(), Some("kept"));
            assert_eq!(lacks_of(&copy), [THE_REST]);
        }
        // A copy that lacks nothing says nothing of the one before.
        book.set_file_sheet_id(sheet, None);
        write_copy(&book, sheet, &copy, None, SaveOptions::default());
        assert!(!lacks_path(&copy).exists());
    }

    /// Copies of versions before are found too, and the last written of a
    /// window's two is the one opened.
    #[test]
    fn copies_of_both_kinds_are_found() {
        let dir = crate::test_folder::Folder::new("recover-pending");
        let at = |name: &str, seconds: u64| {
            let path = dir.join(name);
            let file = std::fs::File::create(&path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds))
                .unwrap();
            path
        };
        let old = at("0000000000000001.xlsx", 1);
        at("0000000000000002.xlsx", 2);
        let new = at("0000000000000002.xlsm", 3);
        let last = at("0000000000000003.xlsx", 5);
        at("0000000000000003.xlsm", 4);
        at("crash.log", 6);
        std::fs::write(meta_path(&old), "C:\\books\\Old.xlsx").unwrap();
        let found = pending_in(&dir);
        let copies: Vec<&PathBuf> = found.iter().map(|r| &r.copy).collect();
        assert_eq!(copies, [&old, &new, &last]);
        assert_eq!(
            found[0].original.as_deref(),
            Some(Path::new("C:\\books\\Old.xlsx"))
        );
        remove(&new);
        assert_eq!(pending_in(&dir).len(), 2);
    }

    /// A launch after a crash has ordered no copy yet, and the one it found
    /// is as open as it was: a password closes that one too.
    #[gpui::test]
    fn a_password_closes_the_copy_an_earlier_launch_left(cx: &mut gpui::TestAppContext) {
        let window = changed(cx);
        let copy = window
            .update(cx, |wb, _, cx| {
                wb.autosave_now(cx);
                wb.recovery_path().unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        let id = window.update(cx, |wb, _, _| wb.recovery_id).unwrap();
        ORDERS.lock().unwrap().remove(&id);
        let (wb, mut vcx) = recover(cx, &copy, None);
        wb.update(&mut vcx, |wb, cx| {
            wb.set_password(password("zcel-test-1"), cx).unwrap();
        });
        vcx.run_until_parked();
        assert!(matches!(
            zcel_io::load(&copy),
            Err(zcel_io::Error::Encrypted)
        ));
        wb.update(&mut vcx, |wb, _| wb.clear_recovery());
    }

    /// Reading the file again gives the changes up, and the copy with them.
    #[gpui::test]
    fn changes_given_up_by_reloading_are_not_recovered(cx: &mut gpui::TestAppContext) {
        let dir = crate::test_folder::Folder::new("recover-reload");
        let file = dir.join("Book.xlsx");
        std::fs::copy(fixture("corpus/values.xlsx"), &file).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let from = file.clone();
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
        vcx.run_until_parked();
        let copy = change(&wb, vcx);
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(file, window, cx));
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert!(!wb.is_dirty()));
        assert!(!copy.exists() && !meta_path(&copy).exists());
        // What is changed after that is in a copy again.
        assert_eq!(change(&wb, vcx), copy);
        wb.update(vcx, |wb, _| wb.clear_recovery());
    }

    /// A file cut short, or one that is there and cannot be read, has less
    /// than the copy made from it before, which stays as good as it was.
    #[test]
    fn a_copy_is_not_written_over_by_one_that_holds_less() {
        let dir = crate::test_folder::Folder::new("recover-less");
        let (file, copy) = (dir.join("Book.xlsm"), dir.join("0000000000000001.xlsm"));
        std::fs::copy(fixture("corpus/macros.xlsm"), &file).unwrap();
        let mut book = zcel_io::load(&file).unwrap().book;
        let sheet = book.first_sheet();
        let source = Source::File(file.clone());
        let write = |book: &Book| {
            write_copy(book, sheet, &copy, Some(&source), SaveOptions::default());
            assert!(zcel_io::file_has_macros(&copy, None));
            assert!(lacks_of(&copy).is_empty(), "{:?}", lacks_of(&copy));
            let read = zcel_io::load(&copy).unwrap().book;
            let first = zcel_core::CellRef::new(0, 0);
            assert_eq!(
                read.display(read.first_sheet(), first),
                book.display(sheet, first)
            );
        };
        write(&book);
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
        for text in ["one", "two"] {
            book.set_input(sheet, zcel_core::CellRef::new(0, 0), text)
                .unwrap();
            write(&book);
        }
        // A folder of the name is there, and reads no more than a file that
        // another program holds.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        book.set_input(sheet, zcel_core::CellRef::new(0, 0), "three")
            .unwrap();
        write(&book);
    }

    /// A copy made without the workbook's file, which was away, and the next
    /// made over it: each sheet keeps its own notes, whatever the order the
    /// file numbered the sheets in.
    #[test]
    fn copies_made_over_one_another_keep_each_sheets_notes() {
        let dir = crate::test_folder::Folder::new("recover-notes");
        let (file, copy) = (dir.join("Book.xlsx"), dir.join("0000000000000001.xlsm"));
        let from = fixture("excel-oracle/direction.xlsx");
        let mut book = zcel_io::load(&from).unwrap().book;
        let at = zcel_core::CellRef::new(0, 0);
        for sheet in book.sheet_ids() {
            let text = format!("note of {}", book.sheet_name(sheet));
            book.set_note(sheet, at, Some(zcel_core::Note::new(text, None::<&str>)));
        }
        zcel_io::save_as(&book, book.first_sheet(), &file, Some(&from)).unwrap();
        let book = zcel_io::load(&file).unwrap().book;
        std::fs::remove_file(&file).unwrap();
        let source = Source::File(file);
        for _ in 0..3 {
            let options = SaveOptions::default();
            write_copy(&book, book.first_sheet(), &copy, Some(&source), options);
            let read = zcel_io::load(&copy).unwrap().book;
            assert_eq!(read.sheet_count(), 3);
            for sheet in read.sheet_ids() {
                let note = read.notes(sheet).and_then(|n| n.get(&at)).unwrap();
                let own = format!("note of {}", read.sheet_name(sheet));
                assert_eq!(note.text, own);
            }
            assert_eq!(lacks_of(&copy)[0], THE_REST);
        }
    }
}
