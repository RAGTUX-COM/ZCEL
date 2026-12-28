//! A sheet's records: its rows as a stream, in blocks of 32 as the format
//! has them, and around them what holds for the whole sheet.

use std::collections::HashMap;
use std::io::BufRead;

use zcel_core::CellRef;
use zcel_core::formula::shift_references_wrapping;

use super::super::super::source::{is_set, links, number, part, rect, rects, whole};
use super::super::super::xlsb::write::styles::{color, words};
use super::super::super::xlsb::write::tokens::{ERRORS, Place};
use super::super::super::xlsb::{PANES, Range, SORTING, rk};
use super::super::super::xml::{Child, Item, Node, Pull};
use super::super::{BEGIN, END};
use super::records::{MOST, Pieces, Put, Records};
use super::rules::extension;
use super::styles::Text;
use super::tokens::{COLS, Narrow, ROWS};
use super::{BEYOND, GONE, PLAIN, REFERENCES, Writer};
use crate::cells::unescape_excel;

/// The rows whose records stand together, before their cells.
const BLOCK: u32 = 32;
/// The most cells arrays may fill of a sheet; no real workbook has as
/// many.
const MOST_FILLED: u64 = 1 << 21;
/// The records that continue a cell's formula in the cells of an array and
/// of a data table.
const IN_ARRAY: u8 = 0x01;
const IN_TABLE: u8 = 0x02;

/// What a run of rows needs.
struct Rows {
    /// The place of the sheet.
    sheet: usize,
    /// The height of a row without its own, in twentieths of a point.
    height: u16,
    /// The first of each shared formula, and its cell.
    shared: HashMap<String, (String, u32, u32)>,
    next: u32,
    /// The heights of rows with one of their own, in pixels.
    heights: HashMap<u32, u32>,
    /// The arrays and data tables whose rows are not all written: each of
    /// their cells says that it is of one.
    filled: Vec<(Range, u8)>,
    left: u64,
    /// The columns with a style: the first, the last and the style.
    styles: Vec<(u32, u32, u32)>,
    /// The block being gathered: its rows and their cells.
    block: u32,
    heads: Records,
    cells: Records,
    /// The cells used: first and last row, first and last column.
    used: Option<Range>,
}

impl Rows {
    /// The formula of a cell without its own that an array fills.
    fn filled(&self, (row, col): (u32, u32)) -> Option<Narrow> {
        let ([r1, _, c1, _], kind) = self.filled.iter().find(|([r1, r2, c1, c2], _)| {
            (*r1..=*r2).contains(&row) && (*c1..=*c2).contains(&col)
        })?;
        Some(Narrow::first_cell(*kind, (*r1, *c1)))
    }

    fn style_of(&self, col: u32) -> u32 {
        let found = self
            .styles
            .iter()
            .find(|(first, last, _)| (*first..=*last).contains(&col));
        found.map_or(0, |(_, _, style)| *style)
    }

    /// The first column from `next` on of a cell of the row that an array
    /// fills.
    fn next_filled(&self, row: u32, next: u32) -> Option<u32> {
        let here = self
            .filled
            .iter()
            .filter(|([r1, r2, _, c2], _)| (*r1..=*r2).contains(&row) && next <= *c2);
        here.map(|([_, _, c1, _], _)| next.max(*c1)).min()
    }

    /// Writes the rows gathered when `row` is of another block.
    fn turn(&mut self, row: u32, out: &mut Records) {
        if row / BLOCK != self.block {
            out.0.append(&mut self.heads.0);
            out.0.append(&mut self.cells.0);
            self.block = row / BLOCK;
        }
    }
}

/// A number in 30 bits, if it fits.
fn packed(value: f64) -> Option<u32> {
    let whole = |value: f64, bits: u32| {
        let fits = value.fract() == 0. && value.abs() < f64::from(1 << 29);
        fits.then_some((value as i32 as u32) << 2 | bits)
    };
    let bits = value.to_bits();
    let high = (bits & 0x3_FFFF_FFFF == 0).then_some((bits >> 32) as u32);
    [whole(value, 2), high, whole((value * 100.).round(), 3)]
        .into_iter()
        .flatten()
        .find(|bits| rk(*bits).to_bits() == value.to_bits())
}

/// The cells of `range` a sheet of this format has.
pub(super) fn clipped([r1, r2, c1, c2]: Range) -> Option<Range> {
    let (r1, r2, c1, c2) = (r1.min(r2), r1.max(r2), c1.min(c2), c1.max(c2));
    (r1 < ROWS && c1 < COLS).then(|| [r1, r2.min(ROWS - 1), c1, c2.min(COLS - 1)])
}

/// The cells an attribute names, as far as the format has them.
pub(super) fn range(node: &Node, name: &str) -> Option<Range> {
    clipped(rect(node.get(name)?)?)
}

