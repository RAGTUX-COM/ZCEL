//! Review > Spelling (F7): one run of the check over a sheet, as Excel's
//! Spelling dialog makes it. What is checked and in which order was
//! measured from Excel 365 (2026-12-24): the text of shapes, the titles of
//! charts, the header and footer, then the cells by rows from the active
//! one, each with its note; at the end Excel asks whether to go on from
//! the beginning of the sheet. With several cells selected only those and
//! the objects are checked, with an object selected only that. Formulas,
//! what they give, threaded comments and hidden text of objects are not.
//!
//! Each change is one undoable step, one made by Change All too. (Excel
//! makes all the changes of a run one step.)

use std::collections::HashSet;
use std::ops::Range;

use zcel_core::chart::{AxisField, AxisPart, Chart};
use zcel_core::math::linear;
use zcel_core::print::{HeaderFooter, PageSetup, join_sections, split_sections};
use zcel_core::shape::ObjectKind;
use zcel_core::spelling::{Fault, Speller};
use zcel_core::{
    Book, CellInput, CellRange, CellRef, CellValue, DrawingId, DrawingKind, Found, MAX_COLS,
    MAX_ROWS, Note, SheetId, TextBuffer,
};
use zcel_io::shapes::{ShapeEdit, edited};

use super::GridState;
use super::drawings::DrawingStep;
use super::notes::NoteStep;

/// Something with text of its own that is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Cell(SheetId, CellRef),
    Note(SheetId, CellRef),
    /// A shape of a drawing by its place in it, 0 but in a group.
    Shape(SheetId, DrawingId, usize),
    /// A chart's title, or an axis's.
    Title(SheetId, DrawingId, Option<AxisPart>),
    /// One of a sheet's six headers and footers (see [`header`]), and its
    /// section.
    Header(SheetId, usize, usize),
}

const AXES: [AxisPart; 4] = [
    AxisPart::Category,
    AxisPart::Value,
    AxisPart::SecondaryCategory,
    AxisPart::SecondaryValue,
];

/// The headers, then the footers, each for all pages (or the odd ones),
/// the even ones and the first.
fn header(hf: &mut HeaderFooter, which: usize) -> &mut String {
    match which {
        0 => &mut hf.odd_header,
        1 => &mut hf.even_header,
        2 => &mut hf.first_header,
        3 => &mut hf.odd_footer,
        4 => &mut hf.even_footer,
        _ => &mut hf.first_footer,
    }
}

/// A section of a header with its codes (`&P`, `&"Arial,Bold"`) blotted
/// out by a sign words are cut at, each byte by one.
fn without_codes(section: &str) -> String {
    let mut out = String::new();
    let mut rest = section;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let code = &rest[at..];
        let mut after = code.chars().skip(1);
        let len = match after.next() {
            None => 1,
            Some('"') => code[2..].find('"').map_or(code.len(), |end| end + 3),
            Some('K' | 'k') => code.char_indices().nth(8).map_or(code.len(), |(i, _)| i),
            Some(c) if c.is_ascii_digit() => {
                code.len()
                    - code[1..]
                        .trim_start_matches(|c: char| c.is_ascii_digit())
                        .len()
            }
            Some(c) => 1 + c.len_utf8(),
        };
        out.extend(std::iter::repeat_n('=', len));
        rest = &code[len..];
    }
    out + rest
}

/// The text of a shape with its equations blotted out by a sign words are
/// cut at, each byte by one.
fn without_equations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        inside |= c == linear::ZONE_START || c == zcel_core::math::edit::ZONE_TREE;
        if inside {
            out.extend(std::iter::repeat_n('=', c.len_utf8()));
        } else {
            out.push(c);
        }
        inside &= c != linear::ZONE_END;
    }
    out
}

/// The text written in a chart as its title or an axis's; one read from a
/// cell is that cell's.
fn title(chart: &Chart, axis: Option<AxisPart>) -> Option<String> {
    let source = match axis {
        None => chart.title.as_ref(),
        Some(axis) => chart.axis(axis).title.as_ref(),
    }?;
    source.formula.is_none().then(|| source.input())
}

impl Place {
    /// What it says, `None` when it is gone.
    /// The text to check: what is no words (the codes of a header, an
    /// equation) blotted out, each byte by one.
    fn text(self, book: &Book) -> Option<String> {
        let text = self.written(book)?;
        Some(match self {
            Self::Shape(..) => without_equations(&text),
            Self::Header(..) => without_codes(&text),
            _ => text,
        })
    }

