//! Reading the workbooks links lead to (`workbook_links.rs`): one after
//! the other, off the UI thread, and none on another computer before the
//! person has said yes to that computer by name.
//!
//! On Windows merely opening `\\name\share\x.xlsx` signs the person in to
//! `name`, which learns who they are and gets what their password can be
//! guessed from, and the path was written by whoever made the workbook.
//! A drive's letter can stand for such a folder too, which Windows tells
//! without connecting. So a path is looked at as text first
//! (`zcel_io::links::reach`), then at what its drive is, and
//! every read of a link, and Open workbook, comes through here.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::{App, Context, PromptLevel, Task, Window};
use zcel_core::Book;
use zcel_core::formula::book_file_name;
use zcel_io::links::{IsDisk, Reach, drive_of, is_own_disk, reach, rooted};

use super::Workbook;
use super::document::{Notice, same_file};
use super::workbook_links::{Status, link_path, other_windows, same_text};

/// How long a source may take before the window says that it is read.
const SLOW: Duration = Duration::from_secs(1);

/// The links to read, and what the person said about where they lead.
/// Another workbook opened in the window starts anew.
#[derive(Default)]
pub(super) struct Sources {
    next: VecDeque<Wanted>,
    reading: Option<Reading>,
    /// The question about another computer on screen.
    asking: Option<Arc<()>>,
    /// The computers the person said yes to, and drives that are theirs
    /// (`z:`), without capitals.
    agreed: BTreeSet<String>,
    pub(super) disks: Disks,
}

/// Tells this computer's disks from the drives that are another one's.
pub(super) struct Disks(pub(super) IsDisk);

impl Default for Disks {
    fn default() -> Self {
        Self(is_own_disk)
    }
}

#[derive(Clone)]
struct Wanted {
    /// The link's path, which it goes by.
    link: String,
    /// Where to look: that path, or the other the file gives, with the
    /// drive it is on.
    place: String,
    /// Why it could not be read at the first of them.
    failed: Option<String>,
}

struct Reading {
    link: String,
    stop: Arc<AtomicBool>,
    slow: bool,
    _task: Task<()>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Sources {
    /// The link being read, once that takes long.
    pub(super) fn slow(&self) -> Option<&str> {
        let reading = self.reading.as_ref().filter(|r| r.slow)?;
        Some(book_file_name(&reading.link))
    }

    pub(super) fn is_reading(&self) -> bool {
        self.reading.is_some() || !self.next.is_empty()
    }

    fn wants(&self, link: &str) -> bool {
        self.next.iter().any(|w| w.link == link)
            || self.reading.as_ref().is_some_and(|r| r.link == link)
    }
}

/// What was found where a link leads.
enum Found {
    /// The file a window has open.
    Open(PathBuf),
    Read(Box<Book>),
}

#[cfg(test)]
pub(super) static TOUCHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Looks for the workbook at `place` on the disk, which the person asked
/// for: among the files `open` in windows, by whatever name, and else reads
/// it.
fn find(place: &str, open: &[PathBuf], stop: &AtomicBool) -> Result<Found, String> {
    #[cfg(test)]
    TOUCHED.lock().unwrap().push(place.to_owned());
    let path = Path::new(place);
    let gone = || "The file may have been moved, renamed or deleted.".to_owned();
    if reach(place) == Reach::Here
        && let Some(host) = zcel_io::links::led_away(path, is_own_disk)
    {
        let host = if host.is_empty() {
            "another computer".to_owned()
        } else {
            format!("another computer, {}", shown(&host))
        };
        return Err(format!(
            "A link on the disk leads to {host}. If you trust it, open the workbook, then \
             refresh the link."
        ));
    }
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(gone());
    }
    if let Some(theirs) = open.iter().find(|theirs| same_file(theirs, path)) {
        return Ok(Found::Open(theirs.clone()));
    }
    match zcel_io::load_source(path, stop) {
        Ok(loaded) => Ok(Found::Read(Box::new(loaded.book))),
        Err(zcel_io::Error::Encrypted | zcel_io::Error::WrongPassword) => {
            Err("The file has a password. Open it, then refresh the link.".to_owned())
        }
        Err(zcel_io::Error::Io(_)) => Err(gone()),
        Err(e) => Err(e.to_string()),
    }
}

