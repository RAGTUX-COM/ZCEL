//! Workbooks saved as .ods: the .xlsx package zcel would save, written as
//! the OpenDocument spreadsheet that says the same. It is the way back from
//! `ods.rs`, and says things as Excel does when it saves one, with more
//! where LibreOffice has a place for what Excel leaves out.
//!
//! The rows of a sheet are read as a stream and written as they come, so a
//! large workbook is never there a second time.

mod cells;
pub(super) mod chart;
mod drawings;
mod formula;
mod looks;
mod numbers;
mod page;
mod rules;
mod shapes;

pub(super) use shapes::natural_size;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{BufRead, Cursor, Write as _};
use std::rc::Rc;

use zcel_core::DateSystem;
use zcel_core::formula::{StructuredRef, map_structured, quote_sheet_name};
use zcel_core::shape::ShapeTheme;

use super::super::model::attr;
use super::super::source::{
    Link, Lost, Written, failed, is_set, links, part, rect, rich_values, root, whole,
};
use super::super::xml::{Node, Pull};
use super::rules::Rect;
use crate::Error;
use crate::archive::Archive;
use crate::cells::unescape_excel;
use cells::Strings;
use looks::Styles;

/// The namespaces all parts declare.
const SPACES: &str = r#" xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" xmlns:ooo="http://openoffice.org/2004/office" xmlns:tableooo="http://openoffice.org/2009/table" xmlns:drawooo="http://openoffice.org/2010/draw" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" xmlns:css3t="http://www.w3.org/TR/css3-text/" xmlns:dr3d="urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0" xmlns:chartooo="http://openoffice.org/2010/chart" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" office:version="1.3""#;
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const KIND: &str = "application/vnd.oasis.opendocument.spreadsheet";

/// Text as XML has it, without the characters XML has none for.
fn xml_text(text: &str) -> String {
    let bad = |c: char| {
        (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{FFFE}' | '\u{FFFF}')
    };
    if text.contains(bad) {
        crate::package::escape(&text.replace(bad, ""))
    } else {
        crate::package::escape(text)
    }
}

/// A length in inches.
fn inches(length: f64) -> String {
    format!("{}in", (length * 1e6).round() / 1e6)
}

/// Text as paragraphs, one to a line.
fn paragraphs(text: &str) -> String {
    let mut out = String::from("<text:p>");
    put_text(&mut out, text, "</text:p><text:p>", true);
    out + "</text:p>"
}

/// Text inside a paragraph: `line` is what stands between two of its
/// lines, and `first` whether a paragraph starts here.
fn put_text(out: &mut String, text: &str, line: &str, mut first: bool) {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = text.split('\n').peekable();
    while let Some(words) = lines.next() {
        // White space is one space wherever it is, and none at an end, so
        // all of it but single spaces between words is spelled out.
        let mut rest = words;
        while let Some(at) = rest.find([' ', '\t']) {
            out.push_str(&xml_text(&rest[..at]));
            first &= at == 0;
            let spaces = &rest[at..];
            if let Some(after) = spaces.strip_prefix('\t') {
                out.push_str("<text:tab/>");
                rest = after;
                first = false;
                continue;
            }
            rest = spaces.trim_start_matches(' ');
            let count = spaces.len() - rest.len();
            let plain = usize::from(!first && !rest.is_empty() && !rest.starts_with('\t'));
            out.push_str(&" "[..plain]);
            match count - plain {
                0 => {}
                1 => out.push_str("<text:s/>"),
                more => {
                    let _ = write!(out, r#"<text:s text:c="{more}"/>"#);
                }
            }
            first = false;
        }
        out.push_str(&xml_text(rest));
        if lines.peek().is_some() {
            out.push_str(line);
            first = true;
        }
    }
}

/// A table, for the formulas that name it.
struct Table {
    name: String,
    sheet: String,
    rect: Rect,
    header: bool,
    totals: u32,
    /// In lower case.
    columns: Vec<String>,
}

/// What a formula needs to be written: the tables it may name, whose
/// cells it has instead.
struct Formulas<'a> {
    tables: &'a [Table],
    /// The names that are not written, in lower case: they are of other
    /// files, say.
    gone: HashSet<String>,
    /// Some formula named a table and has its cells now.
    named: Cell<bool>,
}

impl Formulas<'_> {
    /// The formula `text` of a cell, or of what else counts from it, in
    /// OpenFormula; `None` for one that has no form there, or uses a name
    /// that has none.
    fn expression(&self, text: &str, sheet: &str, cell: (u32, u32)) -> Option<String> {
        self.translated(text, sheet, cell)
            .filter(|out| self.gone.is_empty() || !formula::uses(out, &self.gone))
    }

    /// Finds the names that cannot be written, those that use such ones
    /// among them.
    fn find_gone(&mut self, names: &[Name]) {
        loop {
            let nowhere = (u32::MAX, u32::MAX);
            let before = self.gone.len();
            for name in names {
                if self.expression(&name.formula, "", nowhere).is_none() {
                    self.gone.insert(name.name.to_lowercase());
                }
            }
            if self.gone.len() == before {
                return;
            }
        }
    }

    fn translated(&self, text: &str, sheet: &str, cell: (u32, u32)) -> Option<String> {
        if !text.contains('[') || self.tables.is_empty() {
            return formula::expression(text).ok();
        }
        let mut whole = true;
        let mut named = false;
        let text = map_structured(text, &mut |sref| {
            let cells = self.cells(sref, sheet, cell);
            whole &= cells.is_some();
            named |= cells.is_some();
            cells
        });
        let out = whole.then(|| formula::expression(&text).ok())??;
        if named {
            self.named.set(true);
        }
        Some(out)
    }

    fn cells(&self, sref: &StructuredRef, sheet: &str, (row, col): (u32, u32)) -> Option<String> {
        let table = match &sref.table {
            Some(name) => self
                .tables
                .iter()
                .find(|t| t.name.to_lowercase() == name.to_lowercase())?,
            None => self.tables.iter().find(|t| {
                let [r1, r2, c1, c2] = t.rect;
                t.sheet == sheet && (r1..=r2).contains(&row) && (c1..=c2).contains(&col)
            })?,
        };
        let [r1, r2, c1, c2] = table.rect;
        let first = r1 + u32::from(table.header);
        let last = r2 - table.totals.min(r2 - r1);
        let items = sref.items;
        let data = items.data || !(items.headers || items.totals);
        let headers = items.headers && table.header;
        let totals = items.totals && table.totals > 0;
        let (from, to) = if items.this_row {
            // Beside no row of the table.
            if !(first..=last).contains(&row) {
                return Some("#VALUE!".into());
            }
            (row, row)
        } else if items.all {
            (r1, r2)
        } else if !(headers || data || totals) {
            return Some("#REF!".into());
        } else {
            (
                if headers {
                    r1
                } else if data {
                    first
                } else {
                    last + 1
                },
                if totals {
                    r2
                } else if data {
                    last
                } else {
                    r1
                },
            )
        };
        let place = |name: &str| {
            let name = name.to_lowercase();
            let at = table.columns.iter().position(|c| *c == name)?;
            Some(c1 + at as u32)
        };
        let (left, right) = match &sref.columns {
            None => (c1, c2),
            Some((one, None)) => (place(one)?, place(one)?),
            Some((one, Some(other))) => (place(one)?, place(other)?),
        };
        let at = |row: u32, col: u32| {
            let lock = if items.this_row { "" } else { "$" };
            format!("${}{lock}{}", zcel_core::column_name(col), row + 1)
        };
        let mut out = if table.sheet == sheet {
            String::new()
        } else {
            quote_sheet_name(&table.sheet) + "!"
        };
        out += &at(from, left);
        if (from, left) != (to, right) {
            out.push(':');
            out += &at(to, right);
        }
        Some(out)
    }
}

