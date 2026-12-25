//! Building an equation up from its linear form, as Excel does when a
//! space is typed after it: `a/b` to a fraction, `x^2` to a superscript,
//! `\sqrt x` to a root, `\int_a^b` to an integral with its limits.
//!
//! The rules are the ones Excel 365 was seen to follow on the strings of
//! `tools/oracle/windows/equation-cases.txt` and some more: what an
//! operand of each sign is, which brackets vanish, which space is used up.
//! What cannot be built stays as the letters typed.

use std::collections::HashSet;

use super::super::{
    Element, Face, FractionKind, MAX_DEPTH, MAX_ELEMENTS, Row, Run, Style, from_alphabet,
    is_matrix_size, taller, to_alphabet,
};
use super::{APPLY, GROUP, NARY_AND, is_nary};

/// One piece of what was typed, after the names with a backslash and the
/// signs of several characters were taken for what they stand for.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Char(char),
    /// A character with a backslash before it, which is itself.
    Literal(char),
    /// Text in quotation marks.
    Text(String),
    /// Something built up before, which stays as it is.
    Built(Element),
}

/// What an equation being typed holds: letters as they were typed, to be
/// built up, and what was built before.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    Text(String),
    Built(Element),
}

/// Whether `name` is one of the functions, which are upright and applied
/// to what follows them.
pub fn is_function(name: &str) -> bool {
    FUNCTIONS.contains(&name)
}

