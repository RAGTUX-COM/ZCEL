//! A sheet's part: its rows as a stream, and around them what holds for
//! the whole sheet.

use std::collections::HashMap;
use std::io::{BufRead, Write as _};

use base64::Engine as _;
use zcel_core::formula::shift_references_wrapping;
use zcel_core::{CellRef, MAX_COLS, MAX_ROWS};

use super::super::super::source::{is_set, links, number, rect, whole};
use super::super::super::xml::{Child, Item, Node, Pull};
use super::super::slicers::Kept;
use super::super::{IGNORED, PANES, Range, rk};
use super::records::{Put, Records};
use super::rules::{Rules, filter, remembered};
use super::styles::{color, guide_look, words};
use super::tokens::{ERRORS, Place, Tokens};
use super::{SOME_FORMULAS, Writer, Zip, slicers, sorts, views};
use crate::Error;
use crate::cells::unescape_excel;

/// What a run of rows needs.
struct Rows {
    /// The place of the sheet.
    sheet: usize,
    /// The height of a row without its own, in twentieths of a point.
    height: u16,
    /// The first of each shared formula, and its cell.
    shared: HashMap<String, (String, u32, u32)>,
    next: u32,
    /// The arrays whose rows are not all written: each of their cells says
    /// that it is of one, or Excel dies of the file.
    filled: Vec<Range>,
    /// The data tables whose rows are not all written, as Excel reads no
    /// value in one that is not written the way a formula's is.
    tables: Vec<Range>,
    /// How many cells arrays may fill yet; no real workbook has as many.
    left: u64,
    /// The columns with a style: the first, the last and the style.
    styles: Vec<(u32, u32, u32)>,
}

impl Rows {
    /// The formula of a cell without its own that an array fills.
    fn filled(&self, (row, col): (u32, u32)) -> Option<Tokens> {
        let cells = self
            .filled
            .iter()
            .find(|[r1, r2, c1, c2]| (*r1..=*r2).contains(&row) && (*c1..=*c2).contains(&col))?;
        Some(first_cell(*cells))
    }

    /// The style of the column `col`.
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
            .filter(|[r1, r2, _, c2]| (*r1..=*r2).contains(&row) && next <= *c2);
        here.map(|[_, _, c1, _]| next.max(*c1)).min()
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

/// The cells an attribute names, the smaller ends first.
fn range(node: &Node, name: &str) -> Option<Range> {
    let [r1, r2, c1, c2] = rect(node.get(name)?)?;
    Some([r1.min(r2), r1.max(r2), c1.min(c2), c1.max(c2)])
}

pub(super) fn cell(node: &Node, name: &str) -> Option<CellRef> {
    node.get(name)?.parse().ok()
}

fn twips(points: f64) -> u16 {
    (points * 20.).round().clamp(0., 65535.) as u16
}

impl Writer<'_> {
    /// Writes the worksheet `part`, the one at `place`.
    pub(super) fn sheet(
        &mut self,
        part: &str,
        place: usize,
        slicers: &Kept,
        zip: &mut Zip,
    ) -> Result<(), Error> {
        self.read_texts(part);
        let archive = self.archive;
        let links = links(archive, part);
        let named = |root: &Node| slicers::references(root, &links, |part| slicers.has(part));
        let written = archive.stream(part, |r| self.stream(r, place, &named, zip));
        written.transpose()?;
        Ok(())
    }

    /// `named` gives the records for the slicers and timelines a sheet has.
    fn stream(
        &mut self,
        r: &mut dyn BufRead,
        place: usize,
        named: &dyn Fn(&Node) -> Records,
        zip: &mut Zip,
    ) -> Result<(), Error> {
        let mut pull = Pull::new(r);
        let mut root = Node::default();
        let mut out = Records::default();
        let mut begun = false;
        loop {
            pull.refill();
            match pull.next() {
                Item::Open(tag) if tag.name == "worksheet" => {}
                Item::Open(tag) if tag.name == "sheetData" => {
                    let mut rows = self.before(&root, place, &mut out);
                    begun = true;
                    loop {
                        pull.refill();
                        match pull.next() {
                            Item::Open(tag) if tag.name == "row" => {
                                let row = pull.node(tag);
                                self.row(&mut rows, &row, &mut out);
                                if out.0.len() > 1 << 20 {
                                    zip.write_all(&out.0)?;
                                    out.0.clear();
                                }
                            }
                            Item::Open(_) => pull.skip(),
                            Item::Text(_) => {}
                            Item::Close | Item::Over => break,
                        }
                    }
                    self.filled_rows(&mut rows, MAX_ROWS, &mut out);
                }
                Item::Open(tag) => {
                    let node = pull.node(tag);
                    root.children.push(Child::Node(node));
                }
                Item::Text(_) => {}
                Item::Close | Item::Over => break,
            }
        }
        if !begun {
            self.before(&root, place, &mut out);
        }
        self.after(&root, place, &mut out);
        out.0.extend(named(&root).0);
        out.mark(130);
        zip.write_all(&out.0)?;
        Ok(())
    }

