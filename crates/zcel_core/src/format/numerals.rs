//! The digits of other scripts, and the East Asian numerals of `[DBNum1]`
//! to `[DBNum3]`.
//!
//! A language tag names a kind of digits in its highest byte
//! (`[$-2000000]` is Arabic-Indic, `[$-D000000]` Thai), and a `[DBNum]`
//! tag beside a Japanese, Chinese or Korean language tag names one of
//! that language's three. Everything here is as Excel 365 showed it
//! (`tools/oracle/windows/format-cases/`, the `dbnum` and `numerals`
//! families).

/// Ten digits, zero first.
type Digits = [char; 10];

const fn digits(s: &str) -> Digits {
    // The digits of every set here are of one width in UTF-8 within the
    // set, but the sets differ, so the string is walked a character at a
    // time.
    let bytes = s.as_bytes();
    let mut out = ['0'; 10];
    let (mut i, mut k) = (0, 0);
    while i < bytes.len() && k < 10 {
        let b = bytes[i];
        let (len, mut code) = if b < 0x80 {
            (1, b as u32)
        } else if b < 0xE0 {
            (2, (b & 0x1F) as u32)
        } else if b < 0xF0 {
            (3, (b & 0x0F) as u32)
        } else {
            (4, (b & 0x07) as u32)
        };
        let mut j = 1;
        while j < len {
            code = (code << 6) | (bytes[i + j] & 0x3F) as u32;
            j += 1;
        }
        out[k] = match char::from_u32(code) {
            Some(c) => c,
            None => '0',
        };
        i += len;
        k += 1;
    }
    out
}

const FULL_WIDTH: Digits = digits("０１２３４５６７８９");

/// How a set spells a number out with units, as `[DBNum1]General` does.
#[derive(Debug)]
struct Spelling {
    /// Ten, hundred, thousand.
    small: [char; 3],
    /// Ten thousand, a hundred million, a million million.
    large: [char; 3],
    /// Whether a zero stands where digits were skipped, as Chinese
    /// writes 1001 (one thousand, zero, one).
    filler: bool,
    /// Whether one ten is written "one ten" and not "ten".
    keeps_one: bool,
    /// Whether the parts of a date are spelled out too, and not only
    /// spans of time and General numbers.
    in_dates: bool,
    /// Whether the days 10 to 19 of a date keep their "one".
    one_in_dates: bool,
}

/// A kind of digits.
#[derive(Debug)]
pub(super) struct Numerals {
    digits: Digits,
    spelling: Option<Spelling>,
}

const fn plain(s: &str) -> Numerals {
    Numerals {
        digits: digits(s),
        spelling: None,
    }
}

const fn spelled(
    digits: Digits,
    small: &str,
    large: &str,
    filler: bool,
    keeps_one: bool,
    in_dates: bool,
) -> Numerals {
    let (small, large) = (self::digits(small), self::digits(large));
    Numerals {
        digits,
        spelling: Some(Spelling {
            small: [small[0], small[1], small[2]],
            large: [large[0], large[1], large[2]],
            filler,
            keeps_one,
            in_dates,
            one_in_dates: keeps_one && in_dates && !matches!(digits[1], '一'),
        }),
    }
}

/// The kinds a tag's highest byte names, from 2: Arabic-Indic to
/// Mongolian. Tamil and Ethiopic have no zero, and Excel leaves a
/// Western one.
static SCRIPTS: [Numerals; 18] = [
    plain("٠١٢٣٤٥٦٧٨٩"),
    plain("۰۱۲۳۴۵۶۷۸۹"),
    plain("०१२३४५६७८९"),
    plain("০১২৩৪৫৬৭৮৯"),
    plain("੦੧੨੩੪੫੬੭੮੯"),
    plain("૦૧૨૩૪૫૬૭૮૯"),
    plain("୦୧୨୩୪୫୬୭୮୯"),
    plain("0௧௨௩௪௫௬௭௮௯"),
    plain("౦౧౨౩౪౫౬౭౮౯"),
    plain("೦೧೨೩೪೫೬೭೮೯"),
    plain("൦൧൨൩൪൫൬൭൮൯"),
    plain("๐๑๒๓๔๕๖๗๘๙"),
    plain("໐໑໒໓໔໕໖໗໘໙"),
    plain("༠༡༢༣༤༥༦༧༨༩"),
    plain("၀၁၂၃၄၅၆၇၈၉"),
    plain("0፩፪፫፬፭፮፯፰፱"),
    plain("០១២៣៤៥៦៧៨៩"),
    plain("᠐᠑᠒᠓᠔᠕᠖᠗᠘᠙"),
];

