//! Charts ([MS-XLS] 2.1.7.20), on sheets and as sheets. How something looks
//! is written twice, as Excel does it: in the records of 97, which hold the
//! nearest they had, and beside them as the .xlsx package has it, with the
//! sum of those records that says that both are of one time. Of text only
//! the records are written: Excel reads them where there is no more.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use zcel_core::shape::color::Rgba;
use zcel_core::shape::{Dash, Fill, LineLook};

use super::super::super::model::Color;
use super::super::super::xlsb::write::tokens::Place;
use super::super::chart_sums;
use super::super::{BEGIN, END};
use super::Writer;
use super::records::{MOST, Put, Records, limited};
use super::styles::ChartFont;
use crate::charts::Node;
use crate::package::{escape, shapes};

/// The most series of a chart, trend lines and bars of errors among them,
/// and the most points of one.
const MOST_SERIES: usize = 255;
const MOST_POINTS: usize = 32_000;

/// The most bytes the charts of a workbook take together. A small part can
/// say one long look for thousands of points, and thousands of frames can
/// show one large part.
pub(super) const MOST_BYTES: usize = 128 << 20;

/// The longest look of a title's words that is written beside them.
const MOST_WORDS: usize = 1 << 20;

const PICTURES: &str = "pictures charts are filled with";
const SERIES: &str = "some series of charts, of which there are too many";
const CELLS: &str = "some cells that charts show, whose values stay";
const POINTS: &str = "the looks and labels of some points of charts";
const TITLES: &str = "the ends of long titles in charts";
const WALLS: &str = "side walls of charts that look other than the back ones";

const ROOT: &str = r#"<a:spPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#;

/// What text looks like.
#[derive(Clone)]
struct Ink {
    font: ChartFont,
    /// Black where it is not said, as Excel writes it: the newer form of
    /// the same text says that it was not.
    color: [u8; 3],
}

/// What something looks like: the records of its line and its inside, and
/// the same as the package has it, or nothing where it is chosen in turn.
struct Look {
    line: Vec<u8>,
    area: Vec<u8>,
    xml: String,
}

/// The colours of what is chosen in turn; none is no line, or no inside.
#[derive(Clone, Copy, Default)]
struct Usual {
    line: Option<[u8; 3]>,
    area: Option<[u8; 3]>,
}

enum Value {
    Number(f64),
    Text(String),
}

/// Where values come from: tokens of a formula, or nothing, and what they
/// were.
#[derive(Default)]
struct Source {
    tokens: Vec<u8>,
    is_text: bool,
    count: u16,
    points: Vec<(u16, Value)>,
    /// The number of their format, if they have one of their own.
    format: Option<u16>,
}

/// Series drawn in one way.
struct Group<'n> {
    node: &'n Node,
    second: bool,
}

struct Series<'n> {
    node: &'n Node,
    group: usize,
    index: usize,
    order: u16,
}

/// What a text is of, by the numbers of its link.
type Link = [u16; 3];

/// A text on its way.
struct Words<'n> {
    link: Option<Link>,
    /// Its words, how it looks and where it is, as the package has them.
    node: Option<&'n Node>,
    /// The box and the look of text it has if it does not say its own.
    like: [Option<&'n Node>; 2],
    ink: Ink,
    flags: u16,
    place: u16,
    /// How it is turned where it does not say.
    turn: u16,
}

struct Making<'a, 'w> {
    writer: &'a mut Writer<'w>,
    out: Records,
    sheet: usize,
    ink: Ink,
    /// What the values were, by the three lists they are in.
    values: [Vec<(u16, u16, Value)>; 3],
    /// How high the box of a chart in depth is, in hundredths of its width,
    /// where Excel is to work it out. It does, but how many labels an axis
    /// leaves out it settles by what is written: about this for a chart so
    /// large.
    height: i32,
}

impl Writer<'_> {
    /// The records of the chart part `name`, `size` points large; `page`
    /// says how a sheet that is a chart prints, and `after` is what else
    /// its records say.
    pub(super) fn chart(
        &mut self,
        name: &str,
        sheet: usize,
        size: [f64; 2],
        around: Option<[Records; 2]>,
    ) -> Option<Vec<u8>> {
        // Frames alike have charts alike.
        let is_sheet = around.is_some();
        if let Some((of, data)) = &self.last_chart
            && !is_sheet
            && (&*of.0, of.1, of.2) == (name, sheet, size)
        {
            self.room_of_charts = self.room_of_charts.checked_sub(data.len())?;
            return Some(data.clone());
        }
        // Each part is read once for nothing.
        let again = self.charts.get(name).copied().unwrap_or(0);
        self.room_of_charts = self.room_of_charts.checked_sub(again)?;
        if self.room_of_charts == 0 {
            return None;
        }
        let xml = String::from_utf8(super::bytes(self.archive, name)?).ok()?;
        self.charts.insert(name.to_owned(), xml.len());
        let whole = Node::parse(&xml)?;
        let root = whole.child("chartSpace")?;
        let font = self.styles.first_font(10.);
        let [page, after] = around.unwrap_or_else(|| {
            let mut page = Records::default();
            page.mark(0x0014);
            page.mark(0x0015);
            page.number(0x0083, 0);
            page.number(0x0084, 0);
            for (kind, margin) in [(0x26, 0.7), (0x27, 0.7), (0x28, 0.75), (0x29, 0.75)] {
                page.put(kind, &f64::to_le_bytes(margin));
            }
            let mut data = Vec::new();
            for number in [1, 100, 1, 1, 1, 4, 600, 600] {
                data.u16(number);
            }
            data.f64(0.3);
            data.f64(0.3);
            data.u16(1);
            page.put(0x00A1, &data);
            [page, Records::default()]
        });
        let mut making = Making {
            writer: self,
            out: Records::default(),
            sheet,
            ink: Ink {
                font,
                color: [0; 3],
            },
            values: [const { Vec::new() }; 3],
            height: (size[1] / size[0].max(1.) * 200. / 3.)
                .round()
                .clamp(5., 500.) as i32,
        };
        making.out.put(BEGIN, &super::beginning(0x20));
        // Which versions know the newer records, and those.
        making.out.put(
            0x0850,
            &[
                0x50, 8, 0, 0, 0x0E, 0x0E, 4, 0, 0x50, 8, 0x5A, 8, 0x61, 8, 0x61, 8, 0x6A, 8, 0x6B,
                8, 0x9D, 8, 0xA6, 8,
            ],
        );
        making.out.0.extend(page.0);
        making.out.number(0x0033, if is_sheet { 1 } else { 3 });
        making.space(root, size, is_sheet);
        let Making {
            mut out, values, ..
        } = making;
        put_values(&values, &mut out);
        out.0.extend(after.0);
        let style = root.val("style").and_then(|v| v.parse::<u8>().ok());
        if let Some(style) = style.filter(|s| (1..=48).contains(s)) {
            more(&mut out, 0x02, &small(0x03, style));
        }
        out.mark(END);
        self.room_of_charts = self.room_of_charts.saturating_sub(out.0.len());
        if !is_sheet {
            self.last_chart = Some(((name.to_owned(), sheet, size), out.0.clone()));
        }
        Some(out.0)
    }
}

/// The values a chart was drawn with, list by list.
fn put_values(values: &[Vec<(u16, u16, Value)>; 3], out: &mut Records) {
    let rows = values.iter().flatten().map(|v| v.0 + 1).max().unwrap_or(0);
    let cols = values.iter().flatten().map(|v| v.1 + 1).max().unwrap_or(0);
    let mut data = Vec::new();
    data.u32(0);
    data.u32(rows.into());
    data.u16(0);
    data.u16(cols);
    data.u16(0);
    out.put(0x0200, &data);
    for (kind, list) in [(2, 1), (1, 0), (3, 2)] {
        out.number(0x1065, kind);
        let mut list: Vec<&(u16, u16, Value)> = values[list].iter().collect();
        list.sort_by_key(|(row, col, _)| (*row, *col));
        for (row, col, value) in list {
            let mut data = Vec::new();
            data.u16(*row);
            data.u16(*col);
            data.u16(0);
            match value {
                Value::Number(number) => {
                    data.f64(*number);
                    out.put(0x0203, &data);
                }
                Value::Text(text) => {
                    let units = limited(text, 255);
                    data.u16(units.len() as u16);
                    data.units(&units);
                    out.put(0x0204, &data);
                }
            }
        }
    }
}

/// A piece of what newer versions say, of one small number.
fn small(tag: u16, value: u8) -> Vec<u8> {
    let mut out = vec![2, 0];
    out.u16(tag);
    out.extend([value, 0]);
    out
}

fn whole_number(tag: u16, value: u32) -> Vec<u8> {
    let mut out = vec![4, 0];
    out.u16(tag);
    out.u32(value);
    out
}

fn real(tag: u16, value: f64) -> Vec<u8> {
    let mut out = vec![3, 0];
    out.u16(tag);
    out.u32(0);
    out.f64(value);
    out
}

/// The record of such pieces, `of` being what they are of.
fn more(out: &mut Records, of: u16, pieces: &[u8]) {
    let mut data = Vec::new();
    data.u32(pieces.len() as u32 + 4);
    data.u16(0);
    data.u16(of);
    data.extend(pieces);
    data.u32(0);
    out.newer(0x089E, &data);
}

