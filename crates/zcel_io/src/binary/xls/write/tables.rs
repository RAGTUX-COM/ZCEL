//! The tables of a sheet, in the records Excel 2003 and 2007 have for them
//! ([MS-XLS] 2.4.114, 2.4.115, 2.4.157), and the workbook's own table
//! styles: the way back from `../tables.rs`. An Excel of before passes them
//! over and shows plain cells.

use std::collections::HashMap;

use super::super::super::model::Color;
use super::super::super::source::{is_set, links, part, rect, whole};
use super::super::super::xlsb::sorts::{BY, SETTINGS, STROKES};
use super::super::super::xlsb::write::styles::{dxf, table_styles};
use super::super::super::xlsb::write::tokens::Place;
use super::super::super::xlsb::{Range, SORTING};
use super::super::super::xml::Node;
use super::super::tables::{FUNCTIONS, OPTIONS};
use super::Writer;
use super::filter::{icon_set, put_newer};
use super::looks::{Look, of_list};
use super::records::{MOST, Put, Records};
use super::sheet::clipped;
use super::styles::Colors;
use crate::cells::unescape_excel;

const LOST: &str = "some tables, whose cells become plain ones";
/// The build of Excel 365 that the records are like those of.
const BUILD: u32 = 30_625;
/// No style of cells.
const NONE: u32 = u32::MAX;

/// The looks table styles and sorts name, by the numbers they have here,
/// and those numbers.
#[derive(Default)]
pub(super) struct Named(Vec<u32>, HashMap<u32, u32>);

impl Named {
    /// The number of the look with the place `place` in the workbook's
    /// list.
    fn number(&mut self, place: u32) -> u32 {
        *self.1.entry(place).or_insert_with(|| {
            self.0.push(place);
            self.0.len() as u32 - 1
        })
    }

    /// Writes the looks named so far.
    pub(super) fn write(&self, looks: &[Node], colors: &Colors, out: &mut Records) {
        let nothing = Node::default();
        for place in &self.0 {
            let mut data = dxf(looks.get(*place as usize).unwrap_or(&nothing));
            data[..2].copy_from_slice(&[3, 0]);
            show_colors(&mut data, colors);
            out.newer(0x088D, &data);
        }
    }
}

