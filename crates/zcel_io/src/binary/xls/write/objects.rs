//! What floats over a sheet: its pictures and shapes, the boxes of notes,
//! and the arrows of a filter, which are objects here ([MS-ODRAW]).

use std::collections::HashMap;

use super::super::super::source::{is_set, links, part};
use super::super::super::xlsb::Range;
use super::super::super::xml::Node;
use super::Writer;
use super::records::{MOST, Pieces, Put, Records, limited};
use super::shapes::{Gathered, Images};
use super::sheet::{Sizes, cell};
use crate::cells::unescape_excel;
use crate::package::threads::read_threads;

/// The shapes one group of numbers has room for.
const GROUP: u32 = 1024;
/// The most objects of a sheet, which two bytes number.
const MOST_OBJECTS: usize = 60_000;
/// The kinds of objects.
const LIST: u16 = 0x14;
const NOTE: u16 = 0x19;

/// The drawings of the workbook: which numbers their shapes have.
#[derive(Default)]
pub(super) struct Drawings {
    /// Each group's drawing, and how many shapes are in it.
    groups: Vec<(u32, u32)>,
    count: u32,
    shapes: u32,
    pub images: Images,
}

impl Drawings {
    /// The number of the first of a drawing's `shapes`, the one the others
    /// are in among them.
    fn add(&mut self, shapes: u32) -> (u32, u32) {
        self.count += 1;
        self.shapes += shapes;
        let first = (self.groups.len() as u32 + 1) * GROUP;
        let mut left = shapes;
        while left > 0 {
            let here = left.min(GROUP);
            self.groups.push((self.count, here));
            left -= here;
        }
        (self.count, first)
    }

    /// What the workbook says of all of them.
    pub(super) fn write(&self, out: &mut Records) {
        let Some((_, last)) = self.groups.last() else {
            return;
        };
        let mut all = Vec::new();
        all.u32(self.groups.len() as u32 * GROUP + last);
        all.u32(self.groups.len() as u32 + 1);
        all.u32(self.shapes);
        all.u32(self.count);
        for (drawing, count) in &self.groups {
            all.u32(*drawing);
            all.u32(*count);
        }
        let mut inside = shape_part(0, 0xF006, &all);
        inside.extend(self.images.write());
        inside.extend(options(&[
            (0x00BF, 0x0008_0008),
            (0x0181, 0x0800_0041),
            (0x01C0, 0x0800_0040),
        ]));
        // The colours offered last.
        let mut colors = Vec::new();
        for index in [13, 12, 23] {
            colors.u32(0x0800_0000 | index);
        }
        colors.u32(0x1000_00F7);
        inside.extend(shape_part(0x40, 0xF11E, &colors));
        out.put(0x00EB, &shape_part(0x0F, 0xF000, &inside));
    }
}

/// A part of a drawing: its version and instance, its kind and its size
/// come first.
pub(super) fn shape_part(head: u16, kind: u16, data: &[u8]) -> Vec<u8> {
    let mut out = part_of(head, kind, data.len());
    out.extend(data);
    out
}

pub(super) fn part_of(head: u16, kind: u16, size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.u16(head);
    out.u16(kind);
    out.u32(size as u32);
    out
}

fn options(list: &[(u16, u32)]) -> Vec<u8> {
    let mut data = Vec::new();
    for (name, value) in list {
        data.u16(*name);
        data.u32(*value);
    }
    shape_part((list.len() as u16) << 4 | 3, 0xF00B, &data)
}

/// A shape's part, `kind` being what it is by its instance, but for what
/// is written after its object.
fn shape(kind: u16, look: &[(u16, u32)], anchor: &[u16; 9], more: usize) -> Vec<u8> {
    let mut data = Vec::new();
    // Its number is put in when it is written.
    data.u32(0);
    // It has an anchor and is of a kind.
    data.u32(0x0A00);
    let mut inside = shape_part(kind << 4 | 2, 0xF00A, &data);
    inside.extend(options(look));
    let anchor: Vec<u8> = anchor.iter().flat_map(|n| n.to_le_bytes()).collect();
    inside.extend(shape_part(0, 0xF010, &anchor));
    // Its object comes after it, in a record of its own.
    inside.extend(shape_part(0, 0xF011, &[]));
    let mut out = part_of(0x0F, 0xF004, inside.len() + more);
    out.extend(inside);
    out
}