    /// The text as it is.
    fn written(self, book: &Book) -> Option<String> {
        match self {
            Self::Cell(sheet, at) => match book.get(sheet, at)? {
                CellValue::Text(text) => Some(text.clone()),
                _ => None,
            },
            Self::Note(sheet, at) => Some(book.note_at(sheet, at)?.text.clone()),
            Self::Shape(sheet, id, n) => {
                let DrawingKind::Shape(object) = &book.drawing(sheet, id)?.kind else {
                    return None;
                };
                let (mut at, mut text) = (0, None);
                object.visit(&mut |o| {
                    if let ObjectKind::Shape(shape) = &o.kind
                        && at == n
                        && shape.link.is_none()
                    {
                        text = shape.text.as_ref().map(|t| t.plain());
                    }
                    at += 1;
                });
                text
            }
            Self::Title(sheet, id, axis) => match &book.drawing(sheet, id)?.kind {
                DrawingKind::Chart(chart) => title(chart, axis),
                _ => None,
            },
            Self::Header(sheet, which, section) => {
                let mut hf = book.page_setup(sheet).header_footer.clone();
                Some(split_sections(header(&mut hf, which))[section].clone())
            }
        }
    }
}

/// Every place with text in the drawings of `sheet`, or in those of `only`.
fn objects(book: &Book, sheet: SheetId, only: &[DrawingId], out: &mut Vec<Place>) {
    for drawing in book.drawings(sheet) {
        let id = drawing.id;
        if !only.is_empty() && !only.contains(&id) {
            continue;
        }
        match &drawing.kind {
            DrawingKind::Shape(object) => {
                let mut n = 0;
                object.visit(&mut |_| {
                    out.push(Place::Shape(sheet, id, n));
                    n += 1;
                });
            }
            DrawingKind::Chart(_) => {
                out.push(Place::Title(sheet, id, None));
                out.extend(AXES.map(|axis| Place::Title(sheet, id, Some(axis))));
            }
            _ => {}
        }
    }
}

fn headers(book: &Book, sheet: SheetId, out: &mut Vec<Place>) {
    let hf = &book.page_setup(sheet).header_footer;
    for which in 0..6 {
        let used = match which % 3 {
            0 => true,
            1 => hf.different_odd_even,
            _ => hf.different_first,
        };
        if used {
            out.extend((0..3).map(|section| Place::Header(sheet, which, section)));
        }
    }
}

/// The cells with text of `range`, and the notes there, by rows.
fn cells(book: &Book, sheet: SheetId, range: CellRange, out: &mut Vec<Place>) {
    let mut notes = book
        .notes_in(sheet, range)
        .into_iter()
        .filter(|(_, note)| !note.threaded)
        .map(|(at, _)| at)
        .peekable();
    for (at, value) in book.values_in(sheet, range) {
        if !matches!(value, CellValue::Text(_))
            || book.is_formula(sheet, at)
            || book.kept_formula(sheet, at).is_some()
            || book.pivot_at(sheet, at).is_some()
            || book.data_table_at(sheet, at).is_some()
        {
            continue;
        }
        while let Some(note) = notes.next_if(|n| (n.row, n.col) < (at.row, at.col)) {
            out.push(Place::Note(sheet, note));
        }
        out.push(Place::Cell(sheet, at));
    }
    out.extend(notes.map(|at| Place::Note(sheet, at)));
}

/// Where the check stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// At a word: [`SpellCheck::stop`].
    Stop,
    /// At the end of the sheet, not begun at its beginning: Excel asks "Do
    /// you want to continue checking at the beginning of the sheet?".
    AskBeginning,
    Done,
}

/// The word stopped at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub fault: Fault,
    pub word: String,
    range: Range<usize>,
}

/// What pressing one of the dialog's buttons did, for Undo Last.
#[derive(Debug, Clone)]
struct Act {
    at: usize,
    from: usize,
    wrapped: bool,
    rules: usize,
    ignored: HashSet<String>,
    custom: HashSet<String>,
    /// Whether it is a step of the window's history too.
    stepped: bool,
    /// The page setups it changed, which are no steps to undo.
    setups: Vec<(SheetId, PageSetup)>,
}