impl Writer<'_> {
    /// The workbook's own table styles, after the record with the usual
    /// ones, and how many they are.
    pub(super) fn table_styles(&mut self, root: &Node, out: &mut Records) -> u32 {
        let list = table_styles(root.child("tableStyles"));
        let looks = self.looks.len();
        for (name, flags, mut elements) in list.iter().cloned() {
            // As many parts as a table and a PivotTable have.
            elements.truncate(28);
            elements.retain(|[_, _, look]| (*look as usize) < looks);
            let mut data = Vec::new();
            data.u16(flags << 1);
            data.u32(elements.len() as u32);
            let units = super::records::limited(&name, 255);
            data.u16(units.len() as u16);
            units.iter().for_each(|unit| data.u16(*unit));
            out.newer(0x088F, &data);
            for [element, size, look] in elements {
                let mut data = Vec::new();
                data.u32(element);
                data.u32(size.clamp(1, 9));
                data.u32(self.named.number(look));
                out.newer(0x0890, &data);
            }
        }
        list.len() as u32
    }

    /// The tables of the sheet `sheet`.
    pub(super) fn put_tables(&mut self, root: &Node, sheet: &str, place: usize, out: &mut Records) {
        let Some(list) = root.child("tableParts") else {
            return;
        };
        let links = links(self.archive, sheet);
        let mut parts = Vec::new();
        for node in list.all("tablePart") {
            let link = node.get("r:id").and_then(|id| links.get(id));
            match link.and_then(|link| part(self.archive, &link.target)) {
                Some(table) => parts.push(table),
                None => self.lost.add(LOST),
            }
        }
        // In the order they were made in, as Excel has them.
        parts.sort_by_key(|table| whole::<u32>(table, "id"));
        let mut made = Records::default();
        for table in &parts {
            if self.table(table, place, &mut made).is_none() {
                self.lost.add(LOST);
            }
        }
        if made.0.is_empty() {
            return;
        }
        let last = self.formulas.tables.keys().max().copied().unwrap_or(0);
        let mut data = vec![5, 0, 1];
        data.extend([0xFF; 8]);
        data.u32(last.saturating_add(1));
        data.u16(0);
        out.newer(0x0871, &data);
        out.0.extend(made.0);
    }

    /// Writes a table; `None`, with nothing written, for one the format
    /// cannot have.
    fn table(&mut self, root: &Node, sheet: usize, out: &mut Records) -> Option<()> {
        let cells = root.get("ref").and_then(rect)?;
        let id = whole::<u32>(root, "id").filter(|id| *id > 0)?;
        let headers = whole::<u32>(root, "headerRowCount").unwrap_or(1);
        let totals = whole::<u32>(root, "totalsRowCount").unwrap_or(0);
        let columns = root.child("tableColumns")?.all("tableColumn");
        let columns: Vec<&Node> = columns.collect();
        let [r1, r2, c1, c2] = cells;
        if clipped(cells) != Some(cells)
            || headers > 1
            || totals > 1
            || r2 - r1 < headers + totals
            || columns.len() != (c2 - c1 + 1) as usize
        {
            return None;
        }
        let text = |node: &Node, name: &str| node.get(name).map(|t| unescape_excel(t).into_owned());
        let shown = text(root, "displayName");
        let name = text(root, "name").or_else(|| shown.clone())?;
        let filter = root.child("autoFilter").filter(|_| headers == 1);
        let filtered_cells = [r1, r2 - totals, c1, c2];

        // What the columns are filtered by: an older record of each, and
        // the newer ones, which come later.
        let mut older: Vec<Vec<u8>> = vec![Vec::new(); columns.len()];
        let mut hidden = vec![false; columns.len()];
        let mut newer = Records::default();
        for node in filter.into_iter().flat_map(|f| f.all("filterColumn")) {
            let Some(at) = whole::<u16>(node, "colId").filter(|at| usize::from(*at) < older.len())
            else {
                continue;
            };
            let place = usize::from(at);
            hidden[place] =
                is_set(node, "hiddenButton", false) || !is_set(node, "showButton", true);
            for by in node.nodes().filter(|n| !n.is("extLst")) {
                let mut record = Records::default();
                let found = self.condition(by, 0, false, &mut record);
                if let Some(found) = found {
                    put_newer(
                        at,
                        hidden[place],
                        filtered_cells,
                        Some(id),
                        &found,
                        &mut newer,
                    );
                    // The older one then says nothing.
                    record.0[6..8].fill(0);
                }
                // Without the head of the record.
                older[place] = record.0.split_off(4.min(record.0.len()));
            }
        }

        let mut data = Vec::new();
        data.u32(0);
        data.u32(id);
        data.u32(headers);
        data.u32(totals);
        let ids: Vec<u32> = columns
            .iter()
            .map(|c| whole::<u32>(c, "id").unwrap_or(0))
            .collect();
        data.u32(ids.iter().max()?.saturating_add(1));
        data.u32(64);
        data.u32(BUILD);
        // That it has a filter, which stays; that a total row was shown;
        // and what every table of Excel's has.
        let filtered = if filter.is_some() { 6 } else { 0 };
        let totaled = u32::from(totals > 0 || is_set(root, "totalsRowShown", true)) << 6;
        data.u32(0x00DF_0800 | filtered | totaled);
        data.extend([0; 32]);
        data.long(&name);
        data.u16(columns.len() as u16);
        data.long(&id.to_string());
        let formulas = columns
            .iter()
            .any(|c| c.get("totalsRowFunction") == Some("custom"));
        let later = headers == 0 || formulas;
        for (at, column) in columns.iter().enumerate() {
            let function = column.get("totalsRowFunction").unwrap_or("none");
            let mut function = FUNCTIONS.iter().position(|f| *f == function).unwrap_or(0);
            let mut total = None;
            if function == 9 {
                total = column.child("totalsRowFormula").and_then(|formula| {
                    let place = Place::Cell {
                        sheet,
                        at: (r2, c1 + at as u32),
                    };
                    self.compile(&unescape_excel(&formula.text()), place)
                });
                // One with values in it has them at the end, where Excel
                // looks for none here.
                total = total.filter(|t| t.arrays.is_empty() && !t.tokens.is_empty());
                if total.is_none() {
                    function = 0;
                }
            }
            // A text there is in its cell, and Excel says it here only
            // where the record is the later one.
            let label = text(column, "totalsRowLabel").filter(|_| later && function == 0);
            let [header, body, below] =
                ["headerRowDxfId", "dataDxfId", "totalsRowDxfId"].map(|n| self.look(column, n));
            let styled = ["dataCellStyle", "totalsRowCellStyle"].map(|n| self.style(column, n));
            let header_style = text(column, "headerRowCellStyle").filter(|_| headers == 0);
            data.u32(ids[at]);
            data.u32(0);
            data.u32(0);
            data.u32(function as u32);
            data.u32(below.len() as u32);
            data.u32(styled[1]);
            data.u32(
                u32::from(filter.is_some())
                    | u32::from(hidden[at]) << 1
                    | u32::from(total.is_some()) << 7
                    | u32::from(header_style.is_some()) << 9
                    | u32::from(label.is_some()) << 10
                    | u32::from(column.child("calculatedColumnFormula").is_some()) << 11,
            );
            data.u32(body.len() as u32);
            data.u32(styled[0]);
            data.long(&ids[at].to_string());
            data.long(&text(column, "name")?);
            data.extend(below);
            data.extend(body);
            if filter.is_some() {
                data.u32(older[at].len() as u32);
                data.u16(0xFFFF);
                data.extend(&older[at]);
            }
            if let Some(total) = total {
                data.u16(total.tokens.len() as u16);
                data.extend(total.tokens);
            }
            if let Some(label) = label {
                data.long(&label);
            }
            if headers == 0 {
                data.u32(header.len() as u32);
                data.extend(header);
                if let Some(style) = header_style {
                    data.long(&style);
                }
            }
        }
        put_long(if later { 0x0878 } else { 0x0872 }, cells, &data, out);

        let head = |kind: u16| {
            let mut data = Vec::new();
            data.u16(kind);
            data.u32(id);
            data
        };
        out.newer(0x0877, &[head(0), self.block(root)].concat());
        out.0.extend(newer.0);
        let nothing = Node::default();
        let style = root.child("tableStyleInfo").unwrap_or(&nothing);
        let mut data = head(1);
        let mut flags = 0;
        for (bit, name) in OPTIONS.into_iter().enumerate() {
            flags |= u16::from(is_set(style, name, false)) << bit;
        }
        let of = text(style, "name").unwrap_or_default();
        data.u16(flags | u16::from(!of.is_empty()) << 6);
        data.long(&of);
        out.newer(0x0877, &data);
        let mut data = head(2);
        data.long(&shown.unwrap_or(name));
        data.long(&text(root, "comment").unwrap_or_default());
        out.newer(0x0877, &data);

        let of_filter = filter.and_then(|f| f.child("sortState"));
        if of_filter.is_some() && root.child("sortState").is_some() {
            self.lost.add(SORTING);
        }
        if let Some(sort) = root.child("sortState").or(of_filter)
            && self.sort(sort, id, headers, r1, out).is_none()
        {
            self.lost.add(SORTING);
        }
        let extensions = root.child("extLst").into_iter().flat_map(Node::nodes);
        if extensions
            .filter_map(|e| e.child("x14:table"))
            .any(|t| t.get("altText").is_some() || t.get("altTextSummary").is_some())
        {
            self.lost.add("the alternative texts of tables");
        }
        Some(())
    }

    /// The look `name` names, in a record's bytes, none where there is
    /// none.
    fn look(&self, node: &Node, name: &str) -> Vec<u8> {
        let place = whole::<usize>(node, name);
        let look = place.and_then(|place| self.looks.get(place));
        look.map_or_else(Vec::new, |look| {
            Look::new(look, &self.styles.colors).whole()
        })
    }

    /// The number of the style of cells `name` names.
    fn style(&self, node: &Node, name: &str) -> u32 {
        let style = node.get(name).map(unescape_excel);
        let place = style.and_then(|style| self.styles.place_of_name(&style));
        place.unwrap_or(NONE)
    }

    /// The looks and styles of the parts of a table as a whole.
    fn block(&self, root: &Node) -> Vec<u8> {
        let looks = [
            "headerRowDxfId",
            "dataDxfId",
            "totalsRowDxfId",
            "tableBorderDxfId",
            "headerRowBorderDxfId",
            "totalsRowBorderDxfId",
        ]
        .map(|name| self.look(root, name));
        let names = ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"];
        let styles = names.map(|name| self.style(root, name));
        let mut data = Vec::new();
        for (look, style) in looks.iter().zip(styles) {
            data.u32(look.len() as u32);
            data.u32(style);
        }
        for look in &looks[3..] {
            data.u32(look.len() as u32);
        }
        looks.iter().for_each(|look| data.extend(look));
        for (name, style) in names.into_iter().zip(styles) {
            if style != NONE {
                data.long(&unescape_excel(root.get(name).unwrap_or_default()));
            }
        }
        data
    }

    /// The sort the table `id` remembers; `None`, with nothing written,
    /// when a part of it cannot be said.
    fn sort(
        &mut self,
        node: &Node,
        id: u32,
        headers: u32,
        first: u32,
        out: &mut Records,
    ) -> Option<()> {
        let cells = |node: &Node| clipped(rect(node.get("ref")?)?);
        let whole_range = |cells: Range| {
            let mut data = Vec::new();
            cells.into_iter().for_each(|n| data.u32(n));
            data
        };
        let mut all = cells(node)?;
        // The titles are among them here.
        if headers == 1 && all[0] == first + 1 {
            all[0] = first;
        }
        let mut flags = 1 << 3;
        for (bit, name) in SETTINGS.into_iter().enumerate() {
            let set = if bit == 2 {
                node.get(name) == Some(STROKES)
            } else {
                is_set(node, name, false)
            };
            flags |= u16::from(set) << bit;
        }
        let mut keys = Records::default();
        let mut count = 0;
        for key in node.nodes().filter(|n| !n.is("extLst")) {
            // Others are sorts by icons newer than Excel 2007.
            if !key.is("sortCondition") {
                return None;
            }
            let by = key.get("sortBy").unwrap_or(BY[0]);
            let by = BY.iter().position(|name| *name == by)?;
            let mut data = Vec::new();
            data.u16(u16::from(is_set(key, "descending", false)) | (by as u16) << 1);
            data.extend(whole_range(cells(key)?));
            let (first, second) = match by {
                1 | 2 => {
                    of_list(key, &self.looks)?;
                    (self.named.number(whole(key, "dxfId")?), 0)
                }
                3 => match key.get("iconSet") {
                    Some(name) => (icon_set(name)?, whole(key, "iconId").unwrap_or(u32::MAX)),
                    None => (u32::MAX, u32::MAX),
                },
                _ => (0, 0),
            };
            data.u32(first);
            data.u32(second);
            let list = key.get("customList").filter(|_| by == 0);
            let units = super::records::limited(&unescape_excel(list.unwrap_or_default()), 4000);
            data.u32(units.len() as u32);
            if !units.is_empty() {
                data.units(&units);
            }
            keys.newer(0x087F, &data);
            count += 1;
        }
        let mut data = Vec::new();
        data.u16(flags);
        data.extend(whole_range(all));
        data.u32(count);
        data.u32(id);
        out.newer(0x0895, &data);
        out.0.extend(keys.0);
        Some(())
    }
}

