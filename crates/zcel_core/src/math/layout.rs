//! An equation set as mathematics is: scripts smaller and raised or
//! lowered, fractions about the axis the signs lie on, delimiters and
//! radicals as tall as what they hold, limits under and over the large
//! operators of a display.
//!
//! Nothing here reads a font's tables of mathematics. Letters and signs
//! are text in the font of mathematics the machine has (Cambria Math is on
//! every Windows, and [`MATH_FONTS`] names others); what must stretch (a
//! bracket taller than a line, a radical, a brace over a sum) is drawn as
//! a path, and the distances are shares of the letters' size taken from
//! what Cambria Math's own tables say. Without such a font the letters
//! are the text font's, italic where mathematics has them so.
//!
//! Lengths are pixels, y going down, from the left end of the baseline.

use super::{Element, Equation, Face, FractionKind, MAX_DEPTH, Row, Run, Style};
use super::{from_alphabet, linear, to_alphabet};
use crate::print::{Font, Measure};
use crate::shape::color::Rgba;
use crate::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment};

/// Fonts that hold the letters and signs of mathematics, the first a
/// machine has being used.
pub const MATH_FONTS: &[&str] = &[
    "Cambria Math",
    "STIX Two Math",
    "Latin Modern Math",
    "Noto Sans Math",
];

/// What an equation is set with.
pub struct Setting<'a> {
    pub measure: &'a dyn Measure,
    /// The size of its letters, in pixels.
    pub size: f64,
    pub color: Rgba,
    /// The font of mathematics, if the machine has one.
    pub math_font: Option<&'a str>,
    /// The font its letters are in otherwise.
    pub text_font: &'a str,
}

/// An equation set: how wide it is, how far it reaches above and below
/// its baseline, and what is drawn, from the left end of the baseline.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Laid {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub marks: Vec<Mark>,
    /// Where each row of the equation was set, for a caret in it.
    pub rows: Vec<RowBox>,
}

/// Where a row of an equation was set: its baseline, and how far along it
/// each place a caret can stand is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowBox {
    /// Which row, as [`Equation::rows`] numbers them.
    pub row: usize,
    /// The left end of its baseline, from that of the equation.
    pub x: f64,
    pub y: f64,
    /// How far along each place is: before each letter of a run and each
    /// structure, and at the end. An empty row has one.
    pub stops: Vec<f64>,
    /// How far a caret in it reaches above the baseline and below.
    pub ascent: f64,
    pub descent: f64,
}

/// What stands for a row while it is laid out: where it is in memory,
/// which [`lay_out`] makes its number.
fn key(row: &Row) -> usize {
    std::ptr::from_ref(row).addr()
}

/// Sets `equation`.
pub fn lay_out(equation: &Equation, setting: &Setting<'_>) -> Laid {
    // A size of no sense in a file is none, or as large as any.
    let size = if setting.size.is_nan() {
        0.
    } else {
        setting.size.clamp(0., MOST_SIZE)
    };
    let setting = &Setting { size, ..*setting };
    let level = if equation.display { DISPLAY } else { TEXT };
    let at = At {
        level,
        depth: 0,
        inline: !equation.display,
    };
    let mut laid = row(&equation.row, at, setting);
    if equation.row.is_empty() {
        let rows = std::mem::take(&mut laid.rows);
        laid = placeholder(at, setting);
        laid.rows = rows;
        for row in &mut laid.rows {
            row.ascent = laid.ascent;
            row.descent = row.descent.max(laid.descent);
        }
    }
    // The rows by their numbers.
    let numbers: std::collections::HashMap<usize, usize> = equation
        .rows()
        .into_iter()
        .enumerate()
        .map(|(n, row)| (key(row), n))
        .collect();
    let rows = std::mem::take(&mut laid.rows);
    let mut seen = std::collections::HashSet::new();
    laid.rows = rows
        .into_iter()
        .filter_map(|mut row| {
            row.row = *numbers.get(&row.row)?;
            seen.insert(row.row).then_some(row)
        })
        .collect();
    laid
}

/// The largest letters an equation is set in, in pixels: more than the
/// largest text of a shape, on any screen.
const MOST_SIZE: f64 = 1e5;
/// How many letters are one piece of text at most. How far along each
/// letter is, is measured from the start of its piece.
const PIECE_LETTERS: usize = 64;

// ---- Sizes ---------------------------------------------------------------

const DISPLAY: u8 = 0;
const TEXT: u8 = 1;
const SCRIPT: u8 = 2;
const SMALLEST: u8 = 3;

/// The height of the axis fractions and signs are centred on, the rule of
/// a fraction, and the height of a small letter, as shares of the size.
const AXIS: f64 = 0.28;
const RULE: f64 = 0.065;
const X_HEIGHT: f64 = 0.47;
const TALL: f64 = 0.7;
const TAIL: f64 = 0.21;
/// Spaces: after a comma, about a sign of an operation, about a relation.
const THIN: f64 = 0.17;
const MEDIUM: f64 = 0.22;
const THICK: f64 = 0.28;

/// Where in an equation something is: how small, and how deep.
#[derive(Clone, Copy)]
struct At {
    level: u8,
    depth: usize,
    /// In a line of text, where a fraction's parts are small; in a display
    /// they keep their size however deep.
    inline: bool,
}

impl At {
    /// One structure deeper, in the same size.
    fn inside(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }

    /// As a script of this.
    fn script(self) -> Self {
        Self {
            level: if self.level < SCRIPT {
                SCRIPT
            } else {
                SMALLEST
            },
            depth: self.depth + 1,
            ..self
        }
    }

    /// As the numerator or the denominator of a fraction of this.
    fn part(self) -> Self {
        let level = match self.level {
            DISPLAY => TEXT,
            TEXT if !self.inline => TEXT,
            level => (level + 1).min(SMALLEST),
        };
        Self {
            level,
            depth: self.depth + 1,
            ..self
        }
    }

    fn em(self, setting: &Setting<'_>) -> f64 {
        setting.size * [1., 1., 0.73, 0.6][usize::from(self.level.min(SMALLEST))]
    }
}

impl Laid {
    fn empty() -> Self {
        Self::default()
    }

    fn height(&self) -> f64 {
        self.ascent + self.descent
    }

    /// What is drawn, put through `to`; its text cut off outside `clip`.
    pub fn placed(&self, to: Affine, clip: Option<[Point; 4]>) -> Vec<Mark> {
        let marks = self.marks.iter().cloned().map(|m| match moved(m, to) {
            Mark::Text {
                text,
                font,
                color,
                spacing,
                place,
                ..
            } => Mark::Text {
                text,
                font,
                color,
                spacing,
                place,
                clip,
            },
            other => other,
        });
        marks.collect()
    }

