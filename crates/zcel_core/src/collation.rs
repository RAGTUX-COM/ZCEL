//! The order of texts: Excel's, which is that of words in a dictionary and
//! not of the numbers of their characters. `Äpfel` comes before `Zaun` and
//! `élan` beside `elan`; signs come before digits and those before letters.
//!
//! Texts are compared by their letters first, without accents, case,
//! hyphens and apostrophes; of texts alike in that by the accents, the
//! first that differs deciding; and then by the hyphens and apostrophes, so
//! that `coop` and `co-op` stay together. `collation.txt` has the order of
//! the characters as Excel 365 gave it on a computer set to English
//! (`tools/oracle/windows/text-order.ps1`); the ones it does not have, those
//! of Chinese among them, go by their numbers.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The first line has what is passed over at first, each further one a
/// letter or sign with its variants; those between two spaces are the same.
const ORDER: &str = include_str!("collation.txt");

/// Letters that are two, or three.
const JOINED: [(char, &str); 17] = [
    ('ß', "ss"),
    ('æ', "ae"),
    ('ǽ', "áe"),
    ('ǣ', "āe"),
    ('œ', "oe"),
    ('þ', "th"),
    ('ĳ', "ij"),
    ('ŉ', "ʼn"),
    ('ǆ', "dž"),
    ('ǉ', "lj"),
    ('ǌ', "nj"),
    ('ǳ', "dz"),
    ('ﬀ', "ff"),
    ('ﬁ', "fi"),
    ('ﬂ', "fl"),
    ('ﬃ', "ffi"),
    ('ﬄ', "ffl"),
];

/// What a character counts for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Weight {
    /// Its letter, and which variant of it it is.
    Letter(u32, u16),
    /// A mark over or under the letter before it.
    Mark(u16),
    /// A hyphen or the like.
    Passed(u16),
    Joined(&'static str),
}

struct Table {
    /// The characters below [`Table::NEAR`], which nearly all are.
    near: Vec<Option<Weight>>,
    far: HashMap<char, Weight>,
}

impl Table {
    const NEAR: usize = 0x3100;

    fn new() -> Self {
        let mut table = Self {
            near: vec![None; Self::NEAR],
            far: HashMap::new(),
        };
        for (at, line) in ORDER.lines().enumerate() {
            for (variant, same) in line.split(' ').enumerate() {
                let mut chars = same.chars();
                while let Some(mut c) = chars.next() {
                    let written = c == '\\';
                    if written {
                        let digits = &chars.as_str()[..4];
                        let code = u32::from_str_radix(digits, 16).ok();
                        c = code.and_then(char::from_u32).unwrap_or(c);
                        chars = chars.as_str()[4..].chars();
                    }
                    let variant = variant as u16;
                    let weight = match at {
                        0 if is_mark(c) => Weight::Mark(variant),
                        0 => Weight::Passed(variant),
                        _ => Weight::Letter(at as u32, variant),
                    };
                    table.put(c, weight);
                }
            }
        }
        for (c, letters) in JOINED {
            table.put(c, Weight::Joined(letters));
        }
        table
    }

    fn put(&mut self, c: char, weight: Weight) {
        match self.near.get_mut(c as usize) {
            Some(place) => *place = Some(weight),
            None => {
                self.far.insert(c, weight);
            }
        }
    }

    fn get(&self, c: char) -> Option<Weight> {
        match self.near.get(c as usize) {
            Some(weight) => *weight,
            None => self.far.get(&c).copied(),
        }
    }

    fn weight(&self, c: char) -> Weight {
        if let Some(weight) = self.get(c) {
            return weight;
        }
        let small = c.to_lowercase().next().unwrap_or(c);
        if let Some(weight) = self.get(small) {
            return weight;
        }
        match small {
            '\0'..' ' => Weight::Passed(0),
            // Then smileys and the like, Korean and Chinese.
            '\u{10000}'.. => Weight::Letter(0x2_0000 + small as u32, 0),
            '\u{AC00}'..='\u{D7A3}' => Weight::Letter(0x20_0000 + small as u32, 0),
            '\u{2E80}'.. => Weight::Letter(0x30_0000 + small as u32, 0),
            _ => Weight::Letter(0x1_0000 + small as u32, 0),
        }
    }
}

/// Whether `c` stands over or under the letter before it.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{591}'..='\u{5C7}' | '\u{610}'..='\u{6ED}'
        | '\u{711}'..='\u{7F3}' | '\u{93C}'..='\u{954}' | '\u{E47}'..='\u{E4E}'
        | '\u{302A}'..='\u{302F}' | '\u{3099}'..='\u{309C}' | 'ﾞ' | 'ﾟ')
}

static TABLE: LazyLock<Table> = LazyLock::new(Table::new);