/// The same of a list of ranges.
pub(super) fn ranges(text: &str) -> Vec<Range> {
    rects(text).into_iter().filter_map(clipped).collect()
}

pub(super) fn cell(node: &Node, name: &str) -> Option<CellRef> {
    let at: CellRef = node.get(name)?.parse().ok()?;
    (at.row < ROWS && at.col < COLS).then_some(at)
}

fn twips(points: f64) -> u16 {
    (points * 20.).round().clamp(0., 8192.) as u16
}

/// What a formula's record has of its result, and the text after it.
fn result(node: &Node, texts: &[Node]) -> ([u8; 8], Option<String>) {
    let held = node.child("v").map(Node::text);
    let held = held.as_deref().unwrap_or_default();
    let trimmed = held.trim();
    let special = |kind: u8, value: u8| [kind, 0, value, 0, 0, 0, 0xFF, 0xFF];
    let text = match node.get("t").unwrap_or("n") {
        "s" => {
            let place = trimmed.parse::<usize>().ok();
            place.and_then(|p| texts.get(p)).map(words)
        }
        "inlineStr" => node.child("is").map(words),
        "str" => Some(unescape_excel(held).into_owned()),
        "b" => return (special(1, u8::from(is_true(trimmed))), None),
        "e" => return (special(2, error(trimmed)), None),
        _ => {
            let value = trimmed.parse::<f64>().ok().filter(|v| v.is_finite());
            return (value.unwrap_or(0.).to_le_bytes(), None);
        }
    };
    match text.filter(|t| !t.is_empty()) {
        Some(text) => (special(0, 0), Some(text)),
        None => (special(3, 0), None),
    }
}

fn is_true(text: &str) -> bool {
    matches!(text, "1" | "true")
}

/// The number of an error; one newer than the format is `#VALUE!`.
fn error(name: &str) -> u8 {
    let code = ERRORS.iter().find(|(known, _)| *known == name);
    code.map_or(0x0F, |(_, code)| *code)
}

