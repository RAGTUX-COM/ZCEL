//! What a copy holds of its cells, and their text for other programs.
//!
//! Of a large copy neither is made while the window waits: the copy keeps
//! the book as it was, which costs next to nothing (its cells are shared
//! until one is changed), and each is made from that when it is first
//! asked for, by whoever asks ([`Later`]). The window has another thread
//! ask at once (`workbook/clipboard.rs`).

use std::fmt;
use std::sync::{Mutex, OnceLock, PoisonError};

use zcel_core::{
    Book, CellInput, CellRange, CellRef, CellValue, KeptFormula, SheetId, calc_threads, delimited,
};

use super::clipboard::value_as_input;

/// A copy of more cells than this, empty ones among them counted, is large.
#[cfg(not(test))]
const LARGE: u64 = 20_000;
#[cfg(test)]
const LARGE: u64 = 200;
/// The most fields the text for other programs has: past it there is none.
/// Two cells at the sheet's far corners would have it take all the memory
/// there is.
const MOST_FIELDS: u64 = 1 << 28;
/// How many rows a thread takes at a time.
#[cfg(not(test))]
const ROWS_AT_A_TIME: usize = 1024;
#[cfg(test)]
const ROWS_AT_A_TIME: usize = 7;

type Making<T> = Box<dyn FnOnce() -> T + Send>;

/// Something made when it is first asked for. Asked for on two threads at
/// once, it is made on one and the other waits.
pub(super) struct Later<T> {
    made: OnceLock<T>,
    make: Mutex<Option<Making<T>>>,
}

impl<T: Default> Later<T> {
    pub fn now(made: T) -> Self {
        Self {
            made: OnceLock::from(made),
            make: Mutex::new(None),
        }
    }

    pub fn from(make: impl FnOnce() -> T + Send + 'static) -> Self {
        Self {
            made: OnceLock::new(),
            make: Mutex::new(Some(Box::new(make))),
        }
    }

    pub fn get(&self) -> &T {
        self.made.get_or_init(|| {
            let make = self.make.lock().unwrap_or_else(PoisonError::into_inner);
            { make }.take().map(|make| make()).unwrap_or_default()
        })
    }

    /// What was made, if it has been.
    pub fn made(&self) -> Option<&T> {
        self.made.get()
    }
}

impl<T> fmt::Debug for Later<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let made = self.made.get().is_some();
        f.debug_struct("Later").field("made", &made).finish()
    }
}

/// The occupied cells of a copy, at their source positions.
#[derive(Debug, Clone, Default)]
pub(super) struct Contents {
    /// Their raw inputs.
    pub cells: Vec<(CellRef, String)>,
    /// Their computed values typed back as inputs, for Paste Values.
    pub values: Vec<(CellRef, String)>,
    /// Under manual calculation, what the copied formulas show, which
    /// their copies show until they are calculated.
    pub shown: Vec<(CellRef, CellValue)>,
    /// The runs of copied cells holding rich text, the pictures of those
    /// holding one and the numbers of more digits than typing keeps,
    /// which pasting brings.
    pub untyped: Vec<(CellRef, CellInput)>,
    /// The pictures and the numbers of more digits than typing keeps that
    /// the copied cells show, formulas' results among them, which pasting
    /// values brings.
    pub untyped_values: Vec<(CellRef, CellInput)>,
    /// The copied cells holding formulas kept from a file, which paste as
    /// kept formulas (see [`KeptFormula::copied`]).
    pub kept: Vec<(CellRef, KeptFormula)>,
}

impl Contents {
    /// What the cells of `range` hold and show.
    fn of(book: &Book, sheet: SheetId, range: CellRange) -> Self {
        let inputs = book.inputs_in(sheet, range).into_iter();
        let mut contents = Self {
            cells: inputs.map(|(at, i)| (at, i.into_owned())).collect(),
            ..Self::default()
        };
        contents.take_results(book, sheet, None);
        for (at, _) in &contents.cells {
            let input = book.untyped_input(sheet, *at);
            contents.untyped.extend(input.map(|i| (*at, i)));
            let kept = book.kept_formula(sheet, *at);
            contents.kept.extend(kept.map(|k| (*at, k.clone())));
        }
        contents
    }

    /// Adds what the cells show in `book`: all of them, or those of
    /// `only`, by their places in `cells`.
    pub fn take_results(&mut self, book: &Book, sheet: SheetId, only: Option<&[usize]>) {
        let manual = !book.calc_settings().automatic;
        let mut take = |(at, input): &(CellRef, String)| {
            let value = book.get(sheet, *at);
            let typed = value.map_or_else(|| input.clone(), value_as_input);
            self.values.push((*at, typed));
            if manual && input.starts_with('=') {
                self.shown.extend(value.map(|v| (*at, v.clone())));
            }
            let untyped = book.untyped_value(sheet, *at);
            self.untyped_values.extend(untyped.map(|v| (*at, v)));
        };
        match only {
            Some(only) => only.iter().for_each(|i| take(&self.cells[*i])),
            None => self.cells.iter().for_each(take),
        }
    }

