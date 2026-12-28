//! PivotTables and their caches as .xlsb has them ([MS-XLSB] 2.1.7.38 to
//! 40), written as the XML .xlsx has. What `write/pivots.rs` needs for the
//! way back, the places of the flags and the names of the kinds, is here
//! too.
//!
//! A table is read whole or not at all: Excel repairs a file whose table
//! and cache do not agree, so a record that is not known here leaves out
//! what it belongs to.

use std::collections::HashSet;
use std::fmt::Write;

use super::super::filters::Filter;
use super::super::formula::{Formula, Refs, decode, error_name, number};
use super::super::model::{DECLARATION, MAIN, attr, flag};
use super::super::reader::Bytes;
use super::{Records, range_of, read_range, sized};
use crate::package::pivots::cache_date_text;
use crate::rich::escape_excel;

/// A setting that is on or off, and its place among the flags.
#[derive(Debug, Clone, Copy)]
pub(in crate::binary) struct Bit {
    pub at: u32,
    pub name: &'static str,
    /// What it is when an .xlsx file does not say.
    pub usual: bool,
    /// The flag says that it is off.
    pub opposite: bool,
}

pub(in crate::binary) const fn on(at: u32, name: &'static str) -> Bit {
    Bit {
        at,
        name,
        usual: true,
        opposite: false,
    }
}

pub(in crate::binary) const fn off(at: u32, name: &'static str) -> Bit {
    Bit {
        usual: false,
        ..on(at, name)
    }
}

/// One that is on, whose flag says that it is off.
pub(in crate::binary) const fn not(at: u32, name: &'static str) -> Bit {
    Bit {
        opposite: true,
        ..on(at, name)
    }
}

/// The settings `flags` have that are not the usual ones.
pub(in crate::binary) fn said(bits: &[Bit], flags: u128) -> String {
    bits.iter()
        .map(|bit| (bit, (flags >> bit.at & 1 != 0) != bit.opposite))
        .filter(|(bit, set)| *set != bit.usual)
        .map(|(bit, set)| attr(bit.name, u8::from(set)))
        .collect()
}

/// The settings of a table, from its second byte on.
pub(in crate::binary) const VIEW: &[Bit] = &[
    on(0, "showItems"),
    off(1, "editData"),
    off(2, "disableFieldList"),
    not(4, "showCalcMbrs"),
    not(5, "visualTotals"),
    on(6, "showMultipleLabel"),
    not(8, "showDataDropDown"),
    not(12, "showDrill"),
    off(13, "printDrill"),
    on(14, "showMemberPropertyTips"),
    not(15, "showDataTips"),
    not(23, "showHeaders"),
    not(24, "showDropZones"),
    off(25, "asteriskTotals"),
    off(26, "showEmptyRow"),
    off(27, "showEmptyCol"),
    on(28, "enableWizard"),
    on(29, "enableDrill"),
    on(30, "enableFieldProperties"),
    on(31, "preserveFormatting"),
    off(32, "useAutoFormatting"),
    off(33, "showError"),
    on(34, "showMissing"),
    off(35, "pageOverThenDown"),
    off(36, "subtotalHiddenItems"),
    on(37, "rowGrandTotals"),
    on(38, "colGrandTotals"),
    off(39, "fieldPrintTitles"),
    off(41, "itemPrintTitles"),
    off(42, "mergeItem"),
    off(48, "applyNumberFormats"),
    off(49, "applyFontFormats"),
    off(50, "applyAlignmentFormats"),
    off(51, "applyBorderFormats"),
    off(52, "applyPatternFormats"),
    off(53, "applyWidthHeightFormats"),
    on(56, "compact"),
    off(57, "outline"),
    off(58, "outlineData"),
    on(59, "compactData"),
    Bit {
        opposite: true,
        ..off(60, "gridDropZones")
    },
    off(61, "published"),
    not(64, "immersive"),
    not(65, "multipleFieldFilters"),
    off(68, "fieldListSortAscending"),
    not(70, "customListSort"),
];

/// How far a compact table's labels are indented, among the same flags.
pub(in crate::binary) const INDENT: u32 = 16;

/// The texts of a table in their order: each one's name and the flag that
/// says it is there, or for some that it is not.
pub(in crate::binary) const VIEW_TEXTS: &[(&str, u32, bool)] = &[
    ("dataCaption", 43, true),
    ("grandTotalCaption", 44, true),
    ("errorCaption", 62, false),
    ("missingCaption", 63, false),
    ("pageStyle", 45, true),
    ("pivotTableStyle", 46, true),
    ("vacatedStyle", 47, true),
    ("tag", 54, true),
    ("colHeaderCaption", 67, true),
    ("rowHeaderCaption", 66, true),
];

/// Where the parts of a table begin: the row with the first heading, and
/// the first row and column with values, each counted from this end of the
/// table's range.
pub(in crate::binary) const LOCATION: &[(&str, usize)] = &[
    ("firstHeaderRow", 0),
    ("firstDataRow", 0),
    ("firstDataCol", 2),
];

/// The settings of a field: the three bytes after its axis.
pub(in crate::binary) const FIELD_LOOK: &[Bit] = &[
    off(1, "sumSubtotal"),
    off(2, "countASubtotal"),
    off(3, "avgSubtotal"),
    off(4, "maxSubtotal"),
    off(5, "minSubtotal"),
    off(6, "productSubtotal"),
    off(7, "countSubtotal"),
    off(8, "stdDevSubtotal"),
    off(9, "stdDevPSubtotal"),
    off(10, "varSubtotal"),
    off(11, "varPSubtotal"),
    not(17, "showDropDowns"),
    on(20, "compact"),
];

/// Its subtotals by another function than the usual one.
pub(in crate::binary) const OWN_SUBTOTALS: u32 = 0xFFE;

/// The flags of a field that only a table of a data model has.
const FIELD_OF_MODELS: u32 = 1 << 16 | 1 << 18 | 1 << 19 | 1 << 23;

/// Its other settings.
pub(in crate::binary) const FIELD: &[Bit] = &[
    on(0, "dragToRow"),
    on(1, "dragToCol"),
    on(2, "dragToPage"),
    on(3, "dragOff"),
    on(4, "dragToData"),
    on(5, "showAll"),
    on(6, "outline"),
    off(7, "insertBlankRow"),
    on(8, "subtotalTop"),
    off(9, "serverField"),
    off(11, "insertPageBreak"),
    off(14, "autoShow"),
    on(15, "topAutoShow"),
    off(16, "hideNewItems"),
    off(17, "measureFilter"),
    Bit {
        opposite: true,
        ..off(18, "includeNewItemsInFilter")
    },
    off(19, "multipleItemSelectionAllowed"),
];

/// The flags of a field that say it is sorted, and that it is upwards.
pub(in crate::binary) const SORTED: [u32; 2] = [12, 13];

pub(in crate::binary) const ITEM: &[Bit] = &[off(0, "h"), not(1, "sd"), off(2, "f"), off(3, "m")];

pub(in crate::binary) const AREA: &[Bit] = &[
    on(0, "dataOnly"),
    off(1, "labelOnly"),
    off(2, "grandRow"),
    off(3, "grandCol"),
    off(4, "cacheIndex"),
    on(5, "outline"),
    off(7, "collapsedLevelsAreSubtotals"),
];