/// What the names after a backslash stand for.
const NAMES: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ϵ"),
    ("varepsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("vartheta", "ϑ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("varpi", "ϖ"),
    ("rho", "ρ"),
    ("varrho", "ϱ"),
    ("sigma", "σ"),
    ("varsigma", "ς"),
    ("tau", "τ"),
    ("upsilon", "υ"),
    ("phi", "ϕ"),
    ("varphi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Xi", "Ξ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Upsilon", "Υ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
    ("infty", "∞"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("ell", "ℓ"),
    ("hbar", "ℏ"),
    ("Re", "ℜ"),
    ("Im", "ℑ"),
    ("aleph", "ℵ"),
    ("wp", "℘"),
    ("emptyset", "∅"),
    ("forall", "∀"),
    ("exists", "∃"),
    ("neg", "¬"),
    ("angle", "∠"),
    ("degree", "°"),
    ("prime", "′"),
    ("pm", "±"),
    ("mp", "∓"),
    ("times", "×"),
    ("div", "÷"),
    ("cdot", "⋅"),
    ("ast", "∗"),
    ("star", "⋆"),
    ("circ", "∘"),
    ("bullet", "∙"),
    ("le", "≤"),
    ("leq", "≤"),
    ("ge", "≥"),
    ("geq", "≥"),
    ("ne", "≠"),
    ("neq", "≠"),
    ("approx", "≈"),
    ("equiv", "≡"),
    ("sim", "∼"),
    ("simeq", "≃"),
    ("cong", "≅"),
    ("propto", "∝"),
    ("ll", "≪"),
    ("gg", "≫"),
    ("in", "∈"),
    ("ni", "∋"),
    ("notin", "∉"),
    ("subset", "⊂"),
    ("supset", "⊃"),
    ("subseteq", "⊆"),
    ("supseteq", "⊇"),
    ("cup", "∪"),
    ("cap", "∩"),
    ("wedge", "∧"),
    ("vee", "∨"),
    ("oplus", "⊕"),
    ("otimes", "⊗"),
    ("odot", "⊙"),
    ("setminus", "∖"),
    ("perp", "⊥"),
    ("parallel", "∥"),
    ("therefore", "∴"),
    ("because", "∵"),
    ("to", "→"),
    ("rightarrow", "→"),
    ("leftarrow", "←"),
    ("gets", "←"),
    ("leftrightarrow", "↔"),
    ("Rightarrow", "⇒"),
    ("Leftarrow", "⇐"),
    ("Leftrightarrow", "⇔"),
    ("mapsto", "↦"),
    ("uparrow", "↑"),
    ("downarrow", "↓"),
    ("dots", "…"),
    ("ldots", "…"),
    ("cdots", "⋯"),
    ("vdots", "⋮"),
    ("ddots", "⋱"),
    ("langle", "⟨"),
    ("rangle", "⟩"),
    ("lfloor", "⌊"),
    ("rfloor", "⌋"),
    ("lceil", "⌈"),
    ("rceil", "⌉"),
    ("vert", "|"),
    ("Vert", "‖"),
    ("norm", "‖"),
    ("sqrt", "√"),
    ("root", "⒭"),
    ("cbrt", "∛"),
    ("qdrt", "∜"),
    ("sum", "∑"),
    ("prod", "∏"),
    ("coprod", "∐"),
    ("int", "∫"),
    ("iint", "∬"),
    ("iiint", "∭"),
    ("oint", "∮"),
    ("oiint", "∯"),
    ("oiiint", "∰"),
    ("bigcup", "⋃"),
    ("bigcap", "⋂"),
    ("bigvee", "⋁"),
    ("bigwedge", "⋀"),
    ("bigoplus", "⨁"),
    ("bigotimes", "⨂"),
    ("bigodot", "⨀"),
    ("biguplus", "⨄"),
    ("bigsqcup", "⨆"),
    ("matrix", "■"),
    ("eqarray", "█"),
    ("cases", "Ⓒ"),
    ("pmatrix", "⒨"),
    ("Vmatrix", "⒩"),
    ("rect", "▭"),
    ("box", "□"),
    ("phantom", "⟡"),
    ("overbar", "¯"),
    ("underbar", "▁"),
    ("overbrace", "⏞"),
    ("underbrace", "⏟"),
    ("atop", "¦"),
    ("sdiv", "⁄"),
    ("ldiv", "∕"),
    ("above", "┴"),
    ("below", "┬"),
    ("of", "▒"),
    ("naryand", "▒"),
    ("funcapply", "\u{2061}"),
    ("begin", "〖"),
    ("end", "〗"),
    ("open", "├"),
    ("left", "├"),
    ("close", "┤"),
    ("right", "┤"),
    ("hat", "\u{302}"),
    ("tilde", "\u{303}"),
    ("bar", "\u{305}"),
    ("dot", "\u{307}"),
    ("ddot", "\u{308}"),
    ("check", "\u{30c}"),
    ("breve", "\u{306}"),
    ("acute", "\u{301}"),
    ("grave", "\u{300}"),
    ("vec", "\u{20d7}"),
];

/// Signs typed as several characters.
const SIGNS: &[(&str, char)] = &[
    ("<=", '≤'),
    (">=", '≥'),
    ("->", '→'),
    ("+-", '±'),
    ("-+", '∓'),
    ("~=", '≅'),
    ("<<", '≪'),
    (">>", '≫'),
];

/// The names that are upright and are applied to what follows them.
const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "sinh", "cosh", "tanh", "coth", "sech", "csch",
    "arcsin", "arccos", "arctan", "arccot", "arcsec", "arccsc", "log", "ln", "lg", "exp", "lim",
    "liminf", "limsup", "min", "max", "sup", "inf", "det", "gcd", "deg", "dim", "hom", "ker", "Pr",
    "arg",
];

/// The functions whose subscript stands under them.
const WITH_LIMITS: &[&str] = &["lim", "liminf", "limsup", "min", "max", "sup", "inf"];

/// What a name after a backslash stands for: one of the list, or a letter
/// of another alphabet (`\doubleR`, `\scriptL`, `\frakturg`).
pub fn named(name: &str) -> Option<String> {
    if let Some((_, to)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Some((*to).to_owned());
    }
    let faces = [
        ("double", Face::DoubleStruck),
        ("script", Face::Script),
        ("fraktur", Face::Fraktur),
    ];
    faces.iter().find_map(|(prefix, face)| {
        let mut rest = name.strip_prefix(prefix)?.chars();
        let (letter, None) = (rest.next()?, rest.next()) else {
            return None;
        };
        let style = Style {
            face: *face,
            italic: false,
            ..Style::default()
        };
        let to = to_alphabet(letter, style);
        (to != letter).then(|| to.to_string())
    })
}

/// What was typed, in pieces: a name after a backslash as what it stands
/// for (the space that ends it used up), the signs of two characters as
/// one.
fn pieces(linear: &str) -> Vec<Piece> {
    let chars: Vec<char> = linear.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        at += 1;
        match c {
            '\\' => {
                let letters = chars[at..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .count();
                let name: String = chars[at..at + letters].iter().collect();
                if letters == 0 {
                    match chars.get(at) {
                        Some(&next) => {
                            out.push(Piece::Literal(next));
                            at += 1;
                        }
                        None => out.push(Piece::Char('\\')),
                    }
                } else if let Some(to) = named(&name) {
                    out.extend(to.chars().map(Piece::Char));
                    at += letters;
                    if chars.get(at) == Some(&' ') {
                        at += 1;
                    }
                } else {
                    // A name Excel does not know stays as typed.
                    out.push(Piece::Char('\\'));
                }
            }
            '"' => match chars[at..].iter().position(|c| *c == '"') {
                Some(len) => {
                    out.push(Piece::Text(chars[at..at + len].iter().collect()));
                    at += len + 1;
                }
                None => out.push(Piece::Char('"')),
            },
            _ => {
                let sign = SIGNS.iter().find(|(typed, _)| {
                    let mut typed = typed.chars();
                    typed.next() == Some(c) && typed.next() == chars.get(at).copied()
                });
                out.push(Piece::Char(match (sign, c) {
                    (Some((_, to)), _) => {
                        at += 1;
                        *to
                    }
                    (None, '-') => '−',
                    (None, '\'') => '′',
                    (None, '*') => '∗',
                    (None, c) => c,
                }));
            }
        }
    }
    out
}

fn is_accent(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{30c}' | '\u{20d6}' | '\u{20d7}')
}

fn is_prime(c: char) -> bool {
    matches!(c, '′' | '″' | '‴')
}

fn fraction_of(c: char) -> Option<FractionKind> {
    Some(match c {
        '/' => FractionKind::Bar,
        '⁄' => FractionKind::Skewed,
        '∕' => FractionKind::Linear,
        '¦' => FractionKind::NoBar,
        _ => return None,
    })
}

/// The bracket that closes `open`.
fn closing(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '⟨' => '⟩',
        '⌊' => '⌋',
        '⌈' => '⌉',
        '|' => '|',
        '‖' => '‖',
        _ => return None,
    })
}

fn is_closing(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '⟩' | '⌋' | '⌉' | '〗' | '┤')
}

