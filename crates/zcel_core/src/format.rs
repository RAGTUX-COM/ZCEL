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

use crate::style::Color;
use crate::value::format_general;

/// A parsed number format. A clone shares the parsed form, so giving
/// every cell of a column its format costs a pointer apiece.
#[derive(Clone)]
pub struct NumberFormat(std::sync::Arc<Parsed>);

/// What a [`NumberFormat`] holds: its code and the sections it parses to.
struct Parsed {
    code: String,
    sections: Vec<Section>,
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
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Literal(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+` / `E-` followed by this many exponent digits.
    Exponent {
        always_sign: bool,
        digits: usize,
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
}

impl Section {
    fn is_date(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Date(_)))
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
struct Names {
    months: [&'static str; 12],
    months_short: [&'static str; 12],
    days: [&'static str; 7],
    days_short: [&'static str; 7],
}

const ENGLISH: Names = Names {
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
};

const GERMAN: Names = Names {
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    months_short: [
        "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ],
    days: [
        "Sonntag",
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
    ],
    days_short: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
};

const FRENCH: Names = Names {
    months: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    months_short: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    days: [
        "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
    ],
    days_short: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
};

const ITALIAN: Names = Names {
    months: [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
    months_short: [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ],
    days: [
        "domenica",
        "lunedì",
        "martedì",
        "mercoledì",
        "giovedì",
        "venerdì",
        "sabato",
    ],
    days_short: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
};

const SPANISH: Names = Names {
    months: [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
    months_short: [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ],
    days: [
        "domingo",
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
    ],
    days_short: ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
};

const DUTCH: Names = Names {
    months: [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    days: [
        "zondag",
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
    ],
    days_short: ["zo", "ma", "di", "wo", "do", "vr", "za"],
};

const PORTUGUESE: Names = Names {
    months: [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ],
    months_short: [
        "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
    ],
    days: [
        "domingo",
        "segunda-feira",
        "terça-feira",
        "quarta-feira",
        "quinta-feira",
        "sexta-feira",
        "sábado",
    ],
    days_short: ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"],
};

const SWEDISH: Names = Names {
    months: [
        "januari",
        "februari",
        "mars",
        "april",
        "maj",
        "juni",
        "juli",
        "augusti",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan", "feb", "mar", "apr", "maj", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    days: [
        "söndag", "måndag", "tisdag", "onsdag", "torsdag", "fredag", "lördag",
    ],
    days_short: ["sön", "mån", "tis", "ons", "tor", "fre", "lör"],
};

const DANISH: Names = Names {
    months: [
        "januar",
        "februar",
        "marts",
        "april",
        "maj",
        "juni",
        "juli",
        "august",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan", "feb", "mar", "apr", "maj", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    days: [
        "søndag", "mandag", "tirsdag", "onsdag", "torsdag", "fredag", "lørdag",
    ],
    days_short: ["søn", "man", "tir", "ons", "tor", "fre", "lør"],
};

const NORWEGIAN: Names = Names {
    months: [
        "januar",
        "februar",
        "mars",
        "april",
        "mai",
        "juni",
        "juli",
        "august",
        "september",
        "oktober",
        "november",
        "desember",
    ],
    months_short: [
        "jan", "feb", "mar", "apr", "mai", "jun", "jul", "aug", "sep", "okt", "nov", "des",
    ],
    days: [
        "søndag", "mandag", "tirsdag", "onsdag", "torsdag", "fredag", "lørdag",
    ],
    days_short: ["søn", "man", "tir", "ons", "tor", "fre", "lør"],
};

const FINNISH: Names = Names {
    months: [
        "tammikuu",
        "helmikuu",
        "maaliskuu",
        "huhtikuu",
        "toukokuu",
        "kesäkuu",
        "heinäkuu",
        "elokuu",
        "syyskuu",
        "lokakuu",
        "marraskuu",
        "joulukuu",
    ],
    months_short: [
        "tammi", "helmi", "maalis", "huhti", "touko", "kesä", "heinä", "elo", "syys", "loka",
        "marras", "joulu",
    ],
    days: [
        "sunnuntai",
        "maanantai",
        "tiistai",
        "keskiviikko",
        "torstai",
        "perjantai",
        "lauantai",
    ],
    days_short: ["su", "ma", "ti", "ke", "to", "pe", "la"],
};

const POLISH: Names = Names {
    months: [
        "styczeń",
        "luty",
        "marzec",
        "kwiecień",
        "maj",
        "czerwiec",
        "lipiec",
        "sierpień",
        "wrzesień",
        "październik",
        "listopad",
        "grudzień",
    ],
    months_short: [
        "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
    ],
    days: [
        "niedziela",
        "poniedziałek",
        "wtorek",
        "środa",
        "czwartek",
        "piątek",
        "sobota",
    ],
    days_short: ["N", "Pn", "Wt", "Śr", "Cz", "Pt", "So"],
};

const RUSSIAN: Names = Names {
    months: [
        "январь",
        "февраль",
        "март",
        "апрель",
        "май",
        "июнь",
        "июль",
        "август",
        "сентябрь",
        "октябрь",
        "ноябрь",
        "декабрь",
    ],
    months_short: [
        "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ],
    days: [
        "воскресенье",
        "понедельник",
        "вторник",
        "среда",
        "четверг",
        "пятница",
        "суббота",
    ],
    days_short: ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"],
};

const CZECH: Names = Names {
    months: [
        "leden",
        "únor",
        "březen",
        "duben",
        "květen",
        "červen",
        "červenec",
        "srpen",
        "září",
        "říjen",
        "listopad",
        "prosinec",
    ],
    months_short: [
        "led", "úno", "bře", "dub", "kvě", "čvn", "čvc", "srp", "zář", "říj", "lis", "pro",
    ],
    days: [
        "neděle",
        "pondělí",
        "úterý",
        "středa",
        "čtvrtek",
        "pátek",
        "sobota",
    ],
    days_short: ["ne", "po", "út", "st", "čt", "pá", "so"],
};

const HUNGARIAN: Names = Names {
    months: [
        "január",
        "február",
        "március",
        "április",
        "május",
        "június",
        "július",
        "augusztus",
        "szeptember",
        "október",
        "november",
        "december",
    ],
    months_short: [
        "jan.", "febr.", "márc.", "ápr.", "máj.", "jún.", "júl.", "aug.", "szept.", "okt.", "nov.",
        "dec.",
    ],
    days: [
        "vasárnap",
        "hétfő",
        "kedd",
        "szerda",
        "csütörtök",
        "péntek",
        "szombat",
    ],
    days_short: ["V", "H", "K", "Sze", "Cs", "P", "Szo"],
};

const JAPANESE: Names = Names {
    months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    days: [
        "日曜日",
        "月曜日",
        "火曜日",
        "水曜日",
        "木曜日",
        "金曜日",
        "土曜日",
    ],
    days_short: ["日", "月", "火", "水", "木", "金", "土"],
};

const CHINESE: Names = Names {
    months: [
        "一月",
        "二月",
        "三月",
        "四月",
        "五月",
        "六月",
        "七月",
        "八月",
        "九月",
        "十月",
        "十一月",
        "十二月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    days: [
        "星期日",
        "星期一",
        "星期二",
        "星期三",
        "星期四",
        "星期五",
        "星期六",
    ],
    days_short: ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
};

const KOREAN: Names = Names {
    months: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    months_short: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    days: [
        "일요일",
        "월요일",
        "화요일",
        "수요일",
        "목요일",
        "금요일",
        "토요일",
    ],
    days_short: ["일", "월", "화", "수", "목", "금", "토"],
};

/// The names for a `[$-LCID]` tag, by the language in its low ten bits;
/// English for languages not listed.
fn names_for(locale: Option<u32>) -> &'static Names {
    match locale.map_or(0x09, |l| l & 0x3FF) {
        0x07 => &GERMAN,
        0x0C => &FRENCH,
        0x10 => &ITALIAN,
        0x0A => &SPANISH,
        0x13 => &DUTCH,
        0x16 => &PORTUGUESE,
        0x1D => &SWEDISH,
        0x06 => &DANISH,
        0x14 => &NORWEGIAN,
        0x0B => &FINNISH,
        0x15 => &POLISH,
        0x19 => &RUSSIAN,
        0x05 => &CZECH,
        0x0E => &HUNGARIAN,
        0x11 => &JAPANESE,
        0x04 => &CHINESE,
        0x12 => &KOREAN,
        _ => &ENGLISH,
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
        let sections = split_sections(&code)
            .iter()
            .map(|s| parse_section(s))
            .collect();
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

    pub fn is_date(&self) -> bool {
        self.0.sections.first().is_some_and(Section::is_date)
    }

    /// Whether this is the Text format (`@`), which shows a number as
    /// typed and, in other spreadsheets, on the left like text.
    pub fn is_text(&self) -> bool {
        self.0.sections.first().is_some_and(Section::is_text)
    }

    /// Formats a number for display, dates in the 1900 date system.
    pub fn format(&self, n: f64) -> String {
        self.format_in(n, DateSystem::From1900)
    }

    /// Formats a number for display, reading date serials in `system`.
    pub fn format_in(&self, n: f64, system: DateSystem) -> String {
        self.render(n, system).text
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
        let mut rendered = if unconditioned {
            Rendered {
                text: format_general(n),
                fill: None,
                color: None,
            }
        } else if section.is_general() || section.is_text() {
            let text = format_general(if signed { value } else { value.abs() });
            with_literals(section, &text)
        } else if section.is_date() {
            format_date(section, value, system)
        } else {
            let mut out = format_number(section, value.abs());
            let negative =
                signed && value < 0. && out.text.chars().any(|c| c.is_ascii_digit() && c != '0');
            if negative {
                out.text.insert(0, '-');
                if let Some((at, _)) = &mut out.fill {
                    *at += 1;
                }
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
                Some(c) if c.matches(n) => matched(section, c, n),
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
                    // numbers alone: `[>=0]0;0` of -5 is 5.
                    None if i == 1 => {
                        let rest = numeric[0].condition.map(Condition::negated);
                        return Some(match rest {
                            Some(c) if c.negative_only() => (section, n.abs(), false),
                            _ => (section, n, true),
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

fn parse_section(code: &str) -> Section {
    let chars: Vec<char> = code.chars().collect();
    let mut section = Section::default();
    let tokens = &mut section.tokens;
    let mut i = 0;
    let lower = |c: char| c.to_ascii_lowercase();
    let run = |i: usize, c: char| chars[i..].iter().take_while(|ch| lower(**ch) == c).count();
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        let rest_lower = rest.to_ascii_lowercase();
        if rest_lower.starts_with("general") {
            tokens.push(Token::General);
            i += 7;
            continue;
        }
        if rest_lower.starts_with("am/pm") {
            tokens.push(Token::Date(DatePart::AmPm));
            i += 5;
            continue;
        }
        if rest_lower.starts_with("a/p") {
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
                        if let Some(lcid) = locale_id(locale) {
                            section.locale = Some(lcid & 0xFFFF);
                        }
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
            'E' | 'e' if matches!(chars.get(i + 1), Some('+' | '-')) => {
                let always_sign = chars[i + 1] == '+';
                let digits = chars[i + 2..]
                    .iter()
                    .take_while(|c| matches!(c, '0' | '#'))
                    .count();
                tokens.push(Token::Exponent {
                    always_sign,
                    digits: digits.max(1),
                });
                i += 2 + digits;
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
    // The system's long date and time, `[$-F800]` and `[$-F400]`, show in
    // the system's own pattern whatever the code's: Excel's
    // `[$-F800]mmm` is a whole long date. zcel's system is English
    // (United States).
    let system = match section.locale {
        Some(SYSTEM_LONG_DATE) if section.is_date() => Some("dddd, mmmm d, yyyy"),
        Some(SYSTEM_LONG_TIME) if section.is_date() => Some("h:mm:ss AM/PM"),
        _ => None,
    };
    if let Some(pattern) = system {
        section.tokens = parse_section(pattern).tokens;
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

/// The language tags of the system's long date and time.
const SYSTEM_LONG_DATE: u32 = 0xF800;
const SYSTEM_LONG_TIME: u32 = 0xF400;

/// The language of a `[$€-407]` tag: hex digits, as Excel stores it, or
/// the name its Format Cells shows (`de-DE`, `x-sysdate`), for those zcel
/// knows.
fn locale_id(tag: &str) -> Option<u32> {
    if let Ok(lcid) = u32::from_str_radix(tag, 16) {
        return Some(lcid);
    }
    LOCALE_NAMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(tag))
        .map(|(_, lcid)| *lcid)
}

/// Language names and their ids, as Excel turns one into the other.
const LOCALE_NAMES: [(&str, u32); 21] = [
    ("x-euro1", 0x1),
    ("x-euro2", 0x2),
    ("x-sysdate", SYSTEM_LONG_DATE),
    ("x-systime", SYSTEM_LONG_TIME),
    ("en-US", 0x409),
    ("en-GB", 0x809),
    ("de-DE", 0x407),
    ("de-AT", 0xC07),
    ("de-CH", 0x807),
    ("fr-FR", 0x40C),
    ("it-IT", 0x410),
    ("es-ES", 0xC0A),
    ("nl-NL", 0x413),
    ("pt-BR", 0x416),
    ("pt-PT", 0x816),
    ("ru-RU", 0x419),
    ("ja-JP", 0x411),
    ("zh-CN", 0x804),
    ("sv-SE", 0x41D),
    ("pl-PL", 0x415),
    ("ko-KR", 0x412),
];

/// `m`/`mm` mean minutes right after hours or right before seconds.
fn resolve_minutes(tokens: &mut [Token]) {
    let date_parts: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t, Token::Date(_)))
        .map(|(i, _)| i)
        .collect();
    for (k, &i) in date_parts.iter().enumerate() {
        let Token::Date(part @ (DatePart::Month | DatePart::Month2)) = tokens[i] else {
            continue;
        };
        let prev = k.checked_sub(1).map(|k| &tokens[date_parts[k]]);
        let next = date_parts.get(k + 1).map(|&j| &tokens[j]);
        let after_hour = matches!(
            prev,
            Some(Token::Date(
                DatePart::Hour | DatePart::Hour2 | DatePart::ElapsedHours(_)
            ))
        );
        let before_second = matches!(
            next,
            Some(Token::Date(DatePart::Second | DatePart::Second2))
        );
        if after_hour || before_second {
            tokens[i] = Token::Date(if part == DatePart::Month {
                DatePart::Minute
            } else {
                DatePart::Minute2
            });
        }
    }
}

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
/// come first.
fn lay_integer(digits: &str, placeholders: &[char], grouping: bool) -> String {
    let mut text = if digits == "0" && !placeholders.contains(&'0') {
        String::new()
    } else {
        digits.to_owned()
    };
    if grouping {
        text = group_thousands(&text);
    }
    let shown = if text.is_empty() { 0 } else { digits.len() };
    let missing = placeholders.len().saturating_sub(shown);
    let mut pad = String::new();
    for p in &placeholders[..missing] {
        match p {
            '0' => pad.push('0'),
            '?' => pad.push(' '),
            _ => {}
        }
    }
    pad + &text
}

/// A fraction's numerator or denominator over its placeholders: `?`
/// pads with spaces (on the left for a numerator, the right for a
/// denominator), `0` with zeros.
fn lay_fraction_part(digits: &str, placeholders: &[char], numerator: bool) -> String {
    let missing = placeholders.len().saturating_sub(digits.len());
    let pad: String = placeholders
        .iter()
        .take(missing)
        .filter_map(|p| match p {
            '0' => Some('0'),
            '?' => Some(' '),
            _ => None,
        })
        .collect();
    if numerator {
        pad + digits
    } else {
        let spaces: String = pad.chars().map(|_| ' ').collect();
        digits.to_owned() + &spaces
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

/// A number in a fraction section, `# ?/?`, `# ??/16` or `?/?`.
fn format_fraction(section: &Section, value: f64) -> Rendered {
    let tokens = &section.tokens;
    let slash = tokens
        .iter()
        .position(|t| *t == Token::Slash)
        .expect("a fraction has a slash");
    // The numerator is the digit run right before the slash; integer
    // placeholders come before that run.
    let num_start = (0..slash)
        .rev()
        .take_while(|&i| matches!(tokens[i], Token::Digit(_)))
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
                .take_while(|&i| matches!(tokens[i], Token::Digit(_)))
                .last()
                .map_or(slash + 1, |i| i + 1);
            (placeholders(tokens, slash + 1..end), None, end)
        }
    };
    let (whole, part) = if int_places.is_empty() {
        (None, value)
    } else {
        (Some(value.floor()), value.fract())
    };
    let (mut numerator, denominator) = match fixed {
        Some(d) if d > 0 => ((part * d as f64).round() as u64, d),
        _ => {
            let max = 10u64.pow(den_places.len().clamp(1, 9) as u32) - 1;
            nearest_fraction(part, max)
        }
    };
    let mut whole = whole;
    if numerator == denominator && numerator > 0 {
        // The part rounded up to a whole one.
        numerator = 0;
        if let Some(w) = &mut whole {
            *w += 1.;
        }
    }
    let show_fraction = whole.is_none() || numerator > 0;
    let whole_text = match whole {
        Some(w) if w == 0. && numerator == 0 => "0".to_owned(),
        Some(w) => lay_integer(&format!("{w:.0}"), &int_places, false),
        None => String::new(),
    };
    let (num_text, den_text) = if show_fraction {
        let den = match fixed {
            Some(d) => d.to_string(),
            None => denominator.to_string(),
        };
        (
            lay_fraction_part(&numerator.to_string(), &num_places, true),
            if fixed.is_some() {
                den
            } else {
                lay_fraction_part(&den, &den_places, false)
            },
        )
    } else {
        // Blank, as wide as the placeholders.
        let width = num_places.len() + 1 + fixed.map_or(den_places.len(), |d| d.to_string().len());
        (" ".repeat(width), String::new())
    };
    let mut out = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    let mut whole_done = false;
    for (i, token) in tokens.iter().enumerate() {
        if i == num_start {
            out.text.push_str(&num_text);
            if show_fraction {
                out.text.push('/');
                out.text.push_str(&den_text);
            }
        }
        if (num_start..den_end).contains(&i) {
            continue;
        }
        match token {
            Token::Digit(_) if i < num_start => {
                if !whole_done {
                    out.text.push_str(&whole_text);
                    whole_done = true;
                }
            }
            Token::Fill(c) => {
                out.fill.get_or_insert((out.text.len(), *c));
            }
            t => push_literal(&mut out.text, t),
        }
    }
    out
}