/// The functions a rule's field is asked for, from the second flag on.
pub(in crate::binary) const RULE_SUBTOTALS: &[Bit] = &[
    off(1, "defaultSubtotal"),
    off(2, "sumSubtotal"),
    off(3, "countASubtotal"),
    off(4, "avgSubtotal"),
    off(5, "maxSubtotal"),
    off(6, "minSubtotal"),
    off(7, "productSubtotal"),
    off(8, "countSubtotal"),
    off(9, "stdDevSubtotal"),
    off(10, "stdDevPSubtotal"),
    off(11, "varSubtotal"),
    off(12, "varPSubtotal"),
];

pub(in crate::binary) const STYLE: &[Bit] = &[
    off(1, "showLastColumn"),
    off(2, "showRowStripes"),
    off(3, "showColStripes"),
    off(4, "showRowHeaders"),
    off(5, "showColHeaders"),
];

pub(in crate::binary) const CACHE: &[Bit] = &[
    on(0, "saveData"),
    off(1, "invalid"),
    off(2, "refreshOnLoad"),
    off(3, "optimizeMemory"),
    on(4, "enableRefresh"),
    off(5, "backgroundQuery"),
    off(6, "upgradeOnRefresh"),
];

pub(in crate::binary) const CACHE_FIELD: &[Bit] = &[
    off(0, "serverField"),
    not(1, "uniqueList"),
    on(2, "databaseField"),
];

/// What the values of a cache's field are.
pub(in crate::binary) const SHARED: &[Bit] = &[
    on(0, "containsSemiMixedTypes"),
    on(1, "containsNonDate"),
    off(2, "containsDate"),
    on(3, "containsString"),
    off(4, "containsBlank"),
    off(5, "containsMixedTypes"),
    off(6, "containsNumber"),
    off(7, "containsInteger"),
    off(9, "longText"),
];

/// The same flags by what they are asked for here.
pub(in crate::binary) const DATES: u16 = 1 << 2;
pub(in crate::binary) const TEXTS: u16 = 1 << 3;
pub(in crate::binary) const NUMBERS: u16 = 1 << 6;
pub(in crate::binary) const BOUNDS: u16 = 1 << 8;

/// What a line, an item or a total is, by its number.
pub(in crate::binary) const ITEM_TYPES: [&str; 15] = [
    "data", "default", "sum", "countA", "avg", "max", "min", "product", "count", "stdDev",
    "stdDevP", "var", "varP", "grand", "blank",
];

/// How values are summed.
pub(in crate::binary) const FUNCTIONS: [&str; 11] = [
    "sum",
    "count",
    "average",
    "max",
    "min",
    "product",
    "countNums",
    "stdDev",
    "stdDevp",
    "var",
    "varp",
];

/// How they are shown; those from the tenth on Excel 2010 added.
pub(in crate::binary) const SHOWN: [&str; 15] = [
    "normal",
    "difference",
    "percent",
    "percentDiff",
    "runTotal",
    "percentOfRow",
    "percentOfCol",
    "percentOfTotal",
    "index",
    "percentOfParentRow",
    "percentOfParentCol",
    "percentOfParent",
    "percentOfRunningTotal",
    "rankAscending",
    "rankDescending",
];

pub(in crate::binary) const AREA_TYPES: [&str; 7] = [
    "none", "normal", "data", "all", "origin", "button", "topRight",
];

/// The axes, by the bit each has.
pub(in crate::binary) const AXES: [&str; 4] = ["axisRow", "axisCol", "axisPage", "axisValues"];

pub(in crate::binary) const SCOPES: [&str; 3] = ["selection", "data", "field"];
pub(in crate::binary) const RULE_TYPES: [&str; 4] = ["none", "all", "row", "column"];

pub(in crate::binary) const GROUPS: [&str; 8] = [
    "range", "seconds", "minutes", "hours", "days", "months", "quarters", "years",
];

/// The kinds of filters, from number 1.
pub(in crate::binary) const FILTERS: [&str; 65] = [
    "count",
    "percent",
    "sum",
    "captionEqual",
    "captionNotEqual",
    "captionBeginsWith",
    "captionNotBeginsWith",
    "captionEndsWith",
    "captionNotEndsWith",
    "captionContains",
    "captionNotContains",
    "captionGreaterThan",
    "captionGreaterThanOrEqual",
    "captionLessThan",
    "captionLessThanOrEqual",
    "captionBetween",
    "captionNotBetween",
    "valueEqual",
    "valueNotEqual",
    "valueGreaterThan",
    "valueGreaterThanOrEqual",
    "valueLessThan",
    "valueLessThanOrEqual",
    "valueBetween",
    "valueNotBetween",
    "dateEqual",
    "dateOlderThan",
    "dateNewerThan",
    "dateBetween",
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
    "dateNotEqual",
    "dateOlderThanOrEqual",
    "dateNewerThanOrEqual",
    "dateNotBetween",
];

/// The item a filter above a table lets through when it is all of them.
pub(in crate::binary) const ALL_ITEMS: u32 = 0x0010_00FE;

/// How many of a field's items are shown when it does not say.
pub(in crate::binary) const USUAL_SHOWN: i32 = 10;

const X14: &str = r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main""#;
const X15: &str = r#"xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main""#;

/// The extensions known here, by what they are of.
pub(in crate::binary) const VIEW_EXT: &str = "{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}";
pub(in crate::binary) const FIELD_EXT: &str = "{2946ED86-A175-432a-8AC1-64E0C546D7DE}";
pub(in crate::binary) const DATA_EXT: &str = "{E15A36E0-9728-4e99-A89B-3F7291B0FE68}";
pub(in crate::binary) const FILTER_EXT: &str = "{0605FD5F-26C8-4aeb-8148-2DB25E43C511}";
pub(in crate::binary) const CACHE_EXT: &str = "{725AE2AE-9491-48be-B2B4-4EB974FC3084}";
pub(in crate::binary) const REFRESH_EXT: &str = "{DA1E1B2C-A1EE-400B-A0BD-712935E3C959}";

fn text_attr(name: &str, text: &str) -> String {
    attr(name, escape_excel(text, &[]))
}

/// The records that begin something, each with the one that ends it.
const PAIRS: &[(u16, u16)] = &[
    (161, 162),
    (163, 164),
    (165, 166),
    (172, 173),
    (179, 180),
    (181, 182),
    (183, 184),
    (185, 186),
    (187, 188),
    (189, 190),
    (191, 192),
    (207, 208),
    (209, 210),
    (211, 212),
    (213, 214),
    (215, 216),
    (217, 218),
    (219, 220),
    (221, 222),
    (223, 224),
    (225, 226),
    (243, 244),
    (245, 246),
    (247, 248),
    (249, 250),
    (251, 252),
    (253, 254),
    (255, 256),
    (257, 258),
    (259, 260),
    (280, 315),
    (282, 281),
    (283, 284),
    (285, 286),
    (287, 288),
    (289, 290),
    (291, 292),
    (293, 294),
    (295, 296),
    (297, 298),
    (299, 300),
    (301, 302),
    (303, 304),
    (305, 306),
    (309, 310),
    (311, 312),
    (314, 313),
    (382, 383),
    (388, 389),
    (459, 460),
    (481, 482),
    (483, 484),
    (558, 559),
    (560, 561),
    (599, 600),
    (601, 602),
    (641, 642),
];