/// The sheets on their way into the file, kept compressed until what goes
/// before them is known.
struct Body {
    zip: zip::ZipWriter<Cursor<Vec<u8>>>,
    /// What is not compressed yet.
    text: String,
    /// How long what is compressed was.
    settled: u64,
}

impl Body {
    fn new() -> Result<Self, Error> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let fast = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1))
            .large_file(true);
        zip.start_file("body", fast).map_err(failed)?;
        Ok(Self {
            zip,
            text: String::new(),
            settled: 0,
        })
    }

    /// Puts away what there is, once it is much.
    fn settle(&mut self) -> Result<(), Error> {
        if self.text.len() > 1 << 20 {
            self.zip.write_all(self.text.as_bytes())?;
            self.settled += self.text.len() as u64;
            self.text.clear();
        }
        Ok(())
    }

    fn finish(mut self, out: &mut impl std::io::Write) -> Result<(), Error> {
        self.zip.write_all(self.text.as_bytes())?;
        drop(self.text);
        let whole = self.zip.finish().map_err(failed)?;
        let mut zip = zip::ZipArchive::new(whole).map_err(failed)?;
        std::io::copy(&mut zip.by_index(0).map_err(failed)?, out)?;
        Ok(())
    }
}

/// Rows or columns next to each other and their place in an outline.
#[derive(Debug, Clone, Copy)]
struct Level {
    first: u32,
    last: u32,
    level: u8,
    hidden: bool,
    collapsed: bool,
}

/// Where the groups of an outline start, each with whether it is closed,
/// and how many end before a row or column.
#[derive(Debug, Default, PartialEq)]
struct Groups {
    starts: BTreeMap<u32, Vec<bool>>,
    ends: BTreeMap<u32, usize>,
}

impl Groups {
    fn new(levels: &[Level]) -> Self {
        let mut out = Self::default();
        // The groups open so far, the outermost first: where each starts
        // and whether all in it is hidden.
        let mut open: Vec<(u32, bool)> = Vec::new();
        let mut next = 0;
        for l in levels {
            if l.first > next {
                out.end(&mut open, next, 0, false);
            }
            let level = usize::from(l.level);
            out.end(&mut open, l.first, level, l.collapsed);
            while open.len() < level {
                open.push((l.first, true));
            }
            for group in &mut open {
                group.1 &= l.hidden;
            }
            next = l.last + 1;
        }
        out.end(&mut open, next, 0, false);
        out
    }

