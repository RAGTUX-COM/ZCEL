//! A sheet's AutoFilter: what each column is filtered by, in the record
//! Excel 97 has for it or in those of Excel 2007.

use super::super::super::filters::{DYNAMIC, operator};
use super::super::super::model::icon_set_name;
use super::super::super::source::{is_set, number, whole};
use super::super::super::xlsb::{Range, SORTING};
use super::super::super::xml::Node;
use super::Writer;
use super::looks::{Look, of_list};
use super::records::{Put, Records, limited};
use super::sheet::range;
use crate::cells::unescape_excel;

/// The most values of a list; no column has as many in its rows.
const MOST_VALUES: usize = 65_536;
/// The signs of conditions, and what blank cells and others are.
const EQUAL: u8 = 2;
const BLANK: u8 = 0x0C;
const NOT_BLANK: u8 = 0x0E;

/// A condition's ten bytes, and the text they are of.
struct Condition([u8; 10], Vec<u16>);

impl Condition {
    fn blank(kind: u8) -> Self {
        let mut out = [0; 10];
        (out[0], out[1]) = (kind, if kind == BLANK { EQUAL } else { 5 });
        Self(out, Vec::new())
    }

    fn number(sign: u8, value: f64) -> Self {
        let mut out = [0; 10];
        (out[0], out[1]) = (4, sign);
        out[2..].copy_from_slice(&value.to_le_bytes());
        Self(out, Vec::new())
    }

    /// `at` is where the text's length goes, which the two records do not
    /// have in one place.
    fn text(sign: u8, text: &str, at: usize) -> Self {
        let units = limited(text, 255);
        let mut out = [0; 10];
        (out[0], out[1]) = (6, sign);
        out[at] = units.len() as u8;
        // Whether it says which text it is, not what it is like.
        out[if at == OLDER { 7 } else { 3 }] = u8::from(!text.contains(['*', '?']));
        Self(out, units)
    }

    fn put(&self, out: &mut Vec<u8>) {
        out.extend(self.0);
    }

    fn put_text(&self, out: &mut Vec<u8>) {
        if self.0[0] == 6 {
            out.units(&self.1);
        }
    }
}

const OLDER: usize = 6;
const NEWER: usize = 2;

/// A column's filter of Excel 2007.
#[derive(Default)]
pub(super) struct Newer {
    /// By a cell's colour, its text's or its icon.
    by: u32,
    dynamic: u32,
    /// What it shows, and the dates among it.
    values: Vec<Vec<u8>>,
    dates: u32,
    look: Vec<u8>,
}

