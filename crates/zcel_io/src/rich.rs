//! Rich text in the shared strings. The writer puts a placeholder string
//! in each cell holding rich text; this puts the cell's runs, with their
//! fonts and phonetic guides, in the placeholder's `<si>`.

use std::collections::HashMap;

use zcel_core::{RichText, RunFont, VertAlign};

/// What the writer is given in place of the `index`th rich string: text
/// no cell holds (it is made of private-use characters).
pub(crate) fn placeholder(index: usize) -> String {
    format!("\u{F8FF}zcel-rich-{index}\u{F8FF}")
}

/// The package with each placeholder's string item holding its runs.
/// `themed` says the package keeps the theme of the file the runs were
/// read from; without it a run's font is not named by the theme.
pub(crate) fn with_rich_strings(
    bytes: &[u8],
    riches: &[RichText],
    themed: bool,
) -> Result<Vec<u8>, crate::Error> {
    if riches.is_empty() {
        return Ok(bytes.to_vec());
    }
    let items: HashMap<String, String> = riches
        .iter()
        .enumerate()
        .map(|(i, rich)| {
            let item = format!("<si><t>{}</t></si>", placeholder(i));
            (item, si_xml(rich, themed))
        })
        .collect();
    crate::patched(bytes, |name, xml| {
        (name == "xl/sharedStrings.xml").then(|| {
            let mut out = String::with_capacity(xml.len());
            let mut rest = xml;
            while let Some(i) = rest.find("<si><t>\u{F8FF}") {
                out.push_str(&rest[..i]);
                let end = rest[i..].find("</si>").map_or(rest.len(), |e| i + e + 5);
                let item = &rest[i..end];
                out.push_str(items.get(item).map_or(item, String::as_str));
                rest = &rest[end..];
            }
            out.push_str(rest);
            out
        })
    })
}

/// A `<si>` holding `rich`'s runs and phonetic guides; see
/// [`with_rich_strings`] for `themed`.
pub(crate) fn si_xml(rich: &RichText, themed: bool) -> String {
    let mut out = String::from("<si>");
    for run in &rich.runs {
        out.push_str("<r>");
        if let Some(font) = &run.font {
            out.push_str(&rpr_xml(font, themed));
        }
        out.push_str(&t_xml(&run.text));
        out.push_str("</r>");
    }
    // A guide's font is the writer's first, which every stylesheet has.
    out.push_str(&with_first_font(&rich.phonetic));
    out.push_str("</si>");
    out
}

/// `phonetic` with the font it names (`fontId`) made the first.
pub(crate) fn with_first_font(phonetic: &str) -> String {
    let Some(i) = phonetic.find("fontId=\"") else {
        return phonetic.to_owned();
    };
    let start = i + "fontId=\"".len();
    let len = phonetic[start..].find('"').unwrap_or(0);
    format!("{}0{}", &phonetic[..start], &phonetic[start + len..])
}