type Edits = Vec<(Range<usize>, String)>;

/// One run of the check.
#[derive(Debug)]
pub struct SpellCheck {
    pub speller: Speller,
    places: Vec<Place>,
    /// Where among them the beginning of the sheet is, reached at the end.
    half: usize,
    /// Whether the check goes on past there.
    wrapped: bool,
    at: usize,
    from: usize,
    stop: Option<Stop>,
    /// What Change All was pressed on, and what for.
    rules: Vec<(String, String)>,
    acts: Vec<Act>,
}

impl SpellCheck {
    /// A check of what is selected in `state`, or of its sheet; `None` when
    /// an entry in progress cannot be finished.
    pub fn new(state: &mut GridState, speller: Speller) -> Option<Self> {
        if !state.commit() {
            return None;
        }
        let book = &state.book;
        let all = CellRange::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1));
        let mut sheets = state.grouped_sheets();
        if sheets.is_empty() {
            sheets.push(state.sheet());
        }
        // The sheet shown comes first; a protected one is left alone.
        sheets.sort_by_key(|s| *s != state.sheet());
        sheets.retain(|s| book.active_protection(*s).is_none());
        let selected = state.selected_drawings();
        let areas = state.areas();
        let active = state.active();
        let one = CellRange::single(active);
        let one = areas.len() == 1
            && (areas[0] == one || book.merge_at(state.sheet(), active) == Some(areas[0]));
        let (mut places, mut before) = (Vec::new(), Vec::new());
        for sheet in sheets {
            let shown = sheet == state.sheet();
            if shown && !selected.is_empty() {
                objects(book, sheet, &selected, &mut places);
                continue;
            }
            objects(book, sheet, &[], &mut places);
            if book.is_chart_sheet(sheet) || one {
                headers(book, sheet, &mut places);
            }
            if !one {
                for area in &areas {
                    cells(book, sheet, *area, &mut places);
                }
                continue;
            }
            let mut found = Vec::new();
            cells(book, sheet, all, &mut found);
            if shown {
                let begin = found.partition_point(|p| match p {
                    Place::Cell(_, at) | Place::Note(_, at) => {
                        (at.row, at.col) < (active.row, active.col)
                    }
                    _ => false,
                });
                let rest = found.split_off(begin);
                before = std::mem::replace(&mut found, rest);
            }
            places.append(&mut found);
        }
        let half = places.len();
        places.append(&mut before);
        Some(Self {
            speller,
            places,
            half,
            wrapped: false,
            at: 0,
            from: 0,
            stop: None,
            rules: Vec::new(),
            acts: Vec::new(),
        })
    }

    pub fn stop(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    /// Whether Undo Last has something to take back.
    pub fn can_undo(&self) -> bool {
        !self.acts.is_empty()
    }

    /// Whether changes made stand, which makes the dialog's Cancel read
    /// Close.
    pub fn changed(&self) -> bool {
        self.acts.iter().any(|a| a.stepped || !a.setups.is_empty())
    }

    /// One past the last place the check goes to without asking.
    fn limit(&self) -> usize {
        if self.wrapped {
            self.places.len()
        } else {
            self.half
        }
    }

    /// Goes on to the next wrong word and shows where it is.
    pub fn advance(&mut self, state: &mut GridState) -> Step {
        self.stop = None;
        while self.at < self.limit() {
            let place = self.places[self.at];
            let text = place.text(&state.book).unwrap_or_default();
            if let Some(found) = self.speller.next(&text, self.from.min(text.len())) {
                self.from = found.from;
                self.stop = Some(Stop {
                    fault: found.fault,
                    word: text[found.range.clone()].to_owned(),
                    range: found.range,
                });
                state.show_spelling_place(place);
                return Step::Stop;
            }
            self.at += 1;
            self.from = 0;
        }
        if self.at < self.places.len() {
            Step::AskBeginning
        } else {
            Step::Done
        }
    }

    fn act(&self) -> Act {
        Act {
            at: self.at,
            from: self.from,
            wrapped: self.wrapped,
            rules: self.rules.len(),
            ignored: self.speller.ignored.clone(),
            custom: self.speller.custom.clone(),
            stepped: false,
            setups: Vec::new(),
        }
    }

    /// Goes on from the beginning of the sheet, where what Change All was
    /// pressed on is changed too, as one step.
    pub fn go_on_from_beginning(&mut self, state: &mut GridState) -> Step {
        let mut act = self.act();
        self.wrapped = true;
        let edits = self.find(&state.book, &self.rules.clone());
        if !edits.is_empty() && state.write_spelling(&edits, &mut act) {
            self.acts.push(act);
        }
        self.advance(state)
    }

    pub fn ignore_once(&mut self, state: &mut GridState) -> Step {
        if let Some(stop) = &self.stop {
            self.acts.push(self.act());
            self.from = stop.range.end;
        }
        self.advance(state)
    }

    /// Passes over the word, written as it is, for the rest of the run.
    pub fn ignore_all(&mut self, state: &mut GridState) -> Step {
        if let Some(stop) = &self.stop {
            self.acts.push(self.act());
            self.speller.ignored.insert(stop.word.clone());
        }
        self.advance(state)
    }

    /// Puts the word into the custom dictionary, which the caller keeps
    /// (`speller.custom`).
    pub fn add(&mut self, state: &mut GridState) -> Step {
        if let Some(stop) = &self.stop {
            self.acts.push(self.act());
            self.speller.custom.insert(stop.word.clone());
        }
        self.advance(state)
    }

    /// Makes the word `with`; with nothing, takes it out.
    pub fn change(&mut self, state: &mut GridState, with: &str) -> Step {
        if let Some(stop) = &self.stop {
            let mut act = self.act();
            let start = stop.range.start;
            let edits = [(
                self.places[self.at],
                vec![(stop.range.clone(), with.to_owned())],
            )];
            if state.write_spelling(&edits, &mut act) {
                self.acts.push(act);
                self.from = start + with.len();
            }
        }
        self.advance(state)
    }

    /// Makes the word `with` here and wherever it comes after, written as
    /// it is here, as one step.
    pub fn change_all(&mut self, state: &mut GridState, with: &str) -> Step {
        if let Some(stop) = &self.stop {
            let mut act = self.act();
            let start = stop.range.start;
            let rule = (stop.word.clone(), with.to_owned());
            let edits = self.find(&state.book, std::slice::from_ref(&rule));
            if !edits.is_empty() && state.write_spelling(&edits, &mut act) {
                self.acts.push(act);
                self.from = start + with.len();
                self.rules.push(rule);
            }
        }
        self.advance(state)
    }

    /// The wrong words from here on that `rules` change.
    fn find(&mut self, book: &Book, rules: &[(String, String)]) -> Vec<(Place, Edits)> {
        let mut out = Vec::new();
        if rules.is_empty() {
            return out;
        }
        for at in self.at..self.limit() {
            let text = self.places[at].text(book).unwrap_or_default();
            // Most texts have none of the words.
            if !rules.iter().any(|(word, _)| text.contains(word.as_str())) {
                continue;
            }
            let mut from = if at == self.at { self.from } else { 0 };
            let mut edits = Edits::new();
            while let Some(found) = self.speller.next(&text, from) {
                from = found.range.end;
                let word = &text[found.range.clone()];
                if found.fault == Fault::Unknown
                    && let Some((_, with)) = rules.iter().rev().find(|(w, _)| w == word)
                {
                    edits.push((found.range, with.clone()));
                }
            }
            if !edits.is_empty() {
                out.push((self.places[at], edits));
            }
        }
        out
    }

    /// Takes back what the last button did and goes to its word again.
    pub fn undo_last(&mut self, state: &mut GridState) -> Step {
        if let Some(act) = self.acts.pop() {
            if act.stepped {
                state.undo();
            }
            state.put_page_setups(act.setups);
            self.at = act.at;
            self.from = act.from;
            self.wrapped = act.wrapped;
            self.rules.truncate(act.rules);
            self.speller.ignored = act.ignored;
            self.speller.custom = act.custom;
        }
        self.advance(state)
    }
}

