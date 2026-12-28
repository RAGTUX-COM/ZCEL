//! Printers, on a system that lets zcel print by itself (Windows): which
//! there are, what one can do, and a print job from the pages zcel lays
//! out. Why the pages go to the printer as bitmaps is in
//! `docs/architecture.md`, "Printing on Windows".
//!
//! The system is behind two traits. [`Printers`] lists printers and starts
//! a job, and [`Job`] takes the pages. Which pages go out in which order,
//! what is asked of the driver, and what the person is told are here, above
//! the traits. Below them are `spooler.rs` and `gdi.rs`.
//!
//! No test prints. What starts a print job is not compiled for tests nor
//! for the build that pictures zcel, and [`Printers::of`] gives them the
//! printers made for them, or none.

use std::sync::Arc;

use gpui::{App, Global};
use zcel_core::print::{
    HeaderContext, JobPart, Orientation, PageLayout, PrintWhat, job_page, layout_page, paper_size,
    part_context, print_job,
};
use zcel_core::{Book, SheetId};
use zcel_io::FontBook;
use zcel_io::raster::{Device, Tile, page_tiles};

#[cfg(windows)]
#[cfg_attr(any(test, feature = "shots"), allow(dead_code))]
mod gdi;
#[cfg(all(windows, not(any(test, feature = "shots"))))]
mod spooler;

/// A printer of the system's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Printer {
    pub name: String,
    pub is_default: bool,
    pub state: State,
}

/// How a printer is, as the system has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Ready,
    Offline,
    Paused,
    Leaving,
    PaperJam,
    PaperOut,
    DoorOpen,
    NoToner,
    NeedsAttention,
}

impl State {
    /// The state of a printer by the numbers Windows keeps of it
    /// (`PRINTER_INFO_2`), the one that keeps it from printing first.
    pub(super) fn of(status: u32, attributes: u32) -> Self {
        /// Set to work offline, by the person or by Windows.
        const WORK_OFFLINE: u32 = 0x400;
        const STATES: [(u32, State); 8] = [
            // Pending deletion.
            (0x4, State::Leaving),
            // Offline, not available, and the server of a shared one.
            (0x80 | 0x1000 | 0x200_0000, State::Offline),
            (0x1, State::Paused),
            (0x8, State::PaperJam),
            (0x10, State::PaperOut),
            (0x40_0000, State::DoorOpen),
            (0x4_0000, State::NoToner),
            // An error, trouble with the paper, somebody's hand wanted.
            (0x2 | 0x40 | 0x10_0000, State::NeedsAttention),
        ];
        if attributes & WORK_OFFLINE != 0 {
            return Self::Offline;
        }
        let found = STATES.iter().find(|(bits, _)| status & bits != 0);
        found.map_or(Self::Ready, |(_, state)| *state)
    }

    /// What the Print page says under the printer.
    pub(super) fn said(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Offline => "Offline: pages wait until it is back",
            Self::Paused => "Paused: pages wait until it goes on",
            Self::Leaving => "Being removed",
            Self::PaperJam => "Paper jam",
            Self::PaperOut => "Out of paper",
            Self::DoorOpen => "Door open",
            Self::NoToner => "Out of toner",
            Self::NeedsAttention => "Needs attention",
        }
    }
}

/// On which sides of the paper pages go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sides {
    #[default]
    One,
    /// On both, turned over as the pages of a book.
    LongEdge,
    /// On both, turned over as those of a calendar on a wall.
    ShortEdge,
}

impl Sides {
    pub(super) const ALL: [Self; 3] = [Self::One, Self::LongEdge, Self::ShortEdge];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::One => "Print One Sided",
            Self::LongEdge => "Both Sides, Flip on Long Edge",
            Self::ShortEdge => "Both Sides, Flip on Short Edge",
        }
    }
}

/// What a printer's driver says it can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Abilities {
    /// The most copies it makes itself.
    pub copies: u32,
    /// Whether it can make them one whole copy after another.
    pub collates: bool,
    pub two_sided: bool,
    /// The papers it takes, by the numbers files and Windows share; empty
    /// when it does not say.
    pub papers: Vec<u32>,
    /// The sides it prints on when it is not told.
    pub sides: Sides,
}

/// What a page asks of the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Asked {
    pub paper: u16,
    pub landscape: bool,
    /// Copies the driver makes.
    pub copies: u16,
    pub collated: bool,
    /// Nothing is said of sides to a printer with one.
    pub sides: Option<Sides>,
}