    /// Ends the groups past `level` before `at`, which has a button that
    /// shows them again when it is `collapsed`.
    fn end(&mut self, open: &mut Vec<(u32, bool)>, at: u32, level: usize, collapsed: bool) {
        // The button is the outermost group's of those that are hidden.
        let closed = open
            .iter()
            .skip(level)
            .position(|g| g.1)
            .filter(|_| collapsed)
            .map(|i| i + level);
        while open.len() > level {
            let Some((from, _)) = open.pop() else { return };
            *self.ends.entry(at).or_default() += 1;
            // Of those that start together the outermost, which ends last,
            // comes first.
            self.starts
                .entry(from)
                .or_default()
                .insert(0, closed == Some(open.len()));
        }
    }
}

/// A sheet's part without its cells, and its rows that are in an outline.
fn skeleton(r: &mut dyn BufRead) -> (Node, Vec<Level>) {
    let mut kept: Vec<u8> = Vec::new();
    let mut levels = Vec::new();
    let mut piece = Vec::new();
    let mut inside = false;
    loop {
        piece.clear();
        if !matches!(r.read_until(b'>', &mut piece), Ok(n) if n > 0) {
            break;
        }
        let tag = &piece[piece.iter().rposition(|b| *b == b'<').unwrap_or(0)..];
        if !inside {
            inside = tag.starts_with(b"<sheetData") && !tag.ends_with(b"/>");
            kept.extend(&piece);
        } else if tag.starts_with(b"</sheetData") {
            inside = false;
            kept.extend(tag);
        } else if tag.starts_with(b"<row ") {
            let has = |name: &[u8]| tag.windows(name.len()).any(|w| w == name);
            if !has(b"outlineLevel=") && !has(b"collapsed=") {
                continue;
            }
            let start = tag.strip_suffix(b">").unwrap_or(tag);
            let start = start.strip_suffix(b"/").unwrap_or(start);
            let whole = Pull::new([start, b"/>"].concat().as_slice()).all();
            if let Some(row) = whole.child("row")
                && let Some(n) = row.get("r").and_then(|n| n.parse::<u32>().ok())
                && n > 0
            {
                levels.push(level(row, n - 1, n - 1));
            }
        }
    }
    let whole = Pull::new(kept.as_slice()).all();
    (root(whole).unwrap_or_default(), levels)
}

fn level(node: &Node, first: u32, last: u32) -> Level {
    Level {
        first,
        last,
        level: node
            .get("outlineLevel")
            .and_then(|l| l.parse().ok())
            .unwrap_or(0)
            .min(7),
        hidden: is_set(node, "hidden", false),
        collapsed: is_set(node, "collapsed", false),
    }
}

/// A sheet of the workbook, before its cells are read.
struct Sheet {
    name: String,
    /// The number it keeps while its place changes.
    number: Option<u32>,
    part: String,
    hidden: bool,
    root: Node,
    levels: Vec<Level>,
    links: HashMap<String, Link>,
    tables: Vec<Node>,
}

/// A name of the book, as the workbook has it.
struct Name {
    name: String,
    /// The place of its sheet among those written.
    sheet: Option<usize>,
    formula: String,
    hidden: bool,
}

/// Whether what a sheet or a book is protected with has a password.
fn has_password(protection: Option<&Node>) -> bool {
    protection.is_some_and(|p| {
        [
            "workbookHashValue",
            "workbookPassword",
            "hashValue",
            "password",
        ]
        .iter()
        .any(|a| p.get(a).is_some_and(|v| !v.is_empty()))
    })
}

