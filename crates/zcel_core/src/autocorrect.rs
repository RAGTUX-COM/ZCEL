//! AutoCorrect: what is typed put right as a word ends. The rules are
//! Excel 365's, watched as it was typed into (2026-12-24): a list of
//! replacements, two capitals at the start of a word, the first letter of
//! a sentence, the days' names, and addresses that become links. Excel's
//! list and its exceptions are Microsoft's; the ones here are zcel's own
//! and short, and a person adds to them.

use std::ops::Range;

/// The corrections made while typing, and what is done once an entry is
/// in, as AutoCorrect Options sets them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCorrect {
    /// "Correct TWo INitial CApitals".
    pub two_capitals: bool,
    /// "Capitalize first letter of sentences".
    pub sentences: bool,
    /// "Capitalize names of days".
    pub days: bool,
    /// "Replace text as you type".
    pub replace: bool,
    /// What is replaced, in lower case where it has letters, and with
    /// what, in order.
    pub entries: Vec<(String, String)>,
    /// "Internet and network paths with hyperlinks".
    pub links: bool,
    /// "Include new rows and columns in table".
    pub grow_tables: bool,
    /// "Fill formulas in tables to create calculated columns".
    pub fill_columns: bool,
    /// "Extend data range formats and formulas" (Options > Advanced).
    pub extend: bool,
}

/// The replacements zcel starts with.
const ENTRIES: &[(&str, &str)] = &[
    ("(c)", "\u{a9}"),
    ("(r)", "\u{ae}"),
    ("(tm)", "\u{2122}"),
    ("...", "\u{2026}"),
    ("accomodate", "accommodate"),
    ("acheive", "achieve"),
    ("adn", "and"),
    ("agian", "again"),
    ("ahve", "have"),
    ("alot", "a lot"),
    ("becuase", "because"),
    ("beleive", "believe"),
    ("cant", "can\u{2019}t"),
    ("definately", "definitely"),
    ("didnt", "didn\u{2019}t"),
    ("doesnt", "doesn\u{2019}t"),
    ("dont", "don\u{2019}t"),
    ("enviroment", "environment"),
    ("freind", "friend"),
    ("goverment", "government"),
    ("hte", "the"),
    ("i", "I"),
    ("isnt", "isn\u{2019}t"),
    ("jsut", "just"),
    ("knwo", "know"),
    ("libary", "library"),
    ("neccessary", "necessary"),
    ("occured", "occurred"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("seperate", "separate"),
    ("shoudl", "should"),
    ("taht", "that"),
    ("teh", "the"),
    ("thier", "their"),
    ("thsi", "this"),
    ("tommorow", "tomorrow"),
    ("untill", "until"),
    ("waht", "what"),
    ("wich", "which"),
    ("wiht", "with"),
    ("woudl", "would"),
    ("yera", "year"),
    ("yuor", "your"),
];

const DAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// Words a full stop after which ends no sentence. A single letter's
/// ends none either.
const ABBREVIATIONS: &[&str] = &[
    "approx", "apr", "assoc", "aug", "ave", "corp", "dec", "dept", "dr", "est", "etc", "ext",
    "feb", "fig", "inc", "jan", "jr", "jul", "jun", "ltd", "max", "min", "mr", "mrs", "ms", "no",
    "nov", "oct", "pp", "prof", "qty", "sep", "sept", "sr", "st", "tel", "vol", "vs",
];

/// Words that start with two capitals and mean to.
const TWO_CAPITALS: &[&str] = &["GBps", "GHz", "IDed", "KBps", "MBps", "MHz", "OKed"];

impl Default for AutoCorrect {
    /// Everything on, as in Excel, with zcel's own list.
    fn default() -> Self {
        Self {
            two_capitals: true,
            sentences: true,
            days: true,
            replace: true,
            entries: Self::own_entries(),
            links: true,
            grow_tables: true,
            fill_columns: true,
            extend: true,
        }
    }
}

/// Whether `c` is part of a word.
fn in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}' | '_')
}

/// `text` with its first letter a capital.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Whether the word that ends `text` is part of an address or a path,
/// which is left as it was typed.
fn in_address(text: &str) -> bool {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    let lower = word.to_lowercase();
    lower.contains("://") || lower.contains("www.") || word.contains(['@', '\\'])
}

impl AutoCorrect {
    /// The replacements zcel comes with.
    pub fn own_entries() -> Vec<(String, String)> {
        ENTRIES
            .iter()
            .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
            .collect()
    }