    /// Everything up to the first row.
    fn before(&mut self, root: &Node, sheet: usize, out: &mut Records) -> Rows {
        out.mark(129);
        out.put(147, &properties(root.child("sheetPr")));
        let used = root
            .child("dimension")
            .and_then(|d| range(d, "ref"))
            .unwrap_or_default();
        let mut data = Vec::new();
        data.range(used);
        out.put(148, &data);
        out.mark(133);
        let views = root.child("sheetViews");
        for node in views.into_iter().flat_map(|v| v.all("sheetView")) {
            view(node, out);
        }
        out.mark(134);
        let nothing = Node::default();
        let format = root.child("sheetFormatPr").unwrap_or(&nothing);
        let height = twips(number(format, "defaultRowHeight").unwrap_or(15.));
        let mut data = Vec::new();
        data.u32(number(format, "defaultColWidth").map_or(u32::MAX, |w| (w * 256.).round() as u32));
        data.u16(whole(format, "baseColWidth").unwrap_or(8));
        data.u16(height);
        data.u16(
            u16::from(is_set(format, "customHeight", false))
                | u16::from(is_set(format, "zeroHeight", false)) << 1,
        );
        data.push(whole(format, "outlineLevelRow").unwrap_or(0));
        data.push(whole(format, "outlineLevelCol").unwrap_or(0));
        out.put(485, &data);
        let list = root.child("cols").into_iter().flat_map(|c| c.all("col"));
        let list: Vec<&Node> = list.collect();
        let styles = list
            .iter()
            .filter_map(|c| {
                let first = whole::<u32>(c, "min")?.checked_sub(1)?;
                let last = whole::<u32>(c, "max")?.checked_sub(1)?;
                Some((first, last, whole(c, "style").filter(|s| *s > 0)?))
            })
            .collect();
        let columns: Vec<Vec<u8>> = list.into_iter().filter_map(column).collect();
        if !columns.is_empty() {
            out.mark(390);
            for column in columns {
                out.put(60, &column);
            }
            out.mark(391);
        }
        out.mark(145);
        Rows {
            sheet,
            height,
            shared: HashMap::new(),
            next: 0,
            filled: Vec::new(),
            tables: Vec::new(),
            left: 1 << 21,
            styles,
        }
    }

    fn row(&mut self, rows: &mut Rows, node: &Node, out: &mut Records) {
        let at = match whole::<u32>(node, "r") {
            Some(row) => row.saturating_sub(1),
            None => rows.next,
        };
        if at < rows.next || at >= MAX_ROWS {
            return;
        }
        self.filled_rows(rows, at, out);
        rows.next = at + 1;
        rows.filled.retain(|cells| cells[1] >= at);
        rows.tables.retain(|cells| cells[1] >= at);
        self.write_row(rows, node, at, out);
    }

    /// The rows before `end` that the file does not have and arrays fill:
    /// Excel dies of an array without all its cells.
    fn filled_rows(&mut self, rows: &mut Rows, end: u32, out: &mut Records) {
        while let Some(row) = rows
            .filled
            .iter()
            .filter(|[_, r2, ..]| *r2 >= rows.next)
            .map(|[r1, ..]| rows.next.max(*r1))
            .min()
            .filter(|row| *row < end)
        {
            rows.next = row + 1;
            self.write_row(rows, &Node::default(), row, out);
        }
    }