/// Those that stand alone.
const SINGLE: &[u16] = &[
    20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 167, 170, 171, 174, 175, 513,
];

/// Those known among what newer versions of Excel added.
const NEWER: &[u16] = &[1044, 1061, 1062, 1066, 2079, 5000, 5132];

/// Those among it that say nothing a workbook would miss: ends, and what
/// Excel notes for itself about when it last read the source.
const NOTHING: &[u16] = &[1063, 1067, 5001, 5111, 5112, 5114, 5153];

/// A record with those between it and its end.
pub(in crate::binary) struct Record<'a> {
    pub kind: u16,
    pub data: Bytes<'a>,
    pub inner: Vec<Record<'a>>,
}

impl<'a> Record<'a> {
    pub(in crate::binary) fn all(&self, kind: u16) -> impl Iterator<Item = &Record<'a>> {
        self.inner.iter().filter(move |r| r.kind == kind)
    }

    pub(in crate::binary) fn child(&self, kind: u16) -> Option<&Record<'a>> {
        self.inner.iter().find(|r| r.kind == kind)
    }
}

/// Most records inside one another; Excel's are eight deep. What reads
/// them goes down into each.
const MAX_DEPTH: usize = 32;

/// The record `first` a part consists of, and whether there is something
/// newer in it that is not known; `None` when that is so of its own.
pub(in crate::binary) fn tree(part: &[u8], first: u16) -> Option<(Record<'_>, bool)> {
    let mut records = Records(part);
    let mut open: Vec<(Record, u16)> = Vec::new();
    let mut whole: Option<Record> = None;
    let mut unknown = false;
    let (mut newer, mut passed) = (0_usize, 0_usize);
    for (kind, data) in records.by_ref() {
        match kind {
            35 => newer += 1,
            36 => newer = newer.saturating_sub(1),
            37 => passed += 1,
            38 => passed = passed.saturating_sub(1),
            _ => {}
        }
        if passed > 0 || (35..=38).contains(&kind) {
            continue;
        }
        let record = Record {
            kind,
            data,
            inner: Vec::new(),
        };
        let done = if newer > 0 {
            if !NEWER.contains(&kind) {
                unknown |= !NOTHING.contains(&kind);
                continue;
            }
            record
        } else if open.last().is_some_and(|(_, end)| *end == kind) {
            open.pop()?.0
        } else if let Some((_, end)) = PAIRS.iter().find(|(begin, _)| *begin == kind) {
            if open.len() == MAX_DEPTH {
                return None;
            }
            open.push((record, *end));
            continue;
        } else if SINGLE.contains(&kind) {
            record
        } else {
            return None;
        };
        match open.last_mut() {
            Some((outer, _)) => outer.inner.push(done),
            None if whole.is_none() && done.kind == first => whole = Some(done),
            None => return None,
        }
    }
    let whole = whole.filter(|_| records.0.is_empty() && open.is_empty())?;
    Some((whole, unknown))
}

/// A list as an element, unless there is nothing in it.
fn list(name: &str, items: &[String]) -> String {
    if items.is_empty() {
        return String::new();
    }
    format!(
        r#"<{name} count="{}">{}</{name}>"#,
        items.len(),
        items.concat()
    )
}

fn extensions(all: &str) -> String {
    if all.is_empty() {
        String::new()
    } else {
        format!("<extLst>{all}</extLst>")
    }
}

/// A PivotTable part.
pub(in crate::binary) struct Table {
    pub xml: String,
    /// It has settings from newer versions of Excel that are not read.
    pub unknown: bool,
}

pub(in crate::binary) fn table(part: &[u8]) -> Option<Table> {
    let (view, mut unknown) = tree(part, 280)?;
    let mut attributes = view_attributes(view.data)?;
    // In the order .xlsx has them.
    let mut out: [String; 12] = Default::default();
    let mut newer = String::new();
    for record in &view.inner {
        let mut r = record.data;
        let (place, text) = match record.kind {
            314 => {
                let range = read_range(&mut r)?;
                let mut text = attr("ref", range_of(range));
                // Counted from the table's own, and here from the sheet's.
                for (name, from) in LOCATION {
                    text += &attr(name, r.u32()?.saturating_sub(range[*from]));
                }
                for name in ["rowPageCount", "colPageCount"] {
                    let count = r.u32()?;
                    if count != 0 {
                        text += &attr(name, count);
                    }
                }
                (0, format!("<location{text}/>"))
            }
            287 => (1, list("pivotFields", &each(record, 285, field)?)),
            309 => (2, list("rowFields", &fields_of(r)?)),
            299 => (3, list("rowItems", &each(record, 297, line)?)),
            311 => (4, list("colFields", &fields_of(r)?)),
            301 => (5, list("colItems", &each(record, 297, line)?)),
            291 => (6, list("pageFields", &each(record, 289, page)?)),
            295 => (7, list("dataFields", &each(record, 293, data_field)?)),
            305 => (8, list("formats", &each(record, 303, format)?)),
            560 => (
                9,
                list("conditionalFormats", &each(record, 558, conditional)?),
            ),
            483 => (10, list("chartFormats", &each(record, 481, chart_format)?)),
            513 => {
                let flags = r.u16()?;
                let mut text = String::new();
                if let Some(name) = r.wide_or_none()? {
                    text += &text_attr("name", &name);
                }
                for bit in STYLE {
                    text += &attr(bit.name, flags >> bit.at & 1);
                }
                out[11].insert_str(0, &format!("<pivotTableStyleInfo{text}/>"));
                continue;
            }
            599 => (11, list("filters", &each(record, 601, filter)?)),
            1062 => {
                newer = view_extension(r)?;
                continue;
            }
            5000 => {
                // How the fields still to come are laid out.
                unknown |= r.0 != [1, 1, 0];
                continue;
            }
            _ => return None,
        };
        out[place] += &text;
    }
    attributes += ">";
    Some(Table {
        xml: format!(
            "{DECLARATION}<pivotTableDefinition {MAIN}{attributes}{}{}</pivotTableDefinition>",
            out.concat(),
            extensions(&newer)
        ),
        unknown,
    })
}

/// What `read` makes of the records of the kind `kind` in `record`, which
/// has no others.
fn each(record: &Record, kind: u16, read: fn(&Record) -> Option<String>) -> Option<Vec<String>> {
    record
        .inner
        .iter()
        .map(|r| (r.kind == kind).then(|| read(r)).flatten())
        .collect()
}