/// The places of the characters of ASCII, which have no variants; 0 for
/// those passed over.
static ASCII: LazyLock<[u16; 128]> = LazyLock::new(|| {
    let mut out = [0; 128];
    for (code, place) in out.iter_mut().enumerate() {
        if let Weight::Letter(at, _) = TABLE.weight(code as u8 as char) {
            *place = at as u16;
        }
    }
    out
});

/// The letters of a text.
struct Letters<'a> {
    chars: std::str::Chars<'a>,
    /// What is left of joined letters.
    joined: std::str::Chars<'static>,
    /// Whether anything was passed over.
    passed: bool,
}

impl<'a> Letters<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.chars(),
            joined: "".chars(),
            passed: false,
        }
    }
}

impl Iterator for Letters<'_> {
    type Item = (u32, u32);

    fn next(&mut self) -> Option<(u32, u32)> {
        let table = &*TABLE;
        let (letter, variant) = loop {
            let c = match self.joined.next() {
                Some(c) => c,
                None => self.chars.next()?,
            };
            // What a capital with a dot becomes in small letters.
            if matches!(c, 'i' | 'I') && self.chars.as_str().starts_with('\u{307}') {
                self.chars.next();
                if let Some(Weight::Letter(letter, variant)) = table.get('İ') {
                    break (letter, variant);
                }
            }
            match table.weight(c) {
                Weight::Letter(letter, variant) => break (letter, variant),
                Weight::Joined(letters) => self.joined = letters.chars(),
                Weight::Mark(_) | Weight::Passed(_) => self.passed = true,
            }
        };
        let mut variant = u32::from(variant);
        while self.joined.as_str().is_empty() {
            let mut ahead = self.chars.clone();
            let Some(Weight::Mark(mark)) = ahead.next().map(|c| table.weight(c)) else {
                break;
            };
            variant += 0x100 + u32::from(mark);
            self.chars = ahead;
        }
        Some((letter, variant))
    }
}

/// Orders two texts as Excel does, whatever their case; only texts that
/// are the same in lower case are equal.
pub fn compare(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (order, passed) = if a.is_ascii() && b.is_ascii() {
        by_ascii(a, b)
    } else {
        by_letters(a, b)
    };
    order
        .then_with(|| match passed {
            true => by_passed(a, b),
            false => Ordering::Equal,
        })
        .then_with(|| match a.eq_ignore_ascii_case(b) {
            true => Ordering::Equal,
            false => a.to_lowercase().cmp(&b.to_lowercase()),
        })
}

/// The order of the letters, and whether anything was passed over.
fn by_ascii(a: &str, b: &str) -> (Ordering, bool) {
    let places = &*ASCII;
    let mut passed = false;
    let mut next = |bytes: &mut std::str::Bytes| {
        bytes.find_map(|b| match places[usize::from(b)] {
            0 => {
                passed = true;
                None
            }
            place => Some(place),
        })
    };
    let (mut a, mut b) = (a.bytes(), b.bytes());
    loop {
        match (next(&mut a), next(&mut b)) {
            (None, None) => return (Ordering::Equal, passed),
            (x, y) if x == y => {}
            (x, y) => return (x.cmp(&y), passed),
        }
    }
}

/// The same for any text, with the accents.
fn by_letters(a: &str, b: &str) -> (Ordering, bool) {
    let (mut a, mut b) = (Letters::new(a), Letters::new(b));
    let mut accents = Ordering::Equal;
    loop {
        match (a.next(), b.next()) {
            (None, None) => return (accents, a.passed || b.passed),
            (Some(x), Some(y)) if x.0 == y.0 => accents = accents.then(x.1.cmp(&y.1)),
            (x, y) => return (x.cmp(&y), false),
        }
    }
}