    fn write_row(&mut self, rows: &mut Rows, node: &Node, at: u32, out: &mut Records) {
        let mut cells = Records::default();
        let mut next = 0;
        // The first and last cell of each run of 1,024 columns.
        let mut spans: Vec<(u32, u32)> = Vec::new();
        let mut span = |col: u32| match spans.last_mut() {
            Some((first, last)) if *first >> 10 == col >> 10 => *last = col,
            _ => spans.push((col, col)),
        };
        let own = is_set(node, "customFormat", false);
        let style = whole(node, "s").filter(|_| own).unwrap_or(0);
        for node in node.all("c").map(Some).chain([None]) {
            let col = match node {
                Some(node) => cell(node, "r").map_or(next, |r| r.col),
                None => MAX_COLS,
            };
            if node.is_some() && (col < next || col >= MAX_COLS) {
                continue;
            }
            // Cells of arrays that the file does not have are empty text.
            while let Some(missing) = rows.next_filled(at, next).filter(|c| *c < col) {
                let mut data = Vec::new();
                data.u32(missing);
                data.u32(if own { style } else { rows.style_of(missing) });
                data.wide("");
                data.u16(0);
                rows.filled((at, missing))
                    .unwrap_or_default()
                    .put(&mut data);
                cells.put(8, &data);
                span(missing);
                next = missing + 1;
            }
            let Some(node) = node else {
                break;
            };
            next = col + 1;
            span(col);
            self.cell(rows, node, (at, col), &mut cells);
        }
        let height = number(node, "ht");
        let custom = height.is_some() && is_set(node, "customHeight", false);
        let mut data = Vec::new();
        data.u32(at);
        data.u32(style);
        data.u16(height.map_or(rows.height, twips));
        data.push(0);
        data.push(
            whole::<u8>(node, "outlineLevel").unwrap_or(0).min(7)
                | u8::from(is_set(node, "collapsed", false)) << 3
                | u8::from(is_set(node, "hidden", false)) << 4
                | u8::from(custom) << 5
                | u8::from(own) << 6,
        );
        data.push(0);
        data.u32(spans.len() as u32);
        for (first, last) in spans {
            data.u32(first);
            data.u32(last);
        }
        out.put(0, &data);
        out.0.extend(cells.0);
    }

    fn cell(&mut self, rows: &mut Rows, node: &Node, at: (u32, u32), out: &mut Records) {
        let formula = node.child("f");
        if let Some(table) = formula.filter(|f| f.get("t") == Some("dataTable"))
            && let Some(data) = data_table(table)
        {
            out.put(428, &data);
            rows.tables.extend(range(table, "ref"));
        }
        let mut array = Vec::new();
        // Its results spill.
        let spills = node.get("cm").is_some_and(|c| c != "0");
        let formula = match formula {
            Some(formula) => self.formula(rows, formula, at, &mut array),
            None => rows.filled(at).map(|tokens| (0, tokens)),
        };
        if spills && !array.is_empty() {
            self.dynamic = true;
            out.put(49, &1_u32.to_le_bytes());
        }
        // A value a formula or a data table has worked out.
        let result = formula.is_some()
            || (rows.tables.iter())
                .any(|[r1, r2, c1, c2]| (r1..=r2).contains(&&at.0) && (c1..=c2).contains(&&at.1));
        let mut data = Vec::new();
        data.u32(at.1);
        data.u32(whole::<u32>(node, "s").unwrap_or(0) & 0xFF_FFFF);
        let held = node.child("v").map(Node::text);
        let held = held.as_deref();
        let trimmed = held.unwrap_or_default().trim();
        // The records of a value alone and of a formula's value.
        let (plain, of_formula) = match node.get("t").unwrap_or("n") {
            "s" if result => {
                // What an array fills has its text beside its formula.
                let place = trimmed.parse().unwrap_or(0);
                data.wide(self.text(place));
                (6, Some(8))
            }
            "inlineStr" if result => {
                let text = node.child("is").map(words).unwrap_or_default();
                data.wide(&text);
                (6, Some(8))
            }
            "s" => {
                data.extend(trimmed.parse::<u32>().unwrap_or(0).to_le_bytes());
                (7, None)
            }
            "inlineStr" => {
                let nothing = Node::default();
                let text = node.child("is").unwrap_or(&nothing);
                data.extend(self.fonts.rich(text, false, &mut self.lost));
                (62, None)
            }
            "str" => {
                data.wide(&unescape_excel(held.unwrap_or_default()));
                (6, Some(8))
            }
            "b" => {
                data.push(u8::from(matches!(trimmed, "1" | "true")));
                (4, Some(10))
            }
            "e" => {
                let code = ERRORS.iter().find(|(name, _)| *name == trimmed);
                data.push(code.map_or(0x0F, |(_, code)| *code));
                (3, Some(11))
            }
            _ => match trimmed.parse::<f64>().ok().filter(|v| v.is_finite()) {
                Some(value) => match packed(value).filter(|_| !result) {
                    Some(bits) => {
                        data.u32(bits);
                        (2, None)
                    }
                    None => {
                        data.f64(value);
                        (5, Some(9))
                    }
                },
                None if formula.is_some() => {
                    data.f64(0.);
                    (5, Some(9))
                }
                None => (1, None),
            },
        };
        match formula.zip(of_formula) {
            Some(((flags, tokens), kind)) => {
                data.u16(flags);
                tokens.put(&mut data);
                out.put(kind, &data);
                out.0.extend(array);
            }
            None => out.put(plain, &data),
        }
    }

