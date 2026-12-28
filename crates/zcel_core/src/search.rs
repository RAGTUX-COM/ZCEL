//! Find and replace: which cells match a query, in what order a search
//! visits them, and what replacing in their inputs produces.
//!
//! Queries take the wildcards other spreadsheets use: `*` for any run of
//! characters, `?` for any one character, and `~` before either (or
//! before `~`) for the character itself.

use std::borrow::Cow;
use std::ops::Range;

use crate::formula::{FormulaLocale, wildcard_span};
use crate::{Book, CellRange, CellRef, CellValue, FormulaError, MAX_COLS, MAX_ROWS, SheetId};

/// What text of a cell a search reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LookIn {
    /// What was typed: formulas as written, numbers before formatting.
    #[default]
    Formulas,
    /// What the cell shows: formula results, numbers in their format.
    Values,
}

/// The order a search visits a sheet's cells in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchOrder {
    /// Across each row, then down to the next.
    #[default]
    ByRows,
    /// Down each column, then across to the next.
    ByColumns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchOptions {
    pub match_case: bool,
    /// The query must match the cell's whole text, not just part of it.
    pub whole_cell: bool,
    pub look_in: LookIn,
    pub order: SearchOrder,
    /// The language formulas are read and replaced in, as the formula bar
    /// shows them: `=SUMME(A1;2)` in German. Error values in what cells
    /// show are in it too.
    pub language: FormulaLocale,
}

/// Where a search looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Within {
    Sheet(SheetId),
    /// Every sheet, in tab order.
    Book,
}

/// A matching cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Found {
    pub sheet: SheetId,
    pub at: CellRef,
}

/// What replacing every match would write.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Replacements {
    /// New inputs for the cells that change, ready for [`Book::apply`].
    pub edits: Vec<(SheetId, CellRef, String)>,
    /// Matching cells left alone because the replacement would make a
    /// formula that does not parse.
    pub invalid: Vec<Found>,
}

/// A query compiled with its options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The query, lower-cased unless matching case.
    pattern: String,
    /// The query's characters when none is a wildcard: nearly every one,
    /// and compared much faster.
    plain: Option<Vec<char>>,
    options: SearchOptions,
}

/// How many cells are looked at between two questions whether to go on.
const CELLS_BETWEEN_ASKS: usize = 4096;
/// How many rows are read at a time when a search goes up a sheet.
const ROWS_AT_A_TIME: u32 = 256;

/// Which cells of a sheet a step of a search looks at: all of them, or
/// those that come after or before the one it starts from, that one `with`
/// them or not.
#[derive(Debug, Clone, Copy)]
enum Part {
    All,
    After { with: bool },
    Before { with: bool },
}

/// Every cell of a sheet.
const EVERYTHING: CellRange = CellRange {
    start: CellRef { row: 0, col: 0 },
    end: CellRef {
        row: MAX_ROWS - 1,
        col: MAX_COLS - 1,
    },
};

/// Lower-cases one character to one character, so positions in folded
/// text are positions in the original.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