    fn append(&mut self, mut more: Self) {
        self.cells.append(&mut more.cells);
        self.values.append(&mut more.values);
        self.shown.append(&mut more.shown);
        self.untyped.append(&mut more.untyped);
        self.untyped_values.append(&mut more.untyped_values);
        self.kept.append(&mut more.kept);
    }
}

/// Where a copy's cells were: enough to make its contents and its text.
pub(super) struct Source {
    /// Which rows and columns the text has.
    pub rows: Vec<u32>,
    pub cols: Vec<u32>,
    pub sheet: SheetId,
}

impl Source {
    /// `range` up to the last row and column of it that hold anything, so
    /// that copying whole columns does not make a million empty lines.
    pub fn of(book: &Book, sheet: SheetId, range: CellRange) -> Self {
        let end = last_in(book, sheet, range).unwrap_or(range.start);
        Self {
            rows: (range.start.row..=end.row).collect(),
            cols: (range.start.col..=end.col).collect(),
            sheet,
        }
    }

    fn fields(&self) -> u64 {
        self.rows.len() as u64 * self.cols.len() as u64
    }

    pub fn is_large(&self) -> bool {
        self.fields() > LARGE
    }

    /// The displayed values, separated by tabs.
    pub fn text(&self, book: &Book) -> String {
        if self.fields() > MOST_FIELDS {
            return String::new();
        }
        let rules = !book.conditional_rules(self.sheet).is_empty();
        let parts = in_parts(&self.rows, |rows| {
            let eval = rules.then(|| book.conditional_eval(self.sheet));
            let shown = |at: CellRef| {
                let look = eval.as_ref().and_then(|e| book.conditional_look(e, at));
                let ruled = look.and_then(|look| look.number_format);
                let format = ruled.as_ref().or_else(|| book.format_at(self.sheet, at));
                book.shown_in(self.sheet, at, format).unwrap_or_default()
            };
            let shown = &shown;
            let row = |row: &u32| {
                let row = *row;
                self.cols
                    .iter()
                    .map(move |col| shown(CellRef::new(row, *col)))
            };
            delimited::write(rows.iter().map(row), '\t', "\n")
        });
        parts.join("\n")
    }
}

/// The last row and the last column of `range` that hold anything.
pub(super) fn last_in(book: &Book, sheet: SheetId, range: CellRange) -> Option<CellRef> {
    let cells = book.occupied_cells(sheet, range);
    cells.reduce(|a, b| CellRef::new(a.row.max(b.row), a.col.max(b.col)))
}

/// [`Contents::of`] a large range, on several threads.
fn contents_in_parts(book: &Book, sheet: SheetId, range: CellRange) -> Contents {
    let Some(end) = last_in(book, sheet, range) else {
        return Contents::default();
    };
    let rows: Vec<u32> = (range.start.row..=end.row).collect();
    let mut parts = in_parts(&rows, |rows| {
        let (first, last) = (rows[0], rows[rows.len() - 1]);
        let part = CellRange::new(
            CellRef::new(first, range.start.col),
            CellRef::new(last, range.end.col),
        );
        Contents::of(book, sheet, part)
    })
    .into_iter();
    let mut contents = parts.next().unwrap_or_default();
    parts.for_each(|part| contents.append(part));
    contents
}

/// Does `work` for the rows of `rows` in parts, on several threads when
/// there are many, and gives what each part came to, in order.
fn in_parts<T: Send>(rows: &[u32], work: impl Fn(&[u32]) -> T + Sync) -> Vec<T> {
    let parts: Vec<&[u32]> = rows.chunks(ROWS_AT_A_TIME).collect();
    let threads = calc_threads().min(parts.len());
    if threads < 2 {
        return parts.into_iter().map(work).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<Mutex<Option<T>>> = parts.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(part) = parts.get(i) else {
                        return;
                    };
                    let result = work(part);
                    *done[i].lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
                }
            });
        }
    });
    let done = done.into_iter();
    done.filter_map(|d| d.into_inner().unwrap_or_else(PoisonError::into_inner))
        .collect()
}

/// The contents of a copy of `range`: made now, or of a large one when
/// they are asked for.
pub(super) fn contents_later(
    book: &Book,
    sheet: SheetId,
    range: CellRange,
    large: bool,
) -> Later<Contents> {
    if !large {
        return Later::now(Contents::of(book, sheet, range));
    }
    let was = book.clone();
    Later::from(move || contents_in_parts(&was, sheet, range))
}