fn number(node: &Node, name: &str) -> Option<f64> {
    let value: f64 = node.val(name)?.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

/// A whole number of a child, within what there is room for.
fn within(node: &Node, name: &str, from: i32, to: i32) -> Option<i32> {
    number(node, name).map(|v| (v.round().clamp(-1e9, 1e9) as i32).clamp(from, to))
}

/// An element as Excel has it beside records, without extensions.
fn put_xml(node: &Node, out: &mut String) {
    let _ = write!(out, "<a:{}", node.name);
    for (name, value) in &node.attrs {
        if name != "a" && !name.starts_with("xmlns") {
            let _ = write!(out, r#" {name}="{}""#, escape(value));
        }
    }
    out.push('>');
    for child in &node.children {
        if !matches!(child.name.as_str(), "extLst" | "blipFill" | "hlinkClick") {
            put_xml(child, out);
        }
    }
    let _ = write!(out, "</a:{}>", node.name);
}

/// A record of XML, whose head is `head`; what has no room goes on in
/// others.
fn stream(out: &mut Records, kind: u16, head: &[u8], xml: &str) {
    let text = if xml.is_empty() {
        String::new()
    } else {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n{xml}")
    };
    let mut data = head.to_vec();
    data.u32(text.len() as u32);
    data.extend(text.as_bytes());
    for (i, piece) in data.chunks(MOST - 12).enumerate() {
        out.newer(if i == 0 { kind } else { 0x087F }, piece);
    }
}

/// A record of how text looks, with the sum of the older ones.
fn text_stream(out: &mut Records, kind: u16, sum: u32, xml: &str) {
    stream(out, kind, &sum.to_le_bytes(), xml);
}

/// The look of text as Excel has it beside records; nothing where it is
/// chosen in turn.
fn text_xml(node: Option<&Node>) -> String {
    let mut out = String::new();
    if let Some(node) = node {
        out.push_str(r#"<a:txPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#);
        node.children.iter().for_each(|c| put_xml(c, &mut out));
        out.push_str("</a:txPr>");
    }
    out
}

/// The same of text with words of its own: each unit of those is an x, as
/// they are in the older records. `None` if it is longer than any title's.
fn rich_xml(node: &Node) -> Option<String> {
    let mut out =
        r#"<a:richFrt xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#.to_owned();
    for child in &node.children {
        if child.name != "p" {
            put_xml(child, &mut out);
            continue;
        }
        let mut head = String::from("<a:p>");
        match child.child("pPr") {
            Some(look) => put_xml(look, &mut head),
            None => head.push_str("<a:pPr></a:pPr>"),
        }
        // Without this one Excel shows runs that have no size at 18 points,
        // whatever the older records say.
        if child.at(&["pPr", "defRPr"]).is_none() {
            let end = head.rfind("<a:extLst").or(head.rfind("</a:pPr>"));
            head.insert_str(end.unwrap_or(head.len()), "<a:defRPr></a:defRPr>");
        }
        out.push_str(&head);
        for run in &child.children {
            match run.name.as_str() {
                "r" | "fld" => {
                    let count = run.child("t").map_or(0, |t| t.text.encode_utf16().count());
                    if count == 0 {
                        continue;
                    }
                    if out.len() > MOST_WORDS {
                        return None;
                    }
                    out.push_str("<a:r>");
                    if let Some(look) = run.child("rPr") {
                        put_xml(look, &mut out);
                    }
                    let _ = write!(out, "<a:t>{}</a:t></a:r>", "x".repeat(count));
                }
                "br" => {
                    if out.len() > MOST_WORDS {
                        return None;
                    }
                    out.push_str("</a:p>");
                    out.push_str(&head);
                }
                _ => {}
            }
        }
        out.push_str("</a:p>");
    }
    out.push_str("</a:richFrt>");
    (out.len() <= MOST_WORDS).then_some(out)
}

/// Which way text of a `bodyPr` is turned, as records have it.
fn turn_of(body: Option<&Node>) -> Option<u16> {
    let body = body?;
    if body
        .attr("vert")
        .is_some_and(|v| v.starts_with("wordArtVert"))
    {
        return Some(0xFF);
    }
    let extra = match body.attr("vert") {
        Some("vert") => 90.,
        Some("vert270") => -90.,
        _ => 0.,
    };
    let turn = body.attr("rot").and_then(|r| r.parse::<f64>().ok());
    if turn.is_none() && extra == 0. {
        return None;
    }
    let turn = turn.unwrap_or(0.) / 60_000. + extra;
    // Excel has one of a thousand degrees for text that turns as it fits.
    if !(-90. ..=90.).contains(&turn) {
        return None;
    }
    let turn = turn.round() as i16;
    Some(if turn > 0 { 90 + turn } else { -turn } as u16)
}

/// The numbers of a place given by hand: what each means, and it.
fn place_of(node: &Node) -> Option<([u16; 4], [f64; 4])> {
    let layout = node.at(&["layout", "manualLayout"])?;
    let mut modes = [0; 4];
    let mut numbers = [0.; 4];
    for (i, (name, mode)) in [
        ("x", "xMode"),
        ("y", "yMode"),
        ("w", "wMode"),
        ("h", "hMode"),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(value) = number(layout, name) else {
            continue;
        };
        numbers[i] = value;
        modes[i] = if layout.val(mode) == Some("edge") {
            2
        } else {
            1
        };
    }
    Some((modes, numbers))
}

/// The record of such a place, or that there is none; `sum` is that of the
/// records around it.
fn put_place(out: &mut Records, node: &Node, sum: u32, side: u16) {
    let (modes, numbers) = place_of(node).unwrap_or_default();
    let mut data = Vec::new();
    data.u32(sum);
    data.u16(side << 1);
    modes.iter().for_each(|m| data.u16(*m));
    numbers.iter().for_each(|n| data.f64(*n));
    data.u16(0);
    out.newer(0x089D, &data);
}

fn put_pos(out: &mut Records, modes: [u16; 2], place: [i32; 4]) {
    let mut data = Vec::new();
    modes.iter().for_each(|m| data.u16(*m));
    place.iter().for_each(|n| data.u32(n.cast_unsigned()));
    out.put(0x104F, &data);
}

fn three(color: Rgba) -> [u8; 3] {
    let [_, r, g, b] = color.rgb.to_be_bytes();
    [r, g, b]
}

const IS_PIE: [&str; 4] = ["pieChart", "pie3DChart", "doughnutChart", "ofPieChart"];

fn is_line(name: &str) -> bool {
    matches!(
        name,
        "lineChart" | "line3DChart" | "stockChart" | "scatterChart" | "radarChart"
    )
}

/// What a label shows: the key, the value, the category, the series, the
/// share and the size of a bubble.
fn shown(node: &Node, kind: &str) -> [bool; 6] {
    let of = |name: &str| node.flag(name).unwrap_or(false);
    [
        of("showLegendKey"),
        of("showVal"),
        of("showCatName"),
        of("showSerName"),
        of("showPercent") && IS_PIE.contains(&kind),
        of("showBubbleSize") && kind == "bubbleChart",
    ]
}

impl Making<'_, '_> {
    fn lose(&mut self, what: &'static str) {
        self.writer.lost.add(what);
    }

    /// Whether the chart may be longer yet, and says that something is left
    /// out if it may not.
    fn has_room(&mut self) -> bool {
        let is_room = self.out.0.len() < self.writer.room_of_charts;
        if !is_room {
            self.lose(POINTS);
        }
        is_room
    }

    fn open(&mut self, kind: u16, data: &[u8]) {
        self.out.put(kind, data);
        self.out.mark(0x1033);
    }

    fn close(&mut self) {
        self.out.mark(0x1034);
    }

    /// The PivotTable the chart is of, which needs no more: Excel works out
    /// again what the chart shows.
    fn pivot(&mut self, root: &Node) -> Option<()> {
        let name = &root.child("pivotSource")?.child("name")?.text;
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut data = vec![0x58, 0x08, 0, 0, 0, 0, u8::try_from(units.len()).ok()?];
        if !self.writer.pivots.has_table_of(name) {
            return None;
        }
        data.units(&units);
        self.out.put(0x0858, &data);
        let exts = root.child("extLst").into_iter();
        let options = exts
            .flat_map(|list| list.all("ext"))
            .find_map(|ext| ext.child("pivotOptions"));
        let shows = |name: &str| options.and_then(|o| o.flag(name)).unwrap_or(false);
        let hides = !shows("dropZonesVisible");
        // All the buttons are there, or none.
        let some = ["Filter", "Categories", "Data"]
            .iter()
            .any(|name| !shows(&format!("dropZone{name}")));
        if some && !hides {
            self.lose("which field buttons PivotCharts show");
        }
        let mut data = vec![0x59, 0x08, 0, 0, u8::from(hides)];
        data.resize(12, 0);
        self.out.put(0x0859, &data);
        Some(())
    }

    fn space(&mut self, root: &Node, size: [f64; 2], is_sheet: bool) {
        let nothing = Node::default();
        let chart = root.child("chart").unwrap_or(&nothing);
        let plot = chart.child("plotArea").unwrap_or(&nothing);
        if root.flag("roundedCorners") == Some(true) {
            self.lose("rounded corners of charts");
        }
        let print = root.child("printSettings").filter(|_| !is_sheet);
        let has_texts = print
            .and_then(|p| p.child("headerFooter"))
            .is_some_and(|h| h.children.iter().any(|t| !t.text.is_empty()));
        let lies = print
            .and_then(|p| p.child("pageSetup"))
            .is_some_and(|p| p.attr("orientation") == Some("landscape"));
        if has_texts || lies {
            self.lose("the headers and the page setup of charts on sheets");
        }
        if root.child("userShapes").is_some() {
            self.lose("shapes drawn in charts");
        }
        self.ink = self.ink_of(root.child("txPr"), &self.ink.clone());
        if root.child("pivotSource").is_some() && self.pivot(root).is_none() {
            self.lose("PivotCharts, which become plain charts");
        }
        self.out.number(0x1001, 0);
        let mut data = Vec::new();
        data.u32(0);
        data.u32(0);
        for side in size {
            data.u32((side.clamp(1., 30_000.) * 65_536.) as u32);
        }
        self.open(0x1002, &data);
        self.out.put(0x00A0, &[1, 0, 1, 0]);
        self.out.put(0x1064, &[0, 0, 1, 0, 0, 0, 1, 0]);
        let usual = Usual {
            line: Some([0x80; 3]),
            area: Some([0xFF; 3]),
        };
        self.frame(root.child("spPr"), usual, true);

        // The series, those of the first axes first.
        let mut groups: Vec<Group> = Vec::new();
        let ids = |node: &Node| -> Vec<String> {
            let ids = node.all("axId").filter_map(|a| a.attr("val"));
            ids.map(str::to_owned).collect()
        };
        for node in plot.children.iter().filter(|n| n.name.ends_with("Chart")) {
            let second = groups
                .first()
                .is_some_and(|first| ids(first.node) != ids(node));
            groups.push(Group { node, second });
        }
        groups.sort_by_key(|g| g.second);
        if groups.iter().filter(|g| !g.second).count() > 4
            || groups.iter().filter(|g| g.second).count() > 4
        {
            self.lose(SERIES);
            let mut left = [4; 2];
            groups.retain(|g| {
                let left = &mut left[usize::from(g.second)];
                *left -= i32::from(*left >= 0);
                *left >= 0
            });
        }
        let mut series: Vec<Series> = Vec::new();
        for (i, group) in groups.iter().enumerate() {
            for node in group.node.all("ser") {
                let place = series.len();
                let of = |name: &str| within(node, name, 0, 65_000).map(|n| n as usize);
                series.push(Series {
                    node,
                    group: i,
                    index: of("idx").unwrap_or(place),
                    order: of("order").unwrap_or(place) as u16,
                });
            }
        }
        series.sort_by_key(|s| s.index);
        if series.len() > MOST_SERIES {
            self.lose(SERIES);
            series.truncate(MOST_SERIES);
        }
        self.all_series(&series, &groups, chart);

        // Hidden cells, the plot's own place, and what stands for blanks.
        let visible = chart.flag("plotVisOnly").unwrap_or(true);
        let blank = match chart.val("dispBlanksAs") {
            Some("gap") => 0,
            Some("span") => 2,
            _ => 1,
        };
        let flags = 0x19 | u8::from(visible) << 1 | u8::from(is_sheet) << 2;
        self.out.put(0x1044, &[flags, 0, blank, 0]);
        let mut text = 0;
        for kind in [2, 3] {
            self.out.number(0x1024, kind);
            let ink = self.ink.clone();
            text = self.text(&Words {
                link: None,
                node: None,
                like: [None; 2],
                ink,
                flags: 0x30,
                place: 0,
                turn: 0,
            });
        }

        self.out
            .number(0x1046, 1 + u16::from(groups.iter().any(|g| g.second)));
        for second in [false, true] {
            if !second || groups.iter().any(|g| g.second) {
                self.axes(plot, chart, &groups, &series, second);
            }
        }
        // The place of the plot, of the inside or with what is around it.
        let mut data = Vec::new();
        data.u32(1);
        let target = plot
            .at(&["layout", "manualLayout"])
            .and_then(|l| l.val("layoutTarget"));
        data.u16(u16::from(target == Some("inner")));
        let (modes, numbers) = place_of(plot).unwrap_or_default();
        [0x12, 0x1D8, 0xF2E, 0xC4F]
            .iter()
            .for_each(|n| data.u16(*n));
        modes.iter().for_each(|m| data.u16(*m));
        numbers.iter().for_each(|n| data.f64(*n));
        data.u16(0);
        self.out.newer(0x08A7, &data);
        if let Some(table) = plot.child("dTable") {
            self.data_table(table);
        }
        self.titles(chart, &groups);
        self.all_labels(&series, &groups);
        text_stream(&mut self.out, 0x08A5, text, &text_xml(root.child("txPr")));
        let mut pieces = Vec::new();
        if let Some(over) = chart.flag("showDLblsOverMax") {
            pieces.extend(small(0x5B, over.into()));
        }
        for (name, tag) in [("floor", 0x36), ("backWall", 0x35)] {
            let thick = chart
                .child(name)
                .and_then(|w| within(w, "thickness", 0, 100));
            if let Some(thick) = thick.filter(|t| *t > 0) {
                pieces.extend(whole_number(tag, thick as u32));
            }
        }
        // Some kinds had no choice of what stands for blanks.
        let had_none = |g: &Group| {
            let stacked = matches!(g.node.val("grouping"), Some("stacked" | "percentStacked"));
            let name = g.node.name.as_str();
            IS_PIE.contains(&name) || name.starts_with("area") || name == "lineChart" && stacked
        };
        let blank = [0x67, 0, 0x69][usize::from(blank)];
        if blank != 0 && groups.iter().any(had_none) {
            pieces.extend([6, 0]);
            pieces.u16(0x66);
            pieces.u16(blank);
        }
        if !pieces.is_empty() {
            more(&mut self.out, 0x05, &pieces);
        }
        self.close();
    }

    /// The chart's own title, or that there is none.
    fn titles(&mut self, chart: &Node, groups: &[Group]) {
        let deleted = chart.flag("autoTitleDeleted").unwrap_or(false);
        let title = chart.child("title");
        // A chart of one series has its name for a title unless told not to;
        // one without a name has no title.
        let mut all = groups.iter().flat_map(|g| g.node.all("ser"));
        let one = all.next().is_some_and(|s| s.child("tx").is_some()) && all.next().is_none();
        if title.is_none() && !deleted && !one {
            return;
        }
        let ink = self.heading(1.2, 18.);
        let ink = title.map_or(ink.clone(), |t| self.ink_of(t.child("txPr"), &ink));
        self.text(&Words {
            link: Some([1, 0, 0]),
            node: title,
            like: [None; 2],
            ink,
            flags: if title.is_none() && deleted {
                0x50
            } else {
                0x10
            },
            place: 0,
            turn: 0,
        });
    }

    /// The text of titles, which is larger than what is around it.
    fn heading(&self, more: f64, usual: f64) -> Ink {
        let mut ink = self.ink.clone();
        ink.font.size = if ink.font.sized {
            ink.font.size * more
        } else {
            usual
        };
        ink.font.bold = true;
        ink
    }

    // Text.

    /// How the text of a `txPr` looks, where it says so.
    fn ink_of(&mut self, text: Option<&Node>, usual: &Ink) -> Ink {
        let look = text.and_then(|t| t.at(&["p", "pPr", "defRPr"]));
        self.ink_in(look, usual)
    }

    fn ink_in(&mut self, look: Option<&Node>, usual: &Ink) -> Ink {
        let mut out = usual.clone();
        let Some(look) = look else { return out };
        let font = &mut out.font;
        let size = look.attr("sz").and_then(|s| s.parse::<f64>().ok());
        if let Some(size) = size.filter(|s| s.is_finite()) {
            font.size = size / 100.;
            font.sized = true;
        }
        let is = |name: &str| look.attr(name).map(|v| matches!(v, "1" | "true"));
        font.bold = is("b").unwrap_or(font.bold);
        font.italic = is("i").unwrap_or(font.italic);
        if let Some(under) = look.attr("u") {
            font.underline = match under {
                "none" => 0,
                "dbl" => 2,
                _ => 1,
            };
        }
        if let Some(strike) = look.attr("strike") {
            font.strike = strike != "noStrike";
        }
        if let Some(lift) = look.attr("baseline") {
            font.vertical = match lift.trim_end_matches('%').parse::<f64>() {
                Ok(lift) if lift > 0. => 1,
                Ok(lift) if lift < 0. => 2,
                _ => 0,
            };
        }
        if let Some(name) = look.child("latin").and_then(|l| l.attr("typeface")) {
            let theme = &self.writer.looks_of_shapes.theme;
            font.name = match name {
                "+mj-lt" => theme.major.clone(),
                "+mn-lt" => theme.minor.clone(),
                other => other.to_owned(),
            };
        }
        let fill = look
            .children
            .iter()
            .find_map(|c| shapes::fill(c, &mut |_| None));
        if let Some(fill) = fill {
            let looks = &self.writer.looks_of_shapes;
            let color = match &fill {
                Fill::Solid(color) => Some(color),
                Fill::Gradient(gradient) => gradient.stops.first().map(|(_, color)| color),
                Fill::Pattern { ink, .. } => Some(ink),
                _ => None,
            };
            if let Some(color) = color {
                out.color = three(looks.color(color, Rgba::BLACK));
            }
        }
        out
    }

    /// The number of the font of `ink`.
    fn font(&mut self, ink: &Ink) -> u16 {
        let Writer { styles, lost, .. } = &mut *self.writer;
        styles.font_of_chart(&ink.font, Color::Rgb(ink.color), lost)
    }

    /// A text's record and all it has. Gives the sum of its look, for the
    /// text of a whole chart or its legend, which say the newer form after
    /// it.
    fn text(&mut self, words: &Words) -> u32 {
        let rich = words.node.and_then(|n| n.at(&["tx", "rich"]));
        let link = words.node.and_then(|n| n.at(&["tx", "strRef"]));
        // Text of its own has the look of its first paragraph.
        let (mut ink, mut runs, mut text) = (words.ink.clone(), Vec::new(), String::new());
        if let Some(rich) = rich {
            let mut count = 0;
            for (i, line) in rich.all("p").enumerate() {
                if i > 0 {
                    text.push('\n');
                    count += 1;
                }
                let of_line = self.ink_in(line.at(&["pPr", "defRPr"]), &words.ink);
                if i == 0 {
                    ink = of_line.clone();
                }
                for run in &line.children {
                    let said = match run.name.as_str() {
                        "r" | "fld" => run.child("t").map_or("", |t| t.text.as_str()),
                        "br" => "\n",
                        _ => continue,
                    };
                    let own = self.ink_in(run.child("rPr"), &of_line);
                    let font = self.font(&own);
                    if count == 0 {
                        ink = own;
                    }
                    let is_new = runs.last().is_none_or(|(_, last)| *last != font);
                    // What is past the 255th is cut.
                    if is_new && !said.is_empty() && count < 255 {
                        runs.push((count as u16, font));
                    }
                    text.push_str(said);
                    count += said.encode_utf16().count();
                }
            }
            if count > 255 {
                self.lose(TITLES);
            }
        } else if let Some(link) = link {
            text = first_text(link);
        }
        let body = rich.or_else(|| words.node.and_then(|n| n.child("txPr")));
        let turn = turn_of(body.and_then(|b| b.child("bodyPr"))).unwrap_or(words.turn);
        let moved = words.node.is_some_and(|n| place_of(n).is_some());
        let mut flags = words.flags;
        if rich.is_some() || link.is_some() {
            flags &= !0x10;
        }
        let (color, number) = self.nearest(Some(ink.color), 0x4D);
        let mut data = vec![2, 2, 1, 0];
        data.extend(color);
        data.push(0);
        data.extend([0; 16]);
        data.u16(flags);
        data.u16(number);
        data.u16(if moved { 10 } else { words.place });
        data.u16(turn);
        self.open(TEXT, &data);
        put_pos(&mut self.out, [2, 2], [0; 4]);
        let font = self.font(&ink);
        self.out.number(FONT, font);
        if runs.len() > 1 {
            // There are three at the least.
            let count = text.encode_utf16().count().min(255) as u16;
            while runs.len() < 3 {
                runs.push((count, font));
            }
            runs.truncate(256);
            let mut data = Vec::new();
            data.u16(runs.len() as u16);
            for (at, font) in &runs {
                data.u16(*at);
                data.u16(*font);
            }
            self.out.put(0x1050, &data);
        } else {
            runs.clear();
        }
        let mut source = link.map_or_else(Source::default, |l| self.source_of(l));
        source.format = words.node.and_then(|n| self.format_of(n));
        self.link(0, &source);
        if !text.is_empty() {
            let mut data = vec![0, 0];
            data.short(&text);
            self.out.put(0x100D, &data);
        }
        let own = |name: &str| words.node.and_then(|n| n.child(name));
        if let Some(look) = own("spPr").or(words.like[0]) {
            self.frame(Some(look), Usual::default(), false);
        }
        if let Some([kind, series, point]) = words.link {
            let mut data = Vec::new();
            data.u16(kind);
            data.u16(series);
            data.u16(point);
            self.out.put(0x1027, &data);
            if let (4, Some(node)) = (kind, words.node) {
                self.contents(node, words.flags);
            }
        }
        if let Some(node) = words.node {
            // Titles say that they are where they are put; labels do not.
            if moved || words.link.is_some_and(|[kind, ..]| kind != 4) {
                put_place(&mut self.out, node, u32::from(moved), 0);
            }
        }
        let styles = &self.writer.styles;
        let look = chart_sums::Look {
            font: styles.font_data(font).0,
            color,
            turn: turn as u8,
        };
        if words.link.is_some() && flags & 0x40 == 0 {
            if let Some(rich) = rich {
                let units: Vec<u16> = text.encode_utf16().collect();
                let runs: Vec<_> = runs
                    .iter()
                    .map(|(at, font)| {
                        let (font, color) = styles.font_data(*font);
                        (
                            *at,
                            chart_sums::Look {
                                font,
                                color,
                                ..look
                            },
                        )
                    })
                    .collect();
                let is_title = words.link.is_some_and(|[kind, ..]| kind == 1);
                let format = source.format.unwrap_or(0) as u8;
                let sum = chart_sums::of_words(look, is_title, format, &units, &runs);
                // Longer words are cut, and these would not be the same.
                if units.len() <= 255
                    && let Some(xml) = rich_xml(rich)
                {
                    text_stream(&mut self.out, 0x08A6, sum, &xml);
                }
            } else {
                let sum = chart_sums::of_text(look, [2, 2]);
                let look = own("txPr").or(words.like[1]);
                text_stream(&mut self.out, 0x08A5, sum, &text_xml(look));
            }
        }
        let sum = chart_sums::of_text(look, [0, 0]);
        if let Some(over) = words.node.and_then(|n| n.flag("overlay")) {
            more(&mut self.out, 0x19, &small(0x2F, over.into()));
        }
        self.close();
        sum
    }

    /// A colour as records have it: the nearest of the palette and its
    /// number, or `other` for none. Sums are of that colour, not of the
    /// one it stands for.
    fn nearest(&self, color: Option<[u8; 3]>, other: u16) -> ([u8; 3], u16) {
        let colors = &self.writer.styles.colors;
        color.map_or(([0; 3], other), |color| colors.of_palette(color))
    }

    /// The number of a format that is not that of the cells.
    fn format_of(&mut self, node: &Node) -> Option<u16> {
        let format = node.child("numFmt")?;
        if matches!(format.attr("sourceLinked"), Some("1" | "true")) {
            return None;
        }
        let code = format.attr("formatCode")?;
        let Writer { styles, lost, .. } = &mut *self.writer;
        Some(styles.number_of(code, lost))
    }

    // Looks.

    fn look(&mut self, node: Option<&Node>, usual: Usual) -> Look {
        let fills = |n: &&Node| n.name.ends_with("Fill");
        let of_line = node.and_then(|n| n.child("ln"));
        let line = of_line.map(shapes::line).unwrap_or_default();
        let fill = node.and_then(|n| n.children.iter().find(fills));
        let is_picture = fill.is_some_and(|n| n.name == "blipFill");
        if is_picture {
            self.lose(PICTURES);
        }
        let fill = fill.filter(|_| !is_picture);
        let fill = fill.and_then(|f| shapes::fill(f, &mut |_| None));
        let area = self.area(fill.as_ref(), usual.area);
        let mut xml = String::new();
        if let Some(node) = node.filter(|n| !n.children.is_empty()) {
            xml.push_str(ROOT);
            for child in &node.children {
                if !matches!(child.name.as_str(), "extLst" | "blipFill") {
                    put_xml(child, &mut xml);
                }
            }
            xml.push_str("</a:spPr>");
        }
        Look {
            line: self.line(&line, usual.line),
            area,
            xml,
        }
    }

    fn line(&self, line: &LineLook, usual: Option<[u8; 3]>) -> Vec<u8> {
        let looks = &self.writer.looks_of_shapes;
        let color = match &line.fill {
            Some(Fill::Solid(color)) => Some(three(looks.color(color, Rgba::BLACK))),
            Some(Fill::Gradient(g)) => {
                let first = g.stops.first();
                first.map(|(_, color)| three(looks.color(color, Rgba::BLACK)))
            }
            Some(Fill::Pattern { ink, .. }) => Some(three(looks.color(ink, Rgba::BLACK))),
            Some(_) => None,
            // One of which only the width is said has the usual colour.
            None => usual.or(line.width.map(|_| [0; 3])),
        };
        let (shown, number) = self.nearest(color, 0x4D);
        let mut data = Vec::new();
        data.extend(shown);
        data.push(0);
        let kind = match line.dash.as_ref() {
            _ if color.is_none() => 5,
            Some(Dash::Preset(name)) => match name.as_str() {
                "solid" => 0,
                "sysDot" | "dot" | "sysDash" => 2,
                "dashDot" | "lgDashDot" | "sysDashDot" => 3,
                "lgDashDotDot" | "sysDashDotDot" => 4,
                _ => 1,
            },
            Some(Dash::Custom(_)) => 1,
            None => 0,
        };
        data.u16(kind);
        let points = line.width.unwrap_or(9525.) / 12_700.;
        data.u16(match points {
            _ if color.is_none() => 0xFFFF,
            p if p < 1. => 0xFFFF,
            p if p < 1.75 => 0,
            p if p < 2.75 => 1,
            _ => 2,
        });
        data.u16(if color.is_none() { 8 } else { 0 });
        data.u16(number);
        data
    }

    fn area(&self, fill: Option<&Fill>, usual: Option<[u8; 3]>) -> Vec<u8> {
        let looks = &self.writer.looks_of_shapes;
        let of = |color| three(looks.color(color, Rgba::BLACK));
        let white = [0xFF; 3];
        let (kind, front, back) = match fill {
            Some(Fill::Solid(color)) => (1, Some(of(color)), white),
            Some(Fill::Gradient(gradient)) => {
                let color = gradient.stops.first().map(|(_, color)| of(color));
                (1, color.or(Some(white)), white)
            }
            Some(Fill::Pattern { name, ink, ground }) => {
                (pattern_of(name), Some(of(ink)), of(ground))
            }
            Some(_) => (0, None, [0; 3]),
            None if usual.is_some() => (1, usual, white),
            None => (0, None, [0; 3]),
        };
        let (shown, first) = match front {
            Some(_) => self.nearest(front, 0),
            None => (white, 0x4E),
        };
        let (behind, second) = self.nearest((kind > 0).then_some(back), 0x4D);
        let mut data = Vec::new();
        data.extend(shown);
        data.push(0);
        data.extend(behind);
        data.push(0);
        data.u16(kind);
        data.u16(0);
        data.u16(first);
        data.u16(second);
        data
    }

    /// The same as the package has it, for the part `of` what the records
    /// before it are.
    fn beside(&mut self, of: u16, look: &Look, sum: Option<u32>) {
        let Some(sum) = sum else { return };
        let mut head = Vec::new();
        head.u16(of);
        head.u16(0);
        head.u32(sum);
        stream(&mut self.out, 0x08A4, &head, &look.xml);
    }

    fn put_look(&mut self, look: &Look) {
        self.out.put(LINE, &look.line);
        self.out.put(AREA, &look.area);
        self.beside(0, look, chart_sums::of(&look.line, &look.area, &[]));
    }

    /// A box around something. One of the chart is as large as that.
    fn frame(&mut self, node: Option<&Node>, usual: Usual, of_chart: bool) {
        let look = self.look(node, usual);
        self.open(FRAME, &[0, 0, if of_chart { 2 } else { 3 }, 0]);
        self.put_look(&look);
        self.close();
    }

    // Series.

    /// The tokens and the values of a reference or a list.
    fn source_of(&mut self, node: &Node) -> Source {
        let mut out = Source {
            is_text: node.name.starts_with("str") || node.name.starts_with("multi"),
            ..Source::default()
        };
        let cache = node.children.iter().find(|c| c.name.ends_with("Cache"));
        let list = cache.unwrap_or(node);
        // Of names of more levels, those next to the axis.
        let list = list.child("lvl").unwrap_or(list);
        for point in list.all("pt") {
            let Some(at) = point.attr("idx").and_then(|i| i.parse::<u64>().ok()) else {
                continue;
            };
            let said = point.child("v").map_or("", |v| v.text.as_str());
            if at >= MOST_POINTS as u64 {
                self.lose("the points of charts past the 32,000th");
                break;
            }
            let at = at as u16;
            let value = if out.is_text {
                Value::Text(said.to_owned())
            } else {
                match said.trim().parse::<f64>() {
                    Ok(value) if value.is_finite() => Value::Number(value),
                    _ => continue,
                }
            };
            out.points.push((at, value));
        }
        let said = list.val("ptCount").or_else(|| cache?.val("ptCount"));
        let said = said.and_then(|c| c.parse::<u64>().ok()).unwrap_or(0);
        out.count = said.min(MOST_POINTS as u64) as u16;
        if let Some(code) = list.child("formatCode").map(|c| c.text.as_str())
            && code != "General"
            && !code.is_empty()
        {
            let Writer { styles, lost, .. } = &mut *self.writer;
            out.format = Some(styles.number_of(code, lost));
        }
        if let Some(formula) = node.child("f") {
            let place = Place::Name {
                sheet: Some(self.sheet),
            };
            match self.writer.formulas.compile(&formula.text, place) {
                Some(found)
                    if !found.gone
                        && !found.beyond
                        && found.arrays.is_empty()
                        && found.tokens.len() < MOST - 8 =>
                {
                    out.count = cells_in(&found.tokens).unwrap_or(out.count);
                    out.tokens = found.tokens;
                }
                _ => self.lose(CELLS),
            }
        }
        out.count = out.count.min(MOST_POINTS as u16);
        out
    }

    /// The record that says where one of the four parts of a series, or a
    /// text, comes from.
    fn link(&mut self, id: u8, source: &Source) {
        let kind = match (source.tokens.is_empty(), id) {
            (false, _) => 2,
            (true, 2) if source.points.is_empty() => 0,
            _ => 1,
        };
        let mut data = vec![id, kind];
        data.u16(source.format.is_some().into());
        data.u16(source.format.unwrap_or(0));
        data.u16(source.tokens.len() as u16);
        data.extend(&source.tokens);
        self.out.put(0x1051, &data);
    }

    /// Keeps what was drawn, of the series `place`.
    fn keep(&mut self, list: usize, place: usize, source: Source) {
        for (at, value) in source.points {
            self.values[list].push((at, place as u16, value));
        }
    }

    fn series_head(&mut self, [names, values, sizes]: [&Source; 3], title: (&Source, &str)) {
        let mut data = Vec::new();
        data.u16(if names.is_text { 3 } else { 1 });
        data.u16(1);
        data.u16(if names.count == 0 {
            values.count
        } else {
            names.count
        });
        data.u16(values.count);
        data.u16(1);
        data.u16(sizes.count);
        self.open(0x1003, &data);
        self.link(0, title.0);
        if !title.1.is_empty() {
            let mut data = vec![0, 0];
            data.short(title.1);
            self.out.put(0x100D, &data);
        }
        self.link(1, values);
        self.link(2, names);
        self.link(3, sizes);
    }

    /// The colour the series `index` has in turn.
    fn accent(&self, index: usize) -> [u8; 3] {
        let color = self.writer.looks_of_shapes.colors.get(4 + index % 6);
        three(Rgba::solid(color.copied().unwrap_or(0)))
    }

    fn all_series(&mut self, series: &[Series], groups: &[Group], chart: &Node) {
        // The trend lines and bars of errors are series of their own, after
        // the others.
        let mut place = series.len();
        let entries: Vec<&Node> = chart
            .child("legend")
            .into_iter()
            .flat_map(|l| l.all("legendEntry"))
            .collect();
        for (i, one) in series.iter().enumerate() {
            self.one_series(i, one, groups, &entries);
            let more = one.node.child("extLst");
            let mut more = more.into_iter().flat_map(|e| &e.children);
            if more.any(|e| e.child("datalabelsRange").is_some()) {
                self.lose("labels of charts read from cells");
            }
        }
        let left_out = groups.iter().filter_map(|g| g.node.child("extLst"));
        let mut is_filtered = |e: &Node| {
            let named = |n: &Node| n.name.starts_with("filtered");
            e.children.iter().any(|e| e.children.iter().any(named))
        };
        if left_out.into_iter().any(&mut is_filtered) {
            self.lose("the series filtered out of charts");
        }
        for (i, one) in series.iter().enumerate() {
            for trend in one.node.all("trendline") {
                if self.trend(i, one, trend, place, &entries) {
                    place += 1;
                }
            }
            for bars in one.node.all("errBars") {
                place += self.error_bars(i, one, bars, place);
            }
        }
    }

    fn one_series(&mut self, place: usize, one: &Series, groups: &[Group], entries: &[&Node]) {
        let group = groups[one.group].node;
        let kind = group.name.as_str();
        let node = one.node;
        let mut of = |names: [&str; 2]| {
            let found = names.iter().find_map(|name| node.child(name));
            let list = found.and_then(|n| n.children.iter().find(|c| c.name != "extLst"));
            list.map_or_else(Source::default, |list| self.source_of(list))
        };
        let names = of(["cat", "xVal"]);
        let values = of(["val", "yVal"]);
        let sizes = of(["bubbleSize", ""]);
        let link = node.at(&["tx", "strRef"]);
        let title = link.map_or_else(Source::default, |l| self.source_of(l));
        let words = match link {
            Some(link) => first_text(link),
            None => node.child("tx").map_or_else(String::new, |tx| {
                tx.child("v").map_or_else(String::new, |v| v.text.clone())
            }),
        };
        self.series_head([&names, &values, &sizes], (&title, &words));

        let drawn = self.series_look(node.child("spPr"), kind, one.index, place);
        // The first of each name, as the series says it: there can be as many
        // points in it as each of them would have to pass over.
        let mut usual = HashMap::new();
        for child in &node.children {
            usual.entry(child.name.as_str()).or_insert(child);
        }
        let whole = Point {
            node: &Node::default(),
            series: &usual,
            at: 0xFFFF,
            of: place as u16,
            order: one.order,
        };
        self.point(&whole, &drawn, group);
        let mut seen = HashSet::new();
        for point in node.all("dPt") {
            let Some(at) = within(point, "idx", 0, MOST_POINTS as i32 - 1) else {
                continue;
            };
            if !seen.insert(at) {
                continue;
            }
            if !self.has_room() {
                break;
            }
            let look = point.child("spPr").or(usual.get("spPr").copied());
            let look = self.series_look(look, kind, one.index, place);
            let point = Point {
                node: point,
                at: at as u16,
                ..whole
            };
            self.point(&point, &look, group);
        }
        // The bands of a surface are the group's.
        let bands = group.child("bandFmts").filter(|_| place == 0);
        for band in bands.into_iter().flat_map(|b| b.all("bandFmt")) {
            let Some(at) = within(band, "idx", 0, 255) else {
                continue;
            };
            let look = self.series_look(band.child("spPr"), kind, at as usize, at as usize);
            let point = Point {
                node: band,
                at: at as u16,
                ..whole
            };
            self.point(&point, &look, group);
        }
        self.out.number(0x1045, one.group as u16);
        // A pie's legend has a line for each point.
        let by_point = place == 0
            && (IS_PIE.contains(&kind) || kind.starts_with("surface"))
            && group.flag("varyColors").unwrap_or(true);
        for entry in entries {
            let Some(at) = within(entry, "idx", 0, MOST_POINTS as i32) else {
                continue;
            };
            if by_point {
                self.legend_entry(entry, at as u16);
            } else if at as usize == place {
                self.legend_entry(entry, 0xFFFF);
            }
        }
        self.close();
        self.keep(0, place, values);
        self.keep(1, place, names);
        self.keep(2, place, sizes);
    }

    fn legend_entry(&mut self, entry: &Node, at: u16) {
        let deleted = entry.flag("delete").unwrap_or(false);
        let mut data = Vec::new();
        data.u16(at);
        data.u16(if deleted { 1 } else { 2 });
        self.out.put(0x1043, &data);
        if !deleted {
            self.out.mark(0x1033);
            let ink = self.ink_of(entry.child("txPr"), &self.ink.clone());
            let sum = self.text(&Words {
                link: None,
                node: None,
                like: [None; 2],
                ink,
                flags: 0x30,
                place: 0,
                turn: 0,
            });
            text_stream(&mut self.out, 0x08A5, sum, &text_xml(entry.child("txPr")));
            self.close();
        }
    }

    /// How a series or a point looks; one that chose nothing, but would be
    /// given another colour here than it has, says its own.
    fn series_look(&mut self, node: Option<&Node>, kind: &str, index: usize, place: usize) -> Look {
        let accent = Some(self.accent(index));
        let lines = is_line(kind) && kind != "line3DChart";
        let usual = if lines {
            Usual {
                line: accent,
                area: accent,
            }
        } else {
            Usual {
                line: None,
                area: accent,
            }
        };
        let mut look = self.look(node, usual);
        if look.xml.is_empty() && index != place {
            let fill = format!(
                r#"<a:solidFill><a:schemeClr val="accent{}"/></a:solidFill>"#,
                index % 6 + 1
            );
            let inside = if lines {
                format!(r#"<a:ln w="28575" cap="rnd">{fill}<a:round/></a:ln>"#)
            } else {
                fill
            };
            look.xml = format!("{ROOT}{inside}</a:spPr>");
        }
        look
    }

    /// The look of a whole series or one of its points.
    fn point(&mut self, point: &Point, look: &Look, group: &Node) {
        let kind = group.name.as_str();
        let child = |name: &str| {
            let own = point.node.child(name);
            own.or_else(|| point.series.get(name).copied())
        };
        let val = |name| child(name).and_then(|c| c.attr("val"));
        let flag = |name| child(name).map(|c| !matches!(c.attr("val"), Some("0" | "false")));
        let mut data = Vec::new();
        for number in [point.at, point.of, point.order, 0] {
            data.u16(number);
        }
        self.open(0x1006, &data);
        let shape = val("shape").or_else(|| group.val("shape"));
        self.out.put(0x105F, &form_of(shape));
        let mut area = look.area.clone();
        if flag("invertIfNegative") == Some(true) {
            area[10] |= 2;
        }
        self.out.put(LINE, &look.line);
        self.out.put(AREA, &area);
        let far = val("explosion").and_then(|v| v.trim().parse::<f64>().ok());
        let far = far.map_or(0, |v| v.clamp(0., 400.).round() as u16);
        self.out.number(0x100B, far);
        let smooth = flag("smooth").unwrap_or(false);
        let deep = flag("bubble3D").unwrap_or(false) && kind == "bubbleChart";
        if smooth || deep {
            self.out
                .number(0x105D, u16::from(smooth) | u16::from(deep) << 1);
        }
        let marker = is_line(kind).then(|| self.marker(child("marker"), group, look));
        if let Some((record, ..)) = &marker {
            self.out.put(MARKER, record);
        }
        if point.at == 0xFFFF
            && let Some(labels) = child("dLbls").or_else(|| group.child("dLbls"))
            && shown(labels, kind)[1..].contains(&true)
        {
            let [_, value, name, series, share, size] = shown(labels, kind);
            let both = share && name;
            self.out.number(
                0x100C,
                u16::from(value)
                    | u16::from(share) << 1
                    | u16::from(both) << 2
                    | u16::from(name) << 4
                    | u16::from(size) << 5
                    | u16::from(series) << 6,
            );
        }
        self.beside(0, look, chart_sums::of(&look.line, &area, &[]));
        if let Some((record, look, symbol)) = marker {
            if let Some(look) = look {
                self.beside(1, &look, chart_sums::of_marker(&record, &area, &[]));
            }
            if let Some(symbol) = symbol {
                let mut piece = vec![6, 0];
                piece.u16(0x22);
                piece.u16(symbol);
                more(&mut self.out, 0x13, &piece);
            }
        }
        self.close();
    }

    /// A marker's record, its look, and the number newer versions have for
    /// it.
    fn marker(
        &mut self,
        marker: Option<&Node>,
        group: &Node,
        whole: &Look,
    ) -> (Vec<u8>, Option<Look>, Option<u16>) {
        let none = match group.name.as_str() {
            "lineChart" | "stockChart" => !group.flag("marker").unwrap_or(false),
            "radarChart" => group.val("radarStyle") != Some("marker"),
            _ => false,
        };
        let symbol = marker.and_then(|m| m.val("symbol"));
        let symbol = symbol.or(none.then_some("none"));
        let color: [u8; 3] = [whole.line[0], whole.line[1], whole.line[2]];
        let usual = Usual {
            line: Some(color),
            area: Some(color),
        };
        let look = self.look(marker.and_then(|m| m.child("spPr")), usual);
        let auto = symbol.is_none() || symbol == Some("auto");
        let (number, newer) = match symbol.unwrap_or("auto") {
            "none" => (0, 0x23),
            "square" => (1, 0x24),
            "diamond" => (2, 0x25),
            "triangle" => (3, 0x26),
            "x" => (4, 0x27),
            "star" => (5, 0x28),
            "dot" => (6, 0x29),
            "dash" => (7, 0x2A),
            "plus" => (9, 0x2C),
            _ => (8, 0x2B),
        };
        let mut data = Vec::new();
        data.extend(&look.line[..4]);
        data.extend(&look.area[..4]);
        data.u16(number);
        let has = |record: &[u8], at: usize, none: u8| record[at] != none;
        let inside = has(&look.area, 8, 0);
        let edge = has(&look.line, 4, 5);
        data.u16(u16::from(auto) | u16::from(!inside) << 4 | u16::from(!edge) << 5);
        data.extend(&look.line[10..12]);
        data.extend(&look.area[12..14]);
        let size = marker.and_then(|m| within(m, "size", 2, 72)).unwrap_or(5);
        data.u32(size as u32 * 20);
        let look = Some(look).filter(|l| number != 0 && !l.xml.is_empty());
        (data, look, (!auto).then_some(newer))
    }

    /// A trend line, as a series; whether there was room.
    fn trend(
        &mut self,
        parent: usize,
        one: &Series,
        node: &Node,
        place: usize,
        entries: &[&Node],
    ) -> bool {
        if place >= MOST_SERIES {
            self.lose(SERIES);
            return false;
        }
        let nothing = Source::default();
        let name = node.child("name").map_or("", |n| n.text.as_str());
        self.series_head([&nothing; 3], (&nothing, name));
        let usual = Usual {
            line: Some(self.accent(one.index)),
            area: None,
        };
        let look = self.look(node.child("spPr"), usual);
        self.aux_look(&look, place, one.order);
        self.out.number(0x104A, parent as u16 + 1);
        let kind = node.val("trendlineType").unwrap_or("linear");
        let (number, order) = match kind {
            "exp" => (1, 1),
            "log" => (2, 1),
            "power" => (3, 1),
            "movingAvg" => (4, within(node, "period", 2, 255).unwrap_or(2)),
            "poly" => (0, within(node, "order", 2, 6).unwrap_or(2)),
            _ => (0, 1),
        };
        let of = |name: &str| self::number(node, name).unwrap_or(0.);
        let shows = |name: &str| node.flag(name).unwrap_or(false);
        let mut data = vec![number, order as u8];
        match self::number(node, "intercept") {
            Some(value) => data.f64(value),
            None => data.extend([0xFF, 0xFF, 0xFF, 0xFF, 0, 1, 0xFF, 0xFF]),
        }
        data.extend(["dispEq", "dispRSqr"].map(|name| u8::from(shows(name))));
        data.f64(of("forward").max(0.));
        data.f64(of("backward").max(0.));
        self.out.put(0x104B, &data);
        for entry in entries {
            if within(entry, "idx", 0, 65_000) == Some(place as i32) {
                self.legend_entry(entry, 0xFFFF);
            }
        }
        self.close();
        true
    }

    fn aux_look(&mut self, look: &Look, place: usize, order: u16) {
        let mut data = Vec::new();
        for number in [0xFFFF, place as u16, order, 0] {
            data.u16(number);
        }
        self.open(0x1006, &data);
        self.out.put(0x105F, &[0, 0]);
        self.out.put(LINE, &look.line);
        self.out.put(AREA, &look.area);
        self.out.number(0x100B, 0);
        let mut marker = vec![0; 20];
        marker[12..16].copy_from_slice(&[0x4D, 0, 0x4D, 0]);
        marker[16] = 60;
        self.out.put(MARKER, &marker);
        self.beside(0, look, chart_sums::of(&look.line, &look.area, &[]));
        self.close();
    }

    /// Bars of errors, whose halves are a series each; how many there are.
    fn error_bars(&mut self, parent: usize, one: &Series, node: &Node, place: usize) -> usize {
        let across = node.val("errDir") == Some("x");
        let kind = match node.val("errValType") {
            Some("percentage") => 1,
            Some("fixedVal") => 2,
            Some("stdDev") => 3,
            Some("cust") => 4,
            _ => 5,
        };
        let sides = node.val("errBarType").unwrap_or("both");
        let mut count = 0;
        for (i, side) in ["plus", "minus"].into_iter().enumerate() {
            if sides != "both" && sides != side {
                continue;
            }
            if place + count >= MOST_SERIES {
                self.lose(SERIES);
                break;
            }
            let own = node.child(side).filter(|_| kind == 4);
            let own = own.and_then(|n| n.children.first());
            let source = own.map_or_else(Source::default, |n| self.source_of(n));
            let nothing = Source::default();
            self.series_head([&nothing, &source, &nothing], (&nothing, ""));
            let usual = Usual {
                line: Some([0; 3]),
                area: None,
            };
            let look = self.look(node.child("spPr"), usual);
            self.aux_look(&look, place + count, one.order);
            self.out.number(0x104A, parent as u16 + 1);
            let mut data = vec![
                i as u8 + if across { 1 } else { 3 },
                kind,
                u8::from(!node.flag("noEndCap").unwrap_or(false)),
                1,
            ];
            data.f64(number(node, "val").unwrap_or(0.));
            data.u16(source.count.max(1));
            self.out.put(0x105B, &data);
            self.close();
            self.keep(0, place + count, source);
            count += 1;
        }
        count
    }

    // Labels.

    fn all_labels(&mut self, series: &[Series], groups: &[Group]) {
        for (i, one) in series.iter().enumerate() {
            let group = groups[one.group].node;
            let kind = group.name.as_str();
            let Some(labels) = labels_of(one.node, group) else {
                continue;
            };
            let like = ["spPr", "txPr"].map(|name| labels.child(name));
            let ink = self.ink_of(like[1], &self.ink.clone());
            let mut seen = HashSet::new();
            for label in labels.all("dLbl") {
                let Some(at) = within(label, "idx", 0, MOST_POINTS as i32 - 1) else {
                    continue;
                };
                if !seen.insert(at) {
                    continue;
                }
                if !self.has_room() {
                    break;
                }
                self.label(label, like, kind, [4, i as u16, at as u16], &ink);
            }
            if shown(labels, kind)[1..].contains(&true) && self.has_room() {
                self.label(labels, like, kind, [4, i as u16, 0xFFFF], &ink);
            }
        }
        // What a trend line says of itself is after all others.
        let mut place = series.len();
        for one in series {
            for trend in one.node.all("trendline") {
                if place >= MOST_SERIES {
                    return;
                }
                if let Some(label) = trend.child("trendlineLbl") {
                    let ink = self.ink_of(label.child("txPr"), &self.ink.clone());
                    self.text(&Words {
                        link: Some([4, place as u16, 0xFFFF]),
                        node: Some(label),
                        like: [None; 2],
                        ink,
                        flags: 0x4010,
                        place: 0,
                        turn: 0,
                    });
                }
                place += 1;
            }
            for bars in one.node.all("errBars") {
                place += match bars.val("errBarType") {
                    Some("plus" | "minus") => 1,
                    _ => 2,
                };
            }
        }
    }

    fn label(&mut self, node: &Node, like: [Option<&Node>; 2], kind: &str, link: Link, ink: &Ink) {
        let ink = self.ink_of(node.child("txPr"), ink);
        let [key, value, name, series, share, size] = shown(node, kind);
        let mut flags = 0x10 | u16::from(key) << 1;
        let both = name && share && !series && !value && !size;
        flags |= u16::from(value) << 2;
        flags |= u16::from(both) << 11 | u16::from(share) << 12;
        flags |= u16::from(size && !share && !value && !name) << 13;
        flags |= u16::from(name && !value && (both || !share)) << 14;
        if node.flag("delete") == Some(true) {
            flags = 0x50;
        }
        let place = match node.val("dLblPos") {
            Some("outEnd") => 1,
            Some("inEnd") => 2,
            Some("ctr") => 3,
            Some("inBase") => 4,
            Some("t") => 5,
            Some("b") => 6,
            Some("l") => 7,
            Some("r") => 8,
            Some("bestFit") => 9,
            _ => 0,
        };
        self.text(&Words {
            link: Some(link),
            node: Some(node),
            like,
            ink,
            flags,
            place,
            turn: 0,
        });
    }

    /// What a label shows, where the older record has no words for it.
    fn contents(&mut self, node: &Node, flags: u16) {
        if flags & 0x40 != 0 {
            return;
        }
        let of = |name: &str| node.flag(name).unwrap_or(false);
        let all = [
            of("showSerName"),
            of("showCatName"),
            of("showVal"),
            of("showPercent"),
            of("showBubbleSize"),
        ];
        let between = node.child("separator").map_or("", |s| s.text.as_str());
        let count = all.iter().filter(|a| **a).count();
        let is_older = flags & 0x0800 != 0 && between.is_empty();
        if !all[0] && count < 2 || is_older {
            return;
        }
        let mut data = Vec::new();
        let bits = all.iter().enumerate();
        data.u16(bits.fold(0, |sum, (i, set)| sum | u16::from(*set) << i));
        // Nothing has not even the byte that says how it is written.
        if between.is_empty() {
            data.u16(0);
        } else {
            data.long(between);
        }
        self.out.newer(0x086B, &data);
    }

    // The groups, the axes and what is around them.

    fn axes(
        &mut self,
        plot: &Node,
        chart: &Node,
        groups: &[Group],
        series: &[Series],
        second: bool,
    ) {
        let mut data = Vec::new();
        data.u16(second.into());
        [0xE0, 0x278, 0xE5F, 0x9F2]
            .iter()
            .for_each(|n| data.u32(*n));
        self.open(0x1041, &data);
        let place = if second {
            [0; 4]
        } else {
            [0x12, 0x1D8, 0xF2E, 0xC4F]
        };
        put_pos(&mut self.out, [2, 2], place);
        let own = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.second == second);
        let first = own.clone().next().map(|(_, g)| g.node);
        let ids: Vec<&str> = first
            .into_iter()
            .flat_map(|g| g.all("axId").filter_map(|a| a.attr("val")))
            .collect();
        let find = |id: &str| {
            let mut all = plot.children.iter().filter(|n| n.name.ends_with("Ax"));
            all.find(|n| n.val("axId") == Some(id))
        };
        let axes: Vec<&Node> = ids.iter().filter_map(|id| find(id)).collect();
        let is_deep = first.is_some_and(|g| {
            g.name.starts_with("surface") || g.name.contains("3D") && !g.name.starts_with("pie")
        });
        let (mut names, mut values, mut depth) = (None, None, None);
        for axis in axes {
            match axis.name.as_str() {
                "serAx" => depth = depth.or(Some(axis)),
                "valAx" if names.is_some() || !first.is_some_and(is_points) => {
                    values = values.or(Some(axis));
                }
                _ => names = names.or(Some(axis)),
            }
        }
        let has_axes = first.is_some_and(|g| !IS_PIE.contains(&g.name.as_str()));
        if has_axes {
            let walls = is_deep && !second;
            let wall = |name: &str| chart.child(name).and_then(|w| w.child("spPr"));
            // Records have one look for both walls, which is the back one's.
            let sides = walls.then(|| wall("backWall").or(wall("sideWall")));
            if let (true, Some(back), Some(side)) = (walls, wall("backWall"), wall("sideWall")) {
                let [mut a, mut b] = [String::new(), String::new()];
                put_xml(back, &mut a);
                put_xml(side, &mut b);
                if a != b {
                    self.lose(WALLS);
                }
            }
            let floor = walls.then(|| wall("floor"));
            self.axis(0, names, values, sides);
            self.axis(1, values, names, floor);
            if depth.is_some() {
                self.axis(2, depth, names, None);
            }
            for (axis, link, turn) in [(names, 3, 0), (values, 2, 90), (depth, 7, 0)] {
                let Some(title) = axis.and_then(|a| a.child("title")) else {
                    continue;
                };
                let across = axis.is_some_and(|a| matches!(a.val("axPos"), Some("b" | "t")));
                let ink = self.heading(1., 10.);
                let ink = self.ink_of(title.child("txPr"), &ink);
                self.text(&Words {
                    link: Some([link, 0, 0]),
                    node: Some(title),
                    like: [None; 2],
                    ink,
                    flags: 0x10,
                    place: 0,
                    turn: if across { 0 } else { turn },
                });
            }
        }
        if !second {
            self.out.mark(0x1035);
            self.frame(plot.child("spPr"), Usual::default(), false);
        }
        let mut any = false;
        for (i, group) in own {
            any = true;
            self.group(i, group.node, chart, series, i == 0);
        }
        if !any {
            // A chart of nothing is one of columns.
            self.open(0x1014, &[0; 20]);
            self.out.put(0x1017, &[0, 0, 150, 0, 0, 0]);
            self.out.put(0x1022, &[0; 10]);
            self.close();
        }
        self.close();
    }

    /// The axis of the kind `kind`: of names, of values or of depth. Where
    /// `other` crosses it is said by the other.
    fn axis(
        &mut self,
        kind: u16,
        node: Option<&Node>,
        other: Option<&Node>,
        wall: Option<Option<&Node>>,
    ) {
        let nothing = Node::default();
        let missing = node.is_none();
        let node = node.unwrap_or(&nothing);
        let other = other.unwrap_or(&nothing);
        let scaling = node.child("scaling").unwrap_or(&nothing);
        let turned = scaling.val("orientation") == Some("maxMin");
        let mut data = Vec::new();
        data.u16(kind);
        data.extend([0; 16]);
        self.open(0x101D, &data);
        let mut pieces = Vec::new();
        let crosses = other.val("crosses");
        let at = number(other, "crossesAt");
        let is_values = node.name == "valAx" || missing && kind == 1;
        if is_values {
            let base = number(scaling, "logBase").filter(|b| *b >= 2.);
            let real_of = |v: f64| match base {
                Some(_) if v > 0. => v.log10(),
                Some(_) => 0.,
                None => v,
            };
            let ends = ["min", "max"].map(|name| number(scaling, name));
            let units = ["majorUnit", "minorUnit"].map(|name| number(node, name));
            let mut flags = 0x100;
            let mut data = Vec::new();
            for (i, value) in ends.into_iter().chain(units).enumerate() {
                data.f64(value.map_or(0., real_of));
                flags |= u16::from(value.is_none()) << i;
            }
            let at = at.or(ends[0].filter(|_| crosses == Some("min")));
            data.f64(at.map_or(0., real_of));
            flags |= u16::from(at.is_none()) << 4;
            flags |= u16::from(base.is_some()) << 5;
            flags |= u16::from(turned) << 6;
            flags |= u16::from(crosses == Some("max")) << 7;
            data.u16(flags);
            self.out.put(0x101F, &data);
            if let Some(base) = base {
                for (value, tag) in [(ends[1], 0x55), (ends[0], 0x56), (Some(base), 0)] {
                    if let Some(value) = value.filter(|_| base != 10.) {
                        pieces.push(real(tag, value));
                    }
                }
            }
            if crosses == Some("min") && at.is_none() {
                self.lose("axes of charts that cross at the least value");
            }
        } else {
            let between = other.val("crossBetween") != Some("midCat");
            let skip = |name: &str| within(node, name, 1, 31_999);
            let labels = skip("tickLblSkip");
            let marks = skip("tickMarkSkip");
            let mut data = Vec::new();
            data.u16(if kind == 2 {
                0
            } else {
                at.map_or(1, |v| v.clamp(1., 31_999.) as u16)
            });
            data.u16(labels.unwrap_or(1) as u16);
            data.u16(marks.unwrap_or(1) as u16);
            data.u16(
                u16::from(between && kind == 0)
                    | u16::from(crosses == Some("max")) << 1
                    | u16::from(turned) << 2,
            );
            self.out.put(0x1020, &data);
            if kind == 0 {
                pieces.extend(self.dates(node, scaling, at));
                let offset = within(node, "lblOffset", 0, 1000).unwrap_or(100);
                let align = match node.val("lblAlgn") {
                    Some("l") => 1,
                    Some("r") => 3,
                    _ => 2,
                };
                let mut data = vec![0x56, 8, 0, 0];
                data.u16(offset as u16);
                data.u16(align);
                data.u16(u16::from(labels.is_none()) << 1);
                data.u16(0);
                self.out.put(0x0856, &data);
                let single = node.flag("noMultiLvlLbl").unwrap_or(false);
                pieces.push(small(0x2E, single.into()));
            }
            let mut both = whole_number(0x51, labels.unwrap_or(1) as u32);
            both.extend(whole_number(0x52, marks.unwrap_or(1) as u32));
            pieces.push(both);
        }
        if let Some(units) = node.child("dispUnits") {
            self.units(units);
        }
        self.axis_looks(node, missing, wall);
        for piece in pieces {
            more(&mut self.out, 0x04, &piece);
        }
        self.close();
    }

    /// Where an axis of names or dates begins, ends and is crossed, and the
    /// units of time it counts in. Those that are not given are written as
    /// if they were, and what is returned says beside them that Excel is to
    /// choose: by the bits for that alone it shows every single day.
    fn dates(&mut self, node: &Node, scaling: &Node, cross: Option<f64>) -> Option<Vec<u8>> {
        let is_dates = node.name == "dateAx";
        let unit = |name: &str| match node.val(name) {
            Some("months") => Some(1),
            Some("years") => Some(2),
            Some("days") => Some(0),
            _ => None,
        };
        let day = |value: Option<f64>| value.map(|v| v.clamp(0., 65_535.) as u16);
        let of = |name: &str| within(node, name, 1, 31_999).filter(|_| is_dates);
        let (least, most) = (
            day(number(scaling, "min").filter(|_| is_dates)),
            day(number(scaling, "max").filter(|_| is_dates)),
        );
        let (major, minor) = (of("majorUnit"), of("minorUnit"));
        let base = unit("baseTimeUnit").filter(|_| is_dates);
        // Names have their place here too: without it the other axis stands at
        // the first, whatever their own record says.
        let cross = day(cross);
        let mut data = Vec::new();
        data.u16(least.unwrap_or(0));
        data.u16(most.unwrap_or(0));
        data.u16(major.unwrap_or(1) as u16);
        data.u16(unit("majorTimeUnit").or(base).unwrap_or(0));
        data.u16(minor.unwrap_or(1) as u16);
        data.u16(unit("minorTimeUnit").or(base).unwrap_or(0));
        data.u16(base.unwrap_or(0));
        data.u16(cross.unwrap_or(0));
        let auto = node.flag("auto").unwrap_or(true);
        data.u16(
            [
                least.is_none(),
                most.is_none(),
                major.is_none() && !is_dates,
                minor.is_none() && !is_dates,
                is_dates,
                base.is_none(),
                cross.is_none(),
                auto,
            ]
            .iter()
            .enumerate()
            .fold(0, |sum, (i, set)| sum | u16::from(*set) << i),
        );
        self.out.put(0x1062, &data);
        let chosen = |tags: [u16; 2]| {
            let ways = [(major, tags[0]), (minor, tags[1])].into_iter();
            ways.filter(|(given, _)| given.is_none())
                .map(|(_, tag)| tag)
        };
        let mut piece = Vec::new();
        for tag in chosen([0x53, 0x54]) {
            piece.extend(real(tag, 1.));
        }
        for tag in chosen([0x6A, 0x6B]) {
            piece.extend([6, 0]);
            piece.u16(tag);
            piece.u16(0x60 + base.unwrap_or(0));
        }
        (is_dates && !piece.is_empty()).then_some(piece)
    }

    /// The units an axis counts in, whose label is in records older
    /// versions pass over.
    fn units(&mut self, node: &Node) {
        const UNITS: [&str; 9] = [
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
        let name = node.val("builtInUnit");
        let place = name.and_then(|name| UNITS.iter().position(|u| *u == name));
        let own = number(node, "custUnit").filter(|v| *v > 0.);
        if place.is_none() && own.is_none() {
            return;
        }
        let label = node.child("dispUnitsLbl");
        let mut data = vec![0x57, 8, 0, 0];
        data.u16(place.map_or(0xFFFF, |p| p as u16 + 1));
        const TIMES: [f64; 9] = [1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e12];
        data.f64(place.map_or(own.unwrap_or(1.), |p| TIMES[p]));
        data.u16(3);
        self.out.put(0x0857, &data);
        let mark = |kind: u16| {
            let mut data = Vec::new();
            data.u16(kind);
            data.u16(0);
            data.u16(0x10);
            data.extend([0; 6]);
            data
        };
        self.out.put(0x0854, &mark(0x0854));
        let ink = self.heading(1., 10.);
        let ink = self.ink_of(label.and_then(|l| l.child("txPr")), &ink);
        let before = std::mem::take(&mut self.out);
        self.text(&Words {
            link: Some([0x0C, 0, 0]),
            node: label,
            like: [None; 2],
            ink,
            // Without a label there is one that was deleted.
            flags: if label.is_some() { 0x10 } else { 0xD0 },
            place: 0,
            turn: 90,
        });
        let inside = std::mem::replace(&mut self.out, before);
        for record in super::super::Records(&inside.0) {
            if record.kind >= 0x1000 {
                let mut data = vec![0x51, 8, 0, 0];
                data.u16(record.kind);
                data.u16(record.data.len() as u16);
                data.extend(record.data);
                self.out.put(0x0851, &data);
            } else {
                self.out.put(record.kind, record.data);
            }
        }
        self.out.put(0x0855, &mark(0x0855));
    }

    fn axis_looks(&mut self, node: &Node, missing: bool, wall: Option<Option<&Node>>) {
        let deleted = missing || node.flag("delete").unwrap_or(false);
        // Dates have theirs even where it is that of the cells: without it
        // Excel shows them as their unit is, such as months.
        let format = match node.child("numFmt").and_then(|f| f.attr("formatCode")) {
            Some(code) if node.name == "dateAx" => {
                let Writer { styles, lost, .. } = &mut *self.writer;
                Some(styles.number_of(code, lost))
            }
            _ => self.format_of(node),
        };
        if let Some(format) = format {
            self.out.number(0x104E, format);
        }
        let mark = |name: &str, usual: u8| match node.val(name) {
            Some("none") => 0,
            Some("in") => 1,
            Some("out") => 2,
            Some("cross") => 3,
            _ => usual,
        };
        let labels = match node.val("tickLblPos") {
            Some("none") => 0,
            Some("low") => 1,
            Some("high") => 2,
            _ => 3,
        };
        let ink = self.ink_of(node.child("txPr"), &self.ink.clone());
        let turn = turn_of(node.at(&["txPr", "bodyPr"]));
        let mut data = vec![
            mark("majorTickMark", 3),
            mark("minorTickMark", 3),
            labels,
            1,
        ];
        let (shown, number) = self.nearest(Some(ink.color), 0x4D);
        data.extend(shown);
        data.extend([0; 17]);
        // Only axes of values say here that their labels turn as they fit.
        let of_values = node.name == "valAx";
        data.u16(match turn {
            None if of_values => 0x20,
            Some(0xFF) => 4,
            Some(90) => 8,
            Some(180) => 0xC,
            _ => 0,
        });
        data.u16(number);
        data.u16(turn.unwrap_or(0));
        self.out.put(0x101E, &data);
        let font = self.font(&ink);
        self.out.number(FONT, font);
        let gray = Usual {
            line: Some([0x80; 3]),
            area: None,
        };
        let grid = |name: &str| node.child(name).map(|g| g.child("spPr"));
        let mut looks = Vec::new();
        for (id, look) in [
            (0, Some(node.child("spPr"))),
            (1, grid("majorGridlines")),
            (2, grid("minorGridlines")),
        ] {
            let Some(own) = look else { continue };
            let mut look = self.look(own, gray);
            if id == 0 {
                if deleted {
                    look.line = self.line(&LineLook::default(), None);
                    look.xml.clear();
                } else {
                    // The axis is there, whatever its line is.
                    look.line[8] |= 4;
                }
            }
            self.out.number(0x1021, id);
            self.out.put(LINE, &look.line);
            looks.push((id, chart_sums::of(&look.line, &[], &[]), look));
        }
        if let Some(own) = wall {
            let look = self.look(own, Usual::default());
            self.out.number(0x1021, 3);
            self.out.put(LINE, &look.line);
            self.out.put(AREA, &look.area);
            looks.insert(0, (3, chart_sums::of(&look.line, &look.area, &[]), look));
        }
        for (id, sum, look) in looks {
            if id != 0 || !deleted {
                self.beside(id, &look, sum);
            }
        }
        let look = chart_sums::Look {
            font: self.writer.styles.font_data(font).0,
            color: shown,
            turn: turn.unwrap_or(0) as u8,
        };
        let sum = chart_sums::of_text(look, [if of_values { 0 } else { 2 }, 0]);
        text_stream(&mut self.out, 0x08A5, sum, &text_xml(node.child("txPr")));
    }

    fn group(&mut self, i: usize, node: &Node, chart: &Node, series: &[Series], legend: bool) {
        let kind = node.name.as_str();
        let varied = node.flag("varyColors").unwrap_or(IS_PIE.contains(&kind));
        let mut data = vec![0; 16];
        data.u16(varied.into());
        data.u16(i as u16);
        self.open(0x1014, &data);
        let of = |name: &str, from: i32, to: i32, usual: i32| {
            within(node, name, from, to).unwrap_or(usual) as u16
        };
        let grouping = node.val("grouping").unwrap_or("standard");
        // Which bits say that series are on one another, and as shares.
        let stacks = |stacked: u16, whole: u16| match grouping {
            "stacked" => stacked,
            "percentStacked" => stacked | whole,
            _ => 0,
        };
        let lines = node.child("dLbls").into_iter().chain(
            series
                .iter()
                .filter(|s| s.group == i)
                .filter_map(|s| s.node.child("dLbls")),
        );
        let leads: Vec<&Node> = lines
            .filter(|l| l.flag("showLeaderLines") == Some(true))
            .collect();
        let mut data = Vec::new();
        let record = match kind {
            "barChart" | "bar3DChart" => {
                // Those on one another cover each other unless it is said.
                let usual = if stacks(1, 0) == 0 { 0 } else { 100 };
                let overlap = within(node, "overlap", -100, 100).unwrap_or(usual) as i16;
                data.extend((-overlap).to_le_bytes());
                data.u16(of("gapWidth", 0, 500, 150));
                let lying = node.val("barDir") == Some("bar");
                data.u16(u16::from(lying) | stacks(2, 4));
                0x1017
            }
            "areaChart" | "area3DChart" => {
                data.u16(stacks(1, 2));
                0x101A
            }
            "pieChart" | "pie3DChart" | "doughnutChart" => {
                // One in space is turned as a whole.
                let turn = chart.at(&["view3D"]).filter(|_| kind == "pie3DChart");
                let turn = turn.and_then(|v| within(v, "rotY", 0, 360));
                data.u16(turn.map_or_else(|| of("firstSliceAng", 0, 360, 0), |t| t as u16));
                data.u16(if kind == "doughnutChart" {
                    of("holeSize", 10, 90, 50)
                } else {
                    0
                });
                data.u16(u16::from(!leads.is_empty()) << 1);
                0x1019
            }
            "ofPieChart" => {
                data.push(if node.val("ofPieType") == Some("bar") {
                    2
                } else {
                    1
                });
                let split = match node.val("splitType") {
                    Some("pos") => Some(0),
                    Some("val") => Some(1),
                    Some("percent") => Some(2),
                    Some("cust") => Some(3),
                    _ => None,
                };
                let at = number(node, "splitPos").unwrap_or(0.);
                let whole = at.clamp(0., 32_000.) as u16;
                data.push(split.is_none().into());
                data.u16(split.unwrap_or(0));
                data.u16(whole);
                data.u16(whole.min(100));
                data.u16(of("secondPieSize", 5, 200, 75));
                data.u16(of("gapWidth", 0, 500, 150));
                data.f64(at);
                data.u16(0);
                0x1061
            }
            "scatterChart" => {
                [100, 1, 0].iter().for_each(|n| data.u16(*n));
                0x101B
            }
            "bubbleChart" => {
                data.u16(of("bubbleScale", 0, 300, 100));
                data.u16(if node.val("sizeRepresents") == Some("w") {
                    2
                } else {
                    1
                });
                let below = node.flag("showNegBubbles").unwrap_or(false);
                data.u16(1 | u16::from(below) << 1);
                0x101B
            }
            "radarChart" => {
                data.u16(1);
                data.u16(0);
                if node.val("radarStyle") == Some("filled") {
                    0x1040
                } else {
                    0x103E
                }
            }
            "surfaceChart" | "surface3DChart" => {
                let wires = node.flag("wireframe").unwrap_or(false);
                data.u16(u16::from(!wires) | 2);
                0x103F
            }
            _ => {
                data.u16(stacks(1, 2));
                0x1018
            }
        };
        self.out.put(record, &data);
        if let Some(own) = node.child("custSplit") {
            self.second_pie(own, series, i);
        }
        self.out.put(0x1022, &[0, 0, 0, 0, 0, 0, 0, 0, 0x0F, 0]);
        let is_deep = kind.contains("3D") || kind == "surfaceChart";
        if is_deep {
            self.view(node, chart.child("view3D"), grouping);
        }
        if legend && let Some(legend) = chart.child("legend") {
            self.legend(legend);
        }
        if let Some(bars) = node.child("upDownBars") {
            for (name, color) in [("upBars", 0xFF), ("downBars", 0)] {
                let gap = within(bars, "gapWidth", 0, 500).unwrap_or(150) as u16;
                self.open(0x103D, &gap.to_le_bytes());
                let usual = Usual {
                    line: Some([0; 3]),
                    area: Some([color; 3]),
                };
                let own = bars.child(name).and_then(|b| b.child("spPr"));
                let look = self.look(own, usual);
                self.put_look(&look);
                self.close();
            }
        }
        let mut looks = Vec::new();
        let leaders = leads.iter().find_map(|l| l.child("leaderLines"));
        for (id, context, line) in [
            (0, 0, node.child("dropLines")),
            (1, 1, node.child("hiLowLines")),
            (2, 3, node.child("serLines")),
            (3, 2, leaders),
        ] {
            let Some(line) = line else { continue };
            let usual = Usual {
                line: Some([0; 3]),
                area: None,
            };
            let look = self.look(line.child("spPr"), usual);
            self.out.number(0x101C, id);
            self.out.put(LINE, &look.line);
            looks.push((context, look));
        }
        for (context, look) in looks {
            let sum = chart_sums::of(&look.line, &[], &[]);
            self.beside(context, &look, sum);
        }
        if kind == "bar3DChart" {
            // The form of all series that do not say theirs.
            self.open(0x1006, &[0, 0, 0, 0, 0xFD, 0xFF, 0, 0]);
            self.out.put(0x105F, &form_of(node.val("shape")));
            self.close();
        }
        let view = chart.child("view3D").filter(|_| is_deep);
        if view.is_some_and(|v| v.child("hPercent").is_none()) {
            // That the height is worked out.
            more(&mut self.out, 0x37, &real(0x65, self.height.into()));
        }
        self.close();
    }

    /// Which points are in the second part of a pie.
    fn second_pie(&mut self, own: &Node, series: &[Series], group: usize) {
        let points: Vec<usize> = own
            .all("secondPiePt")
            .filter_map(|p| p.attr("val")?.parse().ok())
            .filter(|p| *p < MOST_POINTS - 2)
            .collect();
        let most = points.iter().max().map_or(0, |p| p + 1);
        let count = series
            .iter()
            .filter(|s| s.group == group)
            .filter_map(|s| s.node.child("val"))
            .filter_map(|v| v.children.first())
            .map(|v| usize::from(self.source_of(v).count))
            .fold(most, usize::max)
            + 1;
        let size = 1 + count / 8;
        let mut bits = vec![0_u8; size];
        for point in points {
            let bit = size * 8 - count + point;
            bits[bit / 8] |= 0x80 >> (bit % 8);
        }
        let mut data = Vec::new();
        data.u16(count as u16);
        data.extend(bits);
        self.out.put(0x1067, &data);
    }

    fn view(&mut self, node: &Node, view: Option<&Node>, grouping: &str) {
        let nothing = Node::default();
        let kind = node.name.as_str();
        let is_pie = kind == "pie3DChart";
        let is_flat = kind == "surfaceChart";
        let view = view.unwrap_or(&nothing);
        let of = |name: &str, from: i32, to: i32, usual: i32| {
            within(view, name, from, to).unwrap_or(usual) as i16
        };
        let right = view.flag("rAngAx").unwrap_or(false) && !is_pie;
        let height = within(view, "hPercent", 5, 500);
        let mut data = Vec::new();
        let up = of(
            "rotX",
            if is_pie { 0 } else { -90 },
            90,
            if is_flat { 90 } else { 15 },
        );
        for number in [
            of("rotY", 0, 360, if is_flat { 0 } else { 20 }),
            up,
            of("perspective", 0, 199, 30),
            height.unwrap_or(self.height) as i16,
            of("depthPercent", 20, 2000, 100),
            within(node, "gapDepth", 0, 500).unwrap_or(150) as i16,
        ] {
            data.extend(number.to_le_bytes());
        }
        let together = kind == "bar3DChart" && grouping != "standard";
        data.u16(if is_pie {
            0
        } else {
            u16::from(!right)
                | u16::from(together) << 1
                | u16::from(height.is_none() && !right) << 2
                | 0x10
        });
        self.out.put(0x103A, &data);
    }

    fn legend(&mut self, node: &Node) {
        // Its side, by the older number and the newer, and about where that
        // is.
        let (side, newer, x, y) = match node.val("legendPos") {
            Some("b") => (0, 0, 0x564, 0xE26),
            Some("tr") => (1, 1, 0xDDC, 0x69),
            Some("t") => (2, 2, 0x564, 0x200),
            Some("l") => (4, 4, 0x69, 0x6DE),
            _ => (3, 3, 0xDDC, 0x6DE),
        };
        let moved = place_of(node).is_some();
        let tall = !matches!(side, 0 | 2);
        let mut flags = 2 | u16::from(tall) << 4;
        if !moved {
            flags |= 0x0D;
        }
        let mut data = Vec::new();
        [x, y, 0, 0].iter().for_each(|n| data.u32(*n as u32));
        data.extend([if moved { 7 } else { side }, 1]);
        data.u16(flags);
        self.open(0x1015, &data);
        put_pos(&mut self.out, [5, 2], [x, y, 0, 0]);
        let text = self.table_text(node);
        self.frame(node.child("spPr"), Usual::default(), true);
        put_place(&mut self.out, node, (x ^ y) as u32, newer);
        text_stream(&mut self.out, 0x08A5, text, &text_xml(node.child("txPr")));
        let over = node.flag("overlay").unwrap_or(false);
        more(&mut self.out, 0x0F, &small(0x2F, over.into()));
        self.close();
    }

    /// The text of a legend or a table of values, which has no words.
    fn table_text(&mut self, node: &Node) -> u32 {
        let ink = self.ink_of(node.child("txPr"), &self.ink.clone());
        self.text(&Words {
            link: None,
            node: None,
            like: [None; 2],
            ink,
            flags: 0x30,
            place: 0,
            turn: 0,
        })
    }

    fn data_table(&mut self, node: &Node) {
        let names = [
            "showHorzBorder",
            "showVertBorder",
            "showOutline",
            "showKeys",
        ];
        let set = names.iter().enumerate().fold(0, |sum, (i, name)| {
            sum | u16::from(node.flag(name).unwrap_or(false)) << i
        });
        self.open(0x1063, &set.to_le_bytes());
        let mut data = vec![0; 16];
        data.extend([3, 1, 0x3F, 0]);
        self.open(0x1015, &data);
        put_pos(&mut self.out, [3, 2], [0; 4]);
        let text = self.table_text(node);
        let usual = Usual {
            line: Some([0; 3]),
            area: None,
        };
        self.frame(node.child("spPr"), usual, false);
        text_stream(&mut self.out, 0x08A5, text, &text_xml(node.child("txPr")));
        self.close();
        self.close();
    }
}

/// A series or one of its points, by the numbers its record has.
#[derive(Clone, Copy)]
struct Point<'n> {
    node: &'n Node,
    /// What the series says, which is so of a point that does not say it.
    series: &'n HashMap<&'n str, &'n Node>,
    at: u16,
    of: u16,
    order: u16,
}

const TEXT: u16 = 0x1025;
const FONT: u16 = 0x1026;
const LINE: u16 = 0x1007;
const AREA: u16 = 0x100A;
const MARKER: u16 = 0x1009;
const FRAME: u16 = 0x1032;

/// The labels of a series: its own, or those of all in its group.
fn labels_of<'n>(node: &'n Node, group: &'n Node) -> Option<&'n Node> {
    node.child("dLbls").or_else(|| group.child("dLbls"))
}

/// Whether both axes are of values.
fn is_points(group: &Node) -> bool {
    matches!(group.name.as_str(), "scatterChart" | "bubbleChart")
}

/// The form of columns in space, by its two numbers.
fn form_of(shape: Option<&str>) -> [u8; 2] {
    match shape {
        Some("cylinder") => [1, 0],
        Some("pyramid") => [0, 1],
        Some("cone") => [1, 1],
        Some("pyramidToMax") => [0, 2],
        Some("coneToMax") => [1, 2],
        _ => [0, 0],
    }
}

/// The first text a reference showed.
fn first_text(link: &Node) -> String {
    let point = link.child("strCache").and_then(|c| c.child("pt"));
    let text = point.and_then(|p| p.child("v"));
    text.map_or_else(String::new, |v| v.text.clone())
}

/// How many cells the tokens name, if they name some of one place.
fn cells_in(tokens: &[u8]) -> Option<u16> {
    let at = |i: usize| -> Option<u32> {
        Some(u16::from_le_bytes(tokens.get(i..i + 2)?.try_into().ok()?).into())
    };
    match (tokens.first()? & 0x1F, tokens.len()) {
        (0x1A, 7) => Some(1),
        (0x1B, 11) => {
            let rows = at(5)?.checked_sub(at(3)?)? + 1;
            let cols = (at(9)? & 0xFF).checked_sub(at(7)? & 0xFF)? + 1;
            Some((rows * cols).min(MOST_POINTS as u32) as u16)
        }
        _ => None,
    }
}

/// The number the older records have for a pattern, or for the nearest.
fn pattern_of(name: &str) -> u16 {
    match name {
        "pct50" | "pct40" => 2,
        "pct60" => 16,
        "pct70" | "pct75" | "pct80" | "pct90" => 3,
        "pct25" | "pct30" | "divot" | "dotGrid" | "dotDmnd" => 4,
        "pct20" => 17,
        "pct5" | "pct10" => 18,
        "dkHorz" | "narHorz" | "horzBrick" | "dashHorz" => 5,
        "dkVert" | "narVert" | "dashVert" => 6,
        "dkDnDiag" | "wdDnDiag" | "dashDnDiag" => 7,
        "dkUpDiag" | "wdUpDiag" | "dashUpDiag" | "diagBrick" => 8,
        "smCheck" | "lgCheck" | "solidDmnd" => 9,
        "trellis" | "weave" | "sphere" | "plaid" => 10,
        "ltHorz" | "horz" | "wave" | "zigZag" => 11,
        "ltVert" | "vert" => 12,
        "ltDnDiag" | "dnDiag" | "shingle" => 13,
        "ltUpDiag" | "upDiag" => 14,
        "smGrid" | "lgGrid" | "cross" | "openDmnd" | "diagCross" => 15,
        _ => 2,
    }
}
