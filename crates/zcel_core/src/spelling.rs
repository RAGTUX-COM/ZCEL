//! The spelling checker: which words of a text are not in the dictionary
//! or said twice, and what may have been meant. What is a word and what is
//! passed over was measured from Excel 365's Spelling dialog (2026-12-24,
//! `tools/oracle/windows/spelling.ps1`); the words themselves are those of
//! a Hunspell dictionary, not of Excel's.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// What is passed over, as Options > Proofing sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellingOptions {
    /// "Ignore words in UPPERCASE".
    pub ignore_uppercase: bool,
    /// "Ignore words that contain numbers".
    pub ignore_numbers: bool,
    /// "Ignore Internet and file addresses".
    pub ignore_addresses: bool,
    /// "Flag repeated words".
    pub flag_repeated: bool,
    /// "Suggest from main dictionary only".
    pub main_only: bool,
}

impl Default for SpellingOptions {
    /// Excel's.
    fn default() -> Self {
        Self {
            ignore_uppercase: true,
            ignore_numbers: true,
            ignore_addresses: true,
            flag_repeated: true,
            main_only: false,
        }
    }
}

/// The letters a dictionary's words are written in. A word is cut where
/// its letters change to another script's, which are not checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    Armenian,
    Hebrew,
    Arabic,
    Other,
}

impl Script {
    fn of(c: char) -> Self {
        match u32::from(c) {
            0..=0x02AF | 0x1E00..=0x1EFF | 0xFB00..=0xFB06 => Self::Latin,
            0x0370..=0x03FF | 0x1F00..=0x1FFF => Self::Greek,
            0x0400..=0x052F => Self::Cyrillic,
            0x0530..=0x058F => Self::Armenian,
            0x0590..=0x05FF => Self::Hebrew,
            0x0600..=0x06FF | 0x0750..=0x077F => Self::Arabic,
            _ => Self::Other,
        }
    }
}

/// A letter of the Latin languages' without its accent.
fn unaccented(c: char) -> char {
    const LETTERS: [(char, &str); 14] = [
        ('a', "\u{e0}\u{e1}\u{e2}\u{e3}\u{e4}\u{e5}"),
        ('c', "\u{e7}"),
        ('e', "\u{e8}\u{e9}\u{ea}\u{eb}"),
        ('i', "\u{ec}\u{ed}\u{ee}\u{ef}"),
        ('n', "\u{f1}"),
        ('o', "\u{f2}\u{f3}\u{f4}\u{f5}\u{f6}"),
        ('u', "\u{f9}\u{fa}\u{fb}\u{fc}"),
        ('A', "\u{c0}\u{c1}\u{c2}\u{c3}\u{c4}\u{c5}"),
        ('C', "\u{c7}"),
        ('E', "\u{c8}\u{c9}\u{ca}\u{cb}"),
        ('I', "\u{cc}\u{cd}\u{ce}\u{cf}"),
        ('N', "\u{d1}"),
        ('O', "\u{d2}\u{d3}\u{d4}\u{d5}\u{d6}"),
        ('U', "\u{d9}\u{da}\u{db}\u{dc}"),
    ];
    let of = LETTERS.iter().find(|(_, with)| with.contains(c));
    of.map_or(c, |(plain, _)| *plain)
}

/// A language's words, read from the two files of a Hunspell dictionary.
#[derive(Clone)]
pub struct Dictionary {
    words: spellbook::Dictionary,
    script: Script,
    /// Words besides the files', known in any capitals when written small.
    more: HashSet<String>,
    /// Words of the files' that are taken for wrong.
    not: HashSet<String>,
    /// Whether its words have accents. Where none has, as in SCOWL's
    /// English, a word is looked up without its own.
    accents: bool,
}

impl std::fmt::Debug for Dictionary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dictionary({:?})", self.script)
    }
}

