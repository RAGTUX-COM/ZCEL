//! The calendars a number format can ask for other than the Gregorian:
//! a language tag names one in its third byte (`[$-30411]` is the
//! Japanese calendar of eras, `[$-7041E]` the Thai Buddhist one), `B2`
//! before a code asks for the Hijri calendar, and a Japanese tag alone
//! gives `g` and `e` their eras.
//!
//! What each calendar changes is as Excel 365 showed it
//! (`tools/oracle/windows/format-cases/`, the `calendars` and `hijri`
//! families). The calendars Excel knows and zcel does not (Hebrew, the
//! lunar ones, Saka, Persian) show Gregorian dates, as every tag did
//! before.

/// A calendar, as far as it changes what a date shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Calendar {
    #[default]
    Gregorian,
    /// Gregorian years, with the Japanese eras for `g` and `e`: what a
    /// Japanese tag without a calendar gives.
    JapaneseEras,
    /// The Japanese calendar: years of the era everywhere.
    Japanese,
    /// Taiwan's, which Excel in English shows as Gregorian with the year
    /// in full even for `yy`.
    Taiwan,
    /// Korea's Tangun era, 2333 years ahead.
    Korean,
    /// The Thai Buddhist era, 543 years ahead.
    Thai,
    /// The Hijri calendar, counted by rule.
    Hijri,
    /// The Hijri calendar as Saudi Arabia's Um al-Qura tables have it.
    UmAlQura,
}

impl Calendar {
    /// The calendar a tag's third byte names, for a tag of `language`.
    pub(super) fn of_tag(calendar: u8, language: u32) -> Self {
        match calendar {
            0 if language & 0x3FF == 0x11 => Self::JapaneseEras,
            3 => Self::Japanese,
            4 => Self::Taiwan,
            5 => Self::Korean,
            6 => Self::Hijri,
            7 => Self::Thai,
            0x17 => Self::UmAlQura,
            _ => Self::Gregorian,
        }
    }

    /// Whether `g` and `e` show an era.
    pub(super) fn has_eras(self) -> bool {
        matches!(self, Self::JapaneseEras | Self::Japanese)
    }

    /// Whether its years, months and days are those of the Hijri
    /// calendar.
    pub(super) fn is_hijri(self) -> bool {
        matches!(self, Self::Hijri | Self::UmAlQura)
    }
}

