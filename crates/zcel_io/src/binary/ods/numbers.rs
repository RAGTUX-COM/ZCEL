//! Number formats: the elements OpenDocument spells one with
//! (`<number:month/><number:text>/</number:text>...`) as the code Excel
//! has for it, in the very form Excel gives one it reads from an .ods
//! file.

use std::fmt::Write;

use super::super::xml::Node;

/// Excel's longest format code, and the most digits it shows.
const MAX_CODE: usize = 255;
const MAX_DIGITS: usize = 30;

/// The code of a data style; `None` for General. `named` finds the others
/// of the file, which a style's conditions choose from.
pub(super) fn code<'a>(
    style: &'a Node,
    named: &dyn Fn(&str) -> Option<&'a Node>,
) -> Option<String> {
    let own = section(style);
    let maps: Vec<(&str, String)> = style
        .all("style:map")
        .filter_map(|map| {
            let condition = map.get("style:condition")?.trim();
            let condition = condition.strip_prefix("value()")?.trim();
            let other = named(map.get("style:apply-style-name")?)?;
            Some((condition, section(other)))
        })
        .take(3)
        .collect();
    // The conditions Excel's sections have when none is written.
    let usual: &[&str] = match maps.len() {
        1 => &[">=0"],
        2 => &[">0", "<0"],
        _ => &[">0", "<0", "=0"],
    };
    let mut sections = Vec::new();
    if maps.iter().map(|m| m.0).eq(usual.iter().copied()) {
        sections.extend(maps.into_iter().map(|m| m.1));
    } else {
        // Excel has room for two conditions, and the rest.
        for (condition, code) in maps.into_iter().take(2) {
            let condition = condition.replace("!=", "<>");
            let number = condition.trim_start_matches(['<', '>', '=']);
            if number.trim().parse::<f64>().is_ok_and(f64::is_finite) {
                sections.push(format!("[{condition}]{code}"));
            }
        }
    }
    sections.push(own);
    let code = sections.join(";");
    (code != "General" && code.encode_utf16().count() <= MAX_CODE).then_some(code)
}

/// Text as a code has it.
fn text(out: &mut String, text: &str) {
    if !text.is_empty() {
        let _ = write!(out, "\"{}\"", text.replace('"', "\"\\\"\""));
    }
}

fn digits(node: &Node, name: &str) -> Option<usize> {
    Some(
        node.get(name)?
            .parse::<usize>()
            .unwrap_or(0)
            .min(MAX_DIGITS),
    )
}

/// One section: a style without what its conditions choose.
fn section(style: &Node) -> String {
    let kind = style.tag.name.as_str();
    let dated = matches!(kind, "number:date-style" | "number:time-style");
    let mut out = String::new();
    // Hours past 24 are counted on.
    let mut total = style.get("number:truncate-on-overflow") == Some("false");
    let mut elapsed = |code: &str| {
        if std::mem::take(&mut total) {
            format!("[{code}]")
        } else {
            code.to_owned()
        }
    };
    for part in style.nodes() {
        let long = part.get("number:style") == Some("long");
        match part.tag.name.as_str() {
            "number:text" => {
                let words = part.text();
                match words.as_str() {
                    "/" if dated => out.push('/'),
                    "-" if dated => out.push_str("\\-"),
                    // The sign that makes a number a percentage.
                    _ if kind == "number:percentage-style" => {
                        for (i, piece) in words.split('%').enumerate() {
                            if i > 0 {
                                out.push('%');
                            }
                            text(&mut out, piece);
                        }
                    }
                    _ => text(&mut out, &words),
                }
            }
            "number:number" => number(&mut out, part),
            "number:scientific-number" => scientific(&mut out, part),
            "number:fraction" => fraction(&mut out, part),
            "number:currency-symbol" => currency(&mut out, part),
            "number:fill-character" => {
                out.push('*');
                out.push(part.text().chars().next().unwrap_or(' '));
            }
            "number:text-content" => out.push('@'),
            "number:boolean" => out.push_str("General"),
            "number:day" => out.push_str(if long { "dd" } else { "d" }),
            "number:day-of-week" => out.push_str(if long { "dddd" } else { "ddd" }),
            "number:month" => out.push_str(match (part.get("number:textual"), long) {
                (Some("true"), true) => "mmmm",
                (Some("true"), false) => "mmm",
                (_, true) => "mm",
                (_, false) => "m",
            }),
            "number:year" => out.push_str(if long { "yyyy" } else { "yy" }),
            "number:era" => out.push_str(if long { "ggg" } else { "g" }),
            "number:hours" => out.push_str(&elapsed(if long { "hh" } else { "h" })),
            "number:minutes" => out.push_str(&elapsed(if long { "mm" } else { "m" })),
            "number:seconds" => {
                out.push_str(&elapsed(if long { "ss" } else { "s" }));
                let places = digits(part, "number:decimal-places").unwrap_or(0);
                if places > 0 {
                    out.push('.');
                    out.push_str(&"0".repeat(places));
                }
            }
            "number:am-pm" => out.push_str("AM/PM"),
            _ => {}
        }
    }
    if out.is_empty() {
        // Excel's form for a section that shows nothing.
        if kind == "number:text-style" {
            return out;
        }
        out.push_str("General");
    }
    let mut start = String::new();
    if let Some(color) = style
        .child("style:text-properties")
        .and_then(|p| p.get("fo:color"))
        .and_then(color_name)
    {
        let _ = write!(start, "[{color}]");
    }
    if let Some(id) = language(style)
        && out != "General"
    {
        let _ = write!(start, "[$-{id:X}]");
    }
    start + &out
}