impl Dictionary {
    /// The dictionary the text of an `.aff` and a `.dic` file make.
    pub fn new(aff: &str, dic: &str) -> Result<Self, String> {
        let words = spellbook::Dictionary::new(aff, dic).map_err(|e| e.to_string())?;
        // The script most of the first words begin in.
        let mut found: Vec<(Script, usize)> = Vec::new();
        for line in dic.lines().skip(1).take(4000) {
            let Some(c) = line.chars().next().filter(|c| c.is_alphabetic()) else {
                continue;
            };
            let script = Script::of(c);
            match found.iter_mut().find(|(s, _)| *s == script) {
                Some((_, n)) => *n += 1,
                None => found.push((script, 1)),
            }
        }
        let script = found
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map_or(Script::Latin, |(s, _)| s);
        let accents = dic.chars().any(|c| unaccented(c) != c);
        Ok(Self {
            words,
            script,
            more: HashSet::new(),
            not: HashSet::new(),
            accents,
        })
    }

    /// The same with the words of `list` too, one to a line, and without
    /// those written after a `!`; a line that begins with `#` is a remark.
    pub fn with_words(mut self, list: &str) -> Self {
        for line in list.lines().map(str::trim) {
            if let Some(word) = line.strip_prefix('!') {
                self.not.insert(word.to_owned());
            } else if !line.is_empty() && !line.starts_with('#') {
                self.more.insert(line.to_owned());
            }
        }
        self
    }

    fn knows(&self, word: &str) -> bool {
        if holds(&self.not, word) {
            return false;
        }
        self.words.check(word)
            || holds(&self.more, word)
            || (!self.accents && {
                let plain: String = word.chars().map(unaccented).collect();
                plain != word && self.words.check(&plain)
            })
    }
}

/// What is wrong with a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It is not in the dictionary.
    Unknown,
    /// It is the word before it again.
    Repeated,
}

/// A word of a text the checker stops at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    pub fault: Fault,
    /// Where the word is, in bytes.
    pub range: Range<usize>,
    /// Where the check goes on from to come to it again: at the word
    /// before it, for a repeated one.
    pub from: usize,
}

/// Words that may well be said twice.
const DOUBLES: [&str; 2] = ["had", "that"];

/// What a word is cut at besides spaces, whatever stands beside it. Other
/// signs stay inside a word (`one,two` is one word, and a wrong one).
const CUTS: &[char] = &[
    '=', '(', ')', '[', ']', '{', '}', '<', '>', '*', '/', '\\', '\u{2026}', '\u{2013}', '\u{2014}',
];

/// What a name ending in a full stop and one of these is taken for: a
/// file's or a site's. Those Excel passes over, of the common ones asked.
const ENDINGS: &[&str] = &[
    "accdb", "aero", "ag", "ai", "am", "asp", "aspx", "at", "au", "avi", "bat", "be", "biz", "bmp",
    "br", "ca", "cc", "ch", "chm", "cmd", "cn", "co", "com", "cpp", "css", "csv", "dat", "de",
    "dk", "dll", "doc", "docm", "docx", "dot", "dotx", "edu", "eml", "es", "eu", "exe", "fi", "fm",
    "fon", "fr", "gif", "gl", "gov", "gr", "gz", "hk", "hlp", "htm", "html", "ico", "ics", "ie",
    "il", "in", "info", "ini", "int", "io", "it", "jar", "java", "jobs", "jp", "jpeg", "jpg", "js",
    "kr", "la", "log", "ly", "md", "mdb", "me", "mil", "mobi", "mov", "mp3", "mp4", "mpeg", "mpg",
    "msg", "msi", "museum", "mx", "name", "net", "nl", "no", "nz", "one", "org", "ost", "otf",
    "pdf", "pl", "png", "pot", "pps", "ppsx", "ppt", "pptx", "pro", "ps1", "pst", "pt", "pub",
    "py", "rs", "rtf", "ru", "se", "sg", "sh", "slk", "so", "swf", "sys", "tar", "tgz", "tiff",
    "to", "tr", "travel", "ttf", "tv", "tw", "txt", "uk", "url", "us", "vcf", "vsd", "wav", "wk1",
    "wmv", "ws", "xla", "xlam", "xls", "xlsb", "xlsm", "xlsx", "xlt", "xltm", "xltx", "xml", "za",
    "zip",
];

