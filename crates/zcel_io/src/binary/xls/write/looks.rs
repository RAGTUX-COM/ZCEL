//! The looks conditional formats and filters by colour have ([MS-XLS]
//! 2.5.92, DXFN): what a look says, and which parts it leaves alone.

use super::super::super::model::Color;
use super::super::super::source::{number, whole};
use super::super::super::xlsb::write::styles::{color, on, side, underline, vertical};
use super::super::super::xml::Node;
use super::records::{Put, limited};
use super::styles::{Colors, full, is_newer, pattern_of, properties};
use crate::cells::unescape_excel;

/// A look in the records' bytes.
pub(super) struct Look {
    pub data: Vec<u8>,
    /// Its colours in full, which only newer records have.
    newer: Vec<u8>,
    /// It has a number format, which no older record may have.
    pub has_number: bool,
}

impl Look {
    pub(super) fn new(node: &Node, colors: &Colors) -> Self {
        // The bits of what is not said.
        let mut flags: u32 = 0x803F_FFFF;
        let mut newer = Vec::new();
        let mut data = Vec::new();
        let code = node.child("numFmt").and_then(|n| n.get("formatCode"));
        if let Some(code) = code {
            flags = flags & !(1 << 19) | 1 << 25;
            let mut text = Vec::new();
            text.long(&unescape_excel(code));
            data.u16(text.len() as u16 + 2);
            data.extend(text);
        }
        if let Some(font) = node.child("font") {
            flags |= 1 << 26;
            put_font(font, colors, &mut newer, &mut data);
        }
        if let Some(border) = node.child("border") {
            flags |= 1 << 28;
            let mut said = [0_u32; 4];
            let sides = [
                (["left", "start"], 10, 9),
                (["right", "end"], 11, 10),
                (["top", "top"], 12, 7),
                (["bottom", "bottom"], 13, 8),
            ];
            let mut lines = 0;
            for (i, (names, bit, kind)) in sides.into_iter().enumerate() {
                let Some(node) = names.iter().find_map(|name| border.child(name)) else {
                    continue;
                };
                flags &= !(1 << bit);
                let (line, color) = side(Some(node));
                lines |= u32::from(line) << (4 * i);
                if line == 0 {
                    continue;
                }
                if is_newer(color) {
                    newer.push((kind, full(color)));
                }
                said[i] = colors.nearest(color, 64).into();
            }
            data.u32(lines | said[0] << 16 | said[1] << 23);
            data.u32(said[2] | said[3] << 7);
        }
        if let Some(fill) = node.child("fill").and_then(|f| f.child("patternFill")) {
            flags |= 1 << 29;
            let mut kind = 0;
            if let Some(name) = fill.get("patternType") {
                flags &= !(1 << 16);
                kind = pattern_of(name) as u16;
            }
            let mut said = 0;
            for (name, bit, number, shift, usual) in
                [("fgColor", 17, 4, 0, 64), ("bgColor", 18, 5, 7, 65)]
            {
                let color = color(fill.child(name));
                if fill.child(name).is_some() {
                    flags &= !(1 << bit);
                }
                if is_newer(color) {
                    newer.push((number, full(color)));
                }
                said |= colors.nearest(color, usual) << shift;
            }
            data.u16(kind << 10);
            data.u16(said);
        }
        newer.sort_by_key(|(kind, _): &(u16, Vec<u8>)| *kind);
        let mut out = Vec::new();
        out.u32(flags);
        // The number format is said in full, and borders one by one.
        out.u16(0x8002 | u16::from(code.is_some()));
        out.extend(data);
        Self {
            data: out,
            newer: if newer.is_empty() {
                Vec::new()
            } else {
                [vec![0, 0, 0xFF, 0xFF, 0, 0], properties(&newer)].concat()
            },
            has_number: code.is_some(),
        }
    }

    /// Whether older records say less of it.
    pub(super) fn is_newer(&self) -> bool {
        !self.newer.is_empty()
    }

    /// All of it.
    pub(super) fn whole(&self) -> Vec<u8> {
        [&self.data[..], &self.newer].concat()
    }
}

fn put_font(node: &Node, colors: &Colors, newer: &mut Vec<(u16, Vec<u8>)>, out: &mut Vec<u8>) {
    let start = out.len();
    if let Some(name) = node.child("name").and_then(|n| n.get("val")) {
        let units = limited(&unescape_excel(name), 31);
        out.push(units.len() as u8);
        out.units(&units);
    }
    out.resize(start + 64, 0);
    let size = node.child("sz").and_then(|n| number(n, "val"));
    out.u32(size.map_or(u32::MAX, |s| (s * 20.).round().clamp(20., 8180.) as u32));
    let [bold, italic, strike] = ["b", "i", "strike"].map(|name| on(node, name));
    let under = node.child("u").map(underline);
    let set = |value: Option<bool>, bit: u32| u32::from(value == Some(true)) << bit;
    out.u32(set(italic, 1) | set(strike, 7));
    out.u16(match bold {
        Some(true) => 700,
        Some(false) => 400,
        None => 0xFFFF,
    });
    let place = node.child("vertAlign").map(vertical);
    out.u16(place.unwrap_or(0xFFFF));
    out.push(under.unwrap_or(0xFF));
    out.extend([0; 3]);
    let color = color(node.child("color"));
    if is_newer(color) {
        newer.push((13, full(color)));
    }
    out.u32(match color {
        Color::None => u32::MAX,
        _ => colors.nearest(color, 0x7FFF).into(),
    });
    out.u32(0);
    let mut alone = u32::MAX;
    for (bit, there) in [
        (0, bold.is_some()),
        (1, italic.is_some()),
        (2, under.is_some()),
        (7, strike.is_some()),
    ] {
        alone &= !(u32::from(there) << bit);
    }
    out.u32(alone);
    for there in [place.is_some(), under.is_some(), bold.is_some()] {
        out.u32(u32::from(!there));
    }
    out.u32(1);
    out.extend([0; 8]);
    out.u16(1);
}

/// A look by its number in the workbook's list.
pub(super) fn of_list<'a>(node: &Node, looks: &'a [Node]) -> Option<&'a Node> {
    whole::<usize>(node, "dxfId").and_then(|id| looks.get(id))
}