    /// What to put in place of which part of `text`, where the caret was
    /// when `next` was typed after it, or `None` when the entry is done.
    pub fn correction(&self, text: &str, next: Option<char>) -> Option<(Range<usize>, String)> {
        if in_address(text) {
            return None;
        }
        let replaced = self.replacement(text, next);
        let (from, word) = match &replaced {
            Some((from, to)) => (*from, to.as_str()),
            None => {
                let from = text
                    .char_indices()
                    .rev()
                    .take_while(|(_, c)| in_word(*c))
                    .last()
                    .map_or(text.len(), |(at, _)| at);
                (from, &text[from..])
            }
        };
        let ends = next.is_none_or(|c| !in_word(c));
        let capital = ends
            .then(|| self.with_capitals(&text[..from], word))
            .flatten();
        let to = capital.or_else(|| replaced.as_ref().map(|(_, to)| to.clone()))?;
        (to != text[from..]).then_some((from..text.len(), to))
    }

    /// The entry of the list that `text` ends with: where it starts and
    /// what goes there. The longest one counts.
    fn replacement(&self, text: &str, next: Option<char>) -> Option<(usize, String)> {
        if !self.replace {
            return None;
        }
        self.entries
            .iter()
            .filter_map(|(from, to)| {
                let at = text.len().checked_sub(from.len())?;
                let typed = text.get(at..)?;
                let first = from.chars().next()?;
                let last = from.chars().next_back()?;
                // A word is replaced whole; signs are wherever they are,
                // but not while more of the same come (dots).
                let starts =
                    !in_word(first) || !text[..at].chars().next_back().is_some_and(in_word);
                let ends = if in_word(last) {
                    next.is_none_or(|c| !in_word(c))
                } else {
                    next != Some(last)
                };
                if !(starts && ends) {
                    return None;
                }
                let to = if typed == from || (!in_word(first) && typed.to_lowercase() == *from) {
                    to.clone()
                } else if typed == capitalized(from) {
                    capitalized(to)
                } else {
                    return None;
                };
                Some((at, to))
            })
            .min_by_key(|(at, _)| *at)
    }

    /// `word`, which ends after `before`, with the capitals it should
    /// have; `None` when it has them.
    fn with_capitals(&self, before: &str, word: &str) -> Option<String> {
        if !word.chars().next().is_some_and(char::is_alphabetic) {
            return None;
        }
        if self.days && DAYS.contains(&word) {
            return Some(capitalized(word));
        }
        if self.two_capitals && word.chars().all(char::is_alphabetic) {
            let chars: Vec<char> = word.chars().collect();
            let rest = &chars[2.min(chars.len())..];
            if !rest.is_empty()
                && chars[0].is_uppercase()
                && chars[1].is_uppercase()
                && rest.iter().all(|c| c.is_lowercase())
                // The plural of a word in capitals: IDs, PCs.
                && rest != ['s']
                && !TWO_CAPITALS.contains(&word)
            {
                return Some(capitalized(&word.to_lowercase()));
            }
        }
        let lower = word.chars().all(|c| !c.is_uppercase());
        (self.sentences && lower && starts_sentence(before)).then(|| capitalized(word))
    }
}

/// Whether what follows `before` starts a sentence: a word of two letters
/// or more, a full stop, question or exclamation mark, and a space.
fn starts_sentence(before: &str) -> bool {
    let trimmed = before.trim_end_matches(' ');
    if trimmed.len() == before.len() {
        return false;
    }
    let Some(ended) = trimmed.strip_suffix(['.', '?', '!']) else {
        return false;
    };
    let word = ended
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    word.chars().count() > 1
        && word.chars().all(char::is_alphabetic)
        && !(trimmed.ends_with('.') && ABBREVIATIONS.contains(&word.to_lowercase().as_str()))
}