/// A driver's settings as Windows hands them round, a DEVMODE: a part all
/// have, and after it one of the driver's own, which is not touched. Kept
/// as words, which are aligned as the structure must be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mode(pub Vec<u32>);

impl Mode {
    // Where the fields are, in bytes. `gdi.rs` checks them against
    // Windows' own.
    pub(super) const FIELDS: usize = 72;
    pub(super) const ORIENTATION: usize = 76;
    pub(super) const PAPER: usize = 78;
    pub(super) const COPIES: usize = 86;
    pub(super) const DUPLEX: usize = 94;
    pub(super) const COLLATE: usize = 100;
    /// The size of the part all drivers have.
    pub(super) const SIZE: usize = 220;

    // Which of them are set, in the word at `FIELDS`.
    const HAS_ORIENTATION: u32 = 0x1;
    const HAS_PAPER: u32 = 0x2;
    const HAS_COPIES: u32 = 0x100;
    const HAS_DUPLEX: u32 = 0x1000;
    const HAS_COLLATE: u32 = 0x8000;
    /// A paper by its length, width or name, which would speak against the
    /// one by its number.
    const HAS_OTHER_PAPER: u32 = 0x4 | 0x8 | 0x1_0000;

    pub(super) fn get(&self, at: usize) -> u16 {
        let word = self.0.get(at / 4).copied().unwrap_or(0);
        (word >> (at % 4 * 8)) as u16
    }

    fn put(&mut self, at: usize, value: u16) {
        if let Some(word) = self.0.get_mut(at / 4) {
            let shift = at % 4 * 8;
            *word = *word & !(0xffff << shift) | u32::from(value) << shift;
        }
    }

    fn fields(&self) -> u32 {
        self.0.get(Self::FIELDS / 4).copied().unwrap_or(0)
    }

    /// Writes what a page asks for over the settings that are there.
    pub(super) fn ask(&mut self, asked: &Asked) {
        let mut set = Self::HAS_ORIENTATION | Self::HAS_PAPER | Self::HAS_COPIES;
        self.put(Self::ORIENTATION, if asked.landscape { 2 } else { 1 });
        self.put(Self::PAPER, asked.paper);
        self.put(Self::COPIES, asked.copies.max(1));
        set |= Self::HAS_COLLATE;
        self.put(Self::COLLATE, u16::from(asked.collated));
        if let Some(sides) = asked.sides {
            set |= Self::HAS_DUPLEX;
            self.put(
                Self::DUPLEX,
                match sides {
                    Sides::One => 1,
                    Sides::LongEdge => 2,
                    Sides::ShortEdge => 3,
                },
            );
        }
        if let Some(fields) = self.0.get_mut(Self::FIELDS / 4) {
            *fields = *fields & !Self::HAS_OTHER_PAPER | set;
        }
    }

    /// The sides the settings say.
    pub(super) fn sides(&self) -> Sides {
        if self.fields() & Self::HAS_DUPLEX == 0 {
            return Sides::One;
        }
        match self.get(Self::DUPLEX) {
            2 => Sides::LongEdge,
            3 => Sides::ShortEdge,
            _ => Sides::One,
        }
    }
}

/// Why nothing, or not all, was printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    /// The printer is not there any more.
    Gone,
    Refused,
    /// The person called it off in a dialog of the driver's, such as the
    /// one that asks for a file's name.
    Cancelled,
    /// Somebody deleted the job from the printer's queue.
    Deleted,
    /// Windows' service for printing does not run.
    NoSpooler,
    NoRoom,
    Other(String),
}

impl Failure {
    /// The failure behind an error number of Windows'.
    pub(super) fn of(code: u32) -> Self {
        match code {
            0 => Self::Other("Windows gave no reason.".to_owned()),
            5 => Self::Refused,
            63 => Self::Deleted,
            112 => Self::NoRoom,
            1223 => Self::Cancelled,
            1062 | 1722 | 1753 => Self::NoSpooler,
            1801 | 1905 | 3012 => Self::Gone,
            code => Self::Other(format!(
                "{}.",
                std::io::Error::from_raw_os_error(code as i32)
            )),
        }
    }