impl Search {
    /// A search for `query`, or `None` when it is empty.
    pub fn new(query: &str, options: SearchOptions) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        let pattern = if options.match_case {
            query.to_owned()
        } else {
            query.chars().map(fold).collect()
        };
        let plain = !pattern.contains(['*', '?', '~']);
        let plain = plain.then(|| pattern.chars().collect());
        Some(Self {
            pattern,
            plain,
            options,
        })
    }

    pub fn options(&self) -> SearchOptions {
        self.options
    }

    /// `text` as the pattern sees it.
    fn chars(&self, text: &str) -> Vec<char> {
        if self.options.match_case {
            text.chars().collect()
        } else {
            text.chars().map(fold).collect()
        }
    }

    /// The first match in `chars` at or after `from`. Matching the whole
    /// cell, only a match covering all of it counts.
    fn span(&self, chars: &[char], from: usize) -> Option<Range<usize>> {
        let span = wildcard_span(&self.pattern, chars, from)?;
        if self.options.whole_cell && span != (0..chars.len()) {
            return None;
        }
        Some(span)
    }

    /// Whether `text` matches.
    pub fn is_match(&self, text: &str) -> bool {
        match &self.plain {
            Some(plain) if self.options.match_case => self.holds(plain, text.chars()),
            Some(plain) => self.holds(plain, text.chars().map(fold)),
            None => self.span(&self.chars(text), 0).is_some(),
        }
    }

    /// Whether `text` has the characters of `plain` in it, or is them,
    /// matching the whole cell.
    fn holds(&self, plain: &[char], mut text: impl Iterator<Item = char> + Clone) -> bool {
        if self.options.whole_cell {
            return text.eq(plain.iter().copied());
        }
        let Some((first, rest)) = plain.split_first() else {
            return false;
        };
        while let Some(c) = text.next() {
            if c == *first {
                let mut after = text.clone();
                if rest.iter().all(|c| after.next() == Some(*c)) {
                    return true;
                }
            }
        }
        false
    }

    /// `text` with every match replaced by `with`, taken literally, or
    /// `None` when nothing matches.
    pub fn replace(&self, text: &str, with: &str) -> Option<String> {
        let original: Vec<char> = text.chars().collect();
        let chars = self.chars(text);
        let mut out = String::new();
        let mut done = 0;
        while let Some(span) = self.span(&chars, done) {
            out.extend(&original[done..span.start]);
            out.push_str(with);
            done = span.end;
        }
        if done == 0 {
            return None;
        }
        out.extend(&original[done..]);
        Some(out)
    }

    /// The text of a cell this search reads.
    fn cell_text<'a>(&self, book: &'a Book, sheet: SheetId, at: CellRef) -> Option<Cow<'a, str>> {
        let language = self.options.language;
        match self.options.look_in {
            LookIn::Formulas => Some(localized(language, book.input(sheet, at)?)),
            LookIn::Values => match book.get(sheet, at)? {
                CellValue::Error(e) => Some(Cow::Borrowed(language.error_value(*e))),
                CellValue::Picture(picture) => Some(Cow::Borrowed(picture.label())),
                _ => book
                    .shown_in(sheet, at, book.format_at(sheet, at))
                    .map(Cow::Owned),
            },
        }
    }

    /// Where `found` comes in the search's order: sheet, then cell.
    fn key(&self, book: &Book, found: Found) -> (usize, u32, u32) {
        let sheet = book.sheet_index(found.sheet).unwrap_or(usize::MAX);
        match self.options.order {
            SearchOrder::ByRows => (sheet, found.at.row, found.at.col),
            SearchOrder::ByColumns => (sheet, found.at.col, found.at.row),
        }
    }

    fn sheets(book: &Book, within: Within) -> Vec<SheetId> {
        match within {
            Within::Sheet(sheet) if book.contains_sheet(sheet) => vec![sheet],
            Within::Sheet(_) => Vec::new(),
            Within::Book => book.sheet_ids(),
        }
    }

    /// Whether the cell `at` matches.
    fn finds(&self, book: &Book, sheet: SheetId, at: CellRef) -> bool {
        self.cell_text(book, sheet, at)
            .is_some_and(|text| self.is_match(&text))
    }

    /// The cells of `range` there is something to read in, by rows: looking
    /// in values also those a formula spills into.
    fn cells<'a>(
        &self,
        book: &'a Book,
        sheet: SheetId,
        range: CellRange,
    ) -> Box<dyn Iterator<Item = CellRef> + 'a> {
        let mut held = book.occupied_cells(sheet, range).peekable();
        let spilled = match self.options.look_in {
            LookIn::Formulas => Vec::new(),
            LookIn::Values => book.spilled_cells(sheet, range),
        };
        if spilled.is_empty() {
            return Box::new(held);
        }
        let mut spilled = spilled.into_iter().peekable();
        let key = |at: &CellRef| (at.row, at.col);
        Box::new(std::iter::from_fn(move || {
            match (held.peek(), spilled.peek()) {
                (Some(a), Some(b)) if key(b) < key(a) => spilled.next(),
                (None, _) => spilled.next(),
                _ => held.next(),
            }
        }))
    }

    /// The last row and column of `sheet` this search reads.
    fn last_cell(&self, book: &Book, sheet: SheetId) -> Option<CellRef> {
        let held = book.last_occupied(sheet)?;
        if self.options.look_in == LookIn::Formulas {
            return Some(held);
        }
        let areas = book.spill_areas(sheet);
        Some(areas.fold(held, |end, area| {
            CellRef::new(end.row.max(area.end.row), end.col.max(area.end.col))
        }))
    }

    /// Every matching cell, in the order a search visits them.
    pub fn find_all(&self, book: &Book, within: Within) -> Vec<Found> {
        self.find_all_while(book, within, || true)
            .unwrap_or_default()
    }

    /// [`Search::find_all`] for as long as `goes_on` says, which is asked
    /// now and then; `None` once it says no.
    pub fn find_all_while(
        &self,
        book: &Book,
        within: Within,
        goes_on: impl Fn() -> bool,
    ) -> Option<Vec<Found>> {
        let mut found = Vec::new();
        for sheet in Self::sheets(book, within) {
            let first = found.len();
            for (i, at) in self.cells(book, sheet, EVERYTHING).enumerate() {
                if i % CELLS_BETWEEN_ASKS == 0 && !goes_on() {
                    return None;
                }
                if self.finds(book, sheet, at) {
                    found.push(Found { sheet, at });
                }
            }
            if self.options.order == SearchOrder::ByColumns {
                found[first..].sort_by_key(|f| (f.at.col, f.at.row));
            }
        }
        Some(found)
    }

    /// Where `at` is in `matches` (from [`Search::find_all`]), if it is one.
    pub fn position(&self, book: &Book, matches: &[Found], at: Found) -> Option<usize> {
        let key = self.key(book, at);
        matches
            .binary_search_by_key(&key, |f| self.key(book, *f))
            .ok()
    }

    /// The match in `matches` (from [`Search::find_all`]) that comes after
    /// `from`, or before it going backwards, wrapping around at the end.
    /// `from` itself comes up again only when it is the only match.
    pub fn step(
        &self,
        book: &Book,
        matches: &[Found],
        from: Found,
        forward: bool,
    ) -> Option<usize> {
        if matches.is_empty() {
            return None;
        }
        let key = self.key(book, from);
        Some(if forward {
            let after = matches.partition_point(|f| self.key(book, *f) <= key);
            if after == matches.len() { 0 } else { after }
        } else {
            let before = matches.partition_point(|f| self.key(book, *f) < key);
            before.checked_sub(1).unwrap_or(matches.len() - 1)
        })
    }

    /// The next match after `from` (or before it), wrapping around, as
    /// [`Search::step`] has it. Looks no further than that match, but
    /// through everything when there is none.
    pub fn find_next(
        &self,
        book: &Book,
        within: Within,
        from: Found,
        forward: bool,
    ) -> Option<Found> {
        let start = book.sheet_index(from.sheet).unwrap_or(usize::MAX);
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut here = false;
        for sheet in Self::sheets(book, within) {
            match book.sheet_index(sheet).unwrap_or(usize::MAX) {
                _ if sheet == from.sheet => here = true,
                index if index < start => before.push((sheet, Part::All)),
                _ => after.push((sheet, Part::All)),
            }
        }
        let own = |part| here.then_some((from.sheet, part));
        // The rest of this sheet, the other sheets round, and then this
        // one's cells on the other side, `from` the last of them.
        let turns: Vec<(SheetId, Part)> = if forward {
            let rest = own(Part::After { with: false }).into_iter().chain(after);
            let round = rest.chain(before);
            round.chain(own(Part::Before { with: true })).collect()
        } else {
            let rest = own(Part::Before { with: false }).into_iter();
            let rest = rest.chain(before.into_iter().rev());
            let round = rest.chain(after.into_iter().rev());
            round.chain(own(Part::After { with: true })).collect()
        };
        turns.into_iter().find_map(|(sheet, part)| {
            let at = self.first_in(book, sheet, part, from.at, forward)?;
            Some(Found { sheet, at })
        })
    }

    /// The first match of `sheet` in the cells `part` leaves round `from`,
    /// or, going backwards, the last.
    fn first_in(
        &self,
        book: &Book,
        sheet: SheetId,
        part: Part,
        from: CellRef,
        forward: bool,
    ) -> Option<CellRef> {
        let end = self.last_cell(book, sheet)?;
        let key = |at: CellRef| match self.options.order {
            SearchOrder::ByRows => (at.row, at.col),
            SearchOrder::ByColumns => (at.col, at.row),
        };
        let inside = |at: CellRef| match part {
            Part::All => true,
            Part::After { with } => key(at) > key(from) || (with && at == from),
            Part::Before { with } => key(at) < key(from) || (with && at == from),
        };
        let lines = |start: CellRef, end: CellRef| CellRange::new(start, end);
        if self.options.order == SearchOrder::ByColumns {
            // Cells are kept by rows. In one walk over them, those are
            // looked at that come sooner than the best match so far.
            let (left, right) = match part {
                Part::All => (0, end.col),
                Part::After { .. } => (from.col, end.col),
                Part::Before { .. } => (0, end.col.min(from.col)),
            };
            if left > right {
                return None;
            }
            let columns = lines(CellRef::new(0, left), CellRef::new(end.row, right));
            let mut best: Option<CellRef> = None;
            for at in self.cells(book, sheet, columns) {
                let sooner = best.is_none_or(|b| (key(at) < key(b)) == forward);
                if sooner && inside(at) && self.finds(book, sheet, at) {
                    best = Some(at);
                }
            }
            return best;
        }
        let (top, bottom) = match part {
            Part::All => (0, end.row),
            Part::After { .. } => (from.row, end.row),
            Part::Before { .. } => (0, end.row.min(from.row)),
        };
        if top > bottom {
            return None;
        }
        let rows = |top, bottom| lines(CellRef::new(top, 0), CellRef::new(bottom, end.col));
        let matches = |at: &CellRef| inside(*at) && self.finds(book, sheet, *at);
        if forward {
            return self.cells(book, sheet, rows(top, bottom)).find(matches);
        }
        // What is spilled is looked for in every formula's reach each time.
        let spills =
            self.options.look_in == LookIn::Values && book.spill_areas(sheet).next().is_some();
        let at_a_time = if spills { MAX_ROWS } else { ROWS_AT_A_TIME };
        let mut last = bottom;
        loop {
            let first = last.saturating_sub(at_a_time - 1).max(top);
            let cells: Vec<CellRef> = self.cells(book, sheet, rows(first, last)).collect();
            if let Some(at) = cells.into_iter().rev().find(matches) {
                return Some(at);
            }
            if first == top {
                return None;
            }
            last = first - 1;
        }
    }

    /// The input a cell would hold with its matches replaced: `None` when
    /// its input does not match, an error when the result would be a
    /// formula that does not parse. Replacing always works on inputs, so
    /// formulas can be rewritten, whatever the search looks in; a formula
    /// is replaced in as the search's language writes it, and comes back
    /// in the invariant form.
    pub fn replacement(
        &self,
        book: &Book,
        sheet: SheetId,
        at: CellRef,
        with: &str,
    ) -> Option<Result<String, FormulaError>> {
        let language = self.options.language;
        let new = self.replace(&localized(language, book.typed_text(sheet, at)?), with)?;
        let new = language.delocalize_input(&new).into_owned();
        Some(match new.strip_prefix('=') {
            Some(src) => book.check_formula(src).map(|()| new),
            None => Ok(new),
        })
    }

    /// What replacing every match `within` would write. Cells whose
    /// input would not change are left out.
    pub fn replacements(&self, book: &Book, within: Within, with: &str) -> Replacements {
        let replacing = Self {
            options: SearchOptions {
                look_in: LookIn::Formulas,
                ..self.options
            },
            ..self.clone()
        };
        let mut out = Replacements::default();
        for found in replacing.find_all(book, within) {
            let (sheet, at) = (found.sheet, found.at);
            match replacing.replacement(book, sheet, at, with) {
                Some(Ok(new)) if Some(new.as_str()) != book.input(sheet, at).as_deref() => {
                    out.edits.push((sheet, at, new));
                }
                Some(Err(_)) => out.invalid.push(found),
                _ => {}
            }
        }
        out
    }
}

