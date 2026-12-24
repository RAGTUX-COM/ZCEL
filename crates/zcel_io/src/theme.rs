//! The theme part: read into the book's theme, and written with the
//! book's theme where that is no longer the part's. Of a theme zcel
//! writes its name, its colours and the names of its heading and body
//! fonts, as Excel writes them; the rest of the part (the fonts of other
//! scripts, the effects) stays as the file or a new book has it.

use zcel_core::{Theme, ThemeColors, ThemeFonts};

use crate::Error;
use crate::package::{self, escape};

/// The theme `xml` (a theme part) describes; what it leaves out is as in
/// the theme of a new book.
pub(crate) fn read(xml: &str) -> Theme {
    let mut theme = Theme::office_2013();
    if let Some(name) = name_of(xml, "<a:theme ") {
        theme.name = name;
    }
    if let Some(scheme) = element(xml, "a:clrScheme") {
        let colors = crate::styles::theme_colors(scheme);
        if let Ok(colors) = <[u32; 12]>::try_from(colors) {
            theme.colors = ThemeColors {
                name: name_of(scheme, "<a:clrScheme ").unwrap_or_default(),
                colors,
            };
        }
    }
    if let Some(scheme) = element(xml, "a:fontScheme") {
        let latin = |of: &str| {
            let font = element(scheme, of)?;
            attribute(&font[font.find("<a:latin ")?..], "typeface")
        };
        if let (Some(major), Some(minor)) = (latin("a:majorFont"), latin("a:minorFont")) {
            theme.fonts = ThemeFonts {
                name: name_of(scheme, "<a:fontScheme ").unwrap_or_default(),
                major,
                minor,
            };
        }
    }
    if let Some(name) = name_of(xml, "<a:fmtScheme ") {
        theme.effects = name;
    }
    theme
}

/// The theme part of a workbook that has no theme or only says it is the
/// first there was, Office 2007's, as .xls files do.
pub(crate) fn office_2007() -> String {
    const LABEL: &str = "Office 2007 - 2010";
    let mut theme = Theme::office_2013();
    theme.name = "Office Theme 2007 - 2010".into();
    if let Some(set) = zcel_core::theme::COLOR_SETS
        .iter()
        .find(|s| s.label == LABEL)
    {
        theme.colors = set.into();
        theme.colors.name = LABEL.into();
    }
    if let Some(set) = zcel_core::theme::FONT_SETS
        .iter()
        .find(|s| s.label == LABEL)
    {
        theme.fonts = set.into();
        theme.fonts.name = LABEL.into();
    }
    rewritten(package::OFFICE_2013_THEME, &theme)
}

/// `package` with its theme part saying `theme`, when it says another.
pub(crate) fn with_theme(package: Vec<u8>, theme: &Theme) -> Result<Vec<u8>, Error> {
    crate::patched(&package, |name, xml| {
        if name != package::THEME || read(xml) == *theme {
            return None;
        }
        Some(rewritten(xml, theme))
    })
}

