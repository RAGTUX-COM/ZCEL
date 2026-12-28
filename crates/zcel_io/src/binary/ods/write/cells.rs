//! A sheet's columns, rows and cells. A sheet in an .ods file is whole,
//! down to its last cell, so what is alike and next to each other is
//! written once with how often it is there.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::rc::Rc;

use zcel_core::formula::shift_references_wrapping;
use zcel_core::{CellRef, DateSystem, MAX_COLS, MAX_ROWS, NumberFormat};

use super::super::super::formula::number as plain_number;
use super::super::super::model::attr;
use super::super::super::source::{is_set, number, part, rect};
use super::super::super::xml::{Item, Node, Pull};
use super::super::SHEET_ID;
use super::super::rules::Rect;
use super::{Body, Groups, Level, Name, Sheet, Writer, formula, level, put_text, rules};
use crate::Error;
use crate::archive::Archive;
use crate::cells::unescape_excel;

/// The empty cells of a file that get their links: Excel makes one link
/// for each, and stands still over those of a whole column.
const MAX_LINKED: u32 = 50_000;

/// The workbook's texts.
#[derive(Default)]
pub(super) struct Strings {
    all: Vec<Text>,
    /// Some text has how it is said beside it, which is not written.
    pub(super) phonetic: bool,
}

pub(super) enum Text {
    Plain(Box<str>),
    /// Pieces, each with its font when it has its own.
    Rich(Vec<(Option<Box<Node>>, String)>),
}

impl Text {
    fn read(node: &Node) -> Self {
        let words = |n: &Node| {
            let text = n.child("t").map(Node::text).unwrap_or_default();
            unescape_excel(&text).into_owned()
        };
        let runs: Vec<_> = node
            .all("r")
            .map(|r| (r.child("rPr").cloned().map(Box::new), words(r)))
            .collect();
        if runs.iter().any(|(font, _)| font.is_some()) {
            Self::Rich(runs)
        } else if runs.is_empty() {
            Self::Plain(words(node).into())
        } else {
            Self::Plain(runs.into_iter().map(|(_, t)| t).collect::<String>().into())
        }
    }
}

impl Strings {
    pub(super) fn read(archive: &Archive) -> Self {
        let mut all = Vec::new();
        let mut phonetic = false;
        archive.stream("xl/sharedStrings.xml", |r| {
            let mut pull = Pull::new(r);
            loop {
                match pull.next() {
                    Item::Open(tag) if tag.name == "si" => {
                        pull.refill();
                        let node = pull.node(tag);
                        phonetic |= node.child("rPh").is_some();
                        all.push(Text::read(&node));
                    }
                    Item::Over => break,
                    _ => {}
                }
            }
        });
        Self { all, phonetic }
    }
}

/// What a number is, by how it is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Number,
    Percent,
    Currency,
    Date,
    Time,
}

/// A number format as cells need it.
pub(super) struct Shown {
    kind: Kind,
    format: NumberFormat,
}

/// A run of columns that are alike.
struct Column {
    first: u32,
    last: u32,
    format: u32,
}

/// What one cell has beside its value.
#[derive(Default)]
struct Extra {
    note: String,
    /// Pictures and charts.
    frames: String,
    /// How many columns and rows it is merged over.
    span: Option<(u32, u32)>,
}

/// Something that is so for all cells of a range.
#[derive(Clone, Copy)]
enum Over {
    Condition(usize),
    Validation(usize),
    Merged,
    Link(usize),
}

/// The parts of a sheet that hold for ranges, and which of them there are
/// in the row being written.
struct Ranges {
    /// By their first rows.
    list: Vec<(Rect, Over)>,
    next: usize,
    active: Vec<usize>,
}

impl Ranges {
    /// Those that `row` is in; rows only go down.
    fn at(&mut self, row: u32) -> &[usize] {
        let list = &self.list;
        self.active.retain(|i| list[*i].0[1] >= row);
        while let Some((rect, _)) = self.list.get(self.next).filter(|(r, _)| r[0] <= row) {
            if rect[1] >= row {
                self.active.push(self.next);
            }
            self.next += 1;
        }
        &self.active
    }
}

/// What a sheet needs while its rows are written.
struct Grid<'a> {
    sheet: &'a Sheet,
    columns: Vec<Column>,
    ranges: Ranges,
    maps: Vec<String>,
    validations: Vec<String>,
    links: Vec<String>,
    extras: BTreeMap<(u32, u32), Extra>,
    /// Rows where something starts or ends, so that rows without cells are
    /// not written as one over them.
    edges: BTreeSet<u32>,
    groups: Groups,
    /// The rows that repeat on every page, when they can be said here.
    titles: Option<(u32, u32)>,
    breaks: BTreeSet<u32>,
    /// The rows of a filter that hides some.
    filtered: Option<(u32, u32)>,
    height: f64,
    custom_height: bool,
    hidden_rows: bool,
    shared: HashMap<String, (String, u32, u32)>,
    /// The conditions of cells some rules are for, by those rules.
    sets: HashMap<Vec<usize>, usize>,
}

/// Cells that hold nothing, until it is known how many there are.
#[derive(Default)]
struct Empty {
    count: u32,
    more: String,
    covered: bool,
    /// The link each has, whole.
    link: String,
}

impl Empty {
    fn put(&mut self, out: &mut String, count: u32, more: String, covered: bool, link: String) {
        let alike = self.covered == covered && self.more == more && self.link == link;
        if self.count > 0 && !alike {
            self.flush(out);
        }
        self.count += count;
        self.more = more;
        self.covered = covered;
        self.link = link;
    }

