//! Number formats in spreadsheet format-code syntax, and date serials.
//!
//! Supported: up to four `;` sections (positive; negative; zero; text, or
//! with `[>100]` conditions), digit placeholders `0 # ?`, `.`, thousands
//! `,`, `%`, scientific and engineering `E+00`, fractions `# ?/?` and
//! `# ?/16`, quoted or `\`-escaped literals (also inside digit runs, as in
//! phone-number formats), `[Color]` tags, `*x` fill, `_x` padding, `@`,
//! `General`, the date/time tokens `y m d h s AM/PM A/P [h] [m] [s]`, and
//! `[$-LCID]` tags for month and day names in other languages.
//!
//! Dates are serial day numbers in the 1900 date system, where `1` is
//! 1900-01-01 and, as in other spreadsheets, `60` is the nonexistent
//! 1900-02-29 so serials stay compatible with existing files.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use crate::entry::general_shown;
use crate::style::Color;

mod calendar;
mod locale_names;
mod numerals;
#[cfg(test)]
mod oracle_tests;

/// A parsed number format. A clone shares the parsed form, so giving
/// every cell of a column its format costs a pointer apiece.
#[derive(Clone)]
pub struct NumberFormat(std::sync::Arc<Parsed>);

/// What a [`NumberFormat`] holds: its code and the sections it parses to.
struct Parsed {
    code: String,
    sections: Vec<Section>,
}

impl std::hash::Hash for NumberFormat {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.code.hash(state);
    }
}

impl PartialEq for NumberFormat {
    fn eq(&self, other: &Self) -> bool {
        self.0.code == other.0.code
    }
}

impl Eq for NumberFormat {}

impl fmt::Debug for NumberFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NumberFormat({:?})", self.0.code)
    }
}

impl fmt::Display for NumberFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.code)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DatePart {
    Year2,
    Year4,
    Month,
    Month2,
    MonthShort,
    MonthLong,
    MonthLetter,
    Day,
    Day2,
    DayShort,
    DayLong,
    Hour,
    Hour2,
    Minute,
    Minute2,
    Second,
    Second2,
    /// `[h]`, `[mm]`, `[s]`: whole hours, minutes or seconds of the span,
    /// at least this many digits.
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
    AmPm,
    AP,
    /// `e`: the year of the era, or of the calendar where it has none.
    EraYear,
    /// `ee`: the same in two digits at least.
    EraYear2,
    /// `g`, `gg`, `ggg`: the era's name in one letter, one character and
    /// in full.
    Era(u8),
    /// `bb`: the year of the Buddhist era in two digits.
    Buddhist2,
    /// `bbbb`: the year of the Buddhist era.
    Buddhist4,
}

impl DatePart {
    /// Whether it is a part of the date rather than of the time.
    fn is_of_date(self) -> bool {
        use DatePart::*;
        matches!(
            self,
            Year2
                | Year4
                | Month
                | Month2
                | MonthShort
                | MonthLong
                | MonthLetter
                | Day
                | Day2
                | DayShort
                | DayLong
                | EraYear
                | EraYear2
                | Era(_)
                | Buddhist2
                | Buddhist4
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Literal(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+` / `E-` and the placeholders of the exponent.
    Exponent {
        always_sign: bool,
        places: Vec<char>,
    },
    /// The `/` of a fraction, `# ?/?`.
    Slash,
    /// `*x`: x repeated to fill the cell's width.
    Fill(char),
    Date(DatePart),
    Text,
    General,
}

/// A `[>100]` condition on a section.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Condition {
    op: Cmp,
    value: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Condition {
    fn parse(text: &str) -> Option<Self> {
        let ops = [
            ("<=", Cmp::Le),
            (">=", Cmp::Ge),
            ("<>", Cmp::Ne),
            ("<", Cmp::Lt),
            (">", Cmp::Gt),
            ("=", Cmp::Eq),
        ];
        let (op, rest) = ops
            .iter()
            .find_map(|(prefix, op)| text.strip_prefix(prefix).map(|r| (*op, r)))?;
        let value: f64 = rest.trim().parse().ok()?;
        Some(Self { op, value })
    }

    /// Whether every number the condition takes is negative, so that the
    /// section shows them without their sign, as Excel's `[<0]` does;
    /// `[<=100]` takes positive numbers too and keeps the sign.
    fn negative_only(self) -> bool {
        match self.op {
            Cmp::Lt => self.value <= 0.,
            Cmp::Le | Cmp::Eq => self.value < 0.,
            Cmp::Gt | Cmp::Ge | Cmp::Ne => false,
        }
    }

    /// The numbers the condition does not take.
    fn negated(self) -> Self {
        let op = match self.op {
            Cmp::Lt => Cmp::Ge,
            Cmp::Le => Cmp::Gt,
            Cmp::Gt => Cmp::Le,
            Cmp::Ge => Cmp::Lt,
            Cmp::Eq => Cmp::Ne,
            Cmp::Ne => Cmp::Eq,
        };
        Self { op, ..self }
    }

    fn matches(self, n: f64) -> bool {
        match self.op {
            Cmp::Lt => n < self.value,
            Cmp::Le => n <= self.value,
            Cmp::Gt => n > self.value,
            Cmp::Ge => n >= self.value,
            Cmp::Eq => n == self.value,
            Cmp::Ne => n != self.value,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Section {
    tokens: Vec<Token>,
    condition: Option<Condition>,
    /// `[Red]`, `[Color10]`: the colour the text draws in.
    color: Option<Color>,
    /// `[$-407]`: the language of month and day names.
    locale: Option<u32>,
    /// The calendar its dates are in: the tag's third byte, `[$-30411]`,
    /// or `B2` before the code.
    calendar: calendar::Calendar,
    /// The Gregorian calendar with English names whatever the language:
    /// the tag's third byte when it is 2.
    english_names: bool,
    /// Whether the section has a language tag, even an empty one.
    tagged: bool,
    /// The whole of its language tag, `[$-NNCCLLLL]`, when it has one
    /// with an id.
    tag: Option<u32>,
    /// `B1` or `B2` before the code: `Some(true)` for `B2`.
    prefix: Option<bool>,
    /// Whether a `[DBNum]` tag spells General numbers in full, however
    /// large, where the tag's own kind of digits leaves the largest in
    /// scientific notation.
    spells_all: bool,
    /// Whether the digits are the tag's own kind, `[$-2000000]`, and not
    /// those of a `[DBNum]` tag and a language.
    own_numerals: bool,
    /// The digits its numbers are written in when not Western ones (the
    /// tag's highest byte, `[$-2000000]`, or `[DBNum1]` with an East
    /// Asian language), and whether they are spelled out with units.
    numerals: Option<(&'static numerals::Numerals, bool)>,
}

impl Section {
    fn is_date(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Date(_)))
    }

    /// Whether the section shows a day, a month or a year, rather than
    /// only a time of day or a span of time.
    fn has_calendar_date(&self) -> bool {
        self.tokens
            .iter()
            .any(|t| matches!(t, Token::Date(part) if part.is_of_date()))
    }

    fn is_general(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::General))
    }

    /// A section that shows values as text (`@` with literals, nothing
    /// numeric).
    fn is_text(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Text))
            && !self.tokens.iter().any(|t| {
                matches!(
                    t,
                    Token::Digit(_) | Token::General | Token::Date(_) | Token::Exponent { .. }
                )
            })
    }

    /// A fraction section: a `/` between digit placeholders and no point.
    fn is_fraction(&self) -> bool {
        self.tokens.contains(&Token::Slash) && !self.tokens.contains(&Token::Point)
    }
}

/// A number as a format shows it: its text, where a `*x` fill goes (the
/// byte offset in the text and the character to repeat there), and the
/// colour a `[Red]`-style tag asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub fill: Option<(usize, char)>,
    pub color: Option<Color>,
}

/// Excel's 56-colour palette, for `[ColorN]`.
const PALETTE: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

/// The colour a `[...]` tag names, if it names one.
fn tag_color(tag: &str) -> Option<Color> {
    let rgb = match tag {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x00FF00,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "magenta" => 0xFF00FF,
        "cyan" => 0x00FFFF,
        _ => {
            let n: usize = tag.strip_prefix("color")?.parse().ok()?;
            return PALETTE.get(n.checked_sub(1)?).map(|rgb| Color::rgb(*rgb));
        }
    };
    Some(Color::rgb(rgb))
}

