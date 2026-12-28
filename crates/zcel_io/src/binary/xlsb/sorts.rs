//! The sorting a sheet, a filter or a table remembers, and the scenarios of
//! a sheet and how it was consolidated, written as the XML .xlsx has.

use std::fmt::Write;

use super::super::model::{attr, flag, icon_set_name};
use super::super::reader::Bytes;
use super::{range_of, ranges_of, read_range, read_ranges};
use crate::rich::escape_excel;

/// The settings of a sort, by their place among its flags.
pub(in crate::binary) const SETTINGS: [&str; 3] = ["columnSort", "caseSensitive", "sortMethod"];
/// The one way of sorting there is a flag for besides the usual.
pub(in crate::binary) const STROKES: &str = "stroke";
/// What is sorted by, by number: the values, or how the cells look.
pub(in crate::binary) const BY: [&str; 4] = ["value", "cellColor", "fontColor", "icon"];

/// A sort while its records are read.
#[derive(Default)]
pub(in crate::binary) struct Sorting {
    out: String,
    /// One of its keys could not be read.
    pub broken: bool,
}

impl Sorting {
    pub(in crate::binary) fn new(r: &mut Bytes) -> Option<Self> {
        let flags = r.u16()?;
        let mut out = String::from("<sortState");
        for (at, name) in SETTINGS.into_iter().enumerate() {
            if flags >> at & 1 != 0 {
                out += &if at == 2 {
                    attr(name, STROKES)
                } else {
                    attr(name, 1)
                };
            }
        }
        out += &attr("ref", range_of(read_range(r)?));
        out.push('>');
        Some(Self { out, broken: false })
    }

    /// Adds a key; a `newer` one sorts by a set of icons Excel 2007 does
    /// not have.
    pub(in crate::binary) fn key(&mut self, r: &mut Bytes, newer: bool) {
        match key(r, newer) {
            Some(key) => self.out += &key,
            None => self.broken = true,
        }
    }

    pub(in crate::binary) fn xml(self) -> String {
        self.out + "</sortState>"
    }
}

fn key(r: &mut Bytes, newer: bool) -> Option<String> {
    let flags = r.u16()?;
    let by = usize::from(flags >> 1 & 15);
    let cells = read_range(r)?;
    let (first, second) = (r.u32()?, r.u32()?);
    let list = r.wide_or_none()?;
    let mut out = flag("descending", flags & 1 != 0);
    if by > 0 {
        out += &attr("sortBy", BY.get(by)?);
    }
    out += &attr("ref", range_of(cells));
    match by {
        1 | 2 => out += &attr("dxfId", first),
        // Those with no icon name no set.
        3 if first != u32::MAX => {
            out += &attr("iconSet", icon_set_name(first)?);
            if second != u32::MAX {
                out += &attr("iconId", second);
            }
        }
        _ => {}
    }
    if let Some(list) = list {
        out += &attr("customList", escape_excel(&list, &[]));
    }
    Some(if newer {
        format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><mc:Choice Requires="x14"><x14:sortCondition{out}/></mc:Choice></mc:AlternateContent>"#
        )
    } else {
        format!("<sortCondition{out}/>")
    })
}

/// The scenarios of a sheet while their records are read.
#[derive(Default)]
pub(super) struct Scenarios {
    out: String,
    /// A scenario is begun and not ended.
    open: bool,
    /// Something of them could not be read.
    pub broken: bool,
}

impl Scenarios {
    /// The records there are of them.
    pub(super) const KINDS: std::ops::RangeInclusive<u16> = 500..=504;

    pub(super) fn record(&mut self, kind: u16, r: &mut Bytes) {
        self.broken |= self.read(kind, r).is_none();
    }

    fn end(&mut self) {
        if std::mem::take(&mut self.open) {
            self.out += "</scenario>";
        }
    }

    fn read(&mut self, kind: u16, r: &mut Bytes) -> Option<()> {
        match kind {
            500 => {
                let mut out = String::from("<scenarios");
                for name in ["current", "show"] {
                    let place = r.u16()?;
                    if place != u16::MAX {
                        out += &attr(name, place);
                    }
                }
                // Without cells to compare there is no count of them.
                let mut ahead = *r;
                if ahead.u32()? != u32::MAX {
                    let cells = read_ranges(r)?;
                    if !cells.is_empty() {
                        out += &attr("sqref", ranges_of(&cells));
                    }
                }
                self.out = out + ">";
            }
            502 if !self.out.is_empty() => {
                self.end();
                let count = r.u16()?;
                let (locked, hidden) = (r.u32()? != 0, r.u32()? != 0);
                // Each may be missing, which Excel tells from an empty one.
                let mut text = || Some(r.wide_or_none()?.unwrap_or_default());
                let (name, comment, user) = (text()?, text()?, text()?);
                let mut out = format!("<scenario{}", attr("name", escape_excel(&name, &[])));
                out += &flag("locked", locked);
                out += &flag("hidden", hidden);
                out += &attr("count", count);
                for (name, text) in [("user", user), ("comment", comment)] {
                    if !text.is_empty() {
                        out += &attr(name, escape_excel(&text, &[]));
                    }
                }
                self.out += &(out + ">");
                self.open = true;
            }
            503 => self.end(),
            504 if self.open => {
                let (row, col) = (r.u32()?, r.u32()?);
                r.take(8)?;
                let format = r.u16()?;
                let value = r.wide()?;
                let _ = write!(
                    self.out,
                    "<inputCells{}{}",
                    attr("r", range_of([row, row, col, col])),
                    attr("val", escape_excel(&value, &[]))
                );
                if format != 0 {
                    self.out += &attr("numFmtId", format);
                }
                self.out += "/>";
            }
            _ => {}
        }
        Some(())
    }

