//! Flash Fill: fills a column from an example or two of what it should
//! hold, by a program of pieces of the cells beside it.
//!
//! A program puts pieces together: text of its own, and parts of a row's
//! cells taken by what they are (the second word, what follows the last
//! `/`, the first three letters of a word), as they are or in another
//! case. Every program that makes the examples is a guess at what was
//! meant; the simplest ones are tried on the other rows, and when two
//! about as simple fill a row differently nothing is filled. A row's
//! programs can also go by what the row looks like, when no one program
//! makes all the examples.
//!
//! `flash_fill/excel.txt` holds what Excel's `Range.FlashFill` made of
//! the columns in tools/oracle/windows/flash-fill-cases.txt: what is
//! filled here is what Excel fills, but for the few columns the tests
//! name, and where the two would differ it is mostly left alone.

use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// The rows a program is chosen by; the others only have it run on them.
const SAMPLE: usize = 300;
/// The longest example taken.
const LONGEST: usize = 255;
/// How much work is put into finding a pattern, in [`Work`]'s steps. Long
/// cells in many columns give more ways to cut them than can be tried
/// while the window waits; no pattern is found then, as where there is
/// none. It is work that is counted, not time, for the same cells to be
/// filled the same on every computer.
const PATIENCE: u64 = 500_000_000;
/// The programs tried, simplest first.
const TRIED: usize = 600;
/// How much dearer a program may be and still cast doubt on the best.
const DOUBT: f32 = 0.24;

/// What it costs to go from a part of a cell to text of its own within a
/// word.
const INSIDE: f32 = 3.;

/// The work a pattern may still take: a step is about a character read.
struct Work {
    left: Cell<u64>,
}

impl Work {
    fn new(steps: u64) -> Self {
        Self {
            left: Cell::new(steps),
        }
    }

    /// Takes steps for what is done next; `None` once there are not
    /// enough, and from then on.
    fn take(&self, steps: usize) -> Option<()> {
        let left = self.left.get().checked_sub(steps as u64);
        self.left.set(left.unwrap_or(0));
        left.filter(|left| *left > 0).map(|_| ())
    }

    fn is_out(&self) -> bool {
        self.left.get() == 0
    }
}

/// The steps of making a text of its own, beside those of its characters.
const ALLOCATED: usize = 16;

/// The ways a cell divides into parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Runs without spaces.
    Spaced,
    Letters,
    Digits,
    /// A number with its thousands and decimals.
    Number,
    /// Letters and digits.
    Word,
    /// What stands between this character and the next one, trimmed.
    Between(char),
    /// What stands between any punctuation, trimmed.
    Phrase,
}

/// A part of a cell. Parts are counted from the first (0, 1, …) or from
/// the last (-1, -2, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Whole,
    One(Class, i32),
    /// From one part to another, with what is between them.
    Range(Class, i32, i32),
    /// The first characters of a part.
    Start(Class, i32, usize),
    /// Characters by their place, in cells all of one length.
    Slice(usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Kept,
    Upper,
    Lower,
    Proper,
}

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Cell(usize, Part, Case),
}