    /// Puts `other` in, its baseline's left end at `(x, y)`.
    fn put(&mut self, other: Self, x: f64, y: f64) {
        let by = Affine::translate(x, y);
        self.marks
            .extend(other.marks.into_iter().map(|m| moved(m, by)));
        self.rows.extend(other.rows.into_iter().map(|mut row| {
            row.x += x;
            row.y += y;
            row
        }));
    }

    /// Puts `other` after what is there, on the same baseline.
    fn push(&mut self, other: Self) {
        self.ascent = self.ascent.max(other.ascent);
        self.descent = self.descent.max(other.descent);
        let (x, width) = (self.width, other.width);
        self.put(other, x, 0.);
        self.width += width;
    }

    fn space(&mut self, width: f64) {
        self.width += width;
    }
}

fn moved(mark: Mark, by: Affine) -> Mark {
    match mark {
        Mark::Fill { path, paint } => Mark::Fill {
            path: by.path(&path),
            paint,
        },
        Mark::Stroke {
            path,
            paint,
            width,
            dash,
            cap,
            join,
        } => Mark::Stroke {
            path: by.path(&path),
            paint,
            width,
            dash,
            cap,
            join,
        },
        Mark::Text {
            text,
            font,
            color,
            spacing,
            place,
            clip,
        } => Mark::Text {
            text,
            font,
            color,
            spacing,
            place: place.then(by),
            clip,
        },
        other @ Mark::Layer { .. } => other,
    }
}

fn line(points: &[Point], width: f64, setting: &Setting<'_>) -> Mark {
    let mut path = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        path.push(if i == 0 {
            Segment::Move(*p)
        } else {
            Segment::Line(*p)
        });
    }
    stroke(path, width, setting)
}

fn stroke(path: Vec<Segment>, width: f64, setting: &Setting<'_>) -> Mark {
    Mark::Stroke {
        path,
        paint: Paint::Solid(setting.color),
        width,
        dash: Vec::new(),
        cap: Cap::Flat,
        join: Join::Miter,
    }
}

/// A filled rectangle: a rule.
fn rule(x: f64, y: f64, w: f64, h: f64, setting: &Setting<'_>) -> Mark {
    Mark::Fill {
        path: vec![
            Segment::Move((x, y)),
            Segment::Line((x + w, y)),
            Segment::Line((x + w, y + h)),
            Segment::Line((x, y + h)),
            Segment::Close,
        ],
        paint: Paint::Solid(setting.color),
    }
}

// ---- Text ----------------------------------------------------------------

/// What a character is among its neighbours, which decides the space
/// about it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Ordinary,
    /// A sign between two operands: a plus.
    Binary,
    Relation,
    Punctuation,
    Open,
    Close,
    /// Nothing yet: the start of a row.
    Start,
}

fn class_of(c: char) -> Class {
    match c {
        '+' | '−' | '-' | '±' | '∓' | '×' | '÷' | '⋅' | '∗' | '*' | '∘' | '∙' | '∪' | '∩' | '∧'
        | '∨' | '⊕' | '⊗' | '⊖' | '⊙' | '∖' => Class::Binary,
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '≃' | '≅' | '∝' | '∈' | '∉' | '∋'
        | '⊂' | '⊃' | '⊆' | '⊇' | '≪' | '≫' | '≺' | '≻' | '⊥' | '∥' | '≔' | '⊢' | '⊨' | '∣' => {
            Class::Relation
        }
        // Arrows.
        '\u{2190}'..='\u{21FF}' | '\u{27F5}'..='\u{27FF}' => Class::Relation,
        ',' | ';' => Class::Punctuation,
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Class::Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' => Class::Close,
        _ => Class::Ordinary,
    }
}

/// How far a character reaches above and below the baseline, as shares
/// of its size: what a font's letters do near enough, whichever it is.
fn reach(c: char) -> (f64, f64) {
    match c {
        'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' | 'α' | 'ε'
        | 'ι' | 'κ' | 'ν' | 'ο' | 'π' | 'σ' | 'τ' | 'υ' | 'ω' | 'ϵ' | 'ϖ' => {
            (X_HEIGHT, 0.01)
        }
        'g' | 'p' | 'q' | 'y' | 'γ' | 'η' | 'μ' | 'ρ' | 'χ' | 'ς' | 'ϱ' => (X_HEIGHT, TAIL),
        'j' | 'β' | 'ζ' | 'ξ' | 'φ' | 'ψ' | 'ϕ' | 'f' => (TALL, TAIL),
        '(' | ')' | '[' | ']' | '{' | '}' | '|' | '‖' | '⟨' | '⟩' | '⌊' | '⌋' | '⌈' | '⌉' | '/' => {
            (0.76, 0.24)
        }
        '∑' | '∏' | '∐' | '∫' | '∬' | '∭' | '∮' | '∯' | '∰' | '⋀' | '⋁' | '⋂' | '⋃' => {
            (0.8, 0.26)
        }
        ',' | ';' => (X_HEIGHT, 0.12),
        '.' | '…' => (0.1, 0.01),
        ' ' | '\u{2061}' | '\u{200B}' => (0., 0.),
        c if class_of(c) != Class::Ordinary => (0.58, 0.02),
        '⋯' | '∼' => (0.4, 0.),
        _ => (TALL, 0.01),
    }
}

/// The character drawn for `c` of a run in `style`, and the font it is
/// drawn in.
fn glyph(c: char, style: Style, em: f64, setting: &Setting<'_>) -> (char, Font) {
    // What the file holds may be a letter of the alphabets of mathematics
    // already, or a plain one its run says how to set.
    let (plain, mut set) = from_alphabet(c).unwrap_or((c, style));
    let letter = plain.is_alphabetic();
    if style.normal || !letter {
        set.italic = false;
    }
    if !letter && !plain.is_ascii_digit() {
        set = Style::plain();
    }
    // A hyphen among mathematics is a minus.
    let plain = if plain == '-' && !style.normal {
        '−'
    } else {
        plain
    };
    let font = |family: &str, bold: bool, italic: bool| Font {
        family: family.to_owned(),
        size: em as f32,
        bold,
        italic,
    };
    match setting.math_font {
        Some(family) => (to_alphabet(plain, set), font(family, false, false)),
        // Only the plain alphabet has bold and italic faces to draw with.
        None if set.face == Face::Roman => (plain, font(setting.text_font, set.bold, set.italic)),
        None => (
            to_alphabet(plain, set),
            font(setting.text_font, false, false),
        ),
    }
}