/// A run's `<rPr>`, its elements in the order Excel writes them. Out of
/// the file's theme (not `themed`), a font the file named by the theme
/// (`<scheme val="minor"/>`) is named by its family alone: Excel would
/// draw it in the new theme's font, Calibri where it was Aptos.
fn rpr_xml(font: &RunFont, themed: bool) -> String {
    let mut out = String::from("<rPr>");
    if font.bold {
        out.push_str("<b/>");
    }
    if font.italic {
        out.push_str("<i/>");
    }
    if font.strikethrough {
        out.push_str("<strike/>");
    }
    if !font.file_extras.contains("<u ") {
        match font.underline {
            zcel_core::Underline::None => {}
            zcel_core::Underline::Single => out.push_str("<u/>"),
            zcel_core::Underline::Double => out.push_str(r#"<u val="double"/>"#),
            zcel_core::Underline::SingleAccounting => {
                out.push_str(r#"<u val="singleAccounting"/>"#);
            }
            zcel_core::Underline::DoubleAccounting => {
                out.push_str(r#"<u val="doubleAccounting"/>"#);
            }
        }
    }
    if font.vert_align != VertAlign::Baseline {
        out.push_str(&format!(r#"<vertAlign val="{}"/>"#, font.vert_align.name()));
    }
    if let Some(size) = font.size {
        out.push_str(&format!(
            r#"<sz val="{}"/>"#,
            zcel_core::format_general(f64::from(size.points()))
        ));
    }
    if let Some(color) = font.color {
        match color.theme() {
            Some((index, tint)) if tint != 0. => {
                out.push_str(&format!(r#"<color theme="{index}" tint="{tint}"/>"#));
            }
            Some((index, _)) => out.push_str(&format!(r#"<color theme="{index}"/>"#)),
            None => out.push_str(&format!(r#"<color rgb="FF{:06X}"/>"#, color.to_rgb())),
        }
    }
    if let Some(family) = font.family {
        out.push_str(&format!(r#"<rFont val="{}"/>"#, escape(family.name())));
    }
    // The scheme goes with a family that is the theme's font: a run
    // given another family here no longer follows the theme.
    let of_theme = font.family.and_then(|f| f.theme()).filter(|_| themed);
    out.push_str(&without_scheme(&font.file_extras));
    out.push_str(match of_theme {
        Some(zcel_core::ThemeFont::Major) => r#"<scheme val="major"/>"#,
        Some(zcel_core::ThemeFont::Minor) => r#"<scheme val="minor"/>"#,
        None => "",
    });
    out.push_str("</rPr>");
    out
}

/// `extras` without a `<scheme .../>`.
fn without_scheme(extras: &str) -> String {
    let Some(start) = extras.find("<scheme ") else {
        return extras.to_owned();
    };
    let end = extras[start..]
        .find("/>")
        .map_or(extras.len(), |e| start + e + 2);
    format!("{}{}", &extras[..start], &extras[end..])
}

/// `text` with Excel's `_xHHHH_` escapes for control characters but those
/// of `keep`, and for text that looks like one.
pub(crate) fn escape_excel(text: &str, keep: &[char]) -> String {
    let mut escaped = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let looks_escaped = c == '_'
            && i + 6 < chars.len()
            && chars[i + 1] == 'x'
            && chars[i + 6] == '_'
            && chars[i + 2..i + 6].iter().all(char::is_ascii_hexdigit);
        if looks_escaped {
            escaped.push_str("_x005F_");
        } else if (c as u32) < 0x20 && !keep.contains(&c) {
            escaped.push_str(&format!("_x{:04X}_", c as u32));
        } else {
            escaped.push(c);
        }
    }
    escaped
}

/// A `<t>` holding `text`, keeping its spaces.
fn t_xml(text: &str) -> String {
    let escaped = escape_excel(text, &['\t', '\n', '\r']);
    let preserve = text.starts_with(char::is_whitespace)
        || text.ends_with(char::is_whitespace)
        || text.contains(['\n', '\t']);
    format!(
        "<t{}>{}</t>",
        if preserve {
            r#" xml:space="preserve""#
        } else {
            ""
        },
        escape(&escaped)
    )
}

fn escape(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Color, FontFamily, FontSize, TextRun, ThemeFont};

    #[test]
    fn a_runs_underline_is_written_as_it_is_now() {
        let with = |underline| RunFont {
            underline,
            ..RunFont::default()
        };
        for (underline, xml) in [
            (zcel_core::Underline::None, "<rPr></rPr>"),
            (zcel_core::Underline::Single, "<rPr><u/></rPr>"),
            (
                zcel_core::Underline::Double,
                r#"<rPr><u val="double"/></rPr>"#,
            ),
            (
                zcel_core::Underline::SingleAccounting,
                r#"<rPr><u val="singleAccounting"/></rPr>"#,
            ),
            (
                zcel_core::Underline::DoubleAccounting,
                r#"<rPr><u val="doubleAccounting"/></rPr>"#,
            ),
        ] {
            assert_eq!(rpr_xml(&with(underline), true), xml);
        }
    }

    #[test]
    fn runs_are_written_as_excel_writes_them() {
        let rich = RichText {
            runs: vec![
                TextRun {
                    text: "E=mc".into(),
                    font: Some(RunFont {
                        bold: true,
                        size: Some(FontSize::from_points(11.)),
                        color: Some(Color::themed(1, 0., 0)),
                        family: Some(FontFamily::themed(ThemeFont::Minor, "Calibri")),
                        file_extras: r#"<family val="2"/><scheme val="minor"/>"#.into(),
                        ..RunFont::default()
                    }),
                },
                TextRun {
                    text: "2".into(),
                    font: Some(RunFont {
                        vert_align: VertAlign::Superscript,
                        color: Some(Color::rgb(0xFF0000)),
                        ..RunFont::default()
                    }),
                },
                TextRun {
                    text: " & a_x0041_\u{1}".into(),
                    font: None,
                },
            ],
            phonetic: r#"<phoneticPr fontId="3" type="noConversion"/>"#.into(),
        };
        assert_eq!(
            si_xml(&rich, true),
            concat!(
                r#"<si><r><rPr><b/><sz val="11"/><color theme="1"/><rFont val="Calibri"/>"#,
                r#"<family val="2"/><scheme val="minor"/></rPr><t>E=mc</t></r>"#,
                r#"<r><rPr><vertAlign val="superscript"/><color rgb="FFFF0000"/></rPr><t>2</t></r>"#,
                r#"<r><t xml:space="preserve"> &amp; a_x005F_x0041__x0001_</t></r>"#,
                r#"<phoneticPr fontId="0" type="noConversion"/></si>"#
            )
        );
    }

    #[test]
    fn runs_named_by_the_theme_are_named_by_their_family_out_of_its_file() {
        let rich = RichText {
            runs: vec![TextRun {
                text: "x".into(),
                font: Some(RunFont {
                    family: Some(FontFamily::themed(ThemeFont::Minor, "Aptos Narrow")),
                    file_extras: r#"<family val="2"/><scheme val="minor"/>"#.into(),
                    ..RunFont::default()
                }),
            }],
            phonetic: String::new(),
        };
        assert!(si_xml(&rich, true).contains(r#"<scheme val="minor"/>"#));
        // Given a family of its own, the run no longer names the theme.
        let mut own = rich.clone();
        own.runs[0].font.as_mut().unwrap().family = Some(FontFamily::named("Arial"));
        assert!(!si_xml(&own, true).contains("scheme"));
        assert_eq!(
            si_xml(&rich, false),
            r#"<si><r><rPr><rFont val="Aptos Narrow"/><family val="2"/></rPr><t>x</t></r></si>"#
        );
    }
}