/// Whether `piece`, a run of text without spaces, is an address or a path.
fn is_address(piece: &str) -> bool {
    let piece = piece.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '\\');
    let lower = piece.to_lowercase();
    let scheme = lower.split_once(':').is_some_and(|(before, _)| {
        matches!(
            before,
            "http" | "https" | "ftp" | "file" | "mailto" | "news" | "telnet"
        ) || (before.len() == 1 && before.is_ascii())
    });
    let person = piece.split_once('@').is_some_and(|(who, place)| {
        !who.is_empty() && place.starts_with(|c: char| c.is_alphanumeric())
    });
    scheme
        || person
        || lower.contains("://")
        || lower.starts_with("www.")
        || lower.starts_with("\\\\")
}

/// Whether `chunk` names a file or a site by its ending.
fn has_known_ending(chunk: &str) -> bool {
    let chunk = chunk.trim_end_matches(|c: char| !c.is_alphanumeric());
    chunk.rsplit_once('.').is_some_and(|(name, ending)| {
        name.contains(char::is_alphanumeric) && ENDINGS.contains(&ending.to_lowercase().as_str())
    })
}

/// Whether `word` is all in capitals, but for the ending of a plural or a
/// possessive (`PCs`, `NASA's`).
fn is_uppercase(word: &str) -> bool {
    let capitals = |w: &str| {
        let mut letters = w.chars().filter(|c| c.is_alphabetic()).peekable();
        letters.peek().is_some() && letters.all(char::is_uppercase)
    };
    let stem = ["'s", "\u{2019}s", "s"]
        .iter()
        .find_map(|s| word.strip_suffix(s));
    capitals(word) || stem.is_some_and(|s| s.chars().count() > 1 && capitals(s))
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// Abbreviations with full stops inside, right with the last one and wrong
/// without.
const DOTTED: [&str; 8] = [
    "a.k.a.", "a.m.", "e.g.", "i.e.", "n.b.", "p.m.", "p.s.", "q.v.",
];

/// Calls `see` with each run of `text` between the characters `cut` holds
/// of, and where it starts.
fn runs<'a>(text: &'a str, cut: impl Fn(char) -> bool, mut see: impl FnMut(usize, &'a str)) {
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if cut(c) {
            if at > start {
                see(start, &text[start..at]);
            }
            start = at + c.len_utf8();
        }
    }
    if start < text.len() {
        see(start, &text[start..]);
    }
}

/// A word as it is told from what is around it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    range: Range<usize>,
    /// Whether it is looked up, and not only told when it is said twice.
    checked: bool,
}

/// The words of `text`.
fn words(text: &str, options: SpellingOptions, script: Script) -> Vec<Word> {
    let mut out = Vec::new();
    runs(text, char::is_whitespace, |piece_at, piece| {
        if options.ignore_addresses && is_address(piece) {
            return;
        }
        runs(
            piece,
            |c| CUTS.contains(&c),
            |at, chunk| chunk_words(chunk, piece_at + at, options, script, &mut out),
        );
    });
    out
}