fn text(text: String, font: Font, reach: (f64, f64), setting: &Setting<'_>) -> Laid {
    let em = f64::from(font.size);
    let width = f64::from(setting.measure.width(&text, &font));
    Laid {
        width,
        ascent: reach.0 * em,
        descent: reach.1 * em,
        marks: if text.trim().is_empty() {
            Vec::new()
        } else {
            vec![Mark::Text {
                text,
                font,
                color: setting.color,
                spacing: 0.,
                place: Affine::IDENTITY,
                clip: None,
            }]
        },
        rows: Vec::new(),
    }
}

/// One character by itself.
fn sign(c: char, em: f64, setting: &Setting<'_>) -> Laid {
    let (c, font) = glyph(c, Style::plain(), em, setting);
    text(c.to_string(), font, reach(c), setting)
}

/// The text of a run, with the space mathematics has about its signs.
/// `before` is what stands before it, and is left as what it ends in.
fn run(run: &Run, at: At, before: &mut Class, setting: &Setting<'_>) -> Laid {
    run_with_stops(run, at, before, setting).0
}

/// The same, with how far along each of its letters begins.
fn run_with_stops(
    run: &Run,
    at: At,
    before: &mut Class,
    setting: &Setting<'_>,
) -> (Laid, Vec<f64>) {
    let em = at.em(setting);
    let mut out = Laid::empty();
    let mut stops = Vec::new();
    // Letters side by side in one font are one piece of text.
    let mut piece: Option<(String, Font, (f64, f64))> = None;
    let flush = |piece: &mut Option<(String, Font, (f64, f64))>, out: &mut Laid| {
        if let Some((letters, font, reach)) = piece.take() {
            out.push(text(letters, font, reach, setting));
        }
    };
    let chars: Vec<char> = run.text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let (drawn, font) = glyph(c, run.style, em, setting);
        let (plain, _) = from_alphabet(c).unwrap_or((c, run.style));
        let mut class = if run.style.normal || run.style.literal {
            Class::Ordinary
        } else {
            class_of(plain)
        };
        // A sign with nothing to its left to work on belongs to what
        // follows it: the minus of −x.
        let last = i + 1 == chars.len();
        if class == Class::Binary
            && matches!(
                *before,
                Class::Start | Class::Binary | Class::Relation | Class::Open | Class::Punctuation
            )
        {
            class = Class::Ordinary;
        }
        let spaced = at.level <= TEXT;
        let gap = match class {
            Class::Binary if spaced => MEDIUM,
            Class::Relation if spaced && *before != Class::Start => THICK,
            _ => 0.,
        } * em;
        if gap > 0. || class != Class::Ordinary {
            flush(&mut piece, &mut out);
        }
        out.space(gap);
        // The letter begins after those of its piece set so far.
        let pending = piece.as_ref().map_or(0., |(letters, of, _)| {
            f64::from(setting.measure.width(letters, of))
        });
        stops.push(out.width + pending);
        let high = reach(plain);
        match &mut piece {
            Some((letters, of, most))
                if *of == font && class == Class::Ordinary && i % PIECE_LETTERS != 0 =>
            {
                letters.push(drawn);
                *most = (most.0.max(high.0), most.1.max(high.1));
            }
            _ => {
                flush(&mut piece, &mut out);
                piece = Some((drawn.to_string(), font, high));
            }
        }
        if class != Class::Ordinary {
            flush(&mut piece, &mut out);
        }
        out.space(match class {
            Class::Binary if spaced => MEDIUM * em,
            Class::Relation if spaced && !last => THICK * em,
            Class::Relation if spaced => THICK * em,
            Class::Punctuation if spaced => THIN * em,
            _ => 0.,
        });
        *before = class;
    }
    flush(&mut piece, &mut out);
    (out, stops)
}

// ---- Rows ----------------------------------------------------------------

/// A dotted square where something is still to be typed.
fn placeholder(at: At, setting: &Setting<'_>) -> Laid {
    let em = at.em(setting);
    let (w, h) = (0.5 * em, 0.62 * em);
    let pad = 0.06 * em;
    let path = vec![
        Segment::Move((pad, -h)),
        Segment::Line((pad + w, -h)),
        Segment::Line((pad + w, 0.)),
        Segment::Line((pad, 0.)),
        Segment::Close,
    ];
    let width = (0.03 * em).max(0.5);
    Laid {
        width: w + 2. * pad,
        ascent: h,
        descent: 0.,
        marks: vec![Mark::Stroke {
            path,
            paint: Paint::Solid(setting.color),
            width,
            dash: vec![2. * width, 2. * width],
            cap: Cap::Flat,
            join: Join::Miter,
        }],
        rows: Vec::new(),
    }
}

/// An argument of a structure: its row, or the square that stands for one
/// not yet typed.
fn argument(of: &Row, at: At, setting: &Setting<'_>) -> Laid {
    if of.is_empty() && at.depth <= MAX_DEPTH {
        let mut square = placeholder(at, setting);
        // A caret in it stands in its middle.
        square.rows.push(RowBox {
            row: key(of),
            x: 0.,
            y: 0.,
            stops: vec![square.width / 2.],
            ascent: square.ascent,
            descent: 0.12 * at.em(setting),
        });
        square
    } else {
        row(of, at, setting)
    }
}

fn row(of: &Row, at: At, setting: &Setting<'_>) -> Laid {
    let all: Vec<&Element> = of.iter().collect();
    row_after(Class::Start, &all, key(of), at, setting)
}

/// A row, or a part of one, that goes on after something of the class
/// `before`; `key` is what stands for it.
fn row_after(
    mut before: Class,
    of: &[&Element],
    key: usize,
    at: At,
    setting: &Setting<'_>,
) -> Laid {
    let mut out = Laid::empty();
    if at.depth > MAX_DEPTH + 1 {
        return out;
    }
    let em = at.em(setting);
    let mut after_large = false;
    let mut stops = Vec::new();
    for &element in of {
        let large = matches!(element, Element::Nary { .. } | Element::Function { .. });
        // A sum or a function stands a little off what is before it, and
        // what comes after off it: the dx of an integral.
        let off = (large && before == Class::Ordinary) || after_large;
        if off && at.level <= TEXT {
            out.space(THIN * em);
        }
        after_large = large;
        match element {
            Element::Run(text) => {
                let (laid, letters) = run_with_stops(text, at, &mut before, setting);
                stops.extend(letters.into_iter().map(|x| out.width + x));
                out.push(laid);
            }
            other => {
                stops.push(out.width);
                out.push(structure(other, at, setting));
                before = Class::Ordinary;
            }
        }
    }
    stops.push(out.width);
    // A caret is as tall as a letter at least.
    let (ascent, descent) = (out.ascent.max(TALL * em), out.descent.max(0.2 * em));
    out.rows.push(RowBox {
        row: key,
        x: 0.,
        y: 0.,
        stops,
        ascent,
        descent,
    });
    out
}

