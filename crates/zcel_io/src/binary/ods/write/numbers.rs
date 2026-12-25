//! Number formats: Excel's codes as the elements OpenDocument spells them
//! with, the other way round from `ods/numbers.rs` and as Excel does it.

use std::fmt::Write;

use super::super::super::model::{attr, text_value};
use super::super::numbers::{color_rgb, language_name};

/// A piece of a section.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    /// A currency's sign and the number Windows has for its country.
    Currency(String, Option<u32>),
    Fill(char),
    /// Digits and what stands among them: `0`, `#`, `?`, `.` and `,`.
    Digit(char),
    /// `E+` or `E-`.
    Power(bool),
    Slash,
    Percent,
    /// `y`, `m`, `d`, `h`, `s`, `g` or `e`, how many, and whether it counts on.
    Date(char, usize, bool),
    /// The parts of a second.
    Part(usize),
    HalfDay,
    General,
    Content,
}

#[derive(Debug, Default)]
struct Section {
    pieces: Vec<Piece>,
    color: Option<&'static str>,
    language: Option<u32>,
    condition: Option<String>,
}

/// The styles that say `code`, the last called `name`: the others are the
/// ones its conditions choose from.
pub(super) fn styles(code: &str, name: &str) -> String {
    let mut sections: Vec<Section> = split(code).iter().map(|s| section(s)).collect();
    let own = sections.pop().unwrap_or_default();
    let usual: &[&str] = match sections.len() {
        1 => &[">=0"],
        2 => &[">0", "<0"],
        _ => &[">0", "<0", "=0"],
    };
    // The text's section takes no numbers, so the two before it take all.
    let said = sections.iter().any(|s| s.condition.is_some());
    let mut out = String::new();
    let mut maps = String::new();
    for (i, section) in sections.iter().enumerate().take(3) {
        let other = format!("{name}P{i}");
        out += &style(section, &other, "");
        let condition = match &section.condition {
            Some(condition) => condition.replace("<>", "!="),
            // One of its own before leaves the rest to this one.
            None if said => (if i == 0 { ">0" } else { "<0" }).to_owned(),
            None => usual[i].to_owned(),
        };
        let _ = write!(
            maps,
            "<style:map{}{}/>",
            attr("style:condition", format!("value(){condition}")),
            attr("style:apply-style-name", other)
        );
    }
    out + &style(&own, name, &maps)
}

/// The sections of a code.
fn split(code: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = code.chars();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if c == ';' && !quoted {
            out.push(String::new());
            continue;
        }
        quoted ^= c == '"';
        let last = out.last_mut().expect("there is always one");
        last.push(c);
        if !quoted && matches!(c, '\\' | '_' | '*') {
            last.extend(chars.next());
        }
    }
    out
}