/// An object's record: what it is, and what else is said of its kind.
pub(super) fn object(kind: u16, number: u16, flags: u16, more: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.u16(0x15);
    out.u16(18);
    out.u16(kind);
    out.u16(number);
    out.u16(flags);
    out.extend([0; 12]);
    out.extend(more);
    out.extend([0; 4]);
    out
}

/// The part a text comes after.
pub(super) const TEXT: [u8; 8] = [0, 0, 0x0D, 0xF0, 0, 0, 0, 0];

/// What a box says: its text, how it lies, and the formula of the cell
/// whose text it is.
#[derive(Default)]
pub(super) struct Said {
    pub text: super::styles::Text,
    pub flags: u16,
    pub turned: u16,
    pub link: Vec<u8>,
}

/// A shape on its way: its part of the drawing, and the records after it.
#[derive(Default)]
pub(super) struct Piece {
    pub art: Vec<u8>,
    pub object: Vec<u8>,
    pub text: Option<Said>,
    /// The records of a chart, which come after its object.
    pub chart: Vec<u8>,
    /// Where in `art` its number goes.
    pub number_at: usize,
    /// Where in `object` an option button says which comes after it.
    pub next_at: Option<usize>,
}

impl Piece {
    /// How much of the drawing is its own, without that of the members a
    /// group has after it.
    pub(super) fn own_size(&self) -> usize {
        self.art.len() + self.text.as_ref().map_or(0, |_| TEXT.len())
    }
}

struct Note {
    at: (u32, u32),
    author: String,
    text: super::styles::Text,
    shown: bool,
    anchor: [u16; 8],
    /// The colour of its box, unless it is that of tips.
    color: Option<u32>,
}

/// Where a note's box is, and whether it is always shown.
#[derive(Default)]
struct Box {
    corners: Option<[u32; 8]>,
    shown: bool,
    color: Option<u32>,
}