/// Rows side by side as wide as the widest, each in the middle (or to a
/// side), one under another from `top` down with `gap` between; gives the
/// whole and where each baseline is.
fn stacked(rows: Vec<Laid>, gap: f64, align: f64) -> (Laid, Vec<f64>) {
    let width = rows.iter().map(|r| r.width).fold(0., f64::max);
    let mut out = Laid {
        width,
        ..Laid::empty()
    };
    let mut baselines = Vec::with_capacity(rows.len());
    let mut y = 0.;
    for (i, laid) in rows.into_iter().enumerate() {
        if i > 0 {
            y += gap;
        }
        y += laid.ascent;
        baselines.push(y);
        let (x, descent) = ((width - laid.width) * align, laid.descent);
        out.put(laid, x, y);
        y += descent;
    }
    out.descent = y;
    (out, baselines)
}

/// `laid` moved down so that it is as far above the axis as below it.
fn centred(mut laid: Laid, em: f64) -> Laid {
    let half = laid.height() / 2.;
    let down = laid.ascent - (half + AXIS * em);
    let marks = std::mem::take(&mut laid.marks);
    let mut rows = std::mem::take(&mut laid.rows);
    for row in &mut rows {
        row.y += down;
    }
    let mut out = Laid {
        width: laid.width,
        ascent: half + AXIS * em,
        descent: half - AXIS * em,
        marks: Vec::new(),
        rows,
    };
    out.marks.extend(
        marks
            .into_iter()
            .map(|m| moved(m, Affine::translate(0., down))),
    );
    out
}

// ---- Structures ----------------------------------------------------------

fn structure(element: &Element, at: At, setting: &Setting<'_>) -> Laid {
    let em = at.em(setting);
    let thick = (RULE * em).max(0.6);
    match element {
        Element::Run(text) => run(text, at, &mut Class::Start, setting),
        Element::Fraction { kind, num, den } => fraction(*kind, num, den, at, setting),
        Element::Script {
            base,
            sub,
            sup,
            before,
        } => {
            let mut of = argument(base, at.inside(), setting);
            let sub = sub.as_ref().map(|s| argument(s, at.script(), setting));
            // Primes are drawn high and small as they are: they stand
            // after the base in its own size.
            let primes = sup.as_ref().filter(|s| !*before && is_primes(s));
            if let Some(primes) = primes {
                of.push(row(primes, at.inside(), setting));
                return match sub {
                    Some(sub) => scripts(of, Some(sub), None, false, em),
                    None => of,
                };
            }
            let sup = sup.as_ref().map(|s| argument(s, at.script(), setting));
            scripts(of, sub, sup, *before, em)
        }
        Element::Radical { degree, body } => radical(degree.as_ref(), body, at, setting),
        Element::Nary {
            op,
            under_over,
            sub,
            sup,
            body,
        } => {
            let integral = matches!(*op, '∫'..='∳' | '⨌');
            let display = at.level == DISPLAY;
            let scale = match (display, integral) {
                (true, true) => 2.,
                (true, false) => 1.8,
                _ => 1.,
            };
            // The sign is drawn larger about the axis.
            let (c, font) = glyph(*op, Style::plain(), em * scale, setting);
            let mut sign = text(c.to_string(), font, (0., 0.), setting);
            let down = AXIS * em * (scale - 1.);
            sign.marks = std::mem::take(&mut sign.marks)
                .into_iter()
                .map(|m| moved(m, Affine::translate(0., down)))
                .collect();
            sign.ascent = AXIS * em + 0.53 * em * scale;
            sign.descent = 0.53 * em * scale - AXIS * em;
            let sub = sub.as_ref().map(|s| argument(s, at.script(), setting));
            let sup = sup.as_ref().map(|s| argument(s, at.script(), setting));
            let mut out = if under_over.unwrap_or(display && !integral) {
                limits(sign, sub, sup, em)
            } else {
                scripts(sign, sub, sup, false, em)
            };
            out.space(THIN * em);
            out.push(argument(body, at.inside(), setting));
            out
        }
        Element::Delimited {
            open,
            close,
            separator,
            parts,
        } => {
            let inside: Vec<Laid> = parts
                .iter()
                .map(|p| argument(p, at.inside(), setting))
                .collect();
            let above = inside.iter().map(|p| p.ascent).fold(0., f64::max);
            let below = inside.iter().map(|p| p.descent).fold(0., f64::max);
            let mut out = Laid::empty();
            if let Some(open) = open {
                out.push(delimiter(*open, above, below, em, setting));
            }
            for (i, part) in inside.into_iter().enumerate() {
                if i > 0 {
                    out.push(delimiter(*separator, above, below, em, setting));
                }
                out.push(part);
            }
            if let Some(close) = close {
                out.push(delimiter(*close, above, below, em, setting));
            }
            out
        }
        Element::Matrix { rows, places } => {
            let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
            // A cell left empty is a place to type in, if they show.
            let cell = |c: &Row| match places {
                true => argument(c, at.inside(), setting),
                false => row(c, at.inside(), setting),
            };
            let cells: Vec<Vec<Laid>> = rows.iter().map(|r| r.iter().map(cell).collect()).collect();
            let widths: Vec<f64> = (0..columns)
                .map(|j| {
                    let column = cells.iter().filter_map(|r| r.get(j));
                    column.map(|c| c.width).fold(0., f64::max)
                })
                .collect();
            let gap = 0.8 * em;
            let lines = cells.into_iter().map(|cells| {
                let mut line = Laid {
                    // A row is as tall as a letter at least.
                    ascent: TALL * em,
                    descent: 0.1 * em,
                    ..Laid::empty()
                };
                let mut x = 0.;
                for (j, cell) in cells.into_iter().enumerate() {
                    line.ascent = line.ascent.max(cell.ascent);
                    line.descent = line.descent.max(cell.descent);
                    let left = x + (widths[j] - cell.width) / 2.;
                    line.put(cell, left, 0.);
                    x += widths[j] + gap;
                }
                line.width = (x - gap).max(0.);
                line
            });
            let (all, _) = stacked(lines.collect(), 0.35 * em, 0.5);
            centred(all, em)
        }
        Element::Accent { mark, body } => {
            let of = argument(body, at.inside(), setting);
            accent(*mark, of, em, setting)
        }
        Element::Bar { over, body } => {
            let mut out = argument(body, at.inside(), setting);
            let gap = 2. * thick;
            let y = if *over {
                out.ascent += gap + thick;
                -out.ascent
            } else {
                out.descent += gap + thick;
                out.descent - thick
            };
            out.marks.push(rule(0., y, out.width, thick, setting));
            out
        }
        Element::GroupChar {
            mark,
            over,
            on_line,
            body,
        } => {
            let of = argument(body, at.inside(), setting);
            let along = group_mark(*mark, of.width.max(0.6 * em), em, setting);
            let (width, gap) = (of.width.max(along.width), 0.1 * em);
            let (rise, fall) = (of.ascent, of.descent);
            // How far the mark is under the body.
            let apart = if *over {
                -(rise + gap + along.descent)
            } else {
                fall + gap + along.ascent
            };
            let (body_at, mark_at) = if *on_line { (-apart, 0.) } else { (0., apart) };
            let mut out = Laid {
                width,
                ascent: (rise - body_at).max(along.ascent - mark_at),
                descent: (fall + body_at).max(along.descent + mark_at),
                marks: Vec::new(),
                rows: Vec::new(),
            };
            out.put(along, 0., mark_at);
            let x = (width - of.width) / 2.;
            out.put(of, x, body_at);
            out
        }
        Element::Limit { over, base, limit } => {
            let of = argument(base, at.inside(), setting);
            let limit = argument(limit, at.script(), setting);
            if at.level != DISPLAY && at.inline {
                // In a line of text it stands beside, as a script.
                let (sub, sup) = if *over {
                    (None, Some(limit))
                } else {
                    (Some(limit), None)
                };
                scripts(of, sub, sup, false, em)
            } else if *over {
                limits(of, None, Some(limit), em)
            } else {
                limits(of, Some(limit), None, em)
            }
        }
        Element::Function { name, body } => {
            let mut out = row(name, at.inside(), setting);
            // What is in brackets stands right after the name.
            if !matches!(body.first(), Some(Element::Delimited { .. })) {
                out.space(THIN * em);
            }
            out.push(argument(body, at.inside(), setting));
            out
        }
        Element::Array { rows } => array(rows, at, setting),
        Element::Box(body) => row(body, at.inside(), setting),
        Element::Border {
            body,
            hidden,
            strikes,
        } => {
            let of = argument(body, at.inside(), setting);
            let pad = 0.12 * em;
            let (w, top, bottom) = (of.width + 2. * pad, -(of.ascent + pad), of.descent + pad);
            let mut out = Laid {
                width: w,
                ascent: -top,
                descent: bottom,
                marks: Vec::new(),
                rows: Vec::new(),
            };
            out.put(of, pad, 0.);
            let half = thick / 2.;
            let (l, r, t, b) = (half, w - half, top + half, bottom - half);
            let sides = [
                [(l, t), (r, t)],
                [(l, b), (r, b)],
                [(l, t), (l, b)],
                [(r, t), (r, b)],
            ];
            for (side, hidden) in sides.iter().zip(hidden) {
                if !hidden {
                    out.marks.push(line(side, thick, setting));
                }
            }
            let middle = (top + bottom) / 2.;
            let across = [
                [(l, middle), (r, middle)],
                [(w / 2., t), (w / 2., b)],
                [(l, b), (r, t)],
                [(l, t), (r, b)],
            ];
            for (strike, shown) in across.iter().zip(strikes) {
                if *shown {
                    out.marks.push(line(strike, thick, setting));
                }
            }
            out
        }
        Element::Phantom { body, show, zero } => {
            let mut out = argument(body, at.inside(), setting);
            if !show {
                out.marks.clear();
            }
            if zero[0] {
                out.width = 0.;
            }
            if zero[1] {
                out.ascent = 0.;
            }
            if zero[2] {
                out.descent = 0.;
            }
            out
        }
    }
}

