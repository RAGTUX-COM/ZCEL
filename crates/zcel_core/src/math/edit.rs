//! An equation while it is typed in: the tree written out on one line,
//! so that the caret, the selection and the keys of a text field work in
//! it as they do in text, and every place the caret can stand is a place
//! in the tree.
//!
//! The letters of a row stand as themselves. A structure is a mark that
//! opens it, a few characters that say which it is, a mark that ends
//! those, its rows with a mark between each two, and a mark that closes
//! it: all of them characters no file's text may hold (those Unicode keeps
//! for a program's own use, and some at the end of its last private plane;
//! the first is where fonts of icons have theirs). What a file or the
//! clipboard has of them all the same is left out ([`cleaned`]). Letters set otherwise than an equation sets them by
//! itself (upright by hand, ordinary text) are such a structure too, of
//! one row that holds only letters. Nothing the tree says is lost on the
//! way there and back, which the linear form cannot promise.
//!
//! In the text of a shape such an equation stands between [`ZONE_TREE`]
//! and [`linear::ZONE_END`]; one between [`linear::ZONE_START`] and that
//! end is in linear form, to be built up as a whole.

use std::ops::Range;

use super::linear::{self, Typed, ZONE_END, ZONE_START};
use super::{
    Element, Equation, Face, FractionKind, MAX_COLUMNS, MAX_DEPTH, MAX_ELEMENTS, Row, Run, Style,
};
use crate::TextBuffer;

/// Starts an equation written as its tree in the text of a shape.
pub const ZONE_TREE: char = '\u{FFFA}';

const OPEN: char = '\u{FDD0}';
const HEAD_END: char = '\u{FDD1}';
const SEP: char = '\u{FDD2}';
const CLOSE: char = '\u{FDD3}';
/// A delimiter that is not drawn.
const NONE: char = '\u{FDD4}';
/// Where the styles of letters start: the style is added to it.
const STYLE: u32 = 0x10_FE00;

/// Whether a character is one of the marks a tree is written with.
pub fn is_structure_mark(c: char) -> bool {
    matches!(c, OPEN | HEAD_END | SEP | CLOSE | NONE)
        || (STYLE..STYLE + 0x100).contains(&u32::from(c))
}

/// Whether a character starts or ends an equation in the text of a shape.
pub fn is_zone_mark(c: char) -> bool {
    matches!(c, ZONE_START | ZONE_TREE | ZONE_END)
}

/// `text` from outside (a file, the clipboard) without the characters an
/// equation is marked with, which would be taken for one, and without
/// those XML has no way to write.
pub fn cleaned(text: &str) -> String {
    let own = |c: char| matches!(c, '\u{FDD0}'..='\u{FDEF}');
    text.chars().filter(|c| is_text(*c) && !own(*c)).collect()
}

/// Whether a character may be in the text of a shape beside equations.
pub fn is_text(c: char) -> bool {
    let line = matches!(c, '\n' | '\r' | '\t');
    !is_structure_mark(c)
        && !is_zone_mark(c)
        && (line || c >= ' ')
        && !matches!(c, '\u{FFFE}' | '\u{FFFF}')
}

/// The text an equation is while its shape is typed in: its tree between
/// the marks.
pub fn zone(equation: &Equation) -> String {
    format!("{ZONE_TREE}{}{ZONE_END}", encode(&equation.row))
}

// ---- In a file of zcel's own -----------------------------------------------

/// What comes before a sign that stands for itself in [`spelled`] text.
const ESCAPE: char = '~';

/// A row's line in characters a file of zcel's own sources can hold and
/// a person can read: `{` opens a structure, `|` ends its head, `;`
/// parts its rows and `}` closes it; `~0` is a delimiter not drawn,
/// `~s` with a number in hexadecimal and a point is a style, and `~`
/// before one of these signs is the sign itself.
pub fn spelled(line: &str) -> String {
    let mut out = String::new();
    for c in line.chars() {
        match c {
            OPEN => out.push('{'),
            HEAD_END => out.push('|'),
            SEP => out.push(';'),
            CLOSE => out.push('}'),
            NONE => out.push_str("~0"),
            '{' | '|' | ';' | '}' | ESCAPE => out.extend([ESCAPE, c]),
            c if is_structure_mark(c) => {
                out.push_str(&format!("~s{:x}.", u32::from(c) - STYLE));
            }
            c => out.push(c),
        }
    }
    out
}

/// The line [`spelled`] wrote. What is not as that writes it is left out.
pub fn unspelled(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(OPEN),
            '|' => out.push(HEAD_END),
            ';' => out.push(SEP),
            '}' => out.push(CLOSE),
            ESCAPE => match chars.next() {
                Some('0') => out.push(NONE),
                Some('s') => {
                    let digits: String = chars.by_ref().take_while(|c| *c != '.').collect();
                    let style = u32::from_str_radix(&digits, 16).ok().filter(|b| *b < 0x100);
                    out.extend(style.and_then(|b| char::from_u32(STYLE + b)));
                }
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

// ---- Writing ---------------------------------------------------------------

/// A row on one line.
pub fn encode(row: &Row) -> String {
    let mut out = String::new();
    write_row(row, &mut out);
    out
}

fn style_char(style: Style) -> char {
    let face = match style.face {
        Face::Roman => 0,
        Face::Script => 1,
        Face::Fraktur => 2,
        Face::DoubleStruck => 3,
        Face::SansSerif => 4,
        Face::Monospace => 5,
    };
    let bits = u32::from(style.italic)
        | u32::from(style.bold) << 1
        | u32::from(style.normal) << 2
        | u32::from(style.literal) << 3
        | face << 4;
    char::from_u32(STYLE + bits).unwrap_or(NONE)
}

fn style_of(c: char) -> Option<Style> {
    let bits = u32::from(c).checked_sub(STYLE).filter(|b| *b < 0x60)?;
    Some(Style {
        italic: bits & 1 != 0,
        bold: bits & 2 != 0,
        normal: bits & 4 != 0,
        literal: bits & 8 != 0,
        face: match bits >> 4 {
            1 => Face::Script,
            2 => Face::Fraktur,
            3 => Face::DoubleStruck,
            4 => Face::SansSerif,
            5 => Face::Monospace,
            _ => Face::Roman,
        },
    })
}

/// A character a row can hold as a letter: no mark, and no end of a line,
/// which would end the paragraph the equation is in.
pub fn is_letter(c: char) -> bool {
    is_text(c) && c >= ' '
}

fn flag(on: bool) -> char {
    if on { '1' } else { '0' }
}

fn write_row(row: &Row, out: &mut String) {
    for element in row {
        write_element(element, out);
    }
}

fn open(out: &mut String, head: &str) {
    out.push(OPEN);
    out.push_str(head);
    out.push(HEAD_END);
}

fn slots(out: &mut String, rows: &[&Row]) {
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push(SEP);
        }
        write_row(row, out);
    }
    out.push(CLOSE);
}

