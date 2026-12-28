//! Charts ([MS-XLS] 2.1.7.20): the records that draw one, as the part an
//! .xlsx has for it. Excel 2007 and later put beside the records how
//! something looks as such a part says it, with a sum of the records: where
//! the sum is right, nothing has changed them since, and that is read.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

use super::super::model::{Color, DECLARATION, Font, attr};
use super::super::reader::Bytes;
use super::drawings;
use super::{BEGIN, END, Records, chart_sums, font_index};
use crate::package::{Doc, escape};

/// The most bytes the parts of a workbook's charts take together: what is
/// said once of a group is said in the part of each of its series.
pub(super) const MOST_BYTES: usize = 128 << 20;

const SOME_SERIES: &str = "some series of charts, of which there are too many";
const SOME_POINTS: &str = "the looks and labels of some points of charts";

/// The most records of one chart that are read, without those of values,
/// and the most series.
const MOST_RECORDS: usize = 200_000;
const MOST_SERIES: usize = 1000;
/// The most points with a look or a label of their own.
const MOST_POINTS: usize = 32_000;
/// How deep records may stand in records.
const MOST_DEEP: usize = 16;

/// The kinds of records.
const SERIES: u16 = 0x1003;
const DATA_FORMAT: u16 = 0x1006;
const LINE: u16 = 0x1007;
const MARKER: u16 = 0x1009;
const AREA: u16 = 0x100A;
const TEXT: u16 = 0x1025;
const FONT: u16 = 0x1026;
const FRAME: u16 = 0x1032;
const GEL: u16 = 0x1066;
const SHAPE_XML: u16 = 0x08A4;
const TEXT_XML: u16 = 0x08A5;
const RICH_XML: u16 = 0x08A6;
const MORE: u16 = 0x089E;

const SPACES: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A record and those between the marks after it.
struct Node<'a> {
    kind: u16,
    data: Cow<'a, [u8]>,
    kids: Vec<Node<'a>>,
}

impl Node<'_> {
    fn of(&self, kind: u16) -> impl Iterator<Item = &Self> {
        self.kids.iter().filter(move |n| n.kind == kind)
    }

    fn first(&self, kind: u16) -> Option<&Self> {
        self.of(kind).next()
    }

    fn u16(&self, at: usize) -> u16 {
        let pair = self.data.get(at..at + 2);
        pair.map_or(0, |p| u16::from_le_bytes([p[0], p[1]]))
    }

    fn i16(&self, at: usize) -> i16 {
        self.u16(at).cast_signed()
    }

    fn i32(&self, at: usize) -> i32 {
        let four = self.data.get(at..at + 4).and_then(|d| d.try_into().ok());
        four.map_or(0, i32::from_le_bytes)
    }

    fn u8(&self, at: usize) -> u8 {
        self.data.get(at).copied().unwrap_or(0)
    }

    fn f64(&self, at: usize) -> f64 {
        let eight = self.data.get(at..at + 8).and_then(|d| d.try_into().ok());
        let value = eight.map_or(0., f64::from_le_bytes);
        if value.is_finite() { value } else { 0. }
    }

    /// The record right after the one `is` finds, if it is of the kind
    /// `kind`: a line is said after what it is the line of.
    fn after(&self, is: impl Fn(&Self) -> bool, kind: u16) -> Option<&Self> {
        let at = self.kids.iter().position(is)?;
        self.kids.get(at + 1).filter(|n| n.kind == kind)
    }

    /// The XML a record of this kind has for the place `context`.
    fn stream(&self, kind: u16, context: u16) -> Option<&Self> {
        self.of(kind)
            .find(|n| kind != SHAPE_XML || n.u16(12) == context)
    }

    /// What newer versions say in pieces of this.
    fn more(&self) -> Vec<(u16, Said)> {
        let mut out = Vec::new();
        for node in self.of(MORE) {
            let mut r = Bytes(node.data.get(20..).unwrap_or_default());
            while let Some((tag, said)) = said(&mut r) {
                out.push((tag, said));
            }
        }
        out
    }
}

/// A piece of what newer versions say of a chart.
enum Said {
    Mark,
    Number(f64),
}

fn said(r: &mut Bytes) -> Option<(u16, Said)> {
    let kind = r.u8()?;
    r.u8()?;
    let tag = r.u16()?;
    let said = match kind {
        0 | 1 => Said::Mark,
        2 => {
            let value = r.u8()?;
            r.u8()?;
            Said::Number(value.into())
        }
        3 => {
            r.take(4)?;
            Said::Number(r.f64()?)
        }
        4 => Said::Number(f64::from(r.u32()?.cast_signed())),
        5 => {
            let count = r.u32()? as usize;
            r.take(count.checked_mul(2)?)?;
            Said::Mark
        }
        6 => Said::Number(r.u16()?.into()),
        7 | 8 => {
            let size = r.u32()? as usize;
            r.take(size)?;
            Said::Mark
        }
        _ => return None,
    };
    Some((tag, said))
}

fn number_in(more: &[(u16, Said)], tag: u16) -> Option<f64> {
    more.iter().find_map(|(found, said)| match said {
        Said::Number(value) if *found == tag && value.is_finite() => Some(*value),
        _ => None,
    })
}

/// The records of a chart, those between marks in the one before them; the
/// values it was drawn with, by the kind of values, the series and the
/// place; and whether there were more than are read.
fn tree(stream: &[u8]) -> (Node<'_>, Values, bool) {
    let mut open = vec![Node {
        kind: 0,
        data: Cow::default(),
        kids: Vec::new(),
    }];
    // How many marks are open that nothing was made for.
    let mut deeper = 0_usize;
    let mut depth = 0;
    let mut values = Values::new();
    let mut list = 0;
    let mut count = 0;
    let mut is_cut = false;
    for mut record in Records(stream) {
        count += usize::from(!matches!(record.kind, 0x0203..=0x0205));
        if count > MOST_RECORDS {
            is_cut = true;
            break;
        }
        // One in a record that older versions pass over.
        if record.kind == 0x0851
            && let Some((head, data)) = record.data.split_at_checked(8)
        {
            record.kind = u16::from_le_bytes([head[4], head[5]]);
            record.data = data;
        }
        match record.kind {
            // The label of an axis's units, which is theirs.
            0x0854 if deeper == 0 => {
                let last = open.last_mut().expect("the first stays");
                if let Some(node) = last.kids.pop_if(|n| n.kind == 0x0857) {
                    open.push(node);
                }
            }
            0x0855 if deeper == 0 && open.len() > 1 => {
                if let Some(node) = open.pop_if(|n| n.kind == 0x0857) {
                    open.last_mut().expect("the first stays").kids.push(node);
                }
            }
            _ => {}
        }
        match record.kind {
            BEGIN => depth += 1,
            END => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
            }
            _ if depth != 1 => {}
            0x1033 => {
                let is_deep = deeper > 0 || open.len() > MOST_DEEP;
                let last = open.last_mut().expect("the first stays");
                if is_deep {
                    deeper += 1;
                } else if let Some(node) = last.kids.pop() {
                    open.push(node);
                } else {
                    deeper += 1;
                }
            }
            0x1034 => {
                if deeper > 0 {
                    deeper -= 1;
                } else if open.len() > 1
                    && let Some(node) = open.pop()
                {
                    open.last_mut().expect("the first stays").kids.push(node);
                }
            }
            _ if deeper > 0 => {}
            0x1065 => list = Bytes(record.data).u16().unwrap_or(0),
            0x0203..=0x0205 if list > 0 => {
                let _ = value(&record, &mut values, list);
            }
            // What had no room in the record before, after a head.
            0x087F => {
                let last = open.last_mut().and_then(|n| n.kids.last_mut());
                if let (Some(last), Some(data)) = (last, record.data.get(12..)) {
                    last.data.to_mut().extend(data);
                }
            }
            kind => {
                let mut data = Cow::Borrowed(record.data);
                for more in &record.more {
                    data.to_mut().extend(*more);
                }
                let node = Node {
                    kind,
                    data,
                    kids: Vec::new(),
                };
                open.last_mut().expect("the first stays").kids.push(node);
            }
        }
    }
    while open.len() > 1
        && let Some(node) = open.pop()
    {
        open.last_mut().expect("the first stays").kids.push(node);
    }
    (open.pop().expect("the first stays"), values, is_cut)
}

/// The values charts were drawn with, by the list they are in and the
/// series, each with its place.
type Values = HashMap<(u16, u16), Vec<(u16, Value)>>;

/// A value a chart was drawn with.
enum Value {
    Number(f64),
    Text(String),
}

fn value(record: &super::Record, out: &mut Values, list: u16) -> Option<()> {
    let mut r = Bytes(record.data);
    let (place, series) = (r.u16()?, r.u16()?);
    r.u16()?;
    let value = match record.kind {
        0x0203 => Value::Number(r.f64().filter(|v| v.is_finite())?),
        0x0204 => Value::Text(super::text(&mut r)?),
        _ => return None,
    };
    out.entry((list, series)).or_default().push((place, value));
    Some(())
}

/// What charts are made with.
pub(super) struct Making<'a, 'b> {
    /// The fonts, colours and images of the workbook.
    pub with: &'a mut drawings::Making<'b>,
    /// The number formats' codes, by their numbers.
    pub codes: &'a HashMap<u16, String>,
    /// The text of a formula.
    pub formula: &'a mut dyn FnMut(&[u8]) -> Option<String>,
    /// Whether dates count from 1904.
    pub from_1904: bool,
    /// The bytes left for the parts of charts.
    pub room: &'a mut usize,
    /// The PivotTables that charts are of, each with how many series the
    /// chart has: `Sheet!Table`.
    pub pivots: &'a mut Vec<(String, usize)>,
}

/// The chart part the substream `stream` is; `None` for one with nothing
/// to draw.
pub(super) fn read(stream: &[u8], with: &mut Making) -> Option<String> {
    let room = *with.room;
    if room == 0 {
        return None;
    }
    let (whole, values, is_cut) = tree(stream);
    let chart = whole.first(0x1002)?;
    if is_cut {
        (with.with.lost)("the ends of very long charts");
    }
    if chart.of(SERIES).nth(MOST_SERIES).is_some() {
        (with.with.lost)(SOME_SERIES);
    }
    let has_texts = [0x0014, 0x0015]
        .iter()
        .any(|kind| whole.first(*kind).is_some_and(|n| !n.data.is_empty()));
    // Upright pages have the second bit; the third says that nothing is
    // known, and the seventh, which Excel's own have, not which way it is.
    let lies = whole
        .first(0x00A1)
        .is_some_and(|n| n.data.len() >= 12 && n.u16(10) & 0x46 == 0);
    if has_texts || lies {
        (with.with.lost)(PAGES);
    }
    let nothing = Node {
        kind: 0,
        data: Cow::default(),
        kids: Vec::new(),
    };
    let mut reader = Reader {
        nothing: &nothing,
        whole: &whole,
        chart,
        values: &values,
        series: chart.of(SERIES).take(MOST_SERIES).collect(),
        labels: HashMap::new(),
        with,
        text: None,
        last_look: None,
        formats: String::new(),
    };
    let out = reader.xml();
    *reader.with.room = room.saturating_sub(out.len());
    Some(out)
}

/// What a chart among cells has for printing it alone.
pub(super) const PAGES: &str = "the headers and the page setup of charts on sheets";