fn view_attributes(mut r: Bytes) -> Option<String> {
    let created = r.u8()?;
    let mut flags = [0; 16];
    flags[..11].copy_from_slice(r.take(11)?);
    let flags = u128::from_le_bytes(flags);
    let (axis, wrap, updated, least) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
    let position = r.i32()?;
    let auto_format = r.u16()?;
    r.u16()?;
    let (chart_format, cache) = (r.u32()?, r.u32()?);
    let mut out = text_attr("name", &r.wide()?);
    out += &attr("cacheId", cache);
    out += &flag("dataOnRows", axis == 1);
    if position >= 0 {
        out += &attr("dataPosition", position);
    }
    for (name, value) in [
        ("createdVersion", u32::from(created)),
        ("updatedVersion", updated.into()),
        ("minRefreshableVersion", least.into()),
        ("pageWrap", wrap.into()),
        ("chartFormat", chart_format),
    ] {
        if value != 0 {
            out += &attr(name, value);
        }
    }
    out += &attr("autoFormatId", auto_format);
    out += &attr("indent", flags >> INDENT & 0x7F);
    out += &said(VIEW, flags);
    for (name, bit, there) in VIEW_TEXTS {
        if (flags >> bit & 1 != 0) == *there {
            out += &text_attr(name, &r.wide()?);
        } else if *name == "dataCaption" {
            // It is asked for.
            out += &attr(name, "");
        }
    }
    Some(out)
}

fn view_extension(mut r: Bytes) -> Option<String> {
    r.u32()?;
    let flags = r.u32()?;
    r.take(1)?;
    let mut text = flag("fillDownLabelsDefault", flags & 1 != 0);
    text += &flag("hideValuesRow", flags & 1 << 4 == 0);
    if flags & 1 << 2 != 0 {
        return None;
    }
    for name in ["altText", "altTextSummary"] {
        if let Some(said) = r.wide_or_none()? {
            text += &text_attr(name, &said);
        }
    }
    Some(format!(
        r#"<ext uri="{VIEW_EXT}" {X14}><x14:pivotTableDefinition{text}/></ext>"#
    ))
}