fn write_element(element: &Element, out: &mut String) {
    match element {
        Element::Run(run) => {
            let letters = run.text.chars().filter(|c| is_letter(*c));
            if run.style == Style::default() {
                out.extend(letters);
            } else if letters.clone().next().is_some() {
                open(out, &format!("T{}", style_char(run.style)));
                out.extend(letters);
                out.push(CLOSE);
            }
        }
        Element::Fraction { kind, num, den } => {
            let kind = match kind {
                FractionKind::Bar => '0',
                FractionKind::Skewed => '1',
                FractionKind::Linear => '2',
                FractionKind::NoBar => '3',
            };
            open(out, &format!("F{kind}"));
            slots(out, &[num, den]);
        }
        Element::Script {
            base,
            sub,
            sup,
            before,
        } => {
            let flags =
                u8::from(sub.is_some()) | u8::from(sup.is_some()) << 1 | u8::from(*before) << 2;
            open(out, &format!("S{flags}"));
            let rows: Vec<&Row> = [Some(base), sub.as_ref(), sup.as_ref()]
                .into_iter()
                .flatten()
                .collect();
            slots(out, &rows);
        }
        Element::Radical { degree, body } => {
            open(out, &format!("R{}", flag(degree.is_some())));
            let rows: Vec<&Row> = [degree.as_ref(), Some(body)]
                .into_iter()
                .flatten()
                .collect();
            slots(out, &rows);
        }
        Element::Nary {
            op,
            under_over,
            sub,
            sup,
            body,
        } => {
            let place = match under_over {
                None => 'n',
                Some(false) => '0',
                Some(true) => '1',
            };
            let flags = u8::from(sub.is_some()) | u8::from(sup.is_some()) << 1;
            let op = if is_letter(*op) { *op } else { '∑' };
            open(out, &format!("N{op}{place}{flags}"));
            let rows: Vec<&Row> = [sub.as_ref(), sup.as_ref(), Some(body)]
                .into_iter()
                .flatten()
                .collect();
            slots(out, &rows);
        }
        Element::Delimited {
            open: left,
            close: right,
            separator,
            parts,
        } => {
            let mark = |c: Option<char>| c.filter(|c| is_letter(*c)).unwrap_or(NONE);
            let (left, right) = (mark(*left), mark(*right));
            let separator = mark(Some(*separator));
            open(out, &format!("D{left}{right}{separator}"));
            let empty = Row::new();
            let mut rows: Vec<&Row> = parts.iter().collect();
            if rows.is_empty() {
                rows.push(&empty);
            }
            slots(out, &rows);
        }
        Element::Matrix { rows, places } => {
            let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
            let places = if *places { "p" } else { "" };
            open(out, &format!("M{places}{columns}"));
            let empty = Row::new();
            let mut cells: Vec<&Row> = Vec::new();
            for row in rows {
                cells.extend((0..columns).map(|j| row.get(j).unwrap_or(&empty)));
            }
            if cells.is_empty() {
                cells.push(&empty);
            }
            slots(out, &cells);
        }
        Element::Accent { mark, body } => {
            let mark = if is_letter(*mark) { *mark } else { '\u{302}' };
            open(out, &format!("A{mark}"));
            slots(out, &[body]);
        }
        Element::Bar { over, body } => {
            open(out, &format!("B{}", flag(*over)));
            slots(out, &[body]);
        }
        Element::GroupChar {
            mark,
            over,
            on_line,
            body,
        } => {
            let mark = if is_letter(*mark) { *mark } else { '⏟' };
            open(out, &format!("G{mark}{}{}", flag(*over), flag(*on_line)));
            slots(out, &[body]);
        }
        Element::Limit { over, base, limit } => {
            open(out, &format!("L{}", flag(*over)));
            slots(out, &[base, limit]);
        }
        Element::Function { name, body } => {
            open(out, "f");
            slots(out, &[name, body]);
        }
        Element::Array { rows } => {
            open(out, "E");
            let empty = Row::new();
            let mut all: Vec<&Row> = rows.iter().collect();
            if all.is_empty() {
                all.push(&empty);
            }
            slots(out, &all);
        }
        Element::Box(body) => {
            open(out, "X");
            slots(out, &[body]);
        }
        Element::Border {
            body,
            hidden,
            strikes,
        } => {
            let flags: String = hidden.iter().chain(strikes).map(|on| flag(*on)).collect();
            open(out, &format!("O{flags}"));
            slots(out, &[body]);
        }
        Element::Phantom { body, show, zero } => {
            let flags: String = [*show].iter().chain(zero).map(|on| flag(*on)).collect();
            open(out, &format!("P{flags}"));
            slots(out, &[body]);
        }
    }
}