/// A chart with nothing in it.
pub(super) fn nothing() -> String {
    format!(
        r#"{DECLARATION}<c:chartSpace {SPACES}><c:chart><c:plotArea><c:layout/></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

struct Reader<'a, 'b, 'c, 'd> {
    whole: &'a Node<'a>,
    chart: &'a Node<'a>,
    /// What stands for an axis that is not there.
    nothing: &'a Node<'a>,
    values: &'a Values,
    series: Vec<&'a Node<'a>>,
    /// The texts at series and points: by the series, each with its point.
    labels: HashMap<u16, Vec<(u16, &'a Node<'a>)>>,
    with: &'b mut Making<'c, 'd>,
    /// The font all text of the chart has unless it says another.
    text: Option<usize>,
    /// The look read last and what of: every series can have its group's.
    last_look: Option<(*const u8, String)>,
    /// How each series of a PivotChart is drawn, for when what it shows
    /// has changed.
    formats: String,
}

/// One kind of drawing in a chart, with the series drawn so.
struct Group<'a> {
    node: &'a Node<'a>,
    second: bool,
    /// The record that says which kind it is.
    kind: &'a Node<'a>,
    deep: Option<&'a Node<'a>>,
}

fn element(name: &str, value: impl std::fmt::Display) -> String {
    format!("<c:{name}{}/>", attr("val", value))
}

fn flag(name: &str, set: bool) -> String {
    element(name, u8::from(set))
}

/// A number as files have it.
fn plain(value: f64) -> String {
    format!("{value:?}").trim_end_matches(".0").to_owned()
}

fn hex(rgb: &[u8]) -> String {
    match rgb {
        [r, g, b, ..] => format!("{r:02X}{g:02X}{b:02X}"),
        _ => "000000".to_owned(),
    }
}

/// Whether an element in `xml` names a part by a relationship, whatever the
/// prefix. Text that looks like it does not.
fn names_parts(xml: &str) -> bool {
    const RELATIONSHIPS: &str = "/relationships";
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        loop {
            // The next attribute's name, or the end of the tag.
            let Some(end) = rest.find(['=', '>']) else {
                return false;
            };
            let is_attribute = rest[end..].starts_with('=');
            let key = rest[..end].trim_end();
            rest = &rest[end + 1..];
            if !is_attribute {
                break;
            }
            let key = key.rsplit(|c: char| c.is_whitespace()).next();
            let key = key.unwrap_or_default();
            let value = rest.trim_start();
            let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                break;
            };
            let Some((value, after)) = value[1..].split_once(quote) else {
                return false;
            };
            rest = after;
            let declares = key != "xmlns:r" && key.starts_with("xmlns");
            if key.starts_with("r:") || declares && value.ends_with(RELATIONSHIPS) {
                return true;
            }
        }
    }
    false
}

/// XML as newer versions keep it beside the records, as an element of a
/// chart's part: `None` for one that is damaged or that names what is not
/// there.
fn kept(node: &Node, start: usize, name: &str) -> Option<String> {
    let mut r = Bytes(node.data.get(start - 4..)?);
    let size = r.u32()? as usize;
    // One that is empty says that it is chosen in turn.
    if size == 0 {
        return Some(String::new());
    }
    let text = std::str::from_utf8(r.0.get(..size)?).ok()?;
    // A picture is only named in it, by a relationship.
    if names_parts(text) {
        return None;
    }
    let doc = Doc::parse(text)?;
    let all: String = doc.children.iter().map(|c| c.xml.as_str()).collect();
    if !doc.root.name.starts_with("a:") {
        return None;
    }
    let mut attrs = String::new();
    for (key, value) in &doc.root.attrs {
        if key.starts_with("xmlns:") && !matches!(&**key, "xmlns:a" | "xmlns:c" | "xmlns:r") {
            attrs += &attr(key, value);
        }
    }
    Some(format!("<c:{name}{attrs}>{all}</c:{name}>"))
}