/// The kinds from 0x1B: three each for Japanese, Chinese (Simplified),
/// Chinese (Traditional) and Korean, in the order of `[DBNum1]` to
/// `[DBNum3]`, then Korean in Hangul.
static EAST_ASIAN: [Numerals; 13] = [
    spelled(
        digits("〇一二三四五六七八九"),
        "十百千",
        "万億兆",
        false,
        false,
        true,
    ),
    spelled(
        digits("〇壱弐参四伍六七八九"),
        "拾百阡",
        "萬億兆",
        false,
        true,
        true,
    ),
    spelled(FULL_WIDTH, "十百千", "万億兆", false, false, false),
    spelled(
        digits("○一二三四五六七八九"),
        "十百千",
        "万亿兆",
        true,
        true,
        true,
    ),
    spelled(
        digits("零壹贰叁肆伍陆柒捌玖"),
        "拾佰仟",
        "万亿兆",
        true,
        true,
        true,
    ),
    spelled(FULL_WIDTH, "十百千", "万亿兆", true, true, false),
    spelled(
        digits("○一二三四五六七八九"),
        "十百千",
        "萬億兆",
        true,
        true,
        true,
    ),
    spelled(
        digits("零壹貳參肆伍陸柒捌玖"),
        "拾佰仟",
        "萬億兆",
        true,
        true,
        true,
    ),
    spelled(FULL_WIDTH, "十百千", "萬億兆", true, true, false),
    // Excel's six here is the compatibility character U+F9D1.
    spelled(
        digits("０一二三四五\u{F9D1}七八九"),
        "十百千",
        "万億兆",
        false,
        true,
        true,
    ),
    // And its formal three, six, zero and ten are U+F96B, U+F9D1, U+F9B2
    // and U+F973.
    spelled(
        digits("\u{F9B2}壹貳\u{F96B}四伍\u{F9D1}七八九"),
        "\u{F973}百阡",
        "萬億兆",
        false,
        true,
        true,
    ),
    spelled(FULL_WIDTH, "十百千", "万億兆", false, false, false),
    hangul(),
];

/// Korean in Hangul: tens keep their "one" but in a date.
const fn hangul() -> Numerals {
    let mut numerals = spelled(
        digits("영일이삼사오육칠팔구"),
        "십백천",
        "만억조",
        false,
        true,
        true,
    );
    if let Some(spelling) = &mut numerals.spelling {
        spelling.one_in_dates = false;
    }
    numerals
}

/// The first of the East Asian kinds.
const FIRST_EAST_ASIAN: u8 = 0x1B;

/// The kind of digits a section is written in, if not Western ones, and
/// whether its numbers are spelled out with units: `kind` is the highest
/// byte of its language tag, `dbnum` the number of its `[DBNum]` tag (0
/// for none) and `language` the tag's language.
pub(super) fn of_section(kind: u8, dbnum: u8, language: u32) -> Option<(&'static Numerals, bool)> {
    let named = |kind: u8| -> Option<&'static Numerals> {
        match kind {
            2..=0x13 => SCRIPTS.get(usize::from(kind) - 2),
            FIRST_EAST_ASIAN..=0x27 => EAST_ASIAN.get(usize::from(kind - FIRST_EAST_ASIAN)),
            _ => None,
        }
    };
    if kind != 0 {
        // The tag's own kind wins over a `[DBNum]` tag's.
        return named(kind).map(|n| (n, n.spelling.is_some()));
    }
    if !(1..=3).contains(&dbnum) {
        return None;
    }
    // Chinese is written the Traditional way in Taiwan, Hong Kong and
    // Macao.
    let first = match language & 0x3FF {
        0x11 => 0,
        0x04 if matches!(language, 0x404 | 0xC04 | 0x1404 | 0x7C04) => 6,
        0x04 => 3,
        0x12 => 9,
        _ => return None,
    };
    let mut numerals = &EAST_ASIAN[first + usize::from(dbnum) - 1];
    // The Traditional numerals without a country, `[$-7C04]`, are the
    // Simplified ones but for the formal kind.
    if language == 0x7C04 && dbnum != 2 {
        numerals = &EAST_ASIAN[3 + usize::from(dbnum) - 1];
    }
    Some((numerals, true))
}

/// What stands for an ASCII digit that is no part of the number, where a
/// section's digits are replaced after it is laid out: the digits of its
/// quoted text.
const KEPT: u32 = 0xE000;

/// An ASCII digit as the character that keeps it from [`Numerals::write`].
pub(super) fn kept(digit: char) -> char {
    digit
        .to_digit(10)
        .and_then(|d| char::from_u32(KEPT + d))
        .unwrap_or(digit)
}