fn fraction(kind: FractionKind, num: &Row, den: &Row, at: At, setting: &Setting<'_>) -> Laid {
    let em = at.em(setting);
    let thick = (RULE * em).max(0.6);
    match kind {
        FractionKind::Linear | FractionKind::Skewed => {
            let skewed = kind == FractionKind::Skewed;
            let part = at.inside();
            let (num, den) = (argument(num, part, setting), argument(den, part, setting));
            let slash = delimiter('/', num.ascent.max(den.ascent), den.descent, em, setting);
            let mut out = Laid::empty();
            if skewed {
                // The numerator stands higher, the denominator lower.
                let (up, wide) = (0.3 * em, num.width);
                out.ascent = num.ascent + up;
                out.put(num, 0., -up);
                out.width = wide;
                out.push(slash);
                let (x, down, wide) = (out.width, 0.1 * em, den.width);
                out.descent = out.descent.max(den.descent + down);
                out.put(den, x, down);
                out.width += wide;
            } else {
                out.push(num);
                out.push(slash);
                out.push(den);
            }
            out
        }
        FractionKind::Bar | FractionKind::NoBar => {
            let (num, den) = (
                argument(num, at.part(), setting),
                argument(den, at.part(), setting),
            );
            // How far the two baselines are from this one, as Excel sets
            // them, and how near the bar they may come: further off it in
            // a display.
            let (gap, rise, fall) = if at.level == DISPLAY {
                (3. * thick, 0.76 * em, 0.675 * em)
            } else {
                (thick, 0.587 * em, 0.505 * em)
            };
            let pad = 0.03 * em;
            let width = num.width.max(den.width) + 2. * pad;
            let axis = AXIS * em;
            let up = rise.max(axis + thick / 2. + gap + num.descent);
            let down = fall.max(-axis + thick / 2. + gap + den.ascent);
            let mut out = Laid {
                width,
                ascent: up + num.ascent,
                descent: down + den.descent,
                marks: Vec::new(),
                rows: Vec::new(),
            };
            let (left, right) = ((width - num.width) / 2., (width - den.width) / 2.);
            out.put(num, left, -up);
            out.put(den, right, down);
            if kind == FractionKind::Bar {
                out.marks
                    .push(rule(0., -axis - thick / 2., width, thick, setting));
            }
            // A little air on both sides.
            let mut spaced = Laid::empty();
            spaced.space(0.06 * em);
            spaced.push(out);
            spaced.space(0.06 * em);
            spaced
        }
    }
}