impl<'a> Reader<'a, '_, '_, '_> {
    fn lose(&mut self, what: &'static str) {
        (self.with.with.lost)(what);
    }

    /// Whether the part may be longer yet, and says that `what` is left out
    /// if it may not.
    fn has_room(&mut self, what: &'static str) -> bool {
        let is_room = *self.with.room > 0;
        if !is_room {
            self.lose(what);
        }
        is_room
    }

    /// Counts what a part became longer by.
    fn spend(&mut self, bytes: usize) {
        *self.with.room = self.with.room.saturating_sub(bytes);
    }

    fn xml(&mut self) -> String {
        for node in self.chart.of(TEXT) {
            if let Some(link) = node.first(0x1027).filter(|l| l.u16(0) == 4) {
                let list = self.labels.entry(link.u16(2)).or_default();
                if list.len() < MOST_POINTS {
                    list.push((link.u16(4), node));
                }
            }
        }
        self.text = self.default_text().and_then(|t| self.font_of(t));
        // Boxes and lines drawn in the chart itself.
        let drawn = self.whole.of(0x00EC).map(|n| n.data.len()).sum::<usize>();
        if self.whole.first(0x005D).is_some() || drawn > 100 {
            self.lose("shapes drawn in charts");
        }
        let chart = self.chart;
        let settings = chart.first(0x1044);
        let flags = settings.map_or(2, |s| s.u16(0));
        let more = chart.more();
        let title = chart.of(TEXT).find(|t| linked(t, 1));
        let mut out = format!("{DECLARATION}<c:chartSpace {SPACES}>");
        out += &flag("date1904", self.with.from_1904);
        out += &flag("roundedCorners", false);
        let style = number_in(&self.whole.more(), 3).filter(|s| (1. ..=48.).contains(s));
        if let Some(style) = style {
            out += &element("style", style);
        }
        let table = self.pivot();
        if let Some((table, _)) = &table {
            let id = self.with.pivots.iter().filter(|(t, _)| t == table).count();
            let _ = write!(
                out,
                "<c:pivotSource><c:name>[Book1.xls]{}</c:name>{}</c:pivotSource>",
                escape(table),
                element("fmtId", id)
            );
        }
        out += "<c:chart>";
        let hidden = |t: &Node| t.u16(24) & 0x40 != 0;
        if let Some(title) = title.filter(|t| !hidden(t)) {
            out += &self.title(title, "title");
        }
        out += &flag("autoTitleDeleted", title.is_some_and(hidden));
        let formats = out.len();
        let groups = self.groups();
        if let Some(view) = groups.first().and_then(|g| g.deep) {
            out += &self.view(view, &groups[0]);
            out += &self.walls(&more);
        }
        out += &self.plot(&groups);
        out += &self.legend(&groups);
        out += &flag("plotVisOnly", flags & 2 != 0);
        // Newer versions let more kinds choose than there were before.
        let blank = match number_in(&more, 0x66).map(|v| v as u16) {
            Some(0x67) => 0,
            Some(0x69) => 2,
            _ => settings.map_or(0, |s| s.u8(2)),
        };
        out += &element(
            "dispBlanksAs",
            match blank {
                1 => "zero",
                2 => "span",
                _ => "gap",
            },
        );
        if let Some(over) = number_in(&more, 0x5B) {
            out += &flag("showDLblsOverMax", over != 0.);
        }
        out += "</c:chart>";
        if let Some(frame) = chart.first(FRAME) {
            out += &self.look(frame, 0, Kind::Frame);
        }
        out += &self.chart_text();
        if let Some((table, has_buttons)) = table {
            self.with.pivots.push((table, self.series.len()));
            if !self.formats.is_empty() {
                let list = format!("<c:pivotFmts>{}</c:pivotFmts>", self.formats);
                out.insert_str(formats, &list);
            }
            // The format has all buttons or none.
            out += r#"<c:extLst><c:ext uri="{781A3756-C4B2-4CAC-9D66-4F8BD8637D16}" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><c14:pivotOptions>"#;
            for name in ["Filter", "Categories", "Data", "Series"] {
                let _ = write!(out, r#"<c14:dropZone{name} val="1"/>"#);
            }
            if has_buttons {
                out += r#"<c14:dropZonesVisible val="1"/>"#;
            }
            out += "</c14:pivotOptions></c:ext></c:extLst>";
        }
        out + "</c:chartSpace>"
    }

    /// The PivotTable the chart is of, without the workbook's name before
    /// it, and whether the chart shows its fields' buttons.
    fn pivot(&self) -> Option<(String, bool)> {
        let mut r = Bytes(&self.whole.first(0x0858)?.data);
        r.take(6)?;
        let size = r.u8()?;
        let name = r.chars(size.into())?;
        let table = match name.strip_prefix('[') {
            Some(rest) => rest.split_once(']')?.1.to_owned(),
            None => name,
        };
        let hidden = self.whole.first(0x0859).is_some_and(|n| n.u16(4) & 1 != 0);
        table.contains('!').then_some((table, !hidden))
    }

    /// Keeps how the series `place` is drawn, as `look` and `marker` say
    /// and its `labels`, those of single points left out.
    fn keep_format(&mut self, place: usize, look: &str, marker: &str, labels: &str) {
        if self.whole.first(0x0858).is_none() || !self.has_room(SOME_POINTS) {
            return;
        }
        let labels = labels
            .strip_prefix("<c:dLbls>")
            .filter(|rest| !rest.starts_with("<c:dLbl>"))
            .and_then(|rest| rest.strip_suffix("</c:dLbls>"))
            .and_then(|rest| rest.split("<c:showLeaderLines").next());
        let labels = labels.map_or_else(String::new, |labels| {
            format!("<c:dLbl>{}{labels}</c:dLbl>", element("idx", 0))
        });
        let _ = write!(
            self.formats,
            "<c:pivotFmt>{}{look}{marker}{labels}</c:pivotFmt>",
            element("idx", place)
        );
    }

    /// The text that others are like: the one for all of the chart.
    fn default_text(&self) -> Option<&'a Node<'a>> {
        let chart: &'a Node<'a> = self.chart;
        let of = |id: u16| chart.after(|n| n.kind == 0x1024 && n.u16(0) == id, TEXT);
        of(2).or_else(|| of(3))
    }

    fn chart_text(&mut self) -> String {
        if let Some(node) = self.chart.first(TEXT_XML)
            && let Some(xml) = kept(node, 20, "txPr")
        {
            return xml;
        }
        let Some(text) = self.default_text() else {
            return String::new();
        };
        self.text_look(text, None)
    }

    // Fonts and text.

    fn font_of(&self, node: &Node) -> Option<usize> {
        let place = node.first(FONT)?.u16(0);
        // The first is that of cells, which is what charts have by default.
        Some(font_index(place.into()))
    }

    fn font(&self, place: Option<usize>) -> Option<&Font> {
        self.with.with.fonts.get(place.or(self.text)?)
    }

    /// How text looks: a font, in the colour of a text or an axis.
    fn run(&self, name: &str, font: Option<usize>, color: Option<&[u8]>) -> String {
        let Some(look) = self.font(font) else {
            return format!("<a:{name}/>");
        };
        let mut out = format!(
            r#"<a:{name} sz="{}" b="{}" i="{}" u="{}" strike="{}" baseline="{}">"#,
            (u32::from(look.size) * 5).clamp(100, 400_000),
            u8::from(look.bold),
            u8::from(look.italic),
            match look.underline {
                0 => "none",
                2 | 34 => "dbl",
                _ => "sng",
            },
            if look.strike { "sngStrike" } else { "noStrike" },
            match look.vertical {
                1 => "30000",
                2 => "-25000",
                _ => "0",
            }
        );
        let color = color.map(hex).or_else(|| match look.color {
            Color::Rgb([r, g, b]) => Some(format!("{r:02X}{g:02X}{b:02X}")),
            Color::Indexed(n @ 8..=63) => {
                let color = self.with.with.palette.get(n as usize - 8)?;
                Some(hex(color))
            }
            _ => None,
        });
        if let Some(color) = color {
            let _ = write!(
                out,
                r#"<a:solidFill><a:srgbClr val="{color}"/></a:solidFill>"#
            );
        }
        if !look.name.is_empty() && look.name.len() <= 255 {
            for kind in ["latin", "ea", "cs"] {
                let _ = write!(out, "<a:{kind}{}/>", attr("typeface", &look.name));
            }
        }
        let _ = write!(out, "</a:{name}>");
        out
    }

    /// Whether the XML kept beside a text says what its font does: one that
    /// knows only the records may have changed those.
    fn is_like(&self, xml: &str, font: Option<usize>) -> bool {
        let Some(font) = self.font(font) else {
            return true;
        };
        let Some(at) = xml.find("<a:defRPr") else {
            return true;
        };
        let tag = &xml[at..at + xml[at..].find('>').unwrap_or(0)];
        let of = |name: &str| {
            let (_, value) = tag.split_once(&format!(" {name}=\""))?;
            value.split('"').next()
        };
        let is = |name: &str, set: bool| of(name).is_none_or(|v| (v == "1") == set);
        let size = of("sz").and_then(|s| s.parse::<u32>().ok());
        size.is_none_or(|s| s.abs_diff(u32::from(font.size) * 5) < 50)
            && is("b", font.bold)
            && is("i", font.italic)
    }

    /// How the text of `node` looks; `turn` in place of what it says.
    fn text_look(&mut self, node: &Node, turn: Option<u16>) -> String {
        let font = self.font_of(node);
        if let Some(xml) = node
            .first(TEXT_XML)
            .and_then(|n| kept(n, 20, "txPr"))
            .filter(|xml| self.is_like(xml, font))
        {
            return xml;
        }
        let auto = node.u16(24) & 1 != 0;
        let color = node.data.get(4..8).filter(|_| !auto);
        self.text_xml(font, color, turn.unwrap_or(node.u16(30)))
    }

    fn text_xml(&self, font: Option<usize>, color: Option<&[u8]>, turn: u16) -> String {
        format!(
            r#"<c:txPr>{}<a:lstStyle/><a:p><a:pPr>{}</a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
            body(turn),
            self.run("defRPr", font, color)
        )
    }

    /// A title: of the chart, of an axis or of its units.
    fn title(&mut self, node: &Node, name: &str) -> String {
        let mut out = format!("<c:{name}>");
        let said = self.said(node);
        let is_ref = said.starts_with("<c:tx><c:strRef>");
        out += &said;
        out += &self.layout(node, false);
        let over = number_in(&node.more(), 0x2F).is_some_and(|v| v != 0.);
        out += &flag("overlay", over);
        if let Some(frame) = node.first(FRAME) {
            out += &self.look(frame, 0, Kind::Frame);
        }
        if is_ref || said.is_empty() {
            out += &self.text_look(node, None);
        }
        out + &format!("</c:{name}>")
    }

    /// What a text says: a cell's, or its own; nothing for one Excel makes.
    fn said(&mut self, node: &Node) -> String {
        if let Some(formula) = self.formula(node, 0) {
            let text = node.first(0x100D).and_then(series_text);
            let cache = text.map_or_else(String::new, |text| {
                format!(
                    r#"<c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{}</c:v></c:pt></c:strCache>"#,
                    clean(&text)
                )
            });
            return format!(
                "<c:tx><c:strRef><c:f>{}</c:f>{cache}</c:strRef></c:tx>",
                escape(&formula)
            );
        }
        let text = node.first(0x100D).and_then(series_text);
        let rich = node.first(RICH_XML).and_then(|n| kept(n, 20, "rich"));
        if let Some(xml) = rich.filter(|xml| !xml.is_empty())
            && let Some(xml) = text.as_ref().map_or(Some(xml.clone()), |t| worded(&xml, t))
        {
            return format!("<c:tx>{xml}</c:tx>");
        }
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return String::new();
        };
        let auto = node.u16(24) & 1 != 0;
        let color = node.data.get(4..8).filter(|_| !auto).map(<[u8]>::to_vec);
        let font = self.font_of(node);
        let mut starts: Vec<(usize, Option<usize>)> = vec![(0, None)];
        if let Some(runs) = node.first(0x1050) {
            for at in 0..usize::from(runs.u16(0)).min(runs.data.len() / 4) {
                let start = usize::from(runs.u16(2 + at * 4));
                let font = font_index(runs.u16(4 + at * 4).into());
                if start > starts[starts.len() - 1].0 {
                    starts.push((start, Some(font)));
                } else if start == 0 {
                    starts[0].1 = Some(font);
                }
            }
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        starts.push((units.len(), None));
        let head = format!(
            "<a:p><a:pPr>{}</a:pPr>",
            self.run("defRPr", font, color.as_deref())
        );
        let mut out = head.clone();
        for pair in starts.windows(2) {
            let Some(piece) = units.get(pair[0].0..pair[1].0) else {
                continue;
            };
            let look = match pair[0].1 {
                Some(own) if starts.len() > 2 => {
                    let run = self.run("rPr", Some(own), None);
                    run.replacen("<a:rPr", r#"<a:rPr lang="en-US""#, 1)
                }
                _ => r#"<a:rPr lang="en-US"/>"#.to_owned(),
            };
            let piece = String::from_utf16_lossy(piece).replace("\r\n", "\n");
            for (i, line) in piece.split(['\n', '\r']).enumerate() {
                if i > 0 {
                    out += "</a:p>";
                    out += &head;
                }
                if !line.is_empty() {
                    let _ = write!(out, "<a:r>{look}<a:t>{}</a:t></a:r>", clean(line));
                }
            }
        }
        format!(
            "<c:tx><c:rich>{}<a:lstStyle/>{out}</a:p></c:rich></c:tx>",
            body(node.u16(30))
        )
    }

    /// The formula a record gives for the part `id` of a series or a text.
    fn formula(&mut self, node: &Node, id: u8) -> Option<String> {
        let link = node.of(0x1051).find(|n| n.u8(0) == id)?;
        if link.u8(1) != 2 {
            return None;
        }
        let size = usize::from(link.u16(6));
        let tokens = link.data.get(8..8 + size).filter(|t| !t.is_empty())?;
        (self.with.formula)(tokens)
    }

    // Lines, fills and markers.

    /// The look of a record's part `context`, as an element.
    fn look(&mut self, node: &Node, context: u16, kind: Kind) -> String {
        let line = match kind {
            Kind::Axis => node.after(|n| n.kind == 0x1021 && n.u16(0) == context, LINE),
            // Those lines have their numbers the other way around there.
            Kind::Group => node.after(
                |n| n.kind == 0x101C && n.u16(0) == [0, 1, 3, 2][usize::from(context.min(3))],
                LINE,
            ),
            _ => node.first(LINE),
        };
        let has_area = !matches!(kind, Kind::Group) && (kind != Kind::Axis || context == 3);
        let area = node.first(AREA).filter(|_| has_area);
        let gel = node.first(GEL).filter(|_| has_area);
        let marker = node.first(MARKER).filter(|_| kind == Kind::Marker);
        let data = |n: Option<&'_ Node<'_>>| n.map(|n| n.data.to_vec()).unwrap_or_default();
        let (line, area, gel) = (data(line), data(area), data(gel));
        if let Some(stream) = node.stream(SHAPE_XML, context) {
            let said = Bytes(stream.data.get(16..).unwrap_or_default())
                .u32()
                .unwrap_or(0);
            let sum = match marker {
                Some(marker) => chart_sums::of_marker(&marker.data, &area, &gel),
                None => chart_sums::of(&line, &area, &gel),
            };
            if line.is_empty() || sum.is_none_or(|sum| sum == said) {
                let of = stream.data.as_ptr();
                if let Some((_, xml)) = self.last_look.as_ref().filter(|(last, _)| *last == of) {
                    return xml.clone();
                }
                if let Some(xml) = kept(stream, 24, "spPr") {
                    self.last_look = Some((of, xml.clone()));
                    return xml;
                }
            }
        }
        let mut out = String::new();
        if let Some(marker) = marker {
            out += &marker_look(marker);
        } else {
            out += &self.fill(&area, &gel);
            out += &line_xml(&line);
        }
        if out.is_empty() {
            return out;
        }
        if kind == Kind::Axis {
            out = out.replacen(
                r#"<a:ln w="25400"><a:noFill/>"#,
                r#"<a:ln w="12700"><a:noFill/>"#,
                1,
            );
        }
        // The one shadow there was, as newer versions read it.
        let shaded = match kind {
            Kind::Frame => node.u16(0) == 4,
            Kind::Series => node.first(0x105D).is_some_and(|n| n.u16(0) & 4 != 0),
            _ => false,
        };
        if shaded {
            out += r#"<a:effectLst><a:outerShdw dist="35921" dir="2700000" algn="br"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#;
        }
        format!("<c:spPr>{out}</c:spPr>")
    }

    /// The inside of a box, as an area's record has it and its numbered
    /// properties, which say what the record has no words for.
    fn fill(&mut self, area: &[u8], gel: &[u8]) -> String {
        if area.len() < 16 {
            return String::new();
        }
        let (front, back) = (&area[..3], &area[4..7]);
        let pattern = u16::from_le_bytes([area[8], area[9]]);
        if pattern == 0 {
            return "<a:noFill/>".to_owned();
        }
        match drawings::fill_kind(gel) {
            1..=3 => self.lose("pictures and patterns charts are filled with"),
            4..=8 => return drawings::gradient(gel, self.with.with),
            // The colour itself, where the record has the nearest of 56.
            0 if pattern == 1 && !gel.is_empty() => {
                let fill = drawings::gradient(gel, self.with.with);
                if fill.starts_with("<a:solidFill>") {
                    return fill;
                }
            }
            _ => {}
        }
        let name = match pattern {
            2 => "pct50",
            3 => "pct70",
            4 => "pct25",
            5 => "dkHorz",
            6 => "dkVert",
            7 => "dkDnDiag",
            8 => "dkUpDiag",
            9 => "smCheck",
            10 => "trellis",
            11 => "ltHorz",
            12 => "ltVert",
            13 => "ltDnDiag",
            14 => "ltUpDiag",
            15 => "smGrid",
            16 => "pct60",
            17 => "pct20",
            18 => "pct10",
            _ => {
                return format!(
                    r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
                    hex(front)
                );
            }
        };
        format!(
            r#"<a:pattFill prst="{name}"><a:fgClr><a:srgbClr val="{}"/></a:fgClr><a:bgClr><a:srgbClr val="{}"/></a:bgClr></a:pattFill>"#,
            hex(front),
            hex(back)
        )
    }

    fn marker(&mut self, node: &Node, drawn: bool) -> String {
        let Some(marker) = node.first(MARKER) else {
            return String::new();
        };
        let more = node.more();
        let auto = marker.u16(10) & 1 != 0;
        let kind = marker.u16(8);
        let mut out = String::from("<c:marker>");
        let name = match number_in(&more, 0x22).map(|v| v as u16) {
            // One of those with more words now.
            Some(0x23) => "none",
            Some(0x24) => "square",
            Some(0x25) => "diamond",
            Some(0x26) => "triangle",
            Some(0x27) => "x",
            Some(0x28) => "star",
            Some(0x29) => "dot",
            Some(0x2A) => "dash",
            Some(0x2B) => "circle",
            Some(0x2C) => "plus",
            _ => match kind {
                0 => "none",
                1 => "square",
                2 => "diamond",
                3 => "triangle",
                4 => "x",
                5 => "star",
                6 => "dot",
                7 => "dash",
                8 => "circle",
                _ => "plus",
            },
        };
        if auto && !drawn {
            return String::new();
        }
        out += &element("symbol", name);
        if name != "none" {
            let size = f64::from(marker.u16(16)) / 20.;
            out += &element("size", size.round().clamp(2., 72.));
            out += &self.look(node, 1, Kind::Marker);
        }
        out + "</c:marker>"
    }

    // Places.

    /// Where something is, if it was put there by hand.
    fn layout(&mut self, node: &Node, is_legend: bool) -> String {
        let Some(place) = node.first(0x089D).filter(|n| n.data.len() >= 58) else {
            return self.older_layout(node, is_legend);
        };
        manual(
            None,
            [18, 20, 22, 24].map(|at| place.u16(at)),
            [26, 34, 42, 50].map(|at| place.f64(at)),
        )
    }

    /// The same as older versions say it, in parts of the chart by 4,000:
    /// of what is within its edge, which is three points wide.
    fn older_layout(&self, node: &Node, is_legend: bool) -> String {
        let at = if is_legend {
            if node.u16(18) & 1 != 0 || node.u8(16) != 7 {
                return String::new();
            }
            0
        } else {
            // A label's is how far it was moved.
            if node.u16(28) & 15 != 10 || node.first(0x1027).is_none_or(|l| l.u16(0) == 4) {
                return String::new();
            }
            8
        };
        let [x, y, w, h] = self.within([at, at + 4, at + 8, at + 12].map(|at| node.i32(at)));
        let [w, h] = if is_legend { [w, h] } else { [0.; 2] };
        manual(None, [2, 2, 0, 0], [x, y, w, h])
    }

    fn within(&self, place: [i32; 4]) -> [f64; 4] {
        let size = |at: usize| (f64::from(self.chart.i32(at)) / 65_536.).max(12.);
        let sides = [size(8), size(12)];
        let mut out = [0.; 4];
        for (i, part) in place.into_iter().enumerate() {
            let side = sides[i % 2];
            let edge = if i < 2 { 3. } else { 0. };
            out[i] = (f64::from(part) / 4000. * (side - 6.) + edge) / side;
        }
        out
    }

    fn plot_layout(&self) -> String {
        if let Some(place) = self.chart.first(0x08A7).filter(|n| n.data.len() >= 66) {
            let inner = place.u16(16) & 1 != 0;
            return manual(
                Some(inner),
                [26, 28, 30, 32].map(|at| place.u16(at)),
                [34, 42, 50, 58].map(|at| place.f64(at)),
            );
        }
        let Some(axes) = self.chart.first(0x1041).filter(|a| a.data.len() >= 18) else {
            return "<c:layout/>".to_owned();
        };
        let place = self.within([2, 6, 10, 14].map(|at| axes.i32(at)));
        manual(Some(true), [2, 2, 0, 0], place)
    }

    // What is drawn.

    fn groups(&self) -> Vec<Group<'a>> {
        let chart: &'a Node<'a> = self.chart;
        let mut out = Vec::new();
        for (i, axes) in chart.of(0x1041).take(2).enumerate() {
            for node in axes.of(0x1014).take(10) {
                let kind = node.kids.iter().find(|n| {
                    matches!(n.kind, 0x1017..=0x101B | 0x103E | 0x103F | 0x1040 | 0x1061)
                });
                if let Some(kind) = kind {
                    out.push(Group {
                        node,
                        second: i == 1,
                        kind,
                        deep: node.first(0x103A),
                    });
                }
            }
        }
        out
    }

    fn view(&mut self, view: &Node, group: &Group) -> String {
        let more = group.node.more();
        let flags = view.u16(12);
        let is_pie = flags & 0x10 == 0;
        let up = number_in(&more, 0x4E).unwrap_or(view.i16(2).into());
        let round = number_in(&more, 0x4F).unwrap_or(view.i16(0).into());
        let right = match number_in(&more, 0x50) {
            Some(off) => off == 0.,
            None => flags & 1 == 0 && !is_pie,
        };
        let mut out = String::from("<c:view3D>");
        out += &element("rotX", up.clamp(-90., 90.));
        // One that is worked out is said twice.
        if !is_pie && flags & 4 == 0 && number_in(&more, 0x65).is_none() {
            out += &element("hPercent", view.u16(6).clamp(5, 500));
        }
        out += &element("rotY", round.clamp(0., 360.));
        if !is_pie {
            out += &element("depthPercent", view.i16(8).clamp(20, 2000));
        }
        out += &flag("rAngAx", right);
        if !right {
            let near = number_in(&more, 0x4D).unwrap_or(f64::from(view.i16(4)));
            out += &element("perspective", near.clamp(0., 240.));
        }
        out + "</c:view3D>"
    }

    /// The floor and the walls of a chart with depth.
    fn walls(&mut self, more: &[(u16, Said)]) -> String {
        let Some(axes) = self.chart.first(0x1041) else {
            return String::new();
        };
        let mut out = String::new();
        let thick = |tag: u16| number_in(more, tag).unwrap_or(0.).clamp(0., 100.);
        let has = |axis: &Node| axis.of(0x1021).any(|n| n.u16(0) == 3);
        for (kind, names, tag) in [
            (1, &["floor"][..], 0x36),
            (0, &["sideWall", "backWall"][..], 0x35),
        ] {
            let axis = axes
                .of(0x101D)
                .find(|a| a.u16(0) == kind)
                .filter(|a| has(a));
            let Some(axis) = axis else { continue };
            let look = self.look(axis, 3, Kind::Axis);
            for name in names {
                let _ = write!(
                    out,
                    "<c:{name}>{}{look}</c:{name}>",
                    element("thickness", thick(tag))
                );
            }
        }
        out
    }

    fn plot(&mut self, groups: &[Group<'a>]) -> String {
        let mut out = format!("<c:plotArea>{}", self.plot_layout());
        let chart: &'a Node<'a> = self.chart;
        let axes: Vec<&'a Node<'a>> = chart.of(0x1041).take(2).collect();
        for (i, group) in groups.iter().enumerate() {
            out += &self.group(group, i);
        }
        for (i, axes) in axes.iter().enumerate() {
            let group = groups.iter().find(|g| g.second == (i == 1));
            if let Some(group) = group {
                out += &self.axes(axes, group);
            }
        }
        let table = self.chart.first(0x1063);
        if let Some(table) = table {
            let flags = table.u16(0);
            out += "<c:dTable>";
            for (bit, name) in [
                (0, "showHorzBorder"),
                (1, "showVertBorder"),
                (2, "showOutline"),
                (3, "showKeys"),
            ] {
                out += &flag(name, flags >> bit & 1 != 0);
            }
            // Its look is that of the legend it is in the place of.
            if let Some(legend) = table.first(0x1015) {
                if let Some(frame) = legend.first(FRAME) {
                    out += &self.look(frame, 0, Kind::Frame);
                }
                out += &self.legend_text(legend);
            }
            out += "</c:dTable>";
        }
        let primary = axes.first().copied();
        let frame = primary.and_then(|a| a.after(|n| n.kind == 0x1035, FRAME));
        match frame {
            Some(frame) => out += &self.look(frame, 0, Kind::Frame),
            // Without a frame it is not there, which is not what is chosen
            // in turn.
            None => out += "<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>",
        }
        out + "</c:plotArea>"
    }

    /// One kind of drawing and its series.
    fn group(&mut self, group: &Group<'a>, place: usize) -> String {
        let kind = group.kind;
        let node = group.node;
        let flags = kind.u16(match kind.kind {
            0x1017 | 0x1019 | 0x101B => 4,
            _ => 0,
        });
        let deep = group.deep;
        let name = match (kind.kind, deep.is_some()) {
            (0x1017, false) => "barChart",
            (0x1017, true) => "bar3DChart",
            (0x1018, false) => "lineChart",
            (0x1018, true) => "line3DChart",
            (0x1019, _) if kind.u16(2) > 0 => "doughnutChart",
            (0x1019, false) => "pieChart",
            (0x1019, true) => "pie3DChart",
            (0x101A, false) => "areaChart",
            (0x101A, true) => "area3DChart",
            (0x101B, _) if flags & 1 != 0 => "bubbleChart",
            (0x101B, _) => "scatterChart",
            (0x103F, _) => "surface3DChart",
            (0x1061, _) => "ofPieChart",
            _ => "radarChart",
        };
        let is_line = kind.kind == 0x1018;
        // High, low and close are lines with nothing drawn for them.
        let is_stock = is_line
            && deep.is_none()
            && (2..=5).contains(&self.members(place).len())
            && node.of(0x101C).any(|n| n.u16(0) == 1)
            && self.members(place).iter().all(|s| self.is_unlined(s, node));
        let name = if is_stock { "stockChart" } else { name };
        let mut out = format!("<c:{name}>");
        let stacks = |stacked: u16, whole: u16| {
            if flags & whole != 0 {
                Some("percentStacked")
            } else if flags & stacked != 0 {
                Some("stacked")
            } else {
                None
            }
        };
        match kind.kind {
            0x1017 => {
                out += &element("barDir", if flags & 1 != 0 { "bar" } else { "col" });
                let beside = match deep {
                    Some(deep) if deep.u16(12) & 2 == 0 => "standard",
                    _ => "clustered",
                };
                out += &element("grouping", stacks(2, 4).unwrap_or(beside));
            }
            0x1018 | 0x101A if !is_stock => {
                out += &element("grouping", stacks(1, 2).unwrap_or("standard"));
            }
            0x101B if name == "scatterChart" => {
                out += &element("scatterStyle", "lineMarker");
            }
            0x103E | 0x1040 => {
                let has = |node: &Node| {
                    let marker = node.first(DATA_FORMAT).and_then(|d| d.first(MARKER));
                    marker.is_some_and(|m| m.u16(8) != 0)
                };
                let style = if kind.kind == 0x1040 {
                    "filled"
                } else if has(node) || self.members(place).iter().any(|(_, s)| has(s)) {
                    "marker"
                } else {
                    "standard"
                };
                out += &element("radarStyle", style);
            }
            0x103F => out += &flag("wireframe", flags & 1 == 0),
            0x1061 => {
                out += &element("ofPieType", if kind.u8(0) == 2 { "bar" } else { "pie" });
            }
            _ => {}
        }
        let varied = node.u16(16) & 1 != 0;
        if !matches!(name, "stockChart" | "surface3DChart") {
            out += &flag("varyColors", varied);
        }
        for (i, series) in self.members(place) {
            if !self.has_room(SOME_SERIES) {
                break;
            }
            let room = *self.with.room;
            let xml = self.series(series, i, name, node);
            // With its points and labels, which counted themselves.
            *self.with.room = room.saturating_sub(xml.len());
            out += &xml;
        }
        if name == "surface3DChart"
            && let Some((_, first)) = self.members(place).first()
        {
            let mut bands: Vec<&Node> = first.of(DATA_FORMAT).take(256).collect();
            bands.retain(|band| band.u16(0) != 0xFFFF);
            bands.sort_by_key(|band| band.u16(0));
            bands.dedup_by_key(|band| band.u16(0));
            if !bands.is_empty() {
                out += "<c:bandFmts>";
                for band in bands {
                    let look = self.look(band, 0, Kind::Series);
                    let _ = write!(
                        out,
                        "<c:bandFmt>{}{look}</c:bandFmt>",
                        element("idx", band.u16(0))
                    );
                }
                out += "</c:bandFmts>";
            }
        }
        let lines = |reader: &mut Self, context: u16, name: &str| {
            let id = [0, 1, 3, 2][usize::from(context)];
            if !node.of(0x101C).any(|n| n.u16(0) == id) {
                return String::new();
            }
            let look = reader.look(node, context, Kind::Group);
            format!("<c:{name}>{look}</c:{name}>")
        };
        match name {
            "barChart" => {
                out += &element("gapWidth", kind.u16(2).min(500));
                let over = -i32::from(kind.i16(0));
                if over != 0 {
                    out += &element("overlap", over.clamp(-100, 100));
                }
                out += &lines(self, 3, "serLines");
            }
            "bar3DChart" => {
                out += &element("gapWidth", kind.u16(2).min(500));
                if let Some(deep) = deep {
                    out += &element("gapDepth", deep.u16(10).min(500));
                }
                // The group's own knows no top that is cut.
                let of_series = self
                    .members(place)
                    .first()
                    .and_then(|(_, s)| self.shape_of(s));
                let shape = of_series.or_else(|| self.shape_of(node));
                out += &element("shape", shape.unwrap_or("box"));
            }
            "area3DChart" => {
                out += &lines(self, 0, "dropLines");
                if let Some(deep) = deep {
                    out += &element("gapDepth", deep.u16(10).min(500));
                }
            }
            "lineChart" | "stockChart" => {
                out += &lines(self, 0, "dropLines");
                out += &lines(self, 1, "hiLowLines");
                out += &self.bars_between(node);
                let marked = |look: &Node| look.first(MARKER).is_none_or(|m| m.u16(8) != 0);
                let any = self
                    .members(place)
                    .iter()
                    .any(|(_, s)| whole_look(s).or(node.first(DATA_FORMAT)).is_none_or(marked));
                if name == "lineChart" && any {
                    out += &flag("marker", true);
                }
            }
            "line3DChart" => {
                out += &lines(self, 0, "dropLines");
                if let Some(deep) = deep {
                    out += &element("gapDepth", deep.u16(10).min(500));
                }
            }
            "areaChart" => out += &lines(self, 0, "dropLines"),
            "pieChart" => out += &element("firstSliceAng", kind.u16(0).min(360)),
            "doughnutChart" => {
                out += &element("firstSliceAng", kind.u16(0).min(360));
                out += &element("holeSize", kind.u16(2).clamp(10, 90));
            }
            "bubbleChart" => {
                out += &element("bubbleScale", kind.u16(0).min(300));
                out += &flag("showNegBubbles", flags & 2 != 0);
                out += &element(
                    "sizeRepresents",
                    if kind.u16(2) == 2 { "w" } else { "area" },
                );
            }
            "ofPieChart" => {
                out += &element("gapWidth", kind.u16(10).min(500));
                if kind.u8(1) == 0 {
                    let (split, place) = match kind.u16(2) {
                        1 => ("val", kind.f64(12)),
                        2 => ("percent", kind.u16(6).into()),
                        3 => ("cust", 0.),
                        _ => ("pos", kind.u16(4).into()),
                    };
                    out += &element("splitType", split);
                    if split == "cust" {
                        out += &custom_split(node.first(0x1067));
                    } else {
                        out += &element("splitPos", plain(place));
                    }
                }
                out += &element("secondPieSize", kind.u16(8).clamp(5, 200));
                out += &lines(self, 3, "serLines");
            }
            _ => {}
        }
        if !matches!(
            name,
            "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart"
        ) {
            let first = 1 + u32::from(group.second) * 10;
            out += &element("axId", first);
            out += &element("axId", first + 1);
            if name == "surface3DChart" || has_depth(group) {
                out += &element("axId", first + 2);
            }
        }
        out + &format!("</c:{name}>")
    }

    /// The series of a group, with their places among all.
    fn members(&self, place: usize) -> Vec<(usize, &'a Node<'a>)> {
        let all = self.series.iter().copied().enumerate();
        all.filter(|(_, s)| {
            s.first(0x104A).is_none()
                && s.first(0x1045).map_or(0, |n| usize::from(n.u16(0))) == place
        })
        .collect()
    }

    /// Whether a series has no line, by itself or as its group has it.
    fn is_unlined(&self, (_, series): &(usize, &Node), group: &Node) -> bool {
        let own = whole_look(series).and_then(|d| d.first(LINE));
        let line = own.or_else(|| group.first(DATA_FORMAT)?.first(LINE));
        line.is_some_and(|l| l.u16(4) == 5)
    }

    fn shape_of(&self, node: &Node) -> Option<&'static str> {
        let shape = node.first(DATA_FORMAT)?.first(0x105F)?;
        Some(match (shape.u8(0), shape.u8(1)) {
            (0, 0) => "box",
            (0, 1) => "pyramid",
            (0, _) => "pyramidToMax",
            (_, 0) => "cylinder",
            (_, 1) => "cone",
            _ => "coneToMax",
        })
    }

    /// The bars between the first and the last of the lines.
    fn bars_between(&mut self, node: &Node) -> String {
        let bars: Vec<&Node> = node.of(0x103D).take(2).collect();
        let Some(first) = bars.first() else {
            return String::new();
        };
        let mut out = format!(
            "<c:upDownBars>{}",
            element("gapWidth", first.u16(0).min(500))
        );
        for (bar, name) in bars.iter().zip(["upBars", "downBars"]) {
            let look = self.look(bar, 0, Kind::Frame);
            let _ = write!(out, "<c:{name}>{look}</c:{name}>");
        }
        out + "</c:upDownBars>"
    }

    /// The values or names a series is drawn from.
    fn source(&mut self, series: &Node, place: usize, id: u8, list: u16) -> Option<String> {
        let link = series.of(0x1051).find(|n| n.u8(0) == id)?;
        let formula = self.formula(series, id);
        let place = u16::try_from(place).ok()?;
        let kept = self.values.get(&(list, place));
        let is_text = kept.is_some_and(|v| v.iter().any(|(_, v)| matches!(v, Value::Text(_))))
            || id == 2 && kept.is_none() && series.u16(0) == 3;
        let count = usize::from(series.u16(match id {
            1 => 6,
            2 => 4,
            _ => 10,
        }));
        let mut points = String::new();
        if let Some(kept) = kept {
            let mut done = None;
            for (at, value) in kept {
                if done.is_some_and(|done| *at <= done) {
                    continue;
                }
                done = Some(*at);
                let text = match value {
                    Value::Number(n) => plain(*n),
                    Value::Text(text) => clean(text),
                };
                let _ = write!(points, r#"<c:pt idx="{at}"><c:v>{text}</c:v></c:pt>"#);
            }
        }
        let format = if is_text {
            String::new()
        } else {
            let code = self.with.codes.get(&link.u16(4)).cloned();
            let code = code.filter(|_| link.u16(2) & 1 != 0);
            let code = code.unwrap_or_else(|| "General".to_owned());
            format!("<c:formatCode>{}</c:formatCode>", escape(&code))
        };
        let inside = format!(r#"{format}<c:ptCount val="{count}"/>{points}"#);
        let kind = if is_text { "str" } else { "num" };
        match formula {
            Some(formula) => {
                // One without what it showed is read from its cells.
                let cache = if points.is_empty() {
                    String::new()
                } else {
                    format!("<c:{kind}Cache>{inside}</c:{kind}Cache>")
                };
                Some(format!(
                    "<c:{kind}Ref><c:f>{}</c:f>{cache}</c:{kind}Ref>",
                    escape(&formula)
                ))
            }
            None if points.is_empty() => None,
            None => Some(format!("<c:{kind}Lit>{inside}</c:{kind}Lit>")),
        }
    }

    fn series(&mut self, node: &'a Node<'a>, place: usize, name: &str, group: &Node) -> String {
        let looks: HashMap<u16, &'a Node<'a>> = {
            let mut out = HashMap::new();
            for look in node.of(DATA_FORMAT).take(MOST_POINTS) {
                out.entry(look.u16(0)).or_insert(look);
            }
            out
        };
        let whole = looks.get(&0xFFFF).copied();
        let of_group = group.first(DATA_FORMAT);
        let order = whole.map_or(place, |w| usize::from(w.u16(4)));
        let mut out = String::from("<c:ser>");
        out += &element("idx", place);
        out += &element("order", order);
        let title = node.first(0x100D).and_then(series_text);
        if let Some(formula) = self.formula(node, 0) {
            let cache = title.map_or_else(String::new, |title| {
                format!(
                    r#"<c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{}</c:v></c:pt></c:strCache>"#,
                    clean(&title)
                )
            });
            let _ = write!(
                out,
                "<c:tx><c:strRef><c:f>{}</c:f>{cache}</c:strRef></c:tx>",
                escape(&formula)
            );
        } else if let Some(title) = title {
            let _ = write!(out, "<c:tx><c:v>{}</c:v></c:tx>", clean(&title));
        }
        let lines = matches!(
            name,
            "lineChart" | "scatterChart" | "radarChart" | "stockChart"
        );
        let look = whole.filter(|w| w.first(LINE).is_some() || w.first(AREA).is_some());
        let own_look = match look.or(of_group) {
            Some(look) => self.series_look(look, order, lines),
            None => String::new(),
        };
        out += &own_look;
        let mut own_marker = String::new();
        let is_pie = matches!(
            name,
            "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart"
        );
        let fill = whole.and_then(|w| w.first(AREA));
        let invert = fill.is_some_and(|a| a.u16(10) & 2 != 0);
        if matches!(name, "barChart" | "bar3DChart" | "bubbleChart") {
            out += &flag("invertIfNegative", invert);
        }
        if lines {
            let marked = whole.filter(|w| w.first(MARKER).is_some()).or(of_group);
            if let Some(marked) = marked {
                own_marker = self.marker(marked, true);
                out += &own_marker;
            }
        }
        let far = |node: &Node| node.first(0x100B).map_or(0, |n| n.i16(0)).clamp(0, 400);
        let apart = whole.or(of_group).map_or(0, far);
        if is_pie && apart > 0 {
            out += &element("explosion", apart);
        }
        let mut points: Vec<(&u16, &&Node)> = looks.iter().filter(|(p, _)| **p != 0xFFFF).collect();
        points.sort_by_key(|(point, _)| **point);
        // Those are of the bands, which are the group's.
        if name.starts_with("surface") {
            points.clear();
        }
        for (point, look) in points {
            if !self.has_room(SOME_POINTS) {
                break;
            }
            let start = out.len();
            out += &format!("<c:dPt>{}", element("idx", point));
            if matches!(name, "barChart" | "bar3DChart" | "bubbleChart") {
                let invert = look.first(AREA).is_some_and(|a| a.u16(10) & 2 != 0);
                out += &flag("invertIfNegative", invert);
            }
            if lines {
                out += &self.marker(look, true);
            }
            out += &flag("bubble3D", false);
            if is_pie && far(look) != apart {
                out += &element("explosion", far(look));
            }
            out += &self.series_look(look, usize::from(*point), lines);
            out += "</c:dPt>";
            self.spend(out.len() - start);
        }
        let labels = self.labels(place, whole.or(of_group), name, group);
        self.keep_format(place, &own_look, &own_marker, &labels);
        out += &labels;
        out += &self.beside(place, matches!(name, "scatterChart" | "bubbleChart"));
        let (names, values) = if matches!(name, "scatterChart" | "bubbleChart") {
            ("xVal", "yVal")
        } else {
            ("cat", "val")
        };
        for (id, list, name) in [(2, 2, names), (1, 1, values)] {
            if let Some(source) = self.source(node, place, id, list) {
                let _ = write!(out, "<c:{name}>{source}</c:{name}>");
            }
        }
        let smooth = whole
            .or(of_group)
            .and_then(|w| w.first(0x105D))
            .is_some_and(|n| n.u16(0) & 1 != 0);
        match name {
            "lineChart" | "scatterChart" => out += &flag("smooth", smooth),
            "bubbleChart" => {
                if let Some(source) = self.source(node, place, 3, 3) {
                    let _ = write!(out, "<c:bubbleSize>{source}</c:bubbleSize>");
                }
                let deep = whole
                    .or(of_group)
                    .and_then(|w| w.first(0x105D))
                    .is_some_and(|n| n.u16(0) & 2 != 0);
                out += &flag("bubble3D", deep);
            }
            "bar3DChart" => {
                if let Some(shape) = self.shape_of(node) {
                    out += &element("shape", shape);
                }
            }
            _ => {}
        }
        out + "</c:ser>"
    }

    /// The look of a series or a point. The records say what colour one has
    /// that chose none: newer versions would choose another.
    fn series_look(&mut self, node: &Node, order: usize, lines: bool) -> String {
        let out = self.look(node, 0, Kind::Series);
        if !out.is_empty() || node.stream(SHAPE_XML, 0).is_some() {
            return if lines { without_fill(&out) } else { out };
        }
        // Those chosen in turn: eight for insides, and eight for lines.
        let from = if lines { 24 } else { 16 };
        let color = self.with.with.palette.get(from + order % 8);
        let color = hex(color.map_or(&[0; 3], |c| c));
        let fill = format!(r#"<a:solidFill><a:srgbClr val="{color}"/></a:solidFill>"#);
        if lines {
            format!(r#"<c:spPr><a:ln w="12700">{fill}</a:ln></c:spPr>"#)
        } else {
            format!(
                r#"<c:spPr>{fill}<a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></c:spPr>"#
            )
        }
    }

    /// The labels at the points of a series.
    fn labels(&mut self, place: usize, whole: Option<&Node>, name: &str, group: &Node) -> String {
        let place = u16::try_from(place).unwrap_or(u16::MAX);
        let mut own: Vec<(u16, &'a Node<'a>)> = self.labels.remove(&place).unwrap_or_default();
        own.sort_by_key(|(point, _)| *point);
        own.dedup_by_key(|(point, _)| *point);
        let all = own.pop_if(|(point, _)| *point == 0xFFFF).map(|(_, n)| n);
        // Older versions say only which of them there are.
        let shown = whole
            .and_then(|w| w.first(0x100C))
            .or_else(|| group.first(DATA_FORMAT)?.first(0x100C))
            .map_or(0, |n| n.u16(0));
        if own.is_empty() && all.is_none() && shown & 0x77 == 0 {
            return String::new();
        }
        let mut out = String::from("<c:dLbls>");
        for (point, node) in own {
            if !self.has_room(SOME_POINTS) {
                break;
            }
            let start = out.len();
            let _ = write!(out, "<c:dLbl>{}", element("idx", point));
            if node.u16(24) & 0x40 != 0 {
                out += "<c:delete val=\"1\"/></c:dLbl>";
                continue;
            }
            out += &self.layout(node, false);
            out += &self.said(node);
            out += &self.label(node, name);
            out += "</c:dLbl>";
            self.spend(out.len() - start);
        }
        match all {
            Some(node) => out += &self.label(node, name),
            None => {
                for (bit, name) in [
                    (3, "showLegendKey"),
                    (0, "showVal"),
                    (4, "showCatName"),
                    (6, "showSerName"),
                    (1, "showPercent"),
                    (5, "showBubbleSize"),
                ] {
                    let both = shown & 4 != 0 && matches!(bit, 1 | 4);
                    out += &flag(name, bit != 3 && (shown >> bit & 1 != 0 || both));
                }
            }
        }
        if matches!(name, "pieChart" | "pie3DChart" | "ofPieChart") {
            let lines = group.first(0x1019).is_some_and(|n| n.u16(4) & 2 != 0);
            out += &flag("showLeaderLines", lines);
            if lines && group.of(0x101C).any(|n| n.u16(0) == 3) {
                let look = self.look(group, 2, Kind::Group);
                let _ = write!(out, "<c:leaderLines>{look}</c:leaderLines>");
            }
        }
        out + "</c:dLbls>"
    }

    /// What a label shows and how.
    fn label(&mut self, node: &Node, name: &str) -> String {
        let mut out = self.format(node.first(0x104E), node);
        if let Some(frame) = node.first(FRAME) {
            out += &self.look(frame, 0, Kind::Frame);
        }
        out += &self.text_look(node, None);
        let place = match (node.u16(28) & 15, name) {
            (
                _,
                "areaChart" | "area3DChart" | "doughnutChart" | "bar3DChart" | "radarChart"
                | "surface3DChart" | "stockChart",
            ) => None,
            (1, _) => Some("outEnd"),
            (2, _) => Some("inEnd"),
            (3, _) => Some("ctr"),
            (4, "barChart") => Some("inBase"),
            (5, _) => Some("t"),
            (6, _) => Some("b"),
            (7, _) => Some("l"),
            (8, _) => Some("r"),
            (9, "pieChart" | "pie3DChart" | "ofPieChart") => Some("bestFit"),
            _ => None,
        };
        let fits = |place: &str| match name {
            "lineChart" | "scatterChart" | "bubbleChart" => {
                matches!(place, "t" | "b" | "l" | "r" | "ctr")
            }
            "barChart" => matches!(place, "outEnd" | "inEnd" | "ctr" | "inBase"),
            _ => matches!(place, "outEnd" | "inEnd" | "ctr" | "bestFit"),
        };
        if let Some(place) = place.filter(|p| fits(p)) {
            out += &element("dLblPos", place);
        }
        let flags = node.u16(24);
        let key = flags & 2 != 0;
        let more = node.first(0x086B);
        let shown = match more {
            Some(more) => {
                let bit = |n: u32| more.u16(12) >> n & 1 != 0;
                [bit(2), bit(1), bit(0), bit(3), bit(4)]
            }
            None => {
                let both = flags & 0x0800 != 0;
                [
                    flags & 4 != 0,
                    flags & 0x4000 != 0 || both,
                    false,
                    flags & 0x1000 != 0 || both,
                    flags & 0x2000 != 0,
                ]
            }
        };
        out += &flag("showLegendKey", key);
        for (shown, name) in shown.into_iter().zip([
            "showVal",
            "showCatName",
            "showSerName",
            "showPercent",
            "showBubbleSize",
        ]) {
            out += &flag(name, shown);
        }
        let between = more.and_then(|n| super::text(&mut Bytes(n.data.get(14..)?)));
        if let Some(between) =
            between.filter(|b| !b.is_empty() && shown.iter().filter(|s| **s).count() > 1)
        {
            let _ = write!(out, "<c:separator>{}</c:separator>", clean(&between));
        }
        out
    }

    /// The trend lines and the bars of errors of the series at `place`.
    fn beside(&mut self, place: usize, both_ways: bool) -> String {
        let mut trends = String::new();
        // The bars of one way: the record, and which halves there are.
        let mut bars: Vec<(bool, Vec<(usize, &'a Node<'a>)>)> = Vec::new();
        let all: Vec<(usize, &'a Node<'a>)> = self
            .series
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, s)| {
                s.first(0x104A)
                    .is_some_and(|p| usize::from(p.u16(0)) == place + 1)
            })
            .collect();
        for (i, node) in all {
            if let Some(trend) = node.first(0x104B) {
                trends += &self.trend(node, trend, i);
            } else if let Some(bar) = node.first(0x105B) {
                let across = matches!(bar.u8(0), 1 | 2);
                match bars.iter_mut().find(|(way, _)| *way == across) {
                    Some((_, list)) => list.push((i, node)),
                    None => bars.push((across, vec![(i, node)])),
                }
            }
        }
        for (across, list) in bars {
            trends += &self.error_bars(across, &list, both_ways);
        }
        trends
    }

    fn trend(&mut self, node: &'a Node<'a>, trend: &Node, place: usize) -> String {
        let mut out = String::from("<c:trendline>");
        if let Some(name) = node.first(0x100D).and_then(series_text) {
            let _ = write!(out, "<c:name>{}</c:name>", clean(&name));
        }
        if let Some(look) = whole_look(node) {
            out += &without_fill(&self.look(look, 0, Kind::Series));
        }
        let order = trend.u8(1);
        let kind = match (trend.u8(0), order) {
            (0, 0 | 1) => "linear",
            (0, _) => "poly",
            (1, _) => "exp",
            (2, _) => "log",
            (3, _) => "power",
            _ => "movingAvg",
        };
        out += &element("trendlineType", kind);
        if kind == "poly" {
            out += &element("order", order.clamp(2, 6));
        } else if kind == "movingAvg" {
            out += &element("period", order.max(2));
        }
        let of = |at: usize| trend.f64(at);
        for (at, name) in [(12, "forward"), (20, "backward")] {
            if of(at) > 0. {
                out += &element(name, plain(of(at)));
            }
        }
        // One without has a number that is none.
        if trend.u16(8) != 0xFFFF && kind != "movingAvg" {
            let raw = trend.data.get(2..10).and_then(|d| d.try_into().ok());
            let value = f64::from_le_bytes(raw.unwrap_or([0xFF; 8]));
            if value.is_finite() {
                out += &element("intercept", plain(value));
            }
        }
        out += &flag("dispRSqr", trend.u8(11) != 0);
        out += &flag("dispEq", trend.u8(10) != 0);
        let place = u16::try_from(place).unwrap_or(u16::MAX);
        let label = self.labels.remove(&place).unwrap_or_default();
        if let Some((_, label)) = label.first() {
            out += "<c:trendlineLbl>";
            out += &self.layout(label, false);
            out += &self.said(label);
            let format = self.format(label.first(0x104E), label);
            out += if format.is_empty() {
                r#"<c:numFmt formatCode="General" sourceLinked="0"/>"#
            } else {
                &format
            };
            if let Some(frame) = label.first(FRAME) {
                out += &self.look(frame, 0, Kind::Frame);
            }
            out += &self.text_look(label, None);
            out += "</c:trendlineLbl>";
        }
        out + "</c:trendline>"
    }

    fn error_bars(&mut self, across: bool, list: &[(usize, &'a Node<'a>)], both: bool) -> String {
        let half = |plus: bool| {
            list.iter().find(|(_, n)| {
                n.first(0x105B)
                    .is_some_and(|b| matches!(b.u8(0), 1 | 3) == plus)
            })
        };
        let (plus, minus) = (half(true), half(false));
        let Some((_, first)) = minus.or(plus) else {
            return String::new();
        };
        let Some(bar) = first.first(0x105B) else {
            return String::new();
        };
        let mut out = String::from("<c:errBars>");
        if both {
            out += &element("errDir", if across { "x" } else { "y" });
        }
        let sides = match (plus.is_some(), minus.is_some()) {
            (true, true) => "both",
            (true, false) => "plus",
            _ => "minus",
        };
        out += &element("errBarType", sides);
        let kind = match bar.u8(1) {
            1 => "percentage",
            2 => "fixedVal",
            3 => "stdDev",
            4 => "cust",
            _ => "stdErr",
        };
        out += &element("errValType", kind);
        out += &flag("noEndCap", bar.u8(2) == 0);
        if kind == "cust" {
            for (side, name) in [(plus, "plus"), (minus, "minus")] {
                if let Some((place, node)) = side
                    && let Some(source) = self.source(node, *place, 1, 1)
                {
                    let _ = write!(out, "<c:{name}>{source}</c:{name}>");
                }
            }
        } else if kind != "stdErr" {
            out += &element("val", plain(bar.f64(4)));
        }
        if let Some(look) = whole_look(first) {
            out += &without_fill(&self.look(look, 0, Kind::Series));
        }
        out + "</c:errBars>"
    }

    // The axes.

    fn axes(&mut self, node: &'a Node<'a>, group: &Group<'a>) -> String {
        if matches!(group.kind.kind, 0x1019 | 0x1061) {
            return String::new();
        }
        let first = 1 + u32::from(group.second) * 10;
        let of = |kind: u16| node.of(0x101D).find(|a| a.u16(0) == kind);
        let (across, up) = (of(0), of(1));
        // One of two axes of values goes along the points.
        let both = group.kind.kind == 0x101B;
        let on_side = group.kind.kind == 0x1017 && group.kind.u16(4) & 1 != 0;
        let mut out = String::new();
        let sides = |other: Option<&Node>, along: bool| -> &'static str {
            let far = if along {
                // Where the values say it crosses.
                other.and_then(|a| a.first(0x101F)).is_some_and(|v| {
                    let flags = v.u16(40);
                    (flags & 0x80 != 0) != (flags & 0x40 != 0)
                })
            } else {
                let turned = other.and_then(|a| a.first(0x1020));
                turned.is_some_and(|c| {
                    let flags = c.u16(6);
                    (flags & 2 != 0) != (flags & 4 != 0)
                })
            };
            match (along != on_side, far) {
                (true, false) => "b",
                (true, true) => "t",
                (false, false) => "l",
                (false, true) => "r",
            }
        };
        for (axis, other, along) in [(across, up, true), (up, across, false)] {
            let ids = if along {
                [first, first + 1]
            } else {
                [first + 1, first]
            };
            out += &self.axis(
                node,
                axis,
                other,
                ids,
                along,
                both,
                sides(other, along),
                group,
            );
        }
        if has_depth(group) || group.kind.kind == 0x103F {
            let ids = [first + 2, first];
            let mut xml = format!(
                "<c:serAx>{}<c:scaling>{}</c:scaling>",
                element("axId", ids[0]),
                element("orientation", "minMax")
            );
            let axis = of(2);
            xml += &flag("delete", axis.is_none_or(is_deleted));
            xml += &element("axPos", "b");
            if let Some(axis) = axis {
                xml += &self.grid(axis);
                xml += &self.axis_title(node, 7);
                xml += &self.ticks(axis);
                xml += &self.axis_look(axis);
            }
            xml += &element("crossAx", ids[1]);
            xml += &element("crosses", "autoZero");
            out += &(xml + "</c:serAx>");
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn axis(
        &mut self,
        axes: &'a Node<'a>,
        axis: Option<&'a Node<'a>>,
        other: Option<&'a Node<'a>>,
        ids: [u32; 2],
        along: bool,
        both: bool,
        side: &str,
        group: &Group,
    ) -> String {
        let more = axis.map(Node::more).unwrap_or_default();
        let values = axis.and_then(|a| a.first(0x101F));
        let names = axis.and_then(|a| a.first(0x1020));
        let dates = axis.and_then(|a| a.first(0x1062));
        let has_values = !along || both;
        let is_dates = !has_values && dates.is_some_and(|d| d.u16(16) & 0x10 != 0);
        let name = match (has_values, is_dates) {
            (true, _) => "valAx",
            (_, true) => "dateAx",
            _ => "catAx",
        };
        let mut out = format!("<c:{name}>{}<c:scaling>", element("axId", ids[0]));
        let mut turned = false;
        if let Some(values) = values.filter(|_| has_values) {
            let flags = values.u16(40);
            turned = flags & 0x40 != 0;
            let log = flags & 0x20 != 0;
            let real = |v: f64| {
                if log {
                    10_f64.powf(v.clamp(-300., 300.))
                } else {
                    v
                }
            };
            if log {
                let base = number_in(&more, 0).filter(|b| (2. ..=1000.).contains(b));
                out += &element("logBase", plain(base.unwrap_or(10.)));
            }
            out += &element("orientation", if turned { "maxMin" } else { "minMax" });
            for (bit, at, tag, name) in [(2, 8, 0x55, "max"), (1, 0, 0x56, "min")] {
                if flags & bit == 0 {
                    let value = number_in(&more, tag).unwrap_or_else(|| real(values.f64(at)));
                    out += &element(name, plain(value));
                }
            }
        } else {
            turned = names.is_some_and(|n| n.u16(6) & 4 != 0) || turned;
            out += &element("orientation", if turned { "maxMin" } else { "minMax" });
            if let Some(dates) = dates.filter(|_| is_dates) {
                let flags = dates.u16(16);
                for (bit, at, name) in [(2, 2, "max"), (1, 0, "min")] {
                    if flags & bit == 0 {
                        out += &element(name, dates.u16(at));
                    }
                }
            }
        }
        out += "</c:scaling>";
        out += &flag("delete", axis.is_none_or(is_deleted));
        out += &element("axPos", side);
        let axis = axis.unwrap_or(self.nothing);
        out += &self.grid(axis);
        out += &self.axis_title(axes, if along { 3 } else { 2 });
        out += &self.format(axis.first(0x104E), axis);
        out += &self.ticks(axis);
        out += &self.axis_look(axis);
        out += &element("crossAx", ids[1]);
        // Where it crosses is said by the other.
        out += &crossing(other, has_values && !both);
        if name == "valAx" {
            let between = match other.and_then(|o| o.first(0x1020)) {
                Some(names) if !both => names.u16(6) & 1 != 0,
                _ => !both,
            };
            out += &element("crossBetween", if between { "between" } else { "midCat" });
            if let Some(values) = values {
                let flags = values.u16(40);
                let log = flags & 0x20 != 0;
                for (bit, at, name) in [(4, 16, "majorUnit"), (8, 24, "minorUnit")] {
                    let unit = values.f64(at);
                    let unit = if log {
                        10_f64.powf(unit.clamp(-300., 300.))
                    } else {
                        unit
                    };
                    if flags & bit == 0 && unit > 0. {
                        out += &element(name, plain(unit));
                    }
                }
            }
            out += &self.units(axis);
            return out + &format!("</c:{name}>");
        }
        let auto = dates.is_none_or(|d| d.u16(16) & 0x80 != 0);
        out += &flag("auto", auto);
        let label = axis.first(0x0856);
        if name == "catAx" {
            let align = match label.map_or(2, |l| l.u16(6)) {
                1 => "l",
                3 => "r",
                _ => "ctr",
            };
            out += &element("lblAlgn", align);
        }
        out += &element("lblOffset", label.map_or(100, |l| l.u16(4)).min(1000));
        if let Some(dates) = dates.filter(|_| is_dates) {
            let flags = dates.u16(16);
            let unit = |n: u16| match n {
                0 => "days",
                1 => "months",
                _ => "years",
            };
            if flags & 0x20 == 0 {
                out += &element("baseTimeUnit", unit(dates.u16(12)));
            }
            // Excel writes the units it chose by itself as if they were given,
            // and beside them what they are; not so those that were given.
            for (bit, at, tag, names) in [
                (4, 4, 0x53, ["majorUnit", "majorTimeUnit"]),
                (8, 8, 0x54, ["minorUnit", "minorTimeUnit"]),
            ] {
                if flags & bit == 0 && number_in(&more, tag).is_none() {
                    out += &element(names[0], dates.u16(at).max(1));
                    out += &element(names[1], unit(dates.u16(at + 2)));
                }
            }
        } else {
            if let Some(names) = names {
                let is_auto = label.is_some_and(|l| l.u16(8) & 2 != 0);
                for (at, name, default) in [
                    (
                        2,
                        "tickLblSkip",
                        is_auto || label.is_some() && names.u16(2) == 1,
                    ),
                    (4, "tickMarkSkip", label.is_some() && names.u16(4) == 1),
                ] {
                    let skip = names.u16(at);
                    if !default && skip > 0 {
                        out += &element(name, skip);
                    }
                }
            }
            let single = number_in(&more, 0x2E).unwrap_or(0.) != 0.;
            out += &flag("noMultiLvlLbl", single);
        }
        let _ = group;
        out + &format!("</c:{name}>")
    }

    /// The lines across the plot at an axis's marks.
    fn grid(&mut self, axis: &Node) -> String {
        let mut out = String::new();
        for (id, name) in [(1, "majorGridlines"), (2, "minorGridlines")] {
            if axis.of(0x1021).any(|n| n.u16(0) == id) {
                let look = self.look(axis, id, Kind::Axis);
                let _ = write!(out, "<c:{name}>{look}</c:{name}>");
            }
        }
        out
    }

    fn axis_title(&mut self, axes: &'a Node<'a>, link: u16) -> String {
        match axes.of(TEXT).find(|t| linked(t, link)) {
            Some(title) if title.u16(24) & 0x40 == 0 => self.title(title, "title"),
            _ => String::new(),
        }
    }

    /// The marks at an axis and its labels' place.
    fn ticks(&mut self, axis: &Node) -> String {
        let tick = axis.first(0x101E);
        let mark = |at: usize| match tick.map_or(2, |t| t.u8(at)) {
            0 => "none",
            1 => "in",
            2 => "out",
            _ => "cross",
        };
        let place = match tick.map_or(3, |t| t.u8(2)) {
            0 => "none",
            1 => "low",
            2 => "high",
            _ => "nextTo",
        };
        element("majorTickMark", mark(0))
            + &element("minorTickMark", mark(1))
            + &element("tickLblPos", place)
    }

    fn axis_look(&mut self, axis: &Node) -> String {
        if axis.kids.is_empty() || is_deleted(axis) && axis.stream(SHAPE_XML, 0).is_none() {
            return String::new();
        }
        let mut out = self.look(axis, 0, Kind::Axis);
        let font = self.font_of(axis);
        if let Some(xml) = axis
            .first(TEXT_XML)
            .and_then(|n| kept(n, 20, "txPr"))
            .filter(|xml| self.is_like(xml, font))
        {
            return out + &xml;
        }
        if let Some(tick) = axis.first(0x101E) {
            let flags = tick.u16(24);
            let color = tick.data.get(4..8).filter(|_| flags & 1 == 0);
            let turn = if flags & 0x20 != 0 {
                u16::MAX
            } else {
                tick.u16(28)
            };
            out += &self.text_xml(font, color, turn);
        }
        out
    }

    /// The number format a record gives.
    fn format(&mut self, format: Option<&Node>, node: &Node) -> String {
        let code = format.and_then(|f| self.with.codes.get(&f.u16(0)).cloned());
        let has = format.is_some();
        let code = code.or_else(|| {
            let number = format?.u16(0);
            crate::layout::builtin_format(number.into()).map(str::to_owned)
        });
        if node.kind == 0x101D && !has {
            // That of the first values drawn along it.
            let source = self.series.iter().find_map(|s| {
                let link = s.of(0x1051).find(|n| n.u8(0) == 1)?;
                Some(link.u16(4))
            });
            let code = source.filter(|_| node.first(0x101F).is_some());
            let code = code.and_then(|number| {
                let own = self.with.codes.get(&number).cloned();
                own.or_else(|| crate::layout::builtin_format(number.into()).map(str::to_owned))
            });
            return format!(
                r#"<c:numFmt{} sourceLinked="1"/>"#,
                attr("formatCode", code.unwrap_or_else(|| "General".to_owned()))
            );
        }
        let link = node.of(0x1051).find(|n| n.u8(0) == 0);
        let own = has || link.is_some_and(|l| l.u16(2) & 1 != 0);
        let code = code.or_else(|| {
            let number = link?.u16(4);
            let code = self.with.codes.get(&number).cloned();
            code.or_else(|| crate::layout::builtin_format(number.into()).map(str::to_owned))
        });
        match code {
            Some(code) if own => format!(
                r#"<c:numFmt{} sourceLinked="0"/>"#,
                attr("formatCode", code)
            ),
            _ => String::new(),
        }
    }

    /// The units an axis counts in, and their label.
    fn units(&mut self, axis: &'a Node<'a>) -> String {
        let Some(units) = axis.first(0x0857) else {
            return String::new();
        };
        let mut out = String::from("<c:dispUnits>");
        const UNITS: [&str; 10] = [
            "",
            "hundreds",
            "thousands",
            "tenThousands",
            "hundredThousands",
            "millions",
            "tenMillions",
            "hundredMillions",
            "billions",
            "trillions",
        ];
        match UNITS.get(usize::from(units.u16(4))) {
            Some(&"") => return String::new(),
            Some(name) => out += &element("builtInUnit", name),
            None => out += &element("custUnit", plain(units.f64(6).max(f64::MIN_POSITIVE))),
        }
        if units.u16(14) & 2 != 0 {
            match units.first(TEXT) {
                // Excel writes the label that was taken away, marked so.
                Some(label) if label.u16(24) & 0x40 != 0 => {}
                Some(label) => {
                    out += &self
                        .title(label, "dispUnitsLbl")
                        .replace(&flag("overlay", false), "")
                }
                None => out += "<c:dispUnitsLbl/>",
            }
        }
        out + "</c:dispUnits>"
    }

    // The legend.

    fn legend(&mut self, groups: &[Group<'a>]) -> String {
        let chart: &'a Node<'a> = self.chart;
        let table = chart.first(0x1063);
        let found = groups
            .iter()
            .find_map(|g| g.node.first(0x1015))
            .or_else(|| chart.first(0x1015));
        let Some(legend) = found.filter(|l| table.is_none() || l.u16(18) & 0x20 == 0) else {
            return String::new();
        };
        let mut out = String::from("<c:legend>");
        let place = match legend.first(0x089D).filter(|n| n.data.len() >= 18) {
            Some(place) => match place.u16(16) >> 1 & 15 {
                0 => "b",
                1 => "tr",
                2 => "t",
                3 => "r",
                _ => "l",
            },
            None => match legend.u8(16) {
                0 => "b",
                1 => "tr",
                2 => "t",
                4 => "l",
                _ => "r",
            },
        };
        out += &element("legendPos", place);
        // What was changed of one of its lines.
        for (i, series) in self.series.clone().into_iter().enumerate() {
            for entry in series.of(0x1043).take(MOST_POINTS) {
                let point = entry.u16(0);
                let place = if point == 0xFFFF { i } else { point.into() };
                let _ = write!(out, "<c:legendEntry>{}", element("idx", place));
                if entry.u16(2) & 1 != 0 {
                    out += &flag("delete", true);
                } else if let Some(text) = entry.first(TEXT) {
                    let own = entry.first(TEXT_XML).and_then(|n| kept(n, 20, "txPr"));
                    let font = self.font_of(text);
                    out += &match own.filter(|xml| self.is_like(xml, font)) {
                        Some(xml) => xml,
                        None => self.text_look(text, None),
                    };
                }
                out += "</c:legendEntry>";
            }
        }
        out += &self.layout(legend, true);
        let over = number_in(&legend.more(), 0x2F).is_some_and(|v| v != 0.);
        out += &flag("overlay", over);
        if let Some(frame) = legend.first(FRAME) {
            out += &self.look(frame, 0, Kind::Frame);
        }
        out += &self.legend_text(legend);
        out + "</c:legend>"
    }

    fn legend_text(&mut self, legend: &Node) -> String {
        let Some(text) = legend.first(TEXT) else {
            return String::new();
        };
        let font = self.font_of(text);
        let own = legend.first(TEXT_XML).and_then(|n| kept(n, 20, "txPr"));
        match own.filter(|xml| self.is_like(xml, font)) {
            Some(xml) => xml,
            None => self.text_look(text, None),
        }
    }
}

/// What a look is of, which says where its records are.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Frame,
    Axis,
    Group,
    Series,
    Marker,
}

/// Whether a text is the title `kind`.
fn linked(text: &Node, kind: u16) -> bool {
    text.first(0x1027).is_some_and(|l| l.u16(0) == kind)
}

/// The look of a whole series.
fn whole_look<'a>(series: &'a Node<'a>) -> Option<&'a Node<'a>> {
    series.of(DATA_FORMAT).find(|d| d.u16(0) == 0xFFFF)
}

/// Whether the series stand one behind another, each at a place of an axis
/// of its own.
fn has_depth(group: &Group) -> bool {
    let Some(deep) = group.deep else { return false };
    match group.kind.kind {
        0x1017 => deep.u16(12) & 2 == 0 && group.kind.u16(4) & 6 == 0,
        0x1018 | 0x101A => group.kind.u16(0) & 3 == 0,
        _ => false,
    }
}

/// An axis that is not shown: no line, and not one without.
fn is_deleted(axis: &Node) -> bool {
    let line = axis.after(|n| n.kind == 0x1021 && n.u16(0) == 0, LINE);
    line.is_some_and(|l| l.u16(4) == 5 && l.u16(8) & 4 == 0)
}

/// Where an axis crosses `other`, which is what says it.
fn crossing(other: Option<&Node>, names: bool) -> String {
    if names {
        let Some(range) = other.and_then(|o| o.first(0x1020)) else {
            return element("crosses", "autoZero");
        };
        let place = range.u16(0);
        let dates = other.and_then(|o| o.first(0x1062));
        if range.u16(6) & 2 != 0 {
            return element("crosses", "max");
        }
        if let Some(dates) = dates.filter(|d| d.u16(16) & 0x50 == 0x10) {
            return element("crossesAt", dates.u16(14));
        }
        return if place > 1 && dates.is_none_or(|d| d.u16(16) & 0x10 == 0) {
            element("crossesAt", place)
        } else {
            element("crosses", "autoZero")
        };
    }
    let Some(range) = other.and_then(|o| o.first(0x101F)) else {
        return element("crosses", "autoZero");
    };
    let flags = range.u16(40);
    if flags & 0x80 != 0 {
        return element("crosses", "max");
    }
    if flags & 0x10 != 0 {
        return element("crosses", "autoZero");
    }
    let at = range.f64(32);
    let at = if flags & 0x20 != 0 {
        10_f64.powf(at.clamp(-300., 300.))
    } else {
        at
    };
    element("crossesAt", plain(at))
}

/// A place given by hand: how each number is meant, and the numbers.
fn manual(inner: Option<bool>, modes: [u16; 4], numbers: [f64; 4]) -> String {
    let empty = if inner.is_some() { "<c:layout/>" } else { "" };
    if modes.iter().all(|mode| *mode == 0) && inner.is_none_or(|_| numbers == [0.; 4])
        || numbers.iter().any(|n| !(-100. ..=100.).contains(n))
    {
        return empty.to_owned();
    }
    let mut out = String::from("<c:layout><c:manualLayout>");
    if inner == Some(true) {
        out += &element("layoutTarget", "inner");
    }
    for (mode, name) in modes.iter().zip(["xMode", "yMode", "wMode", "hMode"]) {
        if *mode == 2 {
            out += &element(name, "edge");
        }
    }
    for (i, (number, name)) in numbers.iter().zip(["x", "y", "w", "h"]).enumerate() {
        // A width of nothing is one that was not given.
        if modes[i] != 0 || i > 1 && *number > 0. {
            out += &element(name, plain(*number));
        }
    }
    out + "</c:manualLayout></c:layout>"
}

/// The points a pie has in its second part.
fn custom_split(node: Option<&Node>) -> String {
    let Some(node) = node else {
        return String::new();
    };
    let count = usize::from(node.u16(0)).min(32_000);
    let bits = 8 * (1 + count / 8);
    let mut out = String::from("<c:custSplit>");
    for at in 0..count.saturating_sub(1) {
        let bit = bits - count + at;
        if node.u8(2 + bit / 8) >> (7 - bit % 8) & 1 != 0 {
            out += &element("secondPiePt", at);
        }
    }
    out + "</c:custSplit>"
}

/// How a text lies.
fn body(turn: u16) -> String {
    let (turn, way) = match turn {
        // One the program turns as it fits.
        u16::MAX => return "<a:bodyPr/>".to_owned(),
        // Letters one below another.
        0xFF => (0, "wordArtVert"),
        up @ 1..=90 => (-i32::from(up), "horz"),
        down @ 91..=180 => (i32::from(down) - 90, "horz"),
        _ => (0, "horz"),
    };
    format!(r#"<a:bodyPr rot="{}" vert="{way}"/>"#, turn * 60_000)
}

/// Text without what XML has no place for.
fn clean(text: &str) -> String {
    let said: String = text
        .chars()
        .filter(|c| *c >= ' ' || matches!(c, '\t' | '\n'))
        .filter(|c| !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .collect();
    escape(&said)
}

/// The words of a series or a title that has its own.
fn series_text(node: &Node) -> Option<String> {
    super::short_text(&mut Bytes(node.data.get(2..)?))
}

/// XML of text with the letters of `text`: Excel puts others, as many, in
/// what it keeps beside a title. `None` where there are more or less.
fn worded(xml: &str, text: &str) -> Option<String> {
    let units: Vec<u16> = text.replace("\r\n", "\n").encode_utf16().collect();
    let mut rest = &units[..];
    let mut out = String::with_capacity(xml.len());
    let Some((pieces, last)) = xml.rsplit_once("</a:t>") else {
        return units.is_empty().then(|| xml.to_owned());
    };
    for piece in pieces.split("</a:t>") {
        let (before, raw) = piece.split_once("<a:t>")?;
        // The ends of lines are between paragraphs, or marks of their own.
        for _ in 0..before.matches("</a:p>").count() + before.matches("<a:br").count() {
            rest =
                rest.split_first().map_or(
                    rest,
                    |(end, more)| {
                        if matches!(end, 10 | 13) { more } else { rest }
                    },
                );
        }
        let count = quick_xml::escape::unescape(raw)
            .ok()?
            .encode_utf16()
            .count();
        let (own, more) = rest.split_at_checked(count)?;
        rest = more;
        out += before;
        let _ = write!(out, "<a:t>{}</a:t>", clean(&String::from_utf16_lossy(own)));
    }
    if rest.iter().any(|unit| !matches!(unit, 10 | 13)) {
        return None;
    }
    Some(out + last)
}

/// A line's look, or nothing for one of which nothing is said.
fn line_xml(line: &[u8]) -> String {
    if line.len() < 10 {
        return String::new();
    }
    let of = |at: usize| u16::from_le_bytes([line[at], line[at + 1]]);
    let (kind, width) = (of(4), of(6).cast_signed());
    if kind == 5 {
        return r#"<a:ln w="25400"><a:noFill/></a:ln>"#.to_owned();
    }
    let width = match width {
        0 => 12_700,
        1 => 25_400,
        2 => 38_100,
        _ => 3175,
    };
    let color = hex(line);
    let fill = match kind {
        6..=8 => format!(
            r#"<a:pattFill prst="{}"><a:fgClr><a:srgbClr val="{color}"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#,
            ["pct75", "pct50", "pct25"][usize::from(kind) - 6]
        ),
        _ => format!(r#"<a:solidFill><a:srgbClr val="{color}"/></a:solidFill>"#),
    };
    let dash = match kind {
        1 => "lgDash",
        2 => "sysDash",
        3 => "lgDashDot",
        4 => "lgDashDotDot",
        _ => "solid",
    };
    format!(r#"<a:ln w="{width}">{fill}<a:prstDash val="{dash}"/></a:ln>"#)
}

/// A marker's look as its record has it.
fn marker_look(marker: &Node) -> String {
    let flags = marker.u16(10);
    let side = |off: bool, rgb: Option<&[u8]>| {
        if off {
            "<a:noFill/>".to_owned()
        } else {
            let color = hex(rgb.unwrap_or_default());
            format!(r#"<a:solidFill><a:srgbClr val="{color}"/></a:solidFill>"#)
        }
    };
    format!(
        r#"{}<a:ln w="9525">{}</a:ln>"#,
        side(flags & 0x10 != 0, marker.data.get(4..8)),
        side(flags & 0x20 != 0, marker.data.get(..4))
    )
}

/// The look of what is only a line without the inside the records have for
/// it all the same.
fn without_fill(look: &str) -> String {
    if !look.contains("srgbClr") || !look.starts_with("<c:spPr><a:") {
        return look.to_owned();
    }
    match look.find("<a:ln") {
        Some(at) if !look.contains("<a:effectLst") => format!("<c:spPr>{}", &look[at..]),
        _ => look.to_owned(),
    }
}