    /// `<scenarios>`, or nothing without one.
    pub(super) fn xml(mut self) -> String {
        self.end();
        if !self.out.contains("<scenario ") {
            return String::new();
        }
        self.out + "</scenarios>"
    }
}

/// The functions that consolidate, by number.
pub(super) const FUNCTIONS: [&str; 11] = [
    "average",
    "countNums",
    "count",
    "max",
    "min",
    "product",
    "stdDev",
    "stdDevp",
    "sum",
    "var",
    "varp",
];
/// The settings of a consolidation, by their bits.
pub(super) const CONSOLIDATING: [&str; 3] = ["leftLabels", "topLabels", "link"];

/// What a sheet remembers of Consolidate while its records are read.
#[derive(Default)]
pub(super) struct Consolidation {
    settings: Option<String>,
    sources: Vec<String>,
    /// Something of it could not be read.
    pub broken: bool,
}

impl Consolidation {
    pub(super) fn record(&mut self, kind: u16, r: &mut Bytes) {
        self.broken |= self.read(kind, r).is_none();
    }

    fn read(&mut self, kind: u16, r: &mut Bytes) -> Option<()> {
        match kind {
            495 => {
                let function = FUNCTIONS.get(usize::from(r.u8()?))?;
                let flags = r.u8()?;
                let mut out = String::new();
                if *function != "sum" {
                    out += &attr("function", function);
                }
                for (bit, name) in CONSOLIDATING.into_iter().enumerate() {
                    out += &flag(name, flags >> bit & 1 != 0);
                }
                self.settings = Some(out);
            }
            499 => {
                let (named, builtin) = (r.u8()? != 0, r.u8()? != 0);
                let range = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
                let (name, sheet) = (r.wide()?, r.wide()?);
                let mut out = String::from("<dataRef");
                if named {
                    let prefix = if builtin { "_xlnm." } else { "" };
                    let name = escape_excel(&name, &[]);
                    out += &attr("name", format!("{prefix}{name}"));
                } else {
                    out += &attr("ref", range_of(range));
                }
                if !sheet.is_empty() {
                    out += &attr("sheet", escape_excel(&sheet, &[]));
                }
                // The workbook it is in, which Excel says of its own, too.
                if let Some(id) = r.wide_or_none()?.filter(|id| !id.is_empty()) {
                    out += &attr("r:id", escape_excel(&id, &[]));
                }
                self.sources.push(out + "/>");
            }
            _ => {}
        }
        Some(())
    }

    /// `<dataConsolidate>`, or nothing without one.
    pub(in crate::binary) fn xml(self) -> String {
        let Some(settings) = self.settings else {
            return String::new();
        };
        let count = self.sources.len();
        let sources = self.sources.concat();
        if count == 0 {
            return format!("<dataConsolidate{settings}/>");
        }
        format!(
            r#"<dataConsolidate{settings}><dataRefs count="{count}">{sources}</dataRefs></dataConsolidate>"#
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{numbers, text};
    use super::*;

    /// Excel says of a scenario that never had a comment that there is
    /// none, which is not the empty one.
    #[test]
    fn a_scenario_without_a_comment_is_read() {
        let mut scenarios = Scenarios::default();
        let head = [vec![0; 4], numbers(&[u32::MAX])].concat();
        let none = numbers(&[u32::MAX]);
        let named = [
            vec![1, 0],
            numbers(&[1, 0]),
            text("Date"),
            none.clone(),
            none,
        ]
        .concat();
        let cell = [vec![0; 18], text("5")].concat();
        for (kind, data) in [(500, &head), (502, &named), (504, &cell)] {
            scenarios.record(kind, &mut Bytes(data));
        }
        assert!(!scenarios.broken);
        assert_eq!(
            scenarios.xml(),
            r#"<scenarios current="0" show="0"><scenario name="Date" locked="1" count="1"><inputCells r="A1" val="5"/></scenario></scenarios>"#
        );
    }
}