/// The byte ranges of a cell's parts.
fn parts(text: &str, class: Class) -> Vec<(usize, usize)> {
    let runs = |of: &dyn Fn(char) -> bool| {
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut inside = false;
        for (i, c) in text.char_indices() {
            if of(c) {
                let end = i + c.len_utf8();
                match found.last_mut() {
                    Some(last) if inside => last.1 = end,
                    _ => found.push((i, end)),
                }
            }
            inside = of(c);
        }
        found
    };
    let trimmed = |(start, end): (usize, usize)| {
        let part = &text[start..end];
        let start = start + part.len() - part.trim_start().len();
        (start, start + part.trim().len())
    };
    match class {
        Class::Spaced => runs(&|c| !c.is_whitespace()),
        Class::Letters => runs(&char::is_alphabetic),
        Class::Digits => runs(&|c| c.is_ascii_digit()),
        Class::Word => runs(&char::is_alphanumeric),
        Class::Phrase => runs(&|c| c.is_alphanumeric() || c.is_whitespace())
            .into_iter()
            .map(trimmed)
            .filter(|(start, end)| start < end)
            .collect(),
        Class::Between(mark) => {
            let mut found = Vec::new();
            let mut start = 0;
            for (i, _) in text.match_indices(mark) {
                found.push(trimmed((start, i)));
                start = i + mark.len_utf8();
            }
            if start > 0 {
                found.push(trimmed((start, text.len())));
            }
            found
        }
        Class::Number => {
            let bytes = text.as_bytes();
            let mut found: Vec<(usize, usize)> = Vec::new();
            for run in runs(&|c| c.is_ascii_digit()) {
                let (start, end) = run;
                match found.last_mut() {
                    Some(last)
                        if last.1 + 1 == start
                            && (bytes[last.1] == b','
                                && end - start == 3
                                && !text[last.0..last.1].contains('.')
                                || bytes[last.1] == b'.'
                                    && !text[last.0..last.1].contains('.')) =>
                    {
                        last.1 = end;
                    }
                    _ => found.push(run),
                }
            }
            found
        }
    }
}

fn nth(parts: &[(usize, usize)], k: i32) -> Option<(usize, usize)> {
    let at = if k < 0 { parts.len() as i32 + k } else { k };
    usize::try_from(at).ok().and_then(|i| parts.get(i).copied())
}

impl Part {
    /// This part of `text`; `None` when the text has no such part.
    fn of(self, text: &str) -> Option<&str> {
        let (start, end) = match self {
            Self::Whole => return Some(text.trim()),
            Self::One(class, k) => nth(&parts(text, class), k)?,
            Self::Range(class, from, to) => {
                let parts = parts(text, class);
                (nth(&parts, from)?.0, nth(&parts, to)?.1)
            }
            Self::Start(class, k, n) => {
                let (start, end) = nth(&parts(text, class), k)?;
                let (last, c) = text[start..end].char_indices().nth(n - 1)?;
                (start, start + last + c.len_utf8())
            }
            Self::Slice(from, to) => {
                let mut places = text.char_indices().map(|(i, _)| i).chain([text.len()]);
                let start = places.nth(from)?;
                (start, places.nth(to - from - 1)?)
            }
        };
        text.get(start..end).filter(|t| !t.is_empty())
    }

    fn cost(self) -> f32 {
        fn class_cost(class: Class) -> f32 {
            match class {
                Class::Spaced | Class::Between(_) => 1.,
                Class::Digits | Class::Number => 1.2,
                Class::Phrase => 1.3,
                Class::Letters | Class::Word => 1.55,
            }
        }
        fn place(k: i32) -> f32 {
            match k {
                0 => 0.,
                -1 => 0.1,
                1.. => 0.1 + 0.5 * k as f32,
                _ => 0.2 + 0.5 * (-k - 1) as f32,
            }
        }
        match self {
            Self::Whole => 0.5,
            Self::One(class, k) => class_cost(class) + place(k),
            Self::Range(class, from, to) => class_cost(class) + 0.8 + place(from) + place(to),
            Self::Start(class, k, n) => class_cost(class) + 0.8 + place(k) + 0.1 * n.min(4) as f32,
            Self::Slice(..) => 2.5,
        }
    }
}

fn proper(text: &str) -> String {
    let mut inside = false;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if inside {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        inside = c.is_alphabetic();
    }
    out
}

impl Case {
    fn of(self, text: &str) -> String {
        match self {
            Self::Kept => text.to_owned(),
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
            Self::Proper => proper(text),
        }
    }

    fn cost(self) -> f32 {
        match self {
            Self::Kept => 0.,
            _ => 0.5,
        }
    }
}

impl Piece {
    fn run(&self, row: &[String]) -> Option<String> {
        match self {
            Self::Text(t) => Some(t.clone()),
            Self::Cell(col, part, case) => {
                let text = row.get(*col)?;
                part.of(text).map(|t| case.of(t))
            }
        }
    }
}