fn section(code: &str) -> Section {
    let mut out = Section::default();
    let mut rest = code;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let text = |out: &mut Section, text: &str| match out.pieces.last_mut() {
            Some(Piece::Text(last)) => last.push_str(text),
            _ => out.pieces.push(Piece::Text(text.to_owned())),
        };
        rest = after;
        match c {
            '"' => {
                let end = after.find('"').unwrap_or(after.len());
                text(&mut out, &after[..end]);
                rest = after.get(end + 1..).unwrap_or_default();
            }
            '\\' | '_' | '*' => {
                let Some(next) = after.chars().next() else {
                    break;
                };
                match c {
                    '\\' => text(&mut out, next.encode_utf8(&mut [0; 4])),
                    // As wide as a character: Excel writes a space.
                    '_' => text(&mut out, " "),
                    _ => out.pieces.push(Piece::Fill(next)),
                }
                rest = &after[next.len_utf8()..];
            }
            '[' => {
                let end = after.find(']').unwrap_or(after.len());
                bracket(&after[..end], &mut out);
                rest = after.get(end + 1..).unwrap_or_default();
            }
            '0' | '#' | '?' | '.' | ',' => {
                let last = out.pieces.last();
                let counted = matches!(last, Some(Piece::Date('s', ..)));
                let zeros = after.len() - after.trim_start_matches('0').len();
                if c == '.' && counted && zeros > 0 {
                    out.pieces.push(Piece::Part(zeros));
                    rest = &after[zeros..];
                } else if matches!(
                    last,
                    Some(Piece::Date(..) | Piece::Part(_) | Piece::HalfDay)
                ) || (matches!(c, '.' | ',') && dated(&out.pieces))
                {
                    text(&mut out, c.encode_utf8(&mut [0; 4]));
                } else {
                    out.pieces.push(Piece::Digit(c));
                }
            }
            'E' if after.starts_with(['+', '-']) => {
                out.pieces.push(Piece::Power(after.starts_with('+')));
                rest = &after[1..];
            }
            'G' if after.starts_with("eneral") => {
                out.pieces.push(Piece::General);
                rest = &after["eneral".len()..];
            }
            'A' | 'a'
                if after
                    .get(..4)
                    .is_some_and(|t| t.eq_ignore_ascii_case("M/PM"))
                    || after.get(..2).is_some_and(|t| t.eq_ignore_ascii_case("/P")) =>
            {
                out.pieces.push(Piece::HalfDay);
                rest = &after[if after.starts_with('/') { 2 } else { 4 }..];
            }
            _ if "ymdhsgeb".contains(c.to_ascii_lowercase()) => {
                let same = |n: char| n.eq_ignore_ascii_case(&c);
                let count = 1 + after.chars().take_while(|n| same(*n)).count();
                out.pieces
                    .push(Piece::Date(c.to_ascii_lowercase(), count, false));
                rest = &after[count - 1..];
            }
            '%' => out.pieces.push(Piece::Percent),
            '@' => out.pieces.push(Piece::Content),
            '/' if !dated(&out.pieces) && matches!(out.pieces.last(), Some(Piece::Digit(_))) => {
                out.pieces.push(Piece::Slash);
            }
            // After a slash, the number everything is divided by.
            '1'..='9' => out.pieces.push(Piece::Digit(c)),
            _ => text(&mut out, c.encode_utf8(&mut [0; 4])),
        }
    }
    out
}

fn dated(pieces: &[Piece]) -> bool {
    pieces.iter().any(|p| matches!(p, Piece::Date(..)))
}

/// What stands in brackets.
fn bracket(inner: &str, out: &mut Section) {
    if let Some(sign) = inner.strip_prefix('$') {
        let (sign, id) = sign.rsplit_once('-').unwrap_or((sign, ""));
        // More than the language: the calendar and the digits.
        let id = u32::from_str_radix(id, 16).ok().map(|id| id & 0xFFFF);
        if sign.is_empty() {
            out.language = id;
        } else {
            out.pieces.push(Piece::Currency(sign.to_owned(), id));
        }
    } else if inner.starts_with(['<', '>', '=']) {
        out.condition = Some(inner.to_owned());
    } else if let Some(color) = color_rgb(inner) {
        out.color = Some(color);
    } else if let Some(c) = inner.chars().next()
        && inner.chars().all(|n| n.eq_ignore_ascii_case(&c))
        && "hms".contains(c.to_ascii_lowercase())
    {
        let count = inner.len();
        out.pieces
            .push(Piece::Date(c.to_ascii_lowercase(), count, true));
    }
}

fn place(id: Option<u32>) -> String {
    let Some((language, country)) = id.and_then(language_name).and_then(|n| n.split_once('-'))
    else {
        return String::new();
    };
    attr("number:language", language) + &attr("number:country", country)
}

fn words(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!("<number:text>{}</number:text>", text_value(text))
}