/// `text` with its ASCII digits kept from [`Numerals::write`].
pub(super) fn keep(text: &str) -> String {
    text.chars().map(kept).collect()
}

impl Numerals {
    /// `text` with each ASCII digit as this kind's, and each kept digit
    /// as the ASCII one it stands for.
    pub(super) fn write(&self, text: &str) -> String {
        text.chars()
            .map(|c| match c {
                '0'..='9' => self.digits[c as usize - '0' as usize],
                _ => match (c as u32).checked_sub(KEPT) {
                    Some(d @ 0..=9) => char::from_digit(d, 10).unwrap_or(c),
                    _ => c,
                },
            })
            .collect()
    }

    /// A whole number, given as its ASCII digits, spelled out with units
    /// where this kind has them, else digit by digit.
    pub(super) fn spell(&self, number: &str) -> String {
        match &self.spelling {
            Some(spelling) => self.spell_with(spelling, number, spelling.keeps_one),
            None => self.write(number),
        }
    }

    /// A part of a date, as its digits (`07`, `15`, `2023`): spelled out
    /// when it is below a hundred and has no leading zero, where this
    /// kind spells date parts at all.
    pub(super) fn date_part(&self, number: &str) -> String {
        match &self.spelling {
            Some(spelling)
                if spelling.in_dates && number.len() <= 2 && !number.starts_with('0') =>
            {
                self.spell_with(spelling, number, spelling.one_in_dates)
            }
            _ => self.write(number),
        }
    }

    fn spell_with(&self, spelling: &Spelling, number: &str, keeps_one: bool) -> String {
        let number = number.trim_start_matches('0');
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return self.write(if number.is_empty() { "0" } else { number });
        }
        let value: Vec<usize> = number.bytes().map(|b| usize::from(b - b'0')).collect();
        // What stands above a million million is one group, however long.
        let low = value.len().min(12);
        let (top, rest) = value.split_at(value.len() - low);
        let mut groups: Vec<&[usize]> = Vec::new();
        if !top.is_empty() {
            groups.push(top);
        }
        let lead = rest.len() % 4;
        if lead > 0 {
            groups.push(&rest[..lead]);
        }
        groups.extend(rest[lead..].chunks(4));
        let count = groups.len();
        let mut out = String::new();
        for (i, group) in groups.iter().enumerate() {
            if group.iter().all(|d| *d == 0) {
                continue;
            }
            if group.len() > 4 {
                // More than Excel has units for: digit by digit.
                out.extend(group.iter().map(|d| self.digits[*d]));
            } else {
                // Zeros passed over since the last digit written.
                let mut skipped = false;
                for (k, digit) in group.iter().enumerate() {
                    if *digit == 0 {
                        skipped = !out.is_empty();
                        continue;
                    }
                    if skipped && spelling.filler {
                        out.push(self.digits[0]);
                    }
                    skipped = false;
                    let unit = group.len() - 1 - k;
                    if unit == 0 || *digit != 1 || keeps_one {
                        out.push(self.digits[*digit]);
                    }
                    if unit > 0 {
                        out.push(spelling.small[unit - 1]);
                    }
                }
            }
            // The groups under the top one are those of ten thousand, a
            // hundred million and a million million.
            let below = count - 1 - i;
            if below > 0 {
                out.push(spelling.large[below - 1]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_spelled_as_each_language_does() {
        let japanese = &EAST_ASIAN[0];
        assert_eq!(japanese.spell("0"), "〇");
        assert_eq!(japanese.spell("110"), "百十");
        assert_eq!(japanese.spell("100010001"), "一億一万一");
        assert_eq!(japanese.spell("10000000000000000"), "一〇〇〇〇兆");
        let chinese = &EAST_ASIAN[3];
        assert_eq!(chinese.spell("1010"), "一千○一十");
        assert_eq!(chinese.spell("100001000"), "一亿一千");
        assert_eq!(chinese.spell("1002003004005"), "一兆○二十亿○三百万四千○五");
        assert_eq!(chinese.date_part("15"), "十五");
        assert_eq!(chinese.date_part("07"), "○七");
        assert_eq!(EAST_ASIAN[4].date_part("15"), "壹拾伍");
        assert_eq!(EAST_ASIAN[2].date_part("15"), "１５");
    }

    #[test]
    fn kept_digits_come_back_as_they_were() {
        let thai = &SCRIPTS[0xD - 2];
        assert_eq!(thai.write(&format!("{}-12", keep("x1"))), "x1-๑๒");
    }
}
