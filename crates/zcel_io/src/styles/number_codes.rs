//! Number formats as Excel writes them in a stylesheet, which is not how
//! it shows them: a character that stands for itself has a backslash
//! (`\(0\)`), and the dollar is in quotes (`"$"0`). Excel reads a bare
//! dollar as another one, `\$`, so a format with it is not its Currency
//! or Accounting. A format Excel has built in is written by its id, and
//! those of currencies and accounting with their codes as well. All of it
//! was read from files Excel saved.

use std::collections::HashMap;

use super::named::list;
use crate::layout::builtin_format;
use crate::package::{Doc, Tag, children, escape, split_element};

/// The built-in formats whose codes Excel writes out too.
const SPELLED_OUT: [u32; 8] = [5, 6, 7, 8, 41, 42, 43, 44];

/// `code` as Excel writes it. One written so already stays as it is.
pub(crate) fn written(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + 8);
    for (i, section) in sections(code).into_iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        write_section(&mut out, section);
    }
    out
}

/// `code`, as Excel writes it, without the backslashes it does not show
/// in Format Cells: those [`written`] puts back.
pub(crate) fn shown(code: &str) -> String {
    let bare: String = pieces(code)
        .map(|p| p.strip_prefix('\\').filter(|c| !c.is_empty()).unwrap_or(p))
        .collect();
    match written(&bare) == written(code) {
        true => bare,
        false => code.to_owned(),
    }
}

/// How long the piece of `code` at its start is that is one thing: a
/// character, or quoted text, brackets, or a character with the backslash,
/// underscore or star before it.
fn piece(code: &str) -> usize {
    let mut chars = code.char_indices();
    let (_, first) = chars.next().expect("not empty");
    let to = |end: char| code[1..].find(end).map_or(code.len(), |at| at + 2);
    match first {
        '"' => to('"'),
        '[' => to(']'),
        '\\' | '_' | '*' => chars.next().map_or(1, |(at, c)| at + c.len_utf8()),
        c => c.len_utf8(),
    }
}

fn pieces(code: &str) -> impl Iterator<Item = &str> {
    let mut rest = code;
    std::iter::from_fn(move || {
        let (one, after) = (!rest.is_empty()).then(|| rest.split_at(piece(rest)))?;
        rest = after;
        Some(one)
    })
}

fn sections(code: &str) -> Vec<&str> {
    let (mut out, mut start, mut at) = (Vec::new(), 0, 0);
    for one in pieces(code) {
        if one == ";" {
            out.push(&code[start..at]);
            start = at + 1;
        }
        at += one.len();
    }
    out.push(&code[start..]);
    out
}

fn write_section(out: &mut String, section: &str) {
    let is_date = pieces(section).any(|p| {
        let p = p.to_ascii_lowercase();
        ["y", "m", "d", "h", "s"].contains(&p.as_str())
            || p.starts_with("[h")
            || p.starts_with("[m") && p != "[magenta]"
            || p.starts_with("[s")
    });
    let mut before = "";
    let mut rest = section;
    while !rest.is_empty() {
        let (one, after) = rest.split_at(piece(rest));
        let itself = match one {
            "$" => {
                out.push_str("\"$\"");
                (before, rest) = (one, after);
                continue;
            }
            // The sign of an exponent.
            "+" | "-" => !matches!(before, "E" | "e"),
            " " | "(" | ")" | "!" | "^" | "&" | "'" | "~" | "{" | "}" | "<" | "=" | ">" => true,
            "," => is_date,
            // Parts of a second have a point that means something.
            "." => is_date && !after.starts_with('0'),
            _ => matches!(one.chars().next(), Some('€' | '£' | '¥')),
        };
        if itself {
            out.push('\\');
        }
        out.push_str(one);
        (before, rest) = (one, after);
    }
}

/// The stylesheet `xml` with its formats as Excel writes them, or `None`
/// if there is nothing to change. `elsewhere` says whether other parts,
/// those of PivotTables, name its formats too: all are kept then.
pub(super) fn write(xml: &str, elsewhere: bool) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let builtin: HashMap<String, u32> = (1..50)
        .rev()
        .filter_map(|id| Some((written(builtin_format(id)?), id)))
        .collect();
    let formats = list(&doc, "numFmts");
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut own: Vec<(u32, String)> = Vec::new();
    for format in &formats {
        let tag = Tag::parse(format)?;
        let (id, code) = (tag.get("numFmtId")?, written(&tag.get("formatCode")?));
        let number: u32 = id.parse().ok()?;
        let same = own.iter().find(|(_, c)| *c == code).map(|(id, _)| *id);
        let now = builtin.get(&code).copied().or(same).unwrap_or(number);
        ids.insert(id, now.to_string());
        let kept = if elsewhere { number } else { now };
        let spelled = kept >= 50 || SPELLED_OUT.contains(&kept);
        if spelled && !own.iter().any(|(id, _)| *id == kept) {
            own.push((kept, code.clone()));
        }
        if now != kept && SPELLED_OUT.contains(&now) && !own.iter().any(|(id, _)| *id == now) {
            own.push((now, code));
        }
    }
    own.sort_unstable_by_key(|(id, _)| *id);
    let one = |id: u32, code: &str| {
        let code = escape(code);
        format!(r#"<numFmt numFmtId="{id}" formatCode="{code}"/>"#)
    };
    for name in ["cellStyleXfs", "cellXfs", "dxfs"] {
        let Some(at) = doc.children.iter().position(|c| c.name == name) else {
            continue;
        };
        let (tag, _) = split_element(&doc.children[at].xml)?;
        let items = children(&doc.children[at].xml).into_iter().map(|child| {
            if name == "dxfs" {
                return with_written_code(&child.xml);
            }
            let Some((mut tag, inner)) = split_element(&child.xml) else {
                return child.xml;
            };
            match tag.get("numFmtId").and_then(|id| ids.get(&id)) {
                Some(id) => {
                    tag.set("numFmtId", id.clone());
                    tag.to_xml(inner)
                }
                None => child.xml,
            }
        });
        doc.children[at].xml = tag.to_xml(&items.collect::<String>());
    }
    if let Some(at) = doc.children.iter().position(|c| c.name == "numFmts") {
        if own.is_empty() {
            doc.children.remove(at);
        } else {
            let (mut tag, _) = split_element(&doc.children[at].xml)?;
            tag.set("count", own.len().to_string());
            let own: String = own.iter().map(|(id, code)| one(*id, code)).collect();
            doc.children[at].xml = tag.to_xml(&own);
        }
    }
    let out = doc.to_xml();
    (out != xml).then_some(out)
}