fn style(section: &Section, name: &str, maps: &str) -> String {
    let pieces = &section.pieces;
    let has = |f: &dyn Fn(&Piece) -> bool| pieces.iter().any(f);
    let digits = has(&|p| matches!(p, Piece::Digit(_) | Piece::General));
    let sign = pieces.iter().find_map(|p| match p {
        Piece::Currency(_, id) => Some(*id),
        _ => None,
    });
    let dollar = has(&|p| matches!(p, Piece::Text(t) if t.contains('$')));
    let kind = if dated(pieces) || has(&|p| *p == Piece::HalfDay) {
        if has(&|p| matches!(p, Piece::Date('y' | 'd' | 'g' | 'e' | 'b', ..)))
            || months(pieces).contains(&true)
        {
            "date"
        } else {
            "time"
        }
    } else if !digits {
        "text"
    } else if has(&|p| *p == Piece::Percent) {
        "percentage"
    } else if sign.is_some() || dollar {
        "currency"
    } else {
        "number"
    };
    let language = section.language.or(sign.flatten());
    let mut out = format!("<number:{kind}-style{}", attr("style:name", name));
    out += &place(language);
    if has(&|p| matches!(p, Piece::Date(_, _, true))) {
        out += r#" number:truncate-on-overflow="false""#;
    }
    out.push('>');
    if let Some(color) = section.color {
        let _ = write!(out, r#"<style:text-properties fo:color="{color}"/>"#);
    }
    out += &if matches!(kind, "date" | "time") {
        moments(pieces)
    } else {
        amounts(pieces, kind == "currency")
    };
    let _ = write!(out, "{maps}</number:{kind}-style>");
    out
}

/// Which of the `m` are months and not minutes, in their order: minutes
/// stand after hours or before seconds.
fn months(pieces: &[Piece]) -> Vec<bool> {
    let dates: Vec<(char, usize, bool)> = pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Date(c, n, on) => Some((*c, *n, *on)),
            _ => None,
        })
        .collect();
    (0..dates.len())
        .filter(|i| dates[*i].0 == 'm')
        .map(|i| {
            let (_, count, on) = dates[i];
            let hours = i > 0 && dates[i - 1].0 == 'h';
            let seconds = dates.get(i + 1).is_some_and(|d| d.0 == 's');
            count > 2 || !(on || hours || seconds)
        })
        .collect()
}

