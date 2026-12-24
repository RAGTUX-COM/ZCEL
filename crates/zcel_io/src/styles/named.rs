//! The named cell styles of a stylesheet (`cellStyleXfs` and
//! `cellStyles`): read into the book's, and the book's put back.

use std::collections::{BTreeMap, HashMap, HashSet};

use zcel_core::{
    Borders, CellStyle, FillPattern, HAlign, NamedStyle, NumberFormat, ReadingOrder, Rotation,
    Script, Side, StyleName, StylePart, StyleParts, ThemeFont, Underline, VAlign, format_general,
};

use super::{Palette, STYLES_ORDER, color_xml, gradient_xml, looks, parse};
use crate::layout::builtin_format;
use crate::package::{Doc, Tag, children, escape, merge_children, split_element};

/// The attribute of a style's record that says whether it gives each
/// part; left out, it does.
const APPLIES: [(StylePart, &str); 6] = [
    (StylePart::Number, "applyNumberFormat"),
    (StylePart::Alignment, "applyAlignment"),
    (StylePart::Font, "applyFont"),
    (StylePart::Border, "applyBorder"),
    (StylePart::Fill, "applyFill"),
    (StylePart::Protection, "applyProtection"),
];

/// The `builtinId` of Normal.
const NORMAL: u32 = 0;

/// A style of the book being written.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct BookStyle {
    pub style: NamedStyle,
    /// A built-in style that is not as Excel has it.
    pub changed: bool,
}

/// The elements of a list of the stylesheet.
pub(super) fn list(doc: &Doc, name: &str) -> Vec<String> {
    doc.child(name)
        .map(|c| children(&c.xml).into_iter().map(|k| k.xml).collect())
        .unwrap_or_default()
}

/// A number format's code as it is compared: Excel writes the brackets
/// and the dollar of its accounting formats escaped, and a built-in id
/// stands for them bare.
pub(super) fn plain_code(code: &str) -> String {
    super::number_codes::shown(code).replace("\"$\"", "$")
}

/// The codes of a stylesheet's own number formats, by id.
pub(super) fn format_codes(formats: &[String]) -> HashMap<u32, String> {
    let code = |f: &String| {
        let tag = Tag::parse(f)?;
        let code = super::number_codes::shown(&tag.get("formatCode")?);
        Some((tag.get("numFmtId")?.parse().ok()?, code))
    };
    formats.iter().filter_map(code).collect()
}

/// Whether two styles are the same, their formats' codes as compared.
fn alike(a: &NamedStyle, b: &NamedStyle) -> bool {
    let code = |s: &NamedStyle| plain_code(s.format.code());
    (a.name, a.builtin, a.parts, a.look) == (b.name, b.builtin, b.parts, b.look)
        && code(a) == code(b)
}

/// The named styles of `styles` (a `styles.xml`), with colours from
/// `theme`. Normal, the look of cells in no style, is not among them.
pub(crate) fn read(styles: &str, theme: Option<&str>) -> Vec<NamedStyle> {
    let Some(doc) = Doc::parse(styles) else {
        return Vec::new();
    };
    let found = read_records(&doc, styles, theme).into_iter().flatten();
    found.map(|(_, style)| style).collect()
}

/// The style of each `cellStyle` element with the record it names, or
/// `None` for Normal and for one whose record is missing.
fn read_records(doc: &Doc, styles: &str, theme: Option<&str>) -> Vec<Option<(usize, NamedStyle)>> {
    let sheet = parse(styles);
    let palette = Palette::of(&sheet, theme);
    let looks = looks(&sheet, &palette, &sheet.style_xfs, false);
    let records = list(doc, "cellStyleXfs");
    let codes = format_codes(&list(doc, "numFmts"));
    let style = |element: &String| {
        let tag = Tag::parse(element)?;
        let builtin: Option<u32> = tag.get("builtinId").and_then(|id| id.parse().ok());
        if builtin == Some(NORMAL) {
            return None;
        }
        let id: usize = tag.get("xfId")?.parse().ok()?;
        let record = Tag::parse(records.get(id)?)?;
        let parts = APPLIES.iter().fold(StyleParts::ALL, |parts, (part, key)| {
            let off = record.get(key).is_some_and(|v| v == "0" || v == "false");
            parts.with(*part, !off)
        });
        let format = record.get("numFmtId").and_then(|id| id.parse().ok());
        let format = format.and_then(|id: u32| {
            let own = codes.get(&id).cloned();
            own.or_else(|| builtin_format(id).map(str::to_owned))
        });
        let found = NamedStyle {
            name: StyleName::named(&tag.get("name")?),
            builtin,
            parts,
            look: *looks.get(id)?,
            format: format.map_or_else(NumberFormat::general, |code| NumberFormat::new(&code)),
        };
        Some((id, found))
    };
    list(doc, "cellStyles").iter().map(style).collect()
}