fn field(record: &Record) -> Option<String> {
    let mut r = record.data;
    let axis = r.u8()?;
    let look = r.take(3)?;
    let look = u32::from_le_bytes([look[0], look[1], look[2], 0]);
    let format = r.u32()?;
    let flags = r.u32()?;
    let (shown, rank) = (r.i32()?, r.i32()?);
    if look & FIELD_OF_MODELS != 0 {
        return None;
    }
    let mut out = String::from("<pivotField");
    if look & 1 << 21 != 0 {
        out += &text_attr("name", &r.wide()?);
    }
    if let Some(at) = (0..3).find(|at| axis >> at & 1 != 0) {
        out += &attr("axis", AXES[at]);
    }
    out += &flag("dataField", axis & 8 != 0);
    if look & 1 << 22 != 0 {
        out += &text_attr("subtotalCaption", &r.wide()?);
    }
    if format != 0 {
        out += &attr("numFmtId", format);
    }
    out += &said(FIELD_LOOK, look.into());
    out += &said(FIELD, flags.into());
    if look & 1 == 0 && look & OWN_SUBTOTALS == 0 {
        out += &attr("defaultSubtotal", 0);
    }
    let [sorted, upwards] = SORTED.map(|at| flags >> at & 1 != 0);
    if sorted {
        let way = if upwards { "ascending" } else { "descending" };
        out += &attr("sortType", way);
    }
    if shown != USUAL_SHOWN {
        out += &attr("itemPageCount", u32::try_from(shown).ok()?);
    }
    if rank >= 0 {
        out += &attr("rankBy", rank);
    }
    let (mut inner, mut newer) = (String::new(), String::new());
    for record in &record.inner {
        match record.kind {
            283 => inner += &list("items", &each(record, 282, item)?),
            459 => {
                let area = only_rule(record)?;
                let _ = write!(inner, "<autoSortScope>{area}</autoSortScope>");
            }
            1061 => {
                let mut r = record.data;
                r.u32()?;
                if r.u32()? != 0 {
                    let _ = write!(
                        newer,
                        r#"<ext uri="{FIELD_EXT}" {X14}><x14:pivotField fillDownLabels="1"/></ext>"#
                    );
                }
                if r.u32()? != 0 {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let _ = write!(out, ">{inner}{}</pivotField>", extensions(&newer));
    Some(out)
}

fn item(record: &Record) -> Option<String> {
    let mut r = record.data;
    let kind = r.u8()?;
    let flags = r.u16()?;
    let place = r.i32()?;
    if flags >> 5 != 0 || !record.inner.is_empty() {
        return None;
    }
    let mut out = String::from("<item");
    if flags & 1 << 4 != 0 {
        out += &text_attr("n", &r.wide()?);
    }
    if kind != 0 {
        out += &attr("t", ITEM_TYPES.get(usize::from(kind))?);
    }
    out += &said(ITEM, flags.into());
    if place >= 0 {
        out += &attr("x", place);
    }
    Some(out + "/>")
}

/// The fields on an axis; -2 is where the values go.
fn fields_of(mut r: Bytes) -> Option<Vec<String>> {
    let count = r.u32()? as usize;
    let mut r = Bytes(r.take(count.checked_mul(4)?)?);
    let mut out = Vec::new();
    while !r.0.is_empty() {
        out.push(format!(r#"<field x="{}"/>"#, r.i32()?));
    }
    Some(out)
}

/// A row or a column of a table: its items.
fn line(record: &Record) -> Option<String> {
    let mut r = record.data;
    let repeated = r.u16()?;
    let kind = r.u8()?;
    r.u8()?;
    r.u32()?;
    let data = r.i32()?;
    let mut out = String::from("<i");
    if kind != 0 {
        out += &attr("t", ITEM_TYPES.get(usize::from(kind))?);
    }
    if repeated != 0 {
        out += &attr("r", repeated);
    }
    if data != 0 {
        out += &attr("i", u32::try_from(data).ok()?);
    }
    out += ">";
    for items in &record.inner {
        let mut r = (items.kind == 388).then_some(items.data)?;
        while !r.0.is_empty() {
            match r.i32()? {
                0 => out += "<x/>",
                place => {
                    let _ = write!(out, r#"<x v="{place}"/>"#);
                }
            }
        }
    }
    Some(out + "</i>")
}

/// A field above the table.
fn page(record: &Record) -> Option<String> {
    let mut r = record.data;
    let (field, item, hierarchy, flags) = (r.i32()?, r.u32()?, r.i32()?, r.u8()?);
    if hierarchy != -1 || flags != 0 {
        return None;
    }
    let mut out = attr("fld", field);
    if item != ALL_ITEMS {
        out += &attr("item", item);
    }
    Some(format!(r#"<pageField{out} hier="-1"/>"#))
}

fn data_field(record: &Record) -> Option<String> {
    let mut r = record.data;
    let field = r.u32()?;
    let (function, shown) = (r.u32()? as usize, r.u32()? as usize);
    let (base, item, format) = (r.i32()?, r.u32()?, r.u32()?);
    let mut out = String::from("<dataField");
    if r.u8()? != 0 {
        out += &text_attr("name", &r.wide()?);
    }
    out += &attr("fld", field);
    if function != 0 {
        out += &attr("subtotal", FUNCTIONS.get(function)?);
    }
    if shown != 0 {
        out += &attr("showDataAs", SHOWN[..9].get(shown)?);
    }
    out += &attr("baseField", base);
    out += &attr("baseItem", item);
    if format != 0 {
        out += &attr("numFmtId", format);
    }
    let mut newer = String::new();
    for record in &record.inner {
        let mut r = (record.kind == 1044).then_some(record.data)?;
        r.u32()?;
        let shown = r.u32()? as usize;
        // Of a data model's table.
        if r.i32()? != -1 || r.u8()? != 0 {
            return None;
        }
        let shown = SHOWN.get(shown).filter(|_| shown >= 9)?;
        let _ = write!(
            newer,
            r#"<ext uri="{DATA_EXT}" {X14}><x14:dataField pivotShowAs="{shown}"/></ext>"#
        );
    }
    Some(format!("{out}>{}</dataField>", extensions(&newer)))
}

/// The cells of a table a format, a sort or a formula is about.
fn rule(record: &Record) -> Option<String> {
    let mut r = record.data;
    let field = r.i32()?;
    let kind = AREA_TYPES.get(usize::from(r.u8()?))?;
    let flags = r.u8()?;
    let place = r.u16()?;
    let mut out = String::from("<pivotArea");
    if field != -1 {
        out += &attr("field", field);
    }
    if *kind != "normal" {
        out += &attr("type", kind);
    }
    out += &said(AREA, flags.into());
    if flags & 1 << 6 != 0 {
        out += &attr("offset", range_of(read_range(&mut r)?));
    }
    if let Some(at) = (0..4).find(|at| place >> at & 1 != 0) {
        out += &attr("axis", AXES[at]);
    }
    let position = place >> 4 & 0xFF;
    if position != 0xFF {
        out += &attr("fieldPosition", position);
    }
    let mut references = Vec::new();
    for filters in &record.inner {
        if filters.kind != 249 {
            return None;
        }
        references.extend(each(filters, 251, reference)?);
    }
    let references = list("references", &references);
    Some(format!("{out}>{references}</pivotArea>"))
}

fn reference(record: &Record) -> Option<String> {
    let mut r = record.data;
    let field = r.u32()?;
    r.u32()?;
    let kinds = r.u16()?;
    let selected = r.u8()?;
    if kinds >> 13 != 0 || selected & !1 != 0 {
        return None;
    }
    let mut out = String::from("<reference");
    out += &attr("field", field);
    let items = each(record, 382, |item| {
        let mut r = item.data;
        Some(format!(r#"<x v="{}"/>"#, r.u32()?))
    })?;
    out += &attr("count", items.len());
    if selected == 0 {
        out += &attr("selected", 0);
    }
    out += &said(RULE_SUBTOTALS, kinds.into());
    Some(format!("{out}>{}</reference>", items.concat()))
}

/// The only rule in `record`.
fn only_rule(record: &Record) -> Option<String> {
    let area = record.child(247).filter(|_| record.inner.len() == 1)?;
    rule(area)
}

fn format(record: &Record) -> Option<String> {
    let mut r = record.data;
    let mut out = String::from("<format");
    if r.u16()? == 0 {
        out += &attr("action", "blank");
    }
    let look = r.u32()?;
    if look != u32::MAX {
        out += &attr("dxfId", look);
    }
    Some(format!("{out}>{}</format>", only_rule(record)?))
}

fn conditional(record: &Record) -> Option<String> {
    let mut r = record.data;
    let (scope, kind, priority) = (r.u32()? as usize, r.u32()? as usize, r.u32()?);
    let mut out = String::from("<conditionalFormat");
    if scope != 0 {
        out += &attr("scope", SCOPES.get(scope)?);
    }
    if kind != 0 {
        out += &attr("type", RULE_TYPES.get(kind)?);
    }
    out += &attr("priority", priority);
    let areas = record.child(641).filter(|_| record.inner.len() == 1)?;
    let areas = list("pivotAreas", &each(areas, 247, rule)?);
    Some(format!("{out}>{areas}</conditionalFormat>"))
}

fn chart_format(record: &Record) -> Option<String> {
    let mut r = record.data;
    let mut out = String::from("<chartFormat");
    out += &attr("chart", r.u32()?);
    out += &attr("format", r.u32()?);
    out += &flag("series", r.u32()? != 0);
    Some(format!("{out}>{}</chartFormat>", only_rule(record)?))
}

fn filter(record: &Record) -> Option<String> {
    let mut r = record.data;
    let (field, property) = (r.u32()?, r.i32()?);
    let kind = (r.u32()? as usize).checked_sub(1)?;
    r.u32()?;
    let (id, measure, hierarchy) = (r.u32()?, r.i32()?, r.i32()?);
    if property != -1 || hierarchy != -1 {
        return None;
    }
    let mut out = String::from("<filter");
    out += &attr("fld", field);
    out += &attr("type", FILTERS.get(kind)?);
    out += r#" evalOrder="-1""#;
    out += &attr("id", id);
    if measure >= 0 {
        out += &attr("iMeasureFld", measure);
    }
    let there = r.u16()?;
    for (at, name) in ["name", "description", "stringValue1", "stringValue2"]
        .iter()
        .enumerate()
    {
        if there >> at & 1 != 0 {
            out += &text_attr(name, &r.wide()?);
        }
    }
    out += ">";
    let mut newer = String::new();
    for record in &record.inner {
        match record.kind {
            161 => {
                let mut r = record.data;
                let mut filter = Filter::new(range_of(read_range(&mut r)?));
                conditions(record, &mut filter);
                out += &filter.xml();
            }
            2079 => {
                let mut r = record.data;
                if r.u8()? != 0 {
                    newer = format!(
                        r#"<ext uri="{FILTER_EXT}" {X15}><x15:pivotFilter useWholeDay="1"/></ext>"#
                    );
                }
            }
            _ => return None,
        }
    }
    Some(format!("{out}{}</filter>", extensions(&newer)))
}

/// The records in `record` with their ends, which a filter is read from.
fn conditions(record: &Record, filter: &mut Filter) {
    for inner in &record.inner {
        filter.record(inner.kind, inner.data);
        conditions(inner, filter);
        if let Some((_, end)) = PAIRS.iter().find(|(begin, _)| *begin == inner.kind) {
            filter.record(*end, Bytes(&[]));
        }
    }
}

/// What a record of a cache has for a field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::binary) enum Stored {
    /// The place of the value among those listed.
    Listed,
    Number,
    Date,
    Text,
}

impl Stored {
    /// Of a field with `count` values listed, by the flags of what they
    /// are.
    pub(in crate::binary) fn of(flags: u16, count: usize) -> Self {
        if count > 0 {
            Self::Listed
        } else if flags & NUMBERS != 0 {
            Self::Number
        } else if flags & DATES != 0 && flags & TEXTS == 0 {
            Self::Date
        } else {
            Self::Text
        }
    }
}

/// A cache's definition.
pub(in crate::binary) struct Cache {
    pub xml: String,
    /// What its records have for each field that is in the source.
    pub stored: Vec<Stored>,
    pub unknown: bool,
}

/// A value of a cache: the element for it, without its end, and its text
/// as formulas name it, when they can.
struct Value {
    xml: String,
    text: Option<String>,
}

/// The value that comes next in `r`, of the kind the record `kind` has.
fn value(kind: u16, r: &mut Bytes) -> Option<Value> {
    let (xml, text) = match kind {
        20 => ("<m".to_owned(), None),
        21 => {
            let text = number(r.f64()?);
            (format!("<n{}", attr("v", &text)), Some(text))
        }
        22 => {
            let set = r.u8()? != 0;
            let text = if set { "TRUE" } else { "FALSE" };
            (
                format!("<b{}", attr("v", u8::from(set))),
                Some(text.to_owned()),
            )
        }
        23 => {
            let text = error_name(r.u8()?)?;
            (format!("<e{}", attr("v", text)), None)
        }
        24 => {
            let text = r.wide()?;
            (format!("<s{}", text_attr("v", &text)), Some(text))
        }
        25 => (format!("<d{}", attr("v", date(r)?)), None),
        _ => return None,
    };
    Some(Value { xml, text })
}

fn date(r: &mut Bytes) -> Option<String> {
    let (year, month) = (r.u16()?, r.u16()?);
    let [day, hour, minute, second] = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"
    ))
}

/// The values listed in `record`, and what comes after them.
fn values(record: &Record) -> Option<(String, Vec<Option<String>>)> {
    let mut out = String::new();
    let mut texts = Vec::new();
    for item in &record.inner {
        let mut r = item.data;
        match item.kind {
            20..=25 => {
                let value = value(item.kind, &mut r)?;
                out += &value.xml;
                out += "/>";
                texts.push(value.text);
            }
            // With what else is said of it.
            27..=32 => {
                let value = value(item.kind - 7, &mut r)?;
                let flags = r.u16()?;
                if flags & 4 != 0 || r.u32()? != 0 {
                    return None;
                }
                out += &value.xml;
                out += &flag("u", flags & 1 != 0);
                out += &flag("f", flags & 2 != 0);
                out += "/>";
                texts.push(value.text);
            }
            191 => {
                let kind = match r.u16()? {
                    0x01 => 21,
                    0x02 => 24,
                    0x10 => 23,
                    0x20 => 25,
                    _ => return None,
                };
                let count = r.u32()?;
                for _ in 0..count {
                    let value = value(kind, &mut r)?;
                    out += &value.xml;
                    out += "/>";
                    texts.push(value.text);
                }
            }
            _ => return None,
        }
    }
    Some((out, texts))
}

/// A field of a cache, but for its formula.
struct CacheField<'a> {
    name: String,
    attributes: String,
    inner: String,
    /// The values its items stand for.
    texts: Vec<Option<String>>,
    formula: Option<[&'a [u8]; 2]>,
    /// The fields its formula names.
    names: Vec<usize>,
}

/// `from` is what the workbook's first day is counted as from that of 1900.
pub(in crate::binary) fn cache(
    part: &[u8],
    from: f64,
    connections: &HashSet<u32>,
    refs: &mut Refs,
) -> Option<Cache> {
    let (cache, mut unknown) = tree(part, 179)?;
    let mut attributes = cache_attributes(cache.data)?;
    let mut source = String::new();
    let mut fields = Vec::new();
    let mut stored = Vec::new();
    let mut newer = String::new();
    for record in &cache.inner {
        let mut r = record.data;
        match record.kind {
            185 => source = source_of(record, connections)?,
            181 => {
                for field in &record.inner {
                    fields.push(cache_field(field, from, &mut stored)?);
                }
            }
            243 => {}
            1066 => {
                r.u32()?;
                unknown |= r.u8()? != 0;
                let id = r.u32()?;
                if id != 0 {
                    let _ = write!(
                        newer,
                        r#"<ext uri="{CACHE_EXT}" {X14}><x14:pivotCacheDefinition pivotCacheId="{id}"/></ext>"#
                    );
                }
            }
            5132 => {
                if r.u8()? != 0 {
                    let _ = write!(
                        newer,
                        r#"<ext uri="{REFRESH_EXT}" xmlns:xlpar="http://schemas.microsoft.com/office/spreadsheetml/2024/pivotAutoRefresh"><xlpar:autoRefresh>1</xlpar:autoRefresh></ext>"#
                    );
                }
            }
            _ => return None,
        }
    }
    if source.is_empty() {
        return None;
    }
    let mut list_of_fields = Vec::new();
    for field in &fields {
        let mut out = format!("<cacheField{}", field.attributes);
        if let Some(tokens) = field.formula {
            let names = field.names.iter();
            let names: Option<_> = names
                .map(|at| named(refs, quoted(&fields.get(*at)?.name)))
                .collect();
            out += &text_attr("formula", &formula_of(refs, tokens, names?)?);
        }
        let _ = write!(out, ">{}</cacheField>", field.inner);
        list_of_fields.push(out);
    }
    let mut items = Vec::new();
    for record in cache.all(243) {
        for item in &record.inner {
            items.push(calculated_item(item, &fields, refs)?);
        }
    }
    attributes += ">";
    Some(Cache {
        xml: format!(
            "{DECLARATION}<pivotCacheDefinition {MAIN}{attributes}{source}{}{}{}</pivotCacheDefinition>",
            list("cacheFields", &list_of_fields),
            list("calculatedItems", &items),
            extensions(&newer)
        ),
        stored,
        unknown,
    })
}

/// A name a formula lists, out of the room there is for the text of all
/// formulas: a file could list a long one as often as it likes.
fn named(refs: &Refs, name: String) -> Option<String> {
    refs.use_room(name.len()).map(|()| name)
}

/// The text of a formula whose names are `names`.
fn formula_of(refs: &mut Refs, tokens: [&[u8]; 2], names: Vec<String>) -> Option<String> {
    refs.pivot = names;
    let formula = decode(refs, tokens[0], tokens[1], (0, 0));
    refs.pivot.clear();
    match formula? {
        Formula::Text(text) => Some(text),
        _ => None,
    }
}

/// A name as the formulas of PivotTables have it.
pub(in crate::binary) fn quoted(name: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '?' | '\\');
    if name.chars().all(plain)
        && name.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '\\'))
        && !["TRUE", "FALSE"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
    {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn cache_attributes(mut r: Bytes) -> Option<String> {
    let (refreshed, least, created) = (r.u8()?, r.u8()?, r.u8()?);
    let flags = r.u8()?;
    let missing = r.i32()?;
    let date = r.f64()?;
    let more = r.u8()?;
    let count = r.u32()?;
    // Its records are of a server's cube.
    if flags & 0x80 != 0 {
        return None;
    }
    let by = if more & 1 != 0 {
        r.wide()?
    } else {
        String::new()
    };
    let mut out = String::new();
    if more & 2 != 0 {
        out += &attr("r:id", r.wide()?);
    }
    out += &said(CACHE, flags.into());
    out += &flag("supportSubquery", more & 4 != 0);
    out += &flag("supportAdvancedDrill", more & 8 != 0);
    if !by.is_empty() {
        out += &text_attr("refreshedBy", &by);
    }
    if date != 0. && date.is_finite() {
        out += &attr("refreshedDate", date);
    }
    if missing >= 0 {
        out += &attr("missingItemsLimit", missing);
    }
    for (name, version) in [
        ("createdVersion", created),
        ("refreshedVersion", refreshed),
        ("minRefreshableVersion", least),
    ] {
        if version != 0 {
            out += &attr(name, version);
        }
    }
    Some(out + &attr("recordCount", count))
}

/// Where a cache's values come from: cells, or several ranges of them.
fn source_of(record: &Record, connections: &HashSet<u32>) -> Option<String> {
    let mut r = record.data;
    let (kind, connection) = (r.u32()?, r.u32()?);
    if kind == 1 && record.inner.is_empty() {
        return connections.contains(&connection).then(|| {
            let connection = attr("connectionId", connection);
            format!(r#"<cacheSource type="external"{connection}/>"#)
        });
    }
    let [inner] = record.inner.as_slice() else {
        return None;
    };
    match (kind, inner.kind) {
        (0, 187) => {
            let place = place_of(&mut inner.data.clone())?;
            Some(format!(
                r#"<cacheSource type="worksheet"><worksheetSource{place}/></cacheSource>"#
            ))
        }
        (2, 207) => {
            let mut r = inner.data;
            let mut out = String::from(r#"<cacheSource type="consolidation"><consolidation"#);
            if r.u8()? & 1 == 0 {
                out += &attr("autoPage", 0);
            }
            out += ">";
            for part in &inner.inner {
                out += &match part.kind {
                    209 => list("pages", &each(part, 211, source_page)?),
                    215 => list("rangeSets", &each(part, 217, source_range)?),
                    _ => return None,
                };
            }
            Some(out + "</consolidation></cacheSource>")
        }
        _ => None,
    }
}

fn source_page(record: &Record) -> Option<String> {
    let items = each(record, 213, |item| {
        let mut r = item.data;
        Some(format!("<pageItem{}/>", text_attr("name", &r.wide()?)))
    })?;
    Some(format!(
        r#"<page count="{}">{}</page>"#,
        items.len(),
        items.concat()
    ))
}

fn source_range(record: &Record) -> Option<String> {
    let mut r = record.data;
    let mut out = String::from("<rangeSet");
    for name in ["i1", "i2", "i3", "i4"] {
        let place = r.u32()?;
        if place != u32::MAX {
            out += &attr(name, place);
        }
    }
    Some(format!("{out}{}/>", place_of(&mut r)?))
}

/// A range of cells or a name, on a sheet or in another workbook.
fn place_of(r: &mut Bytes) -> Option<String> {
    let (named, own, there) = (r.u8()? != 0, r.u8()? != 0, r.u8()?);
    if own {
        return None;
    }
    let sheet = if there & 2 != 0 {
        Some(r.wide()?)
    } else {
        None
    };
    let book = if there & 1 != 0 {
        Some(r.wide()?)
    } else {
        None
    };
    let mut out = if named {
        text_attr("name", &r.wide()?)
    } else {
        attr("ref", range_of(read_range(r)?))
    };
    if let Some(sheet) = sheet {
        out += &text_attr("sheet", &sheet);
    }
    if let Some(book) = book {
        out += &attr("r:id", book);
    }
    Some(out)
}

fn cache_field<'a>(
    record: &Record<'a>,
    from: f64,
    stored: &mut Vec<Stored>,
) -> Option<CacheField<'a>> {
    let mut r = (record.kind == 183).then_some(record.data)?;
    let flags = r.u16()?;
    let format = r.u32()?;
    let kind = r.i16()?;
    let (hierarchy, level, properties) = (r.u32()?, r.u32()?, r.u32()?);
    // Of a server's cube.
    if hierarchy != 0 || level != 0 || properties != 0 || flags & (1 << 4 | 1 << 9) != 0 {
        return None;
    }
    let name = r.wide()?;
    let mut attributes = text_attr("name", &name);
    if flags & 1 << 3 != 0 {
        attributes += &text_attr("caption", &r.wide()?);
    }
    attributes += &attr("numFmtId", format);
    attributes += &said(CACHE_FIELD, flags.into());
    if kind != 0 {
        attributes += &attr("sqlType", kind);
    }
    let formula = if flags & 1 << 8 != 0 {
        Some([sized(&mut r)?, sized(&mut r)?])
    } else {
        None
    };
    let mut names = Vec::new();
    let mut inner = String::new();
    let mut texts = Vec::new();
    let mut held = Stored::Text;
    for part in &record.inner {
        let mut r = part.data;
        match part.kind {
            189 => {
                let kinds = r.u16()?;
                r.u32()?;
                let mut out = String::from("<sharedItems");
                out += &said(SHARED, kinds.into());
                if kinds & BOUNDS != 0 {
                    let (least, most) = (r.f64()?, r.f64()?);
                    if kinds & DATES != 0 {
                        out += &attr("minDate", cache_date_text(least + from));
                        out += &attr("maxDate", cache_date_text(most + from));
                    } else {
                        out += &attr("minValue", number(least));
                        out += &attr("maxValue", number(most));
                    }
                }
                let (values, all) = values(part)?;
                held = Stored::of(kinds, all.len());
                if !all.is_empty() {
                    out += &attr("count", all.len());
                }
                let _ = write!(inner, "{out}>{values}</sharedItems>");
                texts = all;
            }
            219 => {
                let (group, own) = field_group(part, from)?;
                inner += &group;
                if !own.is_empty() {
                    texts = own;
                }
            }
            253 => {
                for name in &part.inner {
                    let mut r = (name.kind == 255).then_some(name.data)?;
                    let place = usize::try_from(r.i32()?).ok()?;
                    r.u8()?;
                    if r.u8()? & 1 != 0 || !name.inner.is_empty() {
                        return None;
                    }
                    names.push(place);
                }
            }
            _ => return None,
        }
    }
    if flags & 1 << 2 != 0 {
        stored.push(held);
    }
    Some(CacheField {
        name,
        attributes,
        inner,
        texts,
        formula,
        names,
    })
}

/// How a field groups the values of another, and what it calls the groups.
fn field_group(record: &Record, from: f64) -> Option<(String, Vec<Option<String>>)> {
    let mut r = record.data;
    let mut out = String::from("<fieldGroup");
    for name in ["par", "base"] {
        let field = r.i32()?;
        if field >= 0 {
            out += &attr(name, field);
        }
    }
    out += ">";
    let mut texts = Vec::new();
    for part in &record.inner {
        let mut r = part.data;
        match part.kind {
            223 => {
                let by = usize::from(r.u8()?);
                let flags = r.u8()?;
                let ends = [r.f64()?, r.f64()?];
                let step = r.f64()?;
                out += "<rangePr";
                for (at, name) in ["autoStart", "autoEnd"].iter().enumerate() {
                    if flags >> at & 1 == 0 {
                        out += &attr(name, 0);
                    }
                }
                if by != 0 {
                    out += &attr("groupBy", GROUPS.get(by)?);
                }
                let dates = flags & 4 != 0;
                let names = if dates {
                    ["startDate", "endDate"]
                } else {
                    ["startNum", "endNum"]
                };
                for (name, end) in names.iter().zip(ends) {
                    out += &if dates {
                        attr(name, cache_date_text(end + from))
                    } else {
                        attr(name, number(end))
                    };
                }
                if step != 1. {
                    out += &attr("groupInterval", number(step));
                }
                out += "/>";
            }
            225 => {
                let places = each(part, 26, |item| {
                    let mut r = item.data;
                    Some(format!(r#"<x v="{}"/>"#, r.u32()?))
                })?;
                out += &list("discretePr", &places);
            }
            221 => {
                let (values, all) = values(part)?;
                let count = all.len();
                let _ = write!(out, r#"<groupItems count="{count}">{values}</groupItems>"#);
                texts = all;
            }
            _ => return None,
        }
    }
    Some((out + "</fieldGroup>", texts))
}

fn calculated_item(record: &Record, fields: &[CacheField], refs: &mut Refs) -> Option<String> {
    let mut r = (record.kind == 245).then_some(record.data)?;
    let field = r.i32()?;
    let tokens = [sized(&mut r)?, sized(&mut r)?];
    let mut area = String::new();
    let mut names = Vec::new();
    for part in &record.inner {
        match part.kind {
            247 => area = rule(part)?,
            253 => {
                for name in &part.inner {
                    names.push(named(refs, item_name(name, fields)?)?);
                }
            }
            _ => return None,
        }
    }
    let mut out = String::from("<calculatedItem");
    if field >= 0 {
        out += &attr("field", field);
    }
    out += &text_attr("formula", &formula_of(refs, tokens, names)?);
    Some(format!("{out}>{area}</calculatedItem>"))
}

/// An item of a field as a formula names it: by its text, by its place
/// among those shown, or by how far it is from the item with the formula.
fn item_name(record: &Record, fields: &[CacheField]) -> Option<String> {
    let mut r = (record.kind == 255).then_some(record.data)?;
    r.i32()?;
    r.u8()?;
    let missing = r.u8()? & 1 != 0;
    let pairs = record.child(257).filter(|_| record.inner.len() == 1)?;
    let pair = pairs.child(259).filter(|_| pairs.inner.len() == 1)?;
    let mut r = pair.data;
    let (flags, field, item) = (r.u8()?, r.u32()? as usize, r.i32()?);
    if missing {
        return None;
    }
    let field = fields.get(field)?;
    let item = match flags & 3 {
        0 => quoted(field.texts.get(usize::try_from(item).ok()?)?.as_ref()?),
        1 => (i64::from(item) + 1).to_string(),
        3 => format!("{item:+}"),
        _ => return None,
    };
    Some(format!("{}[{item}]", quoted(&field.name)))
}

/// The records of a cache whose fields have what `stored` says.
pub(in crate::binary) fn records(part: &[u8], stored: &[Stored]) -> Option<Vec<u8>> {
    let mut rows = String::new();
    let mut count = 0_usize;
    let mut records = Records(part);
    let mut ended = false;
    // How many values of a row are still to come, each in a record.
    let mut left = 0;
    let (mut newer, mut begun) = (0_usize, false);
    for (kind, mut r) in records.by_ref() {
        match kind {
            35 | 37 => newer += 1,
            36 | 38 => newer = newer.checked_sub(1)?,
            _ if newer > 0 => {}
            193 if !begun => begun = true,
            _ if !begun || ended => return None,
            26 if left > 0 => {
                let _ = write!(rows, r#"<x v="{}"/>"#, r.u32()?);
                left -= 1;
            }
            20..=25 if left > 0 => {
                rows += &value(kind, &mut r)?.xml;
                rows += "/>";
                left -= 1;
            }
            _ if left > 0 => return None,
            33 => {
                rows += "<r>";
                for one in stored {
                    let kind = match one {
                        Stored::Listed => {
                            let _ = write!(rows, r#"<x v="{}"/>"#, r.u32()?);
                            continue;
                        }
                        Stored::Number => 21,
                        Stored::Date => 25,
                        Stored::Text => 24,
                    };
                    rows += &value(kind, &mut r)?.xml;
                    rows += "/>";
                }
                rows += "</r>";
                count += 1;
                continue;
            }
            34 => {
                rows += "<r>";
                left = stored.len();
                count += 1;
            }
            194 => {
                ended = true;
                continue;
            }
            _ => return None,
        }
        // The last value of a row that has its own records.
        if left == 0 && matches!(kind, 20..=26 | 34) && newer == 0 {
            rows += "</r>";
        }
    }
    if !ended || left > 0 || !records.0.is_empty() {
        return None;
    }
    Some(
        format!(
            r#"{DECLARATION}<pivotCacheRecords {MAIN} count="{count}">{rows}</pivotCacheRecords>"#
        )
        .into_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::{numbers, records as made, text};
    use super::*;

    /// A file can nest records as deep as it is long, and what reads them
    /// or lets go of them goes down into each.
    #[test]
    fn records_nested_without_end_are_no_table() {
        let deep = |begin: u16, end: u16| {
            let mut part = made(&[(280, &[])]);
            part.extend(made(&[(begin, &[])]).repeat(300_000));
            part.extend(made(&[(end, &[])]).repeat(300_000));
            part.extend(made(&[(315, &[])]));
            part
        };
        assert!(table(&deep(161, 162)).is_none());
        assert!(table(&deep(251, 252)).is_none());
    }

    /// Two long names, of a field or of one with its item, that a formula
    /// lists by the thousand come out of the room of the whole file.
    #[test]
    fn the_names_of_a_formula_come_out_of_one_room() {
        let head = [
            vec![8, 3, 8, 1],
            numbers(&[u32::MAX]),
            vec![0; 8],
            vec![0],
            numbers(&[0]),
        ]
        .concat();
        let mut source = vec![0, 0, 2];
        source.extend(text("Data"));
        source.extend(numbers(&[0, 1, 0, 1]));
        let field = |name: &str, formula: bool| {
            let mut data = vec![if formula { 0 } else { 4 }, u8::from(formula)];
            data.extend([0; 4]);
            data.extend([0; 2]);
            data.extend(numbers(&[0, 0, 0]));
            data.extend(text(name));
            if formula {
                // The number 1.
                data.extend([3, 0, 0, 0, 0x1E, 1, 0, 0, 0, 0, 0]);
            }
            data
        };
        let part = |name: &str, count: usize| {
            let mut out = made(&[
                (179, &head),
                (185, &numbers(&[0, 0])),
                (187, &source),
                (188, &[]),
                (186, &[]),
                (181, &numbers(&[2])),
                (183, &field(name, false)),
                (184, &[]),
                (183, &field("b", true)),
                (253, &numbers(&[count as u32])),
            ]);
            let named = [numbers(&[0]), vec![1, 0]].concat();
            out.extend(made(&[(255, &named), (256, &[])]).repeat(count));
            out.extend(made(&[(254, &[]), (184, &[]), (182, &[]), (180, &[])]));
            out
        };
        let refs = || Refs {
            wide: true,
            room: Refs::room_for(1000),
            ..Refs::default()
        };
        assert!(cache(&part("a", 3), 0., &HashSet::new(), &mut refs()).is_some());
        assert!(
            cache(
                &part(&"a".repeat(100_000), 2000),
                0.,
                &HashSet::new(),
                &mut refs()
            )
            .is_none()
        );
    }
}
