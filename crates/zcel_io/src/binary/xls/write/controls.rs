//! Form controls ([MS-XLS] 2.5.143). The package has each in four places
//! (see `package/controls.rs`); here it is a shape of a kind of its own,
//! whose object's record says all of it: its state, the cell it is linked
//! to, the cells or the lines a list offers, and the macro it runs.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use zcel_core::shape::text::TextBody;
use zcel_core::shape::{Object, ObjectKind, Shape};

use super::super::super::source::{is_set, links, part, rect, whole};
use super::super::super::xlsb::write::tokens::Place;
use super::super::super::xml::Node;
use super::Writer;
use super::objects::{self, Piece};
use super::records::{MOST, Put, limited};
use super::shapes::{At, Drawing, Found, Gathered, Properties, finished};

pub(super) const CONTROLS: &str = "form controls";
const CELLS: &str = "some cells form controls are linked to";
const MACROS: &str = "the macros some shapes run";
const LINES: &str = "the last lines of long lists";

const OPTION: u16 = 0x0C;
const GROUP: u16 = 0x13;

/// What a legacy drawing calls the kinds of controls; its other objects are
/// notes and pictures.
const KINDS: [&str; 11] = [
    "Button", "Checkbox", "Dialog", "Drop", "Edit", "GBox", "Label", "List", "Radio", "Scroll",
    "Spin",
];

/// The settings of an object that is for the program alone to draw.
const SYSTEM: u32 = 0x0800_0000;

/// The controls of a sheet, by the numbers of their shapes.
#[derive(Default)]
pub(super) struct Controls {
    all: HashMap<u32, Control>,
    /// Those written: a drawing may have two that stand for one.
    written: HashSet<u32>,
    /// The option buttons and the group boxes, by their pieces, with the
    /// corners of those over cells.
    options: Vec<(usize, Option<[u16; 8]>)>,
    boxes: Vec<(usize, [u16; 8])>,
}

/// What the sheet, its part and its shape say of one.
struct Control {
    name: String,
    /// What the sheet says of its object.
    look: Node,
    props: Rc<Node>,
    shape: Node,
}

/// The local name of a node.
fn is(node: &Node, name: &str) -> bool {
    crate::package::local(&node.tag.name) == name
}