/// Whether a superscript is nothing but primes.
fn is_primes(row: &Row) -> bool {
    !row.is_empty()
        && row.iter().all(|e| match e {
            Element::Run(run) => {
                !run.text.is_empty() && run.text.chars().all(|c| matches!(c, '′' | '″' | '‴'))
            }
            _ => false,
        })
}

/// A base with a subscript, a superscript or both, after it or before.
fn scripts(base: Laid, sub: Option<Laid>, sup: Option<Laid>, before: bool, em: f64) -> Laid {
    // How far the superscript's baseline is raised and the subscript's
    // lowered: with the base where it is tall or deep, never less than a
    // letter's scripts are.
    let mut up = sup.as_ref().map_or(0., |s| {
        (base.ascent - 0.3 * em)
            .max(0.37 * em)
            .max(s.descent + 0.25 * X_HEIGHT * em)
    });
    let mut down = sub.as_ref().map_or(0., |s| {
        (base.descent + 0.12 * em)
            .max(0.207 * em)
            .max(s.ascent - 0.8 * X_HEIGHT * em)
    });
    if let (Some(sub), Some(sup)) = (&sub, &sup) {
        // The two keep off each other.
        let between = (up - sup.descent) + (down - sub.ascent);
        let least = 4. * RULE * em;
        if between < least {
            down += (least - between) / 2.;
            up += (least - between) / 2.;
        }
    }
    let wide = [&sub, &sup]
        .into_iter()
        .flatten()
        .map(|s| s.width)
        .fold(0., f64::max);
    let air = 0.05 * em;
    let mut out = Laid {
        width: base.width + wide + air,
        ascent: base.ascent,
        descent: base.descent,
        marks: Vec::new(),
        rows: Vec::new(),
    };
    let (start, at) = if before {
        (wide + air, 0.)
    } else {
        (0., base.width)
    };
    out.put(base, start, 0.);
    if let Some(sup) = sup {
        out.ascent = out.ascent.max(up + sup.ascent);
        let x = if before { wide - sup.width } else { at };
        out.put(sup, x, -up);
    }
    if let Some(sub) = sub {
        out.descent = out.descent.max(down + sub.descent);
        let x = if before { wide - sub.width } else { at };
        out.put(sub, x, down);
    }
    out
}

/// A base with what is under and over it, each in the middle.
fn limits(base: Laid, under: Option<Laid>, over: Option<Laid>, em: f64) -> Laid {
    let wide = [&under, &over]
        .into_iter()
        .flatten()
        .map(|s| s.width)
        .fold(base.width, f64::max);
    let mut out = Laid {
        width: wide,
        ascent: base.ascent,
        descent: base.descent,
        marks: Vec::new(),
        rows: Vec::new(),
    };
    if let Some(over) = over {
        let y = base.ascent + 0.12 * em + over.descent;
        out.ascent = y + over.ascent;
        let x = (wide - over.width) / 2.;
        out.put(over, x, -y);
    }
    if let Some(under) = under {
        let y = base.descent + 0.17 * em + under.ascent;
        out.descent = y + under.descent;
        let x = (wide - under.width) / 2.;
        out.put(under, x, y);
    }
    let x = (wide - base.width) / 2.;
    out.put(base, x, 0.);
    out
}

fn radical(degree: Option<&Row>, body: &Row, at: At, setting: &Setting<'_>) -> Laid {
    let em = at.em(setting);
    let thick = (RULE * em).max(0.6);
    let of = argument(body, at.inside(), setting);
    let gap = if at.level == DISPLAY {
        thick + 0.25 * X_HEIGHT * em
    } else {
        1.25 * thick
    };
    // The bar's middle, and the foot of the sign.
    let top = -(of.ascent.max(X_HEIGHT * em) + gap + thick / 2.);
    let bottom = of.descent.max(0.15 * em);
    let tick = (0.5 * (bottom - top)).min(0.6 * em);
    let hook = 0.55 * em;
    // A degree not yet typed is a place to type in.
    let degree = degree.map(|d| {
        argument(
            d,
            At {
                level: SMALLEST,
                depth: at.depth + 1,
                ..at
            },
            setting,
        )
    });
    // A wide degree pushes the sign to the right.
    let shift = degree
        .as_ref()
        .map_or(0., |d| (d.width - 0.25 * em).max(0.));
    let mut out = Laid {
        width: shift + hook + of.width + 0.08 * em,
        ascent: -top + thick,
        descent: bottom,
        marks: Vec::new(),
        rows: Vec::new(),
    };
    let points = [
        (shift + 0.04 * em, bottom - 0.85 * tick),
        (shift + 0.15 * em, bottom - tick),
        (shift + 0.33 * em, bottom - thick / 2.),
        (shift + hook, top),
        (out.width, top),
    ];
    out.marks.push(line(&points, thick, setting));
    if let Some(degree) = degree {
        let y = bottom - tick - 0.12 * em - degree.descent;
        out.ascent = out.ascent.max(degree.ascent - y);
        let x = (shift + 0.3 * em - degree.width).max(0.);
        out.put(degree, x, y);
    }
    out.put(of, shift + hook, 0.);
    out
}

/// Stands for a piece of a row of equations one under another while they
/// are put together; no row is at this place in memory.
const PIECE: usize = usize::MAX;