/// The signs between operands, which end them: of sums and products, of
/// comparisons, arrows and punctuation.
fn is_operator(c: char) -> bool {
    if matches!(
        c,
        '∞' | '∂' | '∇' | '∅' | '∀' | '∃' | '∠' | '√' | '∛' | '∜' | '′' | '″' | '‴'
    ) || is_nary(c)
    {
        return false;
    }
    matches!(
        c,
        '+' | '=' | '<' | '>' | ',' | ';' | ':' | '~' | '±' | '×' | '÷' | '¬' | '…' | '&' | '@'
            | '\u{2190}'..='\u{21ff}'
            | '\u{2200}'..='\u{22ff}'
            | '\u{27f0}'..='\u{27ff}'
            | '\u{2900}'..='\u{297f}'
            | '\u{2a00}'..='\u{2aff}'
    )
}

/// Letters, digits and what else is part of a name or a number.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '∞' | '∂' | '∇' | '∅' | '.' | '!') || is_prime(c)
}

/// The space that stays where one is typed.
const NBSP: char = '\u{a0}';

/// Whether the last thing read is one space that was kept.
fn kept_space(last: Option<&Element>) -> bool {
    matches!(last, Some(Element::Run(r)) if !r.style.literal && r.text.chars().eq([NBSP]))
}

fn run(text: impl Into<String>) -> Element {
    Element::Run(Run::new(text))
}

fn upright(text: impl Into<String>) -> Element {
    Element::Run(Run {
        text: text.into(),
        style: Style::plain(),
    })
}

/// A letter as an equation has it: italic, but for the capital Greek ones
/// and a few signs, which are upright.
fn letter(c: char) -> Element {
    if matches!(c, 'Α'..='Ω' | 'ℓ' | 'ℏ' | '∇') {
        upright(c)
    } else if from_alphabet(c).is_some() {
        run(c)
    } else {
        run(to_alphabet(c, Style::default()))
    }
}

/// What is in round brackets by itself, without them: the brackets about
/// an operand only hold it together.
fn bare(mut row: Row) -> Row {
    if let [
        Element::Delimited {
            open: Some('('),
            close: Some(')'),
            parts,
            ..
        },
    ] = row.as_mut_slice()
        && parts.len() == 1
    {
        return std::mem::take(&mut parts[0]);
    }
    row
}

/// What kind of thing was read, for what may follow it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Letters, a number, a sign.
    Plain,
    /// Something built, or in brackets: a space after it is used up.
    Built,
    /// The name of a function, with whether its subscript stands under it.
    Function(bool),
}

struct Builder {
    pieces: Vec<Piece>,
    at: usize,
    depth: usize,
    /// What ends each thing being read that something is in.
    stops: Vec<Vec<char>>,
    /// Whether `&` is a mark of the row (in rows one under another) and
    /// not what parts cells.
    aligning: bool,
    /// The brackets that were found not to close, by their places: each is
    /// a sign when it is met again. Without this what is after them would
    /// be read twice for each, and so for each before that.
    unclosed: HashSet<usize>,
    /// How much may still be read, so that nothing made to be read again
    /// and again goes on without end; out of this, the equation stays the
    /// letters typed.
    left: usize,
}

/// How many elements `element` is, with all in it.
fn weight(element: &Element) -> usize {
    let mut n = 1;
    element.each_row(&mut |row| n += row.iter().map(weight).sum::<usize>());
    n
}

/// Whether the matrices in `row` are as large as one may be at most.
fn has_sizes(row: &Row) -> bool {
    row.iter().all(|element| {
        let mut fits = match element {
            Element::Matrix { rows, .. } => {
                is_matrix_size(rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0))
            }
            _ => true,
        };
        element.each_row(&mut |r| fits = fits && has_sizes(r));
        fits
    })
}

/// The equation `linear` builds up to.
pub fn build(linear: &str) -> Row {
    build_typed(vec![Typed::Text(linear.to_owned())])
}

/// The row that what was typed builds up to, among what was built
/// before: that stands where it stood, as one thing, and is an operand
/// of what is typed about it (`x^2` typed after a fraction built before
/// is the fraction and a power; `/2` typed after it divides it).
pub fn build_typed(typed: Vec<Typed>) -> Row {
    // What it is when it cannot be built.
    let as_typed = |typed: &[Typed]| -> Row {
        let all = typed.iter().map(|t| match t {
            Typed::Text(text) => run(text.as_str()),
            Typed::Built(element) => element.clone(),
        });
        all.collect()
    };
    let mut long = 0;
    for part in &typed {
        long += match part {
            Typed::Text(text) => text.len(),
            Typed::Built(element) => weight(element),
        };
    }
    // The longest name is far shorter than this for each piece.
    if long > 32 * MAX_ELEMENTS {
        return as_typed(&typed);
    }
    let mut all = Vec::new();
    for part in &typed {
        match part {
            Typed::Text(text) => all.extend(pieces(text)),
            Typed::Built(element) => all.push(Piece::Built(element.clone())),
        }
    }
    if all.len() > MAX_ELEMENTS {
        return as_typed(&typed);
    }
    let mut builder = Builder {
        pieces: all,
        at: 0,
        depth: 0,
        stops: Vec::new(),
        aligning: false,
        unclosed: HashSet::new(),
        left: 256 * (long + typed.len()) + 4096,
    };
    let mut out = Row::new();
    // A bracket that closes nothing is a sign like another.
    loop {
        out.extend(builder.sequence(false));
        if builder.left == 0 {
            break;
        }
        match builder.pieces.get(builder.at) {
            Some(Piece::Char(c)) => out.push(run(*c)),
            Some(_) | None => break,
        }
        builder.at += 1;
    }
    // Built deeper than an equation is read, it would lose what is deepest.
    if builder.left == 0 || taller(&out, MAX_DEPTH) || !has_sizes(&out) {
        return as_typed(&typed);
    }
    super::super::Equation {
        row: out,
        ..Default::default()
    }
    .joined()
    .row
}