impl Writer<'_> {
    /// The records of the worksheet `part`, the one at `place`.
    pub(super) fn sheet(&mut self, part: &str, place: usize) -> Vec<u8> {
        let archive = self.archive;
        // The part is closed again before others are read.
        let read = archive.stream(part, |r| self.stream(r, place));
        self.around(read.unwrap_or_default(), part, place)
    }

    /// The rows' records and what is known of them, and the rest of the
    /// sheet.
    fn stream(&mut self, r: &mut dyn BufRead, place: usize) -> (Records, Option<Rows>, Node) {
        let mut pull = Pull::new(r);
        let mut before = Node::default();
        let mut after = Node::default();
        let mut cells = Records::default();
        let mut rows = None;
        loop {
            pull.refill();
            match pull.next() {
                Item::Open(tag) if tag.name == "worksheet" => {}
                Item::Open(tag) if tag.name == "sheetData" => {
                    let mut now = Rows::new(&before, place);
                    loop {
                        pull.refill();
                        match pull.next() {
                            Item::Open(tag) if tag.name == "row" => {
                                let row = pull.node(tag);
                                self.row(&mut now, &row, &mut cells);
                            }
                            Item::Open(_) => pull.skip(),
                            Item::Text(_) => {}
                            Item::Close | Item::Over => break,
                        }
                    }
                    self.filled_rows(&mut now, ROWS, &mut cells);
                    now.turn(u32::MAX, &mut cells);
                    rows = Some(now);
                }
                Item::Open(tag) => {
                    let node = pull.node(tag);
                    let list = if rows.is_none() {
                        &mut before
                    } else {
                        &mut after
                    };
                    list.children.push(Child::Node(node));
                }
                Item::Text(_) => {}
                Item::Close | Item::Over => break,
            }
        }
        // What is before the rows and after them is one sheet's.
        let mut root = before;
        root.children.append(&mut after.children);
        (cells, rows, root)
    }

    /// The records of a sheet around those of its rows.
    fn around(
        &mut self,
        (mut cells, rows, root): (Records, Option<Rows>, Node),
        part: &str,
        place: usize,
    ) -> Vec<u8> {
        let mut out = Records::default();
        self.before(&root, part, place, &mut out);
        let used = rows.as_ref().and_then(|rows| rows.used);
        let [r1, r2, c1, c2] = used.map_or([0; 4], |[r1, r2, c1, c2]| [r1, r2 + 1, c1, c2 + 1]);
        let mut data = Vec::new();
        data.u32(r1);
        data.u32(r2);
        data.u16(c1 as u16);
        data.u16(c2 as u16);
        data.u16(0);
        out.put(0x0200, &data);
        out.0.append(&mut cells.0);
        let sizes = Sizes::new(&root, rows.map(|rows| rows.heights).unwrap_or_default());
        self.after(&root, part, place, &sizes, &mut out);
        out.mark(END);
        out.0
    }

    /// Everything up to the first row.
    fn before(&mut self, root: &Node, part: &str, place: usize, out: &mut Records) {
        out.put(BEGIN, &super::beginning(0x10));
        out.0.extend(&self.calculation);
        let nothing = Node::default();
        let format = root.child("sheetFormatPr").unwrap_or(&nothing);
        self.page_flags(root, out);
        let level = |name: &str| whole::<u16>(format, name).unwrap_or(0).min(7);
        let levels = [level("outlineLevelRow"), level("outlineLevelCol")]
            .map(|l| if l == 0 { 0 } else { l + 1 });
        let mut data = Vec::new();
        for level in levels {
            data.u16(if level == 0 { 0 } else { 5 + 12 * level });
        }
        for level in levels {
            data.u16(level);
        }
        out.put(0x0080, &data);
        let mut data = Vec::new();
        data.u16(
            u16::from(is_set(format, "customHeight", false))
                | u16::from(is_set(format, "zeroHeight", false)) << 1,
        );
        data.u16(twips(number(format, "defaultRowHeight").unwrap_or(15.)));
        out.put(0x0225, &data);
        out.number(0x0081, properties(root.child("sheetPr")));
        self.page(root, part, out);
        self.protection(root, out);
        out.number(0x0055, whole(format, "baseColWidth").unwrap_or(8));
        for node in root.child("cols").into_iter().flat_map(|c| c.all("col")) {
            self.column(node, out);
        }
        self.filter(root, place, out);
    }

    fn column(&mut self, node: &Node, out: &mut Records) {
        let at = |name: &str| whole::<u32>(node, name).and_then(|n| n.checked_sub(1));
        let (Some(first), Some(last)) = (at("min"), at("max")) else {
            return;
        };
        if first > last {
            return;
        }
        if first >= COLS {
            self.lost.add(BEYOND);
            return;
        }
        let mut data = Vec::new();
        data.u16(first as u16);
        data.u16(last.min(COLS - 1) as u16);
        let width = number(node, "width").unwrap_or(9.140625) * 256.;
        data.u16(width.round().clamp(0., 65535.) as u16);
        data.u16(self.styles.cell(whole(node, "style").unwrap_or(0)));
        data.u16(
            u16::from(is_set(node, "hidden", false))
                | u16::from(is_set(node, "customWidth", false)) << 1
                | u16::from(is_set(node, "bestFit", false)) << 2
                | whole::<u16>(node, "outlineLevel").unwrap_or(0).min(7) << 8
                | u16::from(is_set(node, "collapsed", false)) << 12,
        );
        data.u16(0);
        out.put(0x007D, &data);
    }

    fn row(&mut self, rows: &mut Rows, node: &Node, out: &mut Records) {
        let at = match whole::<u32>(node, "r") {
            Some(row) => row.saturating_sub(1),
            None => rows.next,
        };
        if at < rows.next {
            return;
        }
        if at >= ROWS {
            self.lost.add(BEYOND);
            return;
        }
        self.filled_rows(rows, at, out);
        rows.next = at + 1;
        rows.filled.retain(|(cells, _)| cells[1] >= at);
        self.write_row(rows, node, at, out);
    }

    /// The rows before `end` that the file does not have and arrays fill.
    fn filled_rows(&mut self, rows: &mut Rows, end: u32, out: &mut Records) {
        while let Some(row) = rows
            .filled
            .iter()
            .filter(|([_, r2, ..], _)| *r2 >= rows.next)
            .map(|([r1, ..], _)| rows.next.max(*r1))
            .min()
            .filter(|row| *row < end)
        {
            rows.next = row + 1;
            self.write_row(rows, &Node::default(), row, out);
        }
    }

    fn write_row(&mut self, rows: &mut Rows, node: &Node, at: u32, out: &mut Records) {
        rows.turn(at, out);
        let mut cells = Records::default();
        let mut next = 0;
        let mut span: Option<(u32, u32)> = None;
        let own = is_set(node, "customFormat", false);
        let style = whole::<u32>(node, "s").filter(|_| own).unwrap_or(0);
        for node in node.all("c").map(Some).chain([None]) {
            let col = match node {
                Some(node) => match node.get("r") {
                    Some(name) => name.parse::<CellRef>().map_or(next, |r| r.col),
                    None => next,
                },
                None => COLS,
            };
            if node.is_some() && col >= COLS {
                self.lost.add(BEYOND);
                continue;
            }
            if node.is_some() && col < next {
                continue;
            }
            // Cells of arrays that the file does not have are empty text.
            while let Some(missing) = rows.next_filled(at, next).filter(|c| *c < col) {
                let look = if own { style } else { rows.style_of(missing) };
                let look = self.styles.cell(look);
                let formula = rows.filled((at, missing)).unwrap_or_default();
                let value = [3, 0, 0, 0, 0, 0, 0xFF, 0xFF];
                put_formula((at, missing), look, value, false, &formula, &mut cells);
                span = Some((span.map_or(missing, |s| s.0), missing));
                next = missing + 1;
            }
            let Some(node) = node else {
                break;
            };
            next = col + 1;
            span = Some((span.map_or(col, |s| s.0), col));
            self.cell(rows, node, (at, col), &mut cells);
        }
        if let Some((first, last)) = span {
            let used = rows.used.get_or_insert([at, at, first, last]);
            *used = [used[0], at, used[2].min(first), used[3].max(last)];
        }
        let height = number(node, "ht");
        let custom = height.is_some() && is_set(node, "customHeight", false);
        if is_set(node, "hidden", false) {
            rows.heights.insert(at, 0);
        } else if let Some(height) = height {
            rows.heights.insert(at, pixels(height));
        }
        let mut data = Vec::new();
        data.u16(at as u16);
        let (first, last) = span.map_or((0, 0), |(first, last)| (first, last + 1));
        data.u16(first as u16);
        data.u16(last as u16);
        data.u16(height.map_or(rows.height, twips));
        data.u32(0);
        data.u16(
            whole::<u16>(node, "outlineLevel").unwrap_or(0).min(7)
                | u16::from(is_set(node, "collapsed", false)) << 4
                | u16::from(is_set(node, "hidden", false)) << 5
                | u16::from(custom) << 6
                | u16::from(own) << 7
                | 0x0100,
        );
        data.u16(self.styles.cell(style));
        rows.heads.put(0x0208, &data);
        rows.cells.0.append(&mut cells.0);
    }

    fn cell(&mut self, rows: &mut Rows, node: &Node, at: (u32, u32), out: &mut Records) {
        let look = self.styles.cell(whole::<u32>(node, "s").unwrap_or(0));
        // Its results spill, which only an array formula can here.
        if node.get("cm").is_some_and(|c| c != "0") && node.child("f").is_some() {
            self.lost
                .add("how far results spill: they stay in the cells they fill now");
        }
        let mut after = Records::default();
        let formula = match node.child("f") {
            Some(formula) => self.formula(rows, formula, at, &mut after),
            None => None,
        };
        let formula = formula.or_else(|| Some((false, rows.filled(at)?)));
        if let Some((always, formula)) = formula {
            let (value, text) = result(node, &self.strings.given);
            put_formula(at, look, value, always, &formula, out);
            out.0.append(&mut after.0);
            if let Some(text) = text {
                let units = super::records::limited(&text, 32_767);
                let mut pieces = Pieces::new((units.len() as u16).to_le_bytes().to_vec());
                let wide = units.iter().any(|unit| *unit > 0xFF);
                pieces.whole(&[u8::from(wide)]);
                pieces.chars(&units);
                out.pieces(0x0207, &pieces.0);
            }
            return;
        }
        let mut data = Vec::new();
        data.u16(at.0 as u16);
        data.u16(at.1 as u16);
        data.u16(look);
        let held = node.child("v").map(Node::text).unwrap_or_default();
        let trimmed = held.trim();
        let kind = match node.get("t").unwrap_or("n") {
            "s" => {
                let place = trimmed.parse().unwrap_or(usize::MAX);
                match self.shared(place) {
                    Some(place) => {
                        data.u32(place);
                        0x00FD
                    }
                    None => 0x0201,
                }
            }
            "inlineStr" => {
                let nothing = Node::default();
                let node = node.child("is").unwrap_or(&nothing);
                let text = self.styles.rich(node, false, &mut self.lost);
                data.u32(self.strings.add(text));
                0x00FD
            }
            "str" => {
                let text = Text {
                    text: unescape_excel(&held).into_owned(),
                    runs: Vec::new(),
                };
                data.u32(self.strings.add(text));
                0x00FD
            }
            "b" => {
                data.extend([u8::from(is_true(trimmed)), 0]);
                0x0205
            }
            "e" => {
                data.extend([error(trimmed), 1]);
                0x0205
            }
            _ => match trimmed.parse::<f64>().ok().filter(|v| v.is_finite()) {
                Some(value) => match packed(value) {
                    Some(bits) => {
                        data.u32(bits);
                        0x027E
                    }
                    None => {
                        data.f64(value);
                        0x0203
                    }
                },
                None => 0x0201,
            },
        };
        out.put(kind, &data);
    }

    /// The number a shared string of the workbook has in this file, where
    /// only those cells have are.
    fn shared(&mut self, place: usize) -> Option<u32> {
        if let Some(known) = *self.strings.places.get(place)? {
            return Some(known);
        }
        let node = std::mem::take(&mut self.strings.given[place]);
        let text = self.styles.rich(&node, false, &mut self.lost);
        self.strings.given[place] = node;
        let number = self.strings.add(text);
        self.strings.places[place] = Some(number);
        Some(number)
    }

    /// A cell's formula, and whether it is worked out each time. An
    /// array's is the place of its first cell, and its own a record after
    /// the cell, put into `after`.
    fn formula(
        &mut self,
        rows: &mut Rows,
        node: &Node,
        at: (u32, u32),
        after: &mut Records,
    ) -> Option<(bool, Narrow)> {
        let kind = node.get("t").unwrap_or("normal");
        let always = is_set(node, "ca", false);
        let own = range(node, "ref").filter(|[r1, _, c1, _]| (*r1, *c1) == at);
        if kind == "dataTable" {
            let (cells, first) = (own?, cell(node, "r1")?);
            let second = cell(node, "r2");
            let mut data = Vec::new();
            data.narrow_range(cells);
            data.u16(
                u16::from(is_set(node, "ca", false))
                    | u16::from(is_set(node, "dtr", false)) << 2
                    | u16::from(is_set(node, "dt2D", false)) << 3
                    | u16::from(is_set(node, "del1", false)) << 4
                    | u16::from(is_set(node, "del2", false)) << 5,
            );
            for (at, gone) in [(Some(first), "del1"), (second, "del2")] {
                // Excel refuses a file with a place for a deleted cell.
                let at = if is_set(node, gone, false) {
                    [u16::MAX; 2]
                } else {
                    at.map_or([0; 2], |c| [c.row as u16, c.col as u16])
                };
                at.into_iter().for_each(|n| data.u16(n));
            }
            self.fill(rows, cells, IN_TABLE)?;
            after.put(0x0236, &data);
            return Some((always, Narrow::first_cell(IN_TABLE, at)));
        }
        let mut text = unescape_excel(&node.text()).into_owned();
        if kind == "shared"
            && let Some(id) = node.get("si")
        {
            if !text.is_empty() {
                rows.shared
                    .insert(id.to_owned(), (text.clone(), at.0, at.1));
            } else if let Some((first, row, col)) = rows.shared.get(id) {
                text = shift_references_wrapping(
                    first,
                    i64::from(at.0) - i64::from(*row),
                    i64::from(at.1) - i64::from(*col),
                );
            }
        }
        if text.trim().is_empty() {
            return None;
        }
        let sheet = rows.sheet;
        let place = if kind == "array" {
            Place::Array { sheet, at }
        } else {
            Place::Cell { sheet, at }
        };
        let formula = self.compile(&text, place)?;
        if kind != "array" {
            return Some((always, formula));
        }
        let one = [at.0, at.0, at.1, at.1];
        let mut cells = own.unwrap_or(one);
        if self.fill(rows, cells, IN_ARRAY).is_none() {
            self.lost
                .add("some array formulas, which stay in their first cell");
            cells = one;
            rows.filled.push((cells, IN_ARRAY));
        }
        let mut data = Vec::new();
        data.narrow_range(cells);
        data.u16(u16::from(always));
        data.u32(0);
        put_tokens(data, &formula, 0x0221, after);
        Some((always, Narrow::first_cell(IN_ARRAY, at)))
    }

    /// Notes that an array or a data table fills `cells`; `None` when
    /// there are too many.
    fn fill(&mut self, rows: &mut Rows, cells: Range, kind: u8) -> Option<()> {
        let [r1, r2, c1, c2] = cells;
        let size = u64::from(r2 - r1 + 1) * u64::from(c2 - c1 + 1);
        rows.left = rows.left.checked_sub(size)?;
        rows.filled.push((cells, kind));
        Some(())
    }

    /// The tokens of the formula `text`; `None` for one that is none here,
    /// whose cell keeps its value.
    pub(super) fn compile(&mut self, text: &str, place: Place) -> Option<Narrow> {
        let Some(found) = self.formulas.compile(text, place) else {
            self.lost.add(PLAIN);
            return None;
        };
        if found.gone {
            self.lost.add(GONE);
        }
        if found.beyond {
            self.lost.add(REFERENCES);
        }
        Some(found)
    }

    /// A sheet that is a chart.
    pub(super) fn chart_sheet(&mut self, part_name: &str, place: usize) -> Vec<u8> {
        let archive = self.archive;
        let root = part(archive, part_name).unwrap_or_default();
        let mut page = Records::default();
        self.tab(&root, &mut page);
        // It lies on its side where that is not said.
        self.page(&root, part_name, &mut page);
        self.protection(&root, &mut page);
        let mut after = Records::default();
        let views = root.child("sheetViews");
        let view = views.and_then(|v| v.child("sheetView"));
        let selected = view.is_some_and(|v| is_set(v, "tabSelected", false));
        self.selected += u16::from(selected);
        let mut data = Vec::new();
        data.u16(if selected { 0x0602 } else { 2 });
        data.extend([0, 0, 0, 0, 0, 0, 0, 0]);
        after.put(0x023E, &data);
        let zoom = view.and_then(|v| whole::<u16>(v, "zoomScale"));
        if let Some(zoom) = zoom.filter(|z| (10..=400).contains(z)) {
            let mut data = Vec::new();
            data.u16(zoom);
            data.u16(100);
            after.put(0x00A0, &data);
        }
        self.code_name(&root, &mut after);
        self.unsaid(&root);
        let drawing = root.child("drawing").and_then(|d| d.get("r:id"));
        let drawing = drawing.and_then(|id| links(archive, part_name).remove(id));
        let charts = drawing
            .map(|d| links(archive, &d.target))
            .unwrap_or_default();
        let chart = charts.into_values().find(|l| l.kind == "chart");
        // About as large as a page is.
        let size = [700., 520.];
        let made = chart.and_then(|c| {
            let around = [std::mem::take(&mut page), std::mem::take(&mut after)];
            self.chart(&c.target, place, size, Some(around))
        });
        made.unwrap_or_else(|| {
            self.lost.add("charts");
            let mut out = Records::default();
            out.put(BEGIN, &super::beginning(0x20));
            out.0.append(&mut page.0);
            out.0.append(&mut after.0);
            out.mark(END);
            out.0
        })
    }

    /// Everything after the last row.
    fn after(&mut self, root: &Node, part: &str, place: usize, sizes: &Sizes, out: &mut Records) {
        self.objects(root, part, place, sizes, out);
        self.pivots(part, out);
        self.views(root, out);
        let merges: Vec<Range> = root
            .child("mergeCells")
            .into_iter()
            .flat_map(|m| m.all("mergeCell"))
            .filter_map(|m| range(m, "ref"))
            // One of which only a cell is left is none.
            .filter(|[r1, r2, c1, c2]| r1 < r2 || c1 < c2)
            .collect();
        // As many as a record has room for.
        for some in merges.chunks((MOST - 2) / 8) {
            let mut data = Vec::new();
            data.u16(some.len() as u16);
            some.iter().for_each(|m| data.range(*m));
            out.put(0x00E5, &data);
        }
        if let Some(width) = root
            .child("sheetFormatPr")
            .and_then(|f| number(f, "defaultColWidth"))
        {
            out.number(0x0099, (width * 256.).round().clamp(0., 65535.) as u16);
        }
        self.rules(root, place, out);
        self.links(root, part, out);
        self.validations(root, place, out);
        self.code_name(root, out);
        self.watches(root, out);
        self.tab(root, out);
        self.features(root, out);
        self.put_tables(root, part, place, out);
        self.unsaid(root);
    }

    fn code_name(&self, root: &Node, out: &mut Records) {
        let properties = root.child("sheetPr");
        if let Some(name) = properties.and_then(|p| p.get("codeName")) {
            let mut data = Vec::new();
            data.long(&unescape_excel(name));
            out.put(0x01BA, &data);
        }
    }

    /// The colour of the sheet's tab.
    fn tab(&self, root: &Node, out: &mut Records) {
        let properties = root.child("sheetPr");
        let tab = color(properties.and_then(|p| p.child("tabColor")));
        let index = self.styles.colors.nearest(tab, 0x7F);
        if index != 0x7F {
            let mut data = Vec::new();
            data.u32(40);
            data.u32(index.into());
            // The same again, and that conditional formats are worked out.
            data.u32(u32::from(index) | 0x80);
            data.newer_color(tab);
            out.newer(0x0862, &data);
        }
    }

    /// Names what a sheet has and is not written.
    fn unsaid(&mut self, root: &Node) {
        for (name, what) in [
            ("scenarios", "scenarios"),
            ("customSheetViews", "custom views"),
            ("oleObjects", "embedded objects"),
            ("dataConsolidate", "how sheets were consolidated"),
            ("sortState", SORTING),
        ] {
            if root.child(name).is_some() {
                self.lost.add(what);
            }
        }
        if extension(root, "x14:sparklineGroups").is_some() {
            self.lost.add("sparklines");
        }
    }

    fn views(&mut self, root: &Node, out: &mut Records) {
        let nothing = Node::default();
        let views = root.child("sheetViews");
        let mut views = views.into_iter().flat_map(|v| v.all("sheetView"));
        let node = views.next().unwrap_or(&nothing);
        if views.next().is_some() {
            self.lost.add("the views of further windows");
        }
        let pane = node.child("pane");
        let state = pane.and_then(|p| p.get("state")).unwrap_or("split");
        let frozen = pane.is_some() && state.starts_with("frozen");
        let selected = is_set(node, "tabSelected", false);
        self.selected += u16::from(selected);
        let breaks = node.get("view") == Some("pageBreakPreview");
        let mut flags = 0;
        for (bit, set) in [
            (0, is_set(node, "showFormulas", false)),
            (1, is_set(node, "showGridLines", true)),
            (2, is_set(node, "showRowColHeaders", true)),
            (3, frozen),
            (4, is_set(node, "showZeros", true)),
            (5, is_set(node, "defaultGridColor", true)),
            (6, is_set(node, "rightToLeft", false)),
            (7, is_set(node, "showOutlineSymbols", true)),
            (8, state == "frozen" && frozen),
            (9, selected),
            (10, selected),
            (11, breaks),
        ] {
            flags |= u16::from(set) << bit;
        }
        let corner = cell(node, "topLeftCell").unwrap_or(CellRef::new(0, 0));
        let mut data = Vec::new();
        data.u16(flags);
        data.u16(corner.row as u16);
        data.u16(corner.col as u16);
        data.u16(whole(node, "colorId").unwrap_or(64));
        data.u16(0);
        data.u16(whole(node, "zoomScaleSheetLayoutView").unwrap_or(0));
        data.u16(whole(node, "zoomScaleNormal").unwrap_or(0));
        data.u32(0);
        out.put(0x023E, &data);
        let mut data = Vec::new();
        data.u16(whole(node, "zoomScalePageLayoutView").unwrap_or(0));
        data.u16(
            u16::from(node.get("view") == Some("pageLayout"))
                | u16::from(is_set(node, "showRuler", true)) << 1
                | u16::from(!is_set(node, "showWhiteSpace", true)) << 2,
        );
        out.newer(0x088B, &data);
        let zoom = whole::<u16>(node, "zoomScale").unwrap_or(100);
        if (10..=400).contains(&zoom) && zoom != 100 {
            let mut data = Vec::new();
            data.u16(zoom);
            data.u16(100);
            out.put(0x00A0, &data);
        }
        let place = |node: &Node, name: &str| {
            let name = node.get(name).unwrap_or("topLeft");
            PANES.iter().position(|p| *p == name).unwrap_or(3) as u8
        };
        if let Some(pane) = pane {
            let split = |name: &str| number(pane, name).unwrap_or(0.).clamp(0., 65535.) as u16;
            let corner = cell(pane, "topLeftCell").unwrap_or(CellRef::new(0, 0));
            let mut data = Vec::new();
            data.u16(split("xSplit"));
            data.u16(split("ySplit"));
            data.u16(corner.row as u16);
            data.u16(corner.col as u16);
            data.u16(place(pane, "activePane").into());
            out.put(0x0041, &data);
        }
        for selection in node.all("selection") {
            let at = cell(selection, "activeCell").unwrap_or(CellRef::new(0, 0));
            let mut cells = ranges(selection.get("sqref").unwrap_or_default());
            // More than anyone selects would not fit.
            cells.truncate((MOST - 9) / 6);
            if cells.is_empty() {
                cells.push([at.row, at.row, at.col, at.col]);
            }
            let active = whole::<u16>(selection, "activeCellId").unwrap_or(0);
            let mut data = vec![place(selection, "pane")];
            data.u16(at.row as u16);
            data.u16(at.col as u16);
            data.u16(active.min(cells.len() as u16 - 1));
            data.u16(cells.len() as u16);
            cells.iter().for_each(|r| data.narrow_range(*r));
            out.put(0x001D, &data);
        }
    }
}

