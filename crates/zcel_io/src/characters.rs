//! What the Symbol dialog says of characters: their names and the blocks
//! they are in, from the Unicode Character Database (`assets/unicode/`),
//! their codes in the character set of Western Windows, and which of them
//! a font has.

use std::io::Read;
use std::sync::OnceLock;

use fontdb::{Family, Query};
use ttf_parser::PlatformId;

use crate::FontBook;

/// Lines of a code and a name, in the order of the codes, compressed.
const NAMES: &[u8] = include_bytes!("../../../assets/unicode/names.z");
const BLOCKS: &str = include_str!("../../../assets/unicode/blocks.txt");

/// The characters of a run of Unicode that go together: a subset of the
/// Symbol dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub name: &'static str,
    pub first: u32,
    pub last: u32,
}

/// Every block, in order.
pub fn blocks() -> &'static [Block] {
    static READ: OnceLock<Vec<Block>> = OnceLock::new();
    READ.get_or_init(|| {
        let of = |line: &'static str| {
            let (range, name) = line.split_once("; ")?;
            let (first, last) = range.split_once("..")?;
            Some(Block {
                name,
                first: u32::from_str_radix(first, 16).ok()?,
                last: u32::from_str_radix(last, 16).ok()?,
            })
        };
        BLOCKS.lines().filter_map(of).collect()
    })
}

/// The block `c` is in.
pub fn block_of(c: char) -> Option<&'static Block> {
    let c = u32::from(c);
    let at = blocks().partition_point(|b| b.last < c);
    blocks().get(at).filter(|b| b.first <= c)
}

fn names() -> &'static [(u32, &'static str)] {
    static TEXT: OnceLock<String> = OnceLock::new();
    static READ: OnceLock<Vec<(u32, &'static str)>> = OnceLock::new();
    READ.get_or_init(|| {
        let text = TEXT.get_or_init(|| {
            let mut text = String::new();
            // A test reads it all; what cannot be read has no names.
            let _ = flate2::read::ZlibDecoder::new(NAMES).read_to_string(&mut text);
            text
        });
        let lines = text.lines().filter_map(|line| line.split_once(';'));
        lines
            .filter_map(|(code, name)| Some((u32::from_str_radix(code, 16).ok()?, name)))
            .collect()
    })
}

/// The name of `c` as Excel's Symbol dialog writes it: "Euro Sign". A
/// control character, one of private use and one Unicode does not know
/// have none.
pub fn name_of(c: char) -> Option<String> {
    let code = u32::from(c);
    if let Ok(at) = names().binary_search_by_key(&code, |(c, _)| *c) {
        return Some(capitalized(names()[at].1));
    }
    if ('\u{AC00}'..='\u{D7A3}').contains(&c) {
        return Some(syllable_name(code - 0xAC00));
    }
    let kind = match block_of(c)?.name {
        name if name.starts_with("CJK Unified Ideographs") => "CJK Unified Ideograph",
        name if name.starts_with("CJK Compatibility Ideographs") => "CJK Compatibility Ideograph",
        name if name.starts_with("Tangut") => "Tangut Ideograph",
        _ => return None,
    };
    Some(format!("{kind}-{code:X}"))
}

/// Each word of `name` with a capital, as the dialog has names.
fn capitalized(name: &str) -> String {
    let mut start = true;
    name.chars()
        .map(|c| {
            let c = if start { c } else { c.to_ascii_lowercase() };
            start = matches!(c, ' ' | '-');
            c
        })
        .collect()
}

/// The name of the `at`th Hangul syllable, which is the names of its two
/// or three letters together.
fn syllable_name(at: u32) -> String {
    const FIRST: [&str; 19] = [
        "g", "gg", "n", "d", "dd", "r", "m", "b", "bb", "s", "ss", "", "j", "jj", "c", "k", "t",
        "p", "h",
    ];
    const VOWEL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "weo",
        "we", "wi", "yu", "eu", "yi", "i",
    ];
    const LAST: [&str; 28] = [
        "", "g", "gg", "gs", "n", "nj", "nh", "d", "l", "lg", "lm", "lb", "ls", "lt", "lp", "lh",
        "m", "b", "bs", "s", "ss", "ng", "j", "c", "k", "t", "p", "h",
    ];
    let at = at as usize;
    let sound = [FIRST[at / (21 * 28)], VOWEL[at / 28 % 21], LAST[at % 28]].concat();
    format!("Hangul Syllable {}", capitalized(&sound.to_uppercase()))
}

/// The code of `c` in Windows-1252, which the dialog calls ASCII.
pub fn ansi_code(c: char) -> Option<u8> {
    (0..=u8::MAX).find(|byte| ansi_char(*byte) == Some(c))
}