impl Builder {
    fn peek(&self) -> Option<char> {
        match self.pieces.get(self.at) {
            Some(Piece::Char(c)) => Some(*c),
            _ => None,
        }
    }

    fn ahead(&self, by: usize) -> Option<char> {
        match self.pieces.get(self.at + by) {
            Some(Piece::Char(c)) => Some(*c),
            _ => None,
        }
    }

    fn take(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn stops_at(&self, c: char) -> bool {
        self.stops.last().is_some_and(|s| s.contains(&c))
    }

    /// Whether an operand can go on with what is next.
    fn goes_on(&self) -> bool {
        match self.pieces.get(self.at) {
            None => false,
            Some(Piece::Literal(_) | Piece::Text(_) | Piece::Built(_)) => true,
            Some(Piece::Char(c)) => {
                let c = *c;
                let ends = c == ' '
                    || c == NBSP
                    || c == '^'
                    || c == '_'
                    || c == '┴'
                    || c == '┬'
                    || c == '│'
                    || c == NARY_AND
                    || c == APPLY
                    || is_closing(c)
                    || is_operator(c)
                    || is_accent(c)
                    || fraction_of(c).is_some()
                    || self.stops_at(c);
                !ends
            }
        }
    }

    /// What is read up to the end, or to what the innermost thing being
    /// read stops at. `ranged` is what a sum ranges over: that ends at a
    /// sign between operands too, and at a space after plain letters.
    fn sequence(&mut self, ranged: bool) -> Row {
        let mut out = Row::new();
        // Where the operand being read began, and whether the last thing
        // was built: the space after that is used up.
        let (mut word, mut built) = (0, false);
        // One fraction over another is nested as deep as they are many.
        let mut fractions = 0;
        while let Some(piece) = self.pieces.get(self.at) {
            let c = match piece {
                Piece::Char(c) => *c,
                _ => '\0',
            };
            self.left = self.left.saturating_sub(1);
            if self.left == 0 {
                break;
            }
            if c != '\0' && (self.stops_at(c) || (is_closing(c) && !self.stops.is_empty())) {
                break;
            }
            if c == ' ' {
                self.at += 1;
                if !built {
                    if ranged {
                        break;
                    }
                    // A space that stays is one that does not break.
                    out.push(run(NBSP));
                }
                (word, built) = (out.len(), false);
            } else if c == NBSP {
                // A space kept before: it parts operands, and is no end.
                if ranged {
                    break;
                }
                self.at += 1;
                out.push(run(NBSP));
                (word, built) = (out.len(), false);
            } else if let (Some(kind), true, true) =
                (fraction_of(c), out.len() > word, fractions < MAX_DEPTH)
            {
                fractions += 1;
                let start = self.at;
                self.at += 1;
                let mut den = Row::new();
                if self.take('−') {
                    den.push(run('−'));
                }
                den.extend(self.word());
                let deep = |row: &[Element]| taller(row, MAX_DEPTH - 1);
                if den.is_empty() || deep(&den) || deep(&out[word..]) {
                    // Nothing to divide by, or too much: the sign is itself.
                    self.at = start + 1;
                    out.push(run(c));
                    (word, built) = (out.len(), false);
                    continue;
                }
                let num = out.split_off(word);
                // The space before the operand was what began it.
                if kept_space(out.last()) {
                    out.pop();
                    word = out.len();
                }
                out.push(Element::Fraction {
                    kind,
                    num: bare(num),
                    den: bare(den),
                });
                built = true;
            } else if c != '\0' && (is_operator(c) || is_closing(c)) && !(c == '&' && self.aligning)
            {
                if ranged {
                    break;
                }
                self.at += 1;
                out.push(run(c));
                (word, built) = (out.len(), false);
            } else {
                built = self.factor(&mut out) != Kind::Plain;
            }
        }
        out
    }

    /// One operand: names, numbers and what is built, as far as they
    /// stand side by side.
    fn word(&mut self) -> Row {
        let mut out = Row::new();
        while self.goes_on() {
            self.factor(&mut out);
        }
        out
    }

    /// One thing with its scripts and accents, and what it is applied to.
    fn factor(&mut self, out: &mut Row) -> Kind {
        self.left = self.left.saturating_sub(1);
        if self.depth > MAX_DEPTH || self.left == 0 {
            // Too deep: the rest is the letters typed.
            match self.pieces.get(self.at) {
                Some(Piece::Char(c) | Piece::Literal(c)) => out.push(run(*c)),
                Some(Piece::Built(element)) => out.push(element.clone()),
                Some(Piece::Text(_)) | None => {}
            }
            self.at += 1;
            return Kind::Plain;
        }
        self.depth += 1;
        let (mut atom, mut kind) = self.atom();
        for _ in 0..8 {
            if taller(&atom, MAX_DEPTH - 1) {
                break;
            }
            match self.peek() {
                Some(mark) if is_accent(mark) => {
                    self.at += 1;
                    let body = bare(atom);
                    atom = vec![Element::Accent { mark, body }];
                }
                Some(c) if is_prime(c) => {
                    let mut primes = String::new();
                    while let Some(c) = self.peek().filter(|c| is_prime(*c)) {
                        primes.push(c);
                        self.at += 1;
                    }
                    atom = vec![Element::Script {
                        base: atom,
                        sub: None,
                        sup: Some(vec![run(primes)]),
                        before: false,
                    }];
                }
                Some('^' | '_') => {
                    let (sub, sup) = self.scripts();
                    atom = match (kind, sub, sup) {
                        (Kind::Function(true), Some(limit), None) => vec![Element::Limit {
                            over: false,
                            base: atom,
                            limit,
                        }],
                        (_, sub, sup) => vec![Element::Script {
                            base: atom,
                            sub,
                            sup,
                            before: false,
                        }],
                    };
                }
                Some(c @ ('┴' | '┬')) => {
                    self.at += 1;
                    let limit = self.script_operand(c);
                    atom = vec![Element::Limit {
                        over: c == '┴',
                        base: atom,
                        limit,
                    }];
                }
                _ => break,
            }
            if !matches!(kind, Kind::Function(_)) {
                kind = Kind::Built;
            }
        }
        if matches!(kind, Kind::Function(_)) {
            let start = self.at;
            if !self.take(APPLY) {
                self.take(' ');
            }
            let body = if self.take(GROUP.0) {
                self.inside(&[GROUP.1], false)
            } else if self.peek().and_then(closing).is_some() {
                let mut one = Row::new();
                self.factor(&mut one);
                one
            } else {
                self.word()
            };
            if body.is_empty() && self.at != start && self.peek_back() != Some(GROUP.1) {
                // Applied to nothing: only its name.
                self.at = start;
            } else if !body.is_empty() || self.at != start {
                atom = vec![Element::Function { name: atom, body }];
            }
            kind = Kind::Built;
        }
        self.depth -= 1;
        out.extend(atom);
        kind
    }

    fn peek_back(&self) -> Option<char> {
        match self.at.checked_sub(1).and_then(|at| self.pieces.get(at)) {
            Some(Piece::Char(c)) => Some(*c),
            _ => None,
        }
    }

    /// What is read up to one of `stops`, which is passed over.
    fn inside(&mut self, stops: &[char], ranged: bool) -> Row {
        self.stops.push(stops.to_vec());
        let row = self.sequence(ranged);
        self.stops.pop();
        if self.peek().is_some_and(|c| stops.contains(&c)) {
            self.at += 1;
        }
        row
    }

    /// A subscript, a superscript or both, in either order.
    fn scripts(&mut self) -> (Option<Row>, Option<Row>) {
        let (mut sub, mut sup) = (None, None);
        loop {
            match self.peek() {
                Some('_') if sub.is_none() => {
                    self.at += 1;
                    sub = Some(self.script_operand('_'));
                }
                Some('^') if sup.is_none() => {
                    self.at += 1;
                    sup = Some(self.script_operand('^'));
                }
                _ => break (sub, sup),
            }
        }
    }

    /// What a script is: something in brackets, which vanish, or a name or
    /// number with a sign before it. A script of the same kind after it
    /// is a script of its last letter (`a^b^c`); one of the other kind
    /// belongs to the base.
    fn script_operand(&mut self, kind: char) -> Row {
        let row = Row::new();
        // Scripts before a base are read from here with no factor between.
        self.left = self.left.saturating_sub(1);
        if self.depth > MAX_DEPTH || self.left == 0 {
            return row;
        }
        self.depth += 1;
        let row = self.script(kind, row);
        self.depth -= 1;
        row
    }

    fn script(&mut self, kind: char, mut row: Row) -> Row {
        if let Some(sign @ ('−' | '+')) = self.peek() {
            self.at += 1;
            row.push(run(sign));
        }
        if self.peek().and_then(closing).is_some() {
            let mut one = Row::new();
            // Only the brackets: scripts after them are the base's.
            let (atom, _) = self.atom();
            one.extend(atom);
            row.extend(bare(one));
            return row;
        }
        let mut any = false;
        while let Some(c) = self.peek().filter(|c| is_word(*c) && !self.stops_at(*c)) {
            any = true;
            let mut atom = if c.is_ascii_digit() {
                vec![self.number()]
            } else {
                self.at += 1;
                vec![letter(c)]
            };
            if self.peek() == Some(kind) && self.depth <= MAX_DEPTH {
                self.at += 1;
                self.depth += 1;
                let inner = self.script_operand(kind);
                self.depth -= 1;
                let (sub, sup) = if kind == '_' {
                    (Some(inner), None)
                } else {
                    (None, Some(inner))
                };
                atom = vec![Element::Script {
                    base: atom,
                    sub,
                    sup,
                    before: false,
                }];
                row.extend(atom);
                break;
            }
            row.extend(atom);
        }
        if !any && self.goes_on() {
            // Something else: a root, text in quotation marks.
            let (atom, _) = self.atom();
            row.extend(atom);
        }
        row
    }

    /// Digits, with the points and commas between them.
    fn number(&mut self) -> Element {
        let mut text = String::new();
        while let Some(c) = self.peek() {
            let digit_after = self.ahead(1).is_some_and(|c| c.is_ascii_digit());
            let inner = matches!(c, '.' | ',') && !text.is_empty() && digit_after;
            if !c.is_ascii_digit() && !inner {
                break;
            }
            text.push(c);
            self.at += 1;
            self.left = self.left.saturating_sub(1);
        }
        run(text)
    }

    /// The name of a function, if the letters here are all of one.
    fn function(&self) -> Option<&'static str> {
        // One more than the longest name has: longer is none.
        let letters = self.pieces[self.at..]
            .iter()
            .take(8)
            .map_while(|p| match p {
                Piece::Char(c) if c.is_ascii_alphabetic() => Some(*c),
                _ => None,
            })
            .collect::<String>();
        FUNCTIONS.iter().copied().find(|f| *f == letters)
    }