/// The .ods file that says what the .xlsx package `package` does.
pub(crate) fn write(package: Vec<u8>) -> Result<Written, Error> {
    let archive = Archive::from_bytes(package)?;
    let mut lost = Lost::default();
    let workbook = part(&archive, "xl/workbook.xml")
        .ok_or_else(|| Error::Corrupt("it holds no workbook".into()))?;
    if has_password(workbook.child("workbookProtection")) {
        return Err(Error::PasswordInOpenDocument);
    }
    let book_links = links(&archive, "xl/workbook.xml");
    let mut sheets: Vec<Sheet> = Vec::new();
    // Each sheet's place among those written, by its place in the book.
    let mut places: Vec<Option<usize>> = Vec::new();
    for node in workbook.child("sheets").into_iter().flat_map(Node::nodes) {
        let link = node.get("r:id").and_then(|id| book_links.get(id));
        let Some(link) = link.filter(|l| l.kind == "worksheet") else {
            lost.add("chart sheets");
            places.push(None);
            continue;
        };
        if node.get("state") == Some("veryHidden") {
            lost.add("that Unhide does not list some hidden sheets");
        }
        let (root, levels) = archive.stream(&link.target, skeleton).unwrap_or_default();
        if has_password(root.child("sheetProtection")) {
            return Err(Error::PasswordInOpenDocument);
        }
        let links = links(&archive, &link.target);
        // In the order the sheet names them.
        let tables = root
            .child("tableParts")
            .into_iter()
            .flat_map(Node::nodes)
            .filter_map(|t| part(&archive, &links.get(t.get("r:id")?)?.target))
            .collect();
        places.push(Some(sheets.len()));
        sheets.push(Sheet {
            name: node.get("name").unwrap_or_default().to_owned(),
            number: whole(node, "sheetId"),
            part: link.target.clone(),
            hidden: node.get("state").is_some_and(|s| s != "visible"),
            root,
            levels,
            links,
            tables,
        });
    }
    if sheets.is_empty() {
        return Err(Error::NoWorksheet);
    }
    archive.check()?;
    unsaid(&archive, &sheets, &mut lost);
    let calculated = workbook.child("calcPr").and_then(|c| c.get("calcMode"));
    if calculated.is_some_and(|mode| mode != "auto") {
        lost.add("that formulas are calculated by hand");
    }
    if workbook.child("fileSharing").is_some() {
        lost.add("the advice to open it read-only and the password to change it");
    }
    let app = part(&archive, "docProps/app.xml").unwrap_or_default();
    let is_said = |name: &str| app.child(name).is_some_and(|n| !n.text().trim().is_empty());
    if is_said("Company") || is_said("Manager") {
        lost.add("the company and the manager in the properties");
    }

    let tables = tables(&sheets);
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let style_xml = archive.read_entry("xl/styles.xml");
    let style_root = part(&archive, "xl/styles.xml").unwrap_or_default();
    let styles = Styles::new(
        style_xml.as_deref().unwrap_or("<styleSheet/>"),
        &style_root,
        theme.as_deref(),
    );
    drop(style_root);
    let shape_theme = shapes::theme(theme.as_deref());
    let colors = styles.theme();
    let strings = Strings::read(&archive);
    if strings.phonetic {
        lost.add("phonetic guides");
    }
    let names: Vec<Name> = workbook
        .child("definedNames")
        .into_iter()
        .flat_map(Node::nodes)
        .filter_map(|n| {
            let sheet = match n.get("localSheetId") {
                Some(id) => Some((*places.get(id.parse::<usize>().ok()?)?)?),
                None => None,
            };
            Some(Name {
                name: n.get("name")?.to_owned(),
                sheet,
                formula: n.text(),
                hidden: is_set(n, "hidden", false),
            })
        })
        .collect();
    let from_1904 = workbook
        .child("workbookPr")
        .is_some_and(|p| is_set(p, "date1904", false));

    let mut writer = Writer {
        archive: &archive,
        styles,
        strings,
        formulas: Formulas {
            tables: &tables,
            gone: HashSet::new(),
            named: Cell::new(false),
        },
        lost,
        system: if from_1904 {
            DateSystem::From1904
        } else {
            DateSystem::From1900
        },
        first_sheet: formula::sheet(&sheets[0].name),
        validations: Vec::new(),
        pages: page::Pages::default(),
        formats: HashMap::new(),
        objects: drawings::Objects::default(),
        shown: 0,
        linked: 0,
        shapes: shape_theme,
        colors,
        names: &names,
        sheet_names: sheets.iter().map(|s| s.name.as_str()).collect(),
    };
    writer.formulas.find_gone(&names);
    let mut body = Body::new()?;
    for (i, sheet) in sheets.iter().enumerate() {
        let named = writer.names(&names, Some(i));
        writer.sheet(sheet, i, &names, &named, &mut body)?;
    }
    archive.check()?;
    body.text += &writer.names(&names, None);
    body.text += &writer.databases(&sheets);
    let Writer {
        mut styles,
        mut lost,
        validations,
        pages,
        objects,
        formulas,
        ..
    } = writer;
    if formulas.named.get() {
        lost.add("names of tables in formulas, which become cells");
    }
    if styles.lost {
        lost.add("patterns and gradients of fills");
    }

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let packed = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    // First in the file and as it is, so that the file's first bytes say
    // what it is.
    zip.start_file("mimetype", stored).map_err(failed)?;
    zip.write_all(KIND.as_bytes())?;
    zip.start_file("styles.xml", packed).map_err(failed)?;
    let shown = styles.named();
    let (layouts, masters) = pages.xml();
    write!(
        zip,
        "{DECLARATION}<office:document-styles{SPACES}>{}<office:styles>{shown}</office:styles><office:automatic-styles>{layouts}</office:automatic-styles><office:master-styles>{masters}</office:master-styles></office:document-styles>",
        styles.faces(),
    )?;
    let protected = workbook
        .child("workbookProtection")
        .is_some_and(|p| is_set(p, "lockStructure", false));
    let mut before = format!(
        "{DECLARATION}<office:document-content{SPACES}>{}<office:automatic-styles>{}</office:automatic-styles><office:body><office:spreadsheet{}>{}",
        styles.faces(),
        styles.automatic(),
        if protected {
            r#" table:structure-protected="true""#
        } else {
            ""
        },
        calculation(&workbook, from_1904),
    );
    if !validations.is_empty() {
        before += "<table:content-validations>";
        before.extend(validations);
        before += "</table:content-validations>";
    }
    let after = "</office:spreadsheet></office:body></office:document-content>";
    // Excel opens no file that says its sizes the way of the largest ones,
    // so only one that has to does.
    let long = before.len() as u64 + body.settled + (body.text.len() + after.len()) as u64;
    zip.start_file(
        "content.xml",
        packed.large_file(long >= u64::from(u32::MAX)),
    )
    .map_err(failed)?;
    zip.write_all(before.as_bytes())?;
    drop(before);
    body.finish(&mut zip)?;
    zip.write_all(after.as_bytes())?;
    for (name, data) in [
        ("meta.xml", meta(&archive)),
        ("settings.xml", settings(&workbook, &sheets, &places)),
    ] {
        zip.start_file(name, packed).map_err(failed)?;
        zip.write_all(data.as_bytes())?;
    }
    for (i, (chart, styles)) in objects.charts.iter().enumerate() {
        zip.start_file(format!("Object {}/content.xml", i + 1), packed)
            .map_err(failed)?;
        zip.write_all(chart.as_bytes())?;
        // Excel passes over a chart that has none.
        zip.start_file(format!("Object {}/styles.xml", i + 1), packed)
            .map_err(failed)?;
        zip.write_all(styles.as_bytes())?;
    }
    for (source, name) in &objects.pictures {
        zip.start_file(name.as_str(), packed).map_err(failed)?;
        let copied = archive.stream(source, |r| std::io::copy(r, &mut zip));
        copied.transpose()?;
    }
    for (name, data) in &objects.made {
        zip.start_file(name.as_str(), stored).map_err(failed)?;
        zip.write_all(data)?;
    }
    let mut listed = String::new();
    let objects = objects.listed();
    let files = [
        ("/", KIND),
        ("content.xml", "text/xml"),
        ("styles.xml", "text/xml"),
        ("meta.xml", "text/xml"),
        ("settings.xml", "text/xml"),
    ];
    let objects = objects.iter().map(|(name, kind)| (name.as_str(), *kind));
    for (name, kind) in files.into_iter().chain(objects) {
        let _ = write!(
            listed,
            "<manifest:file-entry{}{}/>",
            attr("manifest:full-path", name),
            attr("manifest:media-type", kind)
        );
    }
    zip.start_file("META-INF/manifest.xml", packed)
        .map_err(failed)?;
    write!(
        zip,
        r#"{DECLARATION}<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">{listed}</manifest:manifest>"#
    )?;
    Ok(Written {
        bytes: zip.finish().map_err(failed)?.into_inner(),
        lost: lost.0,
    })
}

