//! `styles.bin`, and the looks other parts have of their own.

use std::collections::HashMap;

use super::super::super::model::{
    ALIGNMENT, BORDER, Color, FILL, FONT, GUIDE_KINDS, GUIDE_PLACES, NUMBER, PROTECTION,
    horizontal_name, line_name, pattern_name, vertical_name,
};
use super::super::super::source::{Lost, is_set, number, whole};
use super::super::super::xml::Node;
use super::super::table_element_name;
use super::records::{Put, Records};
use super::slicers;
use crate::cells::unescape_excel;

/// A colour's element.
pub(in crate::binary) fn color(node: Option<&Node>) -> Color {
    let Some(node) = node else {
        return Color::None;
    };
    if let Some(rgb) = node
        .get("rgb")
        .and_then(|c| u32::from_str_radix(c, 16).ok())
    {
        let [_, r, g, b] = rgb.to_be_bytes();
        return Color::Rgb([r, g, b]);
    }
    if let Some(place) = whole(node, "theme") {
        let tint = number(node, "tint").unwrap_or(0.);
        return Color::Theme(place, tint.clamp(-1., 1.));
    }
    if let Some(index) = whole(node, "indexed") {
        return Color::Indexed(index);
    }
    if is_set(node, "auto", false) {
        Color::Auto
    } else {
        Color::None
    }
}

fn position(names: impl Iterator<Item = Option<&'static str>>, name: &str) -> Option<usize> {
    names.into_iter().position(|n| n == Some(name))
}

/// The number of an underline.
pub(in crate::binary) fn underline(node: &Node) -> u8 {
    match node.get("val").unwrap_or("single") {
        "single" => 1,
        "double" => 2,
        "singleAccounting" => 33,
        "doubleAccounting" => 34,
        _ => 0,
    }
}

/// How text stands above or below the line.
pub(in crate::binary) fn vertical(node: &Node) -> u16 {
    match node.get("val") {
        Some("superscript") => 1,
        Some("subscript") => 2,
        _ => 0,
    }
}

/// `<b/>` and its kin: `None` when the element is not there.
pub(in crate::binary) fn on(node: &Node, name: &str) -> Option<bool> {
    node.child(name).map(|n| is_set(n, "val", true))
}

fn font(node: &Node) -> Vec<u8> {
    let val = |name: &str| node.child(name).and_then(|n| n.get("val"));
    let small = |name: &str| val(name).and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
    let mut flags = 0;
    for (bit, name) in [
        (2, "i"),
        (8, "strike"),
        (16, "outline"),
        (32, "shadow"),
        (64, "condense"),
        (128, "extend"),
    ] {
        if on(node, name) == Some(true) {
            flags |= bit;
        }
    }
    let size = node.child("sz").and_then(|n| number(n, "val"));
    let mut out = Vec::new();
    out.u16((size.unwrap_or(11.) * 20.).round() as u16);
    out.u16(flags);
    out.u16(if on(node, "b") == Some(true) {
        700
    } else {
        400
    });
    out.u16(node.child("vertAlign").map_or(0, vertical));
    out.push(node.child("u").map_or(0, underline));
    out.extend([small("family"), small("charset"), 0]);
    out.color(color(node.child("color")));
    out.push(match val("scheme") {
        Some("major") => 1,
        Some("minor") => 2,
        _ => 0,
    });
    let name = val("name").or(val("rFont")).unwrap_or("Calibri");
    out.wide(&unescape_excel(name));
    out
}

/// The text of a run, or of a string without runs.
pub(in crate::binary) fn own_words(node: &Node) -> String {
    let text = node.child("t").map(Node::text).unwrap_or_default();
    unescape_excel(&text).into_owned()
}

/// The text of a string without its looks.
pub(in crate::binary) fn words(node: &Node) -> String {
    if node.child("r").is_none() {
        return own_words(node);
    }
    node.all("r").map(own_words).collect()
}

/// The workbook's fonts: those of its styles, and after them those texts
/// have in the middle of a cell.
pub(super) struct Fonts {
    list: Vec<Vec<u8>>,
    known: HashMap<Vec<u8>, u16>,
}