/// How large cells are, in pixels.
pub(super) struct Sizes {
    /// The columns with a width of their own: the first, the last and it.
    widths: Vec<(u32, u32, u32)>,
    width: u32,
    heights: HashMap<u32, u32>,
    height: u32,
    /// Where each row starts, once something asks how far down it is.
    tops: std::cell::OnceCell<Vec<u64>>,
}

/// Points as pixels.
fn pixels(points: f64) -> u32 {
    (points * 4. / 3.).round().clamp(0., 10_000.) as u32
}

impl Sizes {
    pub(super) fn new(root: &Node, heights: HashMap<u32, u32>) -> Self {
        // Digits are seven pixels wide in the usual font.
        let of = |node: &Node, name: &str| {
            let width = number(node, name)?;
            Some((width * 7.).round().clamp(0., 10_000.) as u32)
        };
        let format = root.child("sheetFormatPr");
        let list = root.child("cols").into_iter().flat_map(|c| c.all("col"));
        Self {
            widths: list
                .filter_map(|node| {
                    let at = |name: &str| whole::<u32>(node, name)?.checked_sub(1);
                    let hidden = is_set(node, "hidden", false);
                    let width = if hidden { 0 } else { of(node, "width")? };
                    Some((at("min")?, at("max")?, width))
                })
                .collect(),
            width: format.and_then(|f| of(f, "defaultColWidth")).unwrap_or(64),
            heights,
            height: format
                .and_then(|f| number(f, "defaultRowHeight"))
                .map_or(20, pixels),
            tops: std::cell::OnceCell::new(),
        }
    }