fn color_name(rgb: &str) -> Option<&'static str> {
    Some(match rgb.to_ascii_lowercase().as_str() {
        "#000000" => "Black",
        "#0000ff" => "Blue",
        "#00ffff" => "Cyan",
        "#00ff00" => "Green",
        "#ff00ff" => "Magenta",
        "#ff0000" => "Red",
        "#ffffff" => "White",
        "#ffff00" => "Yellow",
        _ => return None,
    })
}

/// The colour a code's name for one stands for.
pub(super) fn color_rgb(name: &str) -> Option<&'static str> {
    [
        "#000000", "#0000ff", "#00ffff", "#00ff00", "#ff00ff", "#ff0000", "#ffffff", "#ffff00",
    ]
    .into_iter()
    .find(|rgb| color_name(rgb).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

fn number(out: &mut String, node: &Node) {
    let whole = digits(node, "number:min-integer-digits");
    let places = digits(node, "number:decimal-places");
    if places.is_none() && whole.unwrap_or(1) <= 1 && node.get("number:grouping") != Some("true") {
        out.push_str("General");
        return;
    }
    let mut code = integer(
        whole.unwrap_or(1),
        node.get("number:grouping") == Some("true"),
    );
    // Text that stands among the digits, by how many are after it.
    let mut inside: Vec<(usize, String)> = node
        .all("number:embedded-text")
        .filter_map(|t| Some((t.get("number:position")?.parse().ok()?, t.text())))
        .take(MAX_DIGITS)
        .collect();
    inside.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    if !inside.is_empty() {
        let digits: Vec<char> = code.chars().collect();
        code.clear();
        let mut left = digits.iter().filter(|c| **c != ',').count();
        let mut inside = inside.into_iter().peekable();
        for c in digits {
            while let Some((_, words)) = inside.next_if(|(at, _)| c != ',' && *at >= left) {
                // Before the first digit there is nothing to stand among.
                if !code.is_empty() {
                    text(&mut code, &words);
                }
            }
            code.push(c);
            if c != ',' {
                left -= 1;
            }
        }
    }
    out.push_str(&code);
    let places = places.unwrap_or(0);
    // Digits a number may do without.
    let kept = match node.get("number:decimal-replacement") {
        Some("") => 0,
        _ => digits(node, "number:min-decimal-places")
            .unwrap_or(places)
            .min(places),
    };
    if places > 0 {
        out.push('.');
        out.push_str(&"0".repeat(kept));
        out.push_str(&"#".repeat(places - kept));
    }
    let mut factor = node
        .get("number:display-factor")
        .and_then(|f| f.parse::<f64>().ok())
        .unwrap_or(1.);
    while (1000. ..1e30).contains(&factor) {
        out.push(',');
        factor /= 1000.;
    }
}

/// The digits before the decimal point, at least `shown` of them.
fn integer(shown: usize, grouped: bool) -> String {
    if !grouped {
        return if shown == 0 {
            "#".into()
        } else {
            "0".repeat(shown)
        };
    }
    let width = shown.max(4);
    let mut out = String::new();
    for left in (0..width).rev() {
        out.push(if left < shown { '0' } else { '#' });
        if left > 0 && left % 3 == 0 {
            out.push(',');
        }
    }
    out
}

fn scientific(out: &mut String, node: &Node) {
    let whole = digits(node, "number:min-integer-digits").unwrap_or(1);
    let step = digits(node, "number:exponent-interval").unwrap_or(1);
    let grouped = node.get("number:grouping") == Some("true");
    if step > whole && !grouped {
        out.push_str(&"#".repeat(step - whole));
    }
    out.push_str(&integer(whole, grouped));
    let places = digits(node, "number:decimal-places").unwrap_or(0);
    let kept = digits(node, "number:min-decimal-places")
        .unwrap_or(places)
        .min(places);
    if places > 0 {
        out.push('.');
        out.push_str(&"0".repeat(kept));
        out.push_str(&"#".repeat(places - kept));
    }
    out.push('E');
    out.push(
        if node.get("number:forced-exponent-sign") == Some("false") {
            '-'
        } else {
            '+'
        },
    );
    let power = digits(node, "number:min-exponent-digits").unwrap_or(1);
    out.push_str(&"0".repeat(power.max(1)));
}

fn fraction(out: &mut String, node: &Node) {
    if let Some(whole) = digits(node, "number:min-integer-digits") {
        out.push_str(&integer(whole, false));
        out.push_str("\\ ");
    }
    let top = digits(node, "number:min-numerator-digits").unwrap_or(1);
    out.push_str(&"?".repeat(top.max(1)));
    out.push('/');
    match node
        .get("number:denominator-value")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v > 0)
    {
        Some(value) => {
            let _ = write!(out, "{value}");
        }
        None => {
            let bottom = digits(node, "number:min-denominator-digits").unwrap_or(1);
            out.push_str(&"?".repeat(bottom.max(1)));
        }
    }
}