impl Writer<'_> {
    pub(super) fn objects(
        &mut self,
        root: &Node,
        part_name: &str,
        place: usize,
        sizes: &Sizes,
        out: &mut Records,
    ) {
        let mut notes = self.notes(root, part_name, sizes);
        let arrows = arrows(root);
        let own = notes.len() + arrows.len();
        let of_sheet = links(self.archive, part_name);
        let drawing = root.child("drawing").and_then(|d| d.get("r:id"));
        let drawing = drawing.and_then(|id| of_sheet.get(id));
        let controls = self.controls(root, part_name);
        let most = MOST_OBJECTS.saturating_sub(own);
        let mut gathered = match drawing {
            Some(link) => self.shapes(&link.target, place, sizes, most, controls),
            None => Gathered::none(controls),
        };
        let mut pieces = std::mem::take(&mut gathered.pieces);
        if !gathered.controls.join(&mut pieces) {
            self.lost.add(super::controls::CONTROLS);
        }
        for (row, col) in &arrows {
            let look = [
                (0x007F, 0x0104_0104),
                (0x00BF, 0x0008_0008),
                (0x01FF, 0x0008_0000),
                (0x03BF, 0x0002_0000),
            ];
            let anchor = [1, *col, 0, *row, 0, col + 1, 0, row + 1, 0];
            pieces.push(Piece {
                art: shape(201, &look, &anchor, 0),
                object: object(LIST, 0, 0x2101, &ARROW),
                number_at: 16,
                ..Piece::default()
            });
        }
        let before_notes = pieces.len();
        for note in &mut notes {
            // The colours of tips, a shadow, and whether it is hidden.
            let color = note.color.unwrap_or(0x0800_0050);
            let look = [
                (0x0080, 0),
                (0x008B, 2),
                (0x00BF, 0x0008_0008),
                (0x0158, 0),
                (0x0181, color),
                (0x0183, color),
                (0x0185, 0x1000_00F4),
                (0x01C0, 0x0800_0051),
                (0x01C3, 0x1000_00F4),
                (0x0201, 0x0800_0051),
                (0x0203, 0x1000_00F4),
                (0x023F, 0x0003_0003),
                (0x03BF, 0x0002_0000 | u32::from(!note.shown) << 1),
            ];
            let mut anchor = [3; 9];
            anchor[1..].copy_from_slice(&note.anchor);
            let mut more = Vec::new();
            // What makes it a note's: an id, and nothing shared.
            more.u16(0x0D);
            more.u16(22);
            more.extend([0; 22]);
            pieces.push(Piece {
                // The text of a box is a part of its shape, after its object.
                art: shape(202, &look, &anchor, TEXT.len()),
                object: object(NOTE, 0, 0x4011, &more),
                text: Some(Said {
                    text: std::mem::take(&mut note.text),
                    // To the left, from the top, and locked.
                    flags: 0x0212,
                    ..Said::default()
                }),
                number_at: 16,
                ..Piece::default()
            });
        }
        let count = pieces.len();
        if count == 0 {
            return;
        }
        let (drawing, first) = self.drawings.add(count as u32 + 1);
        // The first shape is the one the others are in.
        let mut patriarch = shape_part(1, 0xF009, &[0; 16]);
        let mut data = Vec::new();
        data.u32(first);
        data.u32(5);
        patriarch.extend(shape_part(2, 0xF00A, &data));
        let patriarch = shape_part(0x0F, 0xF004, &patriarch);
        let size = patriarch.len() + pieces.iter().map(Piece::own_size).sum::<usize>();
        let rules = gathered.rules(first + 1);
        let mut data = Vec::new();
        data.u32(count as u32 + 1);
        data.u32(first + count as u32);
        let about = shape_part((drawing.min(0xFFE) as u16) << 4, 0xF008, &data);
        let mut start = part_of(0x0F, 0xF002, about.len() + 8 + size + rules.len());
        start.extend(about);
        start.extend(part_of(0x0F, 0xF003, size));
        start.extend(patriarch);

        for (i, mut piece) in pieces.into_iter().enumerate() {
            let number = first + 1 + i as u32;
            piece.art[piece.number_at..piece.number_at + 4].copy_from_slice(&number.to_le_bytes());
            // After what it is and its size, and its kind.
            piece.object[6..8].copy_from_slice(&(i as u16 + 1).to_le_bytes());
            start.extend(piece.art);
            out.put(0x00EC, &start);
            start.clear();
            out.put(0x005D, &piece.object);
            out.0.append(&mut piece.chart);
            if let Some(said) = &piece.text {
                out.put(0x00EC, &TEXT);
                put_text(said, out);
            }
        }
        // What says which shapes are joined ends the drawing.
        if !rules.is_empty() {
            out.put(0x00EC, &rules);
        }
        for (i, note) in notes.iter().enumerate() {
            let mut data = Vec::new();
            data.u16(note.at.0 as u16);
            data.u16(note.at.1 as u16);
            data.u16(u16::from(note.shown) << 1);
            data.u16((before_notes + i) as u16 + 1);
            let units = limited(&note.author, 54);
            // An author of no name is not one Excel reads.
            let units = if units.is_empty() { vec![0x20] } else { units };
            data.u16(units.len() as u16);
            data.units(&units);
            data.push(0);
            out.put(0x001C, &data);
        }
    }

    /// The notes of a sheet, in the order of their cells.
    fn notes(&mut self, whole: &Node, sheet: &str, sizes: &Sizes) -> Vec<Note> {
        let of_sheet = links(self.archive, sheet);
        let target = |kind: &str| {
            let link = of_sheet.values().find(|link| link.kind == kind);
            link.map(|link| link.target.as_str())
        };
        let Some(root) = target("comments").and_then(|name| part(self.archive, name)) else {
            return Vec::new();
        };
        // The pictures of headers are in a drawing of the same kind.
        let own = whole.child("legacyDrawing").and_then(|d| d.get("r:id"));
        let own = own.and_then(|id| of_sheet.get(id));
        let boxes = self.boxes(own.map(|link| link.target.as_str()));
        let threads: HashMap<_, _> = target("threadedComment")
            .and_then(|name| self.archive.read_entry(name))
            .map_or_else(Vec::new, |xml| read_threads(&xml, &self.persons))
            .into_iter()
            .map(|(at, note)| ((at.row, at.col), note))
            .collect();
        let authors: Vec<String> = root
            .child("authors")
            .into_iter()
            .flat_map(|a| a.all("author"))
            .map(|a| unescape_excel(&a.text()).into_owned())
            .collect();
        let mut out = Vec::new();
        for node in root
            .child("commentList")
            .into_iter()
            .flat_map(|l| l.all("comment"))
        {
            let Some(at) = cell(node, "ref").filter(|_| out.len() < MOST_OBJECTS) else {
                self.lost.add("some notes");
                continue;
            };
            let at = (at.row, at.col);
            let author = node.get("authorId").and_then(|id| id.parse::<usize>().ok());
            let mut author = author.and_then(|id| authors.get(id)).cloned();
            let place = boxes.get(&at);
            let nothing = Node::default();
            let text = node.child("text").unwrap_or(&nothing);
            let mut text = self.styles.rich(text, true, &mut self.lost);
            // Excel's own notes end their lines with one character.
            text.text = text.text.replace("\r\n", "\n");
            if let Some(thread) = threads.get(&at) {
                text = super::styles::Text {
                    text: as_note(thread),
                    ..Default::default()
                };
                author.clone_from(&thread.author);
            }
            let corners = place.and_then(|p| p.corners).unwrap_or_else(|| {
                let top = at.0.saturating_sub(1);
                [at.1 + 1, 15, top, 10, at.1 + 3, 15, top + 4, 4]
            });
            out.push(Note {
                at,
                author: author.unwrap_or_default(),
                text,
                shown: place.is_some_and(|p| p.shown),
                color: place.and_then(|p| p.color),
                anchor: sizes.anchor(corners),
            });
        }
        out.sort_by_key(|note| note.at);
        out
    }

    /// The boxes of the notes in a drawing, by their cells.
    fn boxes(&mut self, name: Option<&str>) -> HashMap<(u32, u32), Box> {
        let mut out = HashMap::new();
        let Some(root) = name.and_then(|name| part(self.archive, name)) else {
            return out;
        };
        for shape in root.all("v:shape") {
            let Some(data) = shape
                .child("x:ClientData")
                .filter(|d| d.get("ObjectType") == Some("Note"))
            else {
                continue;
            };
            let number = |name: &str| data.child(name)?.text().trim().parse::<u32>().ok();
            let (Some(row), Some(col)) = (number("x:Row"), number("x:Column")) else {
                continue;
            };
            let fill = shape.get("fillcolor").unwrap_or("#ffffe1");
            let usual = ["#ffffe1", "infobackground"]
                .iter()
                .any(|usual| fill.to_ascii_lowercase().starts_with(usual));
            let digits = fill.strip_prefix('#').and_then(|f| f.split(' ').next());
            let color = digits.and_then(|digits| {
                let color = u32::from_str_radix(digits, 16).ok()?;
                match digits.len() {
                    6 => Some(color),
                    // One digit stands for two alike.
                    3 => Some((color >> 8 << 16 | color >> 4 << 8 & 0xF00 | color & 15) * 17),
                    _ => None,
                }
            });
            let color = color.filter(|_| !usual).map(|c| {
                let [_, r, g, b] = c.to_be_bytes();
                u32::from_le_bytes([r, g, b, 0])
            });
            if !usual && color.is_none()
                || shape
                    .child("v:fill")
                    .is_some_and(|f| f.get("type").is_some())
            {
                self.lost.add("the colors of notes");
            }
            let corners: Option<Vec<u32>> = data
                .child("x:Anchor")
                .and_then(|a| a.text().split(',').map(|n| n.trim().parse().ok()).collect());
            let shown = data
                .child("x:Visible")
                .is_some_and(|v| !v.text().trim().eq_ignore_ascii_case("false"));
            let corners = corners.and_then(|c| c.try_into().ok());
            out.insert(
                (row, col),
                Box {
                    corners,
                    shown,
                    color,
                },
            );
        }
        out
    }
}

