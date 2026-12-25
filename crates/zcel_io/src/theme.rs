//! The theme part: read into the book's theme, and written with the
//! book's theme where that is no longer the part's. The colours are
//! written as Excel writes them; the fonts, the effects and what follows
//! them are kept as the text of the part they come from, a file's or one
//! of the built-in ones (`theme/sets.rs`), so that a theme applied leaves
//! nothing of the one before.

mod sets;

use std::sync::Arc;

use zcel_core::{Picture, Theme, ThemeColors, ThemeEffects, ThemeFonts};

pub use sets::{EFFECT_LABELS, effect_sets, effects_picture, font_set, own_fonts, preset};

use crate::package::{self, Tag, children, escape};

/// Finds the picture a theme part names by a relationship.
pub(crate) type Pictures<'a> = &'a mut dyn FnMut(&str) -> Option<Arc<Picture>>;

/// The theme `xml` (a theme part) describes, without its pictures; what
/// it leaves out is as in the theme of a new book.
pub(crate) fn read(xml: &str) -> Theme {
    read_with(xml, &mut |_| None)
}

/// As [`read`], with the pictures its effects fill with.
pub(crate) fn read_with(xml: &str, pictures: Pictures<'_>) -> Theme {
    let mut theme = Theme::office_2013();
    let root = xml.find("<a:theme ").and_then(|at| Tag::parse(&xml[at..]));
    let own = |text: &str| -> Arc<str> { with_namespaces(text, root.as_ref()).into() };
    if let Some(name) = name_of(xml, "<a:theme ") {
        theme.name = name;
    }
    if let Some(colors) = element(xml, "a:clrScheme").and_then(colors_of) {
        theme.colors = colors;
    }
    if let Some(scheme) = element(xml, "a:fontScheme")
        && let Some(fonts) = fonts_of(scheme)
    {
        theme.fonts = ThemeFonts {
            scheme: Some(own(scheme)),
            ..fonts
        };
    }
    if let Some(scheme) = element(xml, "a:fmtScheme") {
        theme.effects = effects_of(own(scheme), pictures);
    }
    if let Some((from, to)) = rest_span(xml) {
        let parts = format!("<rest>{}</rest>", &xml[from..to]);
        let parts = children(&parts);
        theme.rest = Some(
            parts
                .iter()
                .map(|c| own(&c.xml).to_string())
                .collect::<String>()
                .into(),
        );
    }
    theme
}

/// The colours of the `a:clrScheme` element `scheme`.
pub(crate) fn colors_of(scheme: &str) -> Option<ThemeColors> {
    Some(ThemeColors {
        name: name_of(scheme, "<a:clrScheme ").unwrap_or_default(),
        colors: crate::styles::theme_colors(scheme).try_into().ok()?,
    })
}

/// The fonts of the `a:fontScheme` element `scheme`, by their names.
pub(crate) fn fonts_of(scheme: &str) -> Option<ThemeFonts> {
    let latin = |of: &str| {
        let font = element(scheme, of)?;
        attribute(&font[font.find("<a:latin ")?..], "typeface")
    };
    Some(ThemeFonts {
        name: name_of(scheme, "<a:fontScheme ").unwrap_or_default(),
        major: latin("a:majorFont")?,
        minor: latin("a:minorFont")?,
        scheme: None,
    })
}

/// The effects of the `a:fmtScheme` element `scheme`.
fn effects_of(scheme: Arc<str>, pictures: Pictures<'_>) -> ThemeEffects {
    let mut found: Vec<(String, Arc<Picture>)> = Vec::new();
    for at in scheme.split(":embed=\"").skip(1) {
        let Some((id, _)) = at.split_once('"') else {
            continue;
        };
        if !found.iter().any(|(known, _)| known == id)
            && let Some(picture) = pictures(id)
        {
            found.push((id.to_owned(), picture));
        }
    }
    ThemeEffects {
        name: name_of(&scheme, "<a:fmtScheme ").unwrap_or_default(),
        looks: package::shapes::effect_looks(&scheme).map(Arc::new),
        pictures: found,
        scheme: Some(scheme),
    }
}