/// `styles` with the book's named `styles` in place of its own: those it
/// has already stay as they are written, what changed or is new is
/// written as Excel writes it, and what the book no longer has goes.
/// `None` when there is nothing to do.
pub(super) fn write(xml: &str, theme: Option<&str>, styles: &[BookStyle]) -> Option<String> {
    let doc = Doc::parse(xml)?;
    let was = read_records(&doc, xml, theme);
    let same = |style: &NamedStyle| {
        let mut was = was.iter().flatten();
        was.any(|(_, w)| alike(w, style))
    };
    let had = was.iter().flatten().count();
    if had == styles.len() && styles.iter().all(|s| same(&s.style)) {
        return None;
    }
    let mut elements = list(&doc, "cellStyles");
    if elements.is_empty() {
        elements.push(r#"<cellStyle name="Normal" xfId="0" builtinId="0"/>"#.to_owned());
    }
    // The records of styles that go or change go too, and the others
    // move up: Normal's and those no style names among them.
    let stays = |w: &Option<(usize, NamedStyle)>| match w {
        Some((_, style)) => styles.iter().any(|s| alike(&s.style, style)),
        None => true,
    };
    let goes: HashSet<usize> = was
        .iter()
        .filter(|w| !stays(w))
        .flatten()
        .map(|w| w.0)
        .collect();
    let mut records = Vec::new();
    let mut moved: HashMap<usize, usize> = HashMap::new();
    for (id, record) in list(&doc, "cellStyleXfs").into_iter().enumerate() {
        if !goes.contains(&id) {
            moved.insert(id, records.len());
            records.push(record);
        }
    }
    let renumber = |element: &String| -> Option<String> {
        let (mut tag, inner) = split_element(element)?;
        let id: usize = tag.get("xfId").and_then(|v| v.parse().ok()).unwrap_or(0);
        let new = moved.get(&id).copied().unwrap_or(0);
        if new != id {
            tag.set("xfId", new.to_string());
        }
        Some(tag.to_xml(inner))
    };
    let kept = elements.iter().enumerate();
    let kept = kept.filter(|(i, _)| was.get(*i).is_none_or(stays));
    let mut elements: Vec<String> = kept.filter_map(|(_, e)| renumber(e)).collect();
    let cells: Vec<String> = list(&doc, "cellXfs").iter().filter_map(renumber).collect();
    let mut parts = Parts::of(&doc);
    for BookStyle { style, changed } in styles.iter().filter(|s| !same(&s.style)) {
        records.push(parts.record(style));
        let mut tag = Tag::parse("<cellStyle/>")?;
        tag.set("name", escape(style.name.name()));
        tag.set("xfId", (records.len() - 1).to_string());
        if let Some(id) = style.builtin {
            tag.set("builtinId", id.to_string());
            if *changed {
                tag.set("customBuiltin", "1");
            }
        }
        elements.push(tag.to_xml(""));
    }
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut put = |name: &'static str, items: Vec<String>| {
        let found = doc.child(name).and_then(|c| Tag::parse(&c.xml));
        if let Some(mut tag) = found.or_else(|| Tag::parse(&format!("<{name}/>"))) {
            tag.set("count", items.len().to_string());
            replace.insert(name, vec![tag.to_xml(&items.concat())]);
        }
    };
    if !parts.formats.is_empty() {
        put("numFmts", parts.formats);
    }
    put("fonts", parts.fonts);
    put("fills", parts.fills);
    put("borders", parts.borders);
    put("cellStyleXfs", records);
    put("cellXfs", cells);
    put("cellStyles", elements);
    let body = merge_children(&doc.children, &replace, STYLES_ORDER);
    Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat())))
}