/// Text of a file's making as a question shows it: with nothing in it that
/// turns the writing round or cannot be seen, and not without end.
fn shown(text: &str) -> String {
    let hides = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{feff}'
                | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
    };
    let mut out: String = text
        .chars()
        .take(300)
        .map(|c| {
            if hides(c) {
                char::REPLACEMENT_CHARACTER
            } else {
                c
            }
        })
        .collect();
    if text.chars().nth(300).is_some() {
        out.push('\u{2026}');
    }
    out
}

/// Why a path is not looked at at all.
fn refusal(place: &str) -> Option<&'static str> {
    match reach(place) {
        Reach::Here | Reach::Computer(_) => None,
        Reach::Web => Some("zcel can\u{2019}t read workbooks on the web."),
        Reach::Unknown => Some("It is not known which folder the file is in."),
        Reach::Nowhere => Some("No workbook can be at the place the link gives."),
    }
}

impl Workbook {
    /// Reads the links to the workbooks at `paths` again: from their
    /// windows where they are open, and else from their files.
    pub(super) fn read_links(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.links_ui.waiting = false;
        for path in paths {
            if !self.links_ui.sources.wants(&path) {
                self.links_ui.status.insert(path.clone(), Status::Reading);
                self.links_ui.sources.next.push_back(Wanted {
                    place: rooted(&path).into_owned(),
                    link: path,
                    failed: None,
                });
            }
        }
        self.read_next_link(window, cx);
        cx.notify();
    }

