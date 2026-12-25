//! Equations as Office writes them (OMML, `m:oMath`): a tree of runs and
//! of the structures mathematics is set in, read from a file by
//! `zcel_io`, laid out by [`layout`] and written in linear form
//! (UnicodeMath) by [`linear`].

pub mod edit;
pub mod gallery;
#[cfg(test)]
mod hostile;
pub mod layout;
pub mod linear;

/// What is set side by side on one baseline.
pub type Row = Vec<Element>;

/// How deep structures may be nested in one another. What a file nests
/// deeper is left out when it is read, and nothing here recurses further.
pub const MAX_DEPTH: usize = 40;
/// How many elements one equation may hold; a file's further ones are
/// left out.
pub const MAX_ELEMENTS: usize = 20_000;
/// How many columns a matrix may have, as many as its count can say in a
/// file. Its rows are as long as the longest, so it is held to
/// [`MAX_ELEMENTS`] cells too, given or not.
pub const MAX_COLUMNS: usize = 255;

/// Whether a matrix of `rows` by `columns` is no larger than one may be.
pub fn is_matrix_size(rows: usize, columns: usize) -> bool {
    columns <= MAX_COLUMNS && rows.saturating_mul(columns) <= MAX_ELEMENTS
}

/// An equation in the text of a shape.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Equation {
    /// Whether it stands as a paragraph of its own (`m:oMathPara`), set in
    /// display style, or in a line of text.
    pub display: bool,
    pub justify: Justify,
    pub row: Row,
}

/// Where a display equation lies in its paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    /// In the middle, the lines of one equation aligned with each other;
    /// what Office does when nothing is said.
    #[default]
    CenterGroup,
    Center,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Run(Run),
    Fraction {
        kind: FractionKind,
        num: Row,
        den: Row,
    },
    /// A base with a subscript, a superscript or both, after it or (as
    /// `m:sPre` has them) before it.
    Script {
        base: Row,
        sub: Option<Row>,
        sup: Option<Row>,
        before: bool,
    },
    Radical {
        degree: Option<Row>,
        body: Row,
    },
    /// A sum, an integral or the like over what follows it.
    Nary {
        op: char,
        /// Whether the limits are above and below the operator rather
        /// than beside it; `None` leaves it to the operator and the style.
        under_over: Option<bool>,
        sub: Option<Row>,
        sup: Option<Row>,
        body: Row,
    },
    /// Parts between delimiters that grow with them. A delimiter that is
    /// `None` is not drawn.
    Delimited {
        open: Option<char>,
        close: Option<char>,
        separator: char,
        parts: Vec<Row>,
    },
    Matrix {
        rows: Vec<Vec<Row>>,
        /// Whether a cell left empty shows a place to type in (it does
        /// not where `m:plcHide` is on).
        places: bool,
    },
    /// A mark over the body, as wide as it where it stretches.
    Accent {
        mark: char,
        body: Row,
    },
    Bar {
        over: bool,
        body: Row,
    },
    /// A brace or an arrow along the body.
    GroupChar {
        mark: char,
        over: bool,
        /// The mark stands on the line, and the body over or under it, as
        /// words over an arrow; else the body does.
        on_line: bool,
        body: Row,
    },
    /// A limit under or over a base.
    Limit {
        over: bool,
        base: Row,
        limit: Row,
    },
    Function {
        name: Row,
        body: Row,
    },
    /// Equations one under another, aligned at their `&`.
    Array {
        rows: Vec<Row>,
    },
    /// A group that only holds together.
    Box(Row),
    Border {
        body: Row,
        /// Top, bottom, left and right: whether that side is left out.
        hidden: [bool; 4],
        /// Struck through across, down, and from the bottom left and the
        /// top left corners.
        strikes: [bool; 4],
    },
    /// Takes room without showing, or shows without taking room.
    Phantom {
        body: Row,
        show: bool,
        /// Whether it takes no width, no height above and none below.
        zero: [bool; 3],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FractionKind {
    #[default]
    Bar,
    /// Numerator and denominator on a slope, about a slash.
    Skewed,
    /// On one line, about a slash.
    Linear,
    /// One over the other with no bar.
    NoBar,
}

/// Text in one style.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

impl Run {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: Style::default(),
        }
    }
}