/// What a thread of comments says, as a note does: who said it before
/// each.
fn as_note(thread: &zcel_core::Note) -> String {
    let said = |author: &Option<String>, text: &str| match author {
        Some(author) if !author.is_empty() => format!("{author}:\n{text}"),
        _ => text.to_owned(),
    };
    let first = said(&thread.author, &thread.text);
    let replies = thread.replies.iter().map(|r| said(&r.author, &r.text));
    [first]
        .into_iter()
        .chain(replies)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The rest of an arrow's object: a list of which 8 rows show.
const ARROW: [u8; 44] = [
    0x0C, 0, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x64, 0, 1, 0, 0x0A, 0, 0, 0, 0x10, 0, 1, 0, 0x13, 0,
    0xEE, 0x1F, 0, 0, 0, 0, 4, 0, 1, 3, 0, 0, 2, 0, 8, 0, 0, 0,
];

/// The cells with an arrow: those of a filter's first row but the columns
/// that show none.
fn arrows(root: &Node) -> Vec<(u16, u16)> {
    let Some(node) = root.child("autoFilter") else {
        return Vec::new();
    };
    let Some([row, _, first, last]) = super::sheet::range(node, "ref") else {
        return Vec::new();
    };
    let hidden: Vec<u32> = node
        .all("filterColumn")
        .filter(|c| is_set(c, "hiddenButton", false) || !is_set(c, "showButton", true))
        .filter_map(|c| c.get("colId")?.parse().ok())
        .collect();
    (first..=last)
        .filter(|col| !hidden.contains(&(col - first)))
        .map(|col| (row as u16, col as u16))
        .collect()
}

/// The text of a box, whose characters and fonts are in the records after.
fn put_text(said: &Said, out: &mut Records) {
    let text = &said.text;
    let units = limited(&text.text, 32_767);
    let mut runs: Vec<(u16, u16)> = text.runs.clone();
    if units.is_empty() {
        runs.clear();
    } else if runs.first().is_none_or(|run| run.0 != 0) {
        runs.insert(0, (0, 0));
    }
    runs.retain(|run| usize::from(run.0) < units.len());
    // As many as one record has room for.
    runs.truncate(MOST / 8 - 1);
    if !runs.is_empty() {
        runs.push((units.len() as u16, 0));
    }
    let mut data = Vec::new();
    data.u16(said.flags);
    data.u16(said.turned);
    data.extend([0; 6]);
    data.u16(units.len() as u16);
    data.u16(runs.len() as u16 * 8);
    data.u16(0);
    if said.link.is_empty() {
        data.u16(0);
    } else {
        // Padded to a whole number of pairs of bytes.
        let size = said.link.len() + 6;
        data.u16(size.next_multiple_of(2) as u16);
        data.u16(said.link.len() as u16);
        data.u32(0);
        data.extend(&said.link);
        data.extend(vec![0; size % 2]);
    }
    out.put(0x01B6, &data);
    if units.is_empty() {
        return;
    }
    let wide = units.iter().any(|unit| *unit > 0xFF);
    let mut pieces = Pieces::new(vec![wide.into()]);
    pieces.chars(&units);
    for piece in &pieces.0 {
        out.put(super::super::CONTINUE, piece);
    }
    let mut data = Vec::new();
    for (at, font) in runs {
        data.u16(at);
        data.u16(font);
        data.u32(0);
    }
    out.put(super::super::CONTINUE, &data);
}

/// How far in a cell something is, in the parts of it the records count.
fn part_in(pixels: f64, size: u32, parts: u32) -> u16 {
    if size == 0 {
        return 0;
    }
    let value = pixels * f64::from(parts) / f64::from(size);
    value.round().clamp(0., f64::from(parts - 1)) as u16
}

impl Sizes {
    /// An anchor's corners in columns, rows and pixels, in the records'
    /// parts of them.
    fn anchor(&self, [c1, x1, r1, y1, c2, x2, r2, y2]: [u32; 8]) -> [u16; 8] {
        let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(f64::from);
        self.place([(c1, x1), (r1, y1)], [(c2, x2), (r2, y2)])
    }

    /// The same of two corners, each a column and a row and how far in it.
    pub(super) fn place(
        &self,
        [(c1, x1), (r1, y1)]: [(u32, f64); 2],
        [(c2, x2), (r2, y2)]: [(u32, f64); 2],
    ) -> [u16; 8] {
        // One that reaches past the last cell is moved until it does not.
        let (right, down) = (c2.saturating_sub(255), r2.saturating_sub(65_535));
        let (c1, c2) = (c1.saturating_sub(right), c2 - right);
        let (r1, r2) = (r1.saturating_sub(down), r2 - down);
        let col = |c: u32, x: f64| {
            let c = c.min(255);
            [c as u16, part_in(x, self.width(c), 1024)]
        };
        let row = |r: u32, y: f64| {
            let r = r.min(65_535);
            [r as u16, part_in(y, self.height(r), 256)]
        };
        let ([a, b], [c, d], [e, f], [g, h]) = (col(c1, x1), row(r1, y1), col(c2, x2), row(r2, y2));
        [a, b, c, d, e, f, g, h]
    }
}

/// The cells of a filter, for its name.
pub(super) fn name_of_filter(sheet: &str, [r1, r2, c1, c2]: Range) -> String {
    format!(
        "'{}'!${}${}:${}${}",
        sheet.replace('\'', "''"),
        zcel_core::column_name(c1),
        r1 + 1,
        zcel_core::column_name(c2),
        r2 + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The box of a note in the last cell is as large as others.
    #[test]
    fn a_box_past_the_last_cell_is_moved() {
        let sizes = Sizes::new(&Node::default(), HashMap::new());
        let [c1, _, r1, _, c2, _, r2, _] = sizes.anchor([256, 15, 65_534, 10, 258, 15, 65_538, 4]);
        assert_eq!([c1, r1, c2, r2], [253, 65_531, 255, 65_535]);
    }
}