    /// Where each row starts, and the last ends.
    fn tops(&self) -> &[u64] {
        self.tops.get_or_init(|| {
            let mut at = 0;
            let ends = (0..65_536).map(|row| {
                at += u64::from(self.height(row));
                at
            });
            [0].into_iter().chain(ends).collect()
        })
    }

    /// The row `down` pixels below the start of `row`, and how far in it.
    pub(super) fn below(&self, row: u32, down: f64) -> (u32, f64) {
        let tops = self.tops();
        let at = tops[row.min(65_536) as usize] as f64 + down;
        // The last that starts there or before; at the end of one, that one.
        let row = tops.partition_point(|top| (*top as f64) < at).max(1) - 1;
        (row as u32, at - tops[row] as f64)
    }

    /// How large what lies between two corners in cells is, in points.
    pub(super) fn points(&self, corners: &[u16; 8]) -> [f64; 2] {
        let [c1, x1, r1, y1, c2, x2, r2, y2] = corners.map(u32::from);
        let across = |col: u32, part: u32| {
            let before: u32 = (0..col).map(|col| self.width(col)).sum();
            f64::from(before) + f64::from(self.width(col) * part) / 1024.
        };
        let down = |row: u32, part: u32| {
            let inside = f64::from(self.height(row) * part) / 256.;
            self.tops()[row.min(65_536) as usize] as f64 + inside
        };
        [
            (across(c2, x2) - across(c1, x1)) * 0.75,
            (down(r2, y2) - down(r1, y1)) * 0.75,
        ]
    }