/// `text` with `edits`, which are in order and apart.
fn replaced(text: &str, edits: &Edits) -> String {
    let mut out = text.to_owned();
    for (range, with) in edits.iter().rev() {
        out.replace_range(range.clone(), with);
    }
    out
}

/// What is to be put in a cell for `edits` to its text, its characters
/// keeping their formats.
fn cell_input(book: &Book, sheet: SheetId, at: CellRef, edits: &Edits) -> Option<CellInput> {
    if let Some(rich) = book.rich_text(sheet, at) {
        let mut buffer = TextBuffer::rich(rich);
        for (range, with) in edits.iter().rev() {
            buffer.replace(range.clone(), with);
        }
        let quoted = book.is_quoted(sheet, at);
        return buffer
            .rich_text()
            .map(|rich| CellInput::Rich(rich).marked(quoted));
    }
    let text = Place::Cell(sheet, at).text(book)?;
    let mark = match book.input(sheet, at)?.strip_suffix(text.as_str()) {
        Some("'") => "'",
        _ => "",
    };
    let input = CellInput::Typed(format!("{mark}{}", replaced(&text, edits)));
    Some(input.marked(book.is_quoted(sheet, at)))
}

impl GridState {
    /// Whether the sheet shown can be checked: not when it is protected.
    pub fn can_check_spelling(&self) -> bool {
        self.sheet_protection().is_none()
    }