/// The address an entry that is nothing but an address links to: a web or
/// file address, a network path or an e-mail address.
pub fn typed_address(text: &str) -> Option<String> {
    if text.contains(char::is_whitespace) || text.starts_with(['=', '\'', '+', '-', '@']) {
        return None;
    }
    let lower = text.to_lowercase();
    if ["http://", "https://", "ftp://", "file://", "mailto:"]
        .iter()
        .any(|scheme| lower.len() > scheme.len() && lower.starts_with(scheme))
    {
        return Some(text.to_owned());
    }
    if lower.len() > 4 && lower.starts_with("www.") {
        return Some(format!("http://{text}"));
    }
    if let Some(path) = text.strip_prefix("\\\\") {
        let (server, share) = path.split_once('\\')?;
        return (!server.is_empty() && !share.is_empty()).then(|| text.to_owned());
    }
    let (person, place) = text.split_once('@')?;
    let whole = !person.is_empty() && !place.is_empty() && !place.contains('@');
    (whole && !text.contains(['(', ')', '!', ':', '/'])).then(|| format!("mailto:{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` typed key by key, then Enter.
    fn typed(options: &AutoCorrect, text: &str) -> String {
        let mut out = String::new();
        for next in text.chars().map(Some).chain([None]) {
            if let Some((range, to)) = options.correction(&out, next) {
                out.replace_range(range, &to);
            }
            out.extend(next);
        }
        out
    }

    /// What Excel 365 made of the same keys.
    #[test]
    fn typing_is_corrected_as_excel_corrects_it() {
        let options = AutoCorrect::default();
        for (keys, cell) in [
            ("teh", "the"),
            ("teh cat", "the cat"),
            ("Teh cat", "The cat"),
            ("TEH cat", "TEH cat"),
            ("teh,cat", "the,cat"),
            ("(teh)", "(the)"),
            ("teh/y", "the/y"),
            ("teh. x", "the. X"),
            ("teh1", "teh1"),
            ("xteh y", "xteh y"),
            ("(c)", "\u{a9}"),
            ("(c)x", "\u{a9}x"),
            ("a(c) b", "a\u{a9} b"),
            ("(C) x", "\u{a9} x"),
            ("ab... cd", "ab\u{2026} cd"),
            ("dont go", "don\u{2019}t go"),
            ("i am", "I am"),
            ("THis is", "This is"),
            ("A THis", "A This"),
            ("ABcd", "Abcd"),
            ("THIs is", "THIs is"),
            ("THIS", "THIS"),
            ("IDs go", "IDs go"),
            ("TWo2 x", "TWo2 x"),
            ("KBps x", "KBps x"),
            ("hello. world", "hello. World"),
            ("hello.  world", "hello.  World"),
            ("hello.world", "hello.world"),
            ("ab? cd! ef. gh", "ab? Cd! Ef. Gh"),
            ("ab. cD", "ab. cD"),
            ("ab.) cd", "ab.) cd"),
            ("a. b", "a. b"),
            ("a3. cd", "a3. cd"),
            ("3. cd", "3. cd"),
            ("etc. two", "etc. two"),
            ("mr. smith", "mr. smith"),
            ("monday x", "Monday x"),
            ("x monday", "x Monday"),
            ("sunday/monday", "Sunday/Monday"),
            ("mondays x", "mondays x"),
            ("MONday x", "MONday x"),
            ("january x", "january x"),
            ("=IF(1,\"teh x\")", "=IF(1,\"the x\")"),
            ("www.teh.com", "www.teh.com"),
        ] {
            assert_eq!(typed(&options, keys), cell, "{keys}");
        }
    }

    #[test]
    fn each_correction_can_be_off() {
        let off = AutoCorrect {
            two_capitals: false,
            sentences: false,
            days: false,
            replace: false,
            ..AutoCorrect::default()
        };
        for keys in ["teh", "THis is", "hello. world", "monday x"] {
            assert_eq!(typed(&off, keys), keys);
        }
        let own = AutoCorrect {
            entries: vec![("zc".to_owned(), "zcel".to_owned())],
            ..AutoCorrect::default()
        };
        assert_eq!(typed(&own, "teh zc"), "teh zcel");
        assert_eq!(typed(&own, "Zc"), "Zcel");
    }

    #[test]
    fn addresses_are_told_from_other_text() {
        for (text, address) in [
            ("www.example.com", "http://www.example.com"),
            ("https://example.com/a", "https://example.com/a"),
            ("ftp://example.com", "ftp://example.com"),
            ("mailto:a@example.com", "mailto:a@example.com"),
            ("a@example.com", "mailto:a@example.com"),
            ("\\\\server\\share", "\\\\server\\share"),
            ("file:///c:/x", "file:///c:/x"),
        ] {
            assert_eq!(typed_address(text).as_deref(), Some(address), "{text}");
        }
        for text in [
            "example.com",
            "wwwexample",
            "http://",
            "www.",
            "see www.example.com",
            "@SUM(A1)",
            "=a@b",
            "\\\\server",
            "a@",
        ] {
            assert_eq!(typed_address(text), None, "{text}");
        }
    }
}