fn tables(sheets: &[Sheet]) -> Vec<Table> {
    let all = sheets
        .iter()
        .flat_map(|s| s.tables.iter().map(move |t| (s, t)));
    all.filter_map(|(sheet, table)| {
        let count = |name: &str, usual| {
            table
                .get(name)
                .and_then(|n| n.parse::<u32>().ok())
                .unwrap_or(usual)
        };
        Some(Table {
            name: table.get("displayName").or(table.get("name"))?.to_owned(),
            sheet: sheet.name.clone(),
            rect: rect(table.get("ref")?)?,
            header: count("headerRowCount", 1) > 0,
            totals: count("totalsRowCount", 0),
            columns: table
                .child("tableColumns")?
                .all("tableColumn")
                .map(|c| unescape_excel(c.get("name").unwrap_or_default()).to_lowercase())
                .collect(),
        })
    })
    .collect()
}

/// What is in the workbook's parts that an .ods file has no place for.
fn unsaid(archive: &Archive, sheets: &[Sheet], lost: &mut Lost) {
    rich_values(archive, lost);
    let names = archive.names();
    for (start, what) in [
        ("xl/vbaProject", "macros"),
        ("xl/macrosheets/", "macros"),
        (
            "xl/pivotTables/",
            "PivotTables, whose cells become plain values",
        ),
        ("xl/slicers/", "slicers"),
        ("xl/timelines/", "timelines"),
        ("xl/ctrlProps/", "form controls"),
        ("xl/activeX/", "form controls"),
        ("xl/embeddings/", "embedded objects"),
        (
            "xl/featurePropertyBag/",
            "checkboxes in cells, which become TRUE and FALSE",
        ),
        (
            "xl/threadedComments/",
            "threads of comments, which become notes",
        ),
        ("xl/externalLinks/", "links to other files"),
        ("xl/connections", "data connections"),
        ("xl/queryTables/", "data connections"),
    ] {
        if names.iter().any(|n| n.starts_with(start)) {
            lost.add(what);
        }
    }
    for sheet in sheets {
        let mut extensions = sheet
            .root
            .child("extLst")
            .into_iter()
            .flat_map(Node::nodes)
            .flat_map(Node::nodes);
        if extensions.any(|n| n.tag.name.ends_with("sparklineGroups")) {
            lost.add("sparklines");
        }
        let outline = sheet.root.child("sheetPr");
        let outline = outline.and_then(|p| p.child("outlinePr"));
        let above = |o: &Node| !is_set(o, "summaryBelow", true) || !is_set(o, "summaryRight", true);
        if outline.is_some_and(above) {
            lost.add("that the summaries of an outline are above or left of it");
        }
        let links = sheet.root.child("hyperlinks").into_iter();
        if links
            .flat_map(Node::nodes)
            .any(|l| l.get("tooltip").is_some_and(|t| !t.is_empty()))
        {
            lost.add("the tips of links");
        }
        if sheet.root.child("scenarios").is_some() {
            lost.add("scenarios");
        }
        let setup = sheet.root.child("pageSetup");
        if setup.is_some_and(|p| is_set(p, "blackAndWhite", false)) {
            lost.add("printing in black and white");
        }
        if sheet.root.child("legacyDrawingHF").is_some() {
            lost.add("pictures in headers and footers");
        }
        if sheet.root.child("customSheetViews").is_some() {
            lost.add("custom views");
        }
        if sheet.root.child("protectedRanges").is_some() {
            lost.add("the ranges of a protected sheet that may be edited");
        }
        let sorted = |n: &Node| {
            n.child("sortState").is_some()
                || n.child("autoFilter")
                    .is_some_and(|f| f.child("sortState").is_some())
        };
        if sorted(&sheet.root) || sheet.tables.iter().any(sorted) {
            lost.add("the sorting a table or a sheet remembers");
        }
        let panes = sheet
            .root
            .child("sheetViews")
            .into_iter()
            .flat_map(Node::nodes)
            .filter_map(|view| view.child("pane"));
        if panes
            .into_iter()
            .any(|p| !p.get("state").is_some_and(|s| s.starts_with("frozen")))
        {
            lost.add("panes that are split and not frozen");
        }
        // The first rule that holds for a cell is the only one the format
        // shows there, as if each stopped the ones after it.
        let rules: Vec<&Node> = sheet
            .root
            .all("conditionalFormatting")
            .flat_map(|f| f.all("cfRule"))
            .collect();
        if rules.len() > 1 && rules.iter().any(|r| !is_set(r, "stopIfTrue", false)) {
            lost.add("conditional formats after the first that holds for a cell");
        }
        let styled = |t: &Node| {
            t.child("tableStyleInfo")
                .is_some_and(|s| s.get("name").is_some())
        };
        if sheet.tables.iter().any(styled) {
            lost.add("the styles of tables");
        }
    }
}

