//! The sorting a sheet, a filter or a table remembers and the scenarios of
//! a sheet and how it was consolidated as records: the way back from `../sorts.rs`.

use super::super::super::source::{Lost, is_set, rect, rects, whole};
use super::super::super::xml::Node;
use super::super::CONSOLIDATED;
use super::super::sorts::{BY, CONSOLIDATING, FUNCTIONS, SETTINGS, STROKES};
use super::records::{Put, Records};
use super::rules::icon_set;
use crate::cells::unescape_excel;
use zcel_core::{MAX_COLS, MAX_ROWS, MAX_SCENARIO_CELLS};

/// The sort `node`; `None`, with nothing written, when there is something
/// in it that no record says.
pub(super) fn sorting(node: &Node, out: &mut Records) -> Option<()> {
    let mut flags = 0;
    for (at, name) in SETTINGS.into_iter().enumerate() {
        let set = if at == 2 {
            node.get(name) == Some(STROKES)
        } else {
            is_set(node, name, false)
        };
        flags |= u16::from(set) << at;
    }
    let mut data = Vec::new();
    data.u16(flags);
    data.range(rect(node.get("ref")?)?);
    let mut made = Records::default();
    made.put(530, &data);
    for child in node.nodes() {
        if child.is("sortCondition") {
            made.put(532, &key(child)?);
            made.mark(533);
        } else if child.is("mc:AlternateContent") {
            let choice = child.child("mc:Choice")?;
            for child in choice.all("x14:sortCondition") {
                made.put(37, &[1, 0, 2, 14, 0, 0x80]);
                made.put(1152, &key(child)?);
                made.mark(1153);
                made.mark(38);
            }
        } else if !child.is("extLst") {
            return None;
        }
    }
    made.mark(531);
    out.0.extend(made.0);
    Some(())
}

fn key(node: &Node) -> Option<Vec<u8>> {
    let by = node.get("sortBy").unwrap_or(BY[0]);
    let by = BY.iter().position(|name| *name == by)?;
    let (first, second) = match by {
        1 | 2 => (whole::<u32>(node, "dxfId")?, 0),
        3 => match node.get("iconSet") {
            Some(name) => (
                Some(icon_set(Some(name))).filter(|set| *set != u32::MAX)?,
                whole(node, "iconId").unwrap_or(u32::MAX),
            ),
            // By no icon.
            None => (u32::MAX, u32::MAX),
        },
        _ => (0, 0),
    };
    let mut data = Vec::new();
    data.u16(u16::from(is_set(node, "descending", false)) | (by as u16) << 1);
    data.range(rect(node.get("ref")?)?);
    data.u32(first);
    data.u32(second);
    data.wide_or_none(node.get("customList").map(unescape_excel).as_deref());
    Some(data)
}

/// Most letters of a value in a scenario: Excel cuts one that is longer,
/// in either format.
const MAX_VALUE: usize = 255;

/// The scenarios of a sheet, with what is lost of them: one that has more
/// cells than Excel lets it have, and what a value has past [`MAX_VALUE`]
/// letters.
pub(super) fn scenarios(node: &Node, out: &mut Records, lost: &mut Lost) {
    let all: Vec<&Node> = node.all("scenario").collect();
    let made: Vec<Records> = all.iter().filter_map(|node| scenario(node, lost)).collect();
    let whole_list = made.len() == all.len();
    if !whole_list {
        lost.add("some scenarios");
    }
    if made.is_empty() {
        return;
    }
    let mut data = Vec::new();
    for name in ["current", "show"] {
        let place = whole::<u16>(node, name);
        let place = place.filter(|p| whole_list && usize::from(*p) < all.len());
        data.u16(place.unwrap_or(u16::MAX));
    }
    let cells = node.get("sqref").map(rects).unwrap_or_default();
    if cells.is_empty() {
        data.u32(u32::MAX);
    } else {
        data.ranges(&cells);
    }
    out.put(500, &data);
    for scenario in made {
        out.0.extend(scenario.0);
    }
    out.mark(501);
}

fn scenario(node: &Node, lost: &mut Lost) -> Option<Records> {
    let text = |name: &str| unescape_excel(node.get(name).unwrap_or_default()).into_owned();
    let cells: Vec<&Node> = node.all("inputCells").collect();
    let (name, comment, user) = (text("name"), text("comment"), text("user"));
    if !(1..=MAX_SCENARIO_CELLS).contains(&cells.len()) {
        return None;
    }
    let mut out = Records::default();
    let mut data = Vec::new();
    data.u16(cells.len() as u16);
    data.u32(u32::from(is_set(node, "locked", false)));
    data.u32(u32::from(is_set(node, "hidden", false)));
    data.wide(&name);
    data.wide(&comment);
    data.wide(&user);
    out.put(502, &data);
    for cell in cells {
        let [row, _, col, _] = rect(cell.get("r")?)?;
        let whole_value = unescape_excel(cell.get("val").unwrap_or_default());
        let mut size = 0;
        let value: String = whole_value
            .chars()
            .take_while(|c| {
                size += c.len_utf16();
                size <= MAX_VALUE
            })
            .collect();
        if value.len() < whole_value.len() {
            lost.add("the ends of long values in scenarios");
        }
        let mut data = Vec::new();
        data.u32(row);
        data.u32(col);
        data.extend([0; 8]);
        data.u16(whole(cell, "numFmtId").unwrap_or(0));
        data.wide(&value);
        out.put(504, &data);
    }
    out.mark(503);
    Some(out)
}

/// How the sheet was consolidated: by what, and from where.
pub(super) fn consolidation(node: &Node, out: &mut Records, lost: &mut Lost) {
    let function = node.get("function").unwrap_or("sum");
    let Some(function) = FUNCTIONS.iter().position(|name| *name == function) else {
        lost.add(CONSOLIDATED);
        return;
    };
    let mut flags = 0;
    for (bit, name) in CONSOLIDATING.into_iter().enumerate() {
        flags |= u8::from(is_set(node, name, false)) << bit;
    }
    // Excel writes in the third bit, as it should, whether the results are
    // linked, and reads that from the fourth, where it leaves anything.
    flags |= (flags & 4) << 1;
    out.put(495, &[function as u8, flags]);
    let sources: Vec<Vec<u8>> = node
        .child("dataRefs")
        .into_iter()
        .flat_map(|list| list.all("dataRef"))
        .filter_map(|source| {
            let source = data_source(source);
            if source.is_none() {
                lost.add(CONSOLIDATED);
            }
            source
        })
        .collect();
    if !sources.is_empty() {
        out.put(497, &(sources.len() as u32).to_le_bytes());
        for source in sources {
            out.put(499, &source);
        }
        out.mark(498);
    }
    out.mark(496);
}

fn data_source(node: &Node) -> Option<Vec<u8>> {
    let text = |name: &str| node.get(name).map(unescape_excel);
    let mut data = Vec::new();
    match text("name") {
        Some(name) => {
            let builtin = name.strip_prefix("_xlnm.");
            data.extend([1, u8::from(builtin.is_some())]);
            // Fixed numbers, where one that is no name has its cells.
            data.range([MAX_ROWS, MAX_ROWS, MAX_COLS, MAX_COLS]);
            data.wide(builtin.unwrap_or(&name));
        }
        None => {
            data.extend([0, 0]);
            data.range(rect(node.get("ref")?)?);
            data.wide("");
        }
    }
    data.wide(&text("sheet").unwrap_or_default());
    data.wide(node.get("r:id").unwrap_or_default());
    Some(data)
}