    pub(super) fn width(&self, col: u32) -> u32 {
        let own = self
            .widths
            .iter()
            .find(|(a, b, _)| (*a..=*b).contains(&col));
        own.map_or(self.width, |(.., width)| *width)
    }

    pub(super) fn height(&self, row: u32) -> u32 {
        self.heights.get(&row).copied().unwrap_or(self.height)
    }
}

impl Rows {
    fn new(root: &Node, sheet: usize) -> Self {
        let format = root.child("sheetFormatPr");
        let height = format.and_then(|f| number(f, "defaultRowHeight"));
        let list = root.child("cols").into_iter().flat_map(|c| c.all("col"));
        let styles = list
            .filter_map(|c| {
                let first = whole::<u32>(c, "min")?.checked_sub(1)?;
                let last = whole::<u32>(c, "max")?.checked_sub(1)?;
                Some((first, last, whole(c, "style").filter(|s| *s > 0)?))
            })
            .collect();
        Self {
            sheet,
            height: twips(height.unwrap_or(15.)),
            shared: HashMap::new(),
            heights: HashMap::new(),
            next: 0,
            filled: Vec::new(),
            left: MOST_FILLED,
            styles,
            block: 0,
            heads: Records::default(),
            cells: Records::default(),
            used: None,
        }
    }
}