fn text_cost(text: &str) -> f32 {
    let count = text.chars().count() as f32;
    if text.chars().any(char::is_alphanumeric) {
        1.5 + 2. * count
    } else {
        0.3 + 0.05 * count
    }
}

/// The parts of `text` worth trying.
fn candidates(text: &str, slices: bool) -> Vec<Part> {
    let mut classes = vec![
        Class::Spaced,
        Class::Letters,
        Class::Digits,
        Class::Number,
        Class::Word,
        Class::Phrase,
    ];
    for c in text.chars() {
        if !c.is_alphanumeric() && !c.is_whitespace() && !classes.contains(&Class::Between(c)) {
            classes.push(Class::Between(c));
        }
    }
    let mut all = vec![Part::Whole];
    for class in classes {
        let parts = parts(text, class);
        let n = parts.len() as i32;
        // A long cell is taken from either end only.
        let near = |i: &i32| *i < 8 || n - *i <= 8;
        for i in (0..n).filter(near) {
            let (start, end) = parts[i as usize];
            let letters = text[start..end].chars().count();
            for k in [i, i - n] {
                all.push(Part::One(class, k));
                if matches!(class, Class::Spaced | Class::Letters) {
                    all.extend((1..letters.min(5)).map(|len| Part::Start(class, k, len)));
                    // A word of one letter is its own first letter.
                    if letters == 1 {
                        all.push(Part::Start(class, k, 1));
                    }
                }
            }
            all.push(Part::Range(class, i, i - n));
            for j in (i + 1..n).filter(near) {
                for (from, to) in [(i, j), (i, j - n), (i - n, j), (i - n, j - n)] {
                    all.push(Part::Range(class, from, to));
                }
            }
        }
    }
    if slices {
        let n = text.chars().count().min(32);
        for from in 0..n {
            all.extend((from + 1..=n).map(|to| Part::Slice(from, to)));
        }
    }
    all
}

/// A piece that makes characters `start..end` of the first example.
struct Edge {
    end: usize,
    cost: f32,
    piece: Piece,
    /// What it makes of each row of the sample.
    makes: Vec<String>,
}

/// A program half made, for the search: cheapest first, by what it cost
/// and the least the rest can cost.
struct Path {
    bound: f32,
    cost: f32,
    at: usize,
    edges: Vec<(usize, usize)>,
}