    fn read_next_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        loop {
            let sources = &mut self.links_ui.sources;
            if sources.reading.is_some() || sources.asking.is_some() {
                return;
            }
            let Some(next) = sources.next.front().cloned() else {
                return;
            };
            if let Some(book) = open_as(cx, |path| same_text(&link_path(path), &next.place)) {
                self.links_ui.sources.next.pop_front();
                self.link_read(&next.link, Ok(&book), cx);
                continue;
            }
            if let Some(why) = refusal(&next.place) {
                self.links_ui.sources.next.pop_front();
                let why = next.failed.unwrap_or_else(|| why.to_owned());
                self.link_read(&next.link, Err(why), cx);
                continue;
            }
            if let Some(host) = self.unagreed(&next.place) {
                self.ask_about_links(host, next.place, window, cx);
                return;
            }
            self.links_ui.sources.next.pop_front();
            self.read_link_from(next, window, cx);
        }
    }

    /// The computer `place` is on, if on another: its name, or the drive
    /// (`Z:`) it is mapped to. The drive the workbook itself was opened
    /// from is not asked about.
    fn elsewhere(&self, place: &str) -> Option<String> {
        match reach(place) {
            Reach::Computer(host) => Some(host),
            Reach::Here => {
                let own = self.path.as_ref();
                let own = own.and_then(|p| drive_of(&p.to_string_lossy()));
                let drive = drive_of(place).filter(|d| own != Some(*d))?;
                (!(self.links_ui.sources.disks.0)(drive)).then(|| format!("{drive}:"))
            }
            _ => None,
        }
    }

    /// That computer, if the person has not said yes to it.
    fn unagreed(&self, place: &str) -> Option<String> {
        let host = self.elsewhere(place)?;
        let agreed = &self.links_ui.sources.agreed;
        (!agreed.contains(&host.to_lowercase())).then_some(host)
    }

    fn read_link_from(&mut self, wanted: Wanted, window: &mut Window, cx: &mut Context<Self>) {
        let open: Vec<PathBuf> = other_windows(cx)
            .filter_map(|handle| {
                let wb = handle.read(cx).ok()?;
                wb.path.clone().filter(|_| wb.loading.is_none())
            })
            .collect();
        let stop = Arc::new(AtomicBool::new(false));
        let read = cx.background_executor().spawn({
            let (place, stop) = (wanted.place.clone(), stop.clone());
            async move { find(&place, &open, &stop) }
        });
        cx.spawn_in(window, {
            let (timer, stop) = (cx.background_executor().clone(), stop.clone());
            async move |this, cx| {
                timer.timer(SLOW).await;
                let _ = this.update(cx, |wb, cx| {
                    if let Some(reading) = &mut wb.links_ui.sources.reading
                        && Arc::ptr_eq(&reading.stop, &stop)
                    {
                        reading.slow = true;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        let link = wanted.link.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = read.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                // The task this runs in outlives the reading: it is
                // dropped when it has gone on.
                let done = wb.links_ui.sources.reading.take();
                wb.link_found(wanted, found, cx);
                wb.read_next_link(window, cx);
                cx.notify();
                window.defer(cx, move |_, _| drop(done));
            });
        });
        self.links_ui.sources.reading = Some(Reading {
            link,
            stop,
            slow: false,
            _task: task,
        });
    }

    fn link_found(&mut self, wanted: Wanted, found: Result<Found, String>, cx: &mut Context<Self>) {
        let source = match found {
            Ok(Found::Read(book)) => Ok(*book),
            Ok(Found::Open(theirs)) => open_as(cx, |path| path == theirs)
                .ok_or_else(|| "The workbook was closed. Refresh the link again.".to_owned()),
            Err(why) => Err(why),
        };
        let link = &wanted.link;
        match source {
            Ok(book) => self.link_read(link, Ok(&book), cx),
            Err(why) if wanted.failed.is_some() => self.link_read(link, Err(why), cx),
            Err(why) => {
                // It may be at the other place the file gives, which is
                // asked about like any other.
                let links = self.state.book.external_books().iter();
                let other = links
                    .filter(|b| same_text(&b.path, link))
                    .find_map(|b| b.alternate.clone());
                match other {
                    Some(place) => self.links_ui.sources.next.push_front(Wanted {
                        link: link.clone(),
                        place: rooted(&place).into_owned(),
                        failed: Some(why),
                    }),
                    None => self.link_read(link, Err(why), cx),
                }
            }
        }
    }

    /// Asks whether `host`, another computer the links lead to, may be
    /// connected to, and goes on reading if so.
    fn ask_about_links(
        &mut self,
        host: String,
        place: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_prompt() {
            // The message bar asks again, when no other question is up.
            self.stop_links(cx);
            self.links_ui.waiting = true;
            return;
        }
        let asking = Arc::new(());
        self.links_ui.sources.asking = Some(asking.clone());
        let answer = ask_about(&host, &place, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let yes = answer.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                // Of the workbook it was asked about, and not of one opened
                // here since.
                let asked = &wb.links_ui.sources.asking;
                if !asked.as_ref().is_some_and(|a| Arc::ptr_eq(a, &asking)) {
                    return;
                }
                wb.links_ui.sources.asking = None;
                if yes {
                    let host = host.to_lowercase();
                    wb.links_ui.sources.agreed.insert(host);
                } else {
                    wb.leave_links_on(&host, cx);
                }
                wb.read_next_link(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The links waiting that lead to `host` are not read.
    fn leave_links_on(&mut self, host: &str, cx: &mut Context<Self>) {
        let next = std::mem::take(&mut self.links_ui.sources.next);
        let leads = |w: &Wanted| {
            let theirs = self.elsewhere(&w.place);
            theirs.is_some_and(|theirs| theirs.to_lowercase() == host.to_lowercase())
        };
        let (left, rest): (VecDeque<Wanted>, _) = next.into_iter().partition(leads);
        self.links_ui.sources.next = rest;
        for wanted in left {
            let status = match wanted.failed {
                Some(why) => Status::Failed(why),
                None => Status::Failed(format!(
                    "Not refreshed: you chose not to connect to {}.",
                    called(host)
                )),
            };
            self.links_ui.status.insert(wanted.link, status);
        }
        cx.notify();
    }

    /// Stops reading links; what was not read stays as it is.
    pub(super) fn stop_links(&mut self, cx: &mut Context<Self>) {
        let sources = &mut self.links_ui.sources;
        sources.next.clear();
        sources.reading = None;
        sources.asking = None;
        self.links_ui.status.retain(|_, s| *s != Status::Reading);
        cx.notify();
    }

    fn link_read(&mut self, path: &str, source: Result<&Book, String>, cx: &mut Context<Self>) {
        let status = match source {
            Ok(book) => {
                self.state.refresh_link(path, book);
                self.sync_siblings(cx);
                Status::Refreshed
            }
            Err(why) => {
                let name = book_file_name(path);
                self.notice = Some(Notice::error(format!("Couldn\u{2019}t read {name}. {why}")));
                Status::Failed(why)
            }
        };
        self.links_ui.status.insert(path.to_owned(), status);
        cx.notify();
    }

    /// Open workbook: opens a link's source in a window of its own.
    pub(super) fn open_link(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = refusal(&path) {
            self.notice = Some(Notice::error(format!(
                "Couldn\u{2019}t open {}. {why}",
                book_file_name(&path)
            )));
            cx.notify();
            return;
        }
        let path = rooted(&path).into_owned();
        let Some(host) = self.unagreed(&path) else {
            self.open_path(PathBuf::from(path), window, cx);
            return;
        };
        if window.has_active_prompt() {
            return;
        }
        let answer = ask_about(&host, &path, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await {
                let _ = this.update_in(cx, |wb, window, cx| {
                    wb.open_path(PathBuf::from(path), window, cx);
                });
            }
        })
        .detach();
    }

    /// Reads the workbook the person chose for a link's source.
    pub(super) fn read_chosen(&self, path: &str, cx: &App) -> Task<Result<Book, String>> {
        if let Some(book) = open_as(cx, |theirs| {
            same_text(&link_path(theirs), path) || same_file(theirs, Path::new(path))
        }) {
            return Task::ready(Ok(book));
        }
        let path = path.to_owned();
        cx.background_executor().spawn(async move {
            if let Some(why) = refusal(&path) {
                return Err(why.to_owned());
            }
            match find(&path, &[], &AtomicBool::new(false))? {
                Found::Read(book) => Ok(*book),
                Found::Open(_) => unreachable!("no window was named"),
            }
        })
    }
}

/// The book of the window whose file `is` the one wanted.
fn open_as(cx: &App, is: impl Fn(&Path) -> bool) -> Option<Book> {
    other_windows(cx).find_map(|handle| {
        let wb = handle.read(cx).ok()?;
        let theirs = wb.path.as_deref().filter(|_| wb.loading.is_none())?;
        is(theirs).then(|| wb.state.book.clone())
    })
}

/// `host` in a sentence: a computer's name, or a drive that is another's.
fn called(host: &str) -> String {
    if host.ends_with(':') {
        format!("drive {host}")
    } else {
        shown(host)
    }
}

/// Asks whether to connect to `host` for what is at `place`.
fn ask_about(
    host: &str,
    place: &str,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = bool> + use<> {
    let (question, them) = if host.ends_with(':') {
        (
            format!(
                "This link leads to drive {host}, a folder on another computer. Connect to it?"
            ),
            "that computer".to_owned(),
        )
    } else {
        let host = shown(host);
        (
            format!("This link leads to another computer, {host}. Connect to it?"),
            host,
        )
    };
    let answer = window.prompt(
        PromptLevel::Warning,
        &question,
        Some(&format!(
            "Connecting tells {them} who you are, and may send it your sign-in. Connect only if \
             you know that computer and trust it.\n\n{}",
            shown(place)
        )),
        &["Connect", "Don\u{2019}t Connect"],
        cx,
    );
    async move { answer.await == Ok(0) }
}