    /// What the person is told, and what they can do.
    pub(super) fn said(&self, printer: &str) -> String {
        match self {
            Self::Gone => format!(
                "Couldn't print: \u{201c}{printer}\u{201d} is no longer one of this computer's \
                 printers. Choose another in File > Print."
            ),
            Self::Refused => {
                format!("Couldn't print: Windows doesn't let you use \u{201c}{printer}\u{201d}.")
            }
            Self::Cancelled => "Printing was cancelled. Nothing was printed.".to_owned(),
            Self::Deleted => {
                format!("The pages were deleted from the queue of \u{201c}{printer}\u{201d}.")
            }
            Self::NoSpooler => {
                "Couldn't print: Windows' Print Spooler service is not running.".to_owned()
            }
            Self::NoRoom => {
                "Couldn't print: there is no room on the disk for the pages.".to_owned()
            }
            Self::Other(why) => format!("Couldn't print on \u{201c}{printer}\u{201d}: {why}"),
        }
    }
}

/// A system's printers.
pub(super) trait Printers: Send + Sync {
    /// The printers there are, in no order.
    fn list(&self) -> Result<Vec<Printer>, Failure>;
    fn abilities(&self, printer: &str) -> Result<Abilities, Failure>;
    /// Starts a job called `title` whose first page asks for `asked`.
    fn start(&self, printer: &str, title: &str, asked: &Asked) -> Result<Box<dyn Job>, Failure>;
}

/// A job a printer has been given. Dropped before its end it is taken
/// back, as far as the printer has not printed it.
pub(super) trait Job {
    /// Begins a page.
    fn page(&mut self, asked: &Asked) -> Result<Device, Failure>;
    fn tile(&mut self, tile: &Tile) -> Result<(), Failure>;
    fn end_page(&mut self) -> Result<(), Failure>;
    fn end(self: Box<Self>) -> Result<(), Failure>;
}

/// The printers zcel has.
#[derive(Clone)]
pub(super) struct System(pub Arc<dyn Printers>);

impl Global for System {}

/// The system's printers; in a test, and in the build that pictures zcel,
/// those made for it or none. `None` too where the system's own print
/// dialog does it.
pub(super) fn of(cx: &App) -> Option<Arc<dyn Printers>> {
    match cx.try_global::<System>() {
        Some(made) => Some(made.0.clone()),
        None => system(),
    }
}

#[cfg(all(windows, not(any(test, feature = "shots"))))]
fn system() -> Option<Arc<dyn Printers>> {
    Some(Arc::new(spooler::Spooler))
}

#[cfg(not(all(windows, not(any(test, feature = "shots")))))]
fn system() -> Option<Arc<dyn Printers>> {
    None
}

/// The printers as the Print page lists them: the default one first, the
/// others by name.
pub(super) fn listed(mut printers: Vec<Printer>) -> Vec<Printer> {
    printers.sort_by_key(|p| (!p.is_default, p.name.to_lowercase()));
    printers
}

/// What is to be printed how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Order {
    pub printer: String,
    /// What the printer's queue calls it.
    pub title: String,
    /// The first page and the one after the last, counted from 0.
    pub pages: (usize, usize),
    pub copies: u32,
    pub collated: bool,
    /// `None` for what the printer does by itself.
    pub sides: Option<Sides>,
}

/// The pages of a job as they were when the button was pressed: a copy of
/// the book, laid out a page at a time.
pub(super) struct Pages {
    book: Book,
    parts: Vec<JobPart>,
    context: HeaderContext,
}

impl Pages {
    pub(super) fn of(book: Book, sheet: SheetId, what: PrintWhat, context: HeaderContext) -> Self {
        let parts = print_job(&book, sheet, what);
        Self {
            book,
            parts,
            context,
        }
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        zcel_core::print::job_pages(&self.parts)
    }

    /// The paper of a page and whether it lies on its side.
    fn paper(&self, page: usize) -> (u16, bool) {
        let setup = job_page(&self.parts, page).map(|(part, _)| &part.setup);
        setup.map_or((1, false), |setup| {
            // One zcel does not know is laid out as Letter.
            let paper = paper_size(setup.paper).map_or(1, |p| p.code);
            let landscape = setup.orientation == Orientation::Landscape;
            (u16::try_from(paper).unwrap_or(1), landscape)
        })
    }

    fn layout(&self, page: usize) -> Option<PageLayout> {
        let (part, index) = job_page(&self.parts, page)?;
        let context = part_context(&self.book, &self.parts, part, &self.context);
        let fonts = FontBook::system();
        let (setup, pages) = (&part.setup, &part.pagination);
        let sheet = part.sheet;
        Some(layout_page(
            &self.book, sheet, setup, pages, index, fonts, &context,
        ))
    }
}

/// What became of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ended {
    Sent,
    /// It was told to stop, after so many sides of paper.
    Stopped(usize),
}