// ---- Reading ---------------------------------------------------------------

/// The row a line written by [`encode`] is. Whatever else it is given it
/// reads as far as it makes sense: a structure never closed ends with the
/// line, and a mark that belongs to nothing is passed over.
pub fn decode(text: &str) -> Row {
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
        left: MAX_ELEMENTS,
    };
    let mut out = Row::new();
    while reader.at < reader.chars.len() {
        out.extend(reader.row(0));
        // A mark that closes or parts nothing.
        reader.at += 1;
    }
    Equation {
        row: out,
        ..Equation::default()
    }
    .joined()
    .row
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    /// How many elements may still be read.
    left: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Letters and structures up to a mark that parts or closes, or the
    /// end.
    fn row(&mut self, depth: usize) -> Row {
        let mut out = Row::new();
        while let Some(c) = self.peek() {
            match c {
                SEP | CLOSE => break,
                OPEN => {
                    self.at += 1;
                    self.structure(depth, &mut out);
                }
                c if is_letter(c) => {
                    self.at += 1;
                    // Each letter counts: a run of them is laid out one by
                    // one.
                    if self.left > 0 {
                        self.left -= 1;
                        match out.last_mut() {
                            Some(Element::Run(run)) if run.style == Style::default() => {
                                run.text.push(c);
                            }
                            _ => out.push(Element::Run(Run::new(c))),
                        }
                    }
                }
                _ => self.at += 1,
            }
        }
        out
    }

    /// Puts what follows the mark that opens a structure in `out`: nothing
    /// when it cannot be understood, and its letters alone when it is too
    /// deep.
    fn structure(&mut self, depth: usize, out: &mut Row) {
        let mut head = Vec::new();
        let start = self.at;
        loop {
            match self.peek() {
                Some(HEAD_END) => {
                    self.at += 1;
                    break;
                }
                Some(c) if !matches!(c, OPEN | SEP | CLOSE) && head.len() <= 16 => {
                    head.push(c);
                    self.at += 1;
                }
                // The head was cut off: its letters are the row's.
                _ => {
                    self.at = start;
                    return;
                }
            }
        }
        // Letters set by hand are of their row, and no deeper.
        let by_hand = depth == MAX_DEPTH && head.first() == Some(&'T');
        if depth >= MAX_DEPTH && !by_hand {
            return self.letters_of(out);
        }
        let mut rows: Vec<Row> = Vec::new();
        loop {
            rows.push(self.row(depth + 1));
            match self.peek() {
                Some(SEP) => self.at += 1,
                Some(CLOSE) => {
                    self.at += 1;
                    break;
                }
                _ => break,
            }
        }
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        match head.split_first() {
            // Letters set by hand, and what was put among them.
            Some(('T', says)) => {
                let Some(style) = says.first().and_then(|c| style_of(*c)) else {
                    return;
                };
                out.extend(rows.into_iter().flatten().map(|element| match element {
                    Element::Run(Run { text, style: own }) if own == Style::default() => {
                        Element::Run(Run { text, style })
                    }
                    other => other,
                }));
            }
            _ => out.extend(built(&head, rows)),
        }
    }

    /// The letters of a structure whose head was read and of all in it, up
    /// to the mark that closes it.
    fn letters_of(&mut self, out: &mut Row) {
        let mut open = 1;
        let mut letters = String::new();
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                OPEN => {
                    open += 1;
                    while self.peek().is_some_and(|c| c != HEAD_END) {
                        self.at += 1;
                    }
                }
                CLOSE => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                c if is_letter(c) && self.left > 0 => {
                    self.left -= 1;
                    letters.push(c);
                }
                _ => {}
            }
        }
        if !letters.is_empty() {
            out.push(Element::Run(Run::new(letters)));
        }
    }
}

/// The structure a head names, of the rows read for it.
fn built(head: &[char], rows: Vec<Row>) -> Option<Element> {
    let (&kind, says) = head.split_first()?;
    let on = |i: usize| says.get(i) == Some(&'1');
    let mut rows = rows.into_iter();
    let mut next = || rows.next().unwrap_or_default();
    Some(match kind {
        'F' => Element::Fraction {
            kind: match says.first()? {
                '1' => FractionKind::Skewed,
                '2' => FractionKind::Linear,
                '3' => FractionKind::NoBar,
                _ => FractionKind::Bar,
            },
            num: next(),
            den: next(),
        },
        'S' => {
            let flags = says.first()?.to_digit(8)?;
            Element::Script {
                base: next(),
                sub: (flags & 1 != 0).then(&mut next),
                sup: (flags & 2 != 0).then(&mut next),
                before: flags & 4 != 0,
            }
        }
        'R' => Element::Radical {
            degree: on(0).then(&mut next),
            body: next(),
        },
        'N' => {
            let flags = says.get(2)?.to_digit(4)?;
            Element::Nary {
                op: *says.first()?,
                under_over: match says.get(1)? {
                    '0' => Some(false),
                    '1' => Some(true),
                    _ => None,
                },
                sub: (flags & 1 != 0).then(&mut next),
                sup: (flags & 2 != 0).then(&mut next),
                body: next(),
            }
        }
        'D' => {
            let mark = |i: usize| says.get(i).copied().filter(|c| *c != NONE);
            Element::Delimited {
                open: mark(0),
                close: mark(1),
                separator: mark(2).unwrap_or('|'),
                parts: rows.collect(),
            }
        }
        'M' => {
            let places = says.first() == Some(&'p');
            let columns: String = says.iter().skip(usize::from(places)).collect();
            let columns = columns.parse::<usize>().ok()?.clamp(1, MAX_COLUMNS);
            let cells: Vec<Row> = rows.collect();
            Element::Matrix {
                rows: cells.chunks(columns).map(<[Row]>::to_vec).collect(),
                places,
            }
        }
        'A' => Element::Accent {
            mark: *says.first()?,
            body: next(),
        },
        'B' => Element::Bar {
            over: on(0),
            body: next(),
        },
        'G' => Element::GroupChar {
            mark: *says.first()?,
            over: on(1),
            on_line: on(2),
            body: next(),
        },
        'L' => Element::Limit {
            over: on(0),
            base: next(),
            limit: next(),
        },
        'f' => Element::Function {
            name: next(),
            body: next(),
        },
        'E' => Element::Array {
            rows: rows.collect(),
        },
        'X' => Element::Box(next()),
        'O' => Element::Border {
            body: next(),
            hidden: [on(0), on(1), on(2), on(3)],
            strikes: [on(4), on(5), on(6), on(7)],
        },
        'P' => Element::Phantom {
            body: next(),
            show: on(0),
            zero: [on(1), on(2), on(3)],
        },
        _ => return None,
    })
}