/// The text of `source`, in the same way.
pub(super) fn text_of(book: &Book, source: Source) -> Later<String> {
    if !source.is_large() {
        return Later::now(source.text(book));
    }
    let was = book.clone();
    Later::from(move || source.text(&was))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{GridState, PasteSpecial};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// 60 rows of numbers, formulas, texts and gaps, more than a small copy
    /// has.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        for row in 0..60 {
            let n = row + 1;
            for (col, input) in [
                (0, n.to_string()),
                (1, format!("=A{n}*2")),
                (2, format!("text {n}\"")),
                (4, "0.5".to_owned()),
            ] {
                if (row + col) % 9 != 0 {
                    let input = input.as_str();
                    s.book
                        .set_input(sheet, CellRef::new(row, col), input)
                        .unwrap();
                }
            }
        }
        let halves = CellRange::new(at("E1"), at("E60"));
        s.book
            .set_format(sheet, halves, zcel_core::NumberFormat::new("0%"));
        s
    }

    fn pick(s: &mut GridState, range: &str) {
        s.go_to_reference(range).unwrap();
    }

    fn inputs(s: &GridState, range: &str) -> Vec<(CellRef, String)> {
        let range = zcel_core::print::parse_range(range).unwrap();
        let inputs = s.book.inputs_in(s.sheet(), range).into_iter();
        inputs.map(|(at, i)| (at, i.into_owned())).collect()
    }

    #[test]
    fn a_large_copy_is_made_when_it_is_asked_for_and_is_the_same() {
        let mut s = state();
        pick(&mut s, "A1:E60");
        s.copy_selection(false);
        let clip = s.clip().unwrap().clone();
        assert!(clip.text_made().is_none() && clip.contents.made().is_none());
        let (sheet, range) = (s.sheet(), s.selection());
        let whole = Contents::of(&s.book, sheet, range);
        let shown = |row| (0..5).map(move |col| CellRef::new(row, col));
        let text = delimited::write(
            (0..60).map(|row| shown(row).map(|at| s.display(at).unwrap_or_default())),
            '\t',
            "\n",
        );
        // What the book became since is not what was copied.
        s.set_cell(at("A2"), "changed").unwrap();
        clip.prepare();
        assert_eq!(clip.text(), text);
        assert!(text.starts_with("\t0\t\"text 1\"\"\"\t\t50%\n"), "{text}");
        let made = clip.contents();
        assert_eq!(format!("{made:?}"), format!("{whole:?}"));
    }

    #[test]
    fn a_large_copy_pastes_as_a_small_one_does() {
        let mut s = state();
        let was = inputs(&s, "B1:E60");
        pick(&mut s, "A1:E60");
        s.copy_selection(false);
        pick(&mut s, "H1");
        s.try_paste_from(s.clip().cloned(), None, &PasteSpecial::default())
            .unwrap();
        assert!(
            s.clip().unwrap().text_made().is_none(),
            "nothing asked for it"
        );
        assert_eq!(s.input(at("I5")).as_deref(), Some("=H5*2"));
        assert_eq!(s.display(at("L5")).as_deref(), Some("50%"));
        // Cut, it moves, and formulas follow.
        pick(&mut s, "A1:A60");
        s.copy_selection(true);
        pick(&mut s, "A101");
        s.try_paste_from(s.clip().cloned(), None, &PasteSpecial::default())
            .unwrap();
        assert_eq!(s.input(at("B5")).as_deref(), Some("=A105*2"));
        s.undo();
        assert_eq!(inputs(&s, "B1:E60"), was);
        // A drag moves it, and makes no text.
        pick(&mut s, "A1:E60");
        s.move_selection(at("A201"), false).unwrap();
        assert_eq!(s.input(at("B205")).as_deref(), Some("=A205*2"));
        assert_eq!(s.input(at("B5")), None);
    }

    /// A number format of a conditional format shows in the text too.
    #[test]
    fn the_text_of_a_large_copy_is_what_the_cells_show() {
        let mut s = state();
        pick(&mut s, "A1:E60");
        let small = |s: &GridState| {
            let source = Source::of(&s.book, s.sheet(), s.selection());
            source.text(&s.book)
        };
        let before = small(&s);
        let mut rule = zcel_core::ConditionalRule::new(
            vec![CellRange::new(at("A1"), at("A60"))],
            zcel_core::Rule::Expression("A1>50".to_owned()),
            zcel_core::StylePatch::default(),
        );
        rule.number_format = Some(zcel_core::NumberFormat::new("0.00"));
        s.book.add_conditional_rule(s.sheet(), rule).unwrap();
        s.copy_selection(false);
        let text = s.clip().unwrap().text().to_owned();
        assert_ne!(text, before);
        assert!(text.contains("\n51.00\t"), "{text}");
        for (row, line) in text.split('\n').enumerate() {
            let first = line.split('\t').next().unwrap();
            let shown = s.display(CellRef::new(row as u32, 0)).unwrap_or_default();
            assert_eq!(first, shown);
        }
    }

    #[test]
    fn two_cells_at_the_ends_of_a_sheet_have_no_text() {
        let mut s = GridState::new(Book::new());
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("XFD1048576"), "2").unwrap();
        s.select_all();
        s.copy_selection(false);
        assert_eq!(s.clip().unwrap().text(), "");
    }
}