    /// Selects and shows what the check stopped at.
    fn show_spelling_place(&mut self, place: Place) {
        match place {
            Place::Cell(sheet, at) | Place::Note(sheet, at) => {
                let _ = self.go_to(Found { sheet, at });
            }
            Place::Shape(sheet, id, _) | Place::Title(sheet, id, _) => {
                self.switch_sheet(sheet);
                self.select_drawing(Some(id));
            }
            Place::Header(sheet, ..) => self.switch_sheet(sheet),
        }
    }

    fn put_page_setups(&mut self, setups: Vec<(SheetId, PageSetup)>) {
        for (sheet, setup) in setups {
            self.book.set_page_setup(sheet, setup);
            self.revision += 1;
        }
    }

    /// Makes changes to texts as one undoable step, and says whether they
    /// were made. Those to headers are, as all of a page's setup, no step;
    /// `act` keeps what they were.
    fn write_spelling(&mut self, changes: &[(Place, Edits)], act: &mut Act) -> bool {
        if self.refuse_final() {
            return false;
        }
        let revision = self.revision;
        let done = self.one_step(|s| {
            let (mut inputs, mut notes, mut drawn) = (Vec::new(), Vec::new(), Vec::new());
            for change in changes {
                match change.0 {
                    Place::Cell(sheet, at) => inputs
                        .extend(cell_input(&s.book, sheet, at, &change.1).map(|i| (sheet, at, i))),
                    Place::Note(sheet, at) => notes.push((sheet, at, &change.1)),
                    Place::Shape(..) | Place::Title(..) => drawn.push(change),
                    Place::Header(..) => {}
                }
            }
            if !inputs.is_empty() {
                s.apply_entry(inputs, None);
            }
            if !notes.is_empty() {
                let before = NoteStep::capture(s);
                for (sheet, at, edits) in notes {
                    if let Some(note) = s.book.note_at(sheet, at).cloned() {
                        let text = replaced(&note.text, edits);
                        s.book.set_note(sheet, at, Some(Note { text, ..note }));
                    }
                }
                let undo_len = s.undo.len();
                s.record_notes(before, undo_len);
            }
            if !drawn.is_empty() {
                let before = DrawingStep::capture(s);
                for (place, edits) in drawn {
                    s.write_drawing(*place, edits);
                }
                s.record_drawings(before);
            }
            true
        });
        if !done {
            return false;
        }
        act.stepped = self.revision != revision;
        for (place, edits) in changes {
            let Place::Header(sheet, which, section) = *place else {
                continue;
            };
            let old = self.book.page_setup(sheet).clone();
            let mut setup = old.clone();
            let text = header(&mut setup.header_footer, which);
            let mut sections = split_sections(text);
            let edits = edits.iter().map(|(r, w)| (r.clone(), w.replace('&', "&&")));
            sections[section] = replaced(&sections[section], &edits.collect());
            *text = join_sections(&sections);
            self.book.set_page_setup(sheet, setup);
            self.revision += 1;
            if !act.setups.iter().any(|(s, _)| *s == sheet) {
                act.setups.push((sheet, old));
            }
        }
        act.stepped || !act.setups.is_empty()
    }