impl Fonts {
    pub(super) fn new(styles: &Node) -> Self {
        let mut out = Self {
            list: Vec::new(),
            known: HashMap::new(),
        };
        for node in styles
            .child("fonts")
            .into_iter()
            .flat_map(|f| f.all("font"))
        {
            let place = out.list.len() as u16;
            let font = font(node);
            out.known.entry(font.clone()).or_insert(place);
            out.list.push(font);
        }
        if out.list.is_empty() {
            out.list.push(font(&Node::default()));
        }
        out
    }

    /// The number of the font a piece of text has as `node`.
    pub(super) fn add(&mut self, node: &Node) -> u16 {
        let font = font(node);
        if let Some(place) = self.known.get(&font) {
            return *place;
        }
        let Ok(place) = u16::try_from(self.list.len()) else {
            return 0;
        };
        self.list.push(font.clone());
        self.known.insert(font, place);
        place
    }

    /// The text of a string or a note: its flags, its words and where its
    /// fonts change, and its phonetic guides. `always` writes the fonts of
    /// a text of one, too.
    pub(super) fn rich(&mut self, node: &Node, always: bool, lost: &mut Lost) -> Vec<u8> {
        let mut text = String::new();
        let mut runs: Vec<(u16, u16)> = Vec::new();
        let mut place = 0;
        for run in node.all("r") {
            let look = run.child("rPr");
            // Text before the first change has the cell's font.
            if look.is_some() || !runs.is_empty() || always {
                let font = look.map_or(0, |look| self.add(look));
                if let Ok(at) = u16::try_from(place)
                    && runs.last().is_none_or(|(_, last)| *last != font)
                {
                    runs.push((at, font));
                }
            }
            let piece = own_words(run);
            place += piece.encode_utf16().count();
            text += &piece;
        }
        if node.child("r").is_none() {
            text = own_words(node);
            if always {
                runs.push((0, 0));
            }
        }
        let guides = guides(node, text.encode_utf16().count());
        if let Err(TooLong) = guides {
            lost.add(super::super::PHONETIC);
        }
        let guides = guides.unwrap_or_default();
        let mut out = vec![u8::from(!runs.is_empty()) | u8::from(!guides.is_empty()) << 1];
        out.wide(&text);
        if !runs.is_empty() {
            out.u32(runs.len() as u32);
            for (at, font) in runs {
                out.u16(at);
                out.u16(font);
            }
        }
        out.extend(guides);
        out
    }
}

/// Phonetic guides are more than the format holds, or not in their order.
struct TooLong;

/// The phonetic guides of a string with `size` characters: all their words,
/// and what each stands over. Nothing when it has none.
fn guides(node: &Node, size: usize) -> Result<Vec<u8>, TooLong> {
    let look = node.child("phoneticPr");
    let mut words = String::new();
    let mut runs = Vec::new();
    let mut last = 0;
    for guide in node.all("rPh") {
        let start = words.encode_utf16().count();
        let place = |name| whole::<u16>(guide, name).ok_or(TooLong);
        let (from, to) = (place("sb")?, place("eb")?);
        if from < last || to < from || usize::from(to) > size {
            return Err(TooLong);
        }
        last = to;
        runs.push((u16::try_from(start).map_err(|_| TooLong)?, from, to - from));
        words += &own_words(guide);
    }
    if look.is_none() && runs.is_empty() {
        return Ok(Vec::new());
    }
    if words.encode_utf16().count() > MAX_WORDS {
        return Err(TooLong);
    }
    let (font, kind, place) = guide_look(look);
    // The bits past the four are Excel's own, which mean nothing.
    let look = kind | place << 2 | 0x30;
    let mut out = Vec::new();
    out.wide(&words);
    out.u32(runs.len() as u32);
    for (start, from, long) in &runs {
        for number in [*start, *from, *long] {
            out.u16(number);
        }
    }
    out.u16(font);
    out.u16(look);
    Ok(out)
}

/// The most letters a string has.
const MAX_WORDS: usize = 0x7FFF;