/// A cell's input as the formula bar shows it in `language`.
fn localized(language: FormulaLocale, input: Cow<'_, str>) -> Cow<'_, str> {
    match language.localize_input(&input) {
        Cow::Owned(local) => Cow::Owned(local),
        Cow::Borrowed(_) => input,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn search(query: &str) -> Search {
        Search::new(query, SearchOptions::default()).unwrap()
    }

    fn with(query: &str, f: impl FnOnce(&mut SearchOptions)) -> Search {
        let mut options = SearchOptions::default();
        f(&mut options);
        Search::new(query, options).unwrap()
    }

    fn book(cells: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in cells {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        book
    }

    fn names(found: &[Found]) -> Vec<String> {
        found.iter().map(|f| f.at.to_string()).collect()
    }

    #[test]
    fn matches_parts_of_cells_ignoring_case() {
        assert!(search("app").is_match("Pineapple"));
        assert!(!search("pear").is_match("Pineapple"));
        assert!(!with("app", |o| o.match_case = true).is_match("APPLE"));
        assert!(with("APP", |o| o.match_case = true).is_match("APPLE"));
        assert!(Search::new("", SearchOptions::default()).is_none());
    }

    /// Excel finds what a formula spills looking in values, and only the
    /// formula itself looking in formulas.
    #[test]
    fn spilled_values_are_found() {
        let book = book(&[("B2", "=SEQUENCE(3,2,7)"), ("A3", "9"), ("D9", "x 9")]);
        let sheet = book.first_sheet();
        let within = Within::Sheet(sheet);
        let values = with("9", |o| o.look_in = LookIn::Values);
        let found = values.find_all(&book, within);
        assert_eq!(names(&found), ["A3", "B3", "D9"]);
        let columns = with("1", |o| {
            o.look_in = LookIn::Values;
            o.order = SearchOrder::ByColumns;
        });
        assert_eq!(names(&columns.find_all(&book, within)), ["B4", "C3", "C4"]);
        for search in [&values, &columns] {
            let found = search.find_all(&book, within);
            for (i, from) in found.iter().enumerate() {
                let next = search.find_next(&book, within, *from, true);
                assert_eq!(next, Some(found[(i + 1) % found.len()]));
                let before = search.find_next(&book, within, *from, false);
                assert_eq!(before, Some(found[(i + found.len() - 1) % found.len()]));
            }
        }
        assert_eq!(names(&search("9").find_all(&book, within)), ["A3", "D9"]);
        // A spill past every cell typed.
        let alone = self::book(&[("A1", "=SEQUENCE(4)")]);
        let four = with("4", |o| o.look_in = LookIn::Values);
        let from = Found {
            sheet: alone.first_sheet(),
            at: at("A1"),
        };
        let within = Within::Sheet(from.sheet);
        let next = four.find_next(&alone, within, from, true);
        assert_eq!(next.map(|f| f.at), Some(at("A4")));
    }

    #[test]
    fn whole_cell_and_wildcards() {
        let whole = |q| with(q, |o| o.whole_cell = true);
        assert!(whole("apple").is_match("Apple"));
        assert!(!whole("apple").is_match("Apple pie"));
        assert!(whole("a*e").is_match("apple"));
        assert!(!whole("a*e").is_match("apples"));
        assert!(whole("?pple").is_match("apple"));
        assert!(search("p?e").is_match("Apple pie"));
        assert!(search("2~*3").is_match("=2*3"));
        assert!(!search("2~*3").is_match("=2+3"));
        assert!(search("~?").is_match("why?"));
        assert!(!search("~?").is_match("why"));
        assert!(search("~~").is_match("a~b"));
    }

    #[test]
    fn replaces_every_match_literally() {
        assert_eq!(
            search("a").replace("Banana", "o").as_deref(),
            Some("Bonono")
        );
        assert_eq!(
            with("a", |o| o.match_case = true)
                .replace("AaA", "-")
                .as_deref(),
            Some("A-A")
        );
        assert_eq!(search("x").replace("Banana", "o"), None);
        // Wildcards take the longest run; the replacement is literal.
        assert_eq!(
            search("b*n").replace("a bun or a bin", "*").as_deref(),
            Some("a *")
        );
        assert_eq!(search("?n").replace("onion", "#").as_deref(), Some("#i#"));
        // Positions survive characters that change length when lower-cased.
        assert_eq!(search("i").replace("İi", "_").as_deref(), Some("__"));
        assert_eq!(
            with("pie", |o| o.whole_cell = true)
                .replace("Pie", "Tart")
                .as_deref(),
            Some("Tart")
        );
        assert_eq!(
            with("pie", |o| o.whole_cell = true).replace("Pies", "Tart"),
            None
        );
    }

    #[test]
    fn looks_in_formulas_or_values() {
        let mut book = book(&[("A1", "1200.5"), ("A2", "=A1*2"), ("A3", "total")]);
        let sheet = book.first_sheet();
        book.set_format(
            sheet,
            CellRange::single(at("A1")),
            crate::NumberFormat::new("$#,##0.00"),
        );
        let within = Within::Sheet(sheet);
        assert_eq!(names(&search("A1").find_all(&book, within)), ["A2"]);
        let values = |q| with(q, |o| o.look_in = LookIn::Values);
        assert_eq!(
            names(&values("A1").find_all(&book, within)),
            Vec::<String>::new()
        );
        assert_eq!(names(&values("2401").find_all(&book, within)), ["A2"]);
        assert_eq!(names(&values("$1,2").find_all(&book, within)), ["A1"]);
        assert_eq!(
            names(&search("$1,2").find_all(&book, within)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn steps_through_matches_in_order_wrapping() {
        let book = book(&[("A1", "x"), ("B1", "x"), ("A2", "x"), ("C3", "y")]);
        let sheet = book.first_sheet();
        let within = Within::Sheet(sheet);
        let here = |s: &str| Found { sheet, at: at(s) };

        let rows = search("x");
        let matches = rows.find_all(&book, within);
        assert_eq!(names(&matches), ["A1", "B1", "A2"]);
        let next = |from, forward| {
            rows.find_next(&book, within, here(from), forward)
                .map(|f| f.at.to_string())
        };
        assert_eq!(next("A1", true).as_deref(), Some("B1"));
        assert_eq!(
            next("C1", true).as_deref(),
            Some("A2"),
            "starts after any cell"
        );
        assert_eq!(
            next("A2", true).as_deref(),
            Some("A1"),
            "wraps to the start"
        );
        assert_eq!(next("A1", false).as_deref(), Some("A2"), "wraps to the end");
        assert_eq!(next("B1", false).as_deref(), Some("A1"));
        assert_eq!(rows.position(&book, &matches, here("A2")), Some(2));
        assert_eq!(rows.position(&book, &matches, here("C3")), None);

        let cols = with("x", |o| o.order = SearchOrder::ByColumns);
        assert_eq!(names(&cols.find_all(&book, within)), ["A1", "A2", "B1"]);
        assert_eq!(
            cols.find_next(&book, within, here("A2"), true)
                .map(|f| f.at),
            Some(at("B1"))
        );

        let only = search("y");
        assert_eq!(
            only.find_next(&book, within, here("C3"), true)
                .map(|f| f.at),
            Some(at("C3")),
            "the only match comes round again"
        );
        assert_eq!(search("z").find_next(&book, within, here("A1"), true), None);
    }

    /// Going from match to match finds what a step through all of them
    /// finds, from every cell, in both directions and orders.
    #[test]
    fn a_step_is_the_one_through_every_match() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let middle = book.add_sheet(None, Some(first)).unwrap();
        let empty = book.add_sheet(None, None).unwrap();
        let mut sheets = book.sheet_ids();
        for (n, sheet) in [first, middle].into_iter().enumerate() {
            for i in 0..40u32 {
                // Rows far apart, past the pages cells are kept in.
                let at = CellRef::new((i * 7 % 11) * 97, i * 5 % 7);
                let input = if (i + n as u32).is_multiple_of(3) {
                    "Hit"
                } else {
                    "no"
                };
                book.set_input(sheet, at, input).unwrap();
            }
        }
        sheets.push(empty);
        let mut steps = 0;
        for order in [SearchOrder::ByRows, SearchOrder::ByColumns] {
            for query in ["hit", "h?t", "nothing"] {
                let search = with(query, |o| o.order = order);
                let within = sheets.iter().map(|s| Within::Sheet(*s));
                for within in within.chain([Within::Book]) {
                    let all = search.find_all(&book, within);
                    let mut sorted = all.clone();
                    sorted.sort_by_key(|f| search.key(&book, *f));
                    assert_eq!(all, sorted);
                    for &sheet in &sheets {
                        for (row, col) in (0..6).flat_map(|r| (0..8).map(move |c| (r * 194, c))) {
                            let from = Found {
                                sheet,
                                at: CellRef::new(row, col),
                            };
                            for forward in [true, false] {
                                let want = search.step(&book, &all, from, forward);
                                assert_eq!(
                                    search.find_next(&book, within, from, forward),
                                    want.map(|i| all[i]),
                                    "{query} {order:?} {within:?} from {from:?}, {forward}"
                                );
                                steps += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(steps > 5_000);
    }

    /// A query without wildcards is compared by itself; it finds what the
    /// wildcards' way does.
    #[test]
    fn plain_queries_match_as_wildcards_do() {
        let texts = [
            "",
            "a",
            "aab",
            "AaB",
            "caab",
            "\u{130}i",
            "stra\u{df}e",
            "x aab",
            "aa",
        ];
        for query in ["a", "aab", "AAB", "i", "\u{130}", "\u{df}E", " ", "aa"] {
            for bits in 0..4 {
                let plain = with(query, |o| {
                    o.match_case = bits & 1 != 0;
                    o.whole_cell = bits & 2 != 0;
                });
                assert!(plain.plain.is_some());
                let wild = Search {
                    plain: None,
                    ..plain.clone()
                };
                for text in texts {
                    assert_eq!(
                        plain.is_match(text),
                        wild.is_match(text),
                        "{query} {text} {bits}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_search_for_every_match_can_be_given_up() {
        let book = book(&[("A1", "x"), ("B1", "x")]);
        let within = Within::Sheet(book.first_sheet());
        assert_eq!(search("x").find_all_while(&book, within, || false), None);
        let all = search("x").find_all_while(&book, within, || true);
        assert_eq!(all.map(|found| found.len()), Some(2));
    }

    #[test]
    fn searches_every_sheet_in_tab_order() {
        let mut book = book(&[("B2", "x")]);
        let first = book.first_sheet();
        let third = book.add_sheet(None, Some(first)).unwrap();
        let second = book.add_sheet(None, Some(first)).unwrap();
        book.set_input(second, at("A1"), "x").unwrap();
        book.set_input(third, at("C9"), "x").unwrap();
        let x = search("x");
        let found = x.find_all(&book, Within::Book);
        assert_eq!(
            found.iter().map(|f| f.sheet).collect::<Vec<_>>(),
            [first, second, third]
        );
        let from = Found {
            sheet: second,
            at: at("A1"),
        };
        assert_eq!(
            x.find_next(&book, Within::Book, from, true)
                .map(|f| f.sheet),
            Some(third)
        );
        let from = Found {
            sheet: third,
            at: at("C9"),
        };
        assert_eq!(
            x.find_next(&book, Within::Book, from, true),
            Some(Found {
                sheet: first,
                at: at("B2")
            })
        );
        assert_eq!(x.find_all(&book, Within::Sheet(second)).len(), 1);
    }

    #[test]
    fn replacements_rewrite_inputs_and_skip_broken_formulas() {
        let book = book(&[
            ("A1", "1"),
            ("A2", "=A1+1"),
            ("A3", "=SUM(A1:A2)"),
            ("B1", "A1 is the start"),
            ("B2", "a1"),
        ]);
        let sheet = book.first_sheet();
        let within = Within::Sheet(sheet);

        let r = search("A1").replacements(&book, within, "B9");
        assert_eq!(
            r.edits,
            [
                (sheet, at("B1"), "B9 is the start".to_owned()),
                (sheet, at("A2"), "=B9+1".to_owned()),
                (sheet, at("B2"), "B9".to_owned()),
                (sheet, at("A3"), "=SUM(B9:A2)".to_owned()),
            ]
        );
        assert!(r.invalid.is_empty());

        // "=A1+1" -> "=A1+(1" does not parse, so it is reported, not written.
        let r = search("+").replacements(&book, within, "+(");
        assert!(r.edits.is_empty());
        assert_eq!(
            r.invalid,
            [Found {
                sheet,
                at: at("A2")
            }]
        );
        assert!(matches!(
            search("+").replacement(&book, sheet, at("A2"), "+("),
            Some(Err(_))
        ));
        assert_eq!(search("zz").replacement(&book, sheet, at("A2"), "q"), None);

        // Replacing with the same text changes nothing.
        assert!(
            search("1")
                .replacements(&book, within, "1")
                .edits
                .is_empty()
        );
        // Replacing reads inputs even when the search looks in values.
        let values = with("A1", |o| o.look_in = LookIn::Values);
        assert_eq!(values.replacements(&book, within, "B9").edits.len(), 4);
    }

    #[test]
    fn find_and_replace_read_formulas_in_the_formula_language() {
        let book = book(&[
            ("A1", "=SUM(B1:B3)*1.5"),
            ("A2", "=IF(B1>0,\"SUM\",0)"),
            ("A3", "SUMME"),
            ("A4", "=NA()"),
        ]);
        let (sheet, within) = (book.first_sheet(), Within::Sheet(book.first_sheet()));
        let german = |q| with(q, |o| o.language = FormulaLocale::DeDe);
        // What the formula bar shows is what is found.
        assert_eq!(names(&german("SUMME(").find_all(&book, within)), ["A1"]);
        assert_eq!(names(&german("1,5").find_all(&book, within)), ["A1"]);
        assert_eq!(names(&german(";").find_all(&book, within)), ["A2"]);
        assert!(german("SUM(").find_all(&book, within).is_empty());
        // Text in quotes and plain text stay as typed.
        assert_eq!(names(&german("\"SUM\"").find_all(&book, within)), ["A2"]);
        assert_eq!(
            names(&german("summe").find_all(&book, within)),
            ["A1", "A3"]
        );
        // A replacement is typed in the language too, and stored invariant.
        assert_eq!(
            german("SUMME(").replacement(&book, sheet, at("A1"), "MITTELWERT("),
            Some(Ok("=AVERAGE(B1:B3)*1.5".to_owned()))
        );
        assert_eq!(
            german("1,5").replacement(&book, sheet, at("A1"), "2,5"),
            Some(Ok("=SUM(B1:B3)*2.5".to_owned()))
        );
        assert_eq!(
            german("summe").replacement(&book, sheet, at("A3"), "x;y"),
            Some(Ok("x;y".to_owned()))
        );
        let r = german("SUMME").replacements(&book, within, "PRODUKT");
        assert_eq!(r.edits.len(), 2);
        assert_eq!(r.edits[0].2, "=PRODUCT(B1:B3)*1.5");
        // Error values in what cells show are in the language as well.
        let values = |q| {
            with(q, |o| {
                o.look_in = LookIn::Values;
                o.language = FormulaLocale::DeDe;
            })
        };
        assert_eq!(names(&values("#NV").find_all(&book, within)), ["A4"]);
        assert!(values("#N/A").find_all(&book, within).is_empty());
        assert!(search("#N/A").find_all(&book, within).is_empty());
        assert_eq!(
            names(&with("#N/A", |o| o.look_in = LookIn::Values).find_all(&book, within)),
            ["A4"]
        );
    }
}
