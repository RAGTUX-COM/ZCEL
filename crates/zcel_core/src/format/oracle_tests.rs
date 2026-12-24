//! Number formats against what Excel 365 for Windows showed for the same
//! codes and values. `tools/oracle/windows/make-format-cases.ps1` has
//! Excel show the cases of `tools/oracle/windows/format-cases/` and
//! writes them with its answers into `oracle/`, one file for a family of
//! codes; each test here formats a file's values and compares.

use super::NumberFormat;

/// One code's place in a family: its block, the code as asked, and the
/// code Excel kept for it.
struct Case<'a> {
    block: &'a str,
    code: &'a str,
    kept: &'a str,
}

/// The calendar a code's first language tag names in its third byte.
fn calendar_of(code: &str) -> u32 {
    tag_of(code).map_or(0, |tag| (tag >> 16) & 0xFF)
}

/// The first language tag of a code, when it is a number.
fn tag_of(code: &str) -> Option<u32> {
    let at = code.find("[$-")?;
    let end = code[at..].find(']')?;
    u32::from_str_radix(&code[at + 3..at + end], 16).ok()
}

/// The calendars Excel has and zcel does not: Hebrew, Gregorian with the
/// names of another language, the lunar calendars, Saka and Persian.
fn unknown_calendar(code: &str) -> bool {
    matches!(calendar_of(code), 8..=0xC | 0xE..=0x14 | 0x16)
}

/// Formats every value of a family under its codes and compares with
/// what Excel showed. `differs` names the cases zcel is known to show
/// otherwise, with the reason at its use; they are counted, so that a
/// case that starts to agree is noticed.
fn agree(family: &str, text: &str, differs: impl Fn(&Case, &str) -> bool, known: usize) {
    let (mut block, mut case) = ("", None::<Case>);
    let (mut compared, mut excused) = (0, 0);
    let mut wrong: Vec<String> = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts[0] {
            _ if line.starts_with("=== ") => block = &line[4..],
            "N" => {
                case = Some(Case {
                    block,
                    code: parts[1],
                    kept: parts[2],
                });
            }
            "R" => {
                let case = case.as_ref().expect("a code before its values");
                // Excel refused the code, or the value is text.
                if case.kept == "!" || parts[1].starts_with("s:") {
                    continue;
                }
                let value: f64 = parts[1].parse().expect("a number");
                let (shown, as_text) = (parts[2], parts.get(3).copied().unwrap_or("="));
                // TEXT's answer where it gave one: a cell too narrow for
                // its text shows number signs. TEXT's error for a value
                // no date format takes is the cell's number signs.
                let want = match as_text.strip_prefix("s:") {
                    Some(text) => text,
                    None => shown,
                };
                if differs(case, parts[1]) {
                    excused += 1;
                    continue;
                }
                compared += 1;
                // Excel keeps `[$-1]` and `[$-2]` for the names `ar` and
                // `bg` and goes on showing Arabic and Bulgarian, which
                // those numbers typed do not.
                let kept = match tag_of(case.kept) {
                    Some(1 | 2) => case.code,
                    _ => case.kept,
                };
                for code in [case.code, kept] {
                    let got = NumberFormat::new(code).format(value);
                    if got != want && wrong.len() < 40 {
                        wrong.push(format!("{code} of {}: {got:?}, Excel {want:?}", parts[1]));
                    }
                }
            }
            _ => {}
        }
    }
    assert!(
        wrong.is_empty(),
        "{family}: {} of {compared} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert_eq!(excused, known, "{family}: cases known to differ");
    assert!(compared > 1000, "{family}: {compared} cases compared");
}

#[test]
fn east_asian_numerals_agree_with_excel() {
    // Excel shows `bbbb bb` under a `[DBNum]` tag with characters lost
    // and doubled ("一九〇〇〇〇〇" for 1900 and 00); zcel shows the two
    // years.
    let garbled = |case: &Case, _: &str| case.block == "dates" && case.code.ends_with("bbbb bb");
    agree("dbnum", include_str!("oracle/dbnum.txt"), garbled, 240);
}

#[test]
fn digits_of_other_scripts_agree_with_excel() {
    agree(
        "numerals",
        include_str!("oracle/numerals.txt"),
        |_, _| false,
        0,
    );
}

#[test]
fn calendars_agree_with_excel() {
    agree(
        "calendars",
        include_str!("oracle/calendars.txt"),
        |case, _| unknown_calendar(case.code),
        5434,
    );
    agree("hijri", include_str!("oracle/hijri.txt"), |_, _| false, 0);
}

#[test]
fn names_of_calendars_agree_with_excel_in_every_language() {
    // In the Taiwan calendar Excel shows the short names of days in
    // English for en-SG and es-CU alone, beside Chinese months and long
    // names; zcel shows them in Chinese as for every other language.
    let english_days = |case: &Case, _: &str| matches!(tag_of(case.code), Some(0x44C09 | 0x45C0A));
    agree(
        "calendar-names",
        include_str!("oracle/calendar-names.txt"),
        english_days,
        4,
    );
}

#[test]
fn names_of_every_language_agree_with_excel() {
    agree("names", include_str!("oracle/names.txt"), |_, _| false, 0);
}

/// Fractions, scientific notation, spans of time, minutes among other
/// parts, conditions, the system's date and time, and points and literals
/// in odd places.
#[test]
fn edges_of_codes_agree_with_excel() {
    agree("edges", include_str!("oracle/edges.txt"), |_, _| false, 0);
}

/// A calendar zcel does not know shows Gregorian dates with the names of
/// the tag's language, as every tag did before calendars were read.
#[test]
fn unknown_calendars_fall_back_to_the_gregorian() {
    let mut checked = 0;
    for line in include_str!("oracle/calendars.txt").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts[0] != "N" || !unknown_calendar(parts[1]) {
            continue;
        }
        let tag = tag_of(parts[1]).expect("a tag");
        let plain = parts[1].replacen(
            &format!("[$-{tag:X}]"),
            &format!("[$-{:X}]", 0x10000 | (tag & 0xFFFF)),
            1,
        );
        for value in [1., 61., 45000.5625, 2958465.] {
            assert_eq!(
                NumberFormat::new(parts[1]).format(value),
                NumberFormat::new(plain.as_str()).format(value),
                "{}",
                parts[1]
            );
            checked += 1;
        }
    }
    assert!(checked > 100);
}