/// The font of phonetic guides, the characters they are shown in and how
/// they stand over their text.
pub(super) fn guide_look(node: Option<&Node>) -> (u16, u16, u16) {
    let word = |name: &str, words: [&str; 4]| {
        let word = node.and_then(|node| node.get(name));
        let place = words.iter().position(|w| Some(*w) == word);
        place.unwrap_or(1) as u16
    };
    (
        node.and_then(|node| whole(node, "fontId")).unwrap_or(0),
        word("type", GUIDE_KINDS),
        word("alignment", GUIDE_PLACES),
    )
}

fn fill(node: &Node) -> Vec<u8> {
    let mut out = Vec::new();
    // The colours of the window, where the file says none.
    let or_window = |c: Color, index| match c {
        Color::None => Color::Indexed(index),
        c => c,
    };
    let mut stops: Vec<&Node> = Vec::new();
    let gradient = node.child("gradientFill");
    let pattern = node.child("patternFill");
    let kind = pattern.and_then(|p| p.get("patternType")).unwrap_or("none");
    if gradient.is_some() {
        out.u32(40);
    } else {
        let kind = (0..19).find(|i| pattern_name(*i) == kind).unwrap_or(0);
        out.u32(kind);
    }
    let colors = |name: &str| color(pattern.and_then(|p| p.child(name)));
    out.color(or_window(colors("fgColor"), 64));
    out.color(or_window(colors("bgColor"), 65));
    match gradient {
        Some(gradient) => {
            gradient_head(gradient, &mut out);
            stops.extend(gradient.all("stop"));
        }
        None => out.extend([0; 44]),
    }
    out.u32(stops.len() as u32);
    for stop in stops {
        out.color(color(stop.child("color")));
        out.f64(number(stop, "position").unwrap_or(0.));
    }
    out
}

/// Whether a gradient goes along a line, its angle and its point.
fn gradient_head(node: &Node, out: &mut Vec<u8>) {
    out.u32(u32::from(node.get("type") == Some("path")));
    for name in ["degree", "left", "right", "top", "bottom"] {
        out.f64(number(node, name).unwrap_or(0.));
    }
}

/// A side of a border: its line and its colour.
pub(in crate::binary) fn side(node: Option<&Node>) -> (u8, Color) {
    let line = node.and_then(|n| n.get("style")).and_then(|style| {
        let place = position((1..=13).map(line_name), style)?;
        u8::try_from(place + 1).ok()
    });
    match line {
        Some(line) => (line, color(node.and_then(|n| n.child("color")))),
        None => (0, Color::None),
    }
}

fn border(node: &Node) -> Vec<u8> {
    let down = is_set(node, "diagonalDown", false);
    let up = is_set(node, "diagonalUp", false);
    let mut out = vec![u8::from(down) | u8::from(up) << 1];
    for names in [
        ["top", "top"],
        ["bottom", "bottom"],
        ["left", "start"],
        ["right", "end"],
        ["diagonal", "diagonal"],
    ] {
        let node = names.iter().find_map(|name| node.child(name));
        let (line, color) = side(node);
        out.extend([line, 0]);
        out.color(color);
    }
    out
}

pub(in crate::binary) fn horizontal(node: &Node) -> u32 {
    let name = node.get("horizontal").unwrap_or_default();
    position((0..=7).map(horizontal_name), name).unwrap_or(0) as u32
}

pub(in crate::binary) fn upright(node: &Node) -> u32 {
    let name = node.get("vertical").unwrap_or_default();
    position((0..=4).map(vertical_name), name).unwrap_or(2) as u32
}