    fn flush(&mut self, out: &mut String) {
        if self.count == 0 {
            return;
        }
        let name = if self.covered {
            "covered-table-cell"
        } else {
            "table-cell"
        };
        let _ = write!(out, "<table:{name}");
        if self.count > 1 {
            out.push_str(&attr("table:number-columns-repeated", self.count));
        }
        out.push_str(&self.more);
        if self.link.is_empty() {
            out.push_str("/>");
        } else {
            let _ = write!(out, ">{}</table:{name}>", self.link);
        }
        self.count = 0;
    }
}

/// `Print_Titles` as its first and last column and row; neither when a
/// formula gives them, which is kept as a name.
fn titles(names: &[Name], place: usize) -> [Option<(u32, u32)>; 2] {
    let mut out = [None, None];
    let name = names
        .iter()
        .find(|n| n.sheet == Some(place) && n.name == "_xlnm.Print_Titles");
    // A comma in a sheet's name parts nothing.
    let mut quoted = false;
    let text = name.map_or("", |n| n.formula.as_str());
    for area in text.split(|c| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    }) {
        let (on, cells) = area.rsplit_once('!').unwrap_or(("", area));
        let plain = on.starts_with('\'') || !on.contains('(');
        let Some([r1, r2, c1, c2]) = rect(cells).filter(|_| plain) else {
            return [None, None];
        };
        if (r1, r2) == (0, MAX_ROWS - 1) {
            out[0] = Some((c1, c2));
        } else if (c1, c2) == (0, MAX_COLS - 1) {
            out[1] = Some((r1, r2));
        }
    }
    out
}

/// The rows or columns pages end before.
fn breaks(sheet: &Node, name: &str) -> BTreeSet<u32> {
    sheet
        .child(name)
        .into_iter()
        .flat_map(|b| b.all("brk"))
        .filter_map(|b| b.get("id")?.parse().ok())
        .filter(|id| *id > 0)
        .collect()
}

