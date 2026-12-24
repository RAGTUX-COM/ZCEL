//! The characters of the Symbol dialog: the chart of a font's, which of
//! them is lit and which rows show, their codes, the special characters
//! and the symbols used last. Nothing here draws.

use std::rc::Rc;

use zcel_io::characters::{self, Block, FontCharacters};

/// How many characters a row of the chart has, and how many rows show, as
/// in Excel's dialog.
pub(super) const COLUMNS: usize = 16;
pub(super) const ROWS: usize = 4;

/// The special characters, in Excel's order and by its names, each with
/// the character it is. The list shows the sign beside the name where
/// there is one to see; of an optional hyphen that is another one, as in
/// Excel.
pub(super) const SPECIAL: [(&str, char); 27] = [
    ("Em Dash", '\u{2014}'),
    ("En Dash", '\u{2013}'),
    ("Nonbreaking Hyphen", '\u{2011}'),
    ("Optional Hyphen", '\u{AD}'),
    ("Em Space", '\u{2003}'),
    ("En Space", '\u{2002}'),
    ("1/4 Em Space", '\u{2005}'),
    ("Nonbreaking Space", '\u{A0}'),
    ("Copyright", '\u{A9}'),
    ("Registered", '\u{AE}'),
    ("Trademark", '\u{2122}'),
    ("Section", '\u{A7}'),
    ("Paragraph", '\u{B6}'),
    ("Ellipsis", '\u{2026}'),
    ("Single Opening Quote", '\u{2018}'),
    ("Single Closing Quote", '\u{2019}'),
    ("Double Opening Quote", '\u{201C}'),
    ("Double Closing Quote", '\u{201D}'),
    ("No-Width Optional Break", '\u{200C}'),
    ("No-Width Non Break", '\u{200D}'),
    ("Left-to-Right Mark", '\u{200E}'),
    ("Right-to-Left Mark", '\u{200F}'),
    ("Left-to-Right Embedding", '\u{202A}'),
    ("Right-to-Left Embedding", '\u{202B}'),
    ("Left-to-Right Override", '\u{202D}'),
    ("Right-to-Left Override", '\u{202E}'),
    ("Pop Directional Formatting", '\u{202C}'),
];

/// What the list shows beside a special character's name.
pub(super) fn sign_of(special: char) -> &'static str {
    match special {
        '\u{2014}' => "\u{2014}",
        '\u{2013}' => "\u{2013}",
        '\u{2011}' => "-",
        '\u{AD}' => "\u{AC}",
        '\u{A0}' => "\u{B0}",
        '\u{A9}' => "\u{A9}",
        '\u{AE}' => "\u{AE}",
        '\u{2122}' => "\u{2122}",
        '\u{A7}' => "\u{A7}",
        '\u{B6}' => "\u{B6}",
        '\u{2026}' => "\u{2026}",
        '\u{2018}' => "\u{2018}",
        '\u{2019}' => "\u{2019}",
        '\u{201C}' => "\u{201C}",
        '\u{201D}' => "\u{201D}",
        _ => "",
    }
}

/// What the character code is a number of: the "from" box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Code {
    Unicode,
    Decimal,
    Hex,
}

impl Code {
    pub(super) const ALL: [Self; 3] = [Self::Unicode, Self::Decimal, Self::Hex];

    /// The names of the codes a font has: one of symbols has no Unicode.
    pub(super) fn names(symbol: bool) -> [&'static str; 3] {
        if symbol {
            ["Unicode (hex)", "Symbol (decimal)", "Symbol (hex)"]
        } else {
            ["Unicode (hex)", "ASCII (decimal)", "ASCII (hex)"]
        }
    }

    /// The code of `c`, empty when it has none of this kind.
    pub(super) fn of(self, c: char, symbol: bool) -> String {
        let place = if symbol {
            u8::try_from(u32::from(c)).ok()
        } else {
            characters::ansi_code(c)
        };
        match (self, place) {
            // Where the font's own characters are in Unicode.
            (Self::Unicode, Some(place)) if symbol => format!("F0{place:02X}"),
            (Self::Unicode, _) => format!("{:04X}", u32::from(c)),
            (Self::Decimal, Some(place)) => place.to_string(),
            (Self::Hex, Some(place)) => format!("{place:02X}"),
            (Self::Decimal | Self::Hex, None) => String::new(),
        }
    }