fn format(node: &Node, of_style: bool) -> Vec<u8> {
    let part = |name: &str| whole::<u16>(node, name).unwrap_or(0);
    let nothing = Node::default();
    let alignment = node.child("alignment").unwrap_or(&nothing);
    let protection = node.child("protection").unwrap_or(&nothing);
    let mut out = Vec::new();
    out.u16(if of_style { u16::MAX } else { part("xfId") });
    for name in ["numFmtId", "fontId", "fillId", "borderId"] {
        out.u16(part(name));
    }
    out.push(whole(alignment, "textRotation").unwrap_or(0));
    out.push(whole(alignment, "indent").unwrap_or(0));
    let mut bits = horizontal(alignment) | upright(alignment) << 3;
    bits |= (whole::<u32>(alignment, "readingOrder").unwrap_or(0) & 3) << 10;
    for (bit, set) in [
        (6, is_set(alignment, "wrapText", false)),
        (7, is_set(alignment, "justifyLastLine", false)),
        (8, is_set(alignment, "shrinkToFit", false)),
        (12, is_set(protection, "locked", true)),
        (13, is_set(protection, "hidden", false)),
        (14, is_set(node, "pivotButton", false)),
        (15, is_set(node, "quotePrefix", false)),
    ] {
        bits |= u32::from(set) << bit;
    }
    for (bit, name) in [
        (NUMBER, "applyNumberFormat"),
        (FONT, "applyFont"),
        (FILL, "applyFill"),
        (BORDER, "applyBorder"),
        (ALIGNMENT, "applyAlignment"),
        (PROTECTION, "applyProtection"),
    ] {
        // For a style the bits say what it leaves alone.
        if is_set(node, name, of_style) != of_style {
            bits |= u32::from(bit) << 16;
        }
    }
    out.u32(bits);
    out
}

/// The look of a conditional format or a table's element: a list of
/// properties, each with its number and size.
pub(in crate::binary) fn dxf(node: &Node) -> Vec<u8> {
    let mut list: Vec<(u16, Vec<u8>)> = Vec::new();
    let made = |write: &dyn Fn(&mut Vec<u8>)| {
        let mut out = Vec::new();
        write(&mut out);
        out
    };
    let add_color = |list: &mut Vec<(u16, Vec<u8>)>, kind: u16, node: Option<&Node>| {
        if let Some(node) = node {
            list.push((kind, made(&|out| out.color(color(Some(node))))));
        }
    };
    if let Some(fill) = node.child("fill") {
        if let Some(pattern) = fill.child("patternFill") {
            if let Some(name) = pattern.get("patternType") {
                let kind = (0..19).find(|i| pattern_name(*i) == name).unwrap_or(0);
                list.push((0, vec![kind as u8]));
            }
            add_color(&mut list, 1, pattern.child("fgColor"));
            add_color(&mut list, 2, pattern.child("bgColor"));
        }
        if let Some(gradient) = fill.child("gradientFill") {
            list.push((3, made(&|out| gradient_head(gradient, out))));
            for (i, stop) in gradient.all("stop").enumerate() {
                list.push((
                    4,
                    made(&|out| {
                        out.u16(i as u16);
                        out.f64(number(stop, "position").unwrap_or(0.));
                        out.color(color(stop.child("color")));
                    }),
                ));
            }
        }
    }
    if let Some(font) = node.child("font") {
        add_color(&mut list, 5, font.child("color"));
        if let Some(name) = font.child("name").and_then(|n| n.get("val")) {
            list.push((24, counted(&unescape_excel(name))));
        }
        if let Some(bold) = on(font, "b") {
            let weight: u16 = if bold { 700 } else { 400 };
            list.push((25, weight.to_le_bytes().to_vec()));
        }
        if let Some(line) = font.child("u") {
            list.push((26, vec![underline(line), 0]));
        }
        if let Some(place) = font.child("vertAlign") {
            list.push((27, vertical(place).to_le_bytes().to_vec()));
        }
        for (kind, name) in [(28, "i"), (29, "strike"), (30, "outline"), (31, "shadow")] {
            if let Some(set) = on(font, name) {
                list.push((kind, vec![u8::from(set)]));
            }
        }
        if let Some(size) = font.child("sz").and_then(|n| number(n, "val")) {
            list.push((36, made(&|out| out.u32((size * 20.).round() as u32))));
        }
    }
    if let Some(border) = node.child("border") {
        let inner = ["vertical", "horizontal"];
        let inner = inner.iter().any(|name| border.child(name).is_some());
        for (kind, names) in [
            (6, ["top", "top"]),
            (7, ["bottom", "bottom"]),
            (8, ["left", "start"]),
            (9, ["right", "end"]),
            (10, ["diagonal", "diagonal"]),
            (11, ["vertical", "vertical"]),
            (12, ["horizontal", "horizontal"]),
        ] {
            let Some(node) = names.iter().find_map(|name| border.child(name)) else {
                continue;
            };
            let (line, color) = side(Some(node));
            // `<left/>` says nothing of the side, but where the lines between
            // cells are named too, it says that there is none.
            if node.get("style").is_some() || inner {
                list.push((
                    kind,
                    made(&|out| {
                        out.color(color);
                        out.u16(line.into());
                    }),
                ));
            }
        }
        for (kind, name) in [(13, "diagonalUp"), (14, "diagonalDown")] {
            if is_set(border, name, false) {
                list.push((kind, vec![1]));
            }
        }
    }
    if let Some(alignment) = node.child("alignment") {
        if alignment.get("horizontal").is_some() {
            list.push((15, vec![horizontal(alignment) as u8]));
        }
        if alignment.get("vertical").is_some() {
            list.push((16, vec![upright(alignment) as u8]));
        }
        if let Some(turn) = whole::<u8>(alignment, "textRotation") {
            list.push((17, vec![turn]));
        }
        if let Some(indent) = whole::<u16>(alignment, "indent") {
            list.push((18, indent.to_le_bytes().to_vec()));
        }
        for (kind, name) in [(20, "wrapText"), (22, "shrinkToFit")] {
            if alignment.get(name).is_some() {
                list.push((kind, vec![u8::from(is_set(alignment, name, false))]));
            }
        }
    }
    if let Some(format) = node.child("numFmt") {
        if let Some(id) = whole::<u16>(format, "numFmtId") {
            list.push((41, id.to_le_bytes().to_vec()));
        }
        let code = format.get("formatCode").unwrap_or_default();
        list.push((38, counted(&unescape_excel(code))));
    }
    if let Some(protection) = node.child("protection") {
        for (kind, name) in [(43, "locked"), (44, "hidden")] {
            if protection.get(name).is_some() {
                list.push((kind, vec![u8::from(is_set(protection, name, false))]));
            }
        }
    }
    let mut out = Vec::new();
    out.u16(0x8000);
    out.u16(0);
    out.u16(list.len() as u16);
    for (kind, data) in list {
        out.u16(kind);
        out.u16(data.len() as u16 + 4);
        out.extend(data);
    }
    out
}