/// The `a:effectLst` of the effects that shapes ask for by the number `at`
/// (from 1), as written: `None` where they have none, or where that is an
/// effect of another kind or takes a picture along. Effects of which only
/// the name is known are written as a new book's, and so read as those.
pub(crate) fn effect_list(effects: &ThemeEffects, at: usize) -> Option<&str> {
    let scheme = match &effects.scheme {
        Some(scheme) => scheme,
        None => package::OFFICE_2013_THEME,
    };
    let styles = element(scheme, "a:effectStyleLst")?;
    let style = styles.split("<a:effectStyle>").nth(at.max(1))?;
    element(style, "a:effectLst").filter(|list| !list.contains(":embed="))
}

/// `xml`, an element of a part whose root is `root`, declaring for itself
/// the namespaces it takes from there, but for DrawingML's own.
fn with_namespaces(xml: &str, root: Option<&Tag>) -> String {
    let mut out = xml.to_owned();
    for (key, value) in root.into_iter().flat_map(|r| &r.attrs) {
        let Some(prefix) = key.strip_prefix("xmlns:").filter(|p| *p != "a") else {
            continue;
        };
        let used = xml.contains(&format!("<{prefix}:")) || xml.contains(&format!(" {prefix}:"));
        if used && !xml.contains(&format!("{key}=\"")) {
            let name = out.find([' ', '>', '/']).unwrap_or(out.len());
            out.insert_str(name, &format!(" {key}=\"{value}\""));
        }
    }
    out
}

/// Where what follows the schemes lies in a theme part.
fn rest_span(xml: &str) -> Option<(usize, usize)> {
    const SCHEMES: &str = "</a:themeElements>";
    let from = xml.find(SCHEMES)? + SCHEMES.len();
    let to = xml.rfind("</a:theme>").filter(|to| *to >= from)?;
    Some((from, to))
}