/// The lists a style's record points into, to which new styles add.
struct Parts {
    formats: Vec<String>,
    fonts: Vec<String>,
    fills: Vec<String>,
    borders: Vec<String>,
}

/// The place of `item` in `items`, added if it is not there.
fn place(items: &mut Vec<String>, item: String) -> usize {
    items.iter().position(|i| *i == item).unwrap_or_else(|| {
        items.push(item);
        items.len() - 1
    })
}

impl Parts {
    fn of(doc: &Doc) -> Self {
        Self {
            formats: list(doc, "numFmts"),
            fonts: list(doc, "fonts"),
            fills: list(doc, "fills"),
            borders: list(doc, "borders"),
        }
    }

    /// The record of a style, its font and the rest added to their lists.
    fn record(&mut self, style: &NamedStyle) -> String {
        let look = &style.look;
        let font = self.font(look);
        let font = place(&mut self.fonts, font);
        let fill = match fill_xml(look) {
            Some(fill) => place(&mut self.fills, fill),
            None => 0,
        };
        let border = match look.borders == Borders::default() {
            true => 0,
            false => place(&mut self.borders, border_xml(&look.borders)),
        };
        let number = self.format(&style.format);
        let mut out = format!(
            r#"<xf numFmtId="{number}" fontId="{font}" fillId="{fill}" borderId="{border}""#
        );
        for (part, key) in APPLIES {
            if !style.parts.has(part) {
                out.push_str(&format!(r#" {key}="0""#));
            }
        }
        let inner = alignment_xml(look) + &protection_xml(look);
        if inner.is_empty() {
            return out + "/>";
        }
        format!("{out}>{inner}</xf>")
    }

    /// The id of a number format: a built-in one's, or its own.
    fn format(&mut self, format: &NumberFormat) -> u32 {
        if format.is_plain_general() {
            return 0;
        }
        let code = plain_code(format.code());
        let codes = format_codes(&self.formats);
        let own = codes.iter().filter(|(_, c)| plain_code(c) == code);
        // The lowest of them, so that a built-in id wins.
        let own = own.map(|(id, _)| *id).min();
        let builtin = (1..50).find(|id| builtin_format(*id).is_some_and(|c| plain_code(c) == code));
        own.into_iter().chain(builtin).min().unwrap_or_else(|| {
            let id = codes.keys().max().map_or(164, |most| (most + 1).max(164));
            let mut tag = Tag::parse("<numFmt/>").expect("an element");
            tag.set("numFmtId", id.to_string());
            tag.set("formatCode", escape(format.code()));
            self.formats.push(tag.to_xml(""));
            id
        })
    }

    /// A style's font: the default one, the first, with what the style
    /// changes of it.
    fn font(&self, look: &CellStyle) -> String {
        let default = self.fonts.first().map(|f| children(f)).unwrap_or_default();
        let of_default = |name: &str| {
            let found = default.iter().find(|c| c.name == name);
            found.map(|c| c.xml.clone()).unwrap_or_default()
        };
        let mut out = String::new();
        for (on, xml) in [
            (look.bold, "<b/>"),
            (look.italic, "<i/>"),
            (look.strikethrough, "<strike/>"),
        ] {
            if on {
                out.push_str(xml);
            }
        }
        out.push_str(match look.underline {
            Underline::None => "",
            Underline::Single => "<u/>",
            Underline::Double => r#"<u val="double"/>"#,
            Underline::SingleAccounting => r#"<u val="singleAccounting"/>"#,
            Underline::DoubleAccounting => r#"<u val="doubleAccounting"/>"#,
        });
        out.push_str(match look.script {
            Script::None => "",
            Script::Superscript => r#"<vertAlign val="superscript"/>"#,
            Script::Subscript => r#"<vertAlign val="subscript"/>"#,
        });
        out.push_str(&match look.font_size {
            Some(size) => {
                let size = format_general(f64::from(size.points()));
                format!(r#"<sz val="{size}"/>"#)
            }
            None => of_default("sz"),
        });
        out.push_str(&match look.font_color {
            Some(color) => color_xml(color),
            None => of_default("color"),
        });
        match look.font_family {
            Some(family) => {
                let mut name = Tag::parse("<name/>").expect("an element");
                name.set("val", escape(family.name()));
                out.push_str(&name.to_xml(""));
                out.push_str(r#"<family val="2"/>"#);
                out.push_str(match family.theme() {
                    Some(ThemeFont::Major) => r#"<scheme val="major"/>"#,
                    Some(ThemeFont::Minor) => r#"<scheme val="minor"/>"#,
                    None => "",
                });
            }
            None => {
                for name in ["name", "family", "charset", "scheme"] {
                    out.push_str(&of_default(name));
                }
            }
        }
        format!("<font>{out}</font>")
    }
}

/// `color` as the element `name`: `<color>` by another name.
fn color_as(name: &str, color: zcel_core::Color) -> String {
    color_xml(color).replacen("color", name, 1)
}

fn fill_xml(look: &CellStyle) -> Option<String> {
    if let Some(gradient) = look.gradient {
        return Some(gradient_xml(gradient.gradient()));
    }
    let front = color_as("fgColor", look.fill?);
    let back = look.fill_background.map(|c| color_as("bgColor", c));
    let back = match (look.fill_pattern, back) {
        (FillPattern::Solid, _) => r#"<bgColor indexed="64"/>"#.to_owned(),
        (_, back) => back.unwrap_or_default(),
    };
    let pattern = look.fill_pattern.name();
    Some(format!(
        r#"<fill><patternFill patternType="{pattern}">{front}{back}</patternFill></fill>"#
    ))
}

fn border_xml(borders: &Borders) -> String {
    let line = |name: &str, line: Option<zcel_core::Border>| match line {
        Some(line) => {
            let color = line
                .color
                .map_or_else(|| r#"<color auto="1"/>"#.to_owned(), color_xml);
            let style = line.style.name();
            format!(r#"<{name} style="{style}">{color}</{name}>"#)
        }
        None => format!("<{name}/>"),
    };
    let ways = borders.diagonal.map_or(String::new(), |d| {
        let way = |on: bool, name: &str| match on {
            true => format!(r#" {name}="1""#),
            false => String::new(),
        };
        way(d.up, "diagonalUp") + &way(d.down, "diagonalDown")
    });
    format!(
        "<border{ways}>{}{}{}{}{}</border>",
        line("left", borders.get(Side::Left)),
        line("right", borders.get(Side::Right)),
        line("top", borders.get(Side::Top)),
        line("bottom", borders.get(Side::Bottom)),
        line("diagonal", borders.diagonal.map(|d| d.border)),
    )
}

fn alignment_xml(look: &CellStyle) -> String {
    let mut tag = Tag::parse("<alignment/>").expect("an element");
    let empty = tag.to_xml("");
    let across = match look.h_align {
        HAlign::General => None,
        HAlign::Left => Some("left"),
        HAlign::Center => Some("center"),
        HAlign::Right => Some("right"),
        HAlign::Fill => Some("fill"),
        HAlign::Justify => Some("justify"),
        HAlign::CenterAcross => Some("centerContinuous"),
        HAlign::Distributed => Some("distributed"),
    };
    let down = match look.v_align {
        VAlign::Bottom => None,
        VAlign::Center => Some("center"),
        VAlign::Top => Some("top"),
    };
    let reading = match look.reading_order {
        ReadingOrder::Context => None,
        ReadingOrder::LeftToRight => Some("1"),
        ReadingOrder::RightToLeft => Some("2"),
    };
    let turned = (look.rotation != Rotation::None).then(|| look.rotation.to_file().to_string());
    let indent = (look.indent > 0).then(|| look.indent.to_string());
    for (key, value) in [
        ("horizontal", across),
        ("vertical", down),
        ("textRotation", turned.as_deref()),
        ("wrapText", look.wrap.then_some("1")),
        ("indent", indent.as_deref()),
        ("shrinkToFit", look.shrink.then_some("1")),
        ("readingOrder", reading),
    ] {
        if let Some(value) = value {
            tag.set(key, value);
        }
    }
    let xml = tag.to_xml("");
    if xml == empty { String::new() } else { xml }
}

fn protection_xml(look: &CellStyle) -> String {
    match (look.unlocked, look.formula_hidden) {
        (false, false) => String::new(),
        (true, false) => r#"<protection locked="0"/>"#.to_owned(),
        (false, true) => r#"<protection hidden="1"/>"#.to_owned(),
        (true, true) => r#"<protection locked="0" hidden="1"/>"#.to_owned(),
    }
}