impl PartialEq for Path {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Path {}
impl PartialOrd for Path {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Path {
    fn cmp(&self, other: &Self) -> Ordering {
        // The heap gives its greatest.
        (other.bound.total_cmp(&self.bound))
            .then(other.edges.len().cmp(&self.edges.len()))
            .then_with(|| other.edges.cmp(&self.edges))
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// Whether `output` has nothing of the row: text to repeat as it is.
/// One that has only the row's letters, or starts as a word of it, may
/// have been made of them in a way not known here.
fn unrelated(output: &str, row: &[String]) -> bool {
    let digits = |t: &str| t.chars().any(|c| c.is_ascii_digit());
    let output = output.to_lowercase();
    if !output.contains(char::is_alphanumeric) {
        return true;
    }
    let numbers = digits(&output);
    row.iter().all(|cell| {
        let cell = cell.to_lowercase();
        !(numbers && digits(&cell))
            && !output
                .chars()
                .filter(|c| c.is_alphanumeric())
                .all(|c| cell.contains(c))
            && words(&output).all(|w| words(&cell).all(|c| !starts_alike(w, c)))
    })
}

fn starts_alike(a: &str, b: &str) -> bool {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b);
    same.count() >= 3.min(a.chars().count())
}

/// Marks inside a word or number: an example with one and a row without
/// (or the other way round) are not cut alike.
fn marked(text: &str) -> bool {
    let c: Vec<char> = text.chars().collect();
    c.windows(3).any(|w| {
        w[0].is_alphanumeric()
            && w[2].is_alphanumeric()
            && !w[1].is_alphanumeric()
            && !w[1].is_whitespace()
    })
}

/// The program for `rows`, of which `examples` gives some outputs by row.
/// None is found either where `work` runs out.
fn learn(rows: &[&[String]], examples: &[(usize, &str)], work: &Work) -> Option<Vec<Piece>> {
    let &(first, output) = examples.first()?;
    let chars: Vec<char> = output.chars().collect();
    let n = chars.len();
    if n == 0 || n > LONGEST {
        return None;
    }
    let mut edges: Vec<Vec<Edge>> = (0..n).map(|_| Vec::new()).collect();
    for (col, cell) in rows[first].iter().enumerate() {
        if cell.trim().is_empty() {
            continue;
        }
        let length = cell.chars().count();
        let slices = rows
            .iter()
            .all(|r| r.get(col).is_some_and(|c| c.chars().count() == length));
        for part in candidates(cell, slices) {
            work.take(cell.len())?;
            let Some(text) = part.of(cell) else {
                continue;
            };
            let mut seen: Vec<String> = Vec::new();
            for case in [Case::Kept, Case::Upper, Case::Lower, Case::Proper] {
                let made = case.of(text);
                if made.is_empty() || seen.contains(&made) {
                    continue;
                }
                let wanted: Vec<char> = made.chars().collect();
                work.take(n + wanted.len())?;
                seen.push(made);
                let places: Vec<usize> = (0..n)
                    .filter(|&i| chars[i..].starts_with(&wanted))
                    .collect();
                if places.is_empty() {
                    continue;
                }
                let piece = Piece::Cell(col, part, case);
                let mut makes = Vec::with_capacity(rows.len());
                for row in rows {
                    // Each piece made is a text of its own.
                    work.take(ALLOCATED + row.get(col).map_or(0, String::len))?;
                    match piece.run(row) {
                        Some(made) => makes.push(made),
                        None => break,
                    }
                }
                if makes.len() < rows.len() {
                    continue;
                }
                let cost = part.cost() + case.cost();
                for start in places {
                    let end = start + wanted.len();
                    work.take(edges[start].len() + ALLOCATED * rows.len())?;
                    let known = edges[start]
                        .iter_mut()
                        .find(|e| e.end == end && e.makes == makes);
                    match known {
                        Some(edge) if edge.cost <= cost => {}
                        Some(edge) => {
                            edge.cost = cost;
                            edge.piece = piece.clone();
                        }
                        None => edges[start].push(Edge {
                            end,
                            cost,
                            piece: piece.clone(),
                            makes: makes.clone(),
                        }),
                    }
                }
            }
        }
    }
    for start in 0..n {
        for end in start + 1..=n {
            let text: String = chars[start..end].iter().collect();
            edges[start].push(Edge {
                end,
                cost: text_cost(&text),
                piece: Piece::Text(text),
                makes: Vec::new(),
            });
        }
    }

    // The least it takes to make the rest from each place.
    let mut rest = vec![f32::INFINITY; n + 1];
    rest[n] = 0.;
    for at in (0..n).rev() {
        rest[at] = edges[at]
            .iter()
            .map(|e| e.cost + rest[e.end])
            .fold(f32::INFINITY, f32::min);
    }
    let makes = |path: &Path, row: usize| {
        let mut made = String::new();
        for &(at, i) in &path.edges {
            let edge = &edges[at][i];
            match &edge.piece {
                Piece::Text(t) => made.push_str(t),
                Piece::Cell(..) => made.push_str(&edge.makes[row]),
            }
        }
        made
    };
    let mut heap = BinaryHeap::from([Path {
        bound: rest[0],
        cost: 0.,
        at: 0,
        edges: Vec::new(),
    }]);
    let mut best: Option<(Path, Vec<String>)> = None;
    let mut tried = 0;
    let mut steps = 0;
    while let Some(path) = heap.pop() {
        steps += 1;
        if let Some((best, _)) = &best
            && path.bound > best.cost + DOUBT
        {
            break;
        }
        if tried == TRIED || steps == TRIED * 10 {
            break;
        }
        if path.at < n {
            for (i, edge) in edges[path.at].iter().enumerate() {
                let text = |&(at, i): &(usize, usize)| matches!(edges[at][i].piece, Piece::Text(_));
                // Text after text is one text.
                if matches!(edge.piece, Piece::Text(_)) && path.edges.last().is_some_and(text) {
                    continue;
                }
                // A letter of a cell in the middle of a word is chance.
                let inside = path.edges.last().is_some_and(text)
                    != matches!(edge.piece, Piece::Text(_))
                    && path.at > 0
                    && chars[path.at - 1].is_alphabetic()
                    && chars[path.at].is_alphabetic();
                let cost = path.cost + edge.cost + if inside { INSIDE } else { 0. };
                work.take(ALLOCATED + path.edges.len())?;
                let mut edges = path.edges.clone();
                edges.push((path.at, i));
                heap.push(Path {
                    bound: cost + rest[edge.end],
                    cost,
                    at: edge.end,
                    edges,
                });
            }
            continue;
        }
        tried += 1;
        work.take(ALLOCATED * rows.len() * path.edges.len())?;
        if examples.iter().any(|(r, o)| makes(&path, *r) != *o) {
            continue;
        }
        let made: Vec<String> = (0..rows.len()).map(|r| makes(&path, r)).collect();
        match &best {
            None => best = Some((path, made)),
            // As simple, and not the same: no telling which was meant.
            Some((_, other)) if *other != made => return None,
            Some(_) => {}
        }
    }
    let (path, _) = best?;
    let pieces: Vec<Piece> = path
        .edges
        .iter()
        .map(|&(at, i)| edges[at][i].piece.clone())
        .collect();
    sure(&pieces, rows, examples).then_some(pieces)
}

/// Whether a program can be trusted with the rows: text alone says
/// nothing of a row it shares something with, and a part should look in
/// every row as it does in an example.
fn sure(pieces: &[Piece], rows: &[&[String]], examples: &[(usize, &str)]) -> bool {
    if let [Piece::Text(text)] = pieces {
        return examples.iter().all(|(r, _)| unrelated(text, rows[*r]));
    }
    let whole = |p: &Piece| matches!(p, Piece::Cell(_, Part::Whole, _));
    for piece in pieces {
        let (col, part, case) = match piece {
            Piece::Cell(col, part, case) => (col, part, case),
            // Digits beside digits of the row may be a sum or a rounding.
            Piece::Text(t) => {
                let digit = |c: char| c.is_ascii_digit();
                let row = rows[examples[0].0];
                if t.contains(digit)
                    && row.iter().any(|c| c.contains(digit))
                    && !pieces.iter().any(whole)
                {
                    return false;
                }
                continue;
            }
        };
        let of = |r: usize| part.of(&rows[r][*col]).unwrap_or_default();
        // Excel takes a small letter of a capital as text of its own.
        let letter = matches!(part, Part::Start(_, _, 1)) && *case == Case::Lower;
        if letter && examples.iter().all(|(r, _)| of(*r) == of(examples[0].0)) {
            return false;
        }
        let any = matches!(part, Part::Whole | Part::One(Class::Number, _));
        if !any
            && examples.iter().all(|(r, _)| marked(of(*r)))
            && (0..rows.len()).any(|r| !marked(of(r)))
        {
            return false;
        }
        // Nor is it certain that a name with a hyphen is one word.
        if let Part::One(Class::Spaced, k) | Part::Start(Class::Spaced, k, _) = part {
            let word = |r: usize| Part::One(Class::Spaced, *k).of(&rows[r][*col]);
            let has = |r: usize| word(r).is_some_and(marked);
            if !examples.iter().any(|(r, _)| has(*r)) && (0..rows.len()).any(has) {
                return false;
            }
        }
    }
    true
}

/// What rows are told apart by when one program does not make them all.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sort {
    Has(char),
    Words,
}

impl Sort {
    fn of(self, row: &[String]) -> usize {
        match self {
            Self::Has(c) => usize::from(row.iter().any(|t| t.contains(c))),
            Self::Words => row.iter().map(|t| t.split_whitespace().count()).sum(),
        }
    }
}

/// A program for each kind of row.
struct Program {
    sort: Option<Sort>,
    programs: HashMap<usize, Vec<Piece>>,
}

impl Program {
    fn run(&self, row: &[String]) -> Option<String> {
        let kind = self.sort.map_or(0, |s| s.of(row));
        let pieces = self.programs.get(&kind)?;
        pieces.iter().map(|p| p.run(row)).collect()
    }
}

fn learn_by(
    sort: Sort,
    rows: &[&[String]],
    examples: &[(usize, &str)],
    work: &Work,
) -> Option<Program> {
    let mut kinds: Vec<(usize, Vec<usize>)> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let kind = sort.of(row);
        match kinds.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, of)) => of.push(r),
            None => kinds.push((kind, vec![r])),
        }
    }
    if kinds.len() < 2 {
        return None;
    }
    let mut programs = HashMap::new();
    for (kind, of) in kinds {
        let own: Vec<&[String]> = of.iter().map(|&r| rows[r]).collect();
        let given: Vec<(usize, &str)> = of
            .iter()
            .enumerate()
            .filter_map(|(at, r)| Some((at, examples.iter().find(|(e, _)| e == r)?.1)))
            .collect();
        let program = learn(&own, &given, work)?;
        // A kind of its own for one example is an exception, not a rule.
        if given.len() == own.len() && !program.iter().any(|p| matches!(p, Piece::Cell(..))) {
            return None;
        }
        programs.insert(kind, program);
    }
    Some(Program {
        sort: Some(sort),
        programs,
    })
}