/// Text after its length in two bytes.
fn counted(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.u16(text.encode_utf16().count() as u16);
    out.utf16(text);
    out
}

/// The whole of `styles.bin`.
pub(super) fn styles(root: &Node, fonts: &Fonts) -> Vec<u8> {
    let mut out = Records::default();
    let list = |out: &mut Records, kinds: [u16; 3], items: Vec<Vec<u8>>| {
        out.put(kinds[0], &(items.len() as u32).to_le_bytes());
        for item in items {
            out.put(kinds[1], &item);
        }
        out.mark(kinds[2]);
    };
    let of = |name: &str| root.child(name).into_iter().flat_map(Node::nodes);
    out.mark(278);
    let numbers: Vec<Vec<u8>> = of("numFmts")
        .filter_map(|n| {
            let mut out = Vec::new();
            out.u16(whole(n, "numFmtId")?);
            out.wide(&unescape_excel(n.get("formatCode")?));
            Some(out)
        })
        .collect();
    if !numbers.is_empty() {
        list(&mut out, [615, 44, 616], numbers);
    }
    list(&mut out, [611, 43, 612], fonts.list.clone());
    list(&mut out, [603, 45, 604], of("fills").map(fill).collect());
    list(
        &mut out,
        [613, 46, 614],
        of("borders").map(border).collect(),
    );
    let mut of_styles: Vec<Vec<u8>> = of("cellStyleXfs").map(|n| format(n, true)).collect();
    if of_styles.is_empty() {
        of_styles.push(format(&Node::default(), true));
    }
    list(&mut out, [626, 47, 627], of_styles);
    let usual = Node::default();
    let mut formats: Vec<&Node> = of("cellXfs").collect();
    if formats.is_empty() {
        formats.push(&usual);
    }
    out.put(617, &(formats.len() as u32).to_le_bytes());
    for node in formats {
        out.put(47, &format(node, false));
        // A checkbox, which older programs skip.
        let besides = node.child("extLst").into_iter().flat_map(Node::nodes);
        let mut besides = besides.flat_map(Node::nodes);
        if let Some(of) = besides.find(|n| n.is("xfpb:xfComplement")) {
            out.put(35, &[0x42, 0, 2, 0]);
            let mut data = vec![0; 4];
            data.u32(whole(of, "i").unwrap_or(0));
            out.put(5116, &data);
            out.mark(36);
        }
    }
    out.mark(618);
    let mut named: Vec<Vec<u8>> = of("cellStyles").filter_map(style).collect();
    if named.is_empty() {
        let mut normal = vec![0, 0, 0, 0, 1, 0, 0, 0];
        normal.wide("Normal");
        named.push(normal);
    }
    list(&mut out, [619, 48, 620], named);
    list(&mut out, [505, 507, 506], of("dxfs").map(dxf).collect());
    put_table_styles(root.child("tableStyles"), &mut out);
    let palette: Vec<_> = root
        .child("colors")
        .and_then(|c| c.child("indexedColors"))
        .into_iter()
        .flat_map(|c| c.all("rgbColor"))
        .collect();
    if !palette.is_empty() {
        out.mark(473);
        out.mark(565);
        for node in palette {
            let rgb = node
                .get("rgb")
                .and_then(|c| u32::from_str_radix(c, 16).ok());
            let [_, r, g, b] = rgb.unwrap_or(0).to_be_bytes();
            out.put(475, &[r, g, b, 0]);
        }
        out.mark(566);
        out.mark(474);
    }
    slicers::styles(root, &mut out);
    out.mark(279);
    out.0
}