fn chunk_words(
    chunk: &str,
    start: usize,
    options: SpellingOptions,
    script: Script,
    out: &mut Vec<Word>,
) {
    let tag =
        options.ignore_addresses && (chunk.starts_with(['#', '@']) || has_known_ending(chunk));
    if tag || !chunk.contains(char::is_alphabetic) {
        return;
    }
    // A number is one word with what is joined to it (`1-day`).
    if options.ignore_numbers && chunk.contains(char::is_numeric) {
        let word = trimmed(chunk);
        out.push(Word {
            range: start + word.start..start + word.end,
            checked: false,
        });
        return;
    }
    let mut see = |at: usize, part: &str| {
        let word = trimmed(part);
        let mut run: Option<Range<usize>> = None;
        // Cut where another script's letters begin.
        for (i, c) in part[word.clone()].char_indices() {
            let i = word.start + i;
            if c.is_alphabetic() && Script::of(c) != script {
                push_word(part, run.take(), start + at, options, out);
            } else {
                run = Some(run.map_or(i, |r| r.start)..i + c.len_utf8());
            }
        }
        push_word(part, run, start + at, options, out);
    };
    // At each hyphen, and at full stops in a row.
    runs(
        chunk,
        |c| c == '-',
        |at, part| {
            let mut from = 0;
            while let Some(dots) = part[from..].find("..") {
                see(at + from, &part[from..from + dots]);
                from += dots;
                from += part[from..].len() - part[from..].trim_start_matches('.').len();
            }
            see(at + from, &part[from..]);
        },
    );
}

fn push_word(
    part: &str,
    run: Option<Range<usize>>,
    start: usize,
    options: SpellingOptions,
    out: &mut Vec<Word>,
) {
    let Some(run) = run else { return };
    let word = &part[run.clone()];
    if word.contains(char::is_alphabetic) {
        out.push(Word {
            range: start + run.start..start + run.end,
            checked: !(options.ignore_uppercase && is_uppercase(word)),
        });
    }
}

/// `part` without the signs around it. An apostrophe at its end is the
/// word's unless it has another, and the full stop at the end of letters
/// with full stops between them (`u.s.`) is.
fn trimmed(part: &str) -> Range<usize> {
    let sign = |c: char| !c.is_alphanumeric();
    let start = part.len() - part.trim_start_matches(sign).len();
    let mut end = part.trim_end_matches(sign).len();
    if start == 0
        && !part[..end].contains(is_apostrophe)
        && let Some(c) = part[end..].chars().next().filter(|c| is_apostrophe(*c))
    {
        end += c.len_utf8();
    }
    let end = end.max(start);
    let word = &part[start..end];
    let initials = word.contains('.') && word.split('.').all(|l| l.chars().count() == 1);
    start..end + usize::from(initials && part[end..].starts_with('.'))
}

/// How unlikely `to` is what was meant by `word`: what has to be put in,
/// taken out, changed or swapped with the next letter, the slips made most
/// often costing least (a letter not doubled, an apostrophe left out).
fn cost(word: &str, to: &str) -> usize {
    const LETTER: usize = 10;
    let fold = |s: &str| -> Vec<char> { s.to_lowercase().chars().collect() };
    let (a, b) = (fold(word), fold(to));
    let put_in = |j: usize| match b[j] {
        '\'' => 3,
        // `alot`.
        ' ' if j == 1 && b[0] == 'a' => 3,
        ' ' | '-' => 25,
        c if j > 0 && b[j - 1] == c => 5,
        _ => LETTER,
    };
    let taken_out = |i: usize| match a[i] {
        c if i > 0 && a[i - 1] == c => 5,
        _ => LETTER + 2,
    };
    let mut before: Vec<usize> = Vec::new();
    let mut last = vec![0];
    for j in 0..b.len() {
        last.push(last[j] + put_in(j));
    }
    for i in 0..a.len() {
        let mut row = vec![last[0] + taken_out(i)];
        for j in 0..b.len() {
            let changed = if a[i] == b[j] { 0 } else { LETTER + 1 };
            let mut least = (last[j] + changed)
                .min(last[j + 1] + taken_out(i))
                .min(row[j] + put_in(j));
            if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                least = least.min(before[j - 1] + 7);
            }
            row.push(least);
        }
        before = std::mem::replace(&mut last, row);
    }
    // One that begins as the word does, before others.
    last[b.len()] + usize::from(a.first() != b.first()) * 4
}