/// A cell with a formula: its look, its value and its tokens.
fn put_formula(
    at: (u32, u32),
    look: u16,
    value: [u8; 8],
    always: bool,
    formula: &Narrow,
    out: &mut Records,
) {
    let mut data = Vec::new();
    data.u16(at.0 as u16);
    data.u16(at.1 as u16);
    data.u16(look);
    data.extend(value);
    data.u16(u16::from(always));
    data.u32(0);
    put_tokens(data, formula, 0x0006, out);
}

/// The record `kind` with `data`, the formula's tokens and its arrays, of
/// which no value is cut.
fn put_tokens(mut data: Vec<u8>, formula: &Narrow, kind: u16, out: &mut Records) {
    data.u16(formula.tokens.len() as u16);
    data.extend(&formula.tokens);
    let mut pieces = Pieces::new(data);
    let ends = formula.starts.iter().skip(1).copied();
    for (start, end) in formula
        .starts
        .iter()
        .zip(ends.chain([formula.arrays.len()]))
    {
        pieces.whole(&formula.arrays[*start..end]);
    }
    out.pieces(kind, &pieces.0);
}

fn properties(node: Option<&Node>) -> u16 {
    let nothing = Node::default();
    let node = node.unwrap_or(&nothing);
    let outline = node.child("outlinePr").unwrap_or(&nothing);
    let page = node.child("pageSetUpPr").unwrap_or(&nothing);
    let mut bits = 0;
    for (bit, node, name, usual) in [
        (0, page, "autoPageBreaks", true),
        (5, outline, "applyStyles", false),
        (6, outline, "summaryBelow", true),
        (7, outline, "summaryRight", true),
        (8, page, "fitToPage", false),
        (10, outline, "showOutlineSymbols", true),
    ] {
        bits |= u16::from(is_set(node, name, usual)) << bit;
    }
    bits
}
