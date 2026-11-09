//! Case-insensitive text comparison without building lower-cased copies.
//!
//! Spreadsheet comparisons ignore case the way `str::to_lowercase` folds
//! it. Lower-casing char by char gives the same characters, except for a
//! capital sigma, which `str::to_lowercase` turns into a final `ς` at the
//! end of a word and into `σ` elsewhere; text holding one is folded the
//! slow way so the results stay exactly the same.

use std::cmp::Ordering;

/// Whether folding `text` char by char could differ from `str::to_lowercase`.
fn has_capital_sigma(text: &str) -> bool {
    !text.is_ascii() && text.contains('Σ')
}

/// The characters `text.to_lowercase()` has, in order, handed to `f`
/// without allocating unless the text holds a capital sigma.
pub(super) fn with_folded<T>(text: &str, f: impl FnOnce(&mut dyn Iterator<Item = char>) -> T) -> T {
    if has_capital_sigma(text) {
        f(&mut text.to_lowercase().chars())
    } else {
        f(&mut text.chars().flat_map(char::to_lowercase))
    }
}

/// Text to compare others with, folded once: a lookup value or a criterion.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FoldedText {
    /// `str::to_lowercase` of the text.
    lower: String,
    ascii: bool,
}

impl FoldedText {
    pub fn new(text: &str) -> Self {
        Self::from_lower(text.to_lowercase())
    }

    /// From text already lower-cased with `str::to_lowercase`.
    pub fn from_lower(lower: String) -> Self {
        let ascii = lower.is_ascii();
        Self { lower, ascii }
    }

    pub fn as_str(&self) -> &str {
        &self.lower
    }

    /// Whether `text` equals this ignoring case.
    pub fn eq(&self, text: &str) -> bool {
        if self.ascii && text.is_ascii() {
            return text.len() == self.lower.len()
                && text
                    .bytes()
                    .zip(self.lower.bytes())
                    .all(|(a, b)| a.to_ascii_lowercase() == b);
        }
        with_folded(text, |chars| chars.eq(self.lower.chars()))
    }

    /// How `text` orders against this ignoring case: `text.to_lowercase()`
    /// compared with the folded text.
    pub fn cmp_text(&self, text: &str) -> Ordering {
        if self.ascii && text.is_ascii() {
            return text
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .cmp(self.lower.bytes());
        }
        with_folded(text, |chars| chars.cmp(self.lower.chars()))
    }
}

/// Orders two texts as `a.to_lowercase().cmp(&b.to_lowercase())` does.
pub(super) fn cmp_text(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a
            .bytes()
            .map(|c| c.to_ascii_lowercase())
            .cmp(b.bytes().map(|c| c.to_ascii_lowercase()));
    }
    with_folded(a, |a| with_folded(b, |b| a.cmp(b)))
}

/// A hash of text that ignores case: texts whose `to_lowercase` agree hash
/// alike. A final `ς` hashes as `σ`, so the sigma rule needs no context
/// here; equal hashes still need checking with [`FoldedText::eq`].
pub(super) fn fold_hash(text: &str) -> u64 {
    let mut hash = Hash::default();
    if text.is_ascii() {
        for b in text.bytes() {
            hash.add(u32::from(b.to_ascii_lowercase()));
        }
    } else {
        for c in text.chars().flat_map(char::to_lowercase) {
            hash.add(u32::from(if c == 'ς' { 'σ' } else { c }));
        }
    }
    hash.finish()
}

/// A fast multiply-rotate hash over characters.
#[derive(Default)]
struct Hash(u64);

impl Hash {
    const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

    fn add(&mut self, c: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(c)).wrapping_mul(Self::SEED);
    }

    fn finish(&self) -> u64 {
        // Spread the last characters' bits over the whole word.
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^ (h >> 33)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: &[&str] = &[
        "",
        "a",
        "A",
        "apple",
        "APPLE",
        "Apple pie",
        "apple pie ",
        "b",
        "Ä",
        "ä",
        "straße",
        "STRASSE",
        "İstanbul",
        "i̇stanbul",
        "istanbul",
        "\u{212A}elvin",
        "kelvin",
        "ΟΔΟΣ",
        "οδος",
        "οδοσ",
        "ΣΑ",
        "σα",
        "Σ",
        "ς",
        "x Σ y",
        "ǅ",
        "ǆ",
        "Ǆ",
        "日本",
        "z",
        "~",
        "{",
    ];

    #[test]
    fn folding_agrees_with_to_lowercase() {
        for a in SAMPLES {
            let folded = FoldedText::new(a);
            for b in SAMPLES {
                let want = a.to_lowercase().cmp(&b.to_lowercase());
                assert_eq!(cmp_text(a, b), want, "{a:?} {b:?}");
                assert_eq!(folded.cmp_text(b), want.reverse(), "{a:?} {b:?}");
                assert_eq!(folded.eq(b), want.is_eq(), "{a:?} {b:?}");
                if want.is_eq() {
                    assert_eq!(fold_hash(a), fold_hash(b), "{a:?} {b:?}");
                }
                let chars: String = with_folded(b, |c| c.collect());
                assert_eq!(chars, b.to_lowercase());
            }
        }
    }
}
