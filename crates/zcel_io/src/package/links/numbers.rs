//! The numbers formulas in a package's parts call linked workbooks by
//! (`[1]Sheet1!A1`): found, and changed when the links close ranks.
//!
//! Formulas are the text of the elements that hold them and of the
//! attributes that do, such as a control's linked cell. Other text may say
//! the same and mean nothing by it, and stays as it is.

use std::cell::RefCell;
use std::collections::HashSet;

use quick_xml::escape::{escape, partial_escape, unescape};
use zcel_core::formula::map_external_books;

/// Elements whose text is a formula, by the name after the prefix.
fn holds_formula(element: &str) -> bool {
    let name = element.rsplit(':').next().unwrap_or(element);
    matches!(
        name,
        "f" | "definedName"
            | "formula"
            | "formula1"
            | "formula2"
            | "oldFormula"
            | "calculatedColumnFormula"
            | "totalsRowFormula"
    ) || name.starts_with("Fmla")
}

/// Attributes whose text is one.
fn is_formula(attribute: &str) -> bool {
    let name = attribute.rsplit(':').next().unwrap_or(attribute);
    matches!(
        name,
        "formula" | "macro" | "textlink" | "linkedCell" | "listFillRange" | "link" | "refersTo"
    ) || name.starts_with("fmla")
}

/// `text`, which stands in XML, with what its formula calls the workbooks
/// changed as `to` says, not yet as XML has it; `None` when nothing
/// changes.
fn formula(text: &str, to: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    // A sheet's name or a workbook's stands in brackets.
    if !text.contains('[') || !text.contains('!') {
        return None;
    }
    let plain = unescape(text).ok()?;
    // The item of an OLE or DDE link, which may be any text in quotes.
    if let Some((book, item)) = plain
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .filter(|(book, item)| place(book).is_some() && item.starts_with("!'"))
    {
        let new = to(book).filter(|new| new != book)?;
        return Some(format!("[{new}]{item}"));
    }
    let changed = RefCell::new(false);
    let out = map_external_books(&plain, &|book| {
        let new = to(book).filter(|new| new != book)?;
        *changed.borrow_mut() = true;
        Some(new)
    });
    changed.into_inner().then_some(out)
}

/// Where a tag that starts at `at` ends, after its `>`.
fn tag_end(xml: &str, at: usize) -> Option<usize> {
    let rest = &xml[at..];
    let past = |mark: &str| rest.find(mark).map(|i| at + i + mark.len());
    if rest.starts_with("<!--") {
        return past("-->");
    }
    if rest.starts_with("<![CDATA[") {
        return past("]]>");
    }
    if rest.starts_with("<?") {
        return past("?>");
    }
    let mut quote = None;
    for (i, b) in rest.bytes().enumerate() {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), b) if q == b => quote = None,
            (None, b'>') => return Some(at + i + 1),
            _ => {}
        }
    }
    None
}

/// `xml` with what its formulas call other workbooks changed as `to` says;
/// `None` when nothing changes.
pub(in crate::package) fn mapped(xml: &str, to: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut copied = 0;
    let mut put = |from: usize, end: usize, new: &str| {
        out.push_str(&xml[copied..from]);
        out.push_str(new);
        copied = end;
    };
    let mut at = xml.find('<')?;
    while let Some(end) = tag_end(xml, at) {
        let tag = &xml[at + 1..end - 1];
        if tag.contains('[') && !tag.starts_with(['!', '?', '/']) {
            attributes(tag, &mut |name, from, until| {
                if is_formula(name)
                    && let Some(new) = formula(&tag[from..until], to)
                {
                    put(at + 1 + from, at + 1 + until, &escape(&new));
                }
            });
        }
        let next = xml[end..].find('<').map_or(xml.len(), |i| end + i);
        let element = tag.split([' ', '\n', '\t', '\r']).next();
        if holds_formula(element.unwrap_or_default())
            && let Some(new) = formula(&xml[end..next], to)
        {
            // Quotes stand as they are, as Excel writes them.
            put(end, next, &partial_escape(&new));
        }
        if next == xml.len() {
            break;
        }
        at = next;
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&xml[copied..]);
    Some(out)
}

/// Calls `found` with the name of each attribute of a tag and where its
/// value starts and ends.
fn attributes(tag: &str, found: &mut dyn FnMut(&str, usize, usize)) {
    let mut at = 0;
    while let Some(equals) = tag[at..].find('=').map(|i| at + i) {
        let name = tag[at..equals].trim_end();
        let name = name.rsplit([' ', '\n', '\t', '\r']).next().unwrap_or(name);
        let rest = &tag[equals + 1..];
        let open = equals + 1 + (rest.len() - rest.trim_start().len());
        let Some(quote) = tag[open..]
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
        else {
            return;
        };
        let Some(close) = tag[open + 1..].find(quote).map(|i| open + 1 + i) else {
            return;
        };
        found(name, open + 1, close);
        at = close + 1;
    }
}