/// Equations one under another, what is before each `&` ending where
/// what is after it begins.
fn array(rows: &[Row], at: At, setting: &Setting<'_>) -> Laid {
    let em = at.em(setting);
    // The pieces of each row between its marks, which stand in the
    // row's own runs.
    let pieces: Vec<Vec<Laid>> = rows
        .iter()
        .map(|of| {
            // The runs cut at their marks, which stand while the pieces
            // are laid out; the structures are the row's own.
            let cut: Vec<Vec<Element>> = of
                .iter()
                .map(|element| match element {
                    Element::Run(run) if run.text.contains('&') && !run.style.literal => {
                        let parts = run.text.split('&').map(|part| {
                            Element::Run(Run {
                                text: part.to_owned(),
                                style: run.style,
                            })
                        });
                        parts.collect()
                    }
                    _ => Vec::new(),
                })
                .collect();
            let mut pieces: Vec<Vec<&Element>> = vec![Vec::new()];
            for (element, parts) in of.iter().zip(&cut) {
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        pieces.push(Vec::new());
                    }
                    let empty = matches!(part, Element::Run(run) if run.text.is_empty());
                    if let (Some(piece), false) = (pieces.last_mut(), empty) {
                        piece.push(part);
                    }
                }
                if let (Some(piece), true) = (pieces.last_mut(), parts.is_empty()) {
                    piece.push(element);
                }
            }
            // What follows a mark goes on from what was before it: the
            // equals sign there has its space on both sides.
            let after = |i: usize| {
                if i == 0 {
                    Class::Start
                } else {
                    Class::Ordinary
                }
            };
            pieces
                .iter()
                .enumerate()
                // A piece stands for the part of the row it was cut from,
                // which is put together below.
                .map(|(i, p)| row_after(after(i), p, PIECE, at.inside(), setting))
                .collect()
        })
        .collect();
    let columns = pieces.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<f64> = (0..columns)
        .map(|j| {
            let column = pieces.iter().filter_map(|r| r.get(j));
            column.map(|c| c.width).fold(0., f64::max)
        })
        .collect();
    let lines = pieces.into_iter().zip(rows).map(|(cells, of)| {
        let mut line = Laid {
            ascent: TALL * em,
            descent: 0.1 * em,
            ..Laid::empty()
        };
        let alone = columns == 1;
        let mut x = 0.;
        for (j, cell) in cells.into_iter().enumerate() {
            line.ascent = line.ascent.max(cell.ascent);
            line.descent = line.descent.max(cell.descent);
            // Before a mark to the right, after it to the left.
            let left = match (alone, j % 2) {
                (true, _) => (widths[j] - cell.width) / 2.,
                (false, 0) => widths[j] - cell.width,
                _ => 0.,
            };
            line.put(cell, x + left, 0.);
            x += widths[j];
        }
        line.width = widths.iter().sum();
        // The places of the pieces, one after another, are the row's: the
        // end of one is before the mark that parts it from the next.
        let mut whole = RowBox {
            row: key(of),
            ascent: line.ascent,
            descent: line.descent.max(0.2 * em),
            ..RowBox::default()
        };
        line.rows.retain(|row| {
            if row.row == PIECE && row.y == 0. {
                whole.stops.extend(row.stops.iter().map(|at| row.x + at));
            }
            row.row != PIECE
        });
        line.rows.push(whole);
        line
    });
    let (all, _) = stacked(lines.collect(), 0.3 * em, 0.);
    centred(all, em)
}

// ---- What stretches --------------------------------------------------------

/// A delimiter beside something that reaches `above` and `below` the
/// baseline: the font's own while that is tall enough, a path as tall as
/// is needed otherwise.
fn delimiter(c: char, above: f64, below: f64, em: f64, setting: &Setting<'_>) -> Laid {
    let axis = AXIS * em;
    // As far above the axis as below it.
    let half = (above - axis).max(below + axis);
    if 2. * half <= 1.1 * em || !is_drawn(c) {
        return sign(c, em, setting);
    }
    let half = half + 0.05 * em;
    let (top, bottom) = (-axis - half, -axis + half);
    let thick = (RULE * em).max(0.6);
    let tall = bottom - top;
    let wide = match c {
        '(' | ')' => (0.2 * tall).clamp(0.38 * em, 0.7 * em),
        '{' | '}' => (0.12 * tall).clamp(0.45 * em, 0.7 * em),
        '⟨' | '⟩' | '/' => (0.18 * tall).clamp(0.3 * em, 0.8 * em),
        '‖' => 0.45 * em,
        '|' | '│' | '∣' => 0.25 * em,
        _ => 0.36 * em,
    };
    let pad = 0.07 * em;
    // The shape as an opening delimiter has it, from 0 to `wide`; one
    // that closes is the same mirrored.
    let closes = matches!(c, ')' | ']' | '}' | '⟩' | '⌋' | '⌉');
    let x = |share: f64| {
        let x = pad + share * (wide - 2. * pad);
        if closes { wide - x } else { x }
    };
    let middle = (top + bottom) / 2.;
    let mut marks = Vec::new();
    match c {
        '(' | ')' => {
            // A crescent: thick in the middle, pointed at its ends.
            let bulge = 0.3 * tall;
            let inner = x(1.) + (x(0.) - x(1.)) * 0.55;
            marks.push(Mark::Fill {
                path: vec![
                    Segment::Move((x(1.), top)),
                    Segment::Cubic(
                        (x(-0.3), top + bulge),
                        (x(-0.3), bottom - bulge),
                        (x(1.), bottom),
                    ),
                    Segment::Cubic(
                        (inner - (x(1.) - inner) * 0.6, bottom - bulge),
                        (inner - (x(1.) - inner) * 0.6, top + bulge),
                        (x(1.), top),
                    ),
                    Segment::Close,
                ],
                paint: Paint::Solid(setting.color),
            });
        }
        '[' | ']' => marks.push(line(
            &[
                (x(1.), top),
                (x(0.2), top),
                (x(0.2), bottom),
                (x(1.), bottom),
            ],
            thick,
            setting,
        )),
        '⌊' | '⌋' => marks.push(line(
            &[(x(0.2), top), (x(0.2), bottom), (x(1.), bottom)],
            thick,
            setting,
        )),
        '⌈' | '⌉' => marks.push(line(
            &[(x(1.), top), (x(0.2), top), (x(0.2), bottom)],
            thick,
            setting,
        )),
        '{' | '}' => {
            let (spine, turn) = (x(0.5), (0.25 * tall).min(0.5 * em));
            marks.push(stroke(
                vec![
                    Segment::Move((x(1.), top)),
                    Segment::Cubic((spine, top), (spine, top), (spine, top + turn)),
                    Segment::Line((spine, middle - turn)),
                    Segment::Cubic((spine, middle), (spine, middle), (x(0.), middle)),
                    Segment::Cubic((spine, middle), (spine, middle), (spine, middle + turn)),
                    Segment::Line((spine, bottom - turn)),
                    Segment::Cubic((spine, bottom), (spine, bottom), (x(1.), bottom)),
                ],
                thick,
                setting,
            ));
        }
        '⟨' | '⟩' => marks.push(line(
            &[(x(1.), top), (x(0.), middle), (x(1.), bottom)],
            thick,
            setting,
        )),
        '/' => marks.push(line(&[(x(1.), top), (x(0.), bottom)], thick, setting)),
        '‖' => {
            for share in [0.2, 0.8] {
                marks.push(line(&[(x(share), top), (x(share), bottom)], thick, setting));
            }
        }
        _ => marks.push(line(&[(x(0.5), top), (x(0.5), bottom)], thick, setting)),
    }
    Laid {
        width: wide,
        ascent: -top,
        descent: bottom,
        marks,
        rows: Vec::new(),
    }
}

