//! An AutoFilter and its conditions, on a sheet or a table.

use std::fmt::Write;

use super::formula::number;
use super::model::{attr, flag, text_value};
use super::reader::Bytes;
use super::source::whole;
use super::xml::Node;

/// The filter as its records come, .xlsb's numbers.
pub(super) struct Filter {
    out: String,
    /// The ends of the elements begun, the innermost last. A record left
    /// out for being cut short begins none, and its end is then left out
    /// too.
    open: Vec<&'static str>,
    /// The column is filtered by an icon of Excel 2010.
    newer: bool,
}

const COLUMN: &str = "</filterColumn>";
const VALUES: &str = "</filters>";
const CUSTOM: &str = "</customFilters>";

/// The names of the filters by what the values are to the rest or to
/// today; the third has the number 8.
pub(super) const DYNAMIC: [&str; 34] = [
    "aboveAverage",
    "belowAverage",
    "tomorrow",
    "today",
    "yesterday",
    "nextWeek",
    "thisWeek",
    "lastWeek",
    "nextMonth",
    "thisMonth",
    "lastMonth",
    "nextQuarter",
    "thisQuarter",
    "lastQuarter",
    "nextYear",
    "thisYear",
    "lastYear",
    "yearToDate",
    "Q1",
    "Q2",
    "Q3",
    "Q4",
    "M1",
    "M2",
    "M3",
    "M4",
    "M5",
    "M6",
    "M7",
    "M8",
    "M9",
    "M10",
    "M11",
    "M12",
];