struct Writer<'a> {
    archive: &'a Archive,
    styles: Styles,
    strings: Strings,
    formulas: Formulas<'a>,
    lost: Lost,
    system: DateSystem,
    /// The name of the first sheet, as an address has it.
    first_sheet: String,
    validations: Vec<String>,
    pages: page::Pages,
    formats: HashMap<u32, Rc<cells::Shown>>,
    objects: drawings::Objects,
    /// How many drawings there were.
    shown: usize,
    /// How many empty cells have links.
    linked: u32,
    /// What of the theme shapes take, and its colours in the order files
    /// number them.
    shapes: ShapeTheme,
    colors: [u32; 12],
    names: &'a [Name],
    sheet_names: Vec<&'a str>,
}

impl Writer<'_> {
    /// The formula of the name a chart reads: `Sheet1!Sales` for one of a
    /// sheet, `Book.xlsx!Sales` or `[0]!Sales` for one of the workbook.
    fn named(&self, formula: &str) -> Option<String> {
        let (of, name) = formula.trim().rsplit_once('!').unwrap_or(("", formula));
        let of = match of.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')) {
            Some(quoted) => quoted.replace("''", "'"),
            None => of.to_owned(),
        };
        let place = self
            .sheet_names
            .iter()
            .position(|s| s.to_lowercase() == of.to_lowercase());
        // Of another file, whose name comes before.
        if place.is_none() && of.contains('[') && of != "[0]" {
            return None;
        }
        let of_sheet = |sheet: Option<usize>| {
            let mut names = self.names.iter();
            names.find(|n| n.sheet == sheet && n.name.to_lowercase() == name.to_lowercase())
        };
        let found = place
            .and_then(|p| of_sheet(Some(p)))
            .or_else(|| of_sheet(None))?;
        Some(found.formula.clone())
    }

    /// The names of the book, or of the sheet at `sheet`.
    fn names(&mut self, names: &[Name], sheet: Option<usize>) -> String {
        let mut out = String::new();
        for name in names.iter().filter(|n| n.sheet == sheet) {
            let shown = match name.name.strip_prefix("_xlnm.") {
                Some("_FilterDatabase") => continue,
                Some(builtin) => builtin,
                None => &name.name,
            };
            let nowhere = (u32::MAX, u32::MAX);
            let Some(text) = self.formulas.expression(&name.formula, "", nowhere) else {
                self.lost.add("some names");
                continue;
            };
            let range = text
                .strip_prefix('[')
                .and_then(|t| t.strip_suffix(']'))
                .filter(|t| !t.contains(['[', ']', '#']));
            out += &match range {
                Some(range) => format!(
                    "<table:named-range{}{}",
                    attr("table:name", shown),
                    attr("table:cell-range-address", whole_address(range))
                ),
                None => format!(
                    "<table:named-expression{}{}",
                    attr("table:name", shown),
                    attr("table:expression", format!("of:={text}"))
                ),
            };
            // Relative references count from here.
            out += &attr(
                "table:base-cell-address",
                format!("{}.$A$1", self.first_sheet),
            );
            if name.hidden {
                out += r#" table:hidden="true""#;
            }
            out += "/>";
        }
        if out.is_empty() {
            return out;
        }
        format!("<table:named-expressions>{out}</table:named-expressions>")
    }

    fn databases(&mut self, sheets: &[Sheet]) -> String {
        let mut out = String::new();
        for sheet in sheets {
            let own = sheet.root.child("autoFilter");
            let tables = sheet
                .tables
                .iter()
                .map(|t| (Some(t), t.child("autoFilter"), t.get("ref")));
            let own = own.map(|f| (None, Some(f), f.get("ref")));
            for (table, filter, range) in tables.chain(own) {
                if let Some(rect) = range.and_then(rect) {
                    out += &rules::database(&sheet.name, rect, table, filter, &mut self.lost);
                }
            }
        }
        if out.is_empty() {
            return out;
        }
        format!("<table:database-ranges>{out}</table:database-ranges>")
    }
}

