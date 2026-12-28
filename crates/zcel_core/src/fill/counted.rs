//! Text a fill counts on: a number at its end (`Item 1`), one at its start
//! (`5 apples`, `1st place`) and quarters, which come round (`Q4`, `1Q26`).
//! What Excel counts and what it copies is in
//! `tests/oracle/fill-more.txt`.

/// The words before a quarter's number that Excel knows.
const QUARTERS: [&str; 6] = ["q", "q.", "qtr", "qtr.", "quarter", "quarter."];
/// The numbers in text are counted in 32 bits: a larger one is no number.
const NUMBERS: i64 = 1 << 32;

/// What of the number is written, and how it goes round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    /// With its English ending: 1st, 2nd.
    Ordinal,
    /// One of four.
    Quarter,
    /// `1st Quarter`.
    OrdinalQuarter,
    /// `1Q26`: the years counted in quarters, written with this many digits.
    QuarterOfYear {
        digits: usize,
    },
}

/// Text with a number in it that counts.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted {
    /// The whole, which may be in a list all the same.
    pub(super) text: String,
    before: String,
    pub(super) n: i64,
    /// How many digits it keeps with zeros before it.
    width: usize,
    after: String,
    kind: Kind,
}

fn ordinal(n: i64) -> &'static str {
    match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

/// `text` split after its first digits, which are a number that counts.
fn leading(text: &str) -> Option<(i64, &str)> {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let n = text[..text.len() - rest.len()].parse().ok()?;
    (n < NUMBERS).then_some((n, rest))
}

fn is_quarter(word: &str) -> bool {
    QUARTERS.contains(&word.trim().to_lowercase().as_str())
}

impl Counted {
    /// `input` as text that counts, if it is. The input is used rather than
    /// the text so a leading `'` (which keeps `'7` text) carries over.
    pub(super) fn read(input: &str) -> Option<Self> {
        let (mark, text) = match input.strip_prefix('\'') {
            Some(text) => ("'", text),
            None => ("", input),
        };
        let counted = Self::at_start(text.trim_end()).or_else(|| Self::at_end(text.trim_end()))?;
        Some(Self {
            text: input.to_owned(),
            before: format!("{mark}{}", counted.before),
            ..counted
        })
    }

    fn at_start(text: &str) -> Option<Self> {
        let (n, rest) = leading(text)?;
        let of = |n, after: &str, kind| {
            Some(Self {
                text: String::new(),
                before: String::new(),
                n,
                width: 0,
                after: after.to_owned(),
                kind,
            })
        };
        let quarter = (1..=4).contains(&n);
        if rest.starts_with(' ') {
            return of(n, rest, Kind::Number);
        }
        if let Some(year) = rest.strip_prefix(['Q', 'q']).filter(|_| quarter) {
            let gap = year.len() - year.trim_start().len();
            let digits = year.len() - gap;
            if let Some((year, "")) = leading(year.trim_start())
                && matches!(digits, 2 | 4)
            {
                let kind = Kind::QuarterOfYear { digits };
                return of(year * 4 + n - 1, &rest[..1 + gap], kind);
            }
        }
        let ending = rest.get(..2)?;
        let after = &rest[2..];
        if !ending.eq_ignore_ascii_case(ordinal(n)) || !(after.is_empty() || after.starts_with(' '))
        {
            return None;
        }
        match quarter && is_quarter(after) {
            true => of(n, after, Kind::OrdinalQuarter),
            false => of(n, after, Kind::Ordinal),
        }
    }

    fn at_end(text: &str) -> Option<Self> {
        let before = text.trim_end_matches(|c: char| c.is_ascii_digit());
        let digits = &text[before.len()..];
        let n: i64 = digits.parse().ok().filter(|n| *n < NUMBERS)?;
        let one = digits.len() == 1 && (1..=4).contains(&n);
        Some(Self {
            text: String::new(),
            before: before.to_owned(),
            n,
            width: match digits.starts_with('0') {
                true => digits.len(),
                false => 0,
            },
            after: String::new(),
            kind: match one && is_quarter(before) {
                true => Kind::Quarter,
                false => Kind::Number,
            },
        })
    }

    /// Whether both count the same thing.
    pub(super) fn goes_with(&self, other: &Self) -> bool {
        let same = |a: &str, b: &str| {
            let words = |s: &str| s.to_lowercase();
            words(a).split_whitespace().eq(words(b).split_whitespace())
        };
        std::mem::discriminant(&self.kind) == std::mem::discriminant(&other.kind)
            && same(&self.before, &other.before)
            && same(&self.after, &other.after)
    }

    /// The text for `n` in place of its number, as input.
    pub(super) fn with(&self, n: i64) -> String {
        let (before, after, width) = (&self.before, &self.after, self.width);
        let quarter = n.rem_euclid(4) + 1;
        // Counting back past zero counts up again.
        let up = n.abs() % NUMBERS;
        match self.kind {
            Kind::Number => format!("{before}{up:0width$}{after}"),
            Kind::Ordinal => format!("{before}{up}{}{after}", ordinal(up)),
            Kind::Quarter => format!("{before}{}", (n - 1).rem_euclid(4) + 1),
            Kind::OrdinalQuarter => {
                let n = (n - 1).rem_euclid(4) + 1;
                format!("{before}{n}{}{after}", ordinal(n))
            }
            Kind::QuarterOfYear { digits } => {
                let year = n.div_euclid(4).rem_euclid(10_i64.pow(digits as u32));
                format!("{before}{quarter}{after}{year:0digits$}")
            }
        }
    }
}