/// The order by what was passed over: a text without comes first, then one
/// that has it later, then the signs themselves.
fn by_passed(a: &str, b: &str) -> Ordering {
    let table = &*TABLE;
    let signs = |text: &str| -> Vec<(usize, u16)> {
        let mut letters = 0;
        text.chars()
            .filter_map(|c| match table.weight(c) {
                Weight::Passed(sign) => Some((letters, sign)),
                Weight::Mark(_) => None,
                Weight::Letter(..) | Weight::Joined(_) => {
                    letters += 1;
                    None
                }
            })
            .collect()
    };
    let (a, b) = (signs(a), signs(b));
    for (x, y) in a.iter().zip(&b) {
        let order = y.0.cmp(&x.0).then(x.1.cmp(&y.1));
        if order.is_ne() {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// How the letters of `text` stand to those of `prefix`: equal when it
/// begins with them. All texts that begin with `prefix`, and others alike,
/// are together in the order of [`compare`].
pub(crate) fn beside_prefix(text: &str, prefix: &str) -> Ordering {
    let mut letters = Letters::new(text);
    for wanted in Letters::new(prefix) {
        match letters.next() {
            Some(found) if found.0 == wanted.0 => {}
            Some(found) => return found.0.cmp(&wanted.0),
            None => return Ordering::Less,
        }
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts as Excel 365 sorted them, `=` before the ones it takes for the
    /// same as the one before.
    #[test]
    fn texts_are_in_excels_order() {
        let list = include_str!("collation_tests.txt");
        let list: Vec<(bool, String)> = list
            .lines()
            .map(|l| {
                let (same, text) = l.split_at(1);
                (same == "=", text.replace("\\n", "\n").replace("\\t", "\t"))
            })
            .collect();
        assert!(list.len() > 600);
        let mut wrong = Vec::new();
        for pair in list.windows(2) {
            let order = compare(&pair[0].1, &pair[1].1);
            if order.is_gt() && !pair[1].0 {
                wrong.push(format!("{:?} before {:?}", pair[0].1, pair[1].1));
            }
        }
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    /// What filters, functions and PivotTables showed of these words in
    /// Excel.
    #[test]
    fn everything_that_compares_has_the_order() {
        use crate::{Book, CellRange, CellRef, CellValue, SortKey};
        let words = [
            "Zaun", "Öl", "Oel", "Ofen", "Äpfel", "Apfel", "Birne", "élan", "elan", "Elch",
            "co-op", "coop", "Cop", "Žižek", "Zahn", "_x", "1a", "über", "Uhr",
        ];
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (row, word) in words.iter().enumerate() {
            let at = CellRef::new(row as u32, 0);
            book.set_input(sheet, at, &format!("'{word}")).unwrap();
        }
        for (row, (formula, value)) in [
            ("=COUNTIF(A1:A19,\">Ofen\")", 6.),
            ("=SUM(--(A1:A19>\"Ofen\"))", 6.),
            ("=COUNTIF(A1:A19,\"<elch\")", 10.),
            ("=COUNTIF(A1:A19,\"co*\")", 3.),
            ("=COUNTIF(A1:A19,\"co-*\")", 1.),
            ("=MATCH(\"o*\",A1:A19,0)", 3.),
        ]
        .into_iter()
        .enumerate()
        {
            let at = CellRef::new(row as u32, 2);
            book.set_input(sheet, at, formula).unwrap();
            assert_eq!(
                book.get(sheet, at),
                Some(&CellValue::Number(value)),
                "{formula}"
            );
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(18, 0));
        book.sort(sheet, range, &[SortKey::ascending(0)]).unwrap();
        let sorted: Vec<String> = (0..19)
            .map(|row| book.display(sheet, CellRef::new(row, 0)).unwrap())
            .collect();
        assert_eq!(
            sorted.join(" "),
            "_x 1a Apfel Äpfel Birne coop co-op Cop elan élan Elch Oel Ofen Öl über Uhr Zahn Zaun Žižek"
        );
    }

    #[test]
    fn the_order_is_one() {
        let list = include_str!("collation_tests.txt");
        let list: Vec<&str> = list.lines().step_by(5).map(|l| &l[1..]).collect();
        for a in &list {
            for b in &list {
                let order = compare(a, b);
                assert_eq!(order, compare(b, a).reverse(), "{a:?} {b:?}");
                assert_eq!(order.is_eq(), a.to_lowercase() == b.to_lowercase());
                for c in &list {
                    if order.is_le() && compare(b, c).is_le() {
                        assert!(compare(a, c).is_le(), "{a:?} {b:?} {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_quick_way_for_ascii_is_the_long_one() {
        let texts = [
            "co-op", "Coop", "CO OP", "a'b", "a-b", "", "-", "x1", "X_1", "a\tb",
        ];
        for a in texts {
            for b in texts {
                let quick = by_ascii(a, b);
                let long = by_letters(a, b);
                assert_eq!(quick.0, long.0, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn what_begins_alike_is_together() {
        let list = include_str!("collation_tests.txt");
        let list: Vec<&str> = list.lines().map(|l| &l[1..]).collect();
        for prefix in ["a", "co-", "-", "Sm", "ß", "é"] {
            let mut places: Vec<Ordering> = Vec::new();
            let mut sorted = list.clone();
            sorted.sort_by(|a, b| compare(a, b));
            for text in &sorted {
                let place = beside_prefix(text, prefix);
                if text.to_lowercase().starts_with(&prefix.to_lowercase()) {
                    assert_eq!(place, Ordering::Equal, "{text:?} {prefix:?}");
                }
                places.push(place);
            }
            assert!(places.is_sorted(), "{prefix:?}");
        }
    }
}