/// A differential format with its number format's code as Excel writes it.
fn with_written_code(dxf: &str) -> String {
    for child in children(dxf).into_iter().filter(|c| c.name == "numFmt") {
        if let Some(mut tag) = Tag::parse(&child.xml)
            && let Some(code) = tag.get("formatCode")
        {
            tag.set("formatCode", escape(&written(&code)));
            return dxf.replacen(&child.xml, &tag.to_xml(""), 1);
        }
    }
    dxf.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes given to Excel, and what it then had in the file.
    #[test]
    fn codes_are_written_as_excel_writes_them() {
        for (code, excels) in [
            ("dd.mm.yyyy", r"dd\.mm\.yyyy"),
            ("# ??/16", r"#\ ??/16"),
            ("\"US\"$0", "\"US\"\"$\"0"),
            ("$ 0", "\"$\"\\ 0"),
            ("($0)", "\\(\"$\"0\\)"),
            ("h:mm:ss.00", "h:mm:ss.00"),
            ("[mm]:ss.0", "[mm]:ss.0"),
            ("d mmm, yyyy h:mm AM/PM", r"d\ mmm\,\ yyyy\ h:mm\ AM/PM"),
            ("0%;(0%)", r"0%;\(0%\)"),
            ("0.00E-00", "0.00E-00"),
            ("0,,\"M\"", "0,,\"M\""),
            ("[Red]-0;[Blue]+0", r"[Red]\-0;[Blue]\+0"),
            ("[>=100]0;0.0", "[>=100]0;0.0"),
            ("General \"x\"", "General\\ \"x\""),
            ("_-* 0_-", "_-* 0_-"),
            ("*-0", "*-0"),
            ("[$€-407] 0", r"[$€-407]\ 0"),
            ("(000) 000-0000", r"\(000\)\ 000\-0000"),
            ("yyyy-mm-dd;;(0)", r"yyyy\-mm\-dd;;\(0\)"),
            ("\"$\"\" \"0", "\"$\"\" \"0"),
            ("\"(\" 0 \")\"", "\"(\"\\ 0\\ \")\""),
            ("£0", r"\£0"),
            ("0!", r"0\!"),
            ("m.d", r"m\.d"),
            ("0.0.0", "0.0.0"),
            ("0;$-0", "0;\"$\"\\-0"),
        ] {
            assert_eq!(written(code), excels);
            assert_eq!(written(excels), excels);
            assert_eq!(written(&shown(excels)), excels);
        }
        assert_eq!(shown(r"d\ mmm\,\ yyyy;\(0\)"), "d mmm, yyyy;(0)");
        // A backslash that means something stays.
        for code in [r"0\x", r"\$0", r"0\0", r"d\d"] {
            assert_eq!(shown(code), code);
        }
        // What nobody finished typing is left as it is.
        for code in ["", "\\", "_", "\"a", "[Red", "0;"] {
            assert_eq!(written(code), code);
        }
    }

    #[test]
    fn the_styles_have_excels_ids_and_codes() {
        let accounting = r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#;
        let xml = |formats: &str, xfs: [u32; 5]| {
            let xfs = xfs.map(|id| format!(r#"<xf numFmtId="{id}"/>"#)).concat();
            format!(
                r#"<styleSheet>{formats}<cellXfs count="5">{xfs}</cellXfs><dxfs count="1"><dxf><numFmt numFmtId="164" formatCode="\(0\)"/></dxf></dxfs></styleSheet>"#
            )
        };
        let format = |id: u32, code: &str| {
            format!(r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#, escape(code))
        };
        let given = [
            format(164, accounting),
            format(165, "0.00"),
            format(166, "(0)"),
            format(167, r"\(0\)"),
        ];
        let given = format!(r#"<numFmts count="4">{}</numFmts>"#, given.concat());
        let excels = [
            format(
                44,
                r#"_("$"* #,##0.00_);_("$"* \(#,##0.00\);_("$"* "-"??_);_(@_)"#,
            ),
            format(166, r"\(0\)"),
        ];
        let excels = format!(r#"<numFmts count="2">{}</numFmts>"#, excels.concat());
        let given = xml(&given, [0, 164, 165, 166, 167]);
        let want = xml(&excels, [0, 44, 2, 166, 166]);
        assert_eq!(write(&given, false).as_ref(), Some(&want));
        assert_eq!(write(&want, false), None);
        // A PivotTable goes by the ids there were.
        let kept = write(&given, true).unwrap();
        for id in [44, 164, 165, 166, 167] {
            assert!(kept.contains(&format!("<numFmt numFmtId=\"{id}\"")), "{id}");
        }
    }
}