/// The line as [`encode`] writes what it reads as: itself, unless
/// something broke it.
pub fn normal(text: &str) -> String {
    encode(&decode(text))
}

// ---- Places ----------------------------------------------------------------

/// A place the caret can stand at in a line: the byte, the row it is in
/// (as [`Equation::rows`] numbers the rows of what the line reads as) and
/// how many letters and structures of the row are before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub at: usize,
    pub row: usize,
    pub unit: usize,
    /// Whether the caret rests here. It does not where another place
    /// shows at the same spot and typing there does what it would do
    /// here: at the start of letters set by hand, and after their end.
    pub rests: bool,
    /// Whether it is among letters set by hand, which are not built up.
    pub in_text: bool,
}

/// A row of a line: its number, the bytes it spans, and the bytes of the
/// structure it is in, marks and all (the whole line for the first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub row: usize,
    pub range: Range<usize>,
    pub structure: Range<usize>,
}

/// Where the caret can stand in a line, and its rows. The line is taken
/// to be as [`encode`] writes it.
pub fn places(text: &str) -> (Vec<Place>, Vec<Span>) {
    struct Frame {
        open: usize,
        text: bool,
        row: usize,
        unit: usize,
        start: usize,
        /// How many rows ended before it was opened.
        spans: usize,
    }
    let mut places = Vec::new();
    let mut spans = Vec::new();
    let mut frames = vec![Frame {
        open: 0,
        text: false,
        row: 0,
        unit: 0,
        start: 0,
        spans: 0,
    }];
    let mut rows = 1;
    // Inside the head of a structure up to this byte.
    let mut head_until = 0;
    // The letters set by hand that begin or have just ended here.
    let (mut text_starts, mut text_ended) = (false, false);
    for (at, c) in text.char_indices() {
        if at < head_until {
            continue;
        }
        let Some(frame) = frames.last() else { break };
        let empty_text = frame.text && c == CLOSE;
        places.push(Place {
            at,
            row: frame.row,
            unit: frame.unit,
            rests: !(text_ended || text_starts && !empty_text),
            in_text: frame.text,
        });
        (text_starts, text_ended) = (false, false);
        match c {
            OPEN => {
                let rest = &text[at..];
                let Some(end) = rest.find(HEAD_END) else {
                    break;
                };
                head_until = at + end + HEAD_END.len_utf8();
                let is_text = rest[OPEN.len_utf8()..].starts_with('T');
                let (row, unit) = (frame.row, frame.unit);
                if is_text {
                    frames.push(Frame {
                        open: at,
                        text: true,
                        row,
                        unit,
                        start: head_until,
                        spans: spans.len(),
                    });
                    text_starts = true;
                } else {
                    frames.push(Frame {
                        open: at,
                        text: false,
                        row: rows,
                        unit: 0,
                        start: head_until,
                        spans: spans.len(),
                    });
                    rows += 1;
                }
            }
            SEP if frames.len() > 1 && !frame.text => {
                let end = at + SEP.len_utf8();
                if let Some(frame) = frames.last_mut() {
                    spans.push(Span {
                        row: frame.row,
                        range: frame.start..at,
                        structure: frame.open..frame.open,
                    });
                    frame.row = rows;
                    frame.unit = 0;
                    frame.start = end;
                    rows += 1;
                }
            }
            CLOSE if frames.len() > 1 => {
                let end = at + CLOSE.len_utf8();
                if let Some(done) = frames.pop() {
                    // The rows of the structure span it, now that its end
                    // is known.
                    if !done.text {
                        spans.push(Span {
                            row: done.row,
                            range: done.start..at,
                            structure: done.open..done.open,
                        });
                    }
                    if !done.text {
                        let unset = done.open..done.open;
                        for span in spans[done.spans..]
                            .iter_mut()
                            .filter(|s| s.structure == unset)
                        {
                            span.structure = done.open..end;
                        }
                    }
                    if let Some(parent) = frames.last_mut() {
                        if done.text {
                            parent.unit = done.unit;
                            text_ended = true;
                        } else {
                            parent.unit += 1;
                        }
                    }
                }
            }
            _ => {
                if let Some(frame) = frames.last_mut() {
                    frame.unit += 1;
                }
            }
        }
    }
    if let Some(frame) = frames.last() {
        places.push(Place {
            at: text.len(),
            row: frame.row,
            unit: frame.unit,
            rests: !text_ended,
            in_text: frame.text,
        });
    }
    // Rows never closed end with the line.
    for frame in frames.iter().skip(1).filter(|f| !f.text) {
        spans.push(Span {
            row: frame.row,
            range: frame.start..text.len(),
            structure: frame.open..text.len(),
        });
    }
    for span in &mut spans {
        if span.structure.is_empty() {
            span.structure.end = text.len();
        }
    }
    spans.push(Span {
        row: 0,
        range: 0..text.len(),
        structure: 0..text.len(),
    });
    spans.sort_by_key(|s| s.row);
    (places, spans)
}