    /// A cell's formula and its bits. An array's is the place of its first
    /// cell, and its own a record after the cell, put into `array`.
    fn formula(
        &mut self,
        rows: &mut Rows,
        node: &Node,
        at: (u32, u32),
        array: &mut Vec<u8>,
    ) -> Option<(u16, Tokens)> {
        let kind = node.get("t").unwrap_or("normal");
        if kind == "dataTable" {
            // The record before the cell has said it.
            return None;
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
        let flags = u16::from(is_set(node, "ca", false)) << 1;
        let sheet = rows.sheet;
        let place = if kind == "array" {
            Place::Array { sheet, at }
        } else {
            Place::Cell { sheet, at }
        };
        let Some(tokens) = self.links.compile(&text, place) else {
            self.lost.add(SOME_FORMULAS);
            return None;
        };
        if kind != "array" {
            return Some((flags, tokens));
        }
        let one = [at.0, at.0, at.1, at.1];
        let mut cells = range(node, "ref")
            .filter(|[r1, _, c1, _]| (*r1, *c1) == at)
            .unwrap_or(one);
        let size = |[r1, r2, c1, c2]: Range| u64::from(r2 - r1 + 1) * u64::from(c2 - c1 + 1);
        if size(cells) > rows.left {
            self.lost
                .add("some array formulas, which stay in their first cell");
            cells = one;
        }
        rows.left = rows.left.saturating_sub(size(cells));
        rows.filled.push(cells);
        let mut data = Vec::new();
        data.range(cells);
        data.push(u8::from(flags != 0));
        tokens.put(&mut data);
        let mut record = Records::default();
        record.put(426, &data);
        *array = record.0;
        Some((flags, first_cell(cells)))
    }

    /// Everything after the last row.
    fn after(&mut self, root: &Node, sheet: usize, out: &mut Records) {
        out.mark(146);
        protection(root.child("sheetProtection"), out);
        for node in root
            .child("protectedRanges")
            .into_iter()
            .flat_map(|p| p.all("protectedRange"))
        {
            if node.child("securityDescriptor").is_some()
                || node.get("securityDescriptor").is_some()
            {
                self.lost
                    .add("which accounts may edit a range without its password");
            }
            editable(node, out);
        }
        if root.child("oleObjects").is_some() {
            self.lost.add("embedded objects");
        }
        if let Some(node) = root.child("scenarios") {
            sorts::scenarios(node, out, &mut self.lost);
        }
        if let Some(node) = root.child("autoFilter") {
            filter(node, out, &mut self.lost);
        }
        remembered(root, out, &mut self.lost);
        if let Some(node) = root.child("dataConsolidate") {
            sorts::consolidation(node, out, &mut self.lost);
        }
        views::sheet_views(root, self.number(sheet), out, &mut self.lost);
        let merges: Vec<Range> = root
            .child("mergeCells")
            .into_iter()
            .flat_map(|m| m.all("mergeCell"))
            .filter_map(|m| range(m, "ref"))
            .collect();
        if !merges.is_empty() {
            out.put(177, &(merges.len() as u32).to_le_bytes());
            for merge in merges {
                let mut data = Vec::new();
                data.range(merge);
                out.put(176, &data);
            }
            out.mark(178);
        }
        if let Some(node) = root.child("phoneticPr") {
            let (font, kind, place) = guide_look(Some(node));
            let mut data = Vec::new();
            data.u16(font);
            data.u32(kind.into());
            data.u32(place.into());
            out.put(537, &data);
        }
        let mut rules = Rules {
            links: &mut self.links,
            lost: &mut self.lost,
            sheet,
            looks: &self.looks,
        };
        let moved = rules.conditional(root, out);
        if let Some(list) = root.child("dataValidations") {
            rules.validations(list, out);
        }
        for node in root
            .child("hyperlinks")
            .into_iter()
            .flat_map(|h| h.all("hyperlink"))
        {
            let Some(cells) = range(node, "ref") else {
                continue;
            };
            let mut data = Vec::new();
            data.range(cells);
            for name in ["r:id", "location", "tooltip", "display"] {
                data.wide(&unescape_excel(node.get(name).unwrap_or_default()));
            }
            out.put(494, &data);
        }
        page(root, out);
        breaks(root.child("rowBreaks"), [392, 393], MAX_COLS - 1, out);
        breaks(root.child("colBreaks"), [394, 395], MAX_ROWS - 1, out);
        if let Some(watches) = root.child("cellWatches") {
            out.mark(605);
            for at in watches.all("cellWatch").filter_map(|w| cell(w, "r")) {
                let mut data = Vec::new();
                data.u32(at.row);
                data.u32(at.col);
                out.put(607, &data);
            }
            out.mark(606);
        }
        if let Some(ignored) = root.child("ignoredErrors") {
            out.mark(648);
            for node in ignored.all("ignoredError") {
                let cells: Vec<Range> = node
                    .get("sqref")
                    .map(super::super::super::source::rects)
                    .unwrap_or_default();
                let mut data = Vec::new();
                data.u32(
                    IGNORED
                        .iter()
                        .enumerate()
                        .map(|(bit, name)| u32::from(is_set(node, name, false)) << bit)
                        .sum(),
                );
                data.ranges(&cells);
                out.put(649, &data);
            }
            out.mark(650);
        }
        related(root, out);
        let tables: Vec<&str> = root
            .child("tableParts")
            .into_iter()
            .flat_map(|t| t.all("tablePart"))
            .filter_map(|t| t.get("r:id"))
            .collect();
        if !tables.is_empty() {
            out.put(660, &(tables.len() as u32).to_le_bytes());
            for table in tables {
                let mut data = Vec::new();
                data.wide(table);
                out.put(661, &data);
            }
            out.mark(662);
        }
        let mut rules = Rules {
            links: &mut self.links,
            lost: &mut self.lost,
            sheet,
            looks: &self.looks,
        };
        let mut newer: Vec<&Node> = moved.iter().collect();
        for list in root
            .child("extLst")
            .into_iter()
            .flat_map(Node::nodes)
            .flat_map(Node::nodes)
        {
            match list.tag.name.as_str() {
                "x14:conditionalFormattings" => {
                    newer.extend(list.all("x14:conditionalFormatting"));
                }
                "x14:dataValidations" => rules.newer_validations(list, out),
                "x14:sparklineGroups" => rules.sparklines(list, out),
                _ => {}
            }
        }
        rules.newer_conditional(&newer, out);
    }

    /// The number the sheet at `place` has, by which views name it.
    fn number(&self, place: usize) -> u32 {
        self.numbers.get(place).copied().unwrap_or(1)
    }

    /// A sheet that is all one chart.
    pub(super) fn chart_sheet(&mut self, root: &Node, sheet: usize) -> Vec<u8> {
        let mut out = Records::default();
        out.mark(129);
        let properties = root.child("sheetPr");
        let mut data = vec![1, 0];
        data.color(color(properties.and_then(|p| p.child("tabColor"))));
        let name = properties.and_then(|p| p.get("codeName"));
        data.wide(&unescape_excel(name.unwrap_or_default()));
        out.put(651, &data);
        out.mark(139);
        let views = root.child("sheetViews");
        for node in views.into_iter().flat_map(|v| v.all("sheetView")) {
            let mut data = Vec::new();
            data.u16(
                u16::from(is_set(node, "tabSelected", false))
                    | u16::from(is_set(node, "zoomToFit", false)) << 1,
            );
            data.u32(whole(node, "zoomScale").unwrap_or(100));
            data.u32(whole(node, "workbookViewId").unwrap_or(0));
            out.put(141, &data);
            out.mark(142);
        }
        out.mark(140);
        if let Some(node) = root.child("sheetProtection") {
            if node.get("hashValue").is_some() {
                self.lost.add("the passwords of protected chart sheets");
            }
            let mut data = Vec::new();
            data.u16(password(node, "password"));
            data.u32(u32::from(is_set(node, "content", false)));
            data.u32(u32::from(is_set(node, "objects", false)));
            out.put(669, &data);
        }
        views::chart_views(root, self.number(sheet), &mut out, &mut self.lost);
        margins(root, &mut out);
        chart_page(root, &mut out);
        header_footer(root, &mut out);
        related(root, &mut out);
        out.mark(130);
        out.0
    }
}

/// The formula of a cell in an array: where the first cell of it is.
fn first_cell([row, _, col, _]: Range) -> Tokens {
    let mut out = Tokens::default();
    out.tokens.push(1);
    out.tokens.u32(row);
    out.arrays.u32(col);
    out
}

/// A what-if data table: its cells and where the values go in.
fn data_table(node: &Node) -> Option<Vec<u8>> {
    let first = cell(node, "r1")?;
    let second = cell(node, "r2");
    let mut out = Vec::new();
    out.range(range(node, "ref")?);
    for at in [Some(first), second] {
        out.u32(at.map_or(0, |c| c.row));
        out.u32(at.map_or(0, |c| c.col));
    }
    out.push(
        u8::from(is_set(node, "dtr", false))
            | u8::from(is_set(node, "dt2D", false)) << 1
            | u8::from(is_set(node, "del1", false)) << 2
            | u8::from(is_set(node, "del2", false)) << 3,
    );
    Some(out)
}

fn properties(node: Option<&Node>) -> Vec<u8> {
    let nothing = Node::default();
    let node = node.unwrap_or(&nothing);
    let outline = node.child("outlinePr").unwrap_or(&nothing);
    let page = node.child("pageSetUpPr").unwrap_or(&nothing);
    // To be published, as every sheet.
    let mut bits: u16 = 1 << 3;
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
    let mut out = Vec::new();
    out.u16(bits);
    out.push(
        u8::from(is_set(node, "filterMode", false))
            | u8::from(is_set(node, "enableFormatConditionsCalculation", true)) << 1,
    );
    out.color(color(node.child("tabColor")));
    out.extend([0xFF; 8]);
    out.wide(&unescape_excel(node.get("codeName").unwrap_or_default()));
    out
}

fn view(node: &Node, out: &mut Records) {
    let mut flags = 0;
    for (bit, name, usual) in [
        (0, "windowProtection", false),
        (1, "showFormulas", false),
        (2, "showGridLines", true),
        (3, "showRowColHeaders", true),
        (4, "showZeros", true),
        (5, "rightToLeft", false),
        (6, "tabSelected", false),
        (7, "showRuler", true),
        (8, "showOutlineSymbols", true),
        (9, "defaultGridColor", true),
    ] {
        flags |= u16::from(is_set(node, name, usual)) << bit;
    }
    flags |= u16::from(!is_set(node, "showWhiteSpace", true)) << 10;
    let mut data = Vec::new();
    data.u16(flags);
    data.u32(match node.get("view") {
        Some("pageBreakPreview") => 1,
        Some("pageLayout") => 2,
        _ => 0,
    });
    let corner = cell(node, "topLeftCell").unwrap_or(CellRef::new(0, 0));
    data.u32(corner.row);
    data.u32(corner.col);
    data.push(whole(node, "colorId").unwrap_or(64));
    data.extend([0; 3]);
    for (name, usual) in [
        ("zoomScale", 100),
        ("zoomScaleNormal", 0),
        ("zoomScaleSheetLayoutView", 0),
        ("zoomScalePageLayoutView", 0),
    ] {
        data.u16(whole(node, name).unwrap_or(usual));
    }
    data.u32(whole(node, "workbookViewId").unwrap_or(0));
    out.put(137, &data);
    panes(node, out);
    out.mark(138);
}

/// How a view is split, and what is selected in it.
pub(super) fn panes(node: &Node, out: &mut Records) {
    let place = |node: &Node, name: &str| {
        let name = node.get(name).unwrap_or("topLeft");
        PANES.iter().position(|p| *p == name).unwrap_or(3) as u32
    };
    if let Some(pane) = node.child("pane") {
        let mut data = Vec::new();
        data.f64(number(pane, "xSplit").unwrap_or(0.));
        data.f64(number(pane, "ySplit").unwrap_or(0.));
        let corner = cell(pane, "topLeftCell").unwrap_or(CellRef::new(0, 0));
        data.u32(corner.row);
        data.u32(corner.col);
        data.u32(place(pane, "activePane"));
        data.push(match pane.get("state") {
            Some("frozen") => 3,
            Some("frozenSplit") => 1,
            _ => 0,
        });
        out.put(151, &data);
    }
    for selection in node.all("selection") {
        let at = cell(selection, "activeCell").unwrap_or(CellRef::new(0, 0));
        let cells = selection
            .get("sqref")
            .map(super::super::super::source::rects)
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| vec![[at.row, at.row, at.col, at.col]]);
        let mut data = Vec::new();
        data.u32(place(selection, "pane"));
        data.u32(at.row);
        data.u32(at.col);
        data.u32(whole(selection, "activeCellId").unwrap_or(0));
        data.ranges(&cells);
        out.put(152, &data);
    }
}