    /// Rows parted by `@`, each of cells parted by `&`, up to the bracket
    /// that closes them.
    fn rows(&mut self) -> Vec<Vec<Row>> {
        let mut rows = vec![Vec::new()];
        loop {
            self.stops.push(vec!['&', '@', ')']);
            let cell = self.sequence(false);
            self.stops.pop();
            if let Some(cells) = rows.last_mut() {
                cells.push(cell);
            }
            match self.peek() {
                Some('&') => self.at += 1,
                Some('@') => {
                    self.at += 1;
                    rows.push(Vec::new());
                }
                _ => {
                    self.take(')');
                    break rows;
                }
            }
        }
    }

    /// Rows parted by `@` up to the bracket that closes them, with their
    /// marks `&` left in them.
    fn lines(&mut self) -> Vec<Row> {
        let was = std::mem::replace(&mut self.aligning, true);
        let mut rows = Vec::new();
        loop {
            self.stops.push(vec!['@', ')']);
            rows.push(self.sequence(false));
            self.stops.pop();
            if !self.take('@') {
                self.take(')');
                break;
            }
        }
        self.aligning = was;
        rows
    }

    /// What a sign like the bar over or the box is put about: the operand
    /// after it, without the brackets that are about all of it.
    fn held(&mut self) -> Row {
        bare(self.word())
    }