    fn write_drawing(&mut self, place: Place, edits: &Edits) {
        let Some(text) = place.written(&self.book) else {
            return;
        };
        let text = replaced(&text, edits);
        match place {
            Place::Shape(sheet, id, n) => {
                let new = self
                    .book
                    .drawing(sheet, id)
                    .and_then(|d| edited(d, &[ShapeEdit::TextOf(n, text)]));
                if let Some(new) = new {
                    self.book.set_drawing(sheet, new);
                }
            }
            Place::Title(sheet, id, axis) => {
                let Some(DrawingKind::Chart(chart)) = self.book.drawing(sheet, id).map(|d| &d.kind)
                else {
                    return;
                };
                let mut chart = Chart::clone(chart);
                match axis {
                    None => chart.set_title(&text),
                    Some(axis) => {
                        let _ = chart.set_axis_input(axis, AxisField::Title, &text);
                    }
                }
                self.book.set_chart(sheet, id, chart);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use zcel_core::SheetProtection;
    use zcel_core::chart::ChartType;
    use zcel_core::shape::gallery::by_label;
    use zcel_core::spelling::{Dictionary, SpellingOptions};
    use zcel_core::{RichText, RunFont, TextRun};

    use super::super::Rect;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Of a few words, so that a test says which are wrong.
    fn speller() -> Speller {
        let words = "the cat sat on a mat dog page one two sales";
        let dic = format!("20\n{}\n", words.replace(' ', "\n"));
        let dictionary = Dictionary::new("SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyz\n", &dic);
        Speller::new(
            Arc::new(dictionary.unwrap()),
            SpellingOptions::default(),
            HashSet::new(),
        )
    }

    fn put(s: &mut GridState, at: CellRef, text: &str) {
        s.book.apply_inputs(&[(s.sheet, at, text.into())]);
    }

    fn sheet(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, text) in cells {
            put(&mut s, at(cell), text);
        }
        s
    }

    fn check(s: &mut GridState) -> SpellCheck {
        SpellCheck::new(s, speller()).unwrap()
    }

    /// Every word the run stops at with Ignore Once, `?` for the question,
    /// which is answered with Yes.
    fn stops(s: &mut GridState) -> Vec<String> {
        let mut check = check(s);
        let mut out = Vec::new();
        let mut step = check.advance(s);
        loop {
            step = match step {
                Step::Stop => {
                    out.push(check.stop().unwrap().word.clone());
                    check.ignore_once(s)
                }
                Step::AskBeginning => {
                    out.push("?".into());
                    check.go_on_from_beginning(s)
                }
                Step::Done => return out,
            };
        }
    }

    fn input(s: &GridState, cell: &str) -> String {
        s.book
            .input(s.sheet(), at(cell))
            .map(|i| i.into_owned())
            .unwrap_or_default()
    }

    #[test]
    fn cells_go_by_rows_from_the_active_one() {
        let mut s = sheet(&[
            ("A1", "caat"),
            ("C1", "catt"),
            ("A2", "the maat"),
            ("B2", "=\"xqzt\"&\"x\""),
            ("C2", "42"),
            ("A3", "dogg dgo"),
        ]);
        assert_eq!(stops(&mut s), ["caat", "catt", "maat", "dogg", "dgo"]);
        // The active cell is left at the last word.
        assert_eq!(s.active(), at("A3"));
        s.select(at("C1"), false);
        assert_eq!(stops(&mut s), ["catt", "maat", "dogg", "dgo", "?", "caat"]);
    }

    #[test]
    fn only_the_cells_selected_are_checked_when_several_are() {
        let mut s = sheet(&[
            ("A1", "caat"),
            ("B1", "catt"),
            ("A2", "maat"),
            ("B2", "dogg"),
        ]);
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        assert_eq!(stops(&mut s), ["catt", "dogg"]);
    }

    #[test]
    fn a_change_is_one_step_to_undo() {
        let mut s = sheet(&[("A1", "the caat sat on the maat")]);
        let mut check = check(&mut s);
        assert_eq!(check.advance(&mut s), Step::Stop);
        assert_eq!(check.change(&mut s, "cat"), Step::Stop);
        assert_eq!(input(&s, "A1"), "the cat sat on the maat");
        assert_eq!(check.change(&mut s, "mat"), Step::Done);
        assert_eq!(input(&s, "A1"), "the cat sat on the mat");
        s.undo();
        assert_eq!(input(&s, "A1"), "the cat sat on the maat");
        s.undo();
        assert_eq!(input(&s, "A1"), "the caat sat on the maat");
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(input(&s, "A1"), "the cat sat on the maat");
    }

    #[test]
    fn change_all_is_one_step_and_goes_by_capitals() {
        let mut s = sheet(&[
            ("A1", "caat"),
            ("A2", "caat Caat caat"),
            ("A3", "caat"),
            ("A4", "caat"),
        ]);
        s.select(at("A2"), false);
        s.set_note("a caat").unwrap();
        let steps = s.undo.len();
        let mut check = check(&mut s);
        assert_eq!(check.advance(&mut s), Step::Stop);
        assert_eq!(check.change_all(&mut s, "cat"), Step::Stop);
        assert_eq!(check.stop().unwrap().word, "Caat");
        assert_eq!(input(&s, "A2"), "cat Caat cat");
        assert_eq!(input(&s, "A4"), "cat");
        assert_eq!(s.note_at(at("A2")).unwrap().text, "a cat");
        assert_eq!(s.undo.len(), steps + 1);
        // What is before is changed when the check comes to it.
        assert_eq!(input(&s, "A1"), "caat");
        assert_eq!(check.ignore_once(&mut s), Step::AskBeginning);
        assert_eq!(check.go_on_from_beginning(&mut s), Step::Done);
        assert_eq!(input(&s, "A1"), "cat");
        s.undo();
        s.undo();
        assert_eq!(input(&s, "A1"), "caat");
        assert_eq!(input(&s, "A2"), "caat Caat caat");
        assert_eq!(input(&s, "A3"), "caat");
        assert_eq!(s.note_at(at("A2")).unwrap().text, "a caat");
    }

    #[test]
    fn undo_last_goes_back_a_button_at_a_time() {
        let mut s = sheet(&[("A1", "caat"), ("A2", "caat maat"), ("A3", "dogg")]);
        let mut check = check(&mut s);
        check.advance(&mut s);
        assert!(!check.can_undo());
        check.ignore_all(&mut s);
        assert_eq!(check.stop().unwrap().word, "maat");
        check.change(&mut s, "mat");
        check.add(&mut s);
        assert!(check.speller.custom.contains("dogg"));
        assert!(check.changed());
        check.undo_last(&mut s);
        assert_eq!(check.stop().unwrap().word, "dogg");
        assert!(check.speller.custom.is_empty());
        check.undo_last(&mut s);
        assert_eq!(check.stop().unwrap().word, "maat");
        assert_eq!(input(&s, "A2"), "caat maat");
        assert_eq!(s.active(), at("A2"));
        assert!(!check.changed() && check.can_undo());
        check.undo_last(&mut s);
        assert_eq!(check.stop().unwrap().word, "caat");
        assert_eq!(s.active(), at("A1"));
        assert!(!check.can_undo());
    }

    #[test]
    fn a_word_said_twice_is_taken_out_and_its_space_left() {
        let mut s = sheet(&[("A1", "the the cat")]);
        let mut check = check(&mut s);
        check.advance(&mut s);
        assert_eq!(check.stop().unwrap().fault, Fault::Repeated);
        assert_eq!(check.change(&mut s, ""), Step::Done);
        assert_eq!(input(&s, "A1"), "the  cat");
    }

    #[test]
    fn a_change_keeps_the_formats_of_the_characters() {
        let bold = Some(RunFont {
            bold: true,
            ..RunFont::default()
        });
        let run = |text: &str, font: &Option<RunFont>| TextRun {
            text: text.into(),
            font: font.clone(),
        };
        let mut s = sheet(&[]);
        let rich = |word: &str| RichText {
            runs: vec![run("the ", &None), run(word, &bold), run(" sat", &None)],
            ..RichText::default()
        };
        let edit = (s.sheet(), at("A1"), CellInput::Rich(rich("caat")));
        s.apply_inputs_with(vec![edit], None);
        let mut check = check(&mut s);
        check.advance(&mut s);
        check.change(&mut s, "dog");
        let now = s.book.rich_text(s.sheet(), at("A1")).unwrap();
        assert_eq!(now.runs, rich("dog").runs);
    }

    #[test]
    fn text_written_with_an_apostrophe_stays_text() {
        let mut s = sheet(&[("A1", "'=caat")]);
        let mut check = check(&mut s);
        check.advance(&mut s);
        check.change(&mut s, "cat");
        assert_eq!(input(&s, "A1"), "'=cat");
        assert!(!s.book.is_formula(s.sheet(), at("A1")));
    }

    #[test]
    fn shapes_charts_and_headers_come_before_the_cells() {
        let mut s = sheet(&[("A1", "sales"), ("A2", "1"), ("B1", "dogg")]);
        let oval = by_label("Oval").unwrap();
        let rect = |x| Rect {
            x,
            y: 20.,
            w: 80.,
            h: 60.,
        };
        let mut ids = Vec::new();
        for (x, text) in [(10., "caat"), (150., "maat")] {
            assert!(s.insert_shape(oval, rect(x), (false, false)));
            let id = s.selected_drawing().unwrap().id;
            assert!(s.type_in_shape(id, text));
            ids.push(id);
        }
        s.select_drawings(&ids);
        assert!(s.group_drawings(None));
        s.select(at("A1"), false);
        s.insert_chart(ChartType::Column).unwrap();
        let (id, chart) = s.selected_chart().unwrap();
        let mut chart = Chart::clone(&chart);
        chart.set_title("onne");
        chart
            .set_axis_input(AxisPart::Value, AxisField::Title, "twwo")
            .unwrap();
        assert!(s.edit_chart(id, chart));
        // The chart is selected: it alone is checked.
        assert_eq!(stops(&mut s), ["onne", "twwo"]);
        let mut setup = s.page_setup().clone();
        setup.header_footer.odd_header = "&Lpagee &P&C&\"Arial,Bold\"&12sales salles".into();
        setup.header_footer.odd_footer = "&K00FF00paage&&".into();
        s.set_page_setup(setup);
        s.select(at("A1"), false);
        s.set_note("a mta").unwrap();
        let words = [
            "caat", "maat", "onne", "twwo", "pagee", "salles", "paage", "mta", "dogg",
        ];
        assert_eq!(stops(&mut s), words);

        s.select(at("A1"), false);
        let steps = s.undo.len();
        let mut check = check(&mut s);
        let mut step = check.advance(&mut s);
        while step == Step::Stop {
            step = check.change(&mut s, "cat");
        }
        assert_eq!(step, Step::Done);
        assert_eq!(s.undo.len(), steps + 6);
        s.select(at("A1"), false);
        assert_eq!(stops(&mut s), [""; 0]);
        let hf = &s.page_setup().header_footer;
        assert_eq!(hf.odd_header, "&Lcat &P&C&\"Arial,Bold\"&12sales cat");
        assert_eq!(hf.odd_footer, "&C&K00FF00cat&&");
        while check.can_undo() {
            check.undo_last(&mut s);
        }
        s.select(at("A1"), false);
        assert_eq!(stops(&mut s), words);
    }

    #[test]
    fn a_protected_sheet_and_a_final_book_are_left_alone() {
        let mut s = sheet(&[("A1", "caat")]);
        assert!(s.can_check_spelling());
        s.protect_sheet(SheetProtection::default(), "");
        assert!(!s.can_check_spelling());
        assert_eq!(stops(&mut s), [""; 0]);

        let mut s = sheet(&[("A1", "caat")]);
        s.set_final(true);
        let mut check = check(&mut s);
        check.advance(&mut s);
        assert_eq!(check.change(&mut s, "cat"), Step::Stop);
        assert!(s.take_refusal().is_some());
        assert_eq!(input(&s, "A1"), "caat");
    }

    #[test]
    fn every_sheet_of_a_group_is_checked() {
        let mut s = sheet(&[("A1", "caat")]);
        s.add_sheet();
        let second = s.sheet();
        put(&mut s, at("A1"), "maat");
        s.group_all_sheets();
        assert_eq!(stops(&mut s), ["maat", "caat"]);
        assert!(s.is_grouped());
        assert_ne!(s.sheet(), second);
    }

    #[test]
    fn a_large_sheet_is_checked_at_once() {
        let mut s = GridState::new(Book::new());
        for row in 0..50_000 {
            put(&mut s, CellRef::new(row, 0), "the cat sat on the mat");
        }
        let start = std::time::Instant::now();
        let mut check = check(&mut s);
        assert_eq!(check.advance(&mut s), Step::Done);
        assert!(start.elapsed().as_secs() < 120, "{:?}", start.elapsed());
    }
}