fn column(node: &Node) -> Option<Vec<u8>> {
    let first = whole::<u32>(node, "min")?.checked_sub(1)?;
    let last = whole::<u32>(node, "max")?.checked_sub(1)?.min(MAX_COLS - 1);
    if first > last {
        return None;
    }
    let mut out = Vec::new();
    out.u32(first);
    out.u32(last);
    out.u32((number(node, "width").unwrap_or(9.140625) * 256.).round() as u32);
    out.u32(whole(node, "style").unwrap_or(0));
    out.u16(
        u16::from(is_set(node, "hidden", false))
            | u16::from(is_set(node, "customWidth", false)) << 1
            | u16::from(is_set(node, "bestFit", false)) << 2
            | whole::<u16>(node, "outlineLevel").unwrap_or(0).min(7) << 8
            | u16::from(is_set(node, "collapsed", false)) << 12,
    );
    Some(out)
}

/// An older kind of password, 16 bits of it.
pub(super) fn password(node: &Node, name: &str) -> u16 {
    node.get(name)
        .and_then(|p| u16::from_str_radix(p, 16).ok())
        .unwrap_or(0)
}

/// A password's hash, its salt and how it was made; `None` without one.
pub(super) fn hash(node: &Node, names: [&str; 3]) -> Option<Vec<u8>> {
    let [algorithm, hash, salt] = names.map(|name| node.get(name));
    let decode = |text: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()
    };
    let mut out = Vec::new();
    out.sized(&decode(hash?)?);
    out.sized(&decode(salt.unwrap_or_default())?);
    out.wide(algorithm.unwrap_or("SHA-512"));
    Some(out)
}