    /// One thing by itself: a letter, a number, what is in brackets, a
    /// root, a sum with its limits and what it ranges over, a matrix.
    fn atom(&mut self) -> (Row, Kind) {
        let piece = self.pieces.get(self.at).cloned();
        let c = match piece {
            None => return (Row::new(), Kind::Plain),
            Some(Piece::Literal(c)) => {
                self.at += 1;
                let style = Style {
                    literal: true,
                    ..Style::default()
                };
                let text = if c == ' ' { NBSP } else { c }.to_string();
                return (vec![Element::Run(Run { text, style })], Kind::Plain);
            }
            Some(Piece::Text(text)) => {
                self.at += 1;
                let style = Style {
                    normal: true,
                    ..Style::default()
                };
                let text = text.replace(' ', "\u{a0}");
                return (vec![Element::Run(Run { text, style })], Kind::Built);
            }
            Some(Piece::Built(mut element)) => {
                self.at += 1;
                self.left = self.left.saturating_sub(weight(&element));
                // A sum built with its limits and nothing to range over
                // ranges over what is typed after it.
                if let Element::Nary { body, .. } = &mut element
                    && body.is_empty()
                    && self.goes_on()
                {
                    self.stops
                        .push(self.stops.last().cloned().unwrap_or_default());
                    *body = self.sequence(true);
                    self.stops.pop();
                }
                return (vec![element], Kind::Built);
            }
            Some(Piece::Char(c)) => c,
        };
        if c.is_ascii_digit() {
            return (vec![self.number()], Kind::Plain);
        }
        if c.is_ascii_alphabetic()
            && let Some(name) = self.function()
        {
            self.at += name.len();
            return (
                vec![upright(name)],
                Kind::Function(WITH_LIMITS.contains(&name)),
            );
        }
        self.at += 1;
        let built = |element: Element| (vec![element], Kind::Built);
        match c {
            '(' | '[' | '{' | '⟨' | '⌊' | '⌈' | '|' | '‖' | '├'
                if self.unclosed.contains(&(self.at - 1)) =>
            {
                (vec![run(c)], Kind::Plain)
            }
            '(' if matches!(self.peek(), Some('_' | '^')) && !self.unclosed.contains(&self.at) => {
                // Scripts before their base.
                let start = self.at;
                let (sub, sup) = self.scripts();
                if self.take(')') && self.goes_on() {
                    let mut base = Row::new();
                    self.factor(&mut base);
                    return built(Element::Script {
                        base,
                        sub,
                        sup,
                        before: true,
                    });
                }
                // That they are not is kept by the place of the first, which
                // no bracket is at.
                self.unclosed.insert(start);
                self.at = start;
                self.delimited(c)
            }
            _ if c == GROUP.0 => (self.inside(&[GROUP.1], false), Kind::Built),
            '├' => self.fenced(),
            _ if closing(c).is_some() => self.delimited(c),
            '√' if self.peek() == Some('(') => {
                self.at += 1;
                self.stops.push(vec!['&', ')']);
                let first = self.sequence(false);
                self.stops.pop();
                let (degree, body) = if self.take('&') {
                    (Some(first), self.inside(&[')'], false))
                } else {
                    self.take(')');
                    (None, first)
                };
                built(Element::Radical { degree, body })
            }
            '⒭' => {
                // `\root n\of x`.
                let degree = self.word();
                self.take(' ');
                if !self.take(NARY_AND) {
                    let mut all = vec![run(c)];
                    all.extend(degree);
                    return (all, Kind::Plain);
                }
                let body = bare(self.word());
                built(Element::Radical {
                    degree: Some(degree),
                    body,
                })
            }
            '√' | '∛' | '∜' => {
                let degree = match c {
                    '∛' => Some(vec![run("3")]),
                    '∜' => Some(vec![run("4")]),
                    _ => None,
                };
                let body = bare(self.word());
                built(Element::Radical { degree, body })
            }
            _ if is_nary(c) => {
                let (sub, sup) = self.scripts();
                let and = {
                    let start = self.at;
                    self.take(' ');
                    self.take(NARY_AND) || {
                        self.at = start;
                        false
                    }
                };
                if sub.is_none() && sup.is_none() && !and {
                    // Without limits it is a sign like another.
                    return (vec![run(c)], Kind::Plain);
                }
                // It ranges over what is after a space or the sign for it.
                let body = if !and && !self.take(' ') {
                    Row::new()
                } else if self.take(GROUP.0) {
                    self.inside(&[GROUP.1], false)
                } else {
                    self.stops
                        .push(self.stops.last().cloned().unwrap_or_default());
                    let body = self.sequence(true);
                    self.stops.pop();
                    body
                };
                built(Element::Nary {
                    op: c,
                    under_over: None,
                    sub,
                    sup,
                    body,
                })
            }
            '■' | '⒨' | '⒩' if self.peek() == Some('(') => {
                self.at += 1;
                let matrix = Element::Matrix {
                    rows: self.rows(),
                    places: false,
                };
                let around = |open, close| Element::Delimited {
                    open: Some(open),
                    close: Some(close),
                    separator: '|',
                    parts: vec![vec![matrix.clone()]],
                };
                built(match c {
                    '⒨' => around('(', ')'),
                    '⒩' => around('‖', '‖'),
                    _ => matrix,
                })
            }
            '█' | 'Ⓒ' if self.peek() == Some('(') => {
                self.at += 1;
                let array = Element::Array { rows: self.lines() };
                built(if c == 'Ⓒ' {
                    Element::Delimited {
                        open: Some('{'),
                        close: None,
                        separator: '|',
                        parts: vec![vec![array]],
                    }
                } else {
                    array
                })
            }
            '□' => built(Element::Box(self.held())),
            '▭' => built(Element::Border {
                body: self.held(),
                hidden: [false; 4],
                strikes: [false; 4],
            }),
            '⟡' => built(Element::Phantom {
                body: self.held(),
                show: false,
                zero: [false; 3],
            }),
            '¯' | '▁' => built(Element::Bar {
                over: c == '¯',
                body: self.held(),
            }),
            '⏞' | '⏟' => built(Element::GroupChar {
                mark: c,
                over: c == '⏞',
                on_line: false,
                body: self.held(),
            }),
            _ => (vec![letter(c)], Kind::Plain),
        }
    }