/// What putting words run together apart costs in [`cost`]'s terms.
const APART: usize = 2;

/// The most suggestions made.
const MOST_SUGGESTIONS: usize = 12;

/// Whether the words added by the user, all of whose capitals count, hold
/// `word`: one added in small letters is known in any.
fn holds(added: &HashSet<String>, word: &str) -> bool {
    added.contains(word) || added.contains(&word.to_lowercase())
}

/// A dictionary with the user's own words and choices.
#[derive(Debug, Clone)]
pub struct Speller {
    pub dictionary: Arc<Dictionary>,
    pub options: SpellingOptions,
    /// The words of the custom dictionary.
    pub custom: HashSet<String>,
    /// What Ignore All was pressed on, as it is written.
    pub ignored: HashSet<String>,
    /// Whether a word is known, for those asked about already.
    asked: HashMap<String, bool>,
}

impl Speller {
    pub fn new(
        dictionary: Arc<Dictionary>,
        options: SpellingOptions,
        custom: HashSet<String>,
    ) -> Self {
        Self {
            dictionary,
            options,
            custom,
            ignored: HashSet::new(),
            asked: HashMap::new(),
        }
    }

    /// Whether `word`, `stopped` when a full stop follows it, is right.
    fn is_known(&mut self, word: &str, stopped: bool) -> bool {
        if holds(&self.custom, word) || self.ignored.contains(word) {
            return true;
        }
        if let Some(known) = self.asked.get(word)
            && (*known || !stopped)
        {
            return *known;
        }
        let known = self.look_up(word);
        self.asked.insert(word.to_owned(), known);
        // An abbreviation is known with its full stop.
        known || (stopped && self.look_up(&format!("{word}.")))
    }

    fn look_up(&self, word: &str) -> bool {
        let mut chars = word.chars();
        if let (Some(only), None) = (chars.next(), chars.next()) {
            // A letter by itself stands for something, but `i`.
            return only != 'i';
        }
        let known = |w: &str| self.dictionary.knows(w);
        if known(word) || DOTTED.contains(&word.to_lowercase().as_str()) {
            return true;
        }
        let plain = word.replace('\u{2019}', "'");
        let owner = plain.strip_suffix("'s").or_else(|| {
            // Of many: `the managers'`.
            plain.strip_suffix('\'').filter(|w| w.ends_with('s'))
        });
        known(&plain) || owner.is_some_and(|w| known(w) || holds(&self.custom, w))
    }

    /// The first word of `text` from `from` on that is wrong.
    pub fn next(&mut self, text: &str, from: usize) -> Option<Misspelling> {
        let words = words(text, self.options, self.dictionary.script);
        let mut before: Option<&Word> = None;
        for word in words.iter().filter(|w| w.range.start >= from) {
            let written = &text[word.range.clone()];
            let stopped = text[word.range.end..].starts_with('.');
            if word.checked && !self.is_known(written, stopped) {
                return Some(Misspelling {
                    fault: Fault::Unknown,
                    range: word.range.clone(),
                    from: word.range.start,
                });
            }
            if self.options.flag_repeated
                && let Some(before) = before
                && text[before.range.end..word.range.start]
                    .chars()
                    .all(char::is_whitespace)
            {
                let lower = written.to_lowercase();
                if text[before.range.clone()].to_lowercase() == lower
                    && !DOUBLES.contains(&lower.as_str())
                {
                    return Some(Misspelling {
                        fault: Fault::Repeated,
                        range: word.range.clone(),
                        from: before.range.start,
                    });
                }
            }
            before = Some(word);
        }
        None
    }

    /// Whether `text` has nothing wrong in it: what Excel asks before it
    /// takes a word typed for another.
    pub fn is_right(&mut self, text: &str) -> bool {
        self.next(text, 0).is_none()
    }