/// The sheets of paper pages come to, each by the page on its front and
/// the one on its back. A page on other `paper` than the one before it is
/// not on the back of that.
fn sheets_of(
    (first, end): (usize, usize),
    two_sided: bool,
    paper: impl Fn(usize) -> u16,
) -> Vec<(usize, Option<usize>)> {
    let mut sheets = Vec::new();
    let mut page = first;
    while page < end {
        let back = page + 1;
        let has_back = two_sided && back < end && paper(back) == paper(page);
        sheets.push((page, has_back.then_some(back)));
        page += if has_back { 2 } else { 1 };
    }
    sheets
}

/// The sides of paper of a job in their order, by the page on each and
/// `None` for one left white. Printed on both sides a sheet of paper is
/// what is repeated, so that no copy begins on the back of the one before.
fn sides_of(
    sheets: &[(usize, Option<usize>)],
    copies: usize,
    collated: bool,
    two_sided: bool,
) -> impl ExactSizeIterator<Item = Option<usize>> {
    let on_a_sheet = if two_sided { 2 } else { 1 };
    // The last sheet of all needs nothing on its back.
    let ends_white = two_sided && sheets.last().is_some_and(|(_, back)| back.is_none());
    let all = sheets.len() * copies * on_a_sheet - usize::from(ends_white);
    (0..all).map(move |side| {
        let sheet = side / on_a_sheet;
        let (front, back) = sheets[if collated {
            sheet % sheets.len()
        } else {
            sheet / copies
        }];
        if side % on_a_sheet == 0 {
            Some(front)
        } else {
            back
        }
    })
}

/// Prints `order` of `pages`. `going` hears how many sides of paper are
/// done, of how many, and says whether to go on; it is asked in the middle
/// of a page too.
pub(super) fn print(
    printers: &dyn Printers,
    order: &Order,
    pages: &Pages,
    going: &dyn Fn(usize, usize) -> bool,
) -> Result<Ended, Failure> {
    let can = printers.abilities(&order.printer)?;
    let (first, end) = order.pages;
    let copies = order.copies.max(1);
    // The driver makes the copies if it can: the pages are sent once. Whole
    // copies of pages that lie differently are made here, as a change of
    // the settings within a job is where some drivers start copying anew.
    let alike = (first..end).all(|page| pages.paper(page) == pages.paper(first));
    let by_driver = copies <= can.copies
        && u16::try_from(copies).is_ok()
        && (end - first.min(end) == 1 || !order.collated || can.collates && alike);
    let (ours, theirs) = if by_driver {
        (1, copies as u16)
    } else {
        (copies as usize, 1)
    };
    let sides = can.two_sided.then(|| order.sides.unwrap_or(can.sides));
    let two_sided = sides.is_some_and(|s| s != Sides::One);
    let asked = |page: usize| {
        let (paper, landscape) = pages.paper(page);
        Asked {
            paper,
            landscape,
            copies: theirs,
            collated: order.collated,
            sides,
        }
    };
    let sheets = sheets_of(order.pages, two_sided, |page| pages.paper(page).0);
    let all = sides_of(&sheets, ours, order.collated, two_sided);
    let of = all.len();
    if of == 0 || !going(0, of) {
        return Ok(Ended::Stopped(0));
    }
    let mut now = asked(order.pages.0);
    let mut job = printers.start(&order.printer, &order.title, &now)?;
    /// What ends a page early.
    enum Early {
        Stop,
        Failed(Failure),
    }
    for (done, page) in all.enumerate() {
        if !going(done, of) {
            return Ok(Ended::Stopped(done));
        }
        if let Some(page) = page {
            now = asked(page);
        }
        let device = job.page(&now)?;
        if let Some(layout) = page.and_then(|page| pages.layout(page)) {
            let sent = page_tiles(&layout, &device, FontBook::system(), &mut |tile| {
                if !going(done, of) {
                    return Err(Early::Stop);
                }
                job.tile(&tile).map_err(Early::Failed)
            });
            match sent {
                Ok(()) => {}
                Err(Early::Stop) => return Ok(Ended::Stopped(done)),
                Err(Early::Failed(why)) => return Err(why),
            }
        }
        job.end_page()?;
    }
    if !going(of, of) {
        return Ok(Ended::Stopped(of));
    }
    job.end()?;
    Ok(Ended::Sent)
}

#[cfg(any(test, feature = "shots"))]
pub(super) mod made {
    //! Printers that print nothing and write down what they are given.

    use std::sync::Mutex;

    use super::*;