/// `Sheet.A1:.B2` with the sheet at both ends.
fn whole_address(range: &str) -> String {
    match range.split_once(":.") {
        Some((from, to)) => {
            let sheet = from.rsplit_once('.').map_or("", |(sheet, _)| sheet);
            format!("{from}:{sheet}.{to}")
        }
        None => range.to_owned(),
    }
}

/// How the workbook is calculated.
fn calculation(workbook: &Node, from_1904: bool) -> String {
    let mut out = String::from(
        r#"<table:calculation-settings table:case-sensitive="false" table:search-criteria-must-apply-to-whole-cell="true" table:use-wildcards="true" table:use-regular-expressions="false" table:automatic-find-labels="false""#,
    );
    let empty = Node::default();
    let calc = workbook.child("calcPr").unwrap_or(&empty);
    if !is_set(calc, "fullPrecision", true) {
        out += r#" table:precision-as-shown="true""#;
    }
    out.push('>');
    if from_1904 {
        out += r#"<table:null-date table:date-value="1904-01-01" table:value-type="date"/>"#;
    }
    let iterates = is_set(calc, "iterate", false);
    if iterates
        || calc
            .get("iterateCount")
            .or(calc.get("iterateDelta"))
            .is_some()
    {
        let _ = write!(
            out,
            "<table:iteration{}{}{}/>",
            attr("table:status", if iterates { "enable" } else { "disable" }),
            attr("table:steps", calc.get("iterateCount").unwrap_or("100")),
            attr(
                "table:maximum-difference",
                calc.get("iterateDelta").unwrap_or("0.001")
            )
        );
    }
    out + "</table:calculation-settings>"
}

/// The document's properties.
fn meta(archive: &Archive) -> String {
    let core = part(archive, "docProps/core.xml").unwrap_or_default();
    let mut out = String::from("<meta:generator>zcel</meta:generator>");
    let text = |name: &str| {
        core.child(name)
            .map(Node::text)
            .filter(|t| !t.trim().is_empty())
    };
    let mut put = |tag: &str, value: Option<String>| {
        if let Some(value) = value {
            let _ = write!(out, "<{tag}>{}</{tag}>", xml_text(&value));
        }
    };
    put("dc:title", text("dc:title"));
    put("dc:description", text("dc:description"));
    put("dc:subject", text("dc:subject"));
    for word in text("cp:keywords").iter().flat_map(|k| k.split(',')) {
        let word = word.trim().to_owned();
        put("meta:keyword", Some(word).filter(|w| !w.is_empty()));
    }
    put("meta:initial-creator", text("dc:creator"));
    put("dc:creator", text("cp:lastModifiedBy"));
    put("meta:creation-date", text("dcterms:created"));
    put("dc:date", text("dcterms:modified"));
    put("meta:print-date", text("cp:lastPrinted"));
    let custom = part(archive, "docProps/custom.xml").unwrap_or_default();
    for property in custom.all("property") {
        let (Some(name), Some(value)) = (property.get("name"), property.nodes().next()) else {
            continue;
        };
        let text = value.text();
        let (kind, text) = match value.tag.name.as_str() {
            "vt:bool" => ("boolean", matches!(text.as_str(), "true" | "1").to_string()),
            "vt:filetime" => ("date", text),
            "vt:r8" | "vt:r4" | "vt:i4" | "vt:i2" | "vt:int" => ("float", text),
            _ => ("string", text),
        };
        let _ = write!(
            out,
            "<meta:user-defined{}{}>{}</meta:user-defined>",
            attr("meta:name", name),
            attr("meta:value-type", kind),
            xml_text(&text)
        );
    }
    format!(
        "{DECLARATION}<office:document-meta{SPACES}><office:meta>{out}</office:meta></office:document-meta>"
    )
}