fn format_number(section: &Section, value: f64) -> Rendered {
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
    let first_digit = tokens.iter().position(|t| matches!(t, Token::Digit(_)));
    let last_digit = tokens.iter().rposition(|t| matches!(t, Token::Digit(_)));
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    let value = value * 100f64.powi(percents as i32);
    let mut out = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };

    let Some((first, last)) = first_digit.zip(last_digit) else {
        // No digits: just the literals (and percent signs).
        for token in tokens {
            match token {
                Token::Fill(c) => {
                    out.fill.get_or_insert((out.text.len(), *c));
                }
                t => push_literal(&mut out.text, t),
            }
        }
        return out;
    };

    let exponent = tokens
        .iter()
        .position(|t| matches!(t, Token::Exponent { .. }));
    let number_end = exponent.unwrap_or(last);
    let point = tokens[first..=number_end]
        .iter()
        .position(|t| *t == Token::Point)
        .map(|p| first + p);
    // The integer part ends at the point, or with no point at the
    // exponent, or else after the last placeholder.
    let int_end = point.unwrap_or(number_end + usize::from(exponent.is_none()));
    let int_digits = placeholders(tokens, first..int_end);
    let frac_digits = point.map_or_else(Vec::new, |p| placeholders(tokens, p + 1..number_end + 1));
    // A comma between integer placeholders groups thousands; commas right
    // after the last integer placeholder divide by 1000 each.
    let int_last = tokens[first..int_end]
        .iter()
        .rposition(|t| matches!(t, Token::Digit(_)))
        .map_or(first, |p| first + p);
    let grouping = tokens[first..int_last].contains(&Token::Comma);
    // Scaling commas follow the last placeholder, decimals included
    // (`0.0,,"M"`).
    let scale_commas = tokens[number_end + 1..]
        .iter()
        .take_while(|t| **t == Token::Comma)
        .count();
    let value = value / 1000f64.powi(scale_commas as i32);

    let (mantissa, exp_text) = match exponent.map(|i| &tokens[i]) {
        Some(Token::Exponent {
            always_sign,
            digits,
        }) => {
            // Engineering notation: with n integer placeholders the
            // exponent is a multiple of n.
            let int_places = int_digits.len().max(1) as i32;
            let mut exp = if value == 0. {
                0
            } else {
                let e = value.abs().log10().floor() as i32;
                e - e.rem_euclid(int_places)
            };
            let mut mantissa = value / 10f64.powi(exp);
            // Rounding can carry the mantissa up a digit (9.999 -> 10.00).
            let rounded = round_to(mantissa, frac_digits.len());
            if rounded >= 10f64.powi(int_places) {
                mantissa /= 10f64.powi(int_places);
                exp += int_places;
            }
            let sign = match (exp < 0, always_sign) {
                (true, _) => "-",
                (false, true) => "+",
                (false, false) => "",
            };
            (
                mantissa,
                Some(format!("E{sign}{:0width$}", exp.abs(), width = *digits)),
            )
        }
        _ => (value, None),
    };

    let decimals = frac_digits.len();
    let fixed = format!("{:.*}", decimals, round_to(mantissa, decimals));
    let (int_part, frac_part) = fixed.split_once('.').unwrap_or((&fixed, ""));
    // Zero in engineering notation fills every integer placeholder.
    let int_part = if exponent.is_some() && value == 0. && int_digits.len() > 1 {
        "0".repeat(int_digits.len())
    } else {
        int_part.to_owned()
    };

    // Fraction: drop trailing zeros that fall on `#` placeholders; `?`
    // placeholders become spaces.
    let mut frac: Vec<char> = frac_part.chars().collect();
    for (k, placeholder) in frac_digits.iter().enumerate().rev() {
        if frac[k] != '0' {
            break;
        }
        match placeholder {
            '#' => {
                frac.pop();
            }
            '?' => frac[k] = ' ',
            _ => break,
        }
    }
    let frac: String = frac.into_iter().collect();

    // Literals between integer placeholders (`000-00-0000`) take the
    // digits one placeholder at a time, from the right; otherwise the
    // integer is one block at the first placeholder.
    let interleaved = tokens[first..int_last]
        .iter()
        .any(|t| matches!(t, Token::Literal(_) | Token::Fill(_)));
    let mut per_place: Vec<String> = Vec::new();
    if interleaved {
        // A zero is no digit to `#` and `?` placeholders: `###-####` of 0
        // is `-`.
        let digits: Vec<char> = if int_part == "0" && !int_digits.contains(&'0') {
            Vec::new()
        } else {
            int_part.chars().collect()
        };
        let n = int_digits.len();
        for (k, p) in int_digits.iter().enumerate() {
            let from_right = n - 1 - k;
            let text = if from_right < digits.len() {
                let i = digits.len() - 1 - from_right;
                if k == 0 {
                    digits[..=i].iter().collect()
                } else {
                    digits[i].to_string()
                }
            } else {
                match p {
                    '0' => "0".to_owned(),
                    '?' => " ".to_owned(),
                    _ => String::new(),
                }
            };
            per_place.push(text);
        }
    }

    let mut placed = 0;
    for (i, token) in tokens.iter().enumerate() {
        if (first..int_end).contains(&i) {
            if let Token::Digit(_) = token {
                if interleaved {
                    out.text.push_str(&per_place[placed]);
                    placed += 1;
                } else if placed == 0 {
                    out.text
                        .push_str(&lay_integer(&int_part, &int_digits, grouping));
                    placed += 1;
                }
            } else if let Token::Fill(c) = token {
                out.fill.get_or_insert((out.text.len(), *c));
            } else if interleaved {
                push_literal(&mut out.text, token);
            }
            continue;
        }
        if let Some(p) = point
            && i == p
        {
            // The point always shows: `#.#` of 0 is `.`, as in Excel.
            out.text.push('.');
            out.text.push_str(&frac);
            continue;
        }
        if Some(i) == exponent {
            if let Some(exp_text) = &exp_text {
                out.text.push_str(exp_text);
            }
            continue;
        }
        if point.is_some_and(|p| i > p) && i <= number_end {
            // Fraction placeholders were drawn with the point.
            continue;
        }
        if (i > number_end || i < first) && !(exponent.is_some() && i > number_end && i <= last) {
            match token {
                Token::Fill(c) => {
                    out.fill.get_or_insert((out.text.len(), *c));
                }
                t => push_literal(&mut out.text, t),
            }
        }
    }
    out
}