const HASH: [&str; 3] = ["algorithmName", "hashValue", "saltValue"];

fn protection(node: Option<&Node>, out: &mut Records) {
    let nothing = Node::default();
    let node = node.unwrap_or(&nothing);
    let mut allowed = Vec::new();
    allowed.u32(u32::from(is_set(node, "sheet", false)));
    for (name, usual) in [
        ("objects", false),
        ("scenarios", false),
        ("formatCells", true),
        ("formatColumns", true),
        ("formatRows", true),
        ("insertColumns", true),
        ("insertRows", true),
        ("insertHyperlinks", true),
        ("deleteColumns", true),
        ("deleteRows", true),
        ("selectLockedCells", false),
        ("sort", true),
        ("autoFilter", true),
        ("pivotTables", true),
        ("selectUnlockedCells", false),
    ] {
        allowed.u32(u32::from(!is_set(node, name, usual)));
    }
    if let Some(hash) = hash(node, HASH) {
        let mut data = Vec::new();
        data.u32(whole(node, "spinCount").unwrap_or(0));
        data.extend(&allowed);
        data.extend(hash);
        out.put(678, &data);
    }
    let mut data = Vec::new();
    data.u16(password(node, "password"));
    data.extend(&allowed);
    out.put(535, &data);
}

/// Cells of a protected sheet that a password of their own opens.
fn editable(node: &Node, out: &mut Records) {
    let cells = super::super::super::source::rects(node.get("sqref").unwrap_or_default());
    let mut whose = Vec::new();
    whose.ranges(&cells);
    whose.wide(&unescape_excel(node.get("name").unwrap_or_default()));
    whose.sized(&[]);
    if let Some(hash) = hash(node, HASH) {
        let mut data = Vec::new();
        data.u32(whole(node, "spinCount").unwrap_or(0));
        data.extend(&whose);
        data.extend(hash);
        out.put(680, &data);
    }
    let mut data = Vec::new();
    data.u16(password(node, "password"));
    data.extend(whose);
    out.put(536, &data);
}