/// How a run's letters are set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Letters are italic unless a run says otherwise; digits and signs
    /// never are.
    pub italic: bool,
    pub bold: bool,
    pub face: Face,
    /// Ordinary text among the mathematics (`m:nor`): upright, spaced as
    /// text.
    pub normal: bool,
    /// Taken as it is (`m:lit`): an operator in it is not one.
    pub literal: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            italic: true,
            bold: false,
            face: Face::Roman,
            normal: false,
            literal: false,
        }
    }
}

impl Style {
    /// Upright (`m:sty` `p`).
    pub fn plain() -> Self {
        Self {
            italic: false,
            ..Self::default()
        }
    }
}

/// The alphabets of mathematics (`m:scr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    #[default]
    Roman,
    Script,
    Fraktur,
    DoubleStruck,
    SansSerif,
    Monospace,
}

impl Equation {
    /// The same with runs side by side in one style joined, which is how
    /// two equations are compared whatever runs they were written in.
    #[must_use]
    pub fn joined(&self) -> Self {
        Self {
            row: joined(&self.row),
            ..self.clone()
        }
    }

    /// How many elements it holds.
    pub fn len(&self) -> usize {
        fn count(row: &Row) -> usize {
            let mut n = row.len();
            for element in row {
                element.each_row(&mut |r| n += count(r));
            }
            n
        }
        count(&self.row)
    }

    pub fn is_empty(&self) -> bool {
        self.row.is_empty()
    }