fn push_literal(out: &mut String, token: &Token) {
    match token {
        Token::Literal(s) => out.push_str(s),
        Token::Percent => out.push('%'),
        Token::Comma | Token::Point | Token::Slash | Token::Digit(_) => {}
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

/// Splits a serial into date and time, or `None` outside 1900..=9999.
pub fn serial_to_datetime(serial: f64) -> Option<DateTime> {
    if !(0. ..MAX_DATE_SERIAL + 1.).contains(&serial) {
        return None;
    }
    // Round to the nearest second, carrying into the next day.
    let total_seconds = (serial * 86_400.).round() as i64;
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
    Some(DateTime {
        year,
        month,
        day,
        hour: (secs / 3600) as u32,
        minute: (secs / 60 % 60) as u32,
        second: (secs % 60) as u32,
    })
}

/// The day of the week of a serial, `0` for Sunday.
pub(crate) fn weekday(serial: f64) -> usize {
    // Serial 1 (1900-01-01) is shown as a Sunday, matching existing files.
    (serial.floor() as i64 - 1).rem_euclid(7) as usize
}

/// Formats a date serial in `system`. Elapsed times (`[h]`) are spans, so
/// they read the serial as it is.
fn format_date(section: &Section, serial: f64, system: DateSystem) -> Rendered {
    let mut rendered = Rendered {
        text: String::new(),
        fill: None,
        color: None,
    };
    let day = system.to_1900(serial);
    let Some(mut dt) = serial_to_datetime(day) else {
        rendered.text = "#####".to_owned();
        return rendered;
    };
    let names = names_for(section.locale);
    // `ss.0`: fractions of a second after the seconds, which are then
    // rounded to that many places rather than to whole seconds.
    let tokens = &section.tokens;
    let frac_at = tokens.windows(2).position(|pair| {
        matches!(
            pair,
            [
                Token::Date(DatePart::Second | DatePart::Second2),
                Token::Point
            ]
        )
    });
    let frac_digits = frac_at.map_or(0, |i| {
        tokens[i + 2..]
            .iter()
            .take_while(|t| matches!(t, Token::Digit('0')))
            .count()
    });
    let mut fraction = String::new();
    if frac_digits > 0 {
        let scale = 10f64.powi(frac_digits as i32);
        let seconds = (day.fract() * 86_400. * scale).round() / scale;
        let whole = seconds.floor();
        dt.hour = (whole as u32 / 3600) % 24;
        dt.minute = (whole as u32 / 60) % 60;
        dt.second = whole as u32 % 60;
        let tenths = ((seconds - whole) * scale).round() as u64;
        fraction = format!(".{tenths:0frac_digits$}");
    }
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
    // The `.0` tokens of a fraction of a second, drawn with the seconds.
    let frac_tokens = frac_at.map(|i| i + 1..i + 2 + frac_digits);
    for (i, token) in section.tokens.iter().enumerate() {
        if frac_tokens.as_ref().is_some_and(|r| r.contains(&i)) {
            continue;
        }
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Fill(c) => {
                rendered.fill.get_or_insert((out.len(), *c));
            }
            Token::Date(part) => {
                let month = dt.month as usize - 1;
                let text = match part {
                    DatePart::Year2 => format!("{:02}", dt.year.rem_euclid(100)),
                    DatePart::Year4 => format!("{:04}", dt.year),
                    DatePart::Month => dt.month.to_string(),
                    DatePart::Month2 => format!("{:02}", dt.month),
                    DatePart::MonthShort => names.months_short[month].to_owned(),
                    DatePart::MonthLong => names.months[month].to_owned(),
                    DatePart::MonthLetter => names.months[month]
                        .chars()
                        .take(1)
                        .collect::<String>()
                        .to_uppercase(),
                    DatePart::Day => dt.day.to_string(),
                    DatePart::Day2 => format!("{:02}", dt.day),
                    DatePart::DayShort => names.days_short[weekday(day)].to_owned(),
                    DatePart::DayLong => names.days[weekday(day)].to_owned(),
                    DatePart::Hour => hour.to_string(),
                    DatePart::Hour2 => format!("{hour:02}"),
                    DatePart::Minute => dt.minute.to_string(),
                    DatePart::Minute2 => format!("{:02}", dt.minute),
                    DatePart::Second => format!("{}{fraction}", dt.second),
                    DatePart::Second2 => format!("{:02}{fraction}", dt.second),
                    DatePart::ElapsedHours(w) => {
                        format!("{:0w$}", (serial * 24.).floor() as i64, w = *w)
                    }
                    DatePart::ElapsedMinutes(w) => {
                        format!("{:0w$}", (serial * 1440.).floor() as i64, w = *w)
                    }
                    DatePart::ElapsedSeconds(w) => {
                        format!("{:0w$}", (serial * 86_400.).round() as i64, w = *w)
                    }
                    DatePart::AmPm => if dt.hour < 12 { "AM" } else { "PM" }.to_owned(),
                    DatePart::AP => if dt.hour < 12 { "A" } else { "P" }.to_owned(),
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

// ---- Typed input -------------------------------------------------------

/// Recognises input typed with a format, such as `12%`, `$1,234.50`,
/// `1,000`, `2026-11-07`, `11/7/2026` or `2:30 PM`, returning the number
/// and the format it implies. Plain numbers return `None`.
pub fn parse_formatted(input: &str) -> Option<(f64, NumberFormat)> {
    let s = input.trim();
    parse_percent(s)
        .or_else(|| parse_currency(s))
        .or_else(|| parse_grouped(s))
        .or_else(|| parse_date_time(s))
}

/// Like [`parse_formatted`], with dates as serials in `system`. A date
/// before the system's first day (1904-01-01 in the 1904 system) is not a
/// date there, so it comes back `None`, to be kept as text.
pub fn parse_formatted_in(input: &str, system: DateSystem) -> Option<(f64, NumberFormat)> {
    let (n, format) = parse_formatted(input)?;
    // Times of day have no date part to move.
    if !format.is_date() || n < 1. {
        return Some((n, format));
    }
    let serial = system.from_1900(n);
    (serial >= 0.).then_some((serial, format))
}

fn decimals_of(s: &str) -> usize {
    s.split_once('.').map_or(0, |(_, f)| f.len())
}

/// `base`, plus two decimal places if the typed number had any.
fn fixed_code(base: &str, decimals: usize) -> String {
    if decimals == 0 {
        base.to_owned()
    } else {
        format!("{base}.00")
    }
}

fn parse_percent(s: &str) -> Option<(f64, NumberFormat)> {
    let number = s.strip_suffix('%')?.trim_end();
    let n = crate::value::parse_number(number)?;
    let code = fixed_code("0", decimals_of(number)) + "%";
    Some((n / 100., NumberFormat::new(code)))
}

/// Digits with correctly placed thousands separators: `1,234,567.8`.
fn parse_grouped_number(s: &str) -> Option<f64> {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let groups: Vec<&str> = int.split(',').collect();
    let well_grouped = groups.len() > 1
        && (1..=3).contains(&groups[0].len())
        && groups[1..].iter().all(|g| g.len() == 3)
        && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        && frac.bytes().all(|b| b.is_ascii_digit());
    if !well_grouped {
        return None;
    }
    s.replace(',', "").parse().ok()
}

fn parse_grouped(s: &str) -> Option<(f64, NumberFormat)> {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1., rest),
        None => (1., s),
    };
    let n = parse_grouped_number(digits)?;
    Some((
        sign * n,
        NumberFormat::new(fixed_code("#,##0", decimals_of(digits))),
    ))
}

fn parse_currency(s: &str) -> Option<(f64, NumberFormat)> {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(rest) => (-1., rest.trim_start()),
        None => (1., s),
    };
    let amount = rest.strip_prefix('$')?.trim_start();
    let (sign, amount) = match amount.strip_prefix('-') {
        Some(a) => (-sign, a),
        None => (sign, amount),
    };
    let n = parse_grouped_number(amount).or_else(|| {
        let plain = amount.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        plain.then(|| crate::value::parse_number(amount)).flatten()
    })?;
    let code = fixed_code("$#,##0", decimals_of(amount));
    Some((sign * n, NumberFormat::new(code)))
}

fn parse_time(s: &str) -> Option<(f64, String)> {
    let (clock, meridiem) = match s.rsplit_once(' ') {
        Some((clock, m)) if matches!(m.to_ascii_uppercase().as_str(), "AM" | "PM") => {
            (clock, Some(m.eq_ignore_ascii_case("PM")))
        }
        _ => (s, None),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let mut hour: u32 = parts[0].parse().ok()?;
    let minute: u32 = parts[1].parse().ok()?;
    let second: u32 = parts.get(2).map_or(Some(0), |s| s.parse().ok())?;
    if minute > 59 || second > 59 || parts[1].len() != 2 {
        return None;
    }
    match meridiem {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        None if hour > 23 => return None,
        None => {}
    }
    let seconds = if parts.len() == 3 { ":ss" } else { "" };
    let code = match meridiem {
        Some(_) => format!("h:mm{seconds} AM/PM"),
        None => format!("h:mm{seconds}"),
    };
    Some((
        f64::from(hour * 3600 + minute * 60 + second) / 86_400.,
        code,
    ))
}

fn valid_date(y: i64, m: u32, d: u32) -> bool {
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let days_in_month = days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1);
    i64::from(d) <= days_in_month
}

fn parse_date(s: &str) -> Option<(f64, &'static str)> {
    let num = |p: &str| -> Option<i64> {
        (!p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let (y, m, d, code) = if let [y, m, d] = s.split('-').collect::<Vec<_>>()[..] {
        if y.len() != 4 {
            return None;
        }
        (num(y)?, num(m)?, num(d)?, "yyyy-mm-dd")
    } else if let [m, d, y] = s.split('/').collect::<Vec<_>>()[..] {
        let year = num(y)?;
        // Two-digit years: 00-29 are 2000s, 30-99 are 1900s.
        let year = match y.len() {
            1 | 2 if year < 30 => 2000 + year,
            1 | 2 => 1900 + year,
            4 => year,
            _ => return None,
        };
        (year, num(m)?, num(d)?, "m/d/yyyy")
    } else {
        return None;
    };
    let (m, d) = (u32::try_from(m).ok()?, u32::try_from(d).ok()?);
    valid_date(y, m, d).then(|| (date_serial(y, i64::from(m), i64::from(d)), code))
}

fn parse_date_time(s: &str) -> Option<(f64, NumberFormat)> {
    if let Some((serial, code)) = parse_date(s) {
        return Some((serial, NumberFormat::new(code)));
    }
    if let Some((time, code)) = parse_time(s) {
        return Some((time, NumberFormat::new(code)));
    }
    let (date, time) = s.split_once(' ')?;
    let (serial, date_code) = parse_date(date)?;
    let (time, time_code) = parse_time(time.trim())?;
    Some((
        serial + time,
        NumberFormat::new(format!("{date_code} {time_code}")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(code: &str, n: f64) -> String {
        NumberFormat::new(code).format(n)
    }

    #[test]
    fn text_format_shows_numbers_as_typed() {
        // As Excel 16.114 shows them (checked with the oracle).
        assert_eq!(f("@", 1234.567), "1234.567");
        assert_eq!(f("@", -1234.567), "-1234.567");
        assert_eq!(f("@", 0.), "0");
        assert_eq!(f("\"ID \"@", 42.), "ID 42");
        assert!(NumberFormat::new("@").is_text());
        assert!(NumberFormat::new("\"ID \"@").is_text());
        assert!(
            !NumberFormat::new("0;-0;0;@").is_text(),
            "a text section alone is not"
        );
        assert!(!NumberFormat::new("General").is_text());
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
            ("[$-407]mmm", 45000., "Mär"),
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
            ("[$-419]mmmm", 45000., "март"),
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
        assert_eq!(
            parse_formatted_in("2026-11-07", DateSystem::From1904).map(|(n, _)| n),
            Some(44871.)
        );
        assert_eq!(
            parse_formatted_in("2026-11-07 12:00", DateSystem::From1904).map(|(n, _)| n),
            Some(44871.5)
        );
        assert_eq!(
            parse_formatted_in("14:30", DateSystem::From1904).map(|(n, _)| n),
            parse_formatted("14:30").map(|(n, _)| n)
        );
        assert_eq!(parse_formatted_in("1903-12-31", DateSystem::From1904), None);
        assert_eq!(
            parse_formatted_in("12%", DateSystem::From1904).map(|(n, _)| n),
            Some(0.12)
        );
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
    fn typed_input() {
        // Compare in whole seconds: fractions of a day are not exact in binary.
        let p = |s: &str| {
            parse_formatted(s).map(|(n, f)| ((n * 86_400.).round() / 86_400., f.code().to_owned()))
        };
        let t = |hours: f64| (hours * 3600.).round() / 86_400.;
        assert_eq!(parse_formatted("12%").map(|(n, _)| n), Some(0.12));
        assert_eq!(p("12%").map(|(_, c)| c).as_deref(), Some("0%"));
        assert_eq!(p("12.5%").map(|(_, c)| c).as_deref(), Some("0.00%"));
        assert_eq!(p("$1,234.5"), Some((1234.5, "$#,##0.00".into())));
        assert_eq!(p("-$3"), Some((-3.0, "$#,##0".into())));
        assert_eq!(p("1,000"), Some((1000.0, "#,##0".into())));
        assert_eq!(p("2026-11-07"), Some((46333.0, "yyyy-mm-dd".into())));
        assert_eq!(p("11/7/26"), Some((46333.0, "m/d/yyyy".into())));
        assert_eq!(p("14:30"), Some((t(14.5), "h:mm".into())));
        assert_eq!(p("2:30 pm"), Some((t(14.5), "h:mm AM/PM".into())));
        assert_eq!(
            p("2026-11-07 06:00"),
            Some((46333.25, "yyyy-mm-dd h:mm".into()))
        );
        for text in [
            "1,2",
            "12,34",
            "2026-02-30",
            "13/1/2026",
            "25:00",
            "1:5",
            "$",
            "%",
            "42",
            "a%",
        ] {
            assert_eq!(p(text), None, "{text:?}");
        }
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