/// The place the caret rests at nearest to byte `at`, looking on in the
/// direction it moves and back if nothing is there.
pub fn rest(text: &str, at: usize, forward: bool) -> usize {
    let (places, _) = places(text);
    let ahead = places
        .iter()
        .filter(|p| p.rests && p.at >= at)
        .map(|p| p.at);
    let behind = places
        .iter()
        .filter(|p| p.rests && p.at <= at)
        .map(|p| p.at);
    let (ahead, behind) = (ahead.min(), behind.max());
    let found = if forward {
        ahead.or(behind)
    } else {
        behind.or(ahead)
    };
    found.unwrap_or(at.min(text.len()))
}

/// The innermost row byte `at` is in.
fn span_at(spans: &[Span], at: usize) -> Option<&Span> {
    spans
        .iter()
        .filter(|s| s.range.start <= at && at <= s.range.end)
        .min_by_key(|s| s.range.len())
}

/// The bytes of the structure the mark at byte `at` is one of (letters set
/// by hand are one too), marks and all.
pub fn structure_of(text: &str, at: usize) -> Option<Range<usize>> {
    let mut opens: Vec<usize> = Vec::new();
    // The mark that opens it, once the byte is reached.
    let mut whose: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if i == at {
            whose = match c {
                OPEN => Some(i),
                HEAD_END | SEP | CLOSE => opens.last().copied(),
                _ if head_holds(text, at) => opens.last().copied(),
                _ => None,
            };
            whose?;
        }
        match c {
            OPEN => opens.push(i),
            CLOSE => {
                let open = opens.pop();
                if whose.is_some() && open == whose {
                    return Some(open?..i + CLOSE.len_utf8());
                }
            }
            _ => {}
        }
    }
    // Never closed: it ends with the line.
    whose.map(|open| open..text.len())
}

/// Whether byte `at` is in the head of a structure.
fn head_holds(text: &str, at: usize) -> bool {
    let before = &text[..at];
    match (before.rfind(OPEN), before.rfind(HEAD_END)) {
        (Some(open), Some(end)) => open > end,
        (open, _) => open.is_some(),
    }
}

/// `range` made to hold whole structures only: one that reaches from
/// inside a structure to outside it, or from one of its rows to another,
/// takes in all of the structure.
pub fn balanced(text: &str, range: Range<usize>) -> Range<usize> {
    let (_, spans) = places(text);
    let (mut start, mut end) = (range.start.min(text.len()), range.end.min(text.len()));
    // In the head of a structure is before it.
    for _ in 0..=MAX_DEPTH + 2 {
        let grown = |at: usize| structure_of(text, at).filter(|_| head_holds(text, at));
        match (grown(start), grown(end)) {
            (None, None) => break,
            (a, b) => {
                start = a.map_or(start, |r| r.start.min(start));
                end = b.map_or(end, |r| r.end.max(end));
            }
        }
    }
    for _ in 0..=2 * MAX_DEPTH + 4 {
        let (Some(a), Some(b)) = (span_at(&spans, start), span_at(&spans, end)) else {
            break;
        };
        if a.row == b.row {
            break;
        }
        // The deeper end comes out of its structure; of two as deep,
        // both.
        let (a_in_b, b_in_a) = (
            b.range.start <= a.structure.start && a.structure.end <= b.range.end,
            a.range.start <= b.structure.start && b.structure.end <= a.range.end,
        );
        let (a, b) = (a.structure.clone(), b.structure.clone());
        if !b_in_a || a_in_b {
            start = start.min(a.start);
            end = end.max(a.end);
        }
        if !a_in_b || b_in_a {
            start = start.min(b.start);
            end = end.max(b.end);
        }
    }
    // Letters set by hand are taken whole when only part of their marks
    // would be.
    if let (Some(a), b) = (hand_about(text, start), hand_about(text, end))
        && b.as_ref() != Some(&a)
    {
        start = a.start;
    }
    if let (a, Some(b)) = (hand_about(text, start), hand_about(text, end))
        && a.as_ref() != Some(&b)
    {
        end = b.end;
    }
    start..end
}

/// The bytes of the letters set by hand byte `at` is among, marks and all.
fn hand_about(text: &str, at: usize) -> Option<Range<usize>> {
    let mut opens: Vec<(usize, bool)> = Vec::new();
    for (i, c) in text[..at].char_indices() {
        match c {
            OPEN => opens.push((i, text[i + OPEN.len_utf8()..].starts_with('T'))),
            CLOSE => {
                opens.pop();
            }
            _ => {}
        }
    }
    let (open, is_text) = opens.pop()?;
    let close = text[at..].find(CLOSE)? + at + CLOSE.len_utf8();
    is_text.then_some(open..close)
}

// ---- Building up -----------------------------------------------------------

/// What a row is to the builder: its plain letters as typed, to be read
/// again, and everything else as it is.
fn typed(row: Row) -> Vec<Typed> {
    let mut out: Vec<Typed> = Vec::new();
    let mut elements = row.into_iter().peekable();
    while let Some(element) = elements.next() {
        match element {
            Element::Run(run) if run.style == Style::default() => match out.last_mut() {
                Some(Typed::Text(text)) => text.push_str(&run.text),
                _ => out.push(Typed::Text(run.text)),
            },
            // The name of a function, upright by itself, is applied to
            // what is typed after it.
            Element::Run(run)
                if run.style == Style::plain()
                    && linear::is_function(&run.text)
                    && elements.peek().is_some() =>
            {
                let name = format!("{}{}", run.text, linear::APPLY);
                match out.last_mut() {
                    Some(Typed::Text(text)) => text.push_str(&name),
                    _ => out.push(Typed::Text(name)),
                }
            }
            other => out.push(Typed::Built(other)),
        }
    }
    out
}