/// How each sheet is looked at, which LibreOffice keeps here and Excel
/// nowhere.
fn settings(workbook: &Node, sheets: &[Sheet], places: &[Option<usize>]) -> String {
    let item = |name: &str, kind: &str, value: &dyn std::fmt::Display| {
        format!(
            r#"<config:config-item config:name="{name}" config:type="{kind}">{}</config:config-item>"#,
            xml_text(&value.to_string())
        )
    };
    let active = workbook
        .child("bookViews")
        .and_then(|v| v.child("workbookView"))
        .and_then(|v| v.get("activeTab"))
        .and_then(|a| a.parse::<usize>().ok())
        .and_then(|a| places.get(a).copied().flatten())
        .unwrap_or(0);
    let mut list = String::new();
    let empty = Node::default();
    for sheet in sheets {
        let view = sheet
            .root
            .child("sheetViews")
            .and_then(|v| v.child("sheetView"))
            .unwrap_or(&empty);
        let cell = |text: Option<&str>| {
            let [row, _, col, _] = text.and_then(rect)?;
            Some((row, col))
        };
        let pane = view
            .child("pane")
            .filter(|p| p.get("state").is_some_and(|s| s.starts_with("frozen")))
            .unwrap_or(&empty);
        let active_cell = view
            .all("selection")
            .find(|s| s.get("pane") == pane.get("activePane"))
            .and_then(|s| cell(s.get("activeCell")));
        let (row, col) = active_cell.unwrap_or((0, 0));
        let split = |name: &str| {
            pane.get(name)
                .and_then(|n| n.parse::<f64>().ok())
                .map_or(0, |n| n as u32)
        };
        let (x, y) = (split("xSplit"), split("ySplit"));
        let (top, left) = cell(pane.get("topLeftCell")).unwrap_or((y, x));
        let mut items =
            item("CursorPositionX", "int", &col) + &item("CursorPositionY", "int", &row);
        for (name, at, side, first) in [
            ("Horizontal", x, "Right", left),
            ("Vertical", y, "Bottom", top),
        ] {
            let frozen = at > 0;
            let mode = if frozen { 2 } else { 0 };
            items += &item(&format!("{name}SplitMode"), "short", &mode);
            items += &item(&format!("{name}SplitPosition"), "int", &at);
            let first = if frozen { first } else { 0 };
            items += &item(&format!("Position{side}"), "int", &first);
        }
        let corner = match (x > 0, y > 0) {
            (true, true) => 3,
            (true, false) => 1,
            _ => 2,
        };
        items += &item("ActiveSplitRange", "short", &corner);
        items += &item("ZoomType", "short", &0);
        items += &item("ZoomValue", "int", &view.get("zoomScale").unwrap_or("100"));
        for (name, from) in [
            ("ShowGrid", "showGridLines"),
            ("HasColumnRowHeaders", "showRowColHeaders"),
            ("ShowZeroValues", "showZeros"),
        ] {
            items += &item(name, "boolean", &is_set(view, from, true));
        }
        let _ = write!(
            list,
            "<config:config-item-map-entry{}>{items}</config:config-item-map-entry>",
            attr("config:name", &sheet.name)
        );
    }
    format!(
        r#"{DECLARATION}<office:document-settings{SPACES}><office:settings><config:config-item-set config:name="ooo:view-settings"><config:config-item-map-indexed config:name="Views"><config:config-item-map-entry>{}{}<config:config-item-map-named config:name="Tables">{list}</config:config-item-map-named></config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>"#,
        item("ViewId", "string", &"view1"),
        item("ActiveTable", "string", &sheets[active].name),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_space_that_counts_is_spelled_out() {
        for (text, xml) in [
            ("a b", "<text:p>a b</text:p>"),
            (" a  b ", "<text:p><text:s/>a <text:s/>b<text:s/></text:p>"),
            ("a\tb", "<text:p>a<text:tab/>b</text:p>"),
            (
                "a\r\n   b\n",
                "<text:p>a</text:p><text:p><text:s text:c=\"3\"/>b</text:p><text:p></text:p>",
            ),
            ("<\u{1}&", "<text:p>&lt;&amp;</text:p>"),
        ] {
            assert_eq!(paragraphs(text), xml, "{text:?}");
        }
    }

    #[test]
    fn groups_inside_one_another_close_by_their_buttons() {
        let row = |at, level, hidden, collapsed| Level {
            first: at,
            last: at,
            level,
            hidden,
            collapsed,
        };
        let groups = Groups::new(&[
            row(1, 1, false, false),
            row(2, 2, true, false),
            row(3, 2, true, false),
            row(4, 1, false, true),
            row(9, 1, true, false),
        ]);
        assert_eq!(groups.starts[&1], [false]);
        assert_eq!(groups.starts[&2], [true]);
        assert_eq!(groups.starts[&9], [false]);
        assert_eq!(groups.ends, BTreeMap::from([(4, 1), (5, 1), (10, 1)]));
    }
}