/// The start of a row or column group.
fn open_groups(out: &mut String, kind: &str, groups: &Groups, at: u32) {
    for closed in groups.starts.get(&at).into_iter().flatten() {
        let _ = write!(out, "<table:table-{kind}-group");
        if *closed {
            out.push_str(r#" table:display="false""#);
        }
        out.push('>');
    }
}

fn close_groups(out: &mut String, kind: &str, groups: &Groups, at: u32) {
    for _ in 0..groups.ends.get(&at).copied().unwrap_or(0) {
        let _ = write!(out, "</table:table-{kind}-group>");
    }
}

impl Writer<'_> {
    pub(super) fn sheet(
        &mut self,
        sheet: &Sheet,
        place: usize,
        names: &[Name],
        named: &str,
        body: &mut Body,
    ) -> Result<(), Error> {
        let root = &sheet.root;
        let [title_columns, title_rows] = titles(names, place);
        body.text += "<table:table";
        body.text += &attr("table:name", &sheet.name);
        if let Some(number) = sheet.number {
            body.text += &attr("xml:id", format!("{SHEET_ID}{number}"));
        }
        let style = self.sheet_style(sheet);
        body.text += &attr("table:style-name", style);
        let protection = root
            .child("sheetProtection")
            .filter(|p| is_set(p, "sheet", false));
        if protection.is_some() {
            body.text += r#" table:protected="true""#;
        }
        let printed: Vec<String> = names
            .iter()
            .find(|n| n.sheet == Some(place) && n.name == "_xlnm.Print_Area")
            .and_then(|n| formula::expression(&n.formula).ok())
            .into_iter()
            .flat_map(|t| t.split('~').map(str::to_owned).collect::<Vec<_>>())
            .map(|t| {
                let range = t.trim_matches(['(', ')']);
                let range = range.strip_prefix('[')?.strip_suffix(']')?;
                (!range.contains(['[', ']'])).then(|| super::whole_address(range))
            })
            // One made of a formula, in part or whole, is kept as a name.
            .collect::<Option<_>>()
            .unwrap_or_default();
        if !printed.is_empty() && !printed.iter().any(|p| p.contains('#')) {
            body.text += &attr("table:print-ranges", printed.join(" "));
        }
        body.text.push('>');

        let conditional = rules::conditional(
            root,
            &sheet.name,
            &mut self.styles,
            &self.formulas,
            &mut self.lost,
        );
        let mut list: Vec<(Rect, Over)> = conditional
            .places
            .iter()
            .map(|(rect, place)| (*rect, Over::Condition(*place)))
            .collect();
        let mut validations = Vec::new();
        for (rect, name) in rules::validations(
            root,
            &sheet.name,
            &self.formulas,
            &mut self.validations,
            &mut self.lost,
        ) {
            list.push((rect, Over::Validation(validations.len())));
            validations.push(name);
        }
        let mut extras: BTreeMap<(u32, u32), Extra> = BTreeMap::new();
        for merge in root
            .child("mergeCells")
            .into_iter()
            .flat_map(|m| m.all("mergeCell"))
        {
            let Some(rect) = merge.get("ref").and_then(rect) else {
                continue;
            };
            let [r1, r2, c1, c2] = rect;
            extras.entry((r1, c1)).or_default().span = Some((c2 - c1 + 1, r2 - r1 + 1));
            list.push((rect, Over::Merged));
        }
        let mut hrefs = Vec::new();
        for link in root
            .child("hyperlinks")
            .into_iter()
            .flat_map(|h| h.all("hyperlink"))
        {
            let (Some(rect), Some(href)) = (link.get("ref").and_then(rect), href(sheet, link))
            else {
                continue;
            };
            list.push((rect, Over::Link(hrefs.len())));
            hrefs.push(href);
        }
        self.notes(sheet, &mut extras);
        let drawings = self.drawings(sheet);
        for (cell, frame) in drawings.in_cells {
            extras.entry(cell).or_default().frames += &frame;
        }
        if !drawings.on_sheet.is_empty() {
            let _ = write!(
                body.text,
                "<table:shapes>{}</table:shapes>",
                drawings.on_sheet
            );
        }
        list.sort_by_key(|(rect, _)| rect[0]);

        let format = root.child("sheetFormatPr").cloned().unwrap_or_default();
        let columns = self.columns(sheet, &format, title_columns, &mut body.text);

        let breaks = breaks(root, "rowBreaks");
        let groups = Groups::new(&sheet.levels);
        // Rows that repeat are around the groups in them or not at all.
        let titles = title_rows.filter(|(first, last)| {
            !sheet
                .levels
                .iter()
                .any(|l| l.level > 0 && l.last + 1 >= *first && l.first <= last + 1)
        });
        let mut edges = BTreeSet::new();
        for ([r1, r2, ..], _) in &list {
            edges.extend([*r1, r2 + 1]);
        }
        for (row, _) in extras.keys() {
            edges.extend([*row, row + 1]);
        }
        for row in &breaks {
            edges.extend([*row, row + 1]);
        }
        edges.extend(groups.starts.keys().chain(groups.ends.keys()));
        if let Some((first, last)) = titles {
            edges.extend([first, last + 1]);
        }
        let filter = root.child("autoFilter").into_iter();
        let filtered = filter
            .chain(sheet.tables.iter().filter_map(|t| t.child("autoFilter")))
            .find(|f| f.child("filterColumn").is_some())
            .and_then(|f| rect(f.get("ref")?))
            .map(|[r1, r2, ..]| (r1, r2));
        let mut grid = Grid {
            sheet,
            columns,
            ranges: Ranges {
                list,
                next: 0,
                active: Vec::new(),
            },
            maps: conditional.maps,
            validations,
            links: hrefs,
            extras,
            edges,
            groups,
            titles,
            breaks,
            filtered,
            height: number(&format, "defaultRowHeight").unwrap_or(15.),
            custom_height: is_set(&format, "customHeight", false),
            hidden_rows: is_set(&format, "zeroHeight", false),
            shared: HashMap::new(),
            sets: HashMap::new(),
        };

        let archive = self.archive;
        let written = archive.stream(&sheet.part, |r| -> Result<u32, Error> {
            let mut pull = Pull::new(r);
            let mut next = 0;
            // Rows that only have looks, and the same ones, are said once.
            let mut waiting: Option<(u32, u32, Node)> = None;
            loop {
                pull.refill();
                match pull.next() {
                    Item::Open(tag) if tag.name == "worksheet" || tag.name == "sheetData" => {}
                    Item::Open(tag) if tag.name == "row" => {
                        let row = pull.node(tag);
                        let at = row
                            .get("r")
                            .and_then(|r| r.parse::<u32>().ok())
                            .map_or(next, |r| r.saturating_sub(1));
                        if at < next || at >= MAX_ROWS {
                            continue;
                        }
                        if let Some((_, count, first)) = &mut waiting
                            && at == next
                            && !grid.edges.contains(&at)
                            && alike(first, &row)
                        {
                            *count += 1;
                            next = at + 1;
                            continue;
                        }
                        if let Some((at, count, row)) = waiting.take() {
                            self.row(&mut grid, at, count, Some(&row), &mut body.text);
                        }
                        self.blank(&mut grid, next, at, &mut body.text);
                        next = at + 1;
                        if row.all("c").all(|c| c.children.is_empty()) {
                            waiting = Some((at, 1, row));
                        } else {
                            self.row(&mut grid, at, 1, Some(&row), &mut body.text);
                        }
                        body.settle()?;
                    }
                    Item::Open(_) => pull.skip(),
                    // The cells are all there were.
                    Item::Close | Item::Over => {
                        if let Some((at, count, row)) = waiting.take() {
                            self.row(&mut grid, at, count, Some(&row), &mut body.text);
                        }
                        return Ok(next);
                    }
                    Item::Text(_) => {}
                }
            }
        });
        let next = written.transpose()?.unwrap_or(0);
        self.blank(&mut grid, next, MAX_ROWS, &mut body.text);
        close_groups(&mut body.text, "row", &grid.groups, MAX_ROWS);
        if grid.titles.is_some_and(|(_, last)| last == MAX_ROWS - 1) {
            body.text += "</table:table-header-rows>";
        }
        body.text += named;
        body.text += &conditional.listed;
        if let Some(p) = protection {
            body.text += &allowed(p);
            if allows_more(p) {
                self.lost
                    .add("some of what a protected sheet lets people do");
            }
        }
        body.text += "</table:table>";
        body.settle()
    }

    fn sheet_style(&mut self, sheet: &Sheet) -> String {
        let picture = sheet.root.child("picture").and_then(|p| p.get("r:id"));
        let background = picture
            .and_then(|id| sheet.links.get(id))
            .and_then(|link| self.objects.picture(&link.target));
        if picture.is_some() && background.is_none() {
            self.lost.add("some pictures");
        }
        let master = self.pages.master(&sheet.root, background.as_deref());
        let view = sheet
            .root
            .child("sheetViews")
            .and_then(|v| v.child("sheetView"));
        let mut inside = format!(
            r#"<style:table-properties table:display="{}" style:writing-mode="{}""#,
            !sheet.hidden,
            if view.is_some_and(|v| is_set(v, "rightToLeft", false)) {
                "rl-tb"
            } else {
                "lr-tb"
            }
        );
        let color = sheet
            .root
            .child("sheetPr")
            .and_then(|p| p.child("tabColor"));
        if let Some(color) = self.styles.tab_color(color) {
            inside += &attr("table:tab-color", &color);
            inside += &attr("tableooo:tab-color", &color);
        }
        inside += "/>";
        let master = attr("style:master-page-name", master);
        self.styles.other("ta", "table", &master, &inside)
    }

    /// Writes the columns.
    fn columns(
        &mut self,
        sheet: &Sheet,
        format: &Node,
        titles: Option<(u32, u32)>,
        out: &mut String,
    ) -> Vec<Column> {
        let usual = number(format, "defaultColWidth").unwrap_or_else(|| {
            // A few pixels around so many digits, to a multiple of eight.
            let digits = number(format, "baseColWidth").unwrap_or(8.);
            ((digits * 7. + 5.) / 8.).ceil() * 8. / 7.
        });
        let nodes: Vec<(&Node, Level)> = sheet
            .root
            .child("cols")
            .into_iter()
            .flat_map(|c| c.all("col"))
            .filter_map(|c| {
                let first = c.get("min")?.parse::<u32>().ok()?.checked_sub(1)?;
                let last = c.get("max")?.parse::<u32>().ok()?.checked_sub(1)?;
                (first <= last && last < MAX_COLS).then(|| (c, level(c, first, last)))
            })
            .collect();
        let levels: Vec<Level> = nodes.iter().map(|(_, l)| *l).collect();
        let groups = Groups::new(&levels);
        let titles = titles.filter(|(first, last)| {
            !levels
                .iter()
                .any(|l| l.level > 0 && l.last + 1 >= *first && l.first <= last + 1)
        });
        let breaks = breaks(&sheet.root, "colBreaks");
        let mut edges = BTreeSet::from([0, MAX_COLS]);
        for l in &levels {
            edges.extend([l.first, l.last + 1]);
        }
        for col in &breaks {
            edges.extend([*col, col + 1]);
        }
        if let Some((first, last)) = titles {
            edges.extend([first, last + 1]);
        }
        let edges: Vec<u32> = edges.into_iter().filter(|e| *e <= MAX_COLS).collect();
        let mut columns = Vec::new();
        for pair in edges.windows(2) {
            let (first, last) = (pair[0], pair[1] - 1);
            close_groups(out, "column", &groups, first);
            if titles.is_some_and(|(_, end)| end + 1 == first) {
                *out += "</table:table-header-columns>";
            }
            if titles.is_some_and(|(start, _)| start == first) {
                *out += "<table:table-header-columns>";
            }
            open_groups(out, "column", &groups, first);
            let node = nodes
                .iter()
                .find(|(_, l)| (l.first..=l.last).contains(&first))
                .map(|(n, _)| *n);
            let width = node.and_then(|n| number(n, "width")).unwrap_or(usual);
            let format = node.and_then(|n| n.get("style")?.parse().ok()).unwrap_or(0);
            let style = self.styles.column(width, breaks.contains(&first));
            *out += "<table:table-column";
            *out += &attr("table:style-name", style);
            if last > first {
                *out += &attr("table:number-columns-repeated", last - first + 1);
            }
            if node.is_some_and(|n| is_set(n, "hidden", false)) {
                *out += r#" table:visibility="collapse""#;
            }
            *out += &attr("table:default-cell-style-name", self.styles.cell(format, 0));
            *out += "/>";
            columns.push(Column {
                first,
                last,
                format,
            });
        }
        close_groups(out, "column", &groups, MAX_COLS);
        if titles.is_some_and(|(_, last)| last == MAX_COLS - 1) {
            *out += "</table:table-header-columns>";
        }
        columns
    }

    /// The rows from `from` up to `to`, which the sheet says nothing of.
    fn blank(&mut self, grid: &mut Grid<'_>, mut from: u32, to: u32, out: &mut String) {
        while from < to {
            let end = grid
                .edges
                .range(from + 1..)
                .next()
                .map_or(to, |e| (*e).min(to));
            self.row(grid, from, end - from, None, out);
            from = end;
        }
    }

    /// `count` rows from `at` on that are alike.
    fn row(
        &mut self,
        grid: &mut Grid<'_>,
        at: u32,
        count: u32,
        node: Option<&Node>,
        out: &mut String,
    ) {
        close_groups(out, "row", &grid.groups, at);
        if grid.titles.is_some_and(|(_, last)| last + 1 == at) {
            *out += "</table:table-header-rows>";
        }
        if grid.titles.is_some_and(|(first, _)| first == at) {
            *out += "<table:table-header-rows>";
        }
        open_groups(out, "row", &grid.groups, at);
        let height = node.and_then(|n| number(n, "ht"));
        let custom = match node {
            Some(n) if height.is_some() => is_set(n, "customHeight", false),
            _ => grid.custom_height,
        };
        let hidden = node.map_or(grid.hidden_rows, |n| is_set(n, "hidden", false));
        let style = self.styles.row(
            height.unwrap_or(grid.height),
            custom,
            grid.breaks.contains(&at),
        );
        *out += "<table:table-row";
        *out += &attr("table:style-name", style);
        if count > 1 {
            *out += &attr("table:number-rows-repeated", count);
        }
        if hidden {
            let by_filter = grid
                .filtered
                .is_some_and(|(first, last)| at > first && at <= last);
            *out += &attr(
                "table:visibility",
                if by_filter { "filter" } else { "collapse" },
            );
        }
        out.push('>');

        // The look the row gives its cells.
        let own = node
            .filter(|n| is_set(n, "customFormat", false))
            .and_then(|n| n.get("s")?.parse::<u32>().ok());
        let mut cells: Vec<(u32, &Node)> = Vec::new();
        let mut next = 0;
        for cell in node.into_iter().flat_map(|n| n.all("c")) {
            let col = cell
                .get("r")
                .and_then(|r| r.parse::<CellRef>().ok())
                .map_or(next, |r| r.col);
            if col >= next && col < MAX_COLS {
                cells.push((col, cell));
                next = col + 1;
            }
        }
        let active: Vec<(Rect, Over)> = grid
            .ranges
            .at(at)
            .to_vec()
            .iter()
            .map(|i| grid.ranges.list[*i])
            .collect();
        // Where the row changes.
        let mut edges: Vec<u32> = vec![0];
        for (col, _) in &cells {
            edges.extend([*col, col + 1]);
        }
        for ([_, _, c1, c2], _) in &active {
            edges.extend([*c1, c2 + 1]);
        }
        let extras: Vec<u32> = if count == 1 {
            let here = grid.extras.range((at, 0)..(at, MAX_COLS));
            here.map(|((_, col), _)| *col).collect()
        } else {
            Vec::new()
        };
        for col in &extras {
            edges.extend([*col, col + 1]);
        }
        let conditions = active
            .iter()
            .any(|(_, o)| matches!(o, Over::Condition(_) | Over::Merged));
        if conditions && own.is_none() {
            // Cells without a look of their own take it from the columns.
            edges.extend(grid.columns.iter().map(|c| c.first));
        }
        if own.is_some() {
            edges.push(MAX_COLS);
        }
        edges.sort_unstable();
        edges.dedup();
        let mut cells = cells.into_iter().peekable();
        let mut empty = Empty::default();
        for pair in edges.windows(2) {
            let (first, end) = (pair[0], pair[1]);
            let cell = cells.next_if(|(col, _)| *col == first).map(|(_, c)| c);
            let mut set = Vec::new();
            let (mut validation, mut merged, mut link) = (None, false, None);
            for ([_, _, c1, c2], over) in &active {
                if !(*c1..=*c2).contains(&first) {
                    continue;
                }
                match over {
                    Over::Condition(place) => set.push(*place),
                    Over::Validation(place) => validation = Some(*place),
                    Over::Merged => merged = true,
                    Over::Link(place) => link = Some(*place),
                }
            }
            let extra = if extras.binary_search(&first).is_ok() {
                grid.extras.remove(&(at, first)).unwrap_or_default()
            } else {
                Extra::default()
            };
            let covered = merged && extra.span.is_none();
            let of_column = grid.columns[grid.columns.partition_point(|c| c.last < first)].format;
            let format = cell
                .and_then(|c| c.get("s"))
                .map(|s| s.parse().unwrap_or(0))
                .or(cell.map(|_| 0))
                .or(own)
                .unwrap_or(of_column);
            let set = self.condition_set(grid, set);
            let mut more = String::new();
            if format != of_column || set != 0 || covered || (own.is_some() && cell.is_none()) {
                more += &attr("table:style-name", self.styles.cell(format, set));
            }
            if let Some(place) = validation {
                more += &attr("table:content-validation-name", &grid.validations[place]);
            }
            if let Some((columns, rows)) = extra.span {
                more += &attr("table:number-columns-spanned", columns);
                more += &attr("table:number-rows-spanned", rows);
            }
            let (value, mut inside) = match cell {
                Some(cell) => {
                    let link = link.map(|l| grid.links[l].clone());
                    self.value(grid, cell, (at, first), format, link.as_deref())
                }
                None => Default::default(),
            };
            let is_empty = value.is_empty() && inside.is_empty();
            if let Some(place) = link
                && inside.is_empty()
                && !covered
                && self.may_link(count.saturating_mul(end - first))
            {
                let href = attr("xlink:href", &grid.links[place]);
                inside = format!(r#"<text:p><text:a{href} xlink:type="simple"/></text:p>"#);
            }
            if is_empty && extra.note.is_empty() && extra.frames.is_empty() {
                empty.put(out, end - first, more, covered, inside);
                continue;
            }
            empty.flush(out);
            let name = if covered {
                "covered-table-cell"
            } else {
                "table-cell"
            };
            let _ = write!(
                out,
                "<table:{name}{value}{more}>{}{inside}{}</table:{name}>",
                extra.note, extra.frames
            );
        }
        // Every row has a cell, whatever is in it.
        if edges.len() == 1 {
            empty.put(out, MAX_COLS, String::new(), false, String::new());
        } else if let Some(last) = edges.last().filter(|l| **l < MAX_COLS) {
            empty.put(out, MAX_COLS - last, String::new(), false, String::new());
        }
        empty.flush(out);
        *out += "</table:table-row>";
    }

    /// If `count` more empty cells may have links.
    fn may_link(&mut self, count: u32) -> bool {
        let all = self.linked.saturating_add(count);
        if all > MAX_LINKED {
            self.lost.add("links on very many empty cells");
            return false;
        }
        self.linked = all;
        true
    }

    /// The number of the conditions of cells the rules `set` are for.
    fn condition_set(&mut self, grid: &mut Grid<'_>, mut set: Vec<usize>) -> usize {
        if set.is_empty() {
            return 0;
        }
        set.sort_unstable();
        set.dedup();
        if let Some(known) = grid.sets.get(&set) {
            return *known;
        }
        let maps = set.iter().map(|i| grid.maps[*i].as_str()).collect();
        let number = self.styles.conditions(maps);
        grid.sets.insert(set, number);
        number
    }

    /// What a cell holds: the attributes that say it and the text that
    /// shows it.
    fn value(
        &mut self,
        grid: &mut Grid<'_>,
        cell: &Node,
        (row, col): (u32, u32),
        format: u32,
        link: Option<&str>,
    ) -> (String, String) {
        let mut out = self.formula(grid, cell, (row, col));
        let held = cell.child("v").map(Node::text);
        let mut shown = String::new();
        let words = |text: &str| Text::Plain(text.into());
        let text = match cell.get("t").unwrap_or("n") {
            "s" => {
                let place = held.as_deref().and_then(|v| v.trim().parse::<usize>().ok());
                match place.filter(|p| *p < self.strings.all.len()) {
                    Some(place) => {
                        out += r#" office:value-type="string""#;
                        let strings = std::mem::take(&mut self.strings);
                        self.text(&strings.all[place], format, link, &mut shown);
                        self.strings = strings;
                        return (out, shown);
                    }
                    None => return (out, shown),
                }
            }
            "inlineStr" => match cell.child("is") {
                Some(node) => {
                    out += r#" office:value-type="string""#;
                    Text::read(node)
                }
                None => return (out, shown),
            },
            "str" => {
                let text = held.unwrap_or_default();
                let text = unescape_excel(&text).into_owned();
                out += r#" office:value-type="string""#;
                if text.is_empty() {
                    return (out + r#" office:string-value="""#, shown);
                }
                words(&text)
            }
            "b" => {
                let truth = held.as_deref().map(str::trim) == Some("1");
                let _ = write!(
                    out,
                    r#" office:value-type="boolean" office:boolean-value="{truth}""#
                );
                words(if truth { "TRUE" } else { "FALSE" })
            }
            "e" => {
                let error = held.unwrap_or_default();
                out += r#" office:value-type="error""#;
                out += &attr("office:string-value", &error);
                out += r#" calcext:value-type="error""#;
                words(&error)
            }
            _ => {
                let Some(value) = held
                    .as_deref()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                else {
                    return (out, shown);
                };
                let system = self.system;
                let format = self.shown(format);
                out += &amount(value, format.kind, system);
                words(&format.format.format_in(value, system))
            }
        };
        self.text(&text, format, link, &mut shown);
        (out, shown)
    }

    fn shown(&mut self, format: u32) -> Rc<Shown> {
        if let Some(known) = self.formats.get(&format) {
            return known.clone();
        }
        let code = self.styles.code_of(format);
        let own = NumberFormat::new(&*code);
        let kind = if own.has_calendar_date() {
            Kind::Date
        } else if own.is_date() {
            Kind::Time
        } else if own.is_percent() {
            Kind::Percent
        } else if code.contains(['$', '€', '£', '¥']) {
            Kind::Currency
        } else {
            Kind::Number
        };
        let shown = Rc::new(Shown { kind, format: own });
        self.formats.insert(format, shown.clone());
        shown
    }

    /// The formula of a cell and the range its results take.
    fn formula(&mut self, grid: &mut Grid<'_>, cell: &Node, (row, col): (u32, u32)) -> String {
        let Some(node) = cell.child("f") else {
            return String::new();
        };
        let mut text = node.text();
        if node.get("t") == Some("dataTable") {
            self.lost
                .add("what-if tables, whose cells become plain values");
            return String::new();
        }
        if node.get("t") == Some("shared")
            && let Some(id) = node.get("si")
        {
            if !text.is_empty() {
                grid.shared.insert(id.to_owned(), (text.clone(), row, col));
            } else if let Some((first, from, left)) = grid.shared.get(id) {
                text = shift_references_wrapping(
                    first,
                    i64::from(row) - i64::from(*from),
                    i64::from(col) - i64::from(*left),
                );
            }
        }
        if text.is_empty() {
            return String::new();
        }
        let Some(text) = self
            .formulas
            .expression(&text, &grid.sheet.name, (row, col))
        else {
            self.lost
                .add("some formulas, whose cells become plain values");
            return String::new();
        };
        let mut out = attr("table:formula", format!("of:={text}"));
        if node.get("t") == Some("array") {
            // Only a cell with metadata says that its results spill.
            if cell.get("cm").is_some() {
                self.lost
                    .add("formulas that spill, which fill the same cells and no more");
            }
            let [r1, r2, c1, c2] = node
                .get("ref")
                .and_then(rect)
                .unwrap_or([row, row, col, col]);
            out += &attr("table:number-matrix-columns-spanned", c2 - c1 + 1);
            out += &attr("table:number-matrix-rows-spanned", r2 - r1 + 1);
        }
        out
    }

    /// Text as paragraphs, with the pieces that look another way than
    /// cells of the format `format` and the link around it all.
    fn text(&mut self, text: &Text, format: u32, link: Option<&str>, out: &mut String) {
        let open = link.map_or(String::new(), |href| {
            format!(
                r#"<text:a{} xlink:type="simple">"#,
                attr("xlink:href", href)
            )
        });
        let close = if link.is_some() { "</text:a>" } else { "" };
        let _ = write!(out, "<text:p>{open}");
        match text {
            Text::Plain(text) => {
                let line = format!("{close}</text:p><text:p>{open}");
                put_text(out, text, &line, true);
            }
            Text::Rich(runs) => {
                let base = self.styles.font_of(format);
                let mut first = true;
                for (font, text) in runs {
                    let (mut start, mut end) = (String::new(), "");
                    if let Some(font) = font {
                        let style = self.styles.text(font, Some(&base));
                        start = format!("<text:span{}>", attr("text:style-name", style));
                        end = "</text:span>";
                    }
                    out.push_str(&start);
                    let line = format!("{end}{close}</text:p><text:p>{open}{start}");
                    put_text(out, text, &line, first);
                    out.push_str(end);
                    first = text.ends_with('\n') || (first && text.is_empty());
                }
            }
        }
        let _ = write!(out, "{close}</text:p>");
    }

    /// The notes of a sheet, each to its cell.
    fn notes(&mut self, sheet: &Sheet, extras: &mut BTreeMap<(u32, u32), Extra>) {
        let find = |kind: &str| sheet.links.values().find(|l| l.kind == kind);
        let Some(comments) = find("comments").and_then(|l| part(self.archive, &l.target)) else {
            return;
        };
        let boxes = sheet
            .root
            .child("legacyDrawing")
            .and_then(|d| sheet.links.get(d.get("r:id")?))
            .and_then(|l| part(self.archive, &l.target))
            .map(|d| boxes(&d))
            .unwrap_or_default();
        let authors: Vec<String> = comments
            .child("authors")
            .into_iter()
            .flat_map(|a| a.all("author"))
            .map(Node::text)
            .collect();
        for node in comments
            .child("commentList")
            .into_iter()
            .flat_map(|l| l.all("comment"))
        {
            let Some([row, _, col, _]) = node.get("ref").and_then(rect) else {
                continue;
            };
            let shown = boxes.get(&(row, col));
            let mut out = String::from("<office:annotation");
            if shown.is_some_and(|b| b.shown) {
                out += r#" office:display="true""#;
            }
            if let Some((width, height)) = shown.and_then(|b| b.size) {
                out += &attr("svg:width", super::inches(width));
                out += &attr("svg:height", super::inches(height));
            }
            out.push('>');
            let author = node
                .get("authorId")
                .and_then(|a| authors.get(a.parse::<usize>().ok()?));
            if let Some(author) = author.filter(|a| !a.is_empty()) {
                let _ = write!(out, "<dc:creator>{}</dc:creator>", super::xml_text(author));
            }
            if let Some(text) = node.child("text") {
                self.text(&Text::read(text), 0, None, &mut out);
            }
            out += "</office:annotation>";
            extras.entry((row, col)).or_default().note = out;
        }
    }
}

/// The box of a note.
struct NoteBox {
    size: Option<(f64, f64)>,
    shown: bool,
}

/// The notes' boxes of an old drawing part, by their cells.
fn boxes(drawing: &Node) -> HashMap<(u32, u32), NoteBox> {
    let mut out = HashMap::new();
    for shape in drawing.all("v:shape") {
        let Some(data) = shape
            .child("x:ClientData")
            .filter(|d| d.get("ObjectType") == Some("Note"))
        else {
            continue;
        };
        let place = |name: &str| data.child(name)?.text().trim().parse::<u32>().ok();
        let (Some(row), Some(col)) = (place("x:Row"), place("x:Column")) else {
            continue;
        };
        let style = shape.get("style").unwrap_or_default();
        let length = |name: &str| {
            style
                .split(';')
                .filter_map(|s| s.split_once(':'))
                .find(|(n, _)| n.trim() == name)
                .and_then(|(_, v)| super::super::looks::inches(v))
        };
        out.insert(
            (row, col),
            NoteBox {
                size: length("width").zip(length("height")),
                shown: data.child("x:Visible").is_some(),
            },
        );
    }
    out
}

/// Where a link leads: a place in the file after a `#`, or another file or
/// page.
fn href(sheet: &Sheet, link: &Node) -> Option<String> {
    let place = link.get("location").filter(|l| !l.is_empty()).map(|l| {
        // A cell as OpenDocument has it, and a name as it is.
        let cells = formula::expression(l).ok().and_then(|t| {
            let inner = t.strip_prefix('[')?.strip_suffix(']')?;
            (!inner.contains(['[', '#'])).then(|| inner.to_owned())
        });
        let cells = cells.map(|c| match c.strip_prefix('.') {
            Some(own) => format!("{}.{own}", formula::sheet(&sheet.name)),
            None => c,
        });
        format!("#{}", cells.unwrap_or_else(|| l.to_owned()))
    });
    let Some(target) = link.get("r:id").and_then(|id| sheet.links.get(id)) else {
        return place;
    };
    let target = &target.target;
    let whole = target.starts_with(['/', '#', '\\']) || target.contains(':');
    // A path counts from inside the file, as if it were a folder.
    let up = if whole { "" } else { "../" };
    Some(format!("{up}{target}{}", place.unwrap_or_default()))
}

/// Whether two rows without values look the same, cell by cell.
fn alike(a: &Node, b: &Node) -> bool {
    let same = |name| a.get(name) == b.get(name);
    let look = |c: &Node| {
        let col = c.get("r").and_then(|r| r.parse::<CellRef>().ok())?.col;
        c.children
            .is_empty()
            .then(|| (col, c.get("s").map(str::to_owned)))
    };
    same("s")
        && same("customFormat")
        && same("ht")
        && same("customHeight")
        && same("hidden")
        && a.all("c").count() == b.all("c").count()
        && a.all("c")
            .zip(b.all("c"))
            .all(|(a, b)| look(a).is_some_and(|l| look(b) == Some(l)))
}

/// What a protected sheet still lets people do, where LibreOffice has it.
fn allowed(protection: &Node) -> String {
    let mut out = String::from("<loext:table-protection");
    for (name, from, usual) in [
        ("loext:select-protected-cells", "selectLockedCells", false),
        (
            "loext:select-unprotected-cells",
            "selectUnlockedCells",
            false,
        ),
        ("loext:insert-columns", "insertColumns", true),
        ("loext:insert-rows", "insertRows", true),
        ("loext:delete-columns", "deleteColumns", true),
        ("loext:delete-rows", "deleteRows", true),
        ("loext:use-autofilter", "autoFilter", true),
        ("loext:use-pivot", "pivotTables", true),
    ] {
        // Set is what is not allowed.
        if !is_set(protection, from, usual) {
            out += &attr(name, true);
        }
    }
    out + "/>"
}

/// Whether a protected sheet lets people do what the format cannot say.
fn allows_more(protection: &Node) -> bool {
    [
        "formatCells",
        "formatColumns",
        "formatRows",
        "insertHyperlinks",
        "sort",
    ]
    .iter()
    .any(|what| !is_set(protection, what, true))
}

/// The attributes for a number.
fn amount(value: f64, kind: Kind, system: DateSystem) -> String {
    // With a power where it is long, or Excel reads nothing of it.
    let said = attr("office:value", plain_number(value));
    let from_1904 = system == DateSystem::From1904;
    match kind {
        Kind::Percent => attr("office:value-type", "percentage") + &said,
        Kind::Currency => attr("office:value-type", "currency") + &said,
        // Said as a date only when it is read as the same number again.
        Kind::Date => match date(value, from_1904) {
            Some(date) if super::super::day(&date, from_1904) == Some(value) => {
                attr("office:value-type", "date") + &attr("office:date-value", date)
            }
            _ => attr("office:value-type", "float") + &said,
        },
        Kind::Time => match time(value) {
            Some(time) if super::super::duration(&time) == Some(value) => {
                attr("office:value-type", "time") + &attr("office:time-value", time)
            }
            _ => attr("office:value-type", "float") + &said,
        },
        Kind::Number => attr("office:value-type", "float") + &said,
    }
}

/// Seconds as hours, minutes and what is left, without the noise of a
/// part of a day.
fn clock(part: f64) -> (u64, u64, f64) {
    let seconds = (part * 86_400. * 1e6).round() / 1e6;
    let hours = (seconds / 3600.).floor();
    let minutes = ((seconds - hours * 3600.) / 60.).floor();
    let left = seconds - hours * 3600. - minutes * 60.;
    (hours as u64, minutes as u64, (left * 1e6).round() / 1e6)
}

fn date(value: f64, from_1904: bool) -> Option<String> {
    if !(0. ..2_958_466.).contains(&value) {
        return None;
    }
    let whole = value.floor();
    let days = if from_1904 {
        whole as i64 - 24_107
    } else {
        // Excel's 29 February 1900 is no day at all.
        match whole as i64 {
            60 => return None,
            n if n < 60 => n - 25_568,
            n => n - 25_569,
        }
    };
    // Howard Hinnant's way back from days since 1970.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let (h, m, s) = clock(value - whole);
    (h < 24).then(|| {
        let seconds = if s < 10. {
            format!("0{s}")
        } else {
            s.to_string()
        };
        format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{seconds}")
    })
}

fn time(value: f64) -> Option<String> {
    (0. ..1e6).contains(&value).then(|| {
        let (h, m, s) = clock(value);
        format!("PT{h:02}H{m:02}M{s}S")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times_are_the_same_numbers_again() {
        for (value, text) in [
            (43_861., "2020-01-31T00:00:00"),
            (43_861.5, "2020-01-31T12:00:00"),
            (1., "1900-01-01T00:00:00"),
            (61., "1900-03-01T00:00:00"),
        ] {
            assert_eq!(date(value, false).as_deref(), Some(text));
            assert_eq!(super::super::super::day(text, false), Some(value));
        }
        assert_eq!(date(60., false), None);
        assert_eq!(date(-1., false), None);
        assert_eq!(date(0., true).as_deref(), Some("1904-01-01T00:00:00"));
        assert_eq!(time(1.5).as_deref(), Some("PT36H00M0S"));
        // One that would come out another number is said as a number.
        let odd = amount(43_861.123_456_789, Kind::Date, DateSystem::From1900);
        assert!(odd.contains("float"), "{odd}");
    }
}