/// Says what the colours of the theme in a look are, where .xlsb says that
/// it does not. Excel takes no look without it.
fn show_colors(data: &mut [u8], colors: &Colors) {
    let mut at = 6;
    while let Some(&[kind, 0, size, high]) = data.get(at..at + 4) {
        let place = match kind {
            1 | 2 | 5..=12 => at + 4,
            4 => at + 14,
            _ => usize::MAX,
        };
        at += usize::from(size) | usize::from(high) << 8;
        let Some(color) = data.get_mut(place..place.saturating_add(8)) else {
            continue;
        };
        if color[0] == 0 {
            color[..2].copy_from_slice(&[1, 0]);
        } else if color[0] == 6 {
            let tint = f64::from(i16::from_le_bytes([color[2], color[3]])) / 32767.;
            let theme = Color::Theme(color[1].into(), tint);
            if let Some(rgb) = colors.rgb(theme) {
                color[0] |= 1;
                color[4..7].copy_from_slice(&rgb);
            }
        }
    }
}

/// The record of a table over `cells`, with those it goes on in.
fn put_long(kind: u16, cells: Range, data: &[u8], out: &mut Records) {
    let mut first = Vec::new();
    first.u16(kind);
    first.u16(1);
    first.range(cells);
    first.u16(5);
    first.extend([0; 5]);
    first.u16(1);
    first.extend([0; 6]);
    first.range(cells);
    let (now, later) = data.split_at(data.len().min(MOST - first.len()));
    first.extend(now);
    out.put(kind, &first);
    for piece in later.chunks(MOST - 12) {
        out.newer(0x0875, piece);
    }
}