    /// The character `text` is the code of.
    pub(super) fn read(self, text: &str, symbol: bool) -> Option<char> {
        let text = text.trim();
        let number = match self {
            Self::Decimal => text.parse().ok()?,
            Self::Unicode | Self::Hex => u32::from_str_radix(text, 16).ok()?,
        };
        match self {
            Self::Unicode if symbol && (0xF000..=0xF0FF).contains(&number) => {
                char::from_u32(number - SYMBOLS)
            }
            Self::Unicode => char::from_u32(number),
            _ if symbol => u8::try_from(number).ok().map(char::from),
            _ => characters::ansi_char(u8::try_from(number).ok()?),
        }
    }
}

/// How the lit character moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Move {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// The chart of a font's characters.
#[derive(Debug, Clone, Default)]
pub(super) struct Chart {
    font: Rc<FontCharacters>,
    /// The blocks the font has characters of, each with the place of its
    /// first one.
    subsets: Vec<(Block, usize)>,
    lit: usize,
    /// The first row that shows.
    top: usize,
}

impl Chart {
    /// The chart of `font`, on `c` if the font has it.
    pub(super) fn new(font: FontCharacters, c: Option<char>) -> Self {
        let mut subsets: Vec<(Block, usize)> = Vec::new();
        if !font.symbol {
            for (at, c) in font.characters.iter().enumerate() {
                let known = subsets.last().is_some_and(|(b, _)| u32::from(*c) <= b.last);
                if !known && let Some(block) = characters::block_of(*c) {
                    subsets.push((*block, at));
                }
            }
        }
        let mut chart = Self {
            font: Rc::new(font),
            subsets,
            lit: 0,
            top: 0,
        };
        if let Some(c) = c {
            chart.light(c);
        }
        chart
    }

    pub(super) fn symbol(&self) -> bool {
        self.font.symbol
    }

    pub(super) fn lit(&self) -> Option<char> {
        self.font.characters.get(self.lit).copied()
    }

    /// Lights `c`. Says whether the font has it.
    pub(super) fn light(&mut self, c: char) -> bool {
        let found = self.font.characters.binary_search(&c);
        if let Ok(at) = found {
            self.light_at(at);
        }
        found.is_ok()
    }

    /// Lights the character at `at`, and shows its row.
    pub(super) fn light_at(&mut self, at: usize) {
        self.lit = at.min(self.font.characters.len().saturating_sub(1));
        let row = self.lit / COLUMNS;
        self.top = self.top.clamp((row + 1).saturating_sub(ROWS), row);
    }

    pub(super) fn step(&mut self, step: Move) {
        let last = self.font.characters.len().saturating_sub(1);
        let column = self.lit % COLUMNS;
        let down = |rows: usize| {
            let to = self.lit + rows * COLUMNS;
            // The last row may end before this column.
            match to <= last {
                true => to,
                false if last / COLUMNS > self.lit / COLUMNS => {
                    (last / COLUMNS * COLUMNS + column).min(last)
                }
                false => self.lit,
            }
        };
        let up = |rows: usize| {
            let rows = rows.min(self.lit / COLUMNS);
            self.lit - rows * COLUMNS
        };
        let to = match step {
            Move::Left => self.lit.saturating_sub(1),
            Move::Right => self.lit + 1,
            Move::Up => up(1),
            Move::Down => down(1),
            Move::PageUp => up(ROWS),
            Move::PageDown => down(ROWS),
            Move::Home => 0,
            Move::End => last,
        };
        self.light_at(to);
    }

    /// The rows there are, and the first that shows.
    pub(super) fn rows(&self) -> (usize, usize) {
        (self.font.characters.len().div_ceil(COLUMNS), self.top)
    }

    /// Shows the rows from `top` on, as far as there are any.
    pub(super) fn scroll_to(&mut self, top: usize) {
        self.top = top.min(self.rows().0.saturating_sub(ROWS));
    }

    /// The characters that show, each with its place and whether it is
    /// lit.
    pub(super) fn shown(&self) -> impl Iterator<Item = (usize, char, bool)> + '_ {
        let from = self.top * COLUMNS;
        let all = self.font.characters.iter().copied().enumerate();
        all.skip(from)
            .take(ROWS * COLUMNS)
            .map(|(at, c)| (at, c, at == self.lit))
    }

    /// The names of the subsets, and the one the lit character is in.
    pub(super) fn subsets(&self) -> (Vec<&'static str>, Option<usize>) {
        let names = self.subsets.iter().map(|(b, _)| b.name).collect();
        let of = self
            .subsets
            .partition_point(|(_, first)| *first <= self.lit);
        (names, of.checked_sub(1))
    }

    /// Goes to the first character of the subset at `subset`, which
    /// becomes the first row, as in Excel.
    pub(super) fn show_subset(&mut self, subset: usize) {
        if let Some((_, first)) = self.subsets.get(subset) {
            let first = *first;
            self.lit = first;
            self.scroll_to(first / COLUMNS);
        }
    }
}