/// The line with what is before byte `at` in its row built up, as a space
/// typed there builds it: the new line and where the caret is in it.
/// `None` among letters set by hand, where a space is a space.
pub fn built_up(text: &str, at: usize) -> Option<(String, usize)> {
    let (all, spans) = places(text);
    let here = all.iter().find(|p| p.at == at)?;
    if here.in_text {
        return None;
    }
    let span = span_at(&spans, at)?;
    let start = span.range.start;
    let row = linear::build_typed(typed(decode(&text[start..at])));
    let new = encode(&row);
    let caret = start + new.len();
    let line = format!("{}{new}{}", &text[..start], &text[at..]);
    // Deeper than an equation is read it would lose what is deepest.
    (nesting(&line) <= MAX_DEPTH).then_some((line, caret))
}

/// How deep the structures of a line are nested, letters set by hand not
/// counted.
fn nesting(line: &str) -> usize {
    let mut open: Vec<bool> = Vec::new();
    let (mut now, mut most) = (0, 0);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            OPEN => {
                let counts = chars.peek() != Some(&'T');
                open.push(counts);
                now += usize::from(counts);
                most = most.max(now);
            }
            CLOSE => now -= usize::from(open.pop() == Some(true)),
            _ => {}
        }
    }
    most
}

/// The row with every row of it built up, the innermost first: what
/// Professional makes of an equation.
pub fn built_whole(row: Row) -> Row {
    fn deep(row: Row, depth: usize) -> Row {
        let mut row = row;
        if depth <= MAX_DEPTH {
            for element in &mut row {
                element.each_row_mut(&mut |r| *r = deep(std::mem::take(r), depth + 1));
            }
        }
        linear::build_typed(typed(row))
    }
    let built = deep(row.clone(), 0);
    if super::taller(&built, MAX_DEPTH) {
        return row;
    }
    built
}

// ---- Text out --------------------------------------------------------------

/// The text of a shape as it is typed in, each equation written as its
/// tree, with the equations in linear form instead and without the marks
/// about them: what is copied out of it. `range` is the part wanted.
pub fn plain(text: &str, range: Range<usize>) -> String {
    let mut out = String::new();
    // Letters and marks of an equation, to be written in linear form.
    let mut math = String::new();
    let mut inside = match (
        text[..range.start].rfind([ZONE_START, ZONE_TREE]),
        text[..range.start].rfind(ZONE_END),
    ) {
        (Some(start), Some(end)) => start > end,
        (start, _) => start.is_some(),
    };
    let flush = |math: &mut String, out: &mut String| {
        if !math.is_empty() {
            let row = decode(math);
            out.push_str(&linear::write(&Equation {
                row,
                ..Equation::default()
            }));
            math.clear();
        }
    };
    for c in text[range].chars() {
        match c {
            ZONE_START | ZONE_TREE => {
                flush(&mut math, &mut out);
                inside = true;
            }
            ZONE_END => {
                flush(&mut math, &mut out);
                inside = false;
            }
            c if inside || is_structure_mark(c) || !math.is_empty() && !is_letter(c) => {
                math.push(c);
            }
            c => {
                flush(&mut math, &mut out);
                out.push(c);
            }
        }
    }
    flush(&mut math, &mut out);
    out
}

/// The tree zones of a text: the bytes between the marks of each.
pub fn zones(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open = None;
    for (at, c) in text.char_indices() {
        match c {
            ZONE_TREE => open = Some(at + ZONE_TREE.len_utf8()),
            ZONE_START => open = None,
            ZONE_END => out.extend(open.take().map(|start| start..at)),
            _ => {}
        }
    }
    out
}

// ---- Typing ----------------------------------------------------------------

/// The tree zone byte `at` of a text is in, marks not counted: at either
/// end of what is between them is in it.
fn zone_at(text: &str, at: usize) -> Option<Range<usize>> {
    let mut all = zones(text).into_iter();
    all.find(|z| z.start <= at && at <= z.end)
}

/// The tree zone whose mark, or whose inside, byte `at` is, with its
/// marks.
fn marked_zone_at(text: &str, at: usize) -> Option<Range<usize>> {
    let marked = zones(text)
        .into_iter()
        .map(|z| z.start - ZONE_TREE.len_utf8()..z.end + ZONE_END.len_utf8());
    let mut all = marked;
    all.find(|z| z.start <= at && at < z.end)
}

/// Sets the selection of `buffer` from `anchor` to `caret`.
fn select(buffer: &mut TextBuffer, anchor: usize, caret: usize) {
    buffer.move_to(anchor, false);
    if caret != anchor {
        buffer.move_to(caret, true);
    }
}

// ---- What the Equation tab does ---------------------------------------------

/// A structure's line with `fill` in the first of its rows that is empty:
/// what was selected when the structure was chosen goes there.
pub fn filled(line: &str, fill: &str) -> String {
    let (_, spans) = places(line);
    let empty = spans.iter().filter(|s| s.row > 0 && s.range.is_empty());
    match empty.map(|s| s.range.start).min() {
        Some(at) => format!("{}{fill}{}", &line[..at], &line[at..]),
        None => format!("{line}{fill}"),
    }
}

/// How the letters at byte `at` of a line were set by hand; `None` where
/// they are as an equation sets them.
pub fn set_by_hand(line: &str, at: usize) -> Option<Style> {
    let mut open: Vec<Option<Style>> = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if i >= at && c != CLOSE {
            break;
        }
        match c {
            OPEN => {
                let text = chars.next_if(|(_, c)| *c == 'T').is_some();
                let style = chars.peek().and_then(|(_, c)| style_of(*c));
                open.push(style.filter(|_| text));
            }
            CLOSE if i >= at => break,
            CLOSE => {
                open.pop();
            }
            _ => {}
        }
    }
    open.last().copied().flatten()
}