fn currency(out: &mut String, node: &Node) {
    let symbol = node.text();
    match language(node) {
        Some(id) if !symbol.contains(['[', ']', '-']) => {
            let _ = write!(out, "[${symbol}-{id:X}]");
        }
        _ => text(out, &symbol),
    }
}

/// The number Windows has for the language and country an element names.
fn language(node: &Node) -> Option<u32> {
    let name = format!(
        "{}-{}",
        node.get("number:language")?,
        node.get("number:country").unwrap_or_default()
    );
    LANGUAGES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&name))
        .map(|(_, id)| *id)
}

/// The language and country a number of Windows' stands for.
pub(super) fn language_name(id: u32) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(_, n)| *n == id)
        .map(|(name, _)| *name)
}

/// Languages by the numbers Windows has for them ([MS-LCID]).
const LANGUAGES: &[(&str, u32)] = &[
    ("ar-AE", 0x3801),
    ("ar-EG", 0x0C01),
    ("ar-SA", 0x0401),
    ("bg-BG", 0x0402),
    ("ca-ES", 0x0403),
    ("cs-CZ", 0x0405),
    ("da-DK", 0x0406),
    ("de-AT", 0x0C07),
    ("de-CH", 0x0807),
    ("de-DE", 0x0407),
    ("de-LI", 0x1407),
    ("de-LU", 0x1007),
    ("el-GR", 0x0408),
    ("en-AU", 0x0C09),
    ("en-CA", 0x1009),
    ("en-GB", 0x0809),
    ("en-IE", 0x1809),
    ("en-IN", 0x4009),
    ("en-NZ", 0x1409),
    ("en-SG", 0x4809),
    ("en-US", 0x0409),
    ("en-ZA", 0x1C09),
    ("es-AR", 0x2C0A),
    ("es-CL", 0x340A),
    ("es-CO", 0x240A),
    ("es-ES", 0x0C0A),
    ("es-MX", 0x080A),
    ("es-PE", 0x280A),
    ("es-US", 0x540A),
    ("et-EE", 0x0425),
    ("eu-ES", 0x042D),
    ("fa-IR", 0x0429),
    ("fi-FI", 0x040B),
    ("fr-BE", 0x080C),
    ("fr-CA", 0x0C0C),
    ("fr-CH", 0x100C),
    ("fr-FR", 0x040C),
    ("fr-LU", 0x140C),
    ("gl-ES", 0x0456),
    ("he-IL", 0x040D),
    ("hi-IN", 0x0439),
    ("hr-HR", 0x041A),
    ("hu-HU", 0x040E),
    ("id-ID", 0x0421),
    ("is-IS", 0x040F),
    ("it-CH", 0x0810),
    ("it-IT", 0x0410),
    ("ja-JP", 0x0411),
    ("kk-KZ", 0x043F),
    ("ko-KR", 0x0412),
    ("lt-LT", 0x0427),
    ("lv-LV", 0x0426),
    ("mk-MK", 0x042F),
    ("ms-MY", 0x043E),
    ("nb-NO", 0x0414),
    ("nl-BE", 0x0813),
    ("nl-NL", 0x0413),
    ("nn-NO", 0x0814),
    ("pl-PL", 0x0415),
    ("pt-BR", 0x0416),
    ("pt-PT", 0x0816),
    ("ro-RO", 0x0418),
    ("ru-RU", 0x0419),
    ("sk-SK", 0x041B),
    ("sl-SI", 0x0424),
    ("sq-AL", 0x041C),
    ("sv-FI", 0x081D),
    ("sv-SE", 0x041D),
    ("th-TH", 0x041E),
    ("tr-TR", 0x041F),
    ("uk-UA", 0x0422),
    ("vi-VN", 0x042A),
    ("zh-CN", 0x0804),
    ("zh-HK", 0x0C04),
    ("zh-SG", 0x1004),
    ("zh-TW", 0x0404),
];

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    /// The codes of styles, the first by what it holds; the others are
    /// there to be chosen.
    fn code_of(xml: &str) -> String {
        let whole = Pull::new(format!("<a>{xml}</a>").as_bytes()).all();
        let list: Vec<&Node> = whole.child("a").unwrap().nodes().collect();
        let named = |name: &str| {
            list.iter()
                .copied()
                .find(|n| n.get("style:name") == Some(name))
        };
        code(list[0], &named).unwrap_or_else(|| "General".into())
    }

    /// Each as Excel read it from an .ods file made with these.
    #[test]
    fn number_formats_are_the_codes_excel_reads() {
        for (inside, code) in [
            (
                r#"number:min-integer-digits="0" number:decimal-places="2""#,
                "#.00",
            ),
            (
                r#"number:min-integer-digits="1" number:decimal-places="2" number:decimal-replacement="""#,
                "0.##",
            ),
            (
                r#"number:min-integer-digits="1" number:decimal-places="4" number:min-decimal-places="1""#,
                "0.0###",
            ),
            (r#"number:min-integer-digits="1""#, "General"),
            (
                r#"number:min-integer-digits="7" number:grouping="true""#,
                "0,000,000",
            ),
            (
                r#"number:min-integer-digits="1" number:decimal-places="2" number:decimal-replacement="--""#,
                "0.00",
            ),
            (r#"number:decimal-places="0""#, "0"),
            (
                r#"number:min-integer-digits="1" number:decimal-places="0" number:grouping="true""#,
                "#,##0",
            ),
            (
                r#"number:min-integer-digits="1" number:decimal-places="1" number:display-factor="1000000""#,
                "0.0,,",
            ),
            (
                r#"number:min-integer-digits="4000000000" number:decimal-places="99999999999999999999""#,
                "000000000000000000000000000000",
            ),
        ] {
            assert_eq!(
                code_of(&format!(
                    "<number:number-style><number:number {inside}/></number:number-style>"
                )),
                code,
                "{inside}"
            );
        }
        for (xml, code) in [
            (
                r#"<number:number-style><number:number number:decimal-places="0" number:min-integer-digits="5"><number:embedded-text number:position="2">-</number:embedded-text></number:number></number:number-style>"#,
                "000\"-\"00",
            ),
            (
                r#"<number:number-style><number:fraction number:min-integer-digits="0" number:min-numerator-digits="1" number:denominator-value="8"/></number:number-style>"#,
                "#\\ ?/8",
            ),
            (
                r#"<number:number-style><number:fraction number:min-numerator-digits="1" number:min-denominator-digits="2"/></number:number-style>"#,
                "?/??",
            ),
            (
                r#"<number:number-style><number:scientific-number number:decimal-places="1" number:min-integer-digits="1" number:min-exponent-digits="3" number:grouping="true"/></number:number-style>"#,
                "#,##0.0E+000",
            ),
            (
                r#"<number:number-style><number:scientific-number number:decimal-places="1" number:min-integer-digits="1" number:min-exponent-digits="1" number:exponent-interval="3"/></number:number-style>"#,
                "##0.0E+0",
            ),
            (
                r#"<number:currency-style><number:currency-symbol number:language="de" number:country="DE">€</number:currency-symbol><number:number number:decimal-places="2" number:min-integer-digits="1"/></number:currency-style>"#,
                "[$€-407]0.00",
            ),
            (
                r#"<number:date-style><number:day number:style="long"/><number:text>.</number:text><number:month number:textual="true" number:style="long"/><number:text> o'clock "x" \ </number:text><number:hours number:style="long"/><number:seconds number:decimal-places="3"/></number:date-style>"#,
                "dd\".\"mmmm\" o'clock \"\\\"\"x\"\\\"\" \\ \"hhs.000",
            ),
            (
                r#"<number:boolean-style><number:boolean/></number:boolean-style>"#,
                "General",
            ),
            (
                r#"<number:text-style><number:text>x</number:text><number:text-content/></number:text-style>"#,
                "\"x\"@",
            ),
            (
                r##"<number:number-style><style:text-properties fo:color="#123456"/><number:number number:min-integer-digits="1"/></number:number-style>"##,
                "General",
            ),
            (
                r#"<number:time-style number:truncate-on-overflow="false"><number:hours/><number:text>:</number:text><number:minutes number:style="long"/></number:time-style>"#,
                "[h]\":\"mm",
            ),
            (
                r#"<number:date-style number:language="en" number:country="US"><number:day-of-week number:style="long"/></number:date-style>"#,
                "[$-409]dddd",
            ),
            (
                r#"<number:date-style><number:year number:style="long"/><number:text>-</number:text><number:month number:style="long"/></number:date-style>"#,
                "yyyy\\-mm",
            ),
            (
                r#"<number:percentage-style><number:number number:decimal-places="1" number:min-integer-digits="1"/><number:text> %</number:text></number:percentage-style>"#,
                "0.0\" \"%",
            ),
            (
                r#"<number:number-style><number:number number:min-integer-digits="1"/><style:map style:condition="value()&gt;100" style:apply-style-name="N"/></number:number-style><number:number-style style:name="N"><number:number number:min-integer-digits="0" number:decimal-places="2"/></number:number-style>"#,
                "[>100]#.00;General",
            ),
            (
                r##"<number:number-style><style:text-properties fo:color="#ff0000"/><number:text>-</number:text><number:number number:decimal-places="0"/><style:map style:condition="value()&gt;=0" style:apply-style-name="N"/></number:number-style><number:number-style style:name="N"><number:number number:min-integer-digits="0" number:decimal-places="2"/></number:number-style>"##,
                "#.00;[Red]\"-\"0",
            ),
        ] {
            assert_eq!(code_of(xml), code, "{xml}");
        }
    }

    /// A style that chooses itself, or text as long as a book.
    #[test]
    fn a_format_out_of_all_proportion_is_general() {
        let style = |text: &str| {
            format!(
                r#"<number:number-style style:name="N"><number:text>{text}</number:text><style:map style:condition="value()&gt;=0" style:apply-style-name="N"/></number:number-style>"#
            )
        };
        assert_eq!(code_of(&style("x")), "\"x\";\"x\"");
        assert_eq!(code_of(&style(&"x".repeat(10_000))), "General");
    }
}