impl Filter {
    pub(super) fn new(range: String) -> Self {
        Self {
            out: format!(r#"<autoFilter ref="{range}">"#),
            open: Vec::new(),
            newer: false,
        }
    }

    /// Ends the element whose end is `end`, and any begun in it.
    fn end(&mut self, end: &'static str) {
        if let Some(at) = self.open.iter().rposition(|e| *e == end) {
            for end in self.open.split_off(at).into_iter().rev() {
                self.out += end;
            }
        }
    }

    pub(super) fn record(&mut self, kind: u16, mut r: Bytes) {
        match kind {
            // One begins where the last was to end.
            163 | 164 => self.end(COLUMN),
            166 | 5082 => self.end(VALUES),
            173 => self.end(CUSTOM),
            _ => {}
        }
        match kind {
            163 | 164 => self.newer = false,
            // What programs that do not know the icons filter by.
            172 | 174 if self.newer => return,
            _ => {}
        }
        let start = self.out.len();
        if self.read(kind, &mut r).is_none() {
            // A record cut short is left out whole.
            self.out.truncate(start);
        }
    }

    fn read(&mut self, kind: u16, r: &mut Bytes) -> Option<()> {
        let out = &mut self.out;
        match kind {
            163 => {
                let col = r.u32()?;
                let flags = r.u16()?;
                let _ = write!(out, r#"<filterColumn colId="{col}""#);
                *out += &flag("hiddenButton", flags & 1 != 0);
                out.push('>');
                self.open.push(COLUMN);
            }
            165 => {
                let blank = r.u32()? != 0;
                *out += "<filters";
                *out += &flag("blank", blank);
                out.push('>');
                self.open.push(VALUES);
            }
            167 if self.open.last() == Some(&VALUES) => {
                let _ = write!(out, r#"<filter val="{}"/>"#, text_value(&r.wide()?));
            }
            168 => {
                let look = r.u32()?;
                let cell = r.u32()? != 0;
                *out += "<colorFilter";
                *out += &attr("dxfId", look);
                if !cell {
                    *out += &attr("cellColor", 0);
                }
                *out += "/>";
            }
            169 => {
                // A filter for no icon names no set; .xlsx has one all the
                // same.
                let set = super::model::icon_set_name(r.u32()?).unwrap_or("3Arrows");
                let icon = r.u32()?;
                *out += "<iconFilter";
                *out += &attr("iconSet", set);
                if icon != u32::MAX {
                    *out += &attr("iconId", icon);
                }
                *out += "/>";
            }
            // An icon of Excel 2010.
            1181 => {
                let set = super::model::icon_set_name(r.u32()?)?;
                let icon = r.u32()?;
                let _ = write!(
                    out,
                    r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><mc:Choice Requires="x14"><x14:iconFilter iconSet="{set}" iconId="{icon}"/></mc:Choice></mc:AlternateContent>"#
                );
                self.newer = true;
            }
            170 => {
                let flags = r.u8()?;
                let (count, value) = (r.f64()?, r.f64()?);
                *out += "<top10";
                if flags & 1 == 0 {
                    *out += &attr("top", 0);
                }
                *out += &flag("percent", flags & 2 != 0);
                *out += &attr("val", number(count));
                if flags & 4 != 0 || value != 0. {
                    *out += &attr("filterVal", number(value));
                }
                *out += "/>";
            }
            171 => {
                let kind = r.u32()? as usize;
                let name = DYNAMIC.get(if kind < 8 {
                    kind.checked_sub(1)?
                } else {
                    kind - 6
                })?;
                r.u8()?;
                let (value, max) = (r.f64()?, r.f64()?);
                *out += "<dynamicFilter";
                *out += &attr("type", name);
                if value != 0. {
                    *out += &attr("val", number(value));
                }
                if max != 0. {
                    *out += &attr("maxVal", number(max));
                }
                *out += "/>";
            }
            172 => {
                let and = r.u32()? != 0;
                *out += "<customFilters";
                *out += &flag("and", and);
                out.push('>');
                self.open.push(CUSTOM);
            }
            174 => {
                let (kind, sign) = (r.u8()?, r.u8()?);
                let mut value = Bytes(r.take(8)?);
                let text = match kind {
                    4 => number(value.f64()?),
                    6 => r.wide()?,
                    8 => {
                        if value.u8()? == 0 {
                            "FALSE".into()
                        } else {
                            "TRUE".into()
                        }
                    }
                    // Blank cells, or with "not equal" the others.
                    _ => " ".into(),
                };
                out.push_str("<customFilter");
                if let Some(operator) = operator(sign) {
                    *out += &attr("operator", operator);
                }
                let _ = write!(out, r#" val="{}"/>"#, text_value(&text));
            }
            // The same beside others only a newer Excel filters by, after
            // the header such records have: a text or empty cells, a date.
            5081 => {
                *out += "<filters>";
                self.open.push(VALUES);
            }
            5083 if self.open.last() == Some(&VALUES) => {
                r.take(4)?;
                let empty = r.u8()? & 2 != 0;
                r.take(4)?;
                let text = r.wide_or_none()?;
                *out += &match text {
                    _ if empty => r#"<filter blank="1"/>"#.to_owned(),
                    text => format!(r#"<filter val="{}"/>"#, text_value(&text?)),
                };
            }
            5094 if self.open.last() == Some(&VALUES) => {
                r.take(4)?;
                return self.read(175, r);
            }
            175 => {
                let year = r.u16()?;
                let month = r.u16()?;
                let day = r.u32()?;
                let (hour, minute, second) = (r.u16()?, r.u16()?, r.u16()?);
                // Before the last come six bytes of nothing, which files
                // zcel once wrote do not have.
                if r.0.len() > 4 {
                    r.take(6)?;
                }
                let grouping = r.u32()? as usize;
                let parts = [
                    ("year", u32::from(year)),
                    ("month", month.into()),
                    ("day", day),
                    ("hour", hour.into()),
                    ("minute", minute.into()),
                    ("second", second.into()),
                ];
                *out += "<dateGroupItem";
                for (name, value) in parts.iter().take(grouping + 1) {
                    *out += &attr(name, value);
                }
                *out += &attr("dateTimeGrouping", parts.get(grouping)?.0);
                *out += "/>";
            }
            _ => {}
        }
        Some(())
    }

    /// Adds the sorting the filter remembers, which comes last in it.
    pub(super) fn sorted(&mut self, sorting: &str) {
        for end in self.open.drain(..).rev() {
            self.out += end;
        }
        self.out += sorting;
    }

    pub(super) fn xml(mut self) -> String {
        for end in self.open.iter().rev() {
            self.out += end;
        }
        self.out + "</autoFilter>"
    }
}

/// A `<dateGroupItem>` as both formats have it. Without the six bytes
/// Excel leaves unused it does not open the workbook.
pub(super) fn date_group(node: &Node) -> Vec<u8> {
    let of = |name: &str| whole::<u16>(node, name);
    let mut data = Vec::new();
    data.extend(of("year").unwrap_or(0).to_le_bytes());
    // Excel names the first month and day where the year is all.
    data.extend(of("month").unwrap_or(1).to_le_bytes());
    data.extend(u32::from(of("day").unwrap_or(1)).to_le_bytes());
    for name in ["hour", "minute", "second"] {
        data.extend(of(name).unwrap_or(0).to_le_bytes());
    }
    data.extend([0; 6]);
    let grouping = node.get("dateTimeGrouping").unwrap_or("year");
    let kinds = ["year", "month", "day", "hour", "minute", "second"];
    let kind = kinds.iter().position(|k| *k == grouping);
    data.extend((kind.unwrap_or(0) as u32).to_le_bytes());
    data
}

/// The comparison of a custom filter, by its number in both formats;
/// `None` for the one a filter has anyway.
pub(super) fn operator(sign: u8) -> Option<&'static str> {
    match sign {
        1 => Some("lessThan"),
        3 => Some("lessThanOrEqual"),
        4 => Some("greaterThan"),
        5 => Some("notEqual"),
        6 => Some("greaterThanOrEqual"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_record_cut_short_would_begin_is_not_ended() {
        let mut filter = Filter::new("A1:B9".into());
        for (kind, data) in [
            // A column cut short and its end; then a whole one, whose list
            // of values and which itself are never ended.
            (163, &[0; 2][..]),
            (164, &[]),
            (166, &[]),
            (163, &[1, 0, 0, 0, 0, 0]),
            (165, &[0; 4]),
            (167, &[1, 0, 0, 0, b'a', 0]),
        ] {
            filter.record(kind, Bytes(data));
        }
        filter.sorted("<sortState/>");
        assert_eq!(
            filter.xml(),
            r#"<autoFilter ref="A1:B9"><filterColumn colId="1"><filters><filter val="a"/></filters></filterColumn><sortState/></autoFilter>"#
        );
    }

    /// Excel writes a filter that lists dates in the records of a newer
    /// one, here as it wrote them for empty cells, a text and a month.
    #[test]
    fn dates_listed_by_a_newer_excel_are_read() {
        let mut filter = Filter::new("A1:A7".into());
        let mut text = vec![0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 5, 0, 0, 0];
        text.extend("apple".encode_utf16().flat_map(u16::to_le_bytes));
        let records: [(u16, &[u8]); 7] = [
            (163, &[0; 6]),
            (5081, &[0; 12]),
            (
                5083,
                &[
                    0, 0, 0, 0, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                ],
            ),
            (5083, &text),
            (
                5094,
                &[
                    0, 0, 0, 0, 0xE8, 7, 3, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 1,
                    0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF,
                ],
            ),
            (5082, &[]),
            (164, &[]),
        ];
        for (kind, data) in records {
            filter.record(kind, Bytes(data));
        }
        assert_eq!(
            filter.xml(),
            r#"<autoFilter ref="A1:A7"><filterColumn colId="0"><filters><filter blank="1"/><filter val="apple"/><dateGroupItem year="2024" month="3" dateTimeGrouping="month"/></filters></filterColumn></autoFilter>"#
        );
    }
}