/// What stands where the caret is while a line is put in order.
const CARET: char = '\u{FDEF}';

/// A line with the letters in `range` made ordinary text (`on`) or
/// mathematics again, and where the end of the range is in it.
pub fn with_normal(line: &str, range: Range<usize>, on: bool) -> (String, usize) {
    let turned = |style: Style| Style {
        normal: on,
        italic: !on,
        ..style
    };
    let head = |out: &mut String, style: Style| {
        out.push(OPEN);
        out.push('T');
        out.push(style_char(style));
        out.push(HEAD_END);
    };
    // Each structure open: the style of its letters if it is letters set
    // by hand, and whether those were split for the range.
    let mut open: Vec<(Option<Style>, bool)> = Vec::new();
    let mut out = String::new();
    let (mut in_head, mut wrapped) = (false, false);
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let chosen = range.contains(&i);
        if i == range.end {
            if let Some((Some(style), split)) = open.last_mut()
                && *split
            {
                *split = false;
                let style = *style;
                out.push(CLOSE);
                out.push(CARET);
                head(&mut out, style);
            } else {
                if std::mem::take(&mut wrapped) {
                    out.push(CLOSE);
                }
                out.push(CARET);
            }
        }
        match c {
            OPEN => {
                if std::mem::take(&mut wrapped) {
                    out.push(CLOSE);
                }
                out.push(c);
                in_head = true;
                let text = chars.next_if(|(_, c)| *c == 'T').is_some();
                let style = chars
                    .peek()
                    .and_then(|(_, c)| style_of(*c))
                    .filter(|_| text);
                if let Some(style) = style {
                    chars.next();
                    out.push('T');
                    out.push(style_char(if chosen { turned(style) } else { style }));
                } else if text {
                    out.push('T');
                }
                open.push((style, false));
            }
            HEAD_END => {
                in_head = false;
                out.push(c);
            }
            SEP | CLOSE => {
                if std::mem::take(&mut wrapped) {
                    out.push(CLOSE);
                }
                if c == CLOSE {
                    open.pop();
                }
                out.push(c);
            }
            _ if in_head || !chosen => {
                if std::mem::take(&mut wrapped) {
                    out.push(CLOSE);
                }
                out.push(c);
            }
            _ => {
                match open.last_mut() {
                    // Letters set by hand, of which the range has a part.
                    Some((Some(style), split)) => {
                        if i == range.start && !*split {
                            *split = true;
                            let style = turned(*style);
                            out.push(CLOSE);
                            head(&mut out, style);
                        }
                    }
                    _ if !wrapped && on => {
                        wrapped = true;
                        head(&mut out, turned(Style::default()));
                    }
                    _ => {}
                }
                out.push(c);
            }
        }
    }
    if wrapped {
        out.push(CLOSE);
    }
    if !out.contains(CARET) {
        out.push(CARET);
    }
    let tidy = normal(&out);
    let at = tidy.find(CARET).unwrap_or(tidy.len());
    let tidy = normal(&tidy.replace(CARET, ""));
    let mut at = at.min(tidy.len());
    while !tidy.is_char_boundary(at) {
        at -= 1;
    }
    (tidy, at)
}

/// Puts the text of a shape right after something was done to it while
/// it is typed in: `was` is how it stood before, `now` how the key left
/// it.
///
/// - A space typed in an equation builds up what is before it in its row.
/// - A key that would take out one mark of a structure, or of the
///   equation, selects the whole instead; pressed again it takes it out.
/// - A selection holds whole structures, and whole equations where it
///   reaches out of one.
/// - The caret rests only where typing means something.
/// - What is not a tree any more (a line break typed in it, something
///   pasted) is made one.
pub fn settle(was: &TextBuffer, now: &mut TextBuffer) {
    if was.text() != now.text() {
        settle_change(was, now);
    }
    // After a change the caret stays at the spot it is at: the place it
    // rests at there is the one before.
    let forward = now.cursor() >= was.cursor() && was.text() == now.text();
    let text = now.text().to_owned();
    let (caret, anchor) = (now.cursor(), now.selection().map(|_| now.anchor()));
    let rested = |at: usize, forward: bool| match zone_at(&text, at) {
        Some(zone) => zone.start + rest(&text[zone.clone()], at - zone.start, forward),
        None => at,
    };
    let Some(anchor) = anchor else {
        let to = rested(caret, forward);
        if to != caret {
            now.move_to(to, false);
        }
        return;
    };
    // A selection made smaller leaves a structure its end is brought into:
    // grown to hold all of it again, it could not be made smaller.
    let shrinks = was.text() == text
        && was.selection().is_some()
        && was.anchor() == anchor
        && caret.abs_diff(anchor) < was.cursor().abs_diff(anchor);
    let caret = match shrinks {
        true => out_of_structures(&text, anchor, caret),
        false => caret,
    };
    if caret != now.cursor() {
        select(now, anchor, caret);
    }
    if caret == anchor {
        // Nothing is selected any more: the caret is one that rests.
        let to = rested(caret, forward);
        if to != caret {
            now.move_to(to, false);
        }
        return;
    }
    let (mut start, mut end) = (anchor.min(caret), anchor.max(caret));
    let (a, b) = (zone_at(&text, start), zone_at(&text, end));
    if a == b {
        if let Some(zone) = a {
            let inside = balanced(&text[zone.clone()], start - zone.start..end - zone.start);
            (start, end) = (zone.start + inside.start, zone.start + inside.end);
        }
    } else {
        // Out of an equation, or into one: all of it.
        if let Some(zone) = a {
            start = zone.start - ZONE_TREE.len_utf8();
        }
        if let Some(zone) = b {
            end = zone.end + ZONE_END.len_utf8();
        }
    }
    if (start, end) != (anchor.min(caret), anchor.max(caret)) {
        if caret >= anchor {
            select(now, start, end);
        } else {
            select(now, end, start);
        }
    }
}