/// Month and day names in one language.
#[derive(Debug)]
pub struct Names {
    pub(crate) months: [&'static str; 12],
    pub(crate) months_short: [&'static str; 12],
    /// What `mmmmm` shows: the first character of the month's name.
    pub(crate) month_letters: [&'static str; 12],
    pub(crate) days: [&'static str; 7],
    pub(crate) days_short: [&'static str; 7],
    /// What `AM/PM` shows before noon and after.
    pub(crate) am_pm: [&'static str; 2],
}

pub(crate) const ENGLISH: Names = Names {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    days: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    days_short: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    month_letters: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    am_pm: ["AM", "PM"],
};

/// The names a section shows months and days by: those of its calendar
/// where the calendar has its own, else those of its language, English
/// for a language Excel does not know.
fn names_for(section: &Section) -> &'static Names {
    use calendar::Calendar;
    let language = section.locale.unwrap_or(0);
    let of = |lcid: u32| locale_names::of_language(lcid).unwrap_or(&ENGLISH);
    let primary = language & 0x3FF;
    match section.calendar {
        // The calendars Excel shows in English whatever the language,
        // but for the language whose calendar it is.
        Calendar::Japanese if primary != 0x11 => &ENGLISH,
        Calendar::Korean if primary != 0x12 => &ENGLISH,
        // The Taiwan calendar is in Chinese, but for four tags.
        Calendar::Taiwan if matches!(language, 0 | 1 | 2 | 0x14) => &ENGLISH,
        Calendar::Taiwan => of(0x404),
        Calendar::Thai => of(0x41E),
        // The Hijri calendars have names in many languages, and Latin
        // letters in the rest.
        Calendar::Hijri => locale_names::hijri(language),
        Calendar::UmAlQura => locale_names::um_al_qura(language),
        _ if section.english_names => &ENGLISH,
        _ => of(language),
    }
}

/// The largest serial a date format can show: 9999-12-31.
const MAX_DATE_SERIAL: f64 = 2_958_465.0;

/// How many format codes [`NumberFormat::new`] keeps the parsed form of.
const MAX_KNOWN_FORMATS: usize = 4096;

impl NumberFormat {
    /// The format a code stands for. A code is parsed the first time it
    /// is seen and the parsed form shared after that: a book has few
    /// codes and may put one on every cell.
    pub fn new(code: impl Into<String>) -> Self {
        static KNOWN: Mutex<Option<HashMap<String, NumberFormat>>> = Mutex::new(None);
        let code = code.into();
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let known = known.get_or_insert_with(HashMap::new);
        if let Some(format) = known.get(&code) {
            return format.clone();
        }
        let mut sections: Vec<Section> = Vec::new();
        let mut language = None;
        for part in split_sections(&code) {
            let section = parse_section(&part, language);
            language = language.or(section.tag.filter(|tag| !is_system_tag(*tag)));
            sections.push(section);
        }
        // A first section of tags alone stands for General under them:
        // `[Red]`, `[<100];0`.
        if let Some(first) = sections.first_mut()
            && first.tokens.is_empty()
            && (first.color.is_some() || first.condition.is_some())
        {
            first.tokens.push(Token::General);
        }
        let format = Self(std::sync::Arc::new(Parsed {
            code: code.clone(),
            sections,
        }));
        // Codes are not forgotten, so only so many are remembered: a
        // file made to hold a million different ones costs what it did.
        if known.len() < MAX_KNOWN_FORMATS {
            known.insert(code, format.clone());
        }
        format
    }

    pub fn general() -> Self {
        Self::new("General")
    }

    pub fn code(&self) -> &str {
        &self.0.code
    }

    pub fn is_general(&self) -> bool {
        self.0.sections.first().is_none_or(Section::is_general)
    }

    /// Whether this is General itself: the code `General`, not a format
    /// that shows a number as General does with something more, such as
    /// `[DBNum1][$-411]General` (East Asian numerals) or
    /// `General;[Red]-General`. Those are formats of their own, kept for
    /// the file even where they draw as General.
    pub fn is_plain_general(&self) -> bool {
        self.0.sections.is_empty() || self.0.code.trim().eq_ignore_ascii_case("General")
    }

    /// Whether an entry that implies the format `typed` leaves a cell in
    /// this one, as Excel does: a number, text or a formula does, and so
    /// does an entry of the same kind, `$5` over `$5.25`; a date typed
    /// over a percentage shows as a date. Only Excel's built-in formats give
    /// way, wherever the cell has its own from, and of them not those of
    /// plain numbers.
    pub fn outlasts(&self, typed: Option<&NumberFormat>) -> bool {
        #[derive(PartialEq)]
        enum Kind {
            Number,
            Percent,
            Scientific,
            Fraction,
            Date,
            Time,
            Currency,
            Accounting,
        }
        let kind = |f: &Self| {
            let code = f.code();
            match f.shows_date_and_time() {
                (true, _) => Kind::Date,
                (false, true) => Kind::Time,
                _ if f.is_percent() => Kind::Percent,
                _ if code.contains("E+") => Kind::Scientific,
                _ if code.contains("?/") => Kind::Fraction,
                _ if unquoted_currency(code).starts_with("_($*") => Kind::Accounting,
                _ if code.contains(['$', '\u{20ac}', '\u{a3}', '\u{a5}']) => Kind::Currency,
                _ => Kind::Number,
            }
        };
        const GIVES_WAY: [&str; 26] = [
            "0%",
            "0.00%",
            "0.00E+00",
            "# ?/?",
            "# ??/??",
            "m/d/yyyy",
            "d-mmm-yy",
            "d-mmm",
            "mmm-yy",
            "h:mm AM/PM",
            "h:mm:ss AM/PM",
            "h:mm",
            "h:mm:ss",
            "m/d/yyyy h:mm",
            "mm:ss",
            "mm:ss.0",
            "[h]:mm:ss",
            "##0.0E+0",
            "$#,##0_);($#,##0)",
            "$#,##0_);[Red]($#,##0)",
            "$#,##0.00_);($#,##0.00)",
            "$#,##0.00_);[Red]($#,##0.00)",
            "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
            "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)",
            "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
            "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        ];
        let Some(typed) = typed else {
            return true;
        };
        if self.is_plain_general() {
            return false;
        }
        let new = kind(typed);
        // What is typed into the Text format stays text; what Replace puts
        // there does not, and a date then shows as one.
        if self.is_text() && matches!(new, Kind::Date | Kind::Time) {
            return false;
        }
        new == Kind::Number
            || new == kind(self)
            || !GIVES_WAY.contains(&unquoted_currency(self.code()).as_str())
    }

    pub fn is_date(&self) -> bool {
        self.0.sections.first().is_some_and(Section::is_date)
    }

    /// Whether the format shows numbers as percentages.
    pub fn is_percent(&self) -> bool {
        self.0
            .sections
            .first()
            .is_some_and(|s| s.tokens.contains(&Token::Percent))
    }

    /// Whether a date format shows some part of the date, and whether it
    /// shows some part of the time.
    pub(crate) fn shows_date_and_time(&self) -> (bool, bool) {
        let Some(section) = self.0.sections.first() else {
            return (false, false);
        };
        let shows = |date: bool| {
            section.tokens.iter().any(|t| match t {
                Token::Date(part) => part.is_of_date() == date,
                _ => false,
            })
        };
        (shows(true), shows(false))
    }

    /// Whether the format shows a day, a month or a year: a date, which
    /// AutoSum does not add up, and not only a time.
    pub fn has_calendar_date(&self) -> bool {
        self.0
            .sections
            .first()
            .is_some_and(Section::has_calendar_date)
    }

    /// Whether this is the Text format (`@`), which shows a number as
    /// typed and, in other spreadsheets, on the left like text.
    pub fn is_text(&self) -> bool {
        self.0.sections.first().is_some_and(Section::is_text)
    }

    /// Whether a section of the format is for zeros alone, the third of
    /// those for numbers: `0;-0;"none"`.
    pub fn has_zero_section(&self) -> bool {
        self.0.sections.iter().filter(|s| !s.is_text()).count() >= 3
    }

    /// Formats a number for display, dates in the 1900 date system.
    pub fn format(&self, n: f64) -> String {
        self.format_in(n, DateSystem::From1900)
    }

    /// Formats a number for display, reading date serials in `system`.
    pub fn format_in(&self, n: f64, system: DateSystem) -> String {
        self.render(n, system).text
    }

    /// What the status bar shows for `n`, an average or a sum of cells,
    /// under the format of the active cell, as Excel 365 has it: times are
    /// hours that go on past a day, minutes and seconds whatever parts of
    /// a time the format has, a zero the format has no digits for is 0,
    /// and `None` is a number it shows nothing for or cannot show, a sum
    /// of dates past the calendar's end.
    pub fn summary(&self, n: f64, system: DateSystem) -> Option<String> {
        if self.is_date() && !self.has_calendar_date() {
            return (n >= 0.).then(|| Self::new("[h]:mm:ss").format_in(n, system));
        }
        // The room a format keeps for a bracket shows nowhere at the end.
        let mut text = self.format_in(n, system);
        text.truncate(text.trim_end().len());
        if n == 0. && !text.contains(|c: char| c.is_ascii_digit()) {
            return Some("0".to_owned());
        }
        (!text.is_empty() && !text.starts_with("###")).then_some(text)
    }

    /// What text shows as under the format: inside the format's text
    /// section, which is the fourth section whatever it holds (`"none"`
    /// alone shows every text as none, an empty one shows nothing) or,
    /// of fewer, the last when it has an `@`. A format without one shows
    /// text as it is. Measured in Excel 365 with TEXT and in cells.
    pub fn format_text(&self, text: &str) -> String {
        self.render_text(text)
            .map_or_else(|| text.to_owned(), |r| r.text)
    }

    /// [`Self::format_text`] with where the section's fill goes and the
    /// colour it asks for; `None` when text shows as it is.
    pub fn render_text(&self, text: &str) -> Option<Rendered> {
        let sections = &self.0.sections;
        let section = match sections.get(3) {
            Some(fourth) => fourth,
            None => sections.last().filter(|s| s.is_text())?,
        };
        if section.color.is_none() && matches!(section.tokens.as_slice(), [Token::Text]) {
            return None;
        }
        Some(Rendered {
            color: section.color,
            ..with_literals(section, text)
        })
    }

    /// Formats a number for display, with where its fill goes and the
    /// colour its section asks for.
    pub fn render(&self, n: f64, system: DateSystem) -> Rendered {
        let Some((section, value, signed)) = self.choose(n) else {
            return Rendered {
                text: "#####".to_owned(),
                fill: None,
                color: None,
            };
        };
        // A lone section with a condition that does not hold for the
        // number shows it as General, as Excel does (`[<=100]0` of
        // 45000.25 is 45000.25).
        let unconditioned = self.0.sections.iter().filter(|s| !s.is_text()).count() == 1
            && section.condition.is_some_and(|c| !c.matches(n));
        // General itself with a condition shows no other number, and a
        // section for text after it (`[>5]0;@`) leaves none either.
        if unconditioned && (section.is_general() || self.0.sections.len() > 1) {
            return Rendered {
                text: "#####".to_owned(),
                fill: None,
                color: None,
            };
        }
        let mut rendered = if unconditioned {
            Rendered {
                text: general_shown(if signed { value } else { value.abs() }),
                fill: None,
                color: None,
            }
        } else if section.is_text() {
            // A text section shows a number as typed, with nothing of the
            // section: `"ID "@` of 42 is 42.
            Rendered {
                text: general_shown(n),
                fill: None,
                color: None,
            }
        } else if section.is_general() {
            let shown = if signed { value } else { value.abs() };
            // A General section puts the sign before all it shows, its
            // quoted text too (`"n. "General` of -1 is `-n. 1`).
            let size = shown.abs();
            let (numerals, spelled) = match section.numerals {
                Some((numerals, spelled)) => (Some(numerals), spelled),
                _ => (None, false),
            };
            let text = match numerals.is_some() || section.spells_all {
                true => general_in(section, numerals, spelled, size),
                false => general_shown(size),
            };
            let mut out = with_literals(section, &text);
            if shown < 0. {
                out.text.insert(0, '-');
                if let Some((at, _)) = &mut out.fill {
                    *at += 1;
                }
            }
            out
        } else if section.is_date() {
            format_date(section, value, system)
        } else {
            let (mut out, nothing) = format_number(section, value.abs());
            let negative = signed && value < 0. && !nothing;
            if let Some((numerals, _)) = section.numerals {
                // The fill's place is counted in bytes, which the other
                // digits change.
                let at = out.fill.map_or(out.text.len(), |(at, _)| at);
                let before = numerals.write(&out.text[..at]);
                let after = numerals.write(&out.text[at..]);
                if let Some((at, _)) = &mut out.fill {
                    *at = before.len();
                }
                out.text = before + &after;
            }
            if negative {
                out.text.insert(0, '-');
                if let Some((at, _)) = &mut out.fill {
                    *at += 1;
                }
            }
            // Excel shows no number of more than 255 characters.
            if out.text.len() > MAX_NUMBER_CHARS && out.text.chars().count() > MAX_NUMBER_CHARS {
                out = Rendered {
                    text: "#####".to_owned(),
                    fill: None,
                    color: None,
                };
            }
            out
        };
        rendered.color = section.color;
        rendered
    }

    /// The number a cell stores for `n` under "Set precision as
    /// displayed": what the format shows, as a number. Decimals, percent
    /// signs, scaling commas, scientific digits and fractions round it,
    /// General keeps fifteen digits; text and date formats leave it
    /// alone, and so does a format without digit placeholders.
    ///
    /// As Excel does here, sections are taken by position whatever
    /// conditions they carry: the first for positive numbers, the second
    /// (when there is one) for negative ones, the third for zero.
    pub fn as_displayed(&self, n: f64) -> f64 {
        // Past fifteen digits there is nothing after the point to round.
        if !n.is_finite() || n == 0. || n.abs() >= 1e15 {
            return n;
        }
        let numeric: Vec<&Section> = self.0.sections.iter().filter(|s| !s.is_text()).collect();
        let section = match numeric.as_slice() {
            [] => return n,
            [_, negative, ..] if n < 0. => negative,
            [first, ..] => first,
        };
        if section.is_date() {
            return n;
        }
        if section.is_general() {
            // General shows fifteen digits at most, and those are kept.
            let shown = round_significant(n.abs(), 15);
            return if n < 0. { -shown } else { shown };
        }
        let tokens = &section.tokens;
        let digit = |t: &Token| matches!(t, Token::Digit(_));
        let Some(last) = tokens.iter().rposition(digit) else {
            return n;
        };
        let size = n.abs();
        let shown = if section.is_fraction() {
            let slash = tokens.iter().position(|t| *t == Token::Slash).unwrap_or(0);
            let num_start = (0..slash)
                .rev()
                .take_while(|&i| digit(&tokens[i]))
                .last()
                .unwrap_or(slash);
            let whole = if tokens[..num_start].iter().any(digit) {
                size.floor()
            } else {
                0.
            };
            let part = size - whole;
            let (numerator, denominator) = match tokens.get(slash + 1) {
                Some(Token::Literal(l)) if l.chars().all(|c| c.is_ascii_digit()) => {
                    let d = l.parse::<u64>().unwrap_or(1).max(1);
                    ((part * d as f64).round() as u64, d)
                }
                _ => {
                    let places = tokens[slash + 1..].iter().take_while(|t| digit(t)).count();
                    nearest_fraction(part, 10u64.pow(places.clamp(1, 9) as u32) - 1)
                }
            };
            whole + numerator as f64 / denominator.max(1) as f64
        } else {
            let exponent = tokens
                .iter()
                .position(|t| matches!(t, Token::Exponent { .. }));
            let number_end = exponent.unwrap_or(last);
            let decimals = tokens[..=number_end]
                .iter()
                .position(|t| *t == Token::Point)
                .map_or(0, |p| {
                    tokens[p + 1..=number_end]
                        .iter()
                        .filter(|t| digit(t))
                        .count()
                }) as i32;
            if exponent.is_some() {
                round_significant(size, decimals + 1)
            } else {
                let percents = tokens.iter().filter(|t| **t == Token::Percent).count() as i32;
                let commas = tokens[number_end + 1..]
                    .iter()
                    .take_while(|t| **t == Token::Comma)
                    .count() as i32;
                round_decimal(size, decimals + 2 * percents - 3 * commas)
            }
        };
        if n < 0. { -shown } else { shown }
    }

    /// The section a number shows with, the value it shows (negatives are
    /// shown without their sign by the negative section and by sections
    /// whose condition takes negative numbers only) and whether the sign
    /// still applies. `None` when no section takes the number, which Excel
    /// shows as `####`.
    fn choose(&self, n: f64) -> Option<(&Section, f64, bool)> {
        let numeric: Vec<&Section> = self.0.sections.iter().filter(|s| !s.is_text()).collect();
        if numeric.is_empty() {
            return self.0.sections.first().map(|s| (s, n, true));
        }
        fn matched(section: &Section, c: Condition, n: f64) -> (&Section, f64, bool) {
            match c.negative_only() {
                true => (section, n.abs(), false),
                false => (section, n, true),
            }
        }
        if numeric.len() == 1 {
            // One section takes every number its condition holds for; the
            // others show as General (see `render`).
            let section = numeric[0];
            return Some(match section.condition {
                Some(c)
                    if !section.is_general()
                        && (c.matches(n) || (c.op != Cmp::Eq && c.negative_only())) =>
                {
                    matched(section, c, n)
                }
                _ => (section, n, true),
            });
        }
        if numeric.iter().any(|s| s.condition.is_some()) {
            for (i, section) in numeric.iter().enumerate() {
                match section.condition {
                    Some(c) if c.matches(n) => return Some(matched(section, c, n)),
                    Some(_) => {}
                    // A section without a condition takes what the others
                    // left: the first takes no negative number, and in a
                    // list of three the second is for negatives.
                    None if i == 0 && n < 0. => {}
                    None if numeric.len() >= 3 && i == 1 => {
                        if n < 0. {
                            return Some((section, n.abs(), false));
                        }
                    }
                    // The second of two takes what the first's condition
                    // leaves, without the sign when that is negative
                    // numbers alone: `[>=0]0;0` of -5 is 5. The first
                    // being for the lowest numbers does the same:
                    // `[<-5]0;0` of -3 is 3.
                    None if i == 1 => {
                        let bare = numeric[0].condition.is_some_and(|c| {
                            c.negated().negative_only() || (c.op != Cmp::Eq && c.negative_only())
                        });
                        return Some(match bare {
                            true => (section, n.abs(), false),
                            false => (section, n, true),
                        });
                    }
                    None => return Some((section, n, true)),
                }
            }
            return None;
        }
        Some(match (numeric.len(), n) {
            (len, n) if n < 0. && len >= 2 => (numeric[1], -n, false),
            (len, n) if n == 0. && len >= 3 => (numeric[2], n, false),
            _ => (numeric[0], n, true),
        })
    }

    /// The colour the format gives a number, from a `[Red]`-style tag on
    /// the section that shows it.
    pub fn color_for(&self, n: f64) -> Option<Color> {
        self.choose(n).and_then(|(s, _, _)| s.color)
    }

    /// The same format with `delta` more (or fewer) decimal places in every
    /// numeric section, or `None` for formats without decimals to change
    /// (dates, text, General).
    pub fn with_decimals(&self, delta: i32) -> Option<Self> {
        if self.is_general()
            || self.is_date()
            || self.0.sections.first().is_some_and(Section::is_fraction)
        {
            return None;
        }
        let sections: Vec<String> = split_sections(&self.0.code)
            .iter()
            .map(|s| adjust_decimals(s, delta))
            .collect();
        Some(Self::new(sections.join(";")))
    }
}

/// `code` without the quotes and backslashes files have around the signs
/// of currency formats: `"$"#,##0_);\("$"#,##0\)` is `$#,##0_);($#,##0)`.
pub(crate) fn unquoted_currency(code: &str) -> String {
    code.replace("\"$\"", "$")
        .replace("\\(", "(")
        .replace("\\)", ")")
}

/// Splits a format code at `;` outside quotes, brackets and escapes.
fn split_sections(code: &str) -> Vec<String> {
    let mut sections = vec![String::new()];
    let mut chars = code.chars();
    let (mut quoted, mut bracketed) = (false, false);
    while let Some(c) = chars.next() {
        let current = sections.last_mut().expect("never empty");
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => bracketed = true,
            ']' if !quoted => bracketed = false,
            '\\' if !quoted => {
                current.push(c);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
                continue;
            }
            ';' if !quoted && !bracketed => {
                sections.push(String::new());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    sections
}

/// A section of a code. A format has one language: `language` is the tag
/// of an earlier section, which this one's tag then stands for too, as
/// Excel rewrites it.
fn parse_section(code: &str, language: Option<u32>) -> Section {
    let chars: Vec<char> = code.chars().collect();
    let mut section = Section::default();
    let tokens = &mut section.tokens;
    let mut i = 0;
    let lower = |c: char| c.to_ascii_lowercase();
    let run = |i: usize, c: char| chars[i..].iter().take_while(|ch| lower(**ch) == c).count();
    // The tag's third and highest bytes (its calendar and its kind of
    // digits), the number of a `[DBNum]` tag, and `B2` before the code.
    let (mut tag_calendar, mut tag_numerals, mut dbnum, mut hijri) = (0u8, 0u8, 0u8, false);
    while i < chars.len() {
        let c = chars[i];
        let starts = |word: &str| {
            let mut rest = chars[i..].iter();
            word.chars()
                .all(|w| rest.next().is_some_and(|c| lower(*c) == w))
        };
        if starts("general") {
            tokens.push(Token::General);
            i += 7;
            continue;
        }
        if starts("am/pm") {
            tokens.push(Token::Date(DatePart::AmPm));
            i += 5;
            continue;
        }
        if starts("a/p") {
            tokens.push(Token::Date(DatePart::AP));
            i += 3;
            continue;
        }
        match c {
            '"' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|c| *c == '"')
                    .map_or(chars.len(), |p| i + 1 + p);
                tokens.push(Token::Literal(chars[i + 1..end].iter().collect()));
                i = end + 1;
            }
            '\\' => {
                if let Some(next) = chars.get(i + 1) {
                    tokens.push(Token::Literal(next.to_string()));
                }
                i += 2;
            }
            '[' => {
                let end = chars[i..]
                    .iter()
                    .position(|c| *c == ']')
                    .map_or(chars.len(), |p| i + p);
                let inner: String = chars[i + 1..end].iter().collect();
                let tag = inner.to_ascii_lowercase();
                match tag.as_str() {
                    t if t.starts_with('h') && t.chars().all(|c| c == 'h') => {
                        tokens.push(Token::Date(DatePart::ElapsedHours(t.len())));
                    }
                    t if t.starts_with('m') && t.chars().all(|c| c == 'm') => {
                        tokens.push(Token::Date(DatePart::ElapsedMinutes(t.len())));
                    }
                    t if t.starts_with('s') && t.chars().all(|c| c == 's') => {
                        tokens.push(Token::Date(DatePart::ElapsedSeconds(t.len())));
                    }
                    // `[$€-407]`: a currency symbol and a language;
                    // `[$-409]` and `[$-x-sysdate]`: a language alone.
                    t if t.starts_with('$') => {
                        let (symbol, locale) =
                            inner[1..].split_once('-').unwrap_or((&inner[1..], ""));
                        if !symbol.is_empty() {
                            tokens.push(Token::Literal(symbol.to_owned()));
                        }
                        section.tagged |= symbol.is_empty() || inner.contains('-');
                        if let Some(lcid) = locale_id(locale) {
                            // The system's date and time are patterns,
                            // not languages, and stay each section's.
                            let lcid = match (language, lcid) {
                                (_, SYSTEM_LONG_DATE | SYSTEM_LONG_TIME) => lcid,
                                (Some(first), _) => first,
                                (None, _) => lcid,
                            };
                            section.tag = Some(lcid);
                            section.locale = Some(lcid & 0xFFFF);
                            tag_calendar = (lcid >> 16) as u8;
                            tag_numerals = (lcid >> 24) as u8;
                        }
                    }
                    // `[DBNum1]` to `[DBNum3]`: East Asian numerals, with
                    // a language that has them. Excel drops `[DBNum4]`.
                    t if t.starts_with("dbnum") => {
                        dbnum = t[5..].parse().unwrap_or(0);
                    }
                    t if t.starts_with(['<', '>', '=']) => {
                        section.condition = Condition::parse(t);
                    }
                    t => {
                        if let Some(color) = tag_color(t) {
                            section.color = Some(color);
                        }
                    }
                }
                i = end + 1;
            }
            '0' | '#' | '?' => {
                tokens.push(Token::Digit(c));
                i += 1;
            }
            '.' => {
                tokens.push(Token::Point);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '@' => {
                tokens.push(Token::Text);
                i += 1;
            }
            // `/` right after a digit placeholder starts a fraction's
            // denominator; elsewhere it is a date separator or literal.
            '/' if matches!(tokens.last(), Some(Token::Digit(_))) => {
                tokens.push(Token::Slash);
                i += 1;
            }
            // An exponent has a digit after its sign; `e-m-d` is a year.
            'E' | 'e'
                if matches!(chars.get(i + 1), Some('+' | '-'))
                    && matches!(chars.get(i + 2), Some('0' | '#' | '?')) =>
            {
                let always_sign = chars[i + 1] == '+';
                let places: Vec<char> = chars[i + 2..]
                    .iter()
                    .copied()
                    .take_while(|c| matches!(c, '0' | '#' | '?'))
                    .collect();
                i += 2 + places.len();
                tokens.push(Token::Exponent {
                    always_sign,
                    places,
                });
            }
            '_' => {
                // `_x` reserves the width of x: render as a space.
                tokens.push(Token::Literal(" ".into()));
                i += 2;
            }
            '*' => {
                if let Some(fill) = chars.get(i + 1) {
                    tokens.push(Token::Fill(*fill));
                }
                i += 2;
            }
            // `B1` and `B2` before the code: the Gregorian and the Hijri
            // calendar. After a language tag Excel reads them and
            // changes nothing.
            'B' | 'b' if tokens.is_empty() && matches!(chars.get(i + 1), Some('1' | '2')) => {
                hijri = chars[i + 1] == '2' && !section.tagged;
                if !section.tagged {
                    section.prefix = Some(hijri);
                }
                i += 2;
            }
            // `aaa` and `aaaa` are the day of the week, as `ddd` and
            // `dddd`.
            'a' | 'A' if run(i, 'a') >= 3 => {
                let n = run(i, 'a');
                tokens.push(Token::Date(match n {
                    3 => DatePart::DayShort,
                    _ => DatePart::DayLong,
                }));
                i += n;
            }
            c if matches!(lower(c), 'e' | 'g' | 'b') => {
                let n = run(i, lower(c));
                // Excel reads `gggg` as `ggg`, `eee` as `ee`, `b` as
                // `bb` and `bbb` as `bbbb`.
                let part = match (lower(c), n) {
                    ('e', 1) => DatePart::EraYear,
                    ('e', _) => DatePart::EraYear2,
                    ('g', _) => DatePart::Era(n.min(3) as u8),
                    ('b', 1..=2) => DatePart::Buddhist2,
                    _ => DatePart::Buddhist4,
                };
                tokens.push(Token::Date(part));
                i += n;
            }
            c if matches!(lower(c), 'y' | 'm' | 'd' | 'h' | 's') => {
                let n = run(i, lower(c));
                let part = match (lower(c), n) {
                    ('y', 1..=2) => DatePart::Year2,
                    ('y', _) => DatePart::Year4,
                    ('d', 1) => DatePart::Day,
                    ('d', 2) => DatePart::Day2,
                    ('d', 3) => DatePart::DayShort,
                    ('d', _) => DatePart::DayLong,
                    ('h', 1) => DatePart::Hour,
                    ('h', _) => DatePart::Hour2,
                    ('s', 1) => DatePart::Second,
                    ('s', _) => DatePart::Second2,
                    ('m', 1) => DatePart::Month,
                    ('m', 2) => DatePart::Month2,
                    ('m', 3) => DatePart::MonthShort,
                    ('m', 4) => DatePart::MonthLong,
                    _ => DatePart::MonthLetter,
                };
                tokens.push(Token::Date(part));
                i += n;
            }
            c => {
                tokens.push(Token::Literal(c.to_string()));
                i += 1;
            }
        }
    }
    // The digits of a fixed denominator, `# ?/16`, were read as literals
    // (its zeros, `# ?/10`, as placeholders): one literal holds them all.
    if let Some(slash) = tokens.iter().position(|t| *t == Token::Slash)
        && matches!(tokens.get(slash + 1), Some(Token::Literal(l)) if l.len() == 1 && l.chars().all(|c| c.is_ascii_digit()))
    {
        let mut k = slash + 1;
        let mut digits = String::new();
        loop {
            match tokens.get(k) {
                Some(Token::Literal(l))
                    if l.len() == 1 && l.chars().all(|c| c.is_ascii_digit()) =>
                {
                    digits.push_str(l);
                }
                Some(Token::Digit('0')) => digits.push('0'),
                _ => break,
            }
            k += 1;
        }
        tokens.splice(slash + 1..k, std::iter::once(Token::Literal(digits)));
    }
    resolve_minutes(tokens);
    let language = section.locale.unwrap_or(0);
    section.calendar = match hijri {
        true => calendar::Calendar::Hijri,
        false => calendar::Calendar::of_tag(tag_calendar, language),
    };
    section.english_names = matches!(tag_calendar, 2 | 0xD | 0x15);
    section.numerals = numerals::of_section(tag_numerals, dbnum, language);
    // Excel drops `[DBNum4]` beside a language tag and keeps it alone.
    section.spells_all = (1..=3).contains(&dbnum) || (dbnum == 4 && !section.tagged);
    section.own_numerals = tag_numerals != 0;
    if section.numerals.is_some()
        && !section.is_date()
        && !section.is_general()
        && !section.is_text()
    {
        // The digits of the number are replaced after it is laid out,
        // those of quoted text are not: they are set aside. A fraction's
        // fixed denominator, `# ?/16`, is a part of the number.
        let mut after_slash = false;
        for token in &mut section.tokens {
            if let Token::Literal(text) = token
                && !after_slash
            {
                *text = numerals::keep(text);
            }
            after_slash = *token == Token::Slash;
        }
    }
    // The system's long date and time, `[$-F800]` and `[$-F400]`, show in
    // the system's own pattern whatever the code's: Excel's
    // `[$-F800]mmm` is a whole long date, and so is `[$-F800]` alone or
    // before a number's code. zcel's system is English
    // (United States).
    let system = match section.locale {
        Some(SYSTEM_LONG_DATE) if !section.is_text() => Some("dddd, mmmm d, yyyy"),
        Some(SYSTEM_LONG_TIME) if !section.is_text() => Some("h:mm:ss AM/PM"),
        _ => None,
    };
    if let Some(pattern) = system {
        section.tokens = parse_section(pattern, None).tokens;
        section.locale = None;
    }
    section
}

/// `code` in one spelling of the several that show alike, so that two
/// codes can be compared: language tags by their ids as Excel stores
/// them (`[$€-de-DE]` is `[$€-407]`), and a backslash before a character
/// that means nothing in a code dropped, as a file writes
/// `#,##0.00\ [$€-407]` for `#,##0.00 [$€-407]`.
pub fn canonical(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::with_capacity(code.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|c| *c == '"')
                    .map_or(chars.len(), |p| i + 2 + p);
                out.extend(&chars[i..end]);
                i = end;
            }
            '\\' if chars
                .get(i + 1)
                .is_some_and(|c| " -/():$+".contains(*c) || !c.is_ascii()) =>
            {
                out.push(chars[i + 1]);
                i += 2;
            }
            '\\' | '_' | '*' => {
                // The character after is taken as it is.
                out.extend(&chars[i..(i + 2).min(chars.len())]);
                i += 2;
            }
            '[' if chars.get(i + 1) == Some(&'$') => {
                let end = chars[i..]
                    .iter()
                    .position(|c| *c == ']')
                    .map_or(chars.len(), |p| i + p);
                let inner: String = chars[i + 2..end].iter().collect();
                match inner
                    .split_once('-')
                    .and_then(|(s, tag)| Some((s, locale_id(tag)?)))
                {
                    Some((symbol, lcid)) => out.push_str(&format!("[${symbol}-{lcid:X}]")),
                    None => out.push_str(&format!("[${inner}]")),
                }
                i = end + 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Whether a tag is the system's long date or time, and no language.
fn is_system_tag(tag: u32) -> bool {
    matches!(tag, SYSTEM_LONG_DATE | SYSTEM_LONG_TIME)
}

/// The language tags of the system's long date and time.
const SYSTEM_LONG_DATE: u32 = 0xF800;
const SYSTEM_LONG_TIME: u32 = 0xF400;

/// The language of a `[$€-407]` tag: hex digits, as Excel stores it, or
/// the name its Format Cells shows (`de-DE`, `x-sysdate`), for those zcel
/// knows.
fn locale_id(tag: &str) -> Option<u32> {
    // A name first: `de` and `fa` are languages, not the numbers 0xDE
    // and 0xFA.
    LOCALE_NAMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(tag))
        .map(|(_, lcid)| *lcid)
        // Excel keeps 1 and 2 for `ar` and `bg`, which as numbers are
        // the euro's tags and no languages: the languages' own ids
        // stand for the names here.
        .or_else(|| locale_names::id_of_name(tag).map(|id| if id <= 2 { id | 0x400 } else { id }))
        .or_else(|| u32::from_str_radix(tag, 16).ok())
}

/// The names Excel has beside those of languages, and their ids.
const LOCALE_NAMES: [(&str, u32); 4] = [
    ("x-euro1", 0x1),
    ("x-euro2", 0x2),
    ("x-sysdate", SYSTEM_LONG_DATE),
    ("x-systime", SYSTEM_LONG_TIME),
];

/// `m` and `mm` mean minutes right before seconds, and after hours or
/// seconds that have no minutes yet, whatever else stands between:
/// `h d m` ends in minutes and `h:mm:ss m` in the month.
fn resolve_minutes(tokens: &mut [Token]) {
    use DatePart::*;
    // Whether hours or seconds wait for their minutes, and whether the
    // seconds to come have theirs.
    let (mut awaited, mut given) = (false, false);
    // The month just before, which seconds make minutes.
    let mut before: Option<usize> = None;
    for i in 0..tokens.len() {
        let Token::Date(part) = tokens[i] else {
            continue;
        };
        let minutes = |part| match part {
            Month => Token::Date(Minute),
            _ => Token::Date(Minute2),
        };
        let month = before.take();
        match part {
            Hour | Hour2 | ElapsedHours(_) => (awaited, given) = (true, false),
            Month | Month2 if awaited => {
                tokens[i] = minutes(part);
                (awaited, given) = (false, true);
            }
            Month | Month2 => before = Some(i),
            Second | Second2 => match month {
                Some(at) => {
                    let Token::Date(part) = tokens[at] else {
                        continue;
                    };
                    tokens[at] = minutes(part);
                    (awaited, given) = (false, true);
                }
                None => awaited |= !given,
            },
            _ => {}
        }
    }
}

/// A number as a General section shows it under a `[DBNum]` tag or in
/// other digits. In `numerals` it is written digit for digit, or, where
/// they have units (`spelled`), the whole part with units and the rest
/// digit for digit. Under a `[DBNum]` tag (`all`) a number is never in
/// scientific notation: its fifteen digits are written in full, which
/// Excel does with Western digits too.
fn general_in(
    section: &Section,
    numerals: Option<&numerals::Numerals>,
    spelled: bool,
    n: f64,
) -> String {
    let all = section.spells_all;
    let write = |text: &str| numerals.map_or_else(|| text.to_owned(), |n| n.write(text));
    let plain = || write(&general_shown(n));
    // A number too long to write out is in Western digits, unless the
    // digits are the tag's own kind.
    let too_long = || match section.own_numerals {
        true => plain(),
        false => general_shown(n),
    };
    if !n.is_finite() || !(all || spelled) {
        return plain();
    }
    let size = n.abs();
    let (whole, fraction) = if all {
        if size == 0. {
            ("0".to_owned(), String::new())
        } else {
            let Some((digits, exponent)) = decimal_digits(size) else {
                return plain();
            };
            if exponent.unsigned_abs() as usize > MAX_SPELLED_DIGITS {
                return too_long();
            }
            let digits: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
            if exponent < 0 {
                let zeros = "0".repeat((-exponent - 1) as usize);
                ("0".to_owned(), zeros + &digits)
            } else {
                let whole_len = exponent as usize + 1;
                match digits.len() > whole_len {
                    true => (
                        digits[..whole_len].to_owned(),
                        digits[whole_len..].to_owned(),
                    ),
                    false => (
                        digits.clone() + &"0".repeat(whole_len - digits.len()),
                        String::new(),
                    ),
                }
            }
        }
    } else {
        // Without the tag the number is as General shows it, and one it
        // shows with an exponent is not spelled.
        let shown = general_shown(size);
        if shown.contains('E') {
            return plain();
        }
        match shown.split_once('.') {
            Some((whole, fraction)) => (whole.to_owned(), fraction.to_owned()),
            None => (shown, String::new()),
        }
    };
    let fraction = fraction.trim_end_matches('0');
    if whole.len() + fraction.len() > MAX_SPELLED_DIGITS {
        return too_long();
    }
    let mut out = String::from(if n < 0. { "-" } else { "" });
    match numerals {
        Some(numerals) if spelled => out.push_str(&numerals.spell(&whole)),
        _ => out.push_str(&write(&whole)),
    }
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(&write(fraction));
    }
    out
}

/// The longest text a number section shows.
const MAX_NUMBER_CHARS: usize = 255;

/// The most digits of a number `[DBNum1]General` still writes out: 1E+254
/// is written in full and 1E+255 is not.
const MAX_SPELLED_DIGITS: usize = 255;

/// Literal tokens of a General or text section wrapped around `text`.
fn with_literals(section: &Section, text: &str) -> Rendered {
    let mut out = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    for token in &section.tokens {
        match token {
            Token::General | Token::Text => out.text.push_str(text),
            Token::Literal(s) => out.text.push_str(s),
            Token::Fill(c) => {
                out.fill.get_or_insert((out.text.len(), *c));
            }
            _ => {}
        }
    }
    out
}

/// The digit placeholders of `tokens[range]`.
fn placeholders(tokens: &[Token], range: std::ops::Range<usize>) -> Vec<char> {
    tokens[range]
        .iter()
        .filter_map(|t| match t {
            Token::Digit(c) => Some(*c),
            _ => None,
        })
        .collect()
}

/// The digits of a whole number laid over its placeholders from the
/// right, as a block: leading placeholders without a digit show `0` for
/// `0`, a space for `?`, nothing for `#`; digits beyond the placeholders
/// come first. Zero is a digit only to `0`.
fn lay_integer(digits: &str, placeholders: &[char], grouping: bool) -> String {
    let digits = match digits == "0" && !placeholders.contains(&'0') {
        true => "",
        false => digits,
    };
    let missing = placeholders.len().saturating_sub(digits.len());
    let pad = blanks(&placeholders[..missing]);
    if !grouping {
        return pad + digits;
    }
    // The zeros before the digits are grouped with them: `0,000` of 5 is
    // `0,005`.
    let zeros = pad.trim_start_matches(' ');
    pad[..pad.len() - zeros.len()].to_owned() + &group_thousands(&format!("{zeros}{digits}"))
}

/// What placeholders without a digit show.
fn blanks(placeholders: &[char]) -> String {
    placeholders
        .iter()
        .filter_map(|p| match p {
            '0' => Some('0'),
            '?' => Some(' '),
            _ => None,
        })
        .collect()
}

/// The digits of a whole number over placeholders with literals between
/// them (`000-00-0000`), one placeholder at a time from the right, the
/// first taking the digits that are left.
fn deal_digits(digits: &str, placeholders: &[char]) -> Vec<String> {
    let mut rest = match digits == "0" && !placeholders.contains(&'0') {
        true => "",
        false => digits,
    };
    let mut out: Vec<String> = Vec::with_capacity(placeholders.len());
    for (k, p) in placeholders.iter().enumerate().rev() {
        let at = match k {
            0 => 0,
            _ => rest.len().saturating_sub(1),
        };
        let taken = &rest[at..];
        out.push(match taken {
            "" => blanks(&[*p]),
            digits => digits.to_owned(),
        });
        rest = &rest[..at];
    }
    out.reverse();
    out
}

/// A fraction's denominator over its placeholders: zeros go before the
/// digits when a `0` comes first; after a `?` what the placeholders left
/// over show comes behind them, so that `??` of 2 is `2 ` and, as in
/// Excel, `?0` of 2 is `20`.
fn lay_denominator(digits: &str, placeholders: &[char]) -> String {
    let missing = placeholders.len().saturating_sub(digits.len());
    match placeholders.first() {
        _ if missing == 0 => digits.to_owned(),
        Some('0') => "0".repeat(missing) + digits,
        Some('?') => digits.to_owned() + &blanks(&placeholders[digits.len()..]),
        _ => lay_denominator(digits, &placeholders[1..]),
    }
}

/// The fraction for `x` (in `[0, 1)`) with a denominator no larger than
/// `max`: the last convergent of its continued fraction that fits, which
/// is how Excel chooses (it takes no semiconvergents: 7.0625 with `?/?`
/// shows `7`, not `7 1/9`).
fn nearest_fraction(x: f64, max: u64) -> (u64, u64) {
    let (mut h0, mut h1, mut k0, mut k1) = (0u64, 1u64, 1u64, 0u64);
    let (mut best_n, mut best_d) = (0u64, 1u64);
    let mut rest = x;
    for _ in 0..64 {
        let a = rest.floor();
        if a >= u64::MAX as f64 {
            break;
        }
        let a = a as u64;
        let (Some(h2), Some(k2)) = (
            a.checked_mul(h1).and_then(|v| v.checked_add(h0)),
            a.checked_mul(k1).and_then(|v| v.checked_add(k0)),
        ) else {
            break;
        };
        if k2 > max {
            break;
        }
        (h0, h1, k0, k1) = (h1, h2, k1, k2);
        (best_n, best_d) = (h1, k1);
        let frac = rest - a as f64;
        if frac < 1e-12 {
            break;
        }
        rest = 1. / frac;
    }
    (best_n, best_d)
}

/// The largest numerator Excel shows of a fraction without a whole part.
const MAX_NUMERATOR: u64 = i32::MAX as u64;

/// A number in a fraction section, `# ?/?`, `# ??/16` or `?/?`, and
/// whether it shows as nothing, which has no sign.
fn format_fraction(section: &Section, value: f64) -> (Rendered, bool) {
    let tokens = &section.tokens;
    let slash = tokens
        .iter()
        .position(|t| *t == Token::Slash)
        .expect("a fraction has a slash");
    let is_digit = |t: &Token| matches!(t, Token::Digit(_));
    // The numerator is the digit run right before the slash; integer
    // placeholders come before that run.
    let num_start = (0..slash)
        .rev()
        .take_while(|&i| is_digit(&tokens[i]))
        .last()
        .unwrap_or(slash);
    let num_places = placeholders(tokens, num_start..slash);
    let int_places = placeholders(tokens, 0..num_start);
    let (den_places, fixed, den_end) = match tokens.get(slash + 1) {
        Some(Token::Literal(l)) if l.chars().all(|c| c.is_ascii_digit()) => {
            (Vec::new(), l.parse::<u64>().ok(), slash + 2)
        }
        _ => {
            let end = (slash + 1..tokens.len())
                .take_while(|&i| is_digit(&tokens[i]))
                .last()
                .map_or(slash + 1, |i| i + 1);
            (placeholders(tokens, slash + 1..end), None, end)
        }
    };
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    let value = match percents {
        0 => value,
        _ => value * 100f64.powi(percents as i32),
    };
    let int_first = tokens[..num_start].iter().position(is_digit);
    let (mut whole, part) = match int_first {
        Some(_) => (Some(value.floor()), value.fract()),
        None => (None, value),
    };
    let (mut numerator, denominator) = match fixed {
        Some(d) if d > 0 => ((part * d as f64).round() as u64, d),
        _ => {
            let max = 10u64.pow(den_places.len().clamp(1, 9) as u32) - 1;
            nearest_fraction(part, max)
        }
    };
    let mut out = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    if whole.is_none()
        && fixed.is_none()
        && (numerator > MAX_NUMERATOR || value > MAX_NUMERATOR as f64)
    {
        out.text = "#####".to_owned();
        return (out, true);
    }
    if let Some(w) = &mut whole
        && numerator == denominator
        && numerator > 0
    {
        // The part rounded up to a whole one.
        numerator = 0;
        *w += 1.;
    }
    // A fraction of nothing beside a whole number is left out, unless its
    // numerator has a `0`: `0 0/0` of 2 is `2 0/1`.
    let show_fraction = whole.is_none() || numerator > 0 || num_places.contains(&'0');
    // The whole number, `None` where it is not shown: zero beside a
    // fraction.
    let shown_whole = whole.filter(|w| {
        let beside_zero =
            show_fraction && num_places.first() == Some(&'0') && !int_places.contains(&'?');
        *w > 0. || (numerator == 0 && !beside_zero)
    });
    let grouping = int_first.is_some_and(|i| tokens[i..num_start].contains(&Token::Comma));
    let interleaved = int_first.is_some_and(|first| {
        let last = tokens[..num_start].iter().rposition(is_digit);
        tokens[first..last.unwrap_or(first)]
            .iter()
            .any(|t| matches!(t, Token::Literal(_) | Token::Fill(_)))
    });
    let mut wholes = match shown_whole {
        // Excel writes this zero in Western digits whatever the
        // section's are.
        Some(0.) if section.numerals.is_some() && !show_fraction => {
            vec![numerals::kept('0').to_string()]
        }
        Some(w) => {
            let digits = format!("{w:.0}");
            if interleaved {
                deal_digits(&digits, &int_places)
            } else {
                // A zero shows here to a `#` too.
                let missing = int_places.len().saturating_sub(digits.len());
                let zeros = match int_places.contains(&'0') {
                    true => lay_integer(&digits, &int_places, grouping),
                    false => {
                        let digits = match grouping {
                            true => group_thousands(&digits),
                            false => digits,
                        };
                        blanks(&int_places[..missing]) + &digits
                    }
                };
                vec![zeros]
            }
        }
        None if interleaved => int_places.iter().map(|p| blanks(&[*p])).collect(),
        None if int_places.contains(&'0') && grouping => {
            vec![lay_integer("0", &int_places, true)]
        }
        None => vec![blanks(&int_places)],
    }
    .into_iter();
    // Without a digit before it the space between the two is blank, or
    // left out where no `?` asks for room.
    let bare = shown_whole.is_none() && !int_places.contains(&'0');
    let roomy = int_places.contains(&'?') || num_places.first() == Some(&'?');
    let den_text = match fixed {
        Some(d) => d.to_string(),
        None => lay_denominator(&denominator.to_string(), &den_places),
    };
    let num_text = {
        let digits = numerator.to_string();
        let missing = num_places.len().saturating_sub(digits.len());
        blanks(&num_places[..missing]) + &digits
    };
    let fraction = format!("{num_text}/{den_text}");
    // One left out is blank, as wide as it would be, when there is a `?`.
    let blank = !show_fraction;
    let any_room = [&int_places, &num_places, &den_places]
        .iter()
        .any(|places| places.contains(&'?'));
    let between = int_first.map_or(num_start..num_start, |_| {
        let last = tokens[..num_start].iter().rposition(is_digit);
        last.map_or(num_start, |i| i + 1)..num_start
    });
    for (i, token) in tokens.iter().enumerate() {
        if i == num_start {
            match blank {
                false => out.text.push_str(&fraction),
                true if any_room => {
                    out.text.push_str(&" ".repeat(fraction.chars().count()));
                }
                true => {}
            }
        }
        if (num_start..den_end).contains(&i) {
            continue;
        }
        match token {
            Token::Digit(_) => out.text.push_str(&wholes.next().unwrap_or_default()),
            Token::Fill(c) => {
                out.fill.get_or_insert((out.text.len(), *c));
            }
            t if between.contains(&i) && (blank || bare) => {
                let mut text = String::new();
                push_literal(&mut text, t);
                let kept = if blank { any_room } else { roomy };
                if kept {
                    out.text.push_str(&" ".repeat(text.chars().count()));
                }
            }
            t => push_literal(&mut out.text, t),
        }
    }
    (out, whole.is_none() && numerator == 0)
}

/// A positive number in a section of digits, and whether it shows as
/// nothing but zeros, which have no sign; a section without digits shows
/// the sign of every number.
fn format_number(section: &Section, value: f64) -> (Rendered, bool) {
    if section.is_fraction() {
        return format_fraction(section, value);
    }
    // A fraction after decimals, `0.0 ?/?`, is dropped, as Excel drops it.
    let trimmed;
    let section = match section.tokens.iter().position(|t| *t == Token::Slash) {
        Some(slash) => {
            let num_start = (0..slash)
                .rev()
                .take_while(|&i| matches!(section.tokens[i], Token::Digit(_)))
                .last()
                .unwrap_or(slash);
            let cut = match num_start.checked_sub(1).map(|i| &section.tokens[i]) {
                Some(Token::Literal(l)) if l.trim().is_empty() => num_start - 1,
                _ => num_start,
            };
            let den_end = (slash + 1..section.tokens.len())
                .take_while(|&i| matches!(section.tokens[i], Token::Digit(_) | Token::Literal(_)))
                .last()
                .map_or(slash + 1, |i| i + 1);
            let mut tokens = section.tokens[..cut].to_vec();
            tokens.extend_from_slice(&section.tokens[den_end.min(section.tokens.len())..]);
            trimmed = Section {
                tokens,
                ..section.clone()
            };
            &trimmed
        }
        None => section,
    };
    let tokens = &section.tokens;
    let exponent = tokens
        .iter()
        .position(|t| matches!(t, Token::Exponent { .. }));
    // The number is what stands between its first placeholder or point
    // and its last, before the exponent.
    let before = &tokens[..exponent.unwrap_or(tokens.len())];
    let in_number = |t: &Token| matches!(t, Token::Digit(_) | Token::Point);
    let first = before.iter().position(in_number);
    let last = before.iter().rposition(in_number);
    let mut out = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    let Some((first, last)) = first.zip(last) else {
        // No digits: just the literals (and percent signs).
        for token in tokens {
            match token {
                Token::Fill(c) => {
                    out.fill.get_or_insert((out.text.len(), *c));
                }
                t => push_literal(&mut out.text, t),
            }
        }
        return (out, false);
    };
    let point = tokens[first..=last]
        .iter()
        .position(|t| *t == Token::Point)
        .map(|p| first + p);
    // The integer part ends at the point.
    let int_end = point.unwrap_or(last + 1);
    let int_digits = placeholders(tokens, first..int_end);
    let frac_digits = placeholders(tokens, int_end..last + 1);
    // A comma between integer placeholders groups thousands; commas right
    // after the last placeholder, of the decimals (`0.0,,"M"`) or before
    // the point (`0,.0`), divide by 1000 each.
    let int_last = tokens[first..int_end]
        .iter()
        .rposition(|t| matches!(t, Token::Digit(_)))
        .map_or(first, |p| first + p);
    let grouping = tokens[first..int_last].contains(&Token::Comma);
    let is_comma = |t: &&Token| **t == Token::Comma;
    let scale_commas = tokens[last + 1..].iter().take_while(is_comma).count()
        + match int_digits.is_empty() || point.is_none() {
            true => 0,
            false => tokens[int_last..int_end].iter().filter(is_comma).count(),
        };
    // A percent sign beside an exponent is only a sign.
    let percents = match exponent {
        Some(_) => 0,
        None => tokens.iter().filter(|t| **t == Token::Percent).count(),
    };
    let value = value * 100f64.powi(percents as i32) / 1000f64.powi(scale_commas as i32);

    let decimals = frac_digits.len();
    let (mantissa, exp_text) = match exponent.map(|i| &tokens[i]) {
        Some(Token::Exponent {
            always_sign,
            places,
        }) => {
            // Engineering notation: with n integer placeholders the
            // exponent is a multiple of n. With none the number starts
            // after the point: `.00E+0` of 5 is `.50E+1`.
            let int_places = int_digits.len().max(1) as i32;
            let ahead = i32::from(int_digits.is_empty());
            let mut exp = if value == 0. {
                0
            } else {
                let e = value.abs().log10().floor() as i32 + ahead;
                e - e.rem_euclid(int_places)
            };
            let mut mantissa = value / 10f64.powi(exp);
            // Rounding can carry the mantissa up a digit (9.999 -> 10.00).
            let rounded = round_to(mantissa, decimals);
            if rounded >= 10f64.powi(int_places - ahead) {
                mantissa /= 10f64.powi(int_places);
                exp += int_places;
            }
            let sign = match (exp < 0, always_sign) {
                (true, _) => "-",
                (false, true) => "+",
                (false, false) => "",
            };
            let digits = exp.abs().to_string();
            let missing = places.len().saturating_sub(digits.len());
            let pad = blanks(&places[..missing]);
            (mantissa, Some(format!("E{sign}{pad}{digits}")))
        }
        _ => (value, None),
    };

    let fixed = match mantissa.abs() >= 1e15 {
        // A number has fifteen digits; the rest are zeros.
        true => {
            let (digits, power) = decimal_digits(mantissa.abs()).unwrap_or_default();
            let digits: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
            let zeros = (power.max(0) as usize + 1).saturating_sub(digits.len());
            format!("{digits}{}.{}", "0".repeat(zeros), "0".repeat(decimals))
        }
        false => format!("{:.*}", decimals, round_to(mantissa, decimals)),
    };
    let nothing = !fixed.chars().any(|c| c.is_ascii_digit() && c != '0');
    let (int_part, frac_part) = fixed.split_once('.').unwrap_or((&fixed, ""));
    // Zero in scientific notation fills every integer placeholder.
    let zeros;
    let (int_part, int_digits) = match exponent.is_some() && value == 0. {
        true => {
            zeros = vec!['0'; int_digits.len()];
            ("0", &zeros)
        }
        false => (int_part, &int_digits),
    };

    // Fraction: trailing zeros on `#` placeholders are left out and those
    // on `?` placeholders are spaces.
    let mut frac: Vec<Option<char>> = frac_part.chars().map(Some).collect();
    for (digit, placeholder) in frac.iter_mut().zip(&frac_digits).rev() {
        if *digit != Some('0') {
            break;
        }
        match placeholder {
            '#' => *digit = None,
            '?' => *digit = Some(' '),
            _ => break,
        }
    }
    let mut frac = frac.into_iter();

    // Literals between integer placeholders (`000-00-0000`) take the
    // digits one placeholder at a time; otherwise the integer is one
    // block at the first placeholder, or before the point when there is
    // none.
    let interleaved = tokens[first..int_last]
        .iter()
        .any(|t| matches!(t, Token::Literal(_) | Token::Fill(_)));
    let mut wholes = match interleaved {
        true => deal_digits(int_part, int_digits),
        false => vec![lay_integer(int_part, int_digits, grouping)],
    }
    .into_iter();

    for (i, token) in tokens.iter().enumerate() {
        let of_number = (first..=last).contains(&i);
        match token {
            Token::Fill(c) => {
                out.fill.get_or_insert((out.text.len(), *c));
            }
            Token::Digit(_) if of_number && i < int_end => {
                out.text.push_str(&wholes.next().unwrap_or_default());
            }
            Token::Digit(_) if of_number => out.text.extend(frac.next().flatten()),
            // The point always shows: `#.#` of 0 is `.`, as in Excel, and
            // so do the points after it.
            Token::Point if of_number => {
                if point == Some(i) {
                    out.text.extend(wholes.by_ref());
                }
                out.text.push('.');
            }
            Token::Exponent { .. } if Some(i) == exponent => {
                out.text.push_str(exp_text.as_deref().unwrap_or_default());
            }
            t => push_literal(&mut out.text, t),
        }
    }
    (out, nothing)
}

fn push_literal(out: &mut String, token: &Token) {
    match token {
        Token::Literal(s) => out.push_str(s),
        Token::Percent => out.push('%'),
        _ => {}
    }
}

/// The fifteen significant digits of a positive number and the power of
/// ten of the first.
fn decimal_digits(n: f64) -> Option<(Vec<u8>, i32)> {
    let text = format!("{n:.14e}");
    let (mantissa, exponent) = text.split_once('e')?;
    let digits = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    Some((digits, exponent.parse().ok()?))
}

/// A positive number rounded to `digits` significant digits, halves away
/// from zero, as its fifteen digits read.
fn round_significant(n: f64, digits: i32) -> f64 {
    let Some((mut all, mut exponent)) = decimal_digits(n) else {
        return n;
    };
    if digits > all.len() as i32 {
        return n;
    }
    if digits == all.len() as i32 {
        // The fifteen digits themselves.
        return format!("{n:.14e}").parse().unwrap_or(n);
    }
    if digits < 0 {
        return 0.;
    }
    let keep = digits as usize;
    let up = all[keep] >= 5;
    all.truncate(keep);
    if up {
        let mut i = keep;
        loop {
            if i == 0 {
                all.insert(0, 1);
                exponent += 1;
                break;
            }
            i -= 1;
            if all[i] == 9 {
                all[i] = 0;
            } else {
                all[i] += 1;
                break;
            }
        }
    }
    if all.iter().all(|d| *d == 0) {
        return 0.;
    }
    let text: String = all.iter().map(|d| char::from(b'0' + d)).collect();
    // The digits as a whole number times a power of ten.
    format!("{text}e{}", exponent - (all.len() as i32 - 1))
        .parse()
        .unwrap_or(n)
}

/// A positive number rounded to `decimals` places after the point (before
/// it when negative), halves away from zero, as its fifteen digits read.
fn round_decimal(n: f64, decimals: i32) -> f64 {
    match decimal_digits(n) {
        Some((_, exponent)) => round_significant(n, exponent + 1 + decimals),
        None => n,
    }
}

fn round_to(n: f64, decimals: usize) -> f64 {
    let scale = 10f64.powi(decimals as i32);
    // Trim to 15 significant digits first so 1.005 rounds like people expect.
    let trimmed: f64 = format!("{:.14e}", n * scale).parse().unwrap_or(n * scale);
    trimmed.round() / scale
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Changes the number of decimal places in one section's code.
fn adjust_decimals(code: &str, delta: i32) -> String {
    let chars: Vec<char> = code.chars().collect();
    let in_literal = literal_mask(&chars);
    let digit_at = |i: usize| !in_literal[i] && matches!(chars[i], '0' | '#' | '?');
    let Some(last) = (0..chars.len()).rev().find(|&i| {
        digit_at(i)
            && !(i >= 2 && matches!(chars[i - 1], '+' | '-') && matches!(chars[i - 2], 'E' | 'e'))
    }) else {
        return code.to_owned();
    };
    // Exponent digits come after the mantissa; find the mantissa's end.
    let mantissa_end = (0..chars.len())
        .find(|&i| {
            !in_literal[i]
                && matches!(chars[i], 'E' | 'e')
                && matches!(chars.get(i + 1), Some('+' | '-'))
        })
        .map_or(last, |e| {
            (0..e).rev().find(|&i| digit_at(i)).unwrap_or(last)
        });
    let point = (0..=mantissa_end)
        .rev()
        .find(|&i| !in_literal[i] && chars[i] == '.');
    let mut out: Vec<char> = chars.clone();
    if delta > 0 {
        let insert: Vec<char> = std::iter::repeat_n('0', delta as usize).collect();
        let at = mantissa_end + 1;
        if point.is_none() {
            out.splice(at..at, std::iter::once('.').chain(insert));
        } else {
            out.splice(at..at, insert);
        }
    } else if let Some(p) = point {
        let decimals = mantissa_end - p;
        let remove = (delta.unsigned_abs() as usize).min(decimals);
        let start = mantissa_end + 1 - remove;
        // Drop the point too once no decimals remain.
        let start = if remove == decimals { p } else { start };
        out.drain(start..=mantissa_end);
    }
    out.into_iter().collect()
}

/// Which characters sit inside quotes or after a backslash.
fn literal_mask(chars: &[char]) -> Vec<bool> {
    let mut mask = vec![false; chars.len()];
    let (mut quoted, mut i) = (false, 0);
    while i < chars.len() {
        match chars[i] {
            '"' => {
                quoted = !quoted;
                mask[i] = true;
            }
            '\\' if !quoted => {
                mask[i] = true;
                if i + 1 < chars.len() {
                    mask[i + 1] = true;
                }
                i += 1;
            }
            _ => mask[i] = quoted,
        }
        i += 1;
    }
    mask
}

// ---- Dates ---------------------------------------------------------------

/// Which day a workbook's date serials count from. Serial 1 is 1900-01-01
/// in the 1900 system, which most files use, and 1904-01-02 in the 1904
/// system, which Excel for Mac used by default for years. Serials in the
/// two systems differ by 1462 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DateSystem {
    #[default]
    From1900,
    From1904,
}

impl DateSystem {
    /// Days to add to a serial in this system to get the 1900 serial.
    pub const fn offset(self) -> f64 {
        match self {
            Self::From1900 => 0.,
            Self::From1904 => 1462.,
        }
    }

    /// A serial in this system as a 1900-system serial, which the date
    /// arithmetic here works in.
    pub fn to_1900(self, serial: f64) -> f64 {
        serial + self.offset()
    }

    /// A 1900-system serial as a serial in this system.
    pub fn from_1900(self, serial: f64) -> f64 {
        serial - self.offset()
    }
}

/// A calendar date and time of day split out of a serial number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// The local date and time now, for entering today's date or the time.
pub fn local_now() -> DateTime {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now().naive_local();
    DateTime {
        year: i64::from(now.year()),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
    }
}

/// Days from 1970-01-01 to a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date `z` days after 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 1899-12-30 as days from 1970-01-01: serial 0 for dates after the
/// fictional 1900-02-29.
const SERIAL_EPOCH: i64 = -25_569;

/// The serial number of a date. Months and days outside their usual range
/// roll over, as in `DATE(2026, 13, 1)` = 2027-01-01.
pub fn date_serial(year: i64, month: i64, day: i64) -> f64 {
    let months = year * 12 + month - 1;
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
    let first = days_from_civil(y, m, 1) - SERIAL_EPOCH;
    // Months before March 1900 start one serial lower, so that the days
    // counted on from them run through the fake leap day: both
    // `DATE(1900, 2, 29)` and `DATE(1900, 1, 60)` are 60, as in Excel.
    let first = if first < 61 { first - 1 } else { first };
    (first + day - 1) as f64
}

/// Whether there is such a day in the years dates have. The 29th of
/// February 1900 counts, as it does in Excel.
pub(crate) fn is_date_of(year: i64, month: i64, day: i64) -> bool {
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let days = date_serial(year, month + 1, 1) - date_serial(year, month, 1);
    day as f64 <= days
}

/// Splits a serial into date and time, or `None` outside 1900..=9999.
pub fn serial_to_datetime(serial: f64) -> Option<DateTime> {
    if !(0. ..MAX_DATE_SERIAL + 1.).contains(&serial) {
        return None;
    }
    // Round to the nearest second, carrying into the next day.
    Some(datetime_of_seconds((serial * 86_400.).round() as i64))
}

/// The date and time so many seconds after serial 0.
fn datetime_of_seconds(total_seconds: i64) -> DateTime {
    let (days, secs) = (
        total_seconds.div_euclid(86_400),
        total_seconds.rem_euclid(86_400),
    );
    let (year, month, day) = match days {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        d if d < 60 => civil_from_days(d + SERIAL_EPOCH + 1),
        d => civil_from_days(d + SERIAL_EPOCH),
    };
    DateTime {
        year,
        month,
        day,
        hour: (secs / 3600) as u32,
        minute: (secs / 60 % 60) as u32,
        second: (secs % 60) as u32,
    }
}

/// The day of the week of a serial, `0` for Sunday.
pub(crate) fn weekday(serial: f64) -> usize {
    // Serial 1 (1900-01-01) is shown as a Sunday, matching existing files.
    (serial.floor() as i64 - 1).rem_euclid(7) as usize
}

/// A span of time alone, `[h]`, `[mm]" min"` or `[s]`: any number shows
/// in it, negative ones and those past the last date too. `None` for a
/// section with anything more of a date or time.
fn format_span(section: &Section, serial: f64) -> Option<Rendered> {
    let mut parts = section.tokens.iter().filter_map(|t| match t {
        Token::Date(part) => Some(*part),
        _ => None,
    });
    let (unit, width) = match (parts.next()?, parts.next()) {
        (DatePart::ElapsedHours(w), None) => (3600., w),
        (DatePart::ElapsedMinutes(w), None) => (60., w),
        (DatePart::ElapsedSeconds(w), None) => (1., w),
        _ => return None,
    };
    let plain = |t: &Token| matches!(t, Token::Date(_) | Token::Literal(_) | Token::Fill(_));
    if !section.tokens.iter().all(plain) {
        return None;
    }
    let count = ((serial.abs() * 86_400.).round() / unit).floor();
    let mut out = Rendered {
        text: String::from(if serial < 0. { "-" } else { "" }),
        fill: None,
        color: None,
    };
    for token in &section.tokens {
        match token {
            Token::Literal(s) => out.text.push_str(s),
            Token::Fill(c) => {
                out.fill.get_or_insert((out.text.len(), *c));
            }
            _ => out.text.push_str(&in_span_digits(section, count, width)),
        }
    }
    Some(out)
}

/// A whole number of hours, minutes or seconds in the section's digits,
/// spelled out whole where they are.
fn in_span_digits(section: &Section, count: f64, width: usize) -> String {
    let text = format!("{count:0width$.0}");
    match section.numerals {
        Some((numerals, true)) if !text.starts_with('0') => numerals.spell(&text),
        Some((numerals, _)) => numerals.write(&text),
        None => text,
    }
}

/// Formats a date serial in `system`. Elapsed times (`[h]`) are spans, so
/// they read the serial as it is.
fn format_date(section: &Section, serial: f64, system: DateSystem) -> Rendered {
    let mut rendered = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    if let Some(span) = format_span(section, serial) {
        return span;
    }
    // Counted from 1904, a number below zero shows as the date it would be
    // above it, with a sign.
    if serial < 0. && system == DateSystem::From1904 {
        let mut shown = format_date(section, -serial, system);
        if shown.text == "#####" {
            return shown;
        }
        shown.text.insert(0, '-');
        if let Some((at, _)) = &mut shown.fill {
            *at += 1;
        }
        return shown;
    }
    let serial_1900 = system.to_1900(serial);
    // `.0`: tenths of a second, usually after the seconds (`ss.0`). The
    // time is rounded to that many places rather than to whole seconds.
    // Excel has three at most.
    let tokens = &section.tokens;
    let frac_at = tokens
        .windows(2)
        .position(|pair| matches!(pair, [Token::Point, Token::Digit('0')]));
    let frac_digits = frac_at.map_or(0, |i| {
        tokens[i + 1..]
            .iter()
            .take(3)
            .take_while(|t| matches!(t, Token::Digit('0')))
            .count()
    });
    let scale = 10f64.powi(frac_digits as i32);
    let units = (serial_1900 * 86_400. * scale).round();
    if serial_1900 < 0. || units >= (MAX_DATE_SERIAL + 1.) * 86_400. * scale || units.is_nan() {
        rendered.text = "#####".to_owned();
        return rendered;
    }
    let seconds = (units / scale).floor();
    let dt = datetime_of_seconds(seconds as i64);
    // The day the time falls in once rounded.
    let day = (seconds / 86_400.).floor();
    let fraction = match frac_digits {
        0 => String::new(),
        _ => {
            let text = format!(".{:0frac_digits$}", (units - seconds * scale) as u64);
            match section.numerals {
                Some((numerals, _)) => numerals.write(&text),
                None => text,
            }
        }
    };
    // Spans count the whole seconds of the serial itself.
    let elapsed = seconds - system.offset() * 86_400.;
    use calendar::Calendar;
    let names = names_for(section);
    let language = section.locale.unwrap_or(0);
    // The marks of morning and afternoon are the language's whatever the
    // calendar, and with a language `A/P` shows them too.
    let marks = match language {
        0 => ENGLISH.am_pm,
        _ => locale_names::of_language(language).map_or(ENGLISH.am_pm, |n| n.am_pm),
    };
    // The date in the section's calendar. The day that never was, the
    // 29th of February 1900, has no date in another calendar.
    let (year, month, day_of_month) = match section.calendar {
        Calendar::Hijri | Calendar::UmAlQura => {
            let whole = day as i64;
            if whole == 60 {
                rendered.text = "#####".to_owned();
                return rendered;
            }
            // Day 0 is given the date of day 1.
            let real = if whole < 60 { whole.max(1) + 1 } else { whole } + SERIAL_EPOCH;
            match section.calendar {
                Calendar::UmAlQura => calendar::um_al_qura(real),
                _ => calendar::hijri(real),
            }
        }
        Calendar::Korean => (dt.year + 2333, dt.month, dt.day),
        Calendar::Thai => (dt.year + 543, dt.month, dt.day),
        _ => (dt.year, dt.month, dt.day),
    };
    let era = section
        .calendar
        .has_eras()
        .then(|| calendar::japanese_era(dt.year, dt.month, dt.day));
    // The year `e` shows where there is no era: the calendar's own for
    // the Hijri calendar, else the Gregorian one.
    let plain_year = match section.calendar.is_hijri() {
        true => year,
        false => dt.year,
    };
    // The year `bbbb` shows: the calendar's, 543 years on (the Buddhist
    // era) in a section without a language tag.
    let buddhist = match section.calendar {
        Calendar::Hijri | Calendar::UmAlQura | Calendar::Thai => year,
        _ => dt.year,
    } + if section.tagged { 0 } else { 543 };
    // A part of the date in the section's digits; a span of time is
    // spelled out whole where the digits are.
    let part = |text: String| match section.numerals {
        Some((numerals, true)) => numerals.date_part(&text),
        Some((numerals, false)) => numerals.write(&text),
        None => text,
    };
    let twelve_hour = section
        .tokens
        .iter()
        .any(|t| matches!(t, Token::Date(DatePart::AmPm | DatePart::AP)));
    let hour = if twelve_hour {
        match dt.hour % 12 {
            0 => 12,
            h => h,
        }
    } else {
        dt.hour
    };
    let out = &mut rendered.text;
    for (i, token) in tokens.iter().enumerate() {
        if let Some(at) = frac_at
            && (at..=at + frac_digits).contains(&i)
        {
            if i == at {
                out.push_str(&fraction);
            }
            continue;
        }
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Fill(c) => {
                rendered.fill.get_or_insert((out.len(), *c));
            }
            Token::Date(date_part) => {
                let at = month as usize - 1;
                let half = usize::from(dt.hour >= 12);
                let text = match date_part {
                    DatePart::Year2 => part(match (section.calendar, era) {
                        (Calendar::Japanese, Some((y, _))) => format!("{y:02}"),
                        (Calendar::Taiwan, _) => format!("{year:04}"),
                        _ => format!("{:02}", year.rem_euclid(100)),
                    }),
                    DatePart::Year4 => part(match (section.calendar, era) {
                        (Calendar::Japanese, Some((y, _))) => format!("{y:02}"),
                        _ => format!("{year:04}"),
                    }),
                    DatePart::EraYear => part(match era {
                        Some((y, _)) => y.to_string(),
                        None => format!("{plain_year:04}"),
                    }),
                    DatePart::EraYear2 => part(match era {
                        Some((y, _)) => format!("{y:02}"),
                        None => format!("{plain_year:04}"),
                    }),
                    DatePart::Era(width) => match era {
                        Some((_, names)) => names[usize::from(*width).clamp(1, 3) - 1].to_owned(),
                        None => String::new(),
                    },
                    // Of a year of five digits Excel shows the third
                    // and fourth.
                    DatePart::Buddhist2 if buddhist >= 10_000 => {
                        part(format!("{:02}", (buddhist / 10).rem_euclid(100)))
                    }
                    DatePart::Buddhist2 => part(format!("{:02}", buddhist.rem_euclid(100))),
                    DatePart::Buddhist4 => part(format!("{buddhist:04}")),
                    DatePart::Month => part(month.to_string()),
                    DatePart::Month2 => part(format!("{month:02}")),
                    // After `B2` only the month in full is in the
                    // tag's language.
                    DatePart::MonthShort if section.prefix == Some(true) => {
                        locale_names::hijri(0).months_short[at].to_owned()
                    }
                    DatePart::MonthLetter if section.prefix == Some(true) => {
                        locale_names::hijri(0).month_letters[at].to_owned()
                    }
                    DatePart::MonthShort => names.months_short[at].to_owned(),
                    DatePart::MonthLong => names.months[at].to_owned(),
                    // After `B1` Excel shows the month's name in full.
                    DatePart::MonthLetter if section.prefix == Some(false) => {
                        names.months[at].to_owned()
                    }
                    DatePart::MonthLetter => names.month_letters[at].to_owned(),
                    DatePart::Day => part(day_of_month.to_string()),
                    DatePart::Day2 => part(format!("{day_of_month:02}")),
                    // After `B2` Excel takes the day's name by the number
                    // of the month: Sunday in the first, Saturday from
                    // the seventh on.
                    DatePart::DayShort | DatePart::DayLong if section.prefix == Some(true) => {
                        locale_names::hijri(0).days[at.min(6)].to_owned()
                    }
                    DatePart::DayShort => names.days_short[weekday(day)].to_owned(),
                    DatePart::DayLong => names.days[weekday(day)].to_owned(),
                    DatePart::Hour => part(hour.to_string()),
                    DatePart::Hour2 => part(format!("{hour:02}")),
                    DatePart::Minute => part(dt.minute.to_string()),
                    DatePart::Minute2 => part(format!("{:02}", dt.minute)),
                    DatePart::Second => part(dt.second.to_string()),
                    DatePart::Second2 => part(format!("{:02}", dt.second)),
                    DatePart::ElapsedHours(w) => {
                        in_span_digits(section, (elapsed / 3600.).floor(), *w)
                    }
                    DatePart::ElapsedMinutes(w) => {
                        in_span_digits(section, (elapsed / 60.).floor(), *w)
                    }
                    DatePart::ElapsedSeconds(w) => in_span_digits(section, elapsed, *w),
                    DatePart::AmPm => marks[half].to_owned(),
                    // `[$-1]` and `[$-2]` are no languages (the euro's tags).
                    DatePart::AP if language > 2 => marks[half].to_owned(),
                    DatePart::AP => if half == 0 { "A" } else { "P" }.to_owned(),
                };
                out.push_str(&text);
            }
            Token::Digit(c) => out.push(*c),
            Token::Point => out.push('.'),
            Token::Comma => out.push(','),
            Token::Percent => out.push('%'),
            Token::Slash => out.push('/'),
            _ => {}
        }
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_bar_shows_numbers_as_excels_does() {
        // Averages and sums read off the status bar of Excel 365.
        let shown = |code: &str, n: f64| {
            let text = NumberFormat::new(code).summary(n, DateSystem::From1900);
            text.unwrap_or_default()
        };
        for (code, n, text) in [
            ("$#,##0.00", 103.75, "$103.75"),
            ("m/d/yyyy", 135_011., "8/23/2269"),
            ("m/d/yyyy h:mm", 45_004.166_666_666_6, "3/19/2023 4:00"),
            ("General", 1_000_003. / 3., "333334.3333"),
            ("General", 123_456_789_015., "1.23457E+11"),
            ("0.00%", 0.655, "65.50%"),
            (
                "_($* #,##0.00_);[Red]_($* (#,##0.00);_($* \"-\"??_);_(@_)",
                -13.,
                " $(13.00)",
            ),
            ("h:mm", 2.15, "51:36:00"),
            ("h:mm AM/PM", 2.15 / 3., "17:12:00"),
            ("mm:ss", 2.15, "51:36:00"),
            ("h:mm", -1.25, ""),
            ("# ?/?", 3.75, "3 3/4"),
            ("0.00E+00", 528., "5.28E+02"),
            ("@", 18., "18"),
            ("m/d/yyyy", 5_915_997., ""),
            ("0\" units\"", 19., "19 units"),
            (";;;", 19., ""),
            ("0.00;-0.00;\"zero\"", 0., "0"),
            ("[>100][Red]0.0;[<=100]\"low \"0", 101., "101.0"),
            ("[>100]0.0;[<-100]0", 2., ""),
            ("0*-", 2., "2"),
            ("0", -0.2 / 3., "0"),
            ("[<1]h:mm;m/d/yyyy", 0.25, "6:00:00"),
            ("#", 0.1, ""),
            (
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
                0.,
                "0",
            ),
            ("#,##0,\"k\"", 2500., "3k"),
            ("0.00;[Red]0.00", -2., "2.00"),
            ("0;\"neg\"", -2., "neg"),
            ("[$€-2] #,##0.00", 2., "€ 2.00"),
            ("General\" pcs\"", 2., "2 pcs"),
            ("??0.0??", 2.5, "  2.5"),
            ("0;-0;;@", 0., "0"),
            ("yyyy", 135_003., "2269"),
            ("#,##0.00_ ;[Red]\\-#,##0.00\\ ", -2., "-2.00"),
        ] {
            assert_eq!(shown(code, n), text, "{code} of {n}");
        }
    }

    fn f(code: &str, n: f64) -> String {
        NumberFormat::new(code).format(n)
    }

    #[test]
    fn text_format_shows_numbers_as_typed() {
        // As Excel 365 for Windows shows them.
        assert_eq!(f("@", 1234.567), "1234.567");
        assert_eq!(f("@", -1234.567), "-1234.567");
        assert_eq!(f("@", 0.), "0");
        assert_eq!(f("\"ID \"@", 42.), "42");
        assert!(NumberFormat::new("@").is_text());
        assert!(NumberFormat::new("\"ID \"@").is_text());
        assert!(
            !NumberFormat::new("0;-0;0;@").is_text(),
            "a text section alone is not"
        );
        assert!(!NumberFormat::new("General").is_text());
    }

    #[test]
    fn text_shows_inside_the_text_section() {
        let t = |code: &str, text: &str| NumberFormat::new(code).format_text(text);
        // As Excel 365 gives them (TEXT and a cell agree).
        assert_eq!(t("@", "abc"), "abc");
        assert_eq!(t("\"ID \"@", "abc"), "ID abc");
        assert_eq!(t("\"ID \"@", ""), "ID ");
        assert_eq!(t("@@", "abc"), "abcabc");
        assert_eq!(t("@ \"and\" @", " a b "), " a b  and  a b ");
        assert_eq!(t("_(@_)", "abc"), " abc ");
        assert_eq!(t("[Red]@", "abc"), "abc");
        assert_eq!(t("@*-", "abc"), "abc", "a fill is the cell's to draw");
        // The fourth section is the text's, with an @ or without.
        assert_eq!(t("0;-0;0;\"t: \"@", "abc"), "t: abc");
        assert_eq!(t("0;0;0;[Blue]\"<\"@\">\"", "abc"), "<abc>");
        assert_eq!(t("0;-0;0;\"none\"", "abc"), "none");
        assert_eq!(t("0;-0;0;", "abc"), "");
        assert_eq!(t(";;;", "abc"), "");
        let accounting = "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)";
        assert_eq!(t(accounting, "abc"), " abc ");
        // Of fewer sections the last is the text's when it has an @.
        assert_eq!(t("0;@", "abc"), "abc");
        assert_eq!(t("0;-0;\"<\"@", "abc"), "<abc");
        assert_eq!(t("[>5]0;@", "abc"), "abc");
        // No text section: the text as it is.
        for code in [
            "General", "0.00", "0;-0", "0;-0;", ";;", "\"a\"", "0 \"u\"", "yyyy",
        ] {
            assert_eq!(t(code, " a b "), " a b ", "{code}");
        }
    }

    #[test]
    fn a_text_section_has_a_colour_and_a_fill() {
        let render = |code: &str| NumberFormat::new(code).render_text("abc");
        let red = render("0;0;0;[Red]\"<\"@*.").unwrap();
        assert_eq!((red.text.as_str(), red.fill), ("<abc", Some((4, '.'))));
        assert_eq!(red.color, Some(Color::rgb(0xFF0000)));
        // Nothing to add to the text.
        for code in ["@", "General", "0.00", "0;0;0;@"] {
            assert_eq!(render(code), None, "{code}");
        }
    }

    #[test]
    fn a_very_long_code_is_read_in_no_time() {
        // Was quadratic: minutes for a code of this length.
        let code = "\\a".repeat(100_000);
        let shown = NumberFormat::new(code).format_text("abc");
        assert_eq!(shown, "abc");
    }

    #[test]
    fn fractions_of_a_second() {
        // Excel: 1234.567 is 13:36:28.8, not :29.0.
        assert_eq!(f("mm:ss.0", 1234.567), "36:28.8");
        assert_eq!(f("mm:ss", 1234.567), "36:29");
        assert_eq!(f("mm:ss.0", 0.), "00:00.0");
        assert_eq!(f("mm:ss.0", 45000.6), "24:00.0");
        assert_eq!(f("h:mm:ss.00", 45000.6), "14:24:00.00");
        assert_eq!(f("s.000", 0.5 + 1.2346 / 86_400.), "1.235");
        // Rounding the fraction up carries into the seconds.
        assert_eq!(f("ss.0", 59.96 / 86_400.), "00.0");
    }

    #[test]
    fn numeric_formats() {
        for (code, n, want) in [
            ("General", 0.1 + 0.2, "0.3"),
            ("0", 2.5, "3"),
            ("0.00", 1.23456, "1.23"),
            ("0.00", -0.001, "0.00"),
            ("#,##0", 1234567.0, "1,234,567"),
            ("#,##0.00", -1234.5, "-1,234.50"),
            ("$#,##0.00", 1234.5, "$1,234.50"),
            ("$#,##0.00;($#,##0.00)", -5.0, "($5.00)"),
            ("0;-0;\"zero\"", 0.0, "zero"),
            ("0%", 0.125, "13%"),
            ("0.0%", 0.125, "12.5%"),
            ("#.##", 0.5, ".5"),
            ("0.0#", 2.0, "2.0"),
            ("0.0#", 2.25, "2.25"),
            ("0.00E+00", 12345.0, "1.23E+04"),
            ("0.00E+00", 0.00012, "1.20E-04"),
            ("0.0E+0", 9.99, "1.0E+1"),
            ("#,##0,\"K\"", 12_345.0, "12K"),
            ("[Red]0.0", 1.25, "1.3"),
            ("[$€-407]#,##0.00", 2.0, "€2.00"),
            ("0 \"units\"", 3.0, "3 units"),
            ("\\(0\\)", 7.0, "(7)"),
            ("00000", 42.0, "00042"),
        ] {
            assert_eq!(f(code, n), want, "{code} with {n}");
        }
    }

    /// How Excel 16.114 shows these (checked with the oracle).
    #[test]
    fn fractions() {
        for (code, n, want) in [
            ("# ?/?", 0.5, " 1/2"),
            ("# ?/?", 0., "0    "),
            ("# ?/?", -0.333, "- 1/3"),
            ("# ?/?", 2.5, "2 1/2"),
            ("# ?/?", 1234.5678, "1234 4/7"),
            ("# ?/?", 0.0001, "0    "),
            ("# ?/?", 1. / 3., " 1/3"),
            ("# ?/?", 0.75, " 3/4"),
            ("# ?/?", 5., "5    "),
            ("# ?/?", 2.0001, "2    "),
            ("# ?/?", 0.99, "1    "),
            ("# ?/?", 7.0625, "7    "),
            ("# ?/?", 10000000.5, "10000000 1/2"),
            ("# ?/?", -0.5, "- 1/2"),
            ("# ?/?", -2., "-2    "),
            ("# ??/??", 0.5, "  1/2 "),
            ("# ??/??", 1. / 3., "  1/3 "),
            ("# ??/??", 2.5, "2  1/2 "),
            ("# ??/??", 0.0001, "0      "),
            ("# ??/??", 1234.5678, "1234 46/81"),
            ("# ??/??", 0.123456, " 10/81"),
            ("# ???/???", 1. / 3., "   1/3  "),
            ("# ???/???", 0.123456, "  10/81 "),
            ("# ???/???", std::f64::consts::PI, "3  16/113"),
            ("# ??/???", 0.1234, " 106/859"),
            ("# ?/2", 0.3, " 1/2"),
            ("# ?/2", 0.75, "1    "),
            ("# ?/2", 1.25, "1 1/2"),
            ("# ?/4", 2.1, "2    "),
            ("# ?/8", 0.3, " 2/8"),
            ("# ?/16", 0.3, " 5/16"),
            ("# ?/16", 1.03, "1     "),
            ("# ?/10", 0.33, " 3/10"),
            ("# ?/100", 0.333, " 33/100"),
            ("# ?/100", 1.996, "2      "),
            ("?/?", 0.5, "1/2"),
            ("?/?", 2.5, "5/2"),
            ("?/?", 0., "0/1"),
            ("?/?", 3., "3/1"),
            ("??/??", 0.5, " 1/2 "),
            ("??/??", 0., " 0/1 "),
            ("0 ?/?", 0.5, "0 1/2"),
            ("0 ?/?", 0., "0    "),
            ("0 0/0", 2.5, "2 1/2"),
            ("# #/#", 2.5, "2 1/2"),
            ("#\"x\"?/?", 2.5, "2x1/2"),
            ("0\" \"?/?", 2., "2    "),
            ("#\" \"?/?", 0., "0    "),
            ("-# ?/?", 2.5, "-2 1/2"),
            ("# ?/?\" x\"", 2.5, "2 1/2 x"),
            ("# ?/?;[Red]-# ?/?", -2.5, "-2 1/2"),
        ] {
            assert_eq!(f(code, n), want, "{code} with {n}");
        }
    }

    /// How Excel 16.114 shows these (checked with the oracle).
    #[test]
    fn conditions_literals_padding_and_engineering() {
        for (code, n, want) in [
            ("[>100]\"big\";[<0]\"neg\";0.0", 150., "big"),
            ("[>100]\"big\";[<0]\"neg\";0.0", -3., "neg"),
            ("[>100]\"big\";[<0]\"neg\";0.0", 50., "50.0"),
            ("[>100]\"big\";[<0]\"neg\";0.0", 100., "100.0"),
            ("[>5]0;0;0", -2., "2"),
            ("[<0]0", -3., "3"),
            ("[>5]0;-0", -2., "--2"),
            ("[>5]0;-0", 3., "-3"),
            ("[>5]0;0", -2., "-2"),
            ("[Red][<0]0;0", -3., "3"),
            ("[<0]0;[>10]0", 5., "#####"),
            ("[<0]0;[>10]0", 20., "20"),
            ("[>5]0", -3., "-3"),
            (
                "[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0",
                1500000.,
                "1.5M",
            ),
            ("[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", 2500., "2.5K"),
            ("[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", 5., "5"),
            ("[Red]0;[Blue]-0;[Green]0", -1., "-1"),
            ("0;;", -5., ""),
            (";;;", 5., ""),
            ("\"a\";\"b\";\"c\";\"d\"", 0., "c"),
            ("???.???", 1.5, "  1.5  "),
            ("???.???", 12.345, " 12.345"),
            ("???.???", 0.5, "   .5  "),
            ("???.???", 1234.56789, "1234.568"),
            ("?.?", 0.5, " .5"),
            ("?.?", 5., "5. "),
            ("?.?", 0., " . "),
            ("0.?", 5., "5. "),
            ("##.##", 0., "."),
            ("#.#", 12., "12."),
            ("0.#", 0., "0."),
            ("#", 0.6, "1"),
            ("#", 0.4, ""),
            ("0\"abc\"0", 12., "1abc2"),
            ("0\"abc\"0", 5., "0abc5"),
            ("0\"abc\"0", 123., "12abc3"),
            ("0\\.0", 12., "1.2"),
            ("0\\.0", 5., "0.5"),
            ("000-00-0000", 123456789., "123-45-6789"),
            ("(###) ###-####", 5551234567., "(555) 123-4567"),
            ("##0.0E+0", 1234567., "1.2E+6"),
            ("##0.0E+0", 0.00012345, "123.5E-6"),
            ("##0.0E+0", 12.5, "12.5E+0"),
            ("##0.0E+0", 123456., "123.5E+3"),
            ("##0.0E+0", 0., "000.0E+0"),
            ("##0.0E+0", -1234567., "-1.2E+6"),
            ("##0.0E+0", 999999., "1.0E+6"),
            ("0.00E+00", 999.999, "1.00E+03"),
            // No decimals: the exponent still shows.
            ("0E+00", 1005., "1E+03"),
            ("0E+0", 0.00012, "1E-4"),
            ("##0E+0", 1234567., "1E+6"),
            ("0.00E+00", 1e-10, "1.00E-10"),
            ("0.00E+00", 0., "0.00E+00"),
            ("0.0E+0 \"x\"", 12345., "1.2E+4 x"),
            ("0.0,,\"M\"", 1234567., "1.2M"),
            ("#,##0,", 1234567., "1,235"),
            ("#,,", 1234567., "1"),
            ("0,0", 1234567., "1,234,567"),
            ("#,##0.00_);(#,##0.00)", -1234.5, "(1,234.50)"),
            ("#,##0.00_);(#,##0.00)", 1234.5, "1,234.50 "),
            ("#,##0.00_);(#,##0.00);\"-\"_)", 0., "- "),
            ("_(0_)", 1.5, " 2 "),
            ("0.0?", 1.2, "1.2 "),
            ("0.0#%", 0.1234, "12.34%"),
            ("General\"x\"", 1.5, "1.5x"),
            ("\"Q\"0", 3., "Q3"),
            ("[Red]General", 1.5, "1.5"),
            ("0", 1e20, "100000000000000000000"),
            ("0", -0.4, "0"),
            ("0.0", 0.15, "0.2"),
            ("0.0 ?/?", 2.5, "2.5"),
        ] {
            assert_eq!(f(code, n), want, "{code} with {n}");
        }
        // The fill character and its place, and the section colour.
        let r = NumberFormat::new("* 0").render(5., DateSystem::From1900);
        assert_eq!((r.text.as_str(), r.fill), ("5", Some((0, ' '))));
        let r = NumberFormat::new("0*-").render(5., DateSystem::From1900);
        assert_eq!((r.text.as_str(), r.fill), ("5", Some((1, '-'))));
        let r = NumberFormat::new("_($* #,##0.00_);_($* (#,##0.00)")
            .render(-1234.5, DateSystem::From1900);
        assert_eq!((r.text.as_str(), r.fill), (" $(1,234.50)", Some((2, ' '))));
        let red = NumberFormat::new("[Red]0;[Blue]-0;[Green]0");
        assert_eq!(red.color_for(1.), Some(Color::rgb(0xFF0000)));
        assert_eq!(red.color_for(-1.), Some(Color::rgb(0x0000FF)));
        assert_eq!(red.color_for(0.), Some(Color::rgb(0x00FF00)));
        assert_eq!(
            NumberFormat::new("[Color10]0").color_for(1.),
            Some(Color::rgb(0x008000))
        );
        assert_eq!(NumberFormat::new("0.00").color_for(1.), None);
    }

    /// The codes Excel's Format Cells writes, as Excel 365 for Windows
    /// shows numbers in them (its `Range.Text`, read over COM): the
    /// language tags as Excel stores them and as its dialog names them,
    /// the system's long date and time, and the phone number's condition.
    #[test]
    fn canonical_codes_spell_tags_by_id_and_drop_needless_backslashes() {
        assert_eq!(canonical("#,##0.00\\ [$€-de-DE]"), "#,##0.00 [$€-407]");
        assert_eq!(canonical("[$-en-US]d\\-mmm\\-yy;@"), "[$-409]d-mmm-yy;@");
        assert_eq!(canonical("[$-x-sysdate]dddd"), "[$-F800]dddd");
        assert_eq!(canonical("[$€-x-euro2] 0"), "[$€-2] 0");
        assert_eq!(canonical("[$-40c]0"), "[$-40C]0");
        // What a backslash, a quote, `_` or `*` takes stays as it is.
        assert_eq!(canonical(r#"0\0"\ "_\*\"#), r#"0\0"\ "_\*\"#);
        assert_eq!(canonical("[$₿] 0"), "[$₿] 0");
    }

    #[test]
    fn the_codes_of_excels_format_cells_show_as_in_excel() {
        let cases = [
            ("#,##0.00 [$\u{20ac}-407]", 1234.5, "1,234.50 \u{20ac}"),
            ("#,##0.00 [$\u{20ac}-de-DE]", -1234.5, "-1,234.50 \u{20ac}"),
            ("[$\u{20ac}-2] #,##0.00", 1234.5, "\u{20ac} 1,234.50"),
            ("[$\u{20ac}-x-euro2] #,##0.00", 1234.5, "\u{20ac} 1,234.50"),
            (
                "[$\u{a3}-809]#,##0.00;-[$\u{a3}-809]#,##0.00",
                -1234.5,
                "-\u{a3}1,234.50",
            ),
            (
                "[$\u{a5}-804]#,##0.00;[$\u{a5}-804]-#,##0.00",
                -1234.5,
                "\u{a5}-1,234.50",
            ),
            ("[$-409]d-mmm-yy;@", 45000.5625, "15-Mar-23"),
            ("[$-en-US]mmmm d, yyyy;@", 45000.5625, "March 15, 2023"),
            (
                "[$-F800]dddd, mmmm dd, yyyy",
                44930.25,
                "Wednesday, January 4, 2023",
            ),
            ("[$-F800]mmm", 0., "Saturday, January 0, 1900"),
            (
                "[$-x-sysdate]dddd, mmmm dd, yyyy",
                0.,
                "Saturday, January 0, 1900",
            ),
            ("[$-F400]h:mm", 0.25, "6:00:00 AM"),
            ("[$-x-systime]h:mm:ss AM/PM", 45000.5625, "1:30:00 PM"),
            ("[<=9999999]###-####;(###) ###-####", 5551234., "555-1234"),
            (
                "[<=9999999]###-####;(###) ###-####",
                2065551234.,
                "(206) 555-1234",
            ),
            ("[<=9999999]###-####;(###) ###-####", -1234.5, "--1235"),
            ("[<=9999999]###-####;(###) ###-####", 0., "-"),
            ("###-####", 45000.25, "4-5000"),
            ("0.E+00", 1234.5, "1.E+03"),
            // A condition drops the sign only where it takes negative
            // numbers alone; a lone condition that does not hold shows
            // the number as General.
            ("[<0]0;0", -5., "5"),
            ("[<=100]0;0", -5., "-5"),
            ("[>100]0;0", -5., "-5"),
            ("[>=0]0;0", -5., "5"),
            ("[<-10]0;[<0]0;0", -50., "50"),
            ("0;[<-10]0;0", -5., "-5"),
            ("0;[<-10]0;0", -50., "50"),
            ("[<=100]0", 45000.25, "45000.25"),
            ("[<0]\"neg \"0;[>0]\"pos \"0;\"zero\"", -5., "neg 5"),
        ];
        for (code, n, shown) in cases {
            assert_eq!(
                NumberFormat::new(code).format_in(n, DateSystem::default()),
                shown,
                "{code} of {n}"
            );
        }
    }

    /// Month and day names in the language a `[$-LCID]` tag asks for, and
    /// elapsed times padded to their placeholders, as Excel 16.114 shows
    /// them.
    #[test]
    fn locales_and_elapsed_times() {
        for (code, n, want) in [
            ("[$-409]mmmm d, yyyy", 45000., "March 15, 2023"),
            ("[$-407]dddd", 45000., "Mittwoch"),
            ("[$-407]mmm", 45000., "Mrz"),
            ("[$-407]ddd", 45000., "Mi"),
            ("[$-40C]mmmm", 45000., "mars"),
            ("[$-40C]ddd", 45000., "mer."),
            ("[$-410]mmmm", 45000., "marzo"),
            ("[$-410]dddd", 45000., "mercoledì"),
            ("[$-C0A]dddd", 45000., "miércoles"),
            ("[$-413]mmm", 45000., "mrt"),
            ("[$-413]dddd", 45000., "woensdag"),
            ("[$-416]mmmm", 45000., "março"),
            ("[$-416]dddd", 45000., "quarta-feira"),
            ("[$-419]mmmm", 45000., "Март"),
            ("[$-411]mmmm", 45000., "3月"),
            ("[$-41D]dddd", 45000., "onsdag"),
            ("[$-415]mmmm", 45000., "marzec"),
            ("[$-415]dddd", 45000., "środa"),
            ("[$-407]mmmmm", 45000., "M"),
            ("[$€-407]#,##0.00", 1234.5, "€1,234.50"),
            (
                "[$-x-sysdate]dddd, mmmm dd, yyyy",
                45000.,
                "Wednesday, March 15, 2023",
            ),
            (
                "[$-F800]dddd, mmmm dd, yyyy",
                45000.,
                "Wednesday, March 15, 2023",
            ),
            ("[$-F400]h:mm:ss AM/PM", 0.75, "6:00:00 PM"),
            ("mmmm d, yyyy", 45000., "March 15, 2023"),
            ("dddd", 45000., "Wednesday"),
            ("ddd", 45000., "Wed"),
            ("[h]:mm", 1.5, "36:00"),
            ("[hh]:mm", 0.5, "12:00"),
            ("[mm]:ss", 0.0007, "01:00"),
            ("[mm]:ss", 0.5, "720:00"),
            ("[ss]", 0.001, "86"),
            ("[h]", 10.5, "252"),
            ("h \"h\" m \"m\"", 0.75, "18 h 0 m"),
            ("dd/mm/yyyy", 45000., "15/03/2023"),
            ("m/d/yyyy h:mm", 45000.75, "3/15/2023 18:00"),
            ("h:mm:ss.000", 0.123456789, "2:57:46.667"),
            ("h:mm:ss A/P", 0.75, "6:00:00 P"),
            ("yyyy-mm-dd", -1., "#####"),
        ] {
            assert_eq!(f(code, n), want, "{code} with {n}");
        }
    }

    #[test]
    fn the_1904_date_system_shifts_serials_by_1462_days() {
        let f = |code: &str, n: f64| NumberFormat::new(code).format_in(n, DateSystem::From1904);
        assert_eq!(f("yyyy-mm-dd", 0.), "1904-01-01");
        assert_eq!(f("yyyy-mm-dd", 44871.), "2026-11-07");
        assert_eq!(f("dddd d mmmm yyyy", 44871.), "Saturday 7 November 2026");
        assert_eq!(f("h:mm", 0.5), "12:00");
        assert_eq!(f("[h]:mm", 1.5), "36:00", "elapsed times are spans");
    }

    #[test]
    fn dates_and_times() {
        // 2026-11-07 is serial 46333.
        assert_eq!(date_serial(2026, 11, 7), 46333.0);
        for (code, serial, want) in [
            ("yyyy-mm-dd", 46333.0, "2026-11-07"),
            ("m/d/yyyy", 46333.0, "11/7/2026"),
            ("d mmm yy", 46333.0, "7 Nov 26"),
            ("dddd, mmmm d", 46333.0, "Saturday, November 7"),
            ("h:mm", 0.5 + 1.0 / 1440.0, "12:01"),
            ("h:mm AM/PM", 0.75, "6:00 PM"),
            ("hh:mm:ss", 0.25 + 30.0 / 86_400.0, "06:00:30"),
            ("yyyy-mm-dd hh:mm", 46_333.999_999_9, "2026-11-08 00:00"),
            ("[h]:mm", 1.5, "36:00"),
            ("mm:ss", 90.0 / 86_400.0, "01:30"),
            ("yyyy-mm-dd", 1.0, "1900-01-01"),
            ("yyyy-mm-dd", 59.0, "1900-02-28"),
            ("yyyy-mm-dd", 60.0, "1900-02-29"),
            ("yyyy-mm-dd", 61.0, "1900-03-01"),
            ("yyyy-mm-dd", -1.0, "#####"),
        ] {
            assert_eq!(f(code, serial), want, "{code} with {serial}");
        }
        assert_eq!(date_serial(1900, 1, 1), 1.0);
        assert_eq!(date_serial(1900, 3, 1), 61.0);
        assert_eq!(date_serial(2026, 13, 1), date_serial(2027, 1, 1));
        assert_eq!(date_serial(2026, 3, 0), date_serial(2026, 2, 28));
    }

    #[test]
    fn changing_decimals() {
        let d = |code: &str, delta| {
            NumberFormat::new(code)
                .with_decimals(delta)
                .map(|f| f.code().to_owned())
        };
        assert_eq!(d("0", 1).as_deref(), Some("0.0"));
        assert_eq!(d("#,##0.00", 1).as_deref(), Some("#,##0.000"));
        assert_eq!(d("#,##0.00", -2).as_deref(), Some("#,##0"));
        assert_eq!(d("0.0%", -1).as_deref(), Some("0%"));
        assert_eq!(
            d("$#,##0.00;($#,##0.00)", 1).as_deref(),
            Some("$#,##0.000;($#,##0.000)")
        );
        assert_eq!(d("0.00E+00", -1).as_deref(), Some("0.0E+00"));
        assert_eq!(d("0 \"0.0\"", 1).as_deref(), Some("0.0 \"0.0\""));
        assert_eq!(d("yyyy-mm-dd", 1), None);
        assert_eq!(d("General", 1), None);
    }
}