    /// What a printer was given.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum Given {
        Start(String, String),
        Page(Asked),
        /// Something of a page: how many dots are not white.
        Ink(usize),
        EndPage,
        End,
        /// The job was dropped before its end.
        TakenBack,
    }

    #[derive(Default)]
    pub(crate) struct Recorder {
        pub printers: Vec<Printer>,
        /// By the printers' names.
        pub abilities: Vec<(String, Abilities)>,
        pub no_list: Option<Failure>,
        /// The page, counted from 0, at whose end the printer fails.
        pub fails_at: Option<(usize, Failure)>,
        pub given: Arc<Mutex<Vec<Given>>>,
    }

    struct Recorded {
        given: Arc<Mutex<Vec<Given>>>,
        fails_at: Option<(usize, Failure)>,
        pages: usize,
        is_done: bool,
    }

    impl Recorder {
        /// A laser printer that is the default one, a plain one that is
        /// offline, and one whose name comes first.
        pub(crate) fn office() -> Self {
            let printer = |name: &str, is_default, state| Printer {
                name: name.to_owned(),
                is_default,
                state,
            };
            let laser = Abilities {
                copies: 999,
                collates: true,
                two_sided: true,
                papers: vec![1, 5, 9, 11],
                sides: Sides::One,
            };
            let plain = Abilities {
                copies: 1,
                collates: false,
                two_sided: false,
                papers: vec![1, 9],
                sides: Sides::One,
            };
            Self {
                printers: vec![
                    printer("Attic Inkjet", false, State::Offline),
                    printer("Office Laser", true, State::Ready),
                    printer("Label Writer", false, State::PaperOut),
                ],
                abilities: vec![
                    ("Office Laser".to_owned(), laser),
                    ("Attic Inkjet".to_owned(), plain.clone()),
                    ("Label Writer".to_owned(), plain),
                ],
                ..Self::default()
            }
        }
    }

    impl Printers for Recorder {
        fn list(&self) -> Result<Vec<Printer>, Failure> {
            match &self.no_list {
                Some(why) => Err(why.clone()),
                None => Ok(self.printers.clone()),
            }
        }

        fn abilities(&self, printer: &str) -> Result<Abilities, Failure> {
            let found = self.abilities.iter().find(|(name, _)| name == printer);
            found.map(|(_, can)| can.clone()).ok_or(Failure::Gone)
        }

        fn start(&self, printer: &str, title: &str, _: &Asked) -> Result<Box<dyn Job>, Failure> {
            let start = Given::Start(printer.to_owned(), title.to_owned());
            self.given.lock().unwrap().push(start);
            Ok(Box::new(Recorded {
                given: self.given.clone(),
                fails_at: self.fails_at.clone(),
                pages: 0,
                is_done: false,
            }))
        }
    }

    impl Recorded {
        fn note(&self, given: Given) {
            self.given.lock().unwrap().push(given);
        }
    }

    impl Job for Recorded {
        fn page(&mut self, asked: &Asked) -> Result<Device, Failure> {
            self.note(Given::Page(*asked));
            // Few dots, for the tests' sake.
            Ok(Device {
                dots: (50, 50),
                area: (400, 520),
                from: (12, 12),
                paper: (0, 0),
            })
        }

        fn tile(&mut self, tile: &Tile) -> Result<(), Failure> {
            let dots = (0..tile.height).flat_map(|y| (0..tile.width).map(move |x| (x, y)));
            let ink = dots.filter(|(x, y)| tile.color(*x, *y) != 0xff_ffff);
            self.note(Given::Ink(ink.count()));
            Ok(())
        }

        fn end_page(&mut self) -> Result<(), Failure> {
            self.note(Given::EndPage);
            self.pages += 1;
            match &self.fails_at {
                Some((page, why)) if page + 1 == self.pages => Err(why.clone()),
                _ => Ok(()),
            }
        }

        fn end(mut self: Box<Self>) -> Result<(), Failure> {
            self.is_done = true;
            self.note(Given::End);
            Ok(())
        }
    }

    impl Drop for Recorded {
        fn drop(&mut self) {
            if !self.is_done {
                self.note(Given::TakenBack);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::CellRef;

    use super::made::{Given, Recorder};
    use super::*;

    /// Three pages of one sheet, then one of another on A4 on its side.
    fn pages() -> Pages {
        let mut book = Book::new();
        let first = book.first_sheet();
        for page in 0..3 {
            // More letters on each page, to know them by their ink.
            for row in 0..=page * 3 {
                let at = CellRef::new(page * 40 + row, 0);
                book.set_input(first, at, "MMMM").unwrap();
            }
            let mut setup = book.page_setup(first).clone();
            setup.row_breaks = [40, 80].into();
            book.set_page_setup(first, setup);
        }
        let second = book.add_sheet(Some("Wide"), None).unwrap();
        book.set_input(second, CellRef::new(0, 0), "MMMM").unwrap();
        let mut setup = book.page_setup(second).clone();
        setup.paper = 9;
        setup.orientation = Orientation::Landscape;
        book.set_page_setup(second, setup);
        let context = HeaderContext::default();
        let pages = Pages::of(book, first, PrintWhat::Workbook, context);
        assert_eq!(pages.count(), 4);
        pages
    }

    fn order(pages: (usize, usize)) -> Order {
        Order {
            printer: "Office Laser".into(),
            title: "Book".into(),
            pages,
            copies: 1,
            collated: true,
            sides: Some(Sides::One),
        }
    }

    fn run(printers: &Recorder, order: &Order) -> (Result<Ended, Failure>, Vec<Given>) {
        let ended = print(printers, order, &pages(), &|_, _| true);
        let given = printers.given.lock().unwrap().clone();
        (ended, given)
    }

    fn asked(given: &[Given]) -> Vec<Asked> {
        let of = given.iter().filter_map(|g| match g {
            Given::Page(asked) => Some(*asked),
            _ => None,
        });
        of.collect()
    }

    /// The pages by their ink, 0 for a white one.
    fn inks(given: &[Given]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for given in given {
            match given {
                Given::Page(_) => out.push(0),
                Given::Ink(n) => *out.last_mut().unwrap() += n,
                _ => {}
            }
        }
        out
    }

    #[test]
    fn copies_go_out_whole_or_page_by_page() {
        let sides = |pages, copies, collated, two_sided| -> Vec<Option<usize>> {
            let sheets = sheets_of(pages, two_sided, |_| 1);
            sides_of(&sheets, copies, collated, two_sided).collect()
        };
        let some = |pages: &[usize]| pages.iter().map(|p| Some(*p)).collect::<Vec<_>>();
        assert_eq!(sides((0, 3), 1, true, false), some(&[0, 1, 2]));
        assert_eq!(sides((0, 3), 2, true, false), some(&[0, 1, 2, 0, 1, 2]));
        assert_eq!(sides((0, 3), 2, false, false), some(&[0, 0, 1, 1, 2, 2]));
        // From page 2 to 3 of more.
        assert_eq!(sides((1, 3), 2, true, false), some(&[1, 2, 1, 2]));
        // On both sides: once, as they come.
        assert_eq!(sides((0, 3), 1, true, true), some(&[0, 1, 2]));
        // The second copy starts on a sheet of its own.
        let (a, b, c) = (Some(0), Some(1), Some(2));
        assert_eq!(sides((0, 3), 2, true, true), [a, b, c, None, a, b, c]);
        assert_eq!(sides((0, 3), 2, false, true), [a, b, a, b, c, None, c]);
        assert_eq!(sides((0, 2), 2, true, true), [a, b, a, b]);
        assert_eq!(sides((2, 2), 3, true, true), []);
        // Page 1 is on other paper than those before and after it, and has
        // a sheet of its own, whichever sides a printer counts.
        let sides = |copies, collated| -> Vec<Option<usize>> {
            let sheets = sheets_of((0, 4), true, |page| u16::from(page == 1));
            sides_of(&sheets, copies, collated, true).collect()
        };
        let d = Some(3);
        let once = [a, None, b, None, c, d];
        assert_eq!(sides(1, true), once);
        assert_eq!(sides(2, true), [once, once].concat());
        let twice = [a, None, a, None, b, None, b, None, c, d, c, d];
        assert_eq!(sides(2, false), twice);
    }

    /// Nothing chosen is what the printer is set to, also when it had not
    /// said what that is before the button was pressed.
    #[test]
    fn sides_not_chosen_are_the_printers_own() {
        let mut printers = Recorder::office();
        printers.abilities[0].1.sides = Sides::LongEdge;
        let mut order = order((0, 2));
        order.sides = None;
        let (_, given) = run(&printers, &order);
        assert_eq!(asked(&given)[0].sides, Some(Sides::LongEdge));
    }

    /// Two copies of a page upright and one on its side: a driver that
    /// starts anew where its settings change would make two of each.
    #[test]
    fn whole_copies_of_pages_that_differ_are_made_here() {
        let mut order = order((2, 4));
        order.copies = 2;
        let (_, given) = run(&Recorder::office(), &order);
        let papers = |given: &[Given]| -> Vec<_> {
            let asked = asked(given).into_iter();
            asked.map(|a| (a.paper, a.copies)).collect()
        };
        assert_eq!(papers(&given), [(1, 1), (9, 1), (1, 1), (9, 1)]);
        order.collated = false;
        let (_, given) = run(&Recorder::office(), &order);
        assert_eq!(papers(&given), [(1, 2), (9, 2)]);
    }

    #[test]
    fn a_driver_that_makes_copies_gets_the_pages_once() {
        let printers = Recorder::office();
        let mut order = order((0, 3));
        (order.copies, order.sides) = (3, Some(Sides::LongEdge));
        let (ended, given) = run(&printers, &order);
        assert_eq!(ended, Ok(Ended::Sent));
        let letter = Asked {
            paper: 1,
            landscape: false,
            copies: 3,
            collated: true,
            sides: Some(Sides::LongEdge),
        };
        assert_eq!(asked(&given), [letter; 3]);
        assert_eq!(given[0], Given::Start("Office Laser".into(), "Book".into()));
        assert_eq!(given.last(), Some(&Given::End));
    }

    #[test]
    fn a_plain_printer_gets_each_copy() {
        let printers = Recorder::office();
        let mut order = order((1, 3));
        order.printer = "Attic Inkjet".into();
        (order.copies, order.sides) = (2, Some(Sides::LongEdge));
        let (ended, given) = run(&printers, &order);
        assert_eq!(ended, Ok(Ended::Sent));
        // One side of the paper is all it has, and nothing is said of it.
        assert!(asked(&given).iter().all(|a| a.sides.is_none()));
        assert!(asked(&given).iter().all(|a| a.copies == 1));
        let ink = inks(&given);
        assert_eq!(ink.len(), 4);
        assert!(0 < ink[0] && ink[0] < ink[1], "{ink:?}");
        assert_eq!(ink[..2], ink[2..]);
        // One that makes copies but not whole ones: the same, or once
        // when they may lie page by page.
        let mut printers = Recorder::office();
        printers.abilities[1].1.copies = 99;
        let (_, given) = run(&printers, &order);
        assert_eq!(inks(&given).len(), 4);
        printers.given.lock().unwrap().clear();
        order.collated = false;
        let (_, given) = run(&printers, &order);
        assert_eq!(inks(&given).len(), 2);
        assert!(asked(&given).iter().all(|a| a.copies == 2 && !a.collated));
    }

    #[test]
    fn each_page_asks_for_the_paper_of_its_sheet() {
        let (_, given) = run(&Recorder::office(), &order((2, 4)));
        let papers: Vec<_> = asked(&given)
            .iter()
            .map(|a| (a.paper, a.landscape))
            .collect();
        assert_eq!(papers, [(1, false), (9, true)]);
    }

    #[test]
    fn a_job_is_taken_back_when_stopped_or_failed() {
        let printers = Recorder::office();
        // Stopped in the middle of the second page.
        let asked_in_second = std::cell::Cell::new(0);
        let ended = print(&printers, &order((0, 3)), &pages(), &|done, of| {
            assert_eq!(of, 3);
            if done == 1 {
                asked_in_second.set(asked_in_second.get() + 1);
            }
            asked_in_second.get() < 2
        });
        assert_eq!(ended, Ok(Ended::Stopped(1)));
        let given = printers.given.lock().unwrap().clone();
        assert_eq!(given.last(), Some(&Given::TakenBack));
        assert!(!given.contains(&Given::End));

        // Stopped before it began, the printer hears nothing.
        let printers = Recorder::office();
        let ended = print(&printers, &order((0, 3)), &pages(), &|_, _| false);
        assert_eq!(ended, Ok(Ended::Stopped(0)));
        assert!(printers.given.lock().unwrap().is_empty());

        let mut printers = Recorder::office();
        printers.fails_at = Some((1, Failure::Deleted));
        let (ended, given) = run(&printers, &order((0, 3)));
        assert_eq!(ended, Err(Failure::Deleted));
        assert_eq!(asked(&given).len(), 2);
        assert_eq!(given.last(), Some(&Given::TakenBack));

        let mut gone = order((0, 3));
        gone.printer = "Sold".into();
        let (ended, given) = run(&Recorder::office(), &gone);
        assert_eq!((ended, given), (Err(Failure::Gone), vec![]));
    }

    #[test]
    fn what_is_asked_is_written_into_the_drivers_settings() {
        // As a driver gives them: A3 by its number, size and name, both
        // sides, and something of its own at the end.
        let mut mode = Mode(vec![0; Mode::SIZE / 4 + 2]);
        mode.0[Mode::FIELDS / 4] = 0x1_100f | 0x400;
        mode.put(Mode::PAPER, 8);
        mode.put(80, 4200);
        mode.put(Mode::DUPLEX, 3);
        mode.0[Mode::SIZE / 4 + 1] = 0xdead_beef;
        assert_eq!(mode.sides(), Sides::ShortEdge);
        let before = mode.clone();
        let mut asked = Asked {
            paper: 9,
            landscape: true,
            copies: 3,
            collated: true,
            sides: None,
        };
        mode.ask(&asked);
        let read = |m: &Mode| {
            [
                Mode::ORIENTATION,
                Mode::PAPER,
                Mode::COPIES,
                Mode::DUPLEX,
                Mode::COLLATE,
            ]
            .map(|at| m.get(at))
        };
        assert_eq!(read(&mode), [2, 9, 3, 3, 1]);
        // The paper is now known by its number alone.
        assert_eq!(mode.0[Mode::FIELDS / 4], 0x9503);
        asked.sides = Some(Sides::LongEdge);
        (asked.landscape, asked.collated) = (false, false);
        mode.ask(&asked);
        assert_eq!(read(&mode), [1, 9, 3, 2, 0]);
        assert_eq!(mode.sides(), Sides::LongEdge);
        // Nothing else has changed.
        let changed: Vec<usize> = (0..mode.0.len())
            .filter(|i| mode.0[*i] != before.0[*i])
            .collect();
        assert_eq!(changed, [18, 19, 21, 23]);
        // Settings cut short are not written past their end.
        Mode(vec![0; 3]).ask(&asked);
    }

    #[test]
    fn printers_say_how_they_are_and_the_default_one_is_first() {
        assert_eq!(State::of(0, 0), State::Ready);
        // Printing, busy, low on toner.
        assert_eq!(State::of(0x400 | 0x200 | 0x2_0000, 0x40), State::Ready);
        assert_eq!(State::of(0, 0x400 | 0x40), State::Offline);
        assert_eq!(State::of(0x80 | 0x10, 0), State::Offline);
        assert_eq!(State::of(0x10, 0), State::PaperOut);
        assert_eq!(State::of(0x2, 0), State::NeedsAttention);
        let names: Vec<_> = listed(Recorder::office().printers)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Office Laser", "Attic Inkjet", "Label Writer"]);
    }

    #[test]
    fn failures_say_what_happened() {
        let said = |code| Failure::of(code).said("Laser");
        assert!(said(1801).contains("\u{201c}Laser\u{201d} is no longer"));
        assert!(said(1722).contains("Print Spooler"));
        assert!(said(5).contains("doesn't let you"));
        assert!(said(1223).contains("Nothing was printed"));
        assert!(said(0).contains("no reason"));
        assert!(said(87).starts_with("Couldn't print on \u{201c}Laser\u{201d}: "));
    }

    /// The calls that give Windows a print job stand in one place each,
    /// under the condition that keeps them out of this build.
    #[test]
    fn nothing_a_test_is_built_with_starts_a_print_job() {
        const KEPT_OUT: &str = "#[cfg(not(any(test, feature = \"shots\")))]\n";
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = vec![folder];
        let mut starts = Vec::new();
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if path.extension().is_none_or(|x| x != "rs") || path.ends_with("printers.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            for call in [
                "StartDoc",
                "StartPage(",
                "AddJob",
                "WritePrinter",
                "StartXpsPrintJob",
                "PrintDlg",
                "Verb Print",
            ] {
                if text.contains(call) {
                    starts.push((path.clone(), text.clone(), call));
                }
            }
        }
        let calls: Vec<_> = starts.iter().map(|(_, _, call)| *call).collect();
        assert_eq!(calls, ["StartDoc", "StartPage("]);
        for (path, text, call) in starts {
            assert!(path.ends_with("printers/gdi.rs"), "{call} in {path:?}");
            // Its module is the last of the file and kept out whole.
            let start = text.find(&format!("{KEPT_OUT}mod job {{\n")).unwrap();
            assert!(!text[..start].contains(call), "{call} outside the module");
            assert!(text[start..].trim_end().ends_with("\n}"));
            assert_eq!(text[start..].matches("\n}\n").count(), 1);
        }
    }
}