pub(super) fn margins(root: &Node, out: &mut Records) {
    if let Some(node) = root.child("pageMargins") {
        let mut data = Vec::new();
        for (name, usual) in [
            ("left", 0.7),
            ("right", 0.7),
            ("top", 0.75),
            ("bottom", 0.75),
            ("header", 0.3),
            ("footer", 0.3),
        ] {
            data.f64(number(node, name).unwrap_or(usual));
        }
        out.put(476, &data);
    }
}

/// The page of a chart sheet.
pub(super) fn chart_page(root: &Node, out: &mut Records) {
    if let Some(node) = root.child("pageSetup") {
        let mut data = Vec::new();
        data.u32(whole(node, "paperSize").unwrap_or(1));
        for name in ["horizontalDpi", "verticalDpi"] {
            data.u32(whole(node, name).unwrap_or(600));
        }
        data.u32(whole(node, "copies").unwrap_or(1));
        data.u16(whole(node, "firstPageNumber").unwrap_or(1));
        let orientation = node.get("orientation").unwrap_or("default");
        data.u16(
            u16::from(orientation == "landscape")
                | u16::from(is_set(node, "blackAndWhite", false)) << 2
                | u16::from(orientation == "default") << 3
                | u16::from(is_set(node, "useFirstPageNumber", false)) << 4
                | u16::from(is_set(node, "draft", false)) << 5,
        );
        data.wide_or_none(node.get("r:id"));
        out.put(652, &data);
    }
}