impl Writer<'_> {
    pub(super) fn filter(&mut self, root: &Node, place: usize, out: &mut Records) {
        let Some(node) = root.child("autoFilter") else {
            return;
        };
        let Some(cells) = range(node, "ref") else {
            self.lost.add("filters past row 65,536 or column IV");
            return;
        };
        self.filters.push((place, cells));
        let mut columns = Records::default();
        let mut filtered = false;
        for column in node.all("filterColumn") {
            let index = whole::<u16>(column, "colId").unwrap_or(0);
            if u32::from(index) > cells[3] - cells[2] {
                continue;
            }
            let hidden =
                is_set(column, "hiddenButton", false) || !is_set(column, "showButton", true);
            let mut newer = None;
            for by in column.nodes().filter(|n| !n.is("extLst")) {
                filtered = true;
                newer = self.condition(by, index, hidden, &mut columns);
            }
            if hidden && newer.is_none() {
                newer = Some(Newer::default());
            }
            if let Some(newer) = newer {
                put_newer(index, hidden, cells, None, &newer, &mut columns);
            }
        }
        if filtered {
            out.mark(0x009B);
        }
        out.number(0x009D, (cells[3] - cells[2] + 1) as u16);
        out.0.append(&mut columns.0);
        if node.child("sortState").is_some() {
            self.lost.add(SORTING);
        }
    }

    /// Writes the older record of a filter; gives back what needs a newer
    /// one, before which Excel has an older one of nothing.
    pub(super) fn condition(
        &mut self,
        node: &Node,
        index: u16,
        hidden: bool,
        out: &mut Records,
    ) -> Option<Newer> {
        let mut older = |flags: u16, conditions: &[Condition]| {
            let mut data = Vec::new();
            data.u16(index);
            data.u16(flags);
            for i in 0..2 {
                match conditions.get(i) {
                    Some(condition) => condition.put(&mut data),
                    None => data.extend([0; 10]),
                }
            }
            conditions.iter().for_each(|c| c.put_text(&mut data));
            out.put(0x009E, &data);
        };
        let nothing = [Condition([0, EQUAL, 0, 0, 0, 0, 0, 0, 0, 0], Vec::new())];
        let mut newer = Newer::default();
        match node.tag.name.as_str() {
            "filters" => {
                let blank = is_set(node, "blank", false);
                let values: Vec<String> = node
                    .all("filter")
                    .map(|f| unescape_excel(f.get("val").unwrap_or_default()).into_owned())
                    .collect();
                let dates: Vec<&Node> = node.all("dateGroupItem").collect();
                let plain = |text: &String| !text.contains(['*', '?', '~']) && !text.is_empty();
                if dates.is_empty()
                    && values.len() + usize::from(blank) <= 2
                    && values.iter().all(plain)
                {
                    let mut all = Vec::new();
                    if blank {
                        all.push(Condition::blank(BLANK));
                    }
                    all.extend(values.iter().map(|v| Condition::text(EQUAL, v, OLDER)));
                    let simple = if all.len() > 1 { 0b1100 } else { 0b0100 };
                    older(1 | simple, &all);
                    return None;
                }
                if values.len() + dates.len() > MOST_VALUES {
                    self.lost.add("some of the values filters show");
                }
                for value in values.iter().take(MOST_VALUES) {
                    let condition = Condition::text(EQUAL, value, NEWER);
                    let mut data = condition.0.to_vec();
                    condition.put_text(&mut data);
                    newer.values.push(data);
                }
                if blank {
                    newer.values.push(Condition::blank(BLANK).0.to_vec());
                }
                for date in dates.iter().take(MOST_VALUES) {
                    let mut data = Vec::new();
                    for name in ["year", "month", "day", "hour", "minute", "second"] {
                        data.u16(whole(date, name).unwrap_or(0));
                    }
                    data.u32(0);
                    let grouping = date.get("dateTimeGrouping").unwrap_or("year");
                    let kinds = ["year", "month", "day", "hour", "minute", "second"];
                    let kind = kinds.iter().position(|k| *k == grouping);
                    data.u32(kind.unwrap_or(0) as u32);
                    newer.values.push(data);
                    newer.dates += 1;
                }
            }
            "customFilters" => {
                let mut all = Vec::new();
                for item in node.all("customFilter").take(2) {
                    let name = item.get("operator").unwrap_or("equal");
                    let sign = (0..7).find(|s| operator(*s) == Some(name));
                    let sign = sign.unwrap_or(EQUAL);
                    let value = unescape_excel(item.get("val").unwrap_or_default());
                    all.push(if value == " " {
                        Condition::blank(if sign == 5 { NOT_BLANK } else { BLANK })
                    } else if let Some(value) = value.parse::<f64>().ok().filter(|v| v.is_finite())
                    {
                        Condition::number(sign, value)
                    } else {
                        Condition::text(sign, &value, OLDER)
                    });
                }
                let and = all.len() == 2 && is_set(node, "and", false);
                older(u16::from(!and), &all);
                return None;
            }
            "top10" => {
                let count = number(node, "val").unwrap_or(10.).clamp(0., 500.) as u16;
                let flags = 1 << 4
                    | u16::from(is_set(node, "top", true)) << 5
                    | u16::from(is_set(node, "percent", false)) << 6
                    | count << 7;
                let sign = if is_set(node, "top", true) { 6 } else { 3 };
                let least = number(node, "filterVal").map(|v| Condition::number(sign, v));
                older(flags, least.as_slice());
                return None;
            }
            "colorFilter" => {
                let cell = is_set(node, "cellColor", true);
                newer.by = if cell { 1 } else { 2 };
                let look = of_list(node, &self.looks)
                    .map(|look| Look::new(look, &self.styles.colors).whole());
                newer.look = look.unwrap_or_else(|| vec![0xFF, 0xFF, 0x3F, 0x80, 2, 0x80]);
            }
            "iconFilter" => {
                newer.by = 3;
                let name = node.get("iconSet").unwrap_or("3TrafficLights1");
                let Some(set) = icon_set(name) else {
                    self.lost.add("filters by icons newer than Excel 2007");
                    return None;
                };
                newer.look.u32(set);
                newer.look.u32(whole(node, "iconId").unwrap_or(u32::MAX));
            }
            "dynamicFilter" => {
                let name = node.get("type").unwrap_or_default();
                let place = DYNAMIC.iter().position(|n| *n == name)?;
                newer.dynamic = if place < 2 { place + 1 } else { place + 6 } as u32;
                let (from, to) = (number(node, "val"), number(node, "maxVal"));
                // Above the average or below it, or from a day to before
                // another.
                let first = match place {
                    0 => 4,
                    1 => 1,
                    _ => 6,
                };
                for (sign, value) in [(first, from), (1, to)] {
                    if let Some(value) = value {
                        newer.values.push(Condition::number(sign, value).0.to_vec());
                    }
                }
            }
            _ => {
                self.lost.add("some filters");
                return None;
            }
        }
        // An Excel of before shows everything.
        if !hidden || newer.by != 0 || !newer.values.is_empty() {
            older(1, &nothing);
        }
        Some(newer)
    }
}

/// The number of a set of icons of Excel 2007.
pub(super) fn icon_set(name: &str) -> Option<u32> {
    (0..17).find(|i| icon_set_name(*i) == Some(name))
}

/// The newer records of a column of the filter of the sheet, or of the
/// table with the number `table`.
pub(super) fn put_newer(
    index: u16,
    hidden: bool,
    cells: Range,
    table: Option<u32>,
    newer: &Newer,
    out: &mut Records,
) {
    let head = |kind: u16| {
        let mut data = Vec::new();
        data.u16(kind);
        data.u16(1);
        data.range(cells);
        data
    };
    let mut data = head(0x087E);
    data.u16(index);
    data.u32(hidden.into());
    data.u32(newer.by);
    data.u32(newer.dynamic);
    // Excel counts a colour or an icon as one it has here.
    let here = u32::from(newer.by != 0);
    data.u32(newer.values.len() as u32 - newer.dates + here);
    data.u32(newer.dates);
    // Whether it is the sheet's own, and that it is of no view.
    data.u16(if table.is_none() { 8 } else { 0 });
    data.u32(0);
    data.u32(table.unwrap_or(u32::MAX));
    data.extend([0; 16]);
    data.extend(&newer.look);
    out.put(0x087E, &data);
    for value in &newer.values {
        let mut data = head(0x087F);
        data.extend(value);
        out.put(0x087F, &data);
    }
}