/// A Japanese era: the day it began, as days from 1970-01-01, the year
/// it began in, and its name in one letter, one character and in full.
struct Era {
    start: (i64, u32, u32),
    names: [&'static str; 3],
}

const ERAS: [Era; 5] = [
    Era {
        start: (1868, 1, 1),
        names: ["M", "明", "明治"],
    },
    Era {
        start: (1912, 7, 30),
        names: ["T", "大", "大正"],
    },
    Era {
        start: (1926, 12, 25),
        names: ["S", "昭", "昭和"],
    },
    Era {
        start: (1989, 1, 8),
        names: ["H", "平", "平成"],
    },
    Era {
        start: (2019, 5, 1),
        names: ["R", "令", "令和"],
    },
];

/// The era of a Gregorian date: its year in the era, and the era's name
/// in one letter, one character and in full.
pub(super) fn japanese_era(year: i64, month: u32, day: u32) -> (i64, [&'static str; 3]) {
    let era = ERAS
        .iter()
        .rev()
        .find(|era| (year, month, day) >= era.start)
        .unwrap_or(&ERAS[0]);
    (year - era.start.0 + 1, era.names)
}

/// Days from 1970-01-01 to the first day of the Hijri calendar as Excel
/// counts it, the 1st of Muharram of year 1.
const HIJRI_EPOCH: i64 = -492_149;

/// Whether a Hijri year has 355 days: eleven years of each thirty.
fn hijri_leap(year: i64) -> bool {
    (year * 11 + 15).rem_euclid(30) < 11
}

/// The Hijri date of a day, counted from 1970-01-01: thirty years of
/// 10,631 days, months of 30 and 29 days in turn, the last one of 30 in
/// a leap year.
pub(super) fn hijri(day: i64) -> (i64, u32, u32) {
    let days = day - HIJRI_EPOCH;
    let (cycles, mut rest) = (days.div_euclid(10_631), days.rem_euclid(10_631));
    let mut year = cycles * 30 + 1;
    loop {
        let length = if hijri_leap(year) { 355 } else { 354 };
        if rest < length {
            break;
        }
        rest -= length;
        year += 1;
    }
    let mut month = 1;
    for k in 0..11 {
        let length = if k % 2 == 0 { 30 } else { 29 };
        if rest < length {
            break;
        }
        rest -= length;
        month += 1;
    }
    (year, month, rest as u32 + 1)
}

/// The first year of the Um al-Qura tables Excel has, and the day its
/// first month began, counted from 1970-01-01 (the 30th of April 1900).
const UM_AL_QURA_FIRST: (i64, i64) = (1318, -25_448);

/// The months of 30 days of each year from 1318 to 1450, the first month
/// in the lowest bit, read off Excel day by day; the others have 29.
const UM_AL_QURA: [u16; 133] = [
    0x2EA, 0x6E9, 0xED2, 0xEA4, 0xD4A, 0xA96, 0x536, 0xAB5, 0xDAA, 0xBA4, 0xB49, 0xA93, 0x52B,
    0xA57, 0x4B6, 0xAB5, 0x5AA, 0xD55, 0xD2A, 0xA56, 0x4AE, 0x95D, 0x2EC, 0x6D5, 0x6AA, 0x555,
    0x4AB, 0x95B, 0x2BA, 0x575, 0xBB2, 0x764, 0x749, 0x655, 0x2AB, 0x55B, 0xADA, 0x6D4, 0xEC9,
    0xD92, 0xD25, 0xA4D, 0x2AD, 0x56D, 0xB6A, 0xB52, 0xAA5, 0xA4B, 0x497, 0x937, 0x2B6, 0x575,
    0xD6A, 0xD52, 0xA96, 0x92D, 0x25D, 0x4DD, 0xADA, 0x5D4, 0xDA9, 0xD52, 0xAAA, 0x4D6, 0x9B6,
    0x374, 0x769, 0x752, 0x6A5, 0x54B, 0xAAB, 0x55A, 0xAD5, 0xDD2, 0xDA4, 0xD49, 0xA95, 0x52D,
    0xA5D, 0x55A, 0xAD5, 0x6AA, 0x695, 0x52B, 0xA57, 0x4AE, 0x976, 0x56C, 0xB55, 0xAAA, 0xA55,
    0x4AD, 0x95D, 0x2DA, 0x5D9, 0xDB2, 0xBA4, 0xB4A, 0xA55, 0x2B5, 0x575, 0xB6A, 0xBD2, 0xBC4,
    0xB89, 0xA95, 0x52D, 0x5AD, 0xB6A, 0x6D4, 0xDC9, 0xD92, 0xAA6, 0x956, 0x2AE, 0x56D, 0x36A,
    0xB55, 0xAAA, 0x94D, 0x49D, 0x95D, 0x2BA, 0x5B5, 0x5AA, 0xD55, 0xA9A, 0x92E, 0x26E, 0x55D,
    0xADA, 0x6D4, 0x6A5,
];

/// The Um al-Qura date of a day, counted from 1970-01-01. Outside the
/// years of the tables Excel counts by the rule of [`hijri`].
pub(super) fn um_al_qura(day: i64) -> (i64, u32, u32) {
    let (first_year, first_day) = UM_AL_QURA_FIRST;
    let mut rest = day - first_day;
    if rest < 0 {
        return hijri(day);
    }
    for (k, months) in UM_AL_QURA.iter().enumerate() {
        for month in 0..12 {
            let length = if months & (1 << month) != 0 { 30 } else { 29 };
            if rest < length {
                return (first_year + k as i64, month + 1, rest as u32 + 1);
            }
            rest -= length;
        }
    }
    hijri(day)
}

#[cfg(test)]
mod tests {
    use super::super::days_from_civil;
    use super::*;

    #[test]
    fn eras_begin_on_their_days() {
        assert_eq!(japanese_era(1900, 1, 1), (33, ERAS[0].names));
        assert_eq!(japanese_era(1912, 7, 29).0, 45);
        assert_eq!(japanese_era(1912, 7, 30), (1, ERAS[1].names));
        assert_eq!(japanese_era(1989, 1, 7), (64, ERAS[2].names));
        assert_eq!(japanese_era(2019, 5, 1), (1, ERAS[4].names));
    }

    #[test]
    fn um_al_qura_dates_are_excels() {
        let of = |y, m, d| um_al_qura(days_from_civil(y, m, d));
        assert_eq!(of(1900, 5, 29), (1318, 2, 1));
        assert_eq!(of(2024, 2, 28), (1445, 8, 18));
        // The tables end with 1450, and the rule goes on from there.
        assert_eq!(of(2029, 5, 13), (1450, 12, 29));
        assert_eq!(of(2029, 5, 14), hijri(days_from_civil(2029, 5, 14)));
        assert_eq!(of(1900, 1, 1), (1317, 8, 29));
    }

    #[test]
    fn hijri_dates_are_excels() {
        let of = |y, m, d| hijri(days_from_civil(y, m, d));
        assert_eq!(of(2023, 3, 15), (1444, 8, 23));
        assert_eq!(of(1900, 1, 1), (1317, 8, 29));
        assert_eq!(of(1900, 1, 2), (1317, 9, 1));
    }
}