/// What the dialog says of `c`, in `font` when it is one of symbols:
/// "Euro Sign", or "Wingdings: 252".
pub(super) fn name_of(c: char, symbol_font: Option<&str>) -> String {
    match symbol_font {
        Some(font) => format!("{font}: {}", u32::from(c)),
        None => {
            characters::name_of(c).unwrap_or_else(|| format!("Character code {:04X}", u32::from(c)))
        }
    }
}

/// A symbol used, and the font chosen for it; none for the text's own. A
/// character of a font of symbols is kept as the one of its place from
/// F000 ([`mapped`]), which tells it from a letter.
pub(super) type Used = (char, Option<String>);

/// Where the characters of a font of symbols have places of their own.
const SYMBOLS: u32 = 0xF000;

/// The character of a font of symbols that a cell holds as `c`.
pub(super) fn mapped(c: char, symbol: bool) -> char {
    match symbol {
        true => char::from_u32(SYMBOLS + u32::from(c)).unwrap_or(c),
        false => c,
    }
}

/// [`mapped`] undone: what a cell holds for the character `used`, and
/// whether it is of a font of symbols.
pub(super) fn held(used: &Used) -> (char, bool) {
    let (c, font) = used;
    let place = u32::from(*c).checked_sub(SYMBOLS).filter(|p| *p <= 0xFF);
    match place.and_then(char::from_u32) {
        Some(held) if font.is_some() => (held, true),
        _ => (*c, false),
    }
}

/// Puts `used` first among `recent`, of which as many are kept as the
/// dialog shows.
pub(super) fn remember(recent: &mut Vec<Used>, used: Used) {
    recent.retain(|r| *r != used);
    recent.insert(0, used);
    recent.truncate(COLUMNS);
}