    /// What may have been meant by `word`, the likeliest first.
    pub fn suggestions(&mut self, word: &str) -> Vec<String> {
        let plain = word.replace('\u{2019}', "'");
        let mut words = Vec::new();
        self.dictionary.words.suggest(&plain, &mut words);
        let mut found: Vec<(usize, String)> =
            words.into_iter().map(|w| (cost(&plain, &w), w)).collect();
        if !self.options.main_only {
            let most = 10 * (1 + plain.chars().count() / 5);
            let own = self.custom.iter().map(|w| (cost(&plain, w), w.clone()));
            found.extend(own.filter(|(cost, _)| *cost <= most));
        }
        found.extend(self.apart(word).map(|w| (APART, w)));
        found.sort_by_key(|(cost, _)| *cost);
        let mut seen = HashSet::new();
        let mut out: Vec<String> = found.into_iter().map(|(_, w)| w).collect();
        out.retain(|w| w != word && seen.insert(w.clone()));
        out.truncate(MOST_SUGGESTIONS);
        out
    }

    /// Words run together, with a sign between them or a capital, put
    /// apart: `one,two`, `GrandTotal`.
    fn apart(&mut self, word: &str) -> Option<String> {
        let mut pieces: Vec<(String, Option<char>)> = vec![(String::new(), None)];
        let mut small = false;
        for c in word.chars() {
            if c.is_alphanumeric() || is_apostrophe(c) {
                if small && c.is_uppercase() {
                    pieces.push((String::new(), None));
                }
                small = c.is_lowercase();
                if let Some((piece, _)) = pieces.last_mut() {
                    piece.push(c);
                }
            } else {
                small = false;
                if let Some((_, sign)) = pieces.last_mut() {
                    *sign = Some(c);
                }
                pieces.push((String::new(), None));
            }
        }
        if pieces.len() < 2
            || !pieces
                .iter()
                .all(|(p, _)| !p.is_empty() && self.is_known(p, false))
        {
            return None;
        }
        let mut out = String::new();
        let mut capital = false;
        for (piece, sign) in &pieces {
            if !out.is_empty() {
                out.push(' ');
            }
            let mut chars = piece.chars();
            match chars.next() {
                Some(first) if capital => {
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                }
                _ => out.push_str(piece),
            }
            capital = matches!(sign, Some('.' | '!' | '?'));
            if let Some(sign) = sign.filter(|s| matches!(s, ',' | ';' | ':' | '.' | '!' | '?')) {
                out.push(sign);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speller() -> Speller {
        let dictionary = Dictionary::new(
            include_str!("../../../assets/dictionaries/en_US/en_US.aff"),
            include_str!("../../../assets/dictionaries/en_US/en_US.dic"),
        )
        .unwrap()
        .with_words(include_str!("../../../assets/dictionaries/en_US/zcel.txt"));
        Speller::new(
            Arc::new(dictionary),
            SpellingOptions::default(),
            HashSet::new(),
        )
    }

    /// Every stop in `text`, going on after each as Ignore Once does.
    fn stops(speller: &mut Speller, text: &str) -> Vec<String> {
        let mut from = 0;
        let mut out = Vec::new();
        while let Some(found) = speller.next(text, from) {
            let twice = if found.fault == Fault::Repeated {
                "twice:"
            } else {
                ""
            };
            out.push(format!("{twice}{}", &text[found.range.clone()]));
            from = found.range.end;
        }
        out
    }

    /// Where the two differ, and why.
    const APART_FROM_EXCEL: [(&str, &str); 4] = [
        // Excel's check says the word is wrong (`Application.CheckSpelling`)
        // and stops at it by itself, but not before `name`.
        ("Custmer name", "Custmer"),
        // Words Excel's dictionary has.
        ("Helo", "Helo"),
        ("Helo-Helq", "Helo | Helq"),
        ("paso paso", "paso | paso"),
    ];

    #[test]
    fn stops_where_excel_does() {
        let mut speller = speller();
        let mut wrong = Vec::new();
        let mut cases = 0;
        for line in include_str!("../tests/oracle/spelling.txt").lines() {
            if line.starts_with("# Made by") {
                continue;
            }
            cases += 1;
            let (text, excel) = line.split_once('\t').unwrap();
            let ours = stops(&mut speller, text).join(" | ");
            let known = APART_FROM_EXCEL.contains(&(text, ours.as_str()));
            if ours != excel && !known {
                wrong.push(format!("{text:?}: Excel {excel:?}, zcel {ours:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(cases, 244);
    }

    #[test]
    fn words_excel_knows_are_known() {
        let mut speller = speller();
        for text in [
            "grey theatre catalogue cheque travelling",
            "sparkline PivotTable dropdown config",
            "caf\u{e9} na\u{ef}ve r\u{e9}sum\u{e9}",
            "9 a.m. to 5 p.m., i.e. all day, etc.",
            "Dr. Smith vs. Mr. Jones",
        ] {
            assert_eq!(stops(&mut speller, text), [""; 0], "{text}");
        }
        for word in ["payed", "alot", "e.g", "doesnt"] {
            assert!(!speller.is_right(word), "{word}");
        }
    }

    #[test]
    fn the_likeliest_word_is_suggested_first() {
        let mut speller = speller();
        for (word, meant) in [
            ("recieve", "receive"),
            ("teh", "the"),
            ("definately", "definitely"),
            ("occured", "occurred"),
            ("Custmer", "Customer"),
            ("percentige", "percentage"),
            ("alot", "a lot"),
            ("dont", "don't"),
            ("london", "London"),
            ("Wensday", "Wednesday"),
            ("one,two", "one, two"),
            ("GrandTotal", "Grand Total"),
        ] {
            let found = speller.suggestions(word);
            assert_eq!(found.first().map(String::as_str), Some(meant), "{found:?}");
        }
        assert_eq!(speller.suggestions("xqzt"), [""; 0]);
    }

    #[test]
    fn options_say_what_is_passed_over() {
        let mut speller = speller();
        let text = "HELO b2xq www.xqz.com is is";
        assert_eq!(stops(&mut speller, text), ["twice:is"]);
        speller.options = SpellingOptions {
            ignore_uppercase: false,
            ignore_numbers: false,
            ignore_addresses: false,
            flag_repeated: false,
            main_only: false,
        };
        assert_eq!(stops(&mut speller, text), ["HELO", "b2xq", "www.xqz.com"]);
    }

    #[test]
    fn own_words_are_known_and_suggested() {
        let mut speller = speller();
        speller.custom.insert("frobnicator".into());
        speller.custom.insert("McXqzt".into());
        for right in ["Frobnicator's", "FROBNICATOR", "McXqzt"] {
            assert!(speller.is_right(right), "{right}");
        }
        assert!(!speller.is_right("mcxqzt"));
        assert_eq!(speller.suggestions("frobnicater")[0], "frobnicator");
        speller.options.main_only = true;
        let main = speller.suggestions("frobnicater");
        assert!(!main.iter().any(|w| w == "frobnicator"), "{main:?}");
    }

    #[test]
    fn ignored_words_are_ignored_as_written() {
        let mut speller = speller();
        speller.ignored.insert("helo".into());
        assert_eq!(stops(&mut speller, "helo hElo"), ["hElo"]);
    }

    #[test]
    fn other_scripts_are_not_checked() {
        let cyrillic = Dictionary::new("SET UTF-8\n", "1\n\u{43c}\u{438}\u{440}\n").unwrap();
        let mut speller = Speller::new(
            Arc::new(cyrillic),
            SpellingOptions::default(),
            HashSet::new(),
        );
        let text = "\u{43c}\u{438}\u{440} helo \u{43c}\u{438}\u{440}\u{440}";
        assert_eq!(stops(&mut speller, text), ["\u{43c}\u{438}\u{440}\u{440}"]);
    }
}