/// What Flash Fill makes of the rows without an example: `rows` holds
/// the text of the cells beside the column, `examples` what the column
/// itself shows, with `None` for a cell to fill. The answer has `None`
/// for the examples and for the rows with nothing in them; it is `None`
/// altogether when there is no telling what was meant.
pub fn flash_fill(
    rows: &[Vec<String>],
    examples: &[Option<String>],
) -> Option<Vec<Option<String>>> {
    fill(rows, examples, &Work::new(PATIENCE))
}

fn fill(
    rows: &[Vec<String>],
    examples: &[Option<String>],
    work: &Work,
) -> Option<Vec<Option<String>>> {
    let empty = |row: &[String]| row.iter().all(|t| t.trim().is_empty());
    let mut sample: Vec<&[String]> = Vec::new();
    let mut given: Vec<(usize, &str)> = Vec::new();
    let mut others = 0;
    for (row, example) in rows.iter().zip(examples) {
        if empty(row) {
            continue;
        }
        match example {
            Some(example) if given.len() < SAMPLE => given.push((sample.len(), example.trim())),
            None if others < SAMPLE => others += 1,
            _ => continue,
        }
        sample.push(row);
    }
    if others == 0 {
        return None;
    }
    let program = match learn(&sample, &given, work) {
        Some(pieces) => Program {
            sort: None,
            programs: HashMap::from([(0, pieces)]),
        },
        None if given.len() < 2 || work.is_out() => return None,
        None => {
            let mut sorts = vec![Sort::Words];
            for c in given
                .iter()
                .flat_map(|(r, _)| sample[*r])
                .flat_map(|t| t.chars())
            {
                let sort = Sort::Has(c);
                if !c.is_alphanumeric() && !c.is_whitespace() && !sorts.contains(&sort) {
                    sorts.push(sort);
                }
            }
            let mut found: Option<(Program, Vec<Option<String>>)> = None;
            for sort in sorts {
                let Some(program) = learn_by(sort, &sample, &given, work) else {
                    // What was left untried could have filled a row
                    // another way.
                    if work.is_out() {
                        return None;
                    }
                    continue;
                };
                let made = sample.iter().map(|r| program.run(r)).collect();
                match &found {
                    None => found = Some((program, made)),
                    Some((_, other)) if *other != made => return None,
                    Some(_) => {}
                }
            }
            found?.0
        }
    };
    let filled: Vec<Option<String>> = rows
        .iter()
        .zip(examples)
        .map(|(row, example)| match example {
            None if !empty(row) => program.run(row),
            _ => None,
        })
        .collect();
    filled.iter().any(Option::is_some).then_some(filled)
}

#[cfg(test)]
mod tests;