/// The elements called `name` in `node`, or in what is for newer readers
/// of it.
fn wrapped<'a>(node: &'a Node, name: &'a str) -> Vec<&'a Node> {
    node.nodes()
        .flat_map(|n| {
            if is(n, "AlternateContent") {
                let ways = n.nodes().filter(|way| is(way, "Choice"));
                ways.flat_map(|way| way.nodes().filter(|n| is(n, name)))
                    .collect()
            } else if is(n, name) {
                vec![n]
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// The number of a shape by its id.
fn number_in(id: Option<&str>) -> Option<u32> {
    id?.strip_prefix("_x0000_s")?.parse().ok()
}

impl Writer<'_> {
    /// The controls of the sheet `root`, which is the part `name`.
    pub(super) fn controls(&mut self, root: &Node, name: &str) -> Controls {
        let mut out = Controls::default();
        let items: Vec<&Node> = wrapped(root, "controls")
            .into_iter()
            .flat_map(|list| wrapped(list, "control"))
            .collect();
        let of_sheet = links(self.archive, name);
        let link = |id: Option<&str>| of_sheet.get(id?).filter(|l| !l.external);
        let legacy = link(root.child("legacyDrawing").and_then(|d| d.get("r:id")));
        let legacy = legacy.and_then(|link| part(self.archive, &link.target));
        let mut shapes: HashMap<u32, &Node> = HashMap::new();
        for shape in legacy.iter().flat_map(Node::nodes) {
            let number = number_in(shape.get("o:spid")).or_else(|| number_in(shape.get("id")));
            if let Some(number) = number.filter(|_| is(shape, "shape")) {
                shapes.entry(number).or_insert(shape);
            }
        }
        // Those of an .xlsb and of Excel 2007 have nothing but that shape.
        let known: HashSet<u32> = items.iter().filter_map(|i| whole(i, "shapeId")).collect();
        let alone = |(number, shape): (&u32, &&Node)| {
            let data = shape.nodes().find(|n| is(n, "ClientData"));
            let kind = data.and_then(|d| d.get("ObjectType")).unwrap_or_default();
            KINDS.contains(&kind) && !known.contains(number)
        };
        if shapes.iter().any(alone) {
            self.lost.add(CONTROLS);
        }
        let mut parts: HashMap<&str, Option<Rc<Node>>> = HashMap::new();
        for item in items {
            // The others are ActiveX ones, which are named by their parts.
            let Some(link) = link(item.get("r:id")).filter(|l| l.kind == "ctrlProp") else {
                continue;
            };
            let props = parts
                .entry(&link.target)
                .or_insert_with(|| part(self.archive, &link.target).map(Rc::new));
            let (Some(props), Some(number)) = (props.clone(), whole(item, "shapeId")) else {
                self.lost.add(CONTROLS);
                continue;
            };
            // The same shape again: a long one is not kept each time.
            if out.all.contains_key(&number) {
                continue;
            }
            let control = Control {
                name: item.get("name").unwrap_or_default().to_owned(),
                look: item
                    .nodes()
                    .find(|n| is(n, "controlPr"))
                    .cloned()
                    .map_or_else(Node::default, |mut look| {
                        look.children.clear();
                        look
                    }),
                props,
                shape: shapes.get(&number).copied().cloned().unwrap_or_default(),
            };
            out.all.insert(number, control);
        }
        out
    }

    /// Writes the control that `found` stands for; whether it is one.
    pub(super) fn control(
        &mut self,
        found: &Found,
        at: &At,
        drawing: &Drawing,
        out: &mut Gathered,
    ) {
        let number = found
            .tag(":compatExt ")
            .and_then(|t| number_in(t.get("spid").as_deref()));
        let Some(number) = number else { return };
        if !out.controls.written.insert(number) {
            return;
        }
        // Another program's object is named with those.
        let Some(control) = out.controls.all.remove(&number) else {
            return;
        };
        let place = out.pieces.len();
        let Some(piece) = self.control_piece(&control, found, at, drawing) else {
            self.lost.add(CONTROLS);
            return;
        };
        found.note(place, out);
        let corners = match at {
            At::Cells(_, corners, _) => Some(*corners),
            At::Group => None,
        };
        match (kind_of(&control.props), corners) {
            (Some(OPTION), corners) => out.controls.options.push((place, corners)),
            (Some(GROUP), Some(corners)) => out.controls.boxes.push((place, corners)),
            _ => {}
        }
        out.pieces.push(piece);
    }

    fn control_piece(
        &mut self,
        control: &Control,
        found: &Found,
        at: &At,
        drawing: &Drawing,
    ) -> Option<Piece> {
        let kind = kind_of(&control.props)?;
        let look = &control.look;
        // The stand-in has where it is and its text; the rest is said by
        // the sheet and by its shape.
        let mut object = Object {
            hidden: is_hidden(&control.shape),
            description: look.get("altText").map(str::to_owned),
            ..found.object.clone()
        };
        if !control.name.is_empty() {
            object.name.clone_from(&control.name);
        }
        let own = Found {
            object: &object,
            ..*found
        };
        let mut properties = Properties::default();
        self.common(&mut properties, &own, drawing);
        let runs = self.runs(look.get("macro"));
        if !runs.is_empty() {
            let hidden = u32::from(object.hidden) * 0x0002_0002;
            properties.set(0x03BF, 0x0008_0008 | hidden);
        }
        paint(kind, &control.shape, &mut properties);
        let mut text = None;
        if has_text(kind) {
            let plain = Shape::default();
            let shape = match &found.object.kind {
                ObjectKind::Shape(shape) => shape,
                _ => &plain,
            };
            let nothing = TextBody::default();
            let body = shape.text.as_ref().unwrap_or(&nothing);
            // Its margins and how it lies are those of its kind.
            let mut said = self.said(shape, body, &mut Properties::default(), drawing);
            if kind != GROUP && !is_set(&control.props, "lockText", false) {
                said.flags &= !0x0200;
            }
            said.turned = 0;
            said.link.clear();
            text = Some(said);
        }
        let mut flags = at.flags() & !0x11;
        for (bit, name, usual) in [
            (0x0001, "locked", true),
            (0x0004, "defaultSize", true),
            (0x0010, "print", true),
            (0x2000, "autoFill", true),
            (0x4000, "autoLine", true),
        ] {
            if is_set(look, name, usual) {
                flags |= bit;
            }
        }
        flags &= 0x6015;
        let (more, next_at) = self.about(kind, control, &runs, drawing.sheet);
        let mut record = objects::object(kind, 0, flags, &more);
        if has_lines(kind) {
            // The lines of a list end it.
            record.truncate(record.len() - 4);
        }
        Some(Piece {
            next_at: next_at.map(|at| at + 22),
            ..finished(201, &object, at, properties, record, text)
        })
    }

    /// What the object's record says of a control after what it is, and
    /// where in that the number of the next option button goes.
    fn about(
        &mut self,
        kind: u16,
        control: &Control,
        runs: &[u8],
        sheet: usize,
    ) -> (Vec<u8>, Option<usize>) {
        let props = &*control.props;
        let data = control.shape.nodes().find(|n| is(n, "ClientData"));
        let said = |name: &str| {
            let field = data?.nodes().find(|n| is(n, name))?;
            field.text().trim().parse::<i64>().ok()
        };
        let number = |name: &str| whole::<i64>(props, name);
        let small =
            |value: Option<i64>, usual: u16| value.map_or(usual, |v| v.clamp(0, 0x7FFF) as u16);
        let checked = match props.get("checked") {
            Some("Checked") => 1,
            Some("Mixed") => 2,
            _ => 0,
        };
        let flat = u16::from(is_set(props, "noThreeD", false) || is_set(props, "noThreeD2", false));
        let key = small(said("Accel"), 0);
        let has_state = matches!(kind, 0x0B | OPTION);
        let is_list = has_lines(kind);
        let is_bar = matches!(kind, 0x10 | 0x11);
        let mut out = Vec::new();
        let mut words = |part: u16, words: &[u16]| {
            out.u16(part);
            out.u16(words.len() as u16 * 2);
            for word in words {
                out.u16(*word);
            }
        };
        if has_state {
            words(0x0A, &[checked, 0, 0, 0, 0, 3]);
        }
        if kind == OPTION {
            words(0x0B, &[0; 3]);
        }
        let lines = match props.get("fmlaRange").filter(|_| is_list) {
            Some(range) => lines_of(range),
            None => props.child("itemLst").map_or(0, |l| l.nodes().count()),
        };
        let shown = small(number("dropLines"), 8);
        if is_list || is_bar {
            let of = |name: &str, field: &str| number(name).or_else(|| said(field));
            let page = small(of("page", "Page"), 10);
            let most = if is_list { 0 } else { 100 };
            words(
                0x0C,
                &[
                    0,
                    0,
                    small(of("val", "Val"), 0),
                    small(of("min", "Min"), 0),
                    small(of("max", "Max"), most),
                    small(of("inc", "Inc"), 1),
                    page,
                    u16::from(is_set(props, "horiz", false)),
                    if is_list { 0x10 } else { 0x23 },
                    1,
                ],
            );
        }
        if !runs.is_empty() {
            put_formula(0x04, runs, &mut out);
        }
        if let Some(link) = props.get("fmlaLink").filter(|l| !l.trim().is_empty())
            && let Some(tokens) = self.cells_of(link, sheet)
        {
            let part = if has_state { 0x14 } else { 0x0E };
            put_formula(part, &tokens, &mut out);
        }
        let mut next_at = None;
        if has_state {
            for word in [0x12, 8, checked, key, 0, 2 | flat] {
                out.u16(word);
            }
        }
        if kind == OPTION {
            next_at = Some(out.len() + 4);
            for word in [0x11, 4, 0, 0] {
                out.u16(word);
            }
        }
        if kind == GROUP {
            for word in [0x0F, 6, key, 0, flat] {
                out.u16(word);
            }
        }
        if is_list {
            let range = props.get("fmlaRange").filter(|r| !r.trim().is_empty());
            let range = range.and_then(|range| self.cells_of(range, sheet));
            let picks = match props.get("seltype") {
                Some("multi") => 1,
                Some("extended") => 2,
                _ => 0,
            };
            // How much there is room for: its size is as if it took all
            // that a record holds.
            out.u16(0x13);
            out.u16((MOST - 22 - out.len() - 2) as u16);
            put_tokens(&range.clone().unwrap_or_default(), &mut out);
            let lines_at = out.len();
            out.u16(0);
            let mut picked: Vec<usize> = Vec::new();
            if picks == 0 {
                out.u16(small(number("sel"), 0));
            } else {
                out.u16(0);
                let list = props.get("multiSel").unwrap_or_default();
                picked.extend(
                    list.split(',')
                        .filter_map(|n| n.trim().parse::<usize>().ok()),
                );
            }
            let own = range.is_none() && lines > 0;
            out.u16(u16::from(own) << 1 | flat << 3 | picks << 4);
            out.u16(0);
            if kind == 0x14 {
                out.u16(match props.get("dropStyle") {
                    Some("comboedit") => 1,
                    Some("simple") => 2,
                    _ => 0,
                });
                out.u16(shown);
                out.u16(small(number("widthMin"), 0));
                // No text of its own.
                out.extend([0; 4]);
            }
            let room = MOST - 22;
            let mut count = lines;
            if own {
                count = 0;
                for item in props.child("itemLst").into_iter().flat_map(Node::nodes) {
                    let units = limited(item.get("val").unwrap_or_default(), 255);
                    let wide = units.iter().any(|unit| *unit > 0xFF);
                    let size = 3 + units.len() * if wide { 2 } else { 1 };
                    // One byte more for whether it is chosen.
                    let marks = if picks == 0 { 0 } else { count + 1 };
                    if out.len() + size + marks > room {
                        break;
                    }
                    out.u16(units.len() as u16);
                    out.units(&units);
                    count += 1;
                }
            } else if picks != 0 {
                count = count.min(room - out.len());
            }
            // Those of cells are the cells', and only what is chosen of
            // them is said here.
            if own && count < lines || picked.iter().any(|line| *line > count) {
                self.lost.add(LINES);
            }
            if picks != 0 {
                let mut marks = vec![0; count];
                for line in picked {
                    if let Some(mark) = line.checked_sub(1).and_then(|l| marks.get_mut(l)) {
                        *mark = 1;
                    }
                }
                out.extend(marks);
            }
            let count = (count.min(0x7FFF) as u16).to_le_bytes();
            out[lines_at..lines_at + 2].copy_from_slice(&count);
        }
        (out, next_at)
    }

    /// The tokens of the cells `text` names, for a control.
    fn cells_of(&mut self, text: &str, sheet: usize) -> Option<Vec<u8>> {
        let place = Place::List { sheet, at: (0, 0) };
        let found = self.formulas.compile(text, place);
        let found = found.filter(|f| !f.gone && !f.beyond && f.arrays.is_empty());
        if found.is_none() {
            self.lost.add(CELLS);
        }
        found.map(|f| f.tokens)
    }

    /// The tokens of the macro `name`, which an object runs; none for no
    /// name.
    pub(super) fn runs(&mut self, name: Option<&str>) -> Vec<u8> {
        let name = name.unwrap_or_default();
        // One of this workbook may be said to be.
        let name = name.strip_prefix("[0]!").unwrap_or(name);
        if name.is_empty() {
            return Vec::new();
        }
        if name.contains('!') {
            let place = Place::Name { sheet: None };
            let found = self.formulas.compile(name, place);
            let found = found.filter(|f| !f.gone && !f.beyond && f.arrays.is_empty());
            return found.map(|f| f.tokens).unwrap_or_else(|| {
                self.lost.add(MACROS);
                Vec::new()
            });
        }
        // A macro is a name with no formula, as Excel has it.
        let place = self.formulas.links.name(name, None);
        if name.encode_utf16().count() > 255 || place >= usize::from(u16::MAX) {
            self.lost.add(MACROS);
            return Vec::new();
        }
        let mut out = vec![0x23];
        out.u32(place as u32 + 1);
        out
    }

    /// The part of an object's record for the macro an element of a
    /// drawing runs.
    pub(super) fn macro_of(&mut self, found: &Found) -> Vec<u8> {
        let name = crate::package::split_element(&found.element.xml);
        let name = name.and_then(|(tag, _)| tag.get("macro"));
        let runs = self.runs(name.as_deref());
        let mut out = Vec::new();
        if !runs.is_empty() {
            put_formula(0x04, &runs, &mut out);
        }
        out
    }
}

impl Controls {
    /// Has each option button say which comes after it in its group, those
    /// in one box or in none, and the last that the first does. Whether
    /// each control of the sheet was written.
    pub(super) fn join(&self, pieces: &mut [Piece]) -> bool {
        // The smallest box around one is the last inside the others.
        let mut boxes: Vec<&(usize, [u16; 8])> = self.boxes.iter().take(1000).collect();
        let size = |[c1, _, r1, _, c2, _, r2, _]: [u16; 8]| {
            (u32::from(c2) - u32::from(c1.min(c2))) * (u32::from(r2) - u32::from(r1.min(r2)))
        };
        boxes.sort_by_key(|(_, corners)| size(*corners));
        let mut groups: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
        for (piece, corners) in &self.options {
            let around = corners.and_then(|own| {
                let found = boxes.iter().find(|(_, corners)| encloses(corners, &own));
                found.map(|(piece, _)| *piece)
            });
            match groups.iter_mut().find(|(of, _)| *of == around) {
                Some((_, members)) => members.push(*piece),
                None => groups.push((around, vec![*piece])),
            }
        }
        for (_, members) in &groups {
            for (i, piece) in members.iter().enumerate() {
                let next = members[(i + 1) % members.len()];
                let piece = &mut pieces[*piece];
                let Some(at) = piece.next_at else { continue };
                piece.object[at..at + 2].copy_from_slice(&(next as u16 + 1).to_le_bytes());
                piece.object[at + 2] = u8::from(i == 0);
            }
        }
        self.all.is_empty()
    }
}

/// Whether the box with the corners `a` has all of `b` in it.
fn encloses(a: &[u16; 8], b: &[u16; 8]) -> bool {
    let [c1, x1, r1, y1, c2, x2, r2, y2] = *a;
    let [d1, u1, s1, v1, d2, u2, s2, v2] = *b;
    (c1, x1) <= (d1, u1) && (r1, y1) <= (s1, v1) && (d2, u2) <= (c2, x2) && (s2, v2) <= (r2, y2)
}

/// The number of the kind of control a `ctrlProp` part is of; `None` for
/// one no sheet has here.
fn kind_of(props: &Node) -> Option<u16> {
    Some(match props.get("objectType")? {
        "Button" => 0x07,
        "CheckBox" => 0x0B,
        "Radio" => OPTION,
        "Label" => 0x0E,
        "Spin" => 0x10,
        "Scroll" => 0x11,
        "List" => 0x12,
        "GBox" => GROUP,
        "Drop" => 0x14,
        _ => return None,
    })
}

fn has_text(kind: u16) -> bool {
    matches!(kind, 0x07 | 0x0B | OPTION | 0x0E | GROUP)
}

fn has_lines(kind: u16) -> bool {
    matches!(kind, 0x12 | 0x14)
}

/// How many lines the cells `range` give a list: one for each of its rows.
fn lines_of(range: &str) -> usize {
    let cells = range.rsplit('!').next().and_then(rect);
    cells.map_or(0, |[r1, r2, ..]| (r1.abs_diff(r2) + 1) as usize)
}

fn put_formula(part: u16, tokens: &[u8], out: &mut Vec<u8>) {
    out.u16(part);
    put_tokens(tokens, out);
}

/// Tokens after how much they take with that, which is even.
fn put_tokens(tokens: &[u8], out: &mut Vec<u8>) {
    if tokens.is_empty() {
        out.u16(0);
        return;
    }
    let size = tokens.len() + 6;
    out.u16(size.next_multiple_of(2) as u16);
    out.u16(tokens.len() as u16);
    out.u32(0);
    out.extend(tokens);
    out.extend(vec![0; size % 2]);
}

fn is_hidden(shape: &Node) -> bool {
    let style = shape.get("style").unwrap_or_default();
    let last = style
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .rfind(|(name, _)| name.trim() == "visibility");
    last.is_some_and(|(_, value)| value.trim() == "hidden")
}

/// The inside and the outline of a control, as its shape has them, and the
/// settings all of its kind have.
fn paint(kind: u16, shape: &Node, to: &mut Properties) {
    let is_off = |name: &str| matches!(shape.get(name), Some("f" | "false" | "0"));
    let has_state = matches!(kind, 0x0B | OPTION);
    if has_text(kind) {
        to.put(0x007F, 0x0100_0100);
        to.put(0x0080, 0);
        to.put(0x0085, 1);
        to.put(0x008B, 2);
        to.put(0x00BF, 0x0018_0008);
    } else {
        to.put(0x007F, 0x0104_0104);
        to.put(0x00BF, 0x0008_0008);
    }
    if matches!(kind, 0x10 | 0x11) {
        return;
    }
    // A button is the colour of buttons, a list that of a window; the
    // others show what is behind them.
    let usual = match kind {
        0x07 => 67,
        0x12 | GROUP => 65,
        _ => 64,
    };
    let fill = color(shape.get("fillcolor")).unwrap_or(SYSTEM | usual);
    let back = shape.nodes().find(|n| is(n, "fill"));
    let back = back.and_then(|n| color(n.get("color2")));
    let behind = if kind == 0x07 { 67 } else { 65 };
    to.put(0x0181, fill);
    to.put(0x0183, back.unwrap_or(SYSTEM | behind));
    if kind == 0x07 {
        to.put(0x01BF, 0x0011_0011);
        return;
    }
    // One without a shape is as those of its kind are.
    let is_there = !shape.tag.name.is_empty();
    if is_off("filled") || !is_there && kind != 0x12 {
        to.put(0x01BF, 0x0010_0000);
    } else if kind != 0x12 {
        to.put(0x01BF, 0x0010_0010);
    }
    let outline = if has_state { 65 } else { 64 };
    let line = color(shape.get("strokecolor")).unwrap_or(SYSTEM | outline);
    to.put(0x01C0, line);
    if let Some(width) = shape.get("strokeweight").and_then(length) {
        to.put(0x01CB, width);
    }
    if is_off("stroked") || !is_there && has_state {
        to.put(0x01FF, 0x0008_0000);
    } else if kind == GROUP || has_state && line != SYSTEM | 65 {
        to.put(0x01FF, 0x0008_0008);
    }
}

/// A length in EMU.
fn length(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    // The e of an exponent is no unit.
    let value: f64 = digits.parse().ok()?;
    let unit = match &text[digits.len()..] {
        "pt" => 12_700.,
        "mm" => 36_000.,
        "cm" => 360_000.,
        "in" => 914_400.,
        "px" => 9525.,
        "" => 1.,
        _ => return None,
    };
    let value = (value * unit).round();
    (0. ..=20_116_800.).contains(&value).then_some(value as u32)
}

/// A colour of a legacy drawing: one of the workbook's or of the system's
/// by its number, by its parts, or by its name.
fn color(text: Option<&str>) -> Option<u32> {
    let text = text?.trim();
    if let Some((_, number)) = text.split_once('[') {
        let number: u16 = number.split(']').next()?.trim().parse().ok()?;
        return Some(SYSTEM | u32::from(number));
    }
    let of = |rgb: u32| {
        let [_, r, g, b] = rgb.to_be_bytes();
        u32::from_le_bytes([r, g, b, 0])
    };
    if let Some(digits) = text.strip_prefix('#') {
        let value = u32::from_str_radix(digits, 16).ok()?;
        return match digits.len() {
            6 => Some(of(value)),
            // One digit stands for two alike.
            3 => Some(of(
                (value >> 8 << 16 | (value >> 4 & 15) << 8 | value & 15) * 17
            )),
            _ => None,
        };
    }
    const NAMES: [(&str, u32); 16] = [
        ("black", 0x000000),
        ("white", 0xFFFFFF),
        ("red", 0xFF0000),
        ("lime", 0x00FF00),
        ("blue", 0x0000FF),
        ("yellow", 0xFFFF00),
        ("fuchsia", 0xFF00FF),
        ("aqua", 0x00FFFF),
        ("maroon", 0x800000),
        ("green", 0x008000),
        ("navy", 0x000080),
        ("olive", 0x808000),
        ("purple", 0x800080),
        ("teal", 0x008080),
        ("silver", 0xC0C0C0),
        ("gray", 0x808080),
    ];
    let named = NAMES
        .iter()
        .find(|(name, _)| text.eq_ignore_ascii_case(name));
    named.map(|(_, rgb)| of(*rgb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_legacy_drawings_are_read() {
        for (text, wanted) in [
            ("buttonFace [67]", Some(0x0800_0043)),
            ("yellow", Some(0x0000_FFFF)),
            ("#102030", Some(0x0030_2010)),
            ("#1af", Some(0x00FF_AA11)),
            ("#FFFF00 [13]", Some(0x0800_000D)),
            ("[99999]", None),
            ("#12", None),
            ("mauve", None),
        ] {
            assert_eq!(color(Some(text)), wanted, "{text}");
        }
    }

    #[test]
    fn lengths_of_legacy_drawings_are_read() {
        for (text, wanted) in [
            ("3e-5mm", Some(1)),
            ("1pt", Some(12_700)),
            (".75pt", Some(9525)),
            ("-1pt", None),
            ("1e99pt", None),
            ("1 furlong", None),
            ("pt", None),
        ] {
            assert_eq!(length(text), wanted, "{text}");
        }
    }

    #[test]
    fn the_smallest_box_around_an_option_is_its_group() {
        let option = |c: u16| Some([c, 0, 3, 0, c, 9, 3, 9]);
        let controls = Controls {
            options: vec![
                (0, option(2)),
                (1, option(5)),
                (2, option(9)),
                (4, option(2)),
                (6, None),
            ],
            boxes: vec![(3, [0, 0, 0, 0, 7, 0, 7, 0]), (5, [1, 0, 1, 0, 3, 0, 4, 0])],
            ..Controls::default()
        };
        let piece = || Piece {
            object: vec![0; 4],
            next_at: Some(0),
            ..Piece::default()
        };
        let mut pieces: Vec<Piece> = (0..7).map(|_| piece()).collect();
        assert!(controls.join(&mut pieces));
        let said = |i: usize| (pieces[i].object[0], pieces[i].object[2]);
        // Two in the smaller box, one in the larger alone, two in none.
        assert_eq!([0, 4].map(said), [(5, 1), (1, 0)]);
        assert_eq!(said(1), (2, 1));
        assert_eq!([2, 6].map(said), [(7, 1), (3, 0)]);
    }
}