    /// What is between a bracket and the one that closes it, in parts
    /// where a separator stands between them. Without the closing one the
    /// bracket is a sign like another.
    fn delimited(&mut self, open: char) -> (Row, Kind) {
        let start = self.at;
        // A bar closes with a bar, a bracket with any bracket: `[a, b)`.
        let closes: &[char] = match closing(open) {
            Some(bar) if bar == open => &[bar],
            _ => &[')', ']', '}', '⟩', '⌋', '⌉'],
        };
        let mut stops = closes.to_vec();
        stops.push('│');
        let mut parts = Vec::new();
        self.stops.push(stops);
        let close = loop {
            parts.push(self.sequence(false));
            if !self.take('│') {
                let close = self.peek().filter(|c| closes.contains(c));
                self.at += usize::from(close.is_some());
                break close;
            }
        };
        self.stops.pop();
        let Some(close) = close else {
            self.unclosed.insert(start - 1);
            self.at = start;
            return (vec![run(open)], Kind::Plain);
        };
        let delimited = Element::Delimited {
            open: Some(open),
            close: Some(close),
            separator: '|',
            parts,
        };
        (vec![delimited], Kind::Built)
    }

    /// Brackets of any kind about something, as `├` and `┤` hold them: a
    /// space for none.
    fn fenced(&mut self) -> (Row, Kind) {
        let start = self.at;
        let side = |piece: Option<&Piece>| match piece {
            Some(Piece::Char(' ')) => Some(None),
            Some(Piece::Char(c) | Piece::Literal(c)) => Some(Some(*c)),
            _ => None,
        };
        let Some(open) = side(self.pieces.get(self.at)) else {
            return (vec![run('├')], Kind::Plain);
        };
        self.at += 1;
        let mut parts = Vec::new();
        self.stops.push(vec!['┤', '│']);
        let closed = loop {
            parts.push(self.sequence(false));
            if !self.take('│') {
                break self.take('┤');
            }
        };
        self.stops.pop();
        let close = side(self.pieces.get(self.at)).filter(|_| closed);
        let Some(close) = close else {
            self.unclosed.insert(start - 1);
            self.at = start;
            return (vec![run('├')], Kind::Plain);
        };
        self.at += 1;
        let delimited = Element::Delimited {
            open,
            close,
            separator: '|',
            parts,
        };
        (vec![delimited], Kind::Built)
    }
}

#[cfg(test)]
mod tests {
    use super::super::write;
    use super::*;
    use crate::math::Equation;

    /// What `linear` builds up to, written in linear form again: the
    /// brackets show what became an operand of what.
    fn built(linear: &str) -> String {
        write(&Equation {
            row: build(linear),
            ..Equation::default()
        })
    }