fn moments(pieces: &[Piece]) -> String {
    let mut months = months(pieces).into_iter();
    let mut out = String::new();
    for (i, piece) in pieces.iter().enumerate() {
        let long = |long: bool| if long { r#" number:style="long""# } else { "" };
        match piece {
            Piece::Text(t) | Piece::Currency(t, _) => out += &words(t),
            Piece::Percent => out += &words("%"),
            Piece::Slash => out += &words("/"),
            Piece::Digit(c) => out += &words(c.encode_utf8(&mut [0; 4])),
            Piece::HalfDay => out += "<number:am-pm/>",
            Piece::Date(c, count, _) => {
                let count = *count;
                out += &match c {
                    'd' if count > 2 => format!("<number:day-of-week{}/>", long(count > 3)),
                    'd' => format!("<number:day{}/>", long(count == 2)),
                    'm' if months.next() == Some(true) => format!(
                        "<number:month{}{}/>",
                        long(count == 2 || count == 4),
                        if count > 2 {
                            r#" number:textual="true""#
                        } else {
                            ""
                        }
                    ),
                    'm' => format!("<number:minutes{}/>", long(count > 1)),
                    'h' => format!("<number:hours{}/>", long(count > 1)),
                    's' => {
                        let part = match pieces.get(i + 1) {
                            Some(Piece::Part(places)) => attr("number:decimal-places", places),
                            _ => String::new(),
                        };
                        format!("<number:seconds{}{part}/>", long(count > 1))
                    }
                    'g' => format!("<number:era{}/>", long(count > 2)),
                    _ => format!("<number:year{}/>", long(count > 2 || *c == 'e')),
                };
            }
            Piece::Part(_) | Piece::General | Piece::Content | Piece::Fill(_) | Piece::Power(_) => {
            }
        }
    }
    out
}

/// Whether the piece belongs to the number and not to what is around it.
fn counts(piece: &Piece) -> bool {
    matches!(piece, Piece::Digit(_) | Piece::Power(_) | Piece::Slash)
}

fn amounts(pieces: &[Piece], currency: bool) -> String {
    let first = pieces.iter().position(counts).unwrap_or(pieces.len());
    let last = pieces.iter().rposition(counts).map_or(first, |i| i + 1);
    let mut out = String::new();
    for piece in &pieces[..first] {
        out += &beside(piece, currency);
    }
    if first < last {
        out += &number(&pieces[first..last]);
    }
    for piece in &pieces[last..] {
        out += &beside(piece, currency);
    }
    out
}

fn beside(piece: &Piece, currency: bool) -> String {
    match piece {
        // Excel's own sign for the dollar is one with no country.
        Piece::Text(t) if currency && t.contains('$') => {
            let (before, after) = t.split_once('$').unwrap_or((t, ""));
            let sign = "<number:currency-symbol>$</number:currency-symbol>";
            words(before) + sign + &words(after)
        }
        Piece::Text(t) => words(t),
        Piece::Currency(sign, id) => format!(
            "<number:currency-symbol{}>{}</number:currency-symbol>",
            place(*id),
            text_value(sign)
        ),
        Piece::Fill(c) => format!(
            "<number:fill-character>{}</number:fill-character>",
            text_value(c.encode_utf8(&mut [0; 4]))
        ),
        Piece::Percent => words("%"),
        Piece::General => r#"<number:number number:min-integer-digits="1"/>"#.into(),
        Piece::Content => "<number:text-content/>".into(),
        _ => String::new(),
    }
}

fn number(pieces: &[Piece]) -> String {
    let digits = |list: &[Piece]| -> Vec<char> {
        list.iter()
            .filter_map(|p| match p {
                Piece::Digit(c) => Some(*c),
                _ => None,
            })
            .collect()
    };
    let zeros = |list: &[char]| list.iter().filter(|c| **c == '0').count();
    let holds = |list: &[char]| list.iter().filter(|c| matches!(c, '0' | '#' | '?')).count();
    if let Some(slash) = pieces.iter().position(|p| *p == Piece::Slash) {
        // `# ?/?`: what stands before the space is the whole number.
        let gap = pieces[..slash].iter().rposition(|p| !counts(p));
        let top = digits(&pieces[gap.map_or(0, |g| g + 1)..slash]);
        let bottom = digits(&pieces[slash + 1..]);
        let mut out = String::from("<number:fraction");
        if let Some(gap) = gap {
            let whole = zeros(&digits(&pieces[..gap]));
            out += &attr("number:min-integer-digits", whole);
        }
        out += &attr("number:min-numerator-digits", holds(&top).max(1));
        let value: String = bottom.iter().collect();
        out += &match value.parse::<u32>() {
            Ok(value) if value > 0 => attr("number:denominator-value", value),
            _ => {
                let count = holds(&bottom).clamp(1, 9);
                attr("number:min-denominator-digits", count)
                    + &attr("number:max-denominator-value", "9".repeat(count))
            }
        };
        return out + "/>";
    }
    let power = pieces.iter().position(|p| matches!(p, Piece::Power(_)));
    let main = &pieces[..power.unwrap_or(pieces.len())];
    let point = main.iter().position(|p| *p == Piece::Digit('.'));
    let whole = &main[..point.unwrap_or(main.len())];
    let after = digits(&main[point.map_or(main.len(), |p| p + 1)..]);
    let mut own = digits(whole);
    // Commas after the last digit divide by a thousand each.
    let trailing = |list: &[char]| list.iter().rev().take_while(|c| **c == ',').count();
    let mut thousands = trailing(&after);
    if point.is_none() {
        thousands = trailing(&own);
        own.truncate(own.len() - thousands);
    }
    let (places, kept) = (holds(&after), zeros(&after));
    let mut out = attr("number:decimal-places", places);
    out += &attr("number:min-decimal-places", kept);
    let least = own
        .iter()
        .position(|c| *c == '0')
        .map_or(0, |at| holds(&own[at..]));
    out += &attr("number:min-integer-digits", least);
    if own.contains(&',') {
        out += r#" number:grouping="true""#;
    }
    if let Some(power) = power {
        let exponent = zeros(&digits(&pieces[power + 1..])).max(1);
        out += &attr("number:min-exponent-digits", exponent);
        out += &attr("number:exponent-interval", holds(&own).max(1));
        let signed = pieces[power] == Piece::Power(true);
        out += &attr("number:forced-exponent-sign", signed);
        return format!("<number:scientific-number{out}/>");
    }
    if places > 0 && kept == 0 {
        out += r#" number:decimal-replacement="""#;
    }
    if thousands > 0 {
        let factor = 10_u64.pow(3 * thousands.min(6) as u32);
        out += &attr("number:display-factor", factor);
    }
    // Text among the digits, by how many of them come after it.
    let mut inside = Vec::new();
    let mut left = holds(&own);
    for piece in whole {
        match piece {
            Piece::Digit('0' | '#' | '?') => left -= 1,
            Piece::Text(t) => inside.push((left, t)),
            _ => {}
        }
    }
    if inside.is_empty() {
        return format!("<number:number{out}/>");
    }
    let mut texts = String::new();
    for (at, text) in inside.into_iter().rev() {
        let _ = write!(
            texts,
            r#"<number:embedded-text number:position="{at}">{}</number:embedded-text>"#,
            text_value(text)
        );
    }
    format!("<number:number{out}>{texts}</number:number>")
}

#[cfg(test)]
mod tests {
    use super::super::super::super::xml::Pull;
    use super::super::super::numbers::code;
    use super::*;

    fn back(written: &str) -> String {
        let whole = Pull::new(format!("<a>{written}</a>").as_bytes()).all();
        let list = whole.child("a").unwrap();
        let named = |name: &str| list.nodes().find(|n| n.get("style:name") == Some(name));
        code(named("N1").unwrap(), &named).unwrap_or_else(|| "General".into())
    }

    /// Codes, and how Excel has them after it saved and opened the file.
    #[test]
    fn codes_come_back_as_they_do_through_excel() {
        for (code, excels) in [
            ("General", "General"),
            (";;;", ";;;"),
            ("0;;", "0;;"),
            ("0;-0;;@", "0;\"-\"0;;@"),
            ("0.00;[Red]-0.00", "0.00;[Red]\"-\"0.00"),
            (
                "[>100]0.0;[<=5]\"low\";General",
                "[>100]0.0;[<=5]\"low\";General",
            ),
            ("[Blue][>=10]0;0.0", "[>=10][Blue]0;0.0"),
            ("# ?/?", "#\\ ?/?"),
            ("# ??/??", "#\\ ??/??"),
            ("?/8", "?/8"),
            ("0.0##", "0.0##"),
            ("#.##", "#.##"),
            ("#,##0,", "#,##0,"),
            ("#,##0.0,,\"M\"", "#,##0.0,,\"M\""),
            ("##0.0E+0", "##0.0E+0"),
            ("0.00E-00", "0.00E-00"),
            ("000-00-0000", "000\"-\"00\"-\"0000"),
            ("(000) 000-0000", "\"(\"000\") \"000\"-\"0000"),
            ("0\"x\"0", "0\"x\"0"),
            ("[$€-407] #,##0.00", "[$-407][$€-407]\" \"#,##0.00"),
            ("[$-409]mmmm d, yyyy", "[$-409]mmmm\" \"d\", \"yyyy"),
            (
                "yyyy-mm-dd hh:mm:ss.000",
                "yyyy\\-mm\\-dd\" \"hh\":\"mm\":\"ss.000",
            ),
            ("[mm]:ss", "[mm]\":\"ss"),
            ("[h]:mm:ss", "[h]\":\"mm\":\"ss"),
            ("h:mm AM/PM", "h\":\"mm\" \"AM/PM"),
            ("d.m.yy", "d\".\"m\".\"yy"),
            ("m/d/yyyy", "m/d/yyyy"),
            ("\"n: \"@", "\"n: \"@"),
            ("@", "@"),
            ("0%;[Red]-0%", "0%;[Red]\"-\"0%"),
            ("0.0\"%\"", "0.0\"%\""),
            (
                "$#,##0_);[Red]($#,##0)",
                "\"$\"#,##0\" \";[Red]\"(\"\"$\"#,##0\")\"",
            ),
        ] {
            let written = styles(code, "N1");
            assert_eq!(back(&written), excels, "{code}\n{written}");
        }
    }

    #[test]
    fn codes_that_make_no_sense_are_still_styles() {
        for code in [
            "", "[", "\"", "\\", "/", "E+", "0/", "..", ",", "[$", "*", "_", ";;;;;;", "s.", "ü[h",
        ] {
            let _ = back(&styles(code, "N1"));
        }
    }
}