/// The character of a code of Windows-1252. Five codes have none.
pub fn ansi_char(code: u8) -> Option<char> {
    Some(crate::windows_1252(code)).filter(|c| *c != char::REPLACEMENT_CHARACTER)
}

/// The characters a font has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontCharacters {
    /// In the order of their codes, control characters left out.
    pub characters: Vec<char>,
    /// Whether the font is of symbols (Wingdings): its characters have
    /// places from 32 to 255 and no meaning in Unicode, and are given as
    /// the characters of those codes, which is what a cell holds.
    pub symbol: bool,
}

impl FontCharacters {
    fn of(face: &ttf_parser::Face) -> Self {
        let mut found = Self::default();
        let Some(tables) = face.tables().cmap else {
            return found;
        };
        let mut codes = Vec::new();
        for table in tables.subtables {
            let symbol = table.platform_id == PlatformId::Windows && table.encoding_id == 0;
            if !symbol && !table.is_unicode() {
                continue;
            }
            found.symbol |= symbol;
            table.codepoints(|c| {
                if table.glyph_index(c).is_some_and(|g| g.0 != 0) {
                    // The places of a font of symbols are kept from F000.
                    codes.push(if symbol && c >= 0xF000 { c - 0xF000 } else { c });
                }
            });
        }
        if found.symbol {
            codes.retain(|c| *c <= 0xFF);
        }
        codes.sort_unstable();
        codes.dedup();
        found.characters = codes
            .into_iter()
            .filter_map(char::from_u32)
            .filter(|c| !c.is_control())
            .collect();
        found
    }
}

impl FontBook {
    /// The characters of the regular face of `family`, when it is
    /// installed.
    pub fn characters(&self, family: &str) -> Option<FontCharacters> {
        let families = [Family::Name(family)];
        let query = Query {
            families: &families,
            ..Query::default()
        };
        let db = self.database();
        let id = db.query(&query)?;
        db.with_face_data(id, |data, index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            Some(FontCharacters::of(&face))
        })
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_are_named_as_in_the_symbol_dialog() {
        assert_eq!(names().len(), 39_456);
        let name = |c| name_of(c).unwrap_or_default();
        assert_eq!(name('\u{20AC}'), "Euro Sign");
        assert_eq!(name('A'), "Latin Capital Letter A");
        assert_eq!(name('\u{2011}'), "Non-Breaking Hyphen");
        assert_eq!(name('\u{1F600}'), "Grinning Face");
        // Named by rule: the ideographs and the Hangul syllables.
        assert_eq!(name('\u{4E00}'), "CJK Unified Ideograph-4E00");
        assert_eq!(name('\u{AC00}'), "Hangul Syllable Ga");
        assert_eq!(name('\u{D55C}'), "Hangul Syllable Han");
        assert_eq!(name_of('\u{1}'), None);
        assert_eq!(name_of('\u{E000}'), None);
    }

    #[test]
    fn a_character_is_in_its_block() {
        assert!(blocks().len() > 330);
        assert!(blocks().is_sorted_by_key(|b| b.first));
        let block = |c| block_of(c).map(|b| b.name);
        assert_eq!(block('a'), Some("Basic Latin"));
        assert_eq!(block('\u{20AC}'), Some("Currency Symbols"));
        assert_eq!(block('\u{E000}'), Some("Private Use Area"));
        assert_eq!(block('\u{2FE0}'), None);
    }

    #[test]
    fn codes_of_western_windows_go_both_ways() {
        assert_eq!(ansi_code('\u{20AC}'), Some(128));
        assert_eq!(ansi_code('\u{E9}'), Some(233));
        assert_eq!(ansi_code('\u{3A9}'), None);
        assert_eq!(ansi_code(char::REPLACEMENT_CHARACTER), None);
        assert_eq!(ansi_char(0x99), Some('\u{2122}'));
        assert_eq!(ansi_char(0x81), None);
    }

    /// The fonts Windows comes with, where the test runs on it.
    #[test]
    fn a_fonts_characters_are_those_it_has() {
        let fonts = FontBook::system();
        assert_eq!(fonts.characters("No such font"), None);
        if let Some(arial) = fonts.characters("Arial") {
            assert!(!arial.symbol);
            assert!(arial.characters.contains(&'\u{20AC}'));
            assert!(!arial.characters.contains(&'\u{4E00}'));
            assert!(arial.characters.is_sorted());
        }
        if let Some(wingdings) = fonts.characters("Wingdings") {
            assert!(wingdings.symbol);
            // The tick is at 252, where a cell holds a "ü".
            assert!(wingdings.characters.contains(&'\u{FC}'));
            assert!(wingdings.characters.iter().all(|c| u32::from(*c) <= 0xFF));
        }
    }
}