/// The whole theme part of `theme`; what it does not say is as in the
/// theme of a new book.
pub(crate) fn part(theme: &Theme) -> String {
    let mut theme = theme.clone();
    if theme.rest.is_none() {
        theme.rest = read(package::OFFICE_2013_THEME).rest;
    }
    rewritten(package::OFFICE_2013_THEME, &theme)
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

/// The theme part `xml` saying `theme`: what `theme` does not know of
/// itself stays as the part has it.
pub(crate) fn rewritten(xml: &str, theme: &Theme) -> String {
    let was = read(xml);
    let mut xml = xml.to_owned();
    if was.name != theme.name {
        xml = with_name(&xml, "<a:theme ", &theme.name);
        // What says which theme of Office's this was.
        if theme.rest.is_none()
            && let Some((from, to)) = span(&xml, "<a:extLst>", "</a:extLst>")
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
    if !was.fonts.is_same(&theme.fonts) {
        match &theme.fonts.scheme {
            Some(scheme) => {
                if let Some((from, to)) = span(&xml, "<a:fontScheme ", "</a:fontScheme>") {
                    xml.replace_range(from..to, scheme);
                }
            }
            None => xml = with_font_names(&xml, &theme.fonts),
        }
    }
    if let Some(scheme) = &theme.effects.scheme
        && was.effects.scheme.as_ref() != Some(scheme)
        && let Some((from, to)) = span(&xml, "<a:fmtScheme ", "</a:fmtScheme>")
    {
        xml.replace_range(from..to, scheme);
    }
    if let Some(rest) = &theme.rest
        && was.rest.as_ref() != Some(rest)
        && let Some((from, to)) = rest_span(&xml)
    {
        xml.replace_range(from..to, rest);
    }
    xml
}

/// The theme part `xml` with the pair of fonts `fonts` by their names, the
/// fonts for other scripts staying.
fn with_font_names(xml: &str, fonts: &ThemeFonts) -> String {
    let mut xml = with_name(xml, "<a:fontScheme ", &fonts.name);
    for (of, typeface) in [("a:majorFont", &fonts.major), ("a:minorFont", &fonts.minor)] {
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
    xml
}

/// A colour scheme as Excel writes it: the window's text and background
/// colours by those names where they are black and white.
pub(crate) fn color_scheme(colors: &ThemeColors) -> String {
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
pub(crate) fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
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

    fn place(labels: impl IntoIterator<Item = &'static str>, label: &str) -> usize {
        labels.into_iter().position(|l| l == label).unwrap()
    }

    #[test]
    fn a_new_books_theme_part_is_the_office_2013_theme() {
        let read = read(package::OFFICE_2013_THEME);
        assert!(read.is_same(&Theme::office_2013()));
        // A book with that theme leaves the part as it is.
        assert_eq!(
            rewritten(package::OFFICE_2013_THEME, &Theme::office_2013()),
            package::OFFICE_2013_THEME
        );
    }

    #[test]
    fn a_theme_is_written_into_the_part_and_read_back() {
        let facet = preset(place(THEMES.iter().map(|t| t.label), "Facet")).unwrap();
        let xml = rewritten(package::OFFICE_2013_THEME, &facet);
        assert_eq!(read(&xml), facet);
        assert_eq!(facet.effects.name, "Facet");
        assert!(xml.contains(r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Facet">"#));
        assert!(xml.contains(
            r#"<a:clrScheme name="Facet"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="2C3C43"/></a:dk2><a:lt2><a:srgbClr val="EBEBEB"/></a:lt2><a:accent1><a:srgbClr val="90C226"/></a:accent1>"#
        ));
        assert!(xml.contains(
            r#"<a:fontScheme name="Facet"><a:majorFont><a:latin typeface="Trebuchet MS" panose="020B0603020202020204"/>"#
        ));
        assert!(xml.contains(r#"<a:fmtScheme name="Facet">"#));
        // It says it is Facet, and not what the part was before.
        assert!(xml.contains(r#"main" name="Facet" id="#));
        assert_eq!(xml.matches("themeFamily").count(), 1);

        // Colours and fonts alone leave the theme its name.
        let mut parts = Theme::office_2013();
        parts.colors = COLOR_SETS
            .iter()
            .find(|s| s.label == "Blue")
            .unwrap()
            .into();
        parts.fonts = font_set(place(FONT_SETS.iter().map(|s| s.label), "Arial")).unwrap();
        let xml = rewritten(package::OFFICE_2013_THEME, &parts);
        assert!(read(&xml).is_same(&parts));
        assert!(xml.contains(r#"name="Office 2013 - 2022 Theme" id="#));
        assert!(xml.contains(r#"<a:minorFont><a:latin typeface="Arial" panose="#));
        // Fonts known by their names only go where the others were.
        parts.fonts.scheme = None;
        let xml = rewritten(package::OFFICE_2013_THEME, &parts);
        assert!(read(&xml).is_same(&parts));
        assert!(xml.contains(r#"<a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/>"#));
    }

    #[test]
    fn effects_alone_change_the_format_scheme_and_nothing_else() {
        let glossy = effect_sets().iter().find(|e| e.name == "Glossy").unwrap();
        let mut theme = Theme::office_2013();
        theme.effects = glossy.clone();
        let xml = rewritten(package::OFFICE_2013_THEME, &theme);
        let (from, to) = span(&xml, "<a:fmtScheme ", "</a:fmtScheme>").unwrap();
        assert_eq!(&xml[from..to], &**glossy.scheme.as_ref().unwrap());
        let old = package::OFFICE_2013_THEME;
        let (was, until) = span(old, "<a:fmtScheme ", "</a:fmtScheme>").unwrap();
        assert_eq!((&xml[..from], &xml[to..]), (&old[..was], &old[until..]));
    }

    #[test]
    fn an_element_taken_out_of_a_part_declares_what_it_names() {
        let xml = r#"<a:theme xmlns:a="A" xmlns:r="R" xmlns:q="Q" name="T"><a:themeElements><a:fmtScheme name="F"><a:blip r:embed="rId7"/></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extLst><a:ext><q:x/></a:ext></a:extLst></a:theme>"#;
        let picture = Arc::new(Picture::from_bytes(b"\x89PNG\r\n\x1a\n".to_vec(), None).unwrap());
        let theme = read_with(xml, &mut |id| (id == "rId7").then(|| picture.clone()));
        assert_eq!(
            theme.effects.scheme.as_deref(),
            Some(r#"<a:fmtScheme xmlns:r="R" name="F"><a:blip r:embed="rId7"/></a:fmtScheme>"#)
        );
        assert_eq!(theme.effects.pictures, [("rId7".to_owned(), picture)]);
        assert_eq!(
            theme.rest.as_deref(),
            Some(r#"<a:objectDefaults/><a:extLst xmlns:q="Q"><a:ext><q:x/></a:ext></a:extLst>"#)
        );
    }
}