    /// Every row of the equation, the whole first and each structure's
    /// after the row it stands in, in the order they are read. A row's
    /// place here is its number wherever rows are told apart.
    pub fn rows(&self) -> Vec<&Row> {
        fn walk<'a>(row: &'a Row, out: &mut Vec<&'a Row>) {
            out.push(row);
            for element in row {
                let mut inside = Vec::new();
                element.each_row(&mut |r| inside.push(r));
                for r in inside {
                    walk(r, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.row, &mut out);
        out
    }
}

fn joined(row: &Row) -> Row {
    let mut out: Row = Vec::new();
    for element in row {
        let mut element = element.clone();
        element.each_row_mut(&mut |r| *r = joined(r));
        match (&mut element, out.last_mut()) {
            (Element::Run(run), _) if run.text.is_empty() => {}
            (Element::Run(run), Some(Element::Run(last))) if last.style == run.style => {
                last.text.push_str(&run.text);
            }
            _ => out.push(element),
        }
    }
    out
}

/// Whether structures are nested in `row` more than `most` deep. It looks
/// no further down than that.
pub fn taller(row: &[Element], most: usize) -> bool {
    row.iter().any(|element| {
        let mut found = most == 0 && !matches!(element, Element::Run(_));
        if most > 0 {
            element.each_row(&mut |r| found = found || taller(r, most - 1));
        }
        found
    })
}

impl Element {
    /// Shows `see` every row directly inside.
    pub fn each_row<'a>(&'a self, see: &mut dyn FnMut(&'a Row)) {
        match self {
            Self::Run(_) => {}
            Self::Fraction { num, den, .. } => {
                see(num);
                see(den);
            }
            Self::Script { base, sub, sup, .. } => {
                see(base);
                sub.iter().chain(sup).for_each(see);
            }
            Self::Radical { degree, body } => {
                degree.iter().for_each(&mut *see);
                see(body);
            }
            Self::Nary { sub, sup, body, .. } => {
                sub.iter().chain(sup).for_each(&mut *see);
                see(body);
            }
            Self::Delimited { parts, .. } => parts.iter().for_each(see),
            Self::Matrix { rows, .. } => rows.iter().flatten().for_each(see),
            Self::Accent { body, .. }
            | Self::Bar { body, .. }
            | Self::GroupChar { body, .. }
            | Self::Box(body)
            | Self::Border { body, .. }
            | Self::Phantom { body, .. } => see(body),
            Self::Limit { base, limit, .. } => {
                see(base);
                see(limit);
            }
            Self::Function { name, body } => {
                see(name);
                see(body);
            }
            Self::Array { rows } => rows.iter().for_each(see),
        }
    }

    pub(crate) fn each_row_mut(&mut self, see: &mut dyn FnMut(&mut Row)) {
        match self {
            Self::Run(_) => {}
            Self::Fraction { num, den, .. } => {
                see(num);
                see(den);
            }
            Self::Script { base, sub, sup, .. } => {
                see(base);
                sub.iter_mut().chain(sup).for_each(see);
            }
            Self::Radical { degree, body } => {
                degree.iter_mut().for_each(&mut *see);
                see(body);
            }
            Self::Nary { sub, sup, body, .. } => {
                sub.iter_mut().chain(sup).for_each(&mut *see);
                see(body);
            }
            Self::Delimited { parts, .. } => parts.iter_mut().for_each(see),
            Self::Matrix { rows, .. } => rows.iter_mut().flatten().for_each(see),
            Self::Accent { body, .. }
            | Self::Bar { body, .. }
            | Self::GroupChar { body, .. }
            | Self::Box(body)
            | Self::Border { body, .. }
            | Self::Phantom { body, .. } => see(body),
            Self::Limit { base, limit, .. } => {
                see(base);
                see(limit);
            }
            Self::Function { name, body } => {
                see(name);
                see(body);
            }
            Self::Array { rows } => rows.iter_mut().for_each(see),
        }
    }
}

/// A letter or digit of one of the mathematical alphabets Unicode has
/// (U+1D400 to U+1D7FF, and the letters it had before them), as the plain
/// letter and how it is set; `None` for any other character.
pub fn from_alphabet(c: char) -> Option<(char, Style)> {
    let style = |bold, italic, face| Style {
        italic,
        bold,
        face,
        ..Style::default()
    };
    // The letters Unicode had before the block, which leaves gaps for
    // them.
    let early = match c {
        'ℎ' => Some(('h', style(false, true, Face::Roman))),
        'ℬ' => Some(('B', style(false, false, Face::Script))),
        'ℰ' => Some(('E', style(false, false, Face::Script))),
        'ℱ' => Some(('F', style(false, false, Face::Script))),
        'ℋ' => Some(('H', style(false, false, Face::Script))),
        'ℐ' => Some(('I', style(false, false, Face::Script))),
        'ℒ' => Some(('L', style(false, false, Face::Script))),
        'ℳ' => Some(('M', style(false, false, Face::Script))),
        'ℛ' => Some(('R', style(false, false, Face::Script))),
        'ℯ' => Some(('e', style(false, false, Face::Script))),
        'ℊ' => Some(('g', style(false, false, Face::Script))),
        'ℴ' => Some(('o', style(false, false, Face::Script))),
        'ℭ' => Some(('C', style(false, false, Face::Fraktur))),
        'ℌ' => Some(('H', style(false, false, Face::Fraktur))),
        'ℑ' => Some(('I', style(false, false, Face::Fraktur))),
        'ℜ' => Some(('R', style(false, false, Face::Fraktur))),
        'ℨ' => Some(('Z', style(false, false, Face::Fraktur))),
        'ℂ' => Some(('C', style(false, false, Face::DoubleStruck))),
        'ℍ' => Some(('H', style(false, false, Face::DoubleStruck))),
        'ℕ' => Some(('N', style(false, false, Face::DoubleStruck))),
        'ℙ' => Some(('P', style(false, false, Face::DoubleStruck))),
        'ℚ' => Some(('Q', style(false, false, Face::DoubleStruck))),
        'ℝ' => Some(('R', style(false, false, Face::DoubleStruck))),
        'ℤ' => Some(('Z', style(false, false, Face::DoubleStruck))),
        _ => None,
    };
    if early.is_some() {
        return early;
    }
    let at = u32::from(c);
    for &(start, bold, italic, face) in LATIN {
        if (start..start + 52).contains(&at) {
            let n = (at - start) as u8;
            let plain = if n < 26 { b'A' + n } else { b'a' + n - 26 };
            let found = (char::from(plain), style(bold, italic, face));
            // The block leaves empty the places of letters Unicode had.
            return (to_alphabet(found.0, found.1) == c).then_some(found);
        }
    }
    for &(start, bold, italic) in GREEK {
        if (start..start + 58).contains(&at) {
            let plain = GREEK_LETTERS.chars().nth((at - start) as usize)?;
            return Some((plain, style(bold, italic, Face::Roman)));
        }
    }
    for &(start, bold, face) in DIGITS {
        if (start..start + 10).contains(&at) {
            let plain = char::from(b'0' + (at - start) as u8);
            return Some((plain, style(bold, false, face)));
        }
    }
    None
}

/// The character of the mathematical alphabets that is `c` set as
/// `style` says, where Unicode has one; `c` itself otherwise.
pub fn to_alphabet(c: char, style: Style) -> char {
    let found = if c.is_ascii_alphabetic() {
        let n = if c.is_ascii_uppercase() {
            u32::from(c) - u32::from('A')
        } else {
            u32::from(c) - u32::from('a') + 26
        };
        LATIN
            .iter()
            .find(|(_, bold, italic, face)| {
                // Only the roman and the sans serif letters have italics.
                let slanted = matches!(face, Face::Roman | Face::SansSerif);
                (*bold, *face) == (style.bold, style.face) && (!slanted || *italic == style.italic)
            })
            .and_then(|(start, ..)| char::from_u32(start + n))
    } else if c.is_ascii_digit() {
        DIGITS
            .iter()
            .find(|(_, bold, face)| (*bold, *face) == (style.bold, style.face))
            .and_then(|(start, ..)| char::from_u32(start + u32::from(c) - u32::from('0')))
    } else if let Some(n) = GREEK_LETTERS.chars().position(|g| g == c) {
        GREEK
            .iter()
            .find(|(_, bold, italic)| {
                (*bold, *italic) == (style.bold, style.italic) && style.face == Face::Roman
            })
            .and_then(|(start, ..)| char::from_u32(start + n as u32))
    } else {
        None
    };
    // The places the block leaves empty for letters Unicode had already.
    let found = found.map(|f| match f {
        '\u{1D455}' => 'ℎ',
        '\u{1D49D}' => 'ℬ',
        '\u{1D4A0}' => 'ℰ',
        '\u{1D4A1}' => 'ℱ',
        '\u{1D4A3}' => 'ℋ',
        '\u{1D4A4}' => 'ℐ',
        '\u{1D4A7}' => 'ℒ',
        '\u{1D4A8}' => 'ℳ',
        '\u{1D4AD}' => 'ℛ',
        '\u{1D4BA}' => 'ℯ',
        '\u{1D4BC}' => 'ℊ',
        '\u{1D4C4}' => 'ℴ',
        '\u{1D506}' => 'ℭ',
        '\u{1D50B}' => 'ℌ',
        '\u{1D50C}' => 'ℑ',
        '\u{1D515}' => 'ℜ',
        '\u{1D51D}' => 'ℨ',
        '\u{1D53A}' => 'ℂ',
        '\u{1D53F}' => 'ℍ',
        '\u{1D545}' => 'ℕ',
        '\u{1D547}' => 'ℙ',
        '\u{1D548}' => 'ℚ',
        '\u{1D549}' => 'ℝ',
        '\u{1D551}' => 'ℤ',
        other => other,
    });
    found.unwrap_or(c)
}

/// Where each Latin alphabet of the block starts: capitals, then small
/// letters.
const LATIN: &[(u32, bool, bool, Face)] = &[
    (0x1D400, true, false, Face::Roman),
    (0x1D434, false, true, Face::Roman),
    (0x1D468, true, true, Face::Roman),
    (0x1D49C, false, false, Face::Script),
    (0x1D4D0, true, false, Face::Script),
    (0x1D504, false, false, Face::Fraktur),
    (0x1D538, false, false, Face::DoubleStruck),
    (0x1D56C, true, false, Face::Fraktur),
    (0x1D5A0, false, false, Face::SansSerif),
    (0x1D5D4, true, false, Face::SansSerif),
    (0x1D608, false, true, Face::SansSerif),
    (0x1D63C, true, true, Face::SansSerif),
    (0x1D670, false, false, Face::Monospace),
];
/// Where each Greek alphabet of the block starts.
const GREEK: &[(u32, bool, bool)] = &[
    (0x1D6A8, true, false),
    (0x1D6E2, false, true),
    (0x1D71C, true, true),
];
/// The Greek letters in the block's order: capitals with the theta
/// symbol, nabla, small letters with the final sigma, the partial
/// differential and the letter variants.
const GREEK_LETTERS: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";
const DIGITS: &[(u32, bool, Face)] = &[
    (0x1D7CE, true, Face::Roman),
    (0x1D7D8, false, Face::DoubleStruck),
    (0x1D7E2, false, Face::SansSerif),
    (0x1D7EC, true, Face::SansSerif),
    (0x1D7F6, false, Face::Monospace),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alphabets_go_both_ways() {
        let italic = Style::default();
        assert_eq!(from_alphabet('𝑥'), Some(('x', italic)));
        assert_eq!(to_alphabet('x', italic), '𝑥');
        assert_eq!(to_alphabet('h', italic), 'ℎ');
        assert_eq!(from_alphabet('ℎ'), Some(('h', italic)));
        assert_eq!(from_alphabet('𝛼'), Some(('α', italic)));
        assert_eq!(to_alphabet('α', italic), '𝛼');
        assert_eq!(from_alphabet('𝜕'), Some(('∂', italic)));
        assert_eq!(from_alphabet('𝐴'), Some(('A', italic)));
        let double = Style {
            italic: false,
            face: Face::DoubleStruck,
            ..Style::default()
        };
        assert_eq!(to_alphabet('R', double), 'ℝ');
        assert_eq!(from_alphabet('ℝ'), Some(('R', double)));
        assert_eq!(from_alphabet('x'), None);
        // Upright letters and italic digits have no character of their own.
        assert_eq!(to_alphabet('x', Style::plain()), 'x');
        assert_eq!(to_alphabet('2', italic), '2');
        // Every character of the block comes back as itself.
        for at in 0x1D400..=0x1D7FF_u32 {
            let Some(c) = char::from_u32(at) else {
                continue;
            };
            if let Some((plain, style)) = from_alphabet(c) {
                assert_eq!(to_alphabet(plain, style), c, "U+{at:X}");
            }
        }
    }

    #[test]
    fn runs_side_by_side_are_joined() {
        let equation = Equation {
            row: vec![
                Element::Run(Run::new("a")),
                Element::Run(Run::new("+")),
                Element::Box(vec![
                    Element::Run(Run::new("b")),
                    Element::Run(Run::new("c")),
                ]),
            ],
            ..Equation::default()
        };
        assert_eq!(equation.len(), 5);
        let joined = equation.joined();
        assert_eq!(joined.row.len(), 2);
        assert_eq!(joined.len(), 3);
    }
}