/// The delimiters that are drawn as paths when they must be tall.
fn is_drawn(c: char) -> bool {
    matches!(
        c,
        '(' | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '⟨'
            | '⟩'
            | '⌊'
            | '⌋'
            | '⌈'
            | '⌉'
            | '|'
            | '│'
            | '∣'
            | '‖'
            | '/'
    )
}

/// An accent over `of`: a rule, a path as wide as it for the ones that
/// stretch, the font's own mark otherwise.
fn accent(mark: char, of: Laid, em: f64, setting: &Setting<'_>) -> Laid {
    let thick = (RULE * em).max(0.6);
    let gap = 0.08 * em;
    let width = of.width;
    let top = -(of.ascent.max(X_HEIGHT * em) + gap);
    let tall = 0.16 * em;
    let mut marks = Vec::new();
    let mut high = tall;
    let wide = width.max(0.35 * em);
    let left = (width - wide) / 2.;
    match mark {
        '\u{305}' | '\u{304}' | '\u{332}' => {
            high = thick;
            marks.push(rule(left, top - thick, wide, thick, setting));
        }
        '\u{302}' if width > 0.8 * em => marks.push(line(
            &[
                (left, top),
                (left + wide / 2., top - tall),
                (left + wide, top),
            ],
            thick,
            setting,
        )),
        '\u{30C}' if width > 0.8 * em => marks.push(line(
            &[
                (left, top - tall),
                (left + wide / 2., top),
                (left + wide, top - tall),
            ],
            thick,
            setting,
        )),
        '\u{303}' if width > 0.8 * em => {
            let y = top - tall / 2.;
            marks.push(stroke(
                vec![
                    Segment::Move((left, y + tall / 2.)),
                    Segment::Cubic(
                        (left + wide * 0.3, y - tall * 1.5),
                        (left + wide * 0.7, y + tall * 1.5),
                        (left + wide, y - tall / 2.),
                    ),
                ],
                thick,
                setting,
            ));
        }
        '\u{20D7}' | '\u{20D6}' | '\u{20E1}' => {
            let y = top - tall / 2.;
            marks.extend(arrow(
                (left, y),
                (left + wide, y),
                mark != '\u{20D7}',
                mark != '\u{20D6}',
                tall,
                thick,
                setting,
            ));
        }
        _ => {
            // The mark that stands alone where there is one of the
            // combining mark.
            let alone = match mark {
                '\u{300}' => '`',
                '\u{301}' => '´',
                '\u{302}' => 'ˆ',
                '\u{303}' => '˜',
                '\u{306}' => '˘',
                '\u{307}' => '˙',
                '\u{308}' => '¨',
                '\u{30A}' => '˚',
                '\u{30C}' => 'ˇ',
                other => other,
            };
            let (c, font) = glyph(alone, Style::plain(), em, setting);
            let wide = f64::from(setting.measure.width(&c.to_string(), &font));
            // Such a mark is drawn over a small letter: it goes as much
            // higher as what it is over is taller.
            let up = of.ascent.max(X_HEIGHT * em) - X_HEIGHT * em;
            high = 0.25 * em;
            marks.push(Mark::Text {
                text: c.to_string(),
                font,
                color: setting.color,
                spacing: 0.,
                place: Affine::translate((width - wide) / 2., -up),
                clip: None,
            });
        }
    }
    let mut out = Laid {
        width,
        ascent: -top + high,
        descent: of.descent,
        marks,
        rows: Vec::new(),
    };
    out.put(of, 0., 0.);
    out
}

/// A line with a head at either end or both.
fn arrow(
    from: Point,
    to: Point,
    back: bool,
    forth: bool,
    tall: f64,
    thick: f64,
    setting: &Setting<'_>,
) -> Vec<Mark> {
    let mut marks = vec![line(&[from, to], thick, setting)];
    let head = |tip: Point, way: f64| {
        line(
            &[
                (tip.0 - way * tall, tip.1 - tall / 2.),
                tip,
                (tip.0 - way * tall, tip.1 + tall / 2.),
            ],
            thick,
            setting,
        )
    };
    if forth {
        marks.push(head(to, 1.));
    }
    if back {
        marks.push(head(from, -1.));
    }
    marks
}

/// What a group character is along something `width` wide: a brace lying
/// down, an arrow, or the character itself.
fn group_mark(mark: char, width: f64, em: f64, setting: &Setting<'_>) -> Laid {
    let thick = (RULE * em).max(0.6);
    let tall = 0.28 * em;
    let middle = width / 2.;
    let turn = (0.25 * width).min(tall);
    // A brace opening downward (over something), from 0 down to `tall`.
    let brace = |tip: f64, ends: f64| {
        let spine = (tip + ends) / 2.;
        stroke(
            vec![
                Segment::Move((0., ends)),
                Segment::Cubic((0., spine), (0., spine), (turn, spine)),
                Segment::Line((middle - turn, spine)),
                Segment::Cubic((middle, spine), (middle, spine), (middle, tip)),
                Segment::Cubic((middle, spine), (middle, spine), (middle + turn, spine)),
                Segment::Line((width - turn, spine)),
                Segment::Cubic((width, spine), (width, spine), (width, ends)),
            ],
            thick,
            setting,
        )
    };
    let marks = match mark {
        '⏞' => vec![brace(-tall, 0.)],
        '⏟' => vec![brace(0., -tall)],
        '←' | '→' | '↔' | '⇐' | '⇒' | '⇔' => arrow(
            (0., -tall / 2.),
            (width, -tall / 2.),
            !matches!(mark, '→' | '⇒'),
            !matches!(mark, '←' | '⇐'),
            tall * 0.7,
            thick,
            setting,
        ),
        _ => {
            let mut one = sign(mark, em, setting);
            let x = (width - one.width).max(0.) / 2.;
            one.marks = std::mem::take(&mut one.marks)
                .into_iter()
                .map(|m| moved(m, Affine::translate(x, 0.)))
                .collect();
            one.width = width.max(one.width);
            return one;
        }
    };
    Laid {
        width,
        ascent: tall,
        descent: 0.,
        marks,
        rows: Vec::new(),
    }
}

/// The font of mathematics a machine has, by what its measure can find.
pub fn math_font(measure: &dyn Measure) -> Option<&'static str> {
    MATH_FONTS.iter().copied().find(|f| measure.has_family(f))
}

/// Whether a character is one of the large operators' own, which a
/// reader of linear form and this agree on.
pub fn is_large_operator(c: char) -> bool {
    linear::is_nary(c)
}

#[cfg(test)]
mod tests;