/// The theme part `xml` with the name, colours and fonts of `theme`.
fn rewritten(xml: &str, theme: &Theme) -> String {
    let was = read(xml);
    let mut xml = xml.to_owned();
    if was.name != theme.name {
        xml = with_name(&xml, "<a:theme ", &theme.name);
        // What says which theme of Office's this was.
        if let Some((from, to)) = span(&xml, "<a:extLst>", "</a:extLst>")
            && xml[from..to].contains("themeFamily")
        {
            xml.replace_range(from..to, "<a:extLst/>");
        }
    }
    if was.colors != theme.colors
        && let Some((from, to)) = span(&xml, "<a:clrScheme ", "</a:clrScheme>")
    {
        xml.replace_range(from..to, &color_scheme(&theme.colors));
    }
    if was.fonts != theme.fonts {
        xml = with_name(&xml, "<a:fontScheme ", &theme.fonts.name);
        for (of, typeface) in [
            ("a:majorFont", &theme.fonts.major),
            ("a:minorFont", &theme.fonts.minor),
        ] {
            let Some((from, _)) = span(&xml, &format!("<{of}>"), &format!("</{of}>")) else {
                continue;
            };
            let Some(latin) = xml[from..].find("<a:latin ").map(|i| from + i) else {
                continue;
            };
            let Some(end) = xml[latin..].find("/>").map(|i| latin + i + 2) else {
                continue;
            };
            let font = format!(r#"<a:latin typeface="{}"/>"#, escape(typeface));
            xml.replace_range(latin..end, &font);
        }
    }
    xml
}

/// A colour scheme as Excel writes it: the window's text and background
/// colours by those names where they are black and white.
fn color_scheme(colors: &ThemeColors) -> String {
    const TAGS: [&str; 12] = [
        "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    let one = |i: usize| {
        let (tag, rgb) = (TAGS[i], colors.colors[i]);
        let color = match (tag, rgb) {
            ("dk1", 0x000000) => r#"<a:sysClr val="windowText" lastClr="000000"/>"#.to_owned(),
            ("lt1", 0xFFFFFF) => r#"<a:sysClr val="window" lastClr="FFFFFF"/>"#.to_owned(),
            _ => format!(r#"<a:srgbClr val="{rgb:06X}"/>"#),
        };
        format!("<a:{tag}>{color}</a:{tag}>")
    };
    // Files write the dark colour of each pair first.
    let order = [1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11];
    let all: String = order.into_iter().map(one).collect();
    format!(
        r#"<a:clrScheme name="{}">{all}</a:clrScheme>"#,
        escape(&colors.name)
    )
}

/// Where the first element from `open` to `close` lies in `xml`.
fn span(xml: &str, open: &str, close: &str) -> Option<(usize, usize)> {
    let from = xml.find(open)?;
    let to = xml[from..].find(close)? + from + close.len();
    Some((from, to))
}

/// The first `<name ...>...</name>` of `xml`.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = xml
        .find(&format!("<{name} "))
        .or_else(|| xml.find(&format!("<{name}>")))?;
    let close = format!("</{name}>");
    let end = xml[open..].find(&close)? + open + close.len();
    Some(&xml[open..end])
}

/// The value of attribute `key` of the tag `tag` starts with.
fn attribute(tag: &str, key: &str) -> Option<String> {
    let end = tag.find('>')?;
    let needle = format!(" {key}=\"");
    let from = tag[..end].find(&needle)? + needle.len();
    let to = tag[from..end].find('"')? + from;
    Some(unescape(&tag[from..to]))
}

/// The `name` of the first tag that starts with `open`.
fn name_of(xml: &str, open: &str) -> Option<String> {
    attribute(&xml[xml.find(open)?..], "name")
}

/// `xml` with the `name` of the first tag that starts with `open` set.
fn with_name(xml: &str, open: &str, name: &str) -> String {
    let found = xml.find(open).and_then(|tag| {
        let end = xml[tag..].find('>')? + tag;
        let from = xml[tag..end].find(" name=\"")? + tag + " name=\"".len();
        let to = xml[from..end].find('"')? + from;
        Some((from, to))
    });
    match found {
        Some((from, to)) => format!("{}{}{}", &xml[..from], escape(name), &xml[to..]),
        None => xml.to_owned(),
    }
}

fn unescape(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};

    use super::*;

    #[test]
    fn a_new_books_theme_part_is_the_office_2013_theme() {
        assert_eq!(read(package::OFFICE_2013_THEME), Theme::office_2013());
    }

    #[test]
    fn a_theme_is_written_into_the_part_and_read_back() {
        let facet: Theme = THEMES.iter().find(|t| t.label == "Facet").unwrap().into();
        let xml = rewritten(package::OFFICE_2013_THEME, &facet);
        let read_back = read(&xml);
        // The effects are the part's own still.
        assert_eq!(read_back.effects, Theme::office_2013().effects);
        assert_eq!(
            read_back,
            Theme {
                effects: read_back.effects.clone(),
                ..facet.clone()
            }
        );
        assert!(xml.contains(r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Facet">"#));
        assert!(xml.contains(
            r#"<a:clrScheme name="Facet"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="2C3C43"/></a:dk2><a:lt2><a:srgbClr val="EBEBEB"/></a:lt2><a:accent1><a:srgbClr val="90C226"/></a:accent1>"#
        ));
        assert!(xml.contains(
            r#"<a:fontScheme name="Facet"><a:majorFont><a:latin typeface="Trebuchet MS"/>"#
        ));
        assert!(!xml.contains("themeFamily"));

        // Colours and fonts alone leave the theme its name.
        let mut parts = Theme::office_2013();
        parts.colors = COLOR_SETS
            .iter()
            .find(|s| s.label == "Blue")
            .unwrap()
            .into();
        parts.fonts = FONT_SETS
            .iter()
            .find(|s| s.label == "Arial")
            .unwrap()
            .into();
        let xml = rewritten(package::OFFICE_2013_THEME, &parts);
        assert_eq!(read(&xml), parts);
        assert!(xml.contains("themeFamily"));
        assert!(xml.contains(r#"<a:minorFont><a:latin typeface="Arial"/>"#));
    }
}