    fn kinds(linear: &str) -> Vec<&'static str> {
        let row = build(linear);
        let kind = |e: &Element| match e {
            Element::Run(_) => "run",
            Element::Fraction { .. } => "fraction",
            Element::Script { .. } => "script",
            Element::Radical { .. } => "root",
            Element::Nary { .. } => "sum",
            Element::Delimited { .. } => "brackets",
            Element::Matrix { .. } => "matrix",
            Element::Function { .. } => "function",
            Element::Limit { .. } => "limit",
            _ => "other",
        };
        row.iter().map(kind).collect()
    }

    #[test]
    fn operands_are_what_stands_side_by_side() {
        // A fraction takes the names and numbers about its sign, brackets
        // about all of one vanish, and several are one over another.
        assert_eq!(kinds("a/b"), ["fraction"]);
        assert_eq!(kinds("x+y/z"), ["run", "fraction"]);
        assert_eq!(built("(a+b)/2c"), "(a+b)/2c");
        assert_eq!(built("a/b/c"), "(a/b)/c");
        let Element::Fraction { num, den, .. } = &build("(a+b)/(c+d)e")[0] else {
            panic!();
        };
        assert!(matches!(num[..], [Element::Run(_)]));
        assert!(matches!(
            den[..],
            [Element::Delimited { .. }, Element::Run(_)]
        ));
        // A script is of the letter before it or of all of a number, and
        // is a name or a number; one after another is a script's script,
        // the other kind belongs to the same base.
        assert_eq!(kinds("ab^2"), ["run", "script"]);
        assert_eq!(kinds("12^3"), ["script"]);
        assert_eq!(kinds("x^2a+1"), ["script", "run"]);
        assert_eq!(built("e^-x"), "e^(−x)");
        assert_eq!(built("a^b^c"), "a^(b^c)");
        let Element::Script { sub, sup, .. } = &build("x^2_i")[0] else {
            panic!();
        };
        assert!(sub.is_some() && sup.is_some());
        // The space after what is built ends it and is gone; one after a
        // letter stays.
        assert_eq!(built("x^2 y"), "x^2 y");
        assert_eq!(build("x^2 y").len(), 2);
        assert_eq!(built("a b"), "a\u{a0}b");
    }

    #[test]
    fn names_and_signs_are_taken_for_what_they_stand_for() {
        assert_eq!(built(r"\alpha+\beta<=\gamma"), "α+β≤γ");
        assert_eq!(
            built(r"a->b, c+-d, e-f"),
            "a→b,c±d,e−f".replace(',', ",\u{a0}")
        );
        assert_eq!(kinds(r"\sqrt x+1"), ["root", "run"]);
        assert_eq!(built(r"\sqrt(n&x)"), "√(n&x)");
        // A name Excel does not have stays as typed, and so does a sign
        // with a backslash before it.
        assert!(built(r"\nosuch x").starts_with(r"\nosuch"));
        assert_eq!(built(r"a\/b"), r"a\/b");
        assert_eq!(kinds(r"a\/b"), ["run", "run", "run"]);
        // Functions are upright and applied to the operand after them.
        let Element::Function { name, body } = &build("sin 2x")[0] else {
            panic!();
        };
        assert!(matches!(&name[..], [Element::Run(r)] if r.text == "sin" && !r.style.italic));
        assert_eq!(body.len(), 1);
        assert_eq!(kinds("lim_(n->\\infty) a_n"), ["function"]);
        assert_eq!(kinds("sinh"), ["run"]);
        // A sum ranges over what is after its limits and a space.
        let Element::Nary { sub, sup, body, .. } = &build(r"\sum_(i=1)^n i^2 +1")[0] else {
            panic!();
        };
        assert!(sub.is_some() && sup.is_some());
        assert!(matches!(body[..], [Element::Script { .. }]));
        assert_eq!(kinds(r"\int x"), ["run"]);
        assert_eq!(kinds(r"(\matrix(a&b@c&d))"), ["brackets"]);
        let Element::Matrix { rows, .. } = &build(r"\matrix(a&b@c&d)")[0] else {
            panic!();
        };
        assert_eq!((rows.len(), rows[0].len()), (2, 2));
    }

    #[test]
    fn nothing_typed_is_read_without_end() {
        // On less stack than a program's first thread has.
        let small = std::thread::Builder::new().stack_size(768 * 1024);
        small.spawn(hostile).unwrap().join().unwrap();
    }

    fn hostile() {
        // Brackets that never close, each read again as a sign.
        let open = "(".repeat(5_000);
        assert_eq!(build(&open).len(), 1);
        let scripts = "(_".repeat(3_000);
        assert!(!build(&scripts).is_empty());
        // Deeper than an equation is, and longer.
        let deep = format!("{}x{}", "(".repeat(3_000), ")".repeat(3_000));
        assert!(!build(&deep).is_empty());
        let over = "a/".repeat(10_000);
        assert!(!build(&over).is_empty());
        let roots = r"\sqrt".repeat(10_000);
        assert!(!build(&roots).is_empty());
        let raised = "x^".repeat(10_000);
        assert!(!build(&raised).is_empty());
        let hats = format!("x{}", "\u{302}".repeat(10_000));
        assert!(!build(&hats).is_empty());
        let long = "a+".repeat(MAX_ELEMENTS);
        assert_eq!(build(&long).len(), 1);
        // What is built of any of them is written again.
        for typed in [&deep, &over, &roots, &raised, &hats] {
            assert!(!built(typed).is_empty());
        }
    }
}