/// The end of a selection from `anchor` brought back to byte `at`: out of
/// each structure, and of the equation, that `anchor` is not in, on the
/// side it came from.
fn out_of_structures(text: &str, anchor: usize, at: usize) -> usize {
    let near = |range: Range<usize>| if at > anchor { range.start } else { range.end };
    let Some(zone) = zone_at(text, at) else {
        return at;
    };
    if !(zone.start <= anchor && anchor <= zone.end) {
        return near(zone.start - ZONE_TREE.len_utf8()..zone.end + ZONE_END.len_utf8());
    }
    let line = &text[zone.clone()];
    let (_, spans) = places(line);
    let anchor = anchor - zone.start;
    let mut at = at - zone.start;
    for _ in 0..=2 * MAX_DEPTH + 4 {
        if head_holds(line, at) {
            let Some(whole) = structure_of(line, at) else {
                break;
            };
            at = near(whole);
        } else if let Some(hand) = hand_about(line, at)
            && hand_about(line, anchor).as_ref() != Some(&hand)
        {
            at = near(hand);
        } else {
            match span_at(&spans, at) {
                Some(s) if !(s.range.start <= anchor && anchor <= s.range.end) => {
                    at = near(s.structure.clone());
                }
                _ => break,
            }
        }
    }
    zone.start + at
}

/// Where the letter is that Delete at byte `at` of a line takes out when a
/// mark of letters set by hand is there; `None` when another mark is.
fn past_hand_mark(line: &str, at: usize) -> Option<usize> {
    let rest = &line[at..];
    let whole = structure_of(line, at)?;
    let by_hand = line[whole.start + OPEN.len_utf8()..].starts_with('T');
    match rest.chars().next()? {
        OPEN if by_hand => Some(at + rest.find(HEAD_END)? + HEAD_END.len_utf8()),
        CLOSE if by_hand => Some(whole.end),
        _ => None,
    }
}

/// What a key took out of `was` with nothing selected, by the bytes:
/// before the caret or after it. `None` where something else was done.
fn taken_out(was: &TextBuffer, now: &TextBuffer) -> Option<Range<usize>> {
    let (old, new) = (was.text(), now.text());
    let gone = old.len().checked_sub(new.len()).filter(|n| *n > 0)?;
    let start = now.cursor();
    let range = start..start + gone;
    let at_caret = was.cursor() == range.start || was.cursor() == range.end;
    let same = old.get(..start) == new.get(..start) && old.get(range.end..) == new.get(start..);
    (was.selection().is_none() && at_caret && same).then_some(range)
}

fn settle_change(was: &TextBuffer, now: &mut TextBuffer) {
    // Marks taken out by a key, with nothing selected: the whole they are
    // marks of is selected, and nothing goes.
    if let Some(gone) = taken_out(was, now) {
        let old = was.text();
        let marks = &old[gone.clone()];
        let mut whole = None;
        if marks.contains(is_zone_mark) {
            let of = |at| marked_zone_at(old, at);
            let at = |c: Option<usize>| c.and_then(|i| of(gone.start + i));
            let (first, last) = (at(marks.find(is_zone_mark)), at(marks.rfind(is_zone_mark)));
            whole = first.zip(last).map(|(a, b)| a.start..b.end);
        } else if marks.contains(is_structure_mark)
            && let Some(zone) = zone_at(old, gone.start)
        {
            let line = &old[zone.clone()];
            let inside = gone.start - zone.start..gone.end - zone.start;
            if was.cursor() == gone.start
                && let Some(at) = past_hand_mark(line, inside.start)
            {
                // Delete before letters set by hand, or at their end: the
                // mark there is nothing a person sees, and the letter
                // after it goes.
                let mut from = was.clone();
                from.move_to(zone.start + at, false);
                *now = from.clone();
                now.delete();
                return settle_change(&from, now);
            }
            let inside = balanced(line, inside);
            whole = Some(zone.start + inside.start..zone.start + inside.end);
        }
        if let Some(whole) = whole {
            *now = was.clone();
            select(now, whole.start, whole.end);
            return;
        }
    }

    // A space typed in an equation builds up what is before it.
    let new = now.text().to_owned();
    let caret = now.cursor();
    let from = was.selection().map_or(was.cursor(), |s| s.start);
    if new.get(from..caret) == Some(" ")
        && new.len() + was.selection().map_or(0, |s| s.len()) == was.text().len() + 1
        && let Some(zone) = zone_at(&new, caret)
        && let Some((built, at)) = built_up(&new[zone.clone()], caret - zone.start)
    {
        now.replace(zone.clone(), &built);
        now.move_to(zone.start + at, false);
        return;
    }

    // What is no tree any more is made one, the caret where it was among
    // what stayed.
    for zone in zones(&new).into_iter().rev() {
        let inside = &new[zone.clone()];
        let tidy = normal(inside);
        if tidy == inside {
            continue;
        }
        let caret = now.cursor();
        let same = inside
            .bytes()
            .zip(tidy.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let to = if caret <= zone.start + same {
            caret
        } else if caret >= zone.end {
            caret + tidy.len() - inside.len()
        } else {
            let from_end = zone.end - caret;
            zone.start
                + tidy
                    .len()
                    .saturating_sub(from_end)
                    .max(same.min(tidy.len()))
        };
        now.replace(zone.clone(), &tidy);
        let mut to = to.min(now.text().len());
        while !now.text().is_char_boundary(to) {
            to -= 1;
        }
        now.move_to(to, false);
    }
}

#[cfg(test)]
mod tests;