fn style(node: &Node) -> Option<Vec<u8>> {
    let builtin = whole::<u8>(node, "builtinId");
    let flags = u16::from(builtin.is_some())
        | u16::from(is_set(node, "hidden", false)) << 1
        | u16::from(is_set(node, "customBuiltin", false)) << 2;
    let mut out = Vec::new();
    out.u32(whole(node, "xfId").unwrap_or(0));
    out.u16(flags);
    out.push(builtin.unwrap_or(0));
    out.push(whole(node, "iLevel").unwrap_or(0));
    out.wide(&unescape_excel(node.get("name")?));
    Some(out)
}

/// A table style: its name, what it is for, and the kind, the size and the
/// look of each of its parts.
pub(in crate::binary) type TableStyle = (String, u16, Vec<[u32; 3]>);

/// The table styles of a workbook.
pub(in crate::binary) fn table_styles(node: Option<&Node>) -> Vec<TableStyle> {
    let list = node.into_iter().flat_map(|n| n.all("tableStyle"));
    list.map(|style| {
        let elements = style.all("tableStyleElement").filter_map(|e| {
            let place = position((0..28).map(table_element_name), e.get("type")?)?;
            Some([
                place as u32,
                whole(e, "size").unwrap_or(1),
                whole(e, "dxfId")?,
            ])
        });
        let name = unescape_excel(style.get("name").unwrap_or_default());
        let flags =
            u16::from(is_set(style, "pivot", true)) | u16::from(is_set(style, "table", true)) << 1;
        (name.into_owned(), flags, elements.collect())
    })
    .collect()
}

fn put_table_styles(node: Option<&Node>, out: &mut Records) {
    let list = table_styles(node);
    let usual = |name: &str| node.and_then(|n| n.get(name)).map(unescape_excel);
    let mut head = Vec::new();
    head.u32(list.len() as u32);
    head.wide_or_none(usual("defaultTableStyle").as_deref());
    head.wide_or_none(usual("defaultPivotStyle").as_deref());
    out.put(508, &head);
    for (name, flags, elements) in list {
        let mut head = Vec::new();
        head.u16(flags);
        head.u32(elements.len() as u32);
        head.wide(&name);
        out.put(510, &head);
        for element in elements {
            let mut data = Vec::new();
            element.into_iter().for_each(|n| data.u32(n));
            out.put(512, &data);
        }
        out.mark(511);
    }
    out.mark(509);
}