fn page(root: &Node, out: &mut Records) {
    print_options(root, out);
    margins(root, out);
    page_setup(root, out);
    header_footer(root, out);
}

pub(super) fn print_options(root: &Node, out: &mut Records) {
    let nothing = Node::default();
    let options = root.child("printOptions").unwrap_or(&nothing);
    // Grid lines are printed when both of these are set, as they are.
    let mut flags = u16::from(is_set(options, "gridLinesSet", true)) << 4;
    for (bit, name) in [
        "horizontalCentered",
        "verticalCentered",
        "headings",
        "gridLines",
    ]
    .iter()
    .enumerate()
    {
        flags |= u16::from(is_set(options, name, false)) << bit;
    }
    out.put(477, &flags.to_le_bytes());
}

pub(super) fn page_setup(root: &Node, out: &mut Records) {
    if let Some(node) = root.child("pageSetup") {
        let mut data = Vec::new();
        for (name, usual) in [
            ("paperSize", 1),
            ("scale", 100),
            ("horizontalDpi", 600),
            ("verticalDpi", 600),
            ("copies", 1),
        ] {
            data.u32(whole(node, name).unwrap_or(usual));
        }
        data.i32(whole(node, "firstPageNumber").unwrap_or(1));
        data.u32(whole(node, "fitToWidth").unwrap_or(1));
        data.u32(whole(node, "fitToHeight").unwrap_or(1));
        let orientation = node.get("orientation").unwrap_or("default");
        let comments = node.get("cellComments").unwrap_or("none");
        let errors = ["displayed", "blank", "dash", "NA"];
        let shown = node.get("errors").unwrap_or("displayed");
        let mut flags = errors.iter().position(|e| *e == shown).unwrap_or(0) as u16;
        flags <<= 9;
        for (bit, set) in [
            (0, node.get("pageOrder") == Some("overThenDown")),
            (1, orientation == "landscape"),
            (3, is_set(node, "blackAndWhite", false)),
            (4, is_set(node, "draft", false)),
            (5, comments != "none"),
            (6, orientation == "default"),
            (7, is_set(node, "useFirstPageNumber", false)),
            (8, comments == "atEnd"),
        ] {
            flags |= u16::from(set) << bit;
        }
        data.u16(flags);
        data.wide_or_none(node.get("r:id"));
        out.put(478, &data);
    }
}

pub(super) fn header_footer(root: &Node, out: &mut Records) {
    let Some(node) = root.child("headerFooter") else {
        return;
    };
    let mut data = Vec::new();
    data.u16(
        u16::from(is_set(node, "differentOddEven", false))
            | u16::from(is_set(node, "differentFirst", false)) << 1
            | u16::from(is_set(node, "scaleWithDoc", true)) << 2
            | u16::from(is_set(node, "alignWithMargins", true)) << 3,
    );
    for name in [
        "oddHeader",
        "oddFooter",
        "evenHeader",
        "evenFooter",
        "firstHeader",
        "firstFooter",
    ] {
        let text = node.child(name).map(Node::text);
        data.wide_or_none(text.as_deref().map(unescape_excel).as_deref());
    }
    out.put(479, &data);
    out.mark(480);
}

pub(super) fn breaks(node: Option<&Node>, kinds: [u16; 2], last: u32, out: &mut Records) {
    let list: Vec<&Node> = node.into_iter().flat_map(|n| n.all("brk")).collect();
    if list.is_empty() {
        return;
    }
    let by_hand = |n: &Node| is_set(n, "man", false);
    let mut data = Vec::new();
    data.u32(list.len() as u32);
    data.u32(list.iter().filter(|n| by_hand(n)).count() as u32);
    out.put(kinds[0], &data);
    for node in list {
        let mut data = Vec::new();
        data.u32(whole(node, "id").unwrap_or(0));
        data.u32(whole(node, "min").unwrap_or(0));
        data.u32(whole(node, "max").unwrap_or(last));
        data.u32(u32::from(by_hand(node)));
        data.u32(u32::from(is_set(node, "pt", false)));
        out.put(396, &data);
    }
    out.mark(kinds[1]);
}

/// The parts with what stands on the cells and behind them.
fn related(root: &Node, out: &mut Records) {
    for (kind, name) in [
        (550, "drawing"),
        (551, "legacyDrawing"),
        (552, "legacyDrawingHF"),
        (562, "picture"),
    ] {
        if let Some(id) = root.child(name).and_then(|n| n.get("r:id")) {
            let mut data = Vec::new();
            data.wide(id);
            out.put(kind, &data);
        }
    }
}