/// What the formulas of a part call the workbooks they read.
pub(in crate::package) fn named_in(xml: &str) -> HashSet<String> {
    let out = RefCell::new(HashSet::new());
    let _ = mapped(xml, &|book| {
        out.borrow_mut().insert(book.to_owned());
        None
    });
    out.into_inner()
}

/// The place of the link a formula calls by its number.
pub(in crate::package) fn place(book: &str) -> Option<usize> {
    let digits = !book.is_empty() && book.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| book.parse::<usize>().ok()?.checked_sub(1))?
}

/// Whether a part is XML by its name. Older drawings, which hold the
/// links of controls, have an ending of their own.
pub(in crate::package) fn is_xml(part: &str) -> bool {
    let part = part.to_ascii_lowercase();
    part.ends_with(".xml") || part.ends_with(".vml")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The links' places changed to the `to` of each, from 0.
    fn renumbered(xml: &str, to: &[usize]) -> Option<String> {
        mapped(xml, &|book| Some((to.get(place(book)?)? + 1).to_string()))
    }

    #[test]
    fn every_formula_of_a_part_is_renumbered_and_no_other_text() {
        let to = [0, 0, 1];
        for (xml, expected) in [
            // Excel leaves the quotes of a sheet's name as they are.
            (
                r#"<c:f>[2]Sheet1!$A$1+'[3]My "x" S'!B2</c:f>"#,
                Some(r#"<c:f>[1]Sheet1!$A$1+'[2]My "x" S'!B2</c:f>"#),
            ),
            (
                r#"<f t="n">[3]!Rate&amp;"[3]Data!A1"</f><v>[3]Data!A1</v>"#,
                Some(r#"<f t="n">[2]!Rate&amp;"[3]Data!A1"</f><v>[3]Data!A1</v>"#),
            ),
            (
                "<calculatedColumnFormula>T[[#This Row],[a]]*[3]Data!A1</calculatedColumnFormula>",
                Some(
                    "<calculatedColumnFormula>T[[#This Row],[a]]*[2]Data!A1</calculatedColumnFormula>",
                ),
            ),
            (
                "<x:FmlaLink>[3]Data!$A$1</x:FmlaLink><x:FmlaMacro>[0]!Go</x:FmlaMacro>",
                Some("<x:FmlaLink>[2]Data!$A$1</x:FmlaLink><x:FmlaMacro>[0]!Go</x:FmlaMacro>"),
            ),
            (
                r#"<control fmlaLink='[3]Data!A1' name="[3]Data!A1"/>"#,
                Some(r#"<control fmlaLink='[2]Data!A1' name="[3]Data!A1"/>"#),
            ),
            (
                r#"<xdr:sp macro="[3]!Go" textlink="[3]Data!$A$1"><a:t>[3]Data!A1</a:t></xdr:sp>"#,
                Some(
                    r#"<xdr:sp macro="[2]!Go" textlink="[2]Data!$A$1"><a:t>[3]Data!A1</a:t></xdr:sp>"#,
                ),
            ),
            (
                r#"<oleObject progId="Excel.Sheet.12" link="[3]!''''" oleUpdate="OLEUPDATE_ALWAYS"/>"#,
                Some(
                    r#"<oleObject progId="Excel.Sheet.12" link="[2]!&apos;&apos;&apos;&apos;" oleUpdate="OLEUPDATE_ALWAYS"/>"#,
                ),
            ),
            (
                "<f>[3]!'!Sheet1!R1C1'</f>",
                Some("<f>[2]!'!Sheet1!R1C1'</f>"),
            ),
            (
                r#"<s v="[3]Data!A1"/><t>[3]Data!A1</t><!-- <f>[3]Data!A1</f> -->"#,
                None,
            ),
            ("<f>[1]Data!A1</f>", None),
            ("<f>T[3]</f>", None),
        ] {
            assert_eq!(renumbered(xml, &to).as_deref(), expected, "{xml}");
        }
    }

    #[test]
    fn a_part_of_nothing_but_links_takes_no_time() {
        let many = format!("<f>{}</f>", "[2]!A+".repeat(200_000));
        let started = std::time::Instant::now();
        assert!(renumbered(&many, &[0, 0]).is_some());
        assert_eq!(named_in(&many).len(), 1);
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
        for cut in ["<", "<f", "<f a", "<f a=", "<f a='[1]", "[1]", "", "<!--"] {
            assert_eq!(renumbered(cut, &[1]), None, "{cut}");
        }
    }
}