/// The symbols used last, as the settings hold them: codes, each with its
/// font after it.
pub(super) fn write_recent(recent: &[Used]) -> String {
    let one = |(c, font): &Used| {
        let code = format!("{:04X}", u32::from(*c));
        match font {
            // A comma would end it: no font's name has one.
            Some(font) => format!("{code} {}", font.replace(',', " ")),
            None => code,
        }
    };
    recent.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// [`write_recent`] read back; with none kept, those Excel starts with.
pub(super) fn read_recent(kept: Option<&str>) -> Vec<Used> {
    let Some(kept) = kept else {
        let first = "\u{20AC}\u{A3}\u{A5}\u{A9}\u{AE}\u{2122}\u{B1}\u{2260}\u{2264}\u{2265}\u{F7}\u{D7}\u{221E}\u{3BC}\u{3B1}\u{3B2}";
        return first.chars().map(|c| (c, None)).collect();
    };
    let one = |entry: &str| {
        let entry = entry.trim();
        let (code, font) = match entry.split_once(' ') {
            Some((code, font)) => (code, Some(font.trim().to_owned())),
            None => (entry, None),
        };
        let c = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
        (!c.is_control()).then_some((c, font))
    };
    kept.split(',').filter_map(one).take(COLUMNS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(characters: impl IntoIterator<Item = char>) -> FontCharacters {
        FontCharacters {
            characters: characters.into_iter().collect(),
            symbol: false,
        }
    }

    /// 40 characters: two rows and a half.
    fn chart() -> Chart {
        Chart::new(font((0x21..0x49).filter_map(char::from_u32)), None)
    }

    #[test]
    fn the_keys_go_over_the_chart_and_stop_at_its_ends() {
        let mut chart = chart();
        let mut go = |step| {
            chart.step(step);
            u32::from(chart.lit().unwrap()) - 0x21
        };
        assert_eq!(go(Move::Left), 0);
        assert_eq!(go(Move::Right), 1);
        assert_eq!(go(Move::Down), 17);
        // Along a row and on to the next, as in Excel.
        for _ in 0..13 {
            go(Move::Right);
        }
        assert_eq!(go(Move::Right), 31);
        assert_eq!(go(Move::Right), 32);
        assert_eq!(go(Move::Left), 31);
        // The last row is half a one.
        assert_eq!(go(Move::Down), 39);
        assert_eq!(go(Move::Down), 39);
        assert_eq!(go(Move::Up), 23);
        assert_eq!(go(Move::PageUp), 7);
        assert_eq!(go(Move::End), 39);
        assert_eq!(go(Move::Home), 0);
        let mut empty = Chart::default();
        empty.step(Move::Down);
        empty.step(Move::End);
        assert_eq!(empty.lit(), None);
    }

    #[test]
    fn the_row_of_the_lit_character_shows() {
        let all = (0x4E00..0x4E00 + 20 * 16).filter_map(char::from_u32);
        let mut chart = Chart::new(font(all), None);
        assert_eq!(chart.rows(), (20, 0));
        chart.light_at(16 * 5);
        assert_eq!(chart.rows().1, 2);
        chart.scroll_to(100);
        assert_eq!(chart.rows().1, 16);
        assert_eq!(chart.shown().count(), 64);
        assert!(chart.shown().all(|(_, _, lit)| !lit));
        chart.step(Move::Right);
        assert_eq!(chart.rows().1, 5);
        assert_eq!(chart.shown().find(|s| s.2).unwrap().0, 81);
    }

    #[test]
    fn a_subset_shows_its_first_character() {
        let some = "AB\u{E9}\u{20AC}\u{2190}\u{2191}".chars();
        let mut chart = Chart::new(font(some), Some('\u{20AC}'));
        let names = vec![
            "Basic Latin",
            "Latin-1 Supplement",
            "Currency Symbols",
            "Arrows",
        ];
        assert_eq!(chart.subsets(), (names, Some(2)));
        chart.show_subset(3);
        assert_eq!(chart.lit(), Some('\u{2190}'));
        assert!(!chart.light('z') && chart.light('B'));
        assert_eq!(chart.subsets().1, Some(0));
    }

    #[test]
    fn a_code_and_its_character_go_both_ways() {
        let euro = '\u{20AC}';
        for (code, written) in Code::ALL.into_iter().zip(["20AC", "128", "80"]) {
            assert_eq!(code.of(euro, false), written);
            assert_eq!(code.read(written, false), Some(euro));
        }
        assert_eq!(Code::Decimal.of('\u{3A9}', false), "");
        assert_eq!(Code::Decimal.read("300", false), None);
        assert_eq!(Code::Unicode.read("D800", false), None);
        // The tick of Wingdings, which a cell holds as "ü".
        for (code, written) in Code::ALL.into_iter().zip(["F0FC", "252", "FC"]) {
            assert_eq!(code.of('\u{FC}', true), written);
            assert_eq!(code.read(written, true), Some('\u{FC}'));
        }
        assert_eq!(name_of('\u{FC}', Some("Wingdings")), "Wingdings: 252");
        assert_eq!(name_of(euro, None), "Euro Sign");
        assert_eq!(name_of('\u{E001}', None), "Character code E001");
    }

    #[test]
    fn the_symbols_used_last_come_first_once_each() {
        let mut recent = read_recent(None);
        assert_eq!(recent.len(), COLUMNS);
        assert_eq!(recent[0].0, '\u{20AC}');
        remember(&mut recent, ('\u{A3}', None));
        assert_eq!((recent[0].0, recent[1].0), ('\u{A3}', '\u{20AC}'));
        assert_eq!(recent.len(), COLUMNS);
        let tick = (mapped('\u{FC}', true), Some("Wingdings 2".to_owned()));
        assert_eq!(held(&tick), ('\u{FC}', true));
        assert_eq!(held(&('\u{FC}', Some("Arial".into()))), ('\u{FC}', false));
        remember(&mut recent, tick.clone());
        assert_eq!((recent.len(), &recent[0]), (COLUMNS, &tick));
        assert_eq!(read_recent(Some(&write_recent(&recent))), recent);
        assert_eq!(read_recent(Some("nonsense, 0007, 41")), [('A', None)]);
    }

    #[test]
    fn the_special_characters_are_each_another() {
        let mut all: Vec<char> = SPECIAL.iter().map(|s| s.1).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), SPECIAL.len());
        assert_eq!(sign_of('\u{AD}'), "\u{AC}");
        assert_eq!(sign_of('\u{2003}'), "");
    }
}
