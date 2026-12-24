//! An AutoFilter and its conditions, on a sheet or a table.

use std::fmt::Write;

use super::formula::number;
use super::model::{attr, flag, text_value};
use super::reader::Bytes;

/// The filter as its records come, .xlsb's numbers.
pub(super) struct Filter {
    out: String,
    /// The open list of values has its tag closed.
    listed: bool,
}

/// The names of the filters by what the values are to the rest or to
/// today; the third has the number 8.
const DYNAMIC: [&str; 34] = [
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
            listed: false,
        }
    }

    pub(super) fn record(&mut self, kind: u16, mut r: Bytes) {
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
            }
            164 => *out += "</filterColumn>",
            165 => {
                let blank = r.u32()? != 0;
                *out += "<filters";
                *out += &flag("blank", blank);
                out.push('>');
                self.listed = true;
            }
            166 => {
                *out += "</filters>";
                self.listed = false;
            }
            167 if self.listed => {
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
            }
            173 => *out += "</customFilters>",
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
            175 => {
                let year = r.u16()?;
                let month = r.u16()?;
                let day = r.u32()?;
                let (hour, minute, second) = (r.u16()?, r.u16()?, r.u16()?);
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

    pub(super) fn xml(self) -> String {
        self.out + "</autoFilter>"
    }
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
