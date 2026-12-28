//! OpenDocument spreadsheets, .ods: a zip package whose `content.xml` has
//! every sheet, cell by cell, `styles.xml` the named styles and the pages
//! for printing, `settings.xml` the views and `meta.xml` the document's
//! properties.
//!
//! A sheet in one is whole, down to its last row and column, so nearly all
//! of it is said to be there so many times over. Those runs are kept as
//! runs for as long as they can be.

mod chart;
mod drawings;
mod formula;
mod looks;
mod numbers;
mod outline;
mod page;
mod rules;
mod shapes;
mod text;
mod write;

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::io::{BufRead, Cursor, Read};
use std::rc::Rc;

use zcel_core::formula::{quote_sheet_name, shift_references_wrapping};
use zcel_core::{MAX_COLS, MAX_ROWS};

use super::formula::number;
use super::model::{
    CellFormula, Color, DECLARATION, MAIN, RowLook, SheetXml, Value, attr, flag, range_text,
    text_value, write_cell,
};
use super::source::Lost;
use super::xml::{Child, Item, Node, Pull, Tag};
use super::{Converted, zip_parts};
use crate::Error;
use crate::archive::Archive;
use drawings::{Drawings, Frame, Note};
use formula::Foreign;
use looks::{Format, Looks, inches};
use page::Pages;
use rules::{Conditional, Rect, Regions};
use shapes::{Ids, Reader, Shapes};

pub(crate) use write::write;

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const XML: &str = "application/vnd.openxmlformats-officedocument.";

/// The most XML written for cells and rows that are in a file only as so
/// many times the one before. A few bytes can ask for every cell there is,
/// seventeen thousand million of them; this is about three million.
const MAX_REPEATED: usize = 128 << 20;

/// What the `xml:id` of a sheet starts with, before its number.
const SHEET_ID: &str = "sheet";

/// The most links a sheet has, as in Excel.
const MAX_LINKS: usize = 65_530;

/// The most columns looked at for all rows together: a file can have a
/// million rows of one element each over sixteen thousand columns.
const MAX_STEPS: u64 = 400_000_000;

/// The most text read to name the columns of tables: many can start in the
/// same row. The ranges past it are names and no tables.
const MAX_HEADS: usize = 32 << 20;

/// The most XML the conditional formats and validations of all sheets are
/// written as: a rule stands in a file once for any number of sheets.
const MAX_RULES: usize = 128 << 20;

/// More sheets than this would each be a part of a package past the limit
/// of those.
const MAX_SHEETS: usize = 20_000;

/// Whether the package is an OpenDocument one: it says so, or it holds
/// what they hold and is none of Excel's.
fn is_document(bytes: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    let mut kind = [0; 64];
    let said = zip.by_name("mimetype").is_ok_and(|entry| {
        let mut said = Vec::new();
        entry
            .take(kind.len() as u64)
            .read_to_end(&mut said)
            .is_ok_and(|n| {
                kind[..n].copy_from_slice(&said);
                kind.starts_with(b"application/vnd.oasis.opendocument.")
            })
    });
    said || (zip.by_name("content.xml").is_ok() && zip.by_name(crate::package::WORKBOOK).is_err())
}

/// The package that says what the .ods file `bytes` does; `None` when
/// they are not one.
pub(super) fn convert(bytes: &[u8]) -> Result<Option<Converted>, Error> {
    if !is_document(bytes) {
        return Ok(None);
    }
    let archive = Archive::from_bytes(bytes.to_vec())?;
    if archive
        .stream("META-INF/manifest.xml", |r| encrypted(&mut Pull::new(r)))
        .unwrap_or(false)
    {
        return Err(Error::UnsupportedEncryption(
            "it is an OpenDocument file with a password".into(),
        ));
    }
    let mut reader = Converter {
        settings: Settings::read(&archive),
        ..Converter::default()
    };
    pulled(&archive, "styles.xml", |pull| reader.styles(pull));
    if pulled(&archive, "content.xml", |pull| reader.content(pull)).is_none() {
        return Err(Error::Corrupt("it holds no workbook".into()));
    }
    archive.check()?;
    if !reader.found {
        return Err(Error::Corrupt("it holds no workbook".into()));
    }
    let names = archive.names();
    if names
        .iter()
        .any(|n| n.starts_with("Basic/") || n.starts_with("Scripts/"))
    {
        reader.lost.add("macros");
    }
    let mut made = reader.finish(&archive)?;
    archive.check_unread();
    made.damaged = archive.not_whole();
    archive.check()?;
    Ok(Some(made))
}

/// What `read` makes of the part `name`, which is among the damaged ones
/// when it breaks off.
fn pulled<T>(
    archive: &Archive,
    name: &str,
    read: impl FnOnce(&mut Pull<&mut dyn BufRead>) -> T,
) -> Option<T> {
    let (read, damaged) = archive.stream(name, |r| {
        let mut pull = Pull::new(r);
        let read = read(&mut pull);
        (read, pull.damaged)
    })?;
    archive.note_streamed(name, !damaged);
    Some(read)
}

/// Whether the manifest says that some part is encrypted.
fn encrypted<R: BufRead>(pull: &mut Pull<R>) -> bool {
    loop {
        match pull.next() {
            Item::Open(tag) if tag.name == "manifest:encryption-data" => return true,
            Item::Over => return false,
            _ => {}
        }
    }
}

/// The part of the settings that says how each sheet is looked at.
#[derive(Debug, Default)]
struct Settings {
    active: Option<String>,
    sheets: HashMap<String, HashMap<String, String>>,
}

impl Settings {
    fn read(archive: &Archive) -> Self {
        let mut out = Self::default();
        let Some(whole) = pulled(archive, "settings.xml", |pull| pull.all()) else {
            return out;
        };
        let views = whole
            .child("office:document-settings")
            .and_then(|d| d.child("office:settings"))
            .and_then(|s| {
                s.all("config:config-item-set")
                    .find(|s| s.get("config:name") == Some("ooo:view-settings"))
            })
            .and_then(|s| s.child("config:config-item-map-indexed"))
            .and_then(|m| m.child("config:config-item-map-entry"));
        let Some(view) = views else { return out };
        let items = |node: &Node| -> HashMap<String, String> {
            node.all("config:config-item")
                .filter_map(|i| Some((i.get("config:name")?.to_owned(), i.text())))
                .collect()
        };
        out.active = items(view).remove("ActiveTable");
        if let Some(tables) = view.child("config:config-item-map-named") {
            for entry in tables.all("config:config-item-map-entry") {
                if let Some(name) = entry.get("config:name") {
                    out.sheets.insert(name.to_owned(), items(entry));
                }
            }
        }
        out
    }
}

/// So many columns next to each other that are alike.
#[derive(Debug, Clone)]
struct Columns {
    first: u32,
    last: u32,
    /// Its width in characters, when the file says it.
    width: Option<f64>,
    /// The style of its cells that have none.
    format: Rc<Format>,
    hidden: bool,
    level: u8,
    collapsed: bool,
}

/// So many rows under each other that are alike. Rows with cells in them
/// are one each.
#[derive(Debug, Clone)]
struct Rows {
    first: u32,
    count: u32,
    look: RowLook,
    /// Where its cells are in the sheet's.
    cells: std::ops::Range<usize>,
    /// It is only the one before once more.
    repeated: bool,
}

/// Cells next to each other that hold the same.
struct Run {
    first: u32,
    last: u32,
    /// The first column of its cell in the file, of which this can be only
    /// a part.
    from: u32,
    format: Rc<Format>,
    /// The style is only the one its column gives it.
    of_column: bool,
    value: Value,
    formula: Option<CellFormula>,
}

/// What a row's style says of it.
#[derive(Debug, Clone, Copy, Default)]
struct RowStyle {
    height: Option<u16>,
    custom: bool,
    page_break: bool,
}

/// Rows or columns that are together in an outline or repeat when printed.
enum Group {
    Outline { hidden: bool },
    Header { from: u32, rows: bool },
    Plain,
}

/// A sheet, as far as it is read.
#[derive(Default)]
struct Sheet {
    /// Its name in the file and in the book.
    name: String,
    shown: String,
    /// The number it keeps while its place changes, if zcel wrote one.
    number: Option<u32>,
    hidden: bool,
    style: Option<String>,
    xml: SheetXml,
    columns: Vec<Columns>,
    next_column: u32,
    rows: Vec<Rows>,
    next_row: u32,
    cells: String,
    conditional: Regions,
    validations: Regions,
    /// LibreOffice's own list, which has more than the styles say.
    listed: Option<Node>,
    notes: Vec<Note>,
    frames: Vec<Frame>,
    ids: Ids,
    links: String,
    relations: String,
    /// Where the picture behind the cells is.
    background: Option<String>,
    link_count: usize,
    /// The merged cells that go on below, by their first column: the last
    /// column, the last row and the style.
    merges: BTreeMap<u32, (u32, u32, Rc<Format>)>,
    level: u8,
    /// How many of the groups around are closed.
    closed: u32,
    /// A closed group ended: what comes next has its button.
    collapse_next: bool,
    title_rows: Option<(u32, u32)>,
    title_columns: Option<(u32, u32)>,
    print: Option<String>,
    filtered: bool,
    has_filter: bool,
}

/// A name of the book or of a sheet.
struct Name {
    name: String,
    sheet: Option<usize>,
    formula: String,
    hidden: bool,
}

#[derive(Default)]
struct Converter {
    settings: Settings,
    looks: Looks,
    shapes: Shapes,
    pages: Pages,
    lost: Lost,
    /// There is a spreadsheet in the file, whatever is in it.
    found: bool,
    /// The styles are all known.
    started: bool,
    sheets: Vec<Sheet>,
    shown: HashSet<String>,
    /// The next number for a sheet whose name another has, by the start
    /// of the name.
    numbered: HashMap<String, u32>,
    names: Vec<Name>,
    strings: Vec<Rc<str>>,
    string_places: HashMap<Rc<str>, u32>,
    row_styles: HashMap<String, RowStyle>,
    validations: HashMap<String, Node>,
    databases: Vec<Node>,
    /// Days are counted from 1904.
    from_1904: bool,
    calculation: String,
    protection: bool,
    repeated: usize,
    /// Columns looked at for rows.
    steps: u64,
    tables: Vec<String>,
    /// Bytes of the names of tables' columns read.
    heads: usize,
    /// The first row of a table last read: its sheet and row, and the text
    /// of its cells, by column, as places in `strings`.
    head: Option<((usize, u32), HashMap<u32, usize>)>,
    /// Bytes of rules for cells written.
    rules: usize,
}

impl Converter {
    fn styles<R: BufRead>(&mut self, pull: &mut Pull<R>) {
        loop {
            match pull.next() {
                Item::Open(tag) => match tag.name.as_str() {
                    "office:document-styles" => {}
                    "office:font-face-decls" => {
                        let node = pull.node(tag);
                        self.looks.add_faces(&node);
                    }
                    "office:styles" => {
                        let node = pull.node(tag);
                        self.looks.add(node, false);
                    }
                    "office:automatic-styles" | "office:master-styles" => {
                        let node = pull.node(tag);
                        self.pages.add(node);
                    }
                    _ => pull.skip(),
                },
                Item::Over => break,
                Item::Close | Item::Text(_) => {}
            }
        }
    }

    fn content<R: BufRead>(&mut self, pull: &mut Pull<R>) {
        loop {
            pull.refill();
            match pull.next() {
                Item::Open(tag) => match tag.name.as_str() {
                    "office:document-content" | "office:body" => {}
                    "office:spreadsheet" => {
                        self.found = true;
                        self.start();
                        self.protection = tag.is("table:structure-protected", "true");
                        if tag.get("table:protection-key").is_some() {
                            self.lost.add("the password of the protection");
                        }
                    }
                    "office:font-face-decls" => {
                        let node = pull.node(tag);
                        self.looks.add_faces(&node);
                    }
                    "office:automatic-styles" if !self.started => {
                        let node = pull.node_kept(tag);
                        self.looks.add(node, true);
                    }
                    "office:scripts" => {
                        if pull.node(tag).nodes().any(|n| n.is("office:script")) {
                            self.lost.add("macros");
                        }
                    }
                    "table:table" if self.found => self.table(pull, &tag),
                    "table:calculation-settings" => {
                        let node = pull.node(tag);
                        self.calculation(&node);
                    }
                    "table:content-validations" => {
                        let node = pull.node_kept(tag);
                        for child in node.children {
                            if let Child::Node(node) = child
                                && let Some(name) = node.get("table:name").map(str::to_owned)
                            {
                                self.validations.insert(name, node);
                            }
                        }
                    }
                    "table:named-expressions" => {
                        let node = pull.node(tag);
                        self.named(&node, None);
                    }
                    "table:database-ranges" => {
                        let node = pull.node_kept(tag);
                        self.databases
                            .extend(node.children.into_iter().filter_map(|c| match c {
                                Child::Node(n) if n.is("table:database-range") => Some(n),
                                _ => None,
                            }));
                    }
                    "table:data-pilot-tables" => {
                        if pull.node(tag).nodes().next().is_some() {
                            self.lost
                                .add("PivotTables, whose cells are plain values now,");
                        }
                    }
                    "table:tracked-changes" => {
                        if pull
                            .node(tag)
                            .nodes()
                            .any(|n| n.tag.name.starts_with("table:"))
                        {
                            self.lost.add("tracked changes");
                        }
                    }
                    "table:dde-links" => {
                        self.lost.add("links to other files");
                        pull.skip();
                    }
                    _ => pull.skip(),
                },
                Item::Over => break,
                Item::Close | Item::Text(_) => {}
            }
        }
        self.start();
    }

    fn start(&mut self) {
        if !self.started {
            self.started = true;
            self.looks.start();
        }
    }

    fn calculation(&mut self, node: &Node) {
        if let Some(date) = node
            .child("table:null-date")
            .and_then(|d| d.get("table:date-value"))
        {
            self.from_1904 = date.starts_with("1904-01-01");
        }
        if let Some(iteration) = node.child("table:iteration") {
            self.calculation += &flag("iterate", iteration.get("table:status") == Some("enable"));
            if let Some(steps) = iteration
                .get("table:steps")
                .and_then(|s| s.parse::<u32>().ok())
            {
                self.calculation += &attr("iterateCount", steps.clamp(1, 32_767));
            }
            if let Some(change) = iteration
                .get("table:maximum-difference")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|c| c.is_finite() && *c >= 0.)
            {
                self.calculation += &attr("iterateDelta", number(change));
            }
        }
        if node.get("table:precision-as-shown") == Some("true") {
            self.calculation += &attr("fullPrecision", 0);
        }
    }

    // Sheets.

    fn table<R: BufRead>(&mut self, pull: &mut Pull<R>, tag: &Tag) {
        let name = tag.get("table:name").unwrap_or_default();
        // The cells of another file, kept for formulas that name them.
        if name.starts_with("'file:") || name.contains("'#$") {
            self.lost.add("links to other files");
            pull.skip();
            return;
        }
        if self.sheets.len() >= MAX_SHEETS {
            self.lost.add("some sheets");
            pull.skip();
            return;
        }
        let mut shown = formula::sheet_name(name);
        if shown.is_empty() {
            shown = format!("Sheet{}", self.sheets.len() + 1);
        }
        // The number is counted on from the last one given to a sheet of
        // this name: a file may call thousands of sheets the same.
        let kept: String = shown.chars().take(20).collect();
        let n = self.numbered.entry(kept.to_lowercase()).or_insert(2);
        while !self.shown.insert(shown.to_lowercase()) {
            shown = format!("{kept}_{n}");
            *n += 1;
        }
        let style = tag.get("table:style-name").map(str::to_owned);
        let display = self.looks.property(
            "table",
            style.as_deref(),
            "style:table-properties",
            "table:display",
        );
        let mut sheet = Sheet {
            name: name.to_owned(),
            shown,
            number: tag
                .get("xml:id")
                .and_then(|id| id.strip_prefix(SHEET_ID)?.parse().ok())
                .filter(|n| (1..=0xFFFE).contains(n)),
            hidden: display == Some("false") || tag.is("table:display", "false"),
            style,
            print: tag
                .get("table:print-ranges")
                .filter(|_| tag.get("table:print") != Some("false"))
                .map(str::to_owned),
            ..Sheet::default()
        };
        if tag.is("table:protected", "true") {
            sheet.xml.protection =
                r#"<sheetProtection sheet="1" objects="1" scenarios="1"/>"#.into();
            if tag.get("table:protection-key").is_some() {
                self.lost.add("the password of the protection");
            }
        }
        let place = self.sheets.len();
        let mut groups: Vec<Group> = Vec::new();
        loop {
            pull.refill();
            match pull.next() {
                Item::Open(tag) => match tag.name.as_str() {
                    "table:table-column-group" | "table:table-row-group" => {
                        let hidden = tag.is("table:display", "false");
                        sheet.level = sheet.level.saturating_add(1);
                        sheet.closed += u32::from(hidden);
                        groups.push(Group::Outline { hidden });
                    }
                    "table:table-header-columns" => groups.push(Group::Header {
                        from: sheet.next_column,
                        rows: false,
                    }),
                    "table:table-header-rows" => groups.push(Group::Header {
                        from: sheet.next_row,
                        rows: true,
                    }),
                    "table:table-columns" | "table:table-rows" => groups.push(Group::Plain),
                    "table:table-column" => {
                        self.column(&mut sheet, &tag);
                        pull.skip();
                    }
                    "table:table-row" => self.row(&mut sheet, pull, &tag),
                    "table:shapes" => {
                        for node in pull.node(tag).nodes() {
                            self.drawing(&mut sheet, node, None);
                        }
                    }
                    "table:named-expressions" => {
                        let node = pull.node(tag);
                        self.named(&node, Some(place));
                    }
                    "calcext:conditional-formats" => sheet.listed = Some(pull.node_kept(tag)),
                    "loext:table-protection" | "table:table-protection" => {
                        if !sheet.xml.protection.is_empty() {
                            allow(&mut sheet.xml.protection, &tag);
                        }
                        pull.skip();
                    }
                    "office:forms" => {
                        if pull.node(tag).nodes().any(|f| f.nodes().next().is_some()) {
                            self.lost.add("form controls");
                        }
                    }
                    "calcext:sparkline-groups" => {
                        self.lost.add("sparklines");
                        pull.skip();
                    }
                    "table:scenario" => {
                        self.lost.add("scenarios");
                        pull.skip();
                    }
                    "table:table-source" | "office:dde-source" => {
                        self.lost.add("links to other files");
                        pull.skip();
                    }
                    _ => pull.skip(),
                },
                Item::Close => match groups.pop() {
                    Some(Group::Outline { hidden }) => {
                        sheet.level -= 1;
                        sheet.closed -= u32::from(hidden);
                        sheet.collapse_next = hidden;
                    }
                    Some(Group::Header { from, rows }) => {
                        let (next, titles) = if rows {
                            (sheet.next_row, &mut sheet.title_rows)
                        } else {
                            (sheet.next_column, &mut sheet.title_columns)
                        };
                        if next > from {
                            // Excel repeats one block of them.
                            let first = titles.map_or(from, |(first, _)| first);
                            *titles = Some((first, next - 1));
                        }
                    }
                    Some(Group::Plain) => {}
                    None => break,
                },
                Item::Text(_) => {}
                Item::Over => break,
            }
        }
        self.sheets.push(sheet);
    }

    fn column(&mut self, sheet: &mut Sheet, tag: &Tag) {
        let first = sheet.next_column;
        let count = tag
            .count("table:number-columns-repeated")
            .min(MAX_COLS.saturating_sub(first));
        if count == 0 {
            return;
        }
        sheet.next_column = first + count;
        let style = tag.get("table:style-name");
        let get = |name| {
            self.looks
                .property("table-column", style, "style:table-column-properties", name)
        };
        // Excel's characters are seven pixels wide, and it keeps widths in
        // parts of 256 of one.
        let width = get("style:column-width")
            .and_then(inches)
            .map(|w| ((w * 96. / 7. * 256.).floor() / 256.).clamp(0., 255.));
        if get("fo:break-before") == Some("page")
            && first > 0
            && sheet.xml.column_breaks.len() < 1026
        {
            sheet.xml.column_breaks.push(format!(
                r#"<brk id="{first}" max="{}" man="1"/>"#,
                MAX_ROWS - 1
            ));
        }
        let format = self.looks.format(
            tag.get("table:default-cell-style-name")
                .unwrap_or("Default"),
        );
        sheet.columns.push(Columns {
            first,
            last: first + count - 1,
            width,
            format,
            hidden: hidden(tag) || sheet.closed > 0,
            level: sheet.level.min(7),
            collapsed: std::mem::take(&mut sheet.collapse_next),
        });
    }

    fn row_style(&mut self, name: Option<&str>) -> RowStyle {
        let Some(name) = name else {
            return RowStyle::default();
        };
        if let Some(known) = self.row_styles.get(name) {
            return *known;
        }
        let get = |property| {
            self.looks.property(
                "table-row",
                Some(name),
                "style:table-row-properties",
                property,
            )
        };
        let style = RowStyle {
            height: get("style:row-height")
                .and_then(looks::twentieths)
                // Excel's highest row.
                .map(|h| h.min(8190)),
            custom: get("style:use-optimal-row-height") == Some("false"),
            page_break: get("fo:break-before") == Some("page"),
        };
        self.row_styles.insert(name.to_owned(), style);
        style
    }

    /// Room for `size` more bytes of what a file only repeats.
    fn room(&mut self, size: usize) -> bool {
        self.repeated += size;
        if self.repeated > MAX_REPEATED {
            self.lost.add("some of the cells that repeat others");
            return false;
        }
        true
    }

    /// Whether one more column may be looked at for a row, which a file can
    /// ask for the product of. Once they may not, cells look like the last
    /// column that was.
    fn step(&mut self) -> bool {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.lost.add("some of the cells that repeat others");
            return false;
        }
        true
    }

    fn row<R: BufRead>(&mut self, sheet: &mut Sheet, pull: &mut Pull<R>, tag: &Tag) {
        let first = sheet.next_row;
        let asked = tag.count("table:number-rows-repeated");
        let count = asked.min(MAX_ROWS - first);
        let default = tag.get("table:default-cell-style-name").map(str::to_owned);
        let mut runs: Vec<Run> = Vec::new();
        let mut next = 0;
        loop {
            pull.refill();
            match pull.next() {
                Item::Open(tag) => match tag.name.as_str() {
                    "table:table-cell" | "table:covered-table-cell" => {
                        let node = pull.node(tag);
                        if count > 0 {
                            self.cell(sheet, &node, (first, count), &mut next, &default, &mut runs);
                        } else if asked > 0 && !node.children.is_empty() {
                            self.lost.add("cells past the last row or column");
                        }
                    }
                    _ => pull.skip(),
                },
                Item::Text(_) => {}
                Item::Close | Item::Over => break,
            }
        }
        if count == 0 {
            return;
        }
        if asked > count && runs.iter().any(|r| r.value != Value::None) {
            self.lost.add("cells past the last row or column");
        }
        sheet.next_row = first + count;
        let own = self.row_style(tag.get("table:style-name"));
        if own.page_break && first > 0 && sheet.xml.row_breaks.len() < zcel_core::print::MAX_BREAKS
        {
            sheet.xml.row_breaks.push(format!(
                r#"<brk id="{first}" max="{}" man="1"/>"#,
                MAX_COLS - 1
            ));
        }
        sheet.filtered |= tag.is("table:visibility", "filter");

        // A row whose end looks like nothing its columns ask for has that
        // look itself.
        let last_column = sheet
            .columns
            .last()
            .filter(|c| c.last == MAX_COLS - 1)
            .map_or(0, |c| c.format.xf);
        let style = match runs.last() {
            Some(run) if run.last == MAX_COLS - 1 => {
                (run.value == Value::None && !run.of_column && run.format.xf != last_column)
                    .then_some(run.format.xf)
            }
            _ => default
                .as_deref()
                .map(|name| self.looks.format(name).xf)
                .filter(|xf| *xf != last_column),
        };
        // Excel gives rows hidden to the end of the sheet no height, and
        // does not say that they are hidden.
        let shut = own.height == Some(0);
        let look = RowLook {
            row: first,
            style,
            height: own.height.filter(|_| !shut).unwrap_or(300),
            custom_height: own.custom && !shut,
            hidden: hidden(tag) || sheet.closed > 0 || shut,
            level: sheet.level.min(7),
            collapsed: std::mem::take(&mut sheet.collapse_next),
        };
        let mut pieces: Vec<(u32, u32, &Run)> = Vec::new();
        for run in &runs {
            if run.value != Value::None || run.formula.is_some() {
                pieces.push((run.first, run.last, run));
                continue;
            }
            // Empty cells are written where they look like neither their
            // row nor their column.
            if let Some(style) = style {
                if style != run.format.xf {
                    pieces.push((run.first, run.last, run));
                }
                continue;
            }
            if run.of_column {
                continue;
            }
            let from = sheet.columns.partition_point(|c| c.last < run.first);
            let mut at = run.first;
            for column in &sheet.columns[from..] {
                if column.first > run.last || !self.step() {
                    break;
                }
                let end = column.last.min(run.last);
                if column.format.xf != run.format.xf {
                    pieces.push((at, end, run));
                }
                at = end + 1;
            }
            // Columns the file does not name look like nothing.
            if at <= run.last && run.format.xf != 0 {
                pieces.push((at, run.last, run));
            }
        }
        if pieces.is_empty() {
            sheet.rows.push(Rows {
                first,
                count,
                look,
                cells: 0..0,
                repeated: false,
            });
            return;
        }
        for row in first..first + count {
            let start = sheet.cells.len();
            let mut full = false;
            'cells: for (from, to, run) in &pieces {
                for col in *from..=*to {
                    let before = sheet.cells.len();
                    // What belongs to many cells belongs to the first.
                    let formula = run.formula.as_ref().filter(|f| {
                        matches!(f, CellFormula::Plain(_)) || (row == first && col == run.first)
                    });
                    write_cell(
                        &mut sheet.cells,
                        (row, col),
                        run.format.xf,
                        &run.value,
                        formula,
                        false,
                    );
                    if (row > first || col > run.from) && !self.room(sheet.cells.len() - before) {
                        sheet.cells.truncate(before);
                        full = true;
                        break 'cells;
                    }
                }
            }
            sheet.rows.push(Rows {
                first: row,
                count: 1,
                look: RowLook { row, ..look },
                cells: start..sheet.cells.len(),
                repeated: row > first,
            });
            if full {
                break;
            }
        }
    }

    fn cell(
        &mut self,
        sheet: &mut Sheet,
        node: &Node,
        (row, rows): (u32, u32),
        next: &mut u32,
        row_default: &Option<String>,
        runs: &mut Vec<Run>,
    ) {
        let first = *next;
        let asked = node.tag.count("table:number-columns-repeated");
        let count = asked.min(MAX_COLS - first);
        if asked > count && !node.children.is_empty() {
            self.lost.add("cells past the last row or column");
        }
        if count == 0 {
            return;
        }
        *next = first + count;
        let last = first + count - 1;
        let covered = node.is("table:covered-table-cell");
        let own = node
            .get("table:style-name")
            .or(row_default.as_deref())
            .map(|name| self.looks.format(name));
        // A merged cell's look is the look of all of it.
        let own = own.or_else(|| {
            let (_, (end, bottom, format)) = sheet.merges.range(..=first).next_back()?;
            (covered && *end >= first && *bottom >= row).then(|| format.clone())
        });
        let validation = node.get("table:content-validation-name");
        if let Some(name) = validation {
            sheet
                .validations
                .add(name, [row, row + rows - 1, first, last]);
        }
        // Where the style is the columns', each of them may have another.
        let mut parts: Vec<(u32, u32, Rc<Format>, bool)> = Vec::new();
        match own {
            Some(format) => parts.push((first, last, format, false)),
            None => {
                let from = sheet.columns.partition_point(|c| c.last < first);
                let mut at = first;
                for column in &sheet.columns[from..] {
                    if at > last || !self.step() {
                        break;
                    }
                    let end = column.last.min(last);
                    if let Some((_, before, format, _)) = parts.last_mut()
                        && format.xf == column.format.xf
                        && format.name == column.format.name
                    {
                        *before = end;
                    } else {
                        parts.push((at, end, column.format.clone(), true));
                    }
                    at = end + 1;
                }
                if at <= last {
                    parts.push((at, last, self.looks.format("Default"), true));
                }
            }
        }
        for (from, to, format, _) in &parts {
            let rect = [row, row + rows - 1, *from, *to];
            // Those of the cell's first column are the file's own; the
            // others it may ask for with a few bytes.
            if format.conditional
                && (*from == first
                    || sheet.conditional.goes_on(&format.name, rect)
                    || self.room(64))
            {
                sheet.conditional.add(&format.name, rect);
            }
        }
        self.merge(sheet, node, (row, first), &parts[0].2);
        let format = parts[0].2.clone();
        let (value, formula) = self.held(sheet, node, [row, row + rows - 1, first, last], &format);
        for child in node.nodes() {
            match child.tag.name.as_str() {
                "office:annotation" => self.note(sheet, child, (row, first)),
                name if name.starts_with("draw:") => {
                    self.drawing(sheet, child, Some((row, first)));
                }
                _ => {}
            }
        }
        for (from, to, format, of_column) in parts {
            runs.push(Run {
                first: from,
                last: to,
                from: first,
                format,
                of_column,
                value: value.clone(),
                formula: formula.clone(),
            });
        }
    }

    /// Something drawn, in a cell or without one on the sheet.
    fn drawing(&mut self, sheet: &mut Sheet, node: &Node, cell: Option<(u32, u32)>) {
        let (shapes, lost, ids) = (&mut self.shapes, &mut self.lost, &mut sheet.ids);
        let reader = Reader::new(shapes, &self.looks, lost, ids, cell);
        sheet.frames.extend(reader.read(node));
    }

    fn merge(
        &mut self,
        sheet: &mut Sheet,
        node: &Node,
        (row, col): (u32, u32),
        format: &Rc<Format>,
    ) {
        let spanned = |name| node.tag.count(name).max(1);
        let right = col
            .saturating_add(spanned("table:number-columns-spanned") - 1)
            .min(MAX_COLS - 1);
        let bottom = row
            .saturating_add(spanned("table:number-rows-spanned") - 1)
            .min(MAX_ROWS - 1);
        if (right, bottom) == (col, row) {
            return;
        }
        // Those that ended above are in nobody's way.
        while let Some((&at, &(end, last, _))) = sheet.merges.range(..=right).next_back() {
            if last < row {
                sheet.merges.remove(&at);
            } else if end >= col {
                // Two merged cells cannot share one.
                return;
            } else {
                break;
            }
        }
        sheet.merges.insert(col, (right, bottom, format.clone()));
        sheet.xml.merges.push(format!(
            r#"<mergeCell ref="{}"/>"#,
            range_text(row, bottom, col, right)
        ));
    }

    /// What a cell holds.
    fn held(
        &mut self,
        sheet: &mut Sheet,
        node: &Node,
        [row, bottom, first, last]: Rect,
        format: &Format,
    ) -> (Value, Option<CellFormula>) {
        let mut words = text::paragraphs(node);
        if words.cut {
            self.lost.add("the end of some long texts");
        }
        if words.more_links {
            self.lost.add("all but the first link of some cells");
        }
        if let Some(link) = words.link.take() {
            self.link(
                sheet,
                &link,
                &words.text,
                range_text(row, bottom, first, last),
            );
        }
        let formula = node.get("table:formula").and_then(|text| {
            let text = match formula::translate(text) {
                Ok(text) if !text.is_empty() && text.len() <= 8192 * 4 => text,
                Err(Foreign::OtherFile) => {
                    self.lost.add("links to other files");
                    return None;
                }
                Err(Foreign::WhatIf) => {
                    self.lost
                        .add("what-if tables, whose cells are plain values now,");
                    return None;
                }
                _ => {
                    self.lost.add("some formulas");
                    return None;
                }
            };
            let text = crate::arrays::future_prefixes(&text);
            if node.get("table:number-matrix-columns-spanned").is_none()
                && node.get("table:number-matrix-rows-spanned").is_none()
            {
                return Some(CellFormula::Plain(text));
            }
            let end = |at: u32, name, most: u32| {
                at.saturating_add(node.tag.count(name).max(1) - 1)
                    .min(most - 1)
            };
            Some(CellFormula::Array(
                text,
                range_text(
                    row,
                    end(row, "table:number-matrix-rows-spanned", MAX_ROWS),
                    first,
                    end(first, "table:number-matrix-columns-spanned", MAX_COLS),
                ),
            ))
        });
        let float = |name: &str| {
            node.get(name)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map(Value::Number)
        };
        let error = |text: &str| Value::Error(error(text));
        let value = if node.get("calcext:value-type") == Some("error") {
            // Of a formula: LibreOffice says it is text to all others.
            Some(error(&words.text))
        } else {
            match node.get("office:value-type").unwrap_or_default() {
                "float" | "percentage" | "currency" => float("office:value"),
                "date" => node
                    .get("office:date-value")
                    .and_then(|d| day(d, self.from_1904))
                    .map(Value::Number),
                "time" => node
                    .get("office:time-value")
                    .and_then(duration)
                    .map(Value::Number),
                "boolean" => node
                    .get("office:boolean-value")
                    .map(|b| Value::Bool(b == "true")),
                "error" => Some(error(
                    node.get("office:string-value").unwrap_or(&words.text),
                )),
                "string" => None,
                // An empty cell, whatever it shows.
                _ => Some(Value::None),
            }
        };
        let value = match value {
            Some(value) => value,
            None => {
                let said = node.get("office:string-value").filter(|_| words.is_empty());
                if let Some(said) = said {
                    let mut plain = text::Words::default();
                    plain.verbatim(said);
                    words = plain;
                }
                if formula.is_some() {
                    Value::Text(words.text)
                } else if words.is_empty() {
                    Value::None
                } else {
                    let font = format.font;
                    let styled = words.runs.iter().any(|(_, styles)| *styles != 0);
                    let rich = words.rich(|styles| self.looks.text_font(font, styles));
                    let rich = super::model::Rich {
                        runs: if styled { rich.runs } else { Vec::new() },
                        ..rich
                    };
                    Value::Shared(self.string(rich.xml(self.looks.fonts())))
                }
            }
        };
        (value, formula)
    }

    fn string(&mut self, xml: String) -> u32 {
        if let Some(place) = self.string_places.get(xml.as_str()) {
            return *place;
        }
        let place = self.strings.len() as u32;
        let xml: Rc<str> = xml.into();
        self.strings.push(xml.clone());
        self.string_places.insert(xml, place);
        place
    }

    fn link(&mut self, sheet: &mut Sheet, href: &str, text: &str, cells: String) {
        if sheet.link_count == MAX_LINKS {
            self.lost.add("some links");
            return;
        }
        sheet.link_count += 1;
        let mut out = format!(r#"<hyperlink ref="{cells}""#);
        if let Some(place) = href.strip_prefix('#') {
            // A place in the file, or a name.
            let place = match formula::reference(place) {
                Ok(place) if place.contains('!') && !place.contains("#REF!") => place,
                _ => place.to_owned(),
            };
            let _ = write!(out, r#" location="{}""#, text_value(&place));
        } else {
            let n = sheet.link_count;
            // Paths count from inside the file, as if it were a folder.
            let target = href.strip_prefix("../").unwrap_or(href);
            let _ = write!(
                sheet.relations,
                r#"<Relationship Id="link{n}" Type="{OFFICE}hyperlink" Target="{}" TargetMode="External"/>"#,
                text_value(target)
            );
            let _ = write!(out, r#" r:id="link{n}""#);
        }
        if !text.is_empty() && !text.contains('\n') {
            let _ = write!(out, r#" display="{}""#, text_value(text));
        }
        sheet.links += &out;
        sheet.links += "/>";
    }

    fn note(&mut self, sheet: &mut Sheet, node: &Node, (row, col): (u32, u32)) {
        let words = text::paragraphs(node);
        let text = words.rich(|styles| self.looks.text_font(0, styles));
        let length = |name: &str, usual: f64| {
            node.get(name)
                .and_then(inches)
                .filter(|l| *l > 0.)
                .unwrap_or(usual)
                .min(50.)
        };
        sheet.notes.push(Note {
            row,
            col,
            author: node.child("dc:creator").map(Node::text).unwrap_or_default(),
            text,
            shown: node.get("office:display") == Some("true"),
            // As large as Excel makes one.
            width: length("svg:width", 1.5),
            height: length("svg:height", 0.82),
        });
    }

    /// The names of the book, or of the sheet at `sheet`.
    fn named(&mut self, list: &Node, sheet: Option<usize>) {
        for node in list.nodes() {
            let Some(name) = node.get("table:name") else {
                continue;
            };
            let text = if node.is("table:named-range") {
                node.get("table:cell-range-address").map(formula::reference)
            } else if node.is("table:named-expression") {
                node.get("table:expression").map(formula::translate)
            } else {
                continue;
            };
            let text = match text {
                Some(Ok(text)) if !text.is_empty() => text,
                Some(Err(Foreign::OtherFile)) => {
                    self.lost.add("links to other files");
                    continue;
                }
                _ => {
                    self.lost.add("some names");
                    continue;
                }
            };
            // In Excel a name's own references count from the first cell.
            let base = node
                .get("table:base-cell-address")
                .and_then(rules::cells)
                .filter(|[row, _, col, _]| (*row, *col) != (0, 0));
            let text = match base {
                Some([row, _, col, _]) => {
                    shift_references_wrapping(&text, -i64::from(row), -i64::from(col))
                }
                None => text,
            };
            self.names.push(Name {
                name: name.to_owned(),
                sheet,
                formula: crate::arrays::future_prefixes(&text),
                hidden: node.get("table:hidden") == Some("true"),
            });
        }
    }

    // What the whole of the file is needed for.

    fn filters(&mut self) {
        let names: HashSet<String> = self.names.iter().map(|n| n.name.to_lowercase()).collect();
        let mut places: HashMap<String, usize> = HashMap::new();
        for (place, sheet) in self.sheets.iter().enumerate() {
            places.entry(sheet.name.clone()).or_insert(place);
        }
        for node in std::mem::take(&mut self.databases) {
            let address = node.get("table:target-range-address").unwrap_or_default();
            let place = sheet_of(address).and_then(|name| places.get(&name).copied());
            let (Some(place), Some(rect)) = (place, rules::cells(address)) else {
                self.lost.add("some filters");
                continue;
            };
            let name = node
                .get("table:name")
                .filter(|n| !n.is_empty() && !n.starts_with("__Anonymous"));
            let buttons = node.get("table:display-filter-buttons") == Some("true");
            let conditions = node.child("table:filter");
            if let Some(name) = name.filter(|n| !names.contains(&n.to_lowercase())) {
                if buttons && self.table_part(place, name, rect, &node) {
                    continue;
                }
                // Formulas may use it as they use a name.
                let sheet = &self.sheets[place];
                self.names.push(Name {
                    name: name.to_owned(),
                    sheet: None,
                    formula: cells_of(&sheet.shown, rect),
                    hidden: false,
                });
            }
            if !buttons {
                continue;
            }
            let sheet = &mut self.sheets[place];
            if sheet.has_filter {
                self.lost.add("some filters");
                continue;
            }
            sheet.has_filter = true;
            let [r1, r2, c1, c2] = rect;
            let (xml, lost) = rules::filter(&range_text(r1, r2, c1, c2), conditions);
            sheet.xml.filter = xml;
            if lost {
                self.lost.add("some filters");
            }
            self.names.push(Name {
                name: "_xlnm._FilterDatabase".into(),
                sheet: Some(place),
                formula: cells_of(&sheet.shown, rect),
                hidden: true,
            });
        }
    }

    /// Makes the range a table, when what is in its first row can name its
    /// columns.
    fn table_part(&mut self, place: usize, name: &str, rect: Rect, node: &Node) -> bool {
        let [r1, mut r2, c1, c2] = rect;
        let plain = name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
            && name.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && name.parse::<zcel_core::CellRef>().is_err();
        if !plain || r2 <= r1 || node.get("table:contains-header") == Some("false") {
            return false;
        }
        let Some(heads) = self.heads(place, r1, c1, c2) else {
            return false;
        };
        let footer = node.get("calcext:contains-footer") == Some("true") && r2 > r1 + 1;
        let whole = range_text(r1, r2, c1, c2);
        if footer {
            r2 -= 1;
        }
        let (filter, lost) = rules::filter(&range_text(r1, r2, c1, c2), node.child("table:filter"));
        if lost {
            self.lost.add("some filters");
        }
        let n = self.tables.len() + 1;
        let mut columns = String::new();
        for (i, head) in heads.iter().enumerate() {
            let _ = write!(
                columns,
                r#"<tableColumn id="{}" name="{}"/>"#,
                i + 1,
                text_value(head).replace('\n', "_x000a_")
            );
        }
        let totals = if footer {
            r#" totalsRowCount="1""#
        } else {
            r#" totalsRowShown="0""#
        };
        self.tables.push(format!(
            r#"{DECLARATION}<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="{n}" name="{name}" displayName="{name}" ref="{whole}"{totals}>{filter}<tableColumns count="{}">{columns}</tableColumns><tableStyleInfo showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>"#,
            heads.len()
        ));
        let sheet = &mut self.sheets[place];
        sheet
            .xml
            .tables
            .push(format!(r#"<tablePart r:id="table{n}"/>"#));
        let _ = write!(
            sheet.relations,
            r#"<Relationship Id="table{n}" Type="{OFFICE}table" Target="../tables/table{n}.xml"/>"#
        );
        true
    }

    /// The texts of cells next to each other, when each is text and no two
    /// are the same.
    fn heads(&mut self, place: usize, row: u32, c1: u32, c2: u32) -> Option<Vec<String>> {
        if self.head.as_ref().is_none_or(|(of, _)| *of != (place, row)) {
            self.head = Some(((place, row), self.texts_of(place, row)));
        }
        let (_, texts) = self.head.as_ref()?;
        let mut seen = HashSet::new();
        (c1..=c2)
            .map(|col| {
                let xml = self.strings.get(*texts.get(&col)?)?;
                self.heads += xml.len() + 32;
                if self.heads > MAX_HEADS {
                    return None;
                }
                let text = Pull::new(xml.as_bytes()).all().text();
                seen.insert(text.to_lowercase()).then_some(text)
            })
            .collect()
    }

    /// The cells of a row that are text, by column, as places in
    /// `strings`.
    fn texts_of(&self, place: usize, row: u32) -> HashMap<u32, usize> {
        let sheet = &self.sheets[place];
        let Ok(at) = sheet.rows.binary_search_by(|r| r.first.cmp(&row)) else {
            return HashMap::new();
        };
        let cells = &sheet.cells[sheet.rows[at].cells.clone()];
        let whole = Pull::new(cells.as_bytes()).all();
        whole
            .all("c")
            .filter(|c| c.get("t") == Some("s"))
            .filter_map(|cell| {
                let at = cell.get("r")?.parse::<zcel_core::CellRef>().ok()?;
                Some((at.col, cell.child("v")?.text().trim().parse().ok()?))
            })
            .collect()
    }

    fn views(&self, sheet: &Sheet, active: bool) -> String {
        let mut out = String::from("<sheetView");
        let none = HashMap::new();
        let settings = self.settings.sheets.get(&sheet.name).unwrap_or(&none);
        let get = |name: &str| settings.get(name).map(|v| v.trim());
        let count = |name: &str, most: u32| -> u32 {
            get(name)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0)
                .min(most - 1)
        };
        for (name, setting) in [
            ("showGridLines", "ShowGrid"),
            ("showRowColHeaders", "HasColumnRowHeaders"),
            ("showZeros", "ShowZeroValues"),
        ] {
            if get(setting) == Some("false") {
                out += &attr(name, 0);
            }
        }
        let direction = self.looks.property(
            "table",
            sheet.style.as_deref(),
            "style:table-properties",
            "style:writing-mode",
        );
        out += &flag("rightToLeft", matches!(direction, Some("rl-tb" | "rl")));
        out += &flag("tabSelected", active);
        if let Some(zoom) = get("ZoomValue").and_then(|z| z.parse::<u32>().ok())
            && zoom != 100
            && zoom != 0
        {
            out += &attr("zoomScale", zoom.clamp(10, 400));
        }
        out += r#" workbookViewId="0">"#;
        let frozen = |mode: &str, place: &str, most: u32| {
            if get(mode) == Some("2") {
                count(place, most)
            } else {
                0
            }
        };
        let x = frozen("HorizontalSplitMode", "HorizontalSplitPosition", MAX_COLS);
        let y = frozen("VerticalSplitMode", "VerticalSplitPosition", MAX_ROWS);
        let mut pane = "";
        if (x, y) != (0, 0) {
            pane = match (x, y) {
                (_, 0) => "topRight",
                (0, _) => "bottomLeft",
                _ => "bottomRight",
            };
            let left = count("PositionRight", MAX_COLS).max(x);
            let top = count("PositionBottom", MAX_ROWS).max(y);
            out += "<pane";
            if x > 0 {
                out += &attr("xSplit", x);
            }
            if y > 0 {
                out += &attr("ySplit", y);
            }
            out += &attr("topLeftCell", range_text(top, top, left, left));
            out += &attr("activePane", pane);
            out += r#" state="frozen"/>"#;
        }
        let row = count("CursorPositionY", MAX_ROWS);
        let col = count("CursorPositionX", MAX_COLS);
        if (row, col) != (0, 0) {
            let cell = range_text(row, row, col, col);
            out += "<selection";
            if !pane.is_empty() {
                out += &attr("pane", pane);
            }
            out += &attr("activeCell", &cell);
            out += &attr("sqref", &cell);
            out += "/>";
        }
        out + "</sheetView>"
    }

    /// The rows and columns as the worksheet has them.
    fn grid(&mut self, sheet: &mut Sheet) {
        // The width and height most have is every one's that says nothing.
        let mut widths: HashMap<u64, u64> = HashMap::new();
        for c in &sheet.columns {
            if let Some(width) = c.width {
                *widths.entry(width.to_bits()).or_default() += u64::from(c.last - c.first + 1);
            }
        }
        let width = widths
            .into_iter()
            .max_by_key(|(width, count)| (*count, *width))
            .map(|(width, _)| f64::from_bits(width));
        let mut heights: HashMap<(u16, bool), u64> = HashMap::new();
        for r in &sheet.rows {
            *heights
                .entry((r.look.height, r.look.custom_height))
                .or_default() += u64::from(r.count);
        }
        let (height, custom) = heights
            .into_iter()
            .max_by_key(|(height, count)| (*count, *height))
            .map_or((300, false), |(height, _)| height);
        let level = |list: &mut dyn Iterator<Item = u8>| list.max().unwrap_or(0);
        let row_level = level(&mut sheet.rows.iter().map(|r| r.look.level));
        let column_level = level(&mut sheet.columns.iter().map(|c| c.level));
        let mut format = String::from("<sheetFormatPr");
        if let Some(width) = width {
            format += &attr("defaultColWidth", number(width));
        }
        format += &attr("defaultRowHeight", f64::from(height) / 20.);
        format += &flag("customHeight", custom);
        if row_level > 0 {
            format += &attr("outlineLevelRow", row_level);
        }
        if column_level > 0 {
            format += &attr("outlineLevelCol", column_level);
        }
        // Rows hidden to the end of the sheet are said once, the rows above
        // then all having an element, as Excel has it.
        let hidden = sheet.rows.last().is_some_and(|r| {
            let look = r.look;
            look.hidden
                && (look.style, look.level, look.collapsed) == (None, 0, false)
                && r.cells.is_empty()
                && r.first + r.count == MAX_ROWS
                && r.first <= MAX_ROWS / 2
        });
        if hidden {
            sheet.rows.pop();
        }
        format += &flag("zeroHeight", hidden);
        sheet.xml.format = format + "/>";

        let mut columns: Vec<Columns> = Vec::new();
        for c in &sheet.columns {
            match columns.last_mut() {
                Some(last)
                    if (last.width, last.format.xf, last.hidden, last.level)
                        == (c.width, c.format.xf, c.hidden, c.level)
                        && !last.collapsed
                        && !c.collapsed =>
                {
                    last.last = c.last;
                }
                _ => columns.push(c.clone()),
            }
        }
        for c in columns {
            let own_width = c.width.filter(|w| Some(*w) != width);
            if own_width.is_none() && c.format.xf == 0 && !c.hidden && c.level == 0 && !c.collapsed
            {
                continue;
            }
            let mut out = format!(r#"<col min="{}" max="{}""#, c.first + 1, c.last + 1);
            out += &attr("width", number(c.width.or(width).unwrap_or(9.140625)));
            if c.format.xf != 0 {
                out += &attr("style", c.format.xf);
            }
            out += &flag("hidden", c.hidden);
            out += &flag("customWidth", own_width.is_some());
            if c.level > 0 {
                out += &attr("outlineLevel", c.level);
            }
            out += &flag("collapsed", c.collapsed);
            sheet.xml.columns += &(out + "/>");
        }

        let mut rows = String::with_capacity(sheet.cells.len() + sheet.rows.len() * 32);
        'rows: for r in &sheet.rows {
            let look = r.look;
            let plain = look.style.is_none()
                && (look.height, look.custom_height) == (height, custom)
                && !look.hidden
                && look.level == 0
                && !look.collapsed;
            if plain && r.cells.is_empty() && !hidden {
                continue;
            }
            for row in r.first..r.first + r.count {
                let own = RowLook {
                    row,
                    collapsed: look.collapsed && row == r.first,
                    ..look
                };
                let before = rows.len();
                rows += &own.open(height);
                rows += &sheet.cells[r.cells.clone()];
                rows += "</row>";
                if (row > r.first || r.repeated) && !self.room(rows.len() - before - r.cells.len())
                {
                    // The rows after are left out, but for those that are
                    // in the file themselves.
                    if row > r.first {
                        continue 'rows;
                    }
                }
            }
        }
        sheet.xml.rows = rows;
        sheet.cells = String::new();
    }

    fn rules(&mut self, sheet: &mut Sheet) {
        let mut conditional = Conditional::with_room(MAX_RULES.saturating_sub(self.rules));
        let styled = sheet.conditional.take();
        match sheet.listed.take() {
            Some(list) => conditional.listed(&mut self.looks, &list),
            None => conditional.styles(&mut self.looks, styled),
        }
        sheet.xml.extensions += &conditional.extension();
        sheet.xml.conditional = conditional.xml;
        self.rules += sheet.xml.conditional.len() + sheet.xml.extensions.len();
        if conditional.lost {
            self.lost.add("some conditional formats");
        }
        for (name, rects) in sheet.validations.take() {
            let made = self
                .validations
                .get(&name)
                .filter(|_| self.rules <= MAX_RULES)
                .and_then(|node| rules::validation(node, &rects));
            match made {
                Some(v) => {
                    let xml = v.xml();
                    self.rules += xml.len();
                    sheet.xml.validations.push(xml);
                }
                None => self.lost.add("some data validation"),
            }
        }
    }

    /// Takes out the names Excel says what is printed (`false`) and
    /// repeated (`true`) with, by their sheets.
    fn print_names(&mut self) -> HashMap<(usize, bool), String> {
        let mut out = HashMap::new();
        self.names.retain_mut(|n| {
            let name = n.name.strip_prefix("Excel_BuiltIn_").unwrap_or(&n.name);
            let titles = name.eq_ignore_ascii_case("Print_Titles");
            let Some(place) = n
                .sheet
                .filter(|_| titles || name.eq_ignore_ascii_case("Print_Area"))
            else {
                return true;
            };
            match out.entry((place, titles)) {
                Entry::Occupied(_) => true,
                Entry::Vacant(at) => {
                    at.insert(std::mem::take(&mut n.formula));
                    false
                }
            }
        });
        out
    }

    fn printing(&mut self, place: usize, said: &mut HashMap<(usize, bool), String>) {
        let sheet = &mut self.sheets[place];
        let style = sheet.style.as_deref();
        let mut properties = String::new();
        let color = ["table:tab-color", "tableooo:tab-color"]
            .iter()
            .find_map(|name| {
                self.looks
                    .property("table", style, "style:table-properties", name)
            })
            .and_then(looks::rgb);
        if let Some(color) = color {
            properties += &Color::Rgb(color).xml("tabColor");
        }
        if let Some(master) = self.looks.master_page(style) {
            let printing = self.pages.printing(master);
            if printing.fit {
                properties += r#"<pageSetUpPr fitToPage="1"/>"#;
            }
            sheet.xml.print_options = printing.options;
            sheet.xml.margins = printing.margins;
            sheet.xml.page = printing.page;
            sheet.xml.header_footer = printing.header_footer;
            sheet.background = printing.background;
        }
        let filtered = flag("filterMode", sheet.filtered && sheet.has_filter);
        if !properties.is_empty() || !filtered.is_empty() {
            sheet.xml.properties = format!("<sheetPr{filtered}>{properties}</sheetPr>");
        }

        // What is printed and repeated: as the sheet says it, or else the
        // names Excel says it with.
        let area = said.remove(&(place, false));
        let titles = said.remove(&(place, true));
        let area = match sheet.print.as_deref().map(rules::ranges) {
            Some(ranges) if !ranges.is_empty() => Some(
                ranges
                    .iter()
                    .map(|r| cells_of(&sheet.shown, *r))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            _ => area,
        };
        let quoted = quote_sheet_name(&sheet.shown);
        let columns = sheet.title_columns.map(|(a, b)| {
            let (a, b) = (zcel_core::column_name(a), zcel_core::column_name(b));
            format!("{quoted}!${a}:${b}")
        });
        let rows = sheet
            .title_rows
            .map(|(a, b)| format!("{quoted}!${}:${}", a + 1, b + 1));
        let titles = match (columns, rows) {
            (None, None) => titles,
            (columns, rows) => Some(
                columns
                    .into_iter()
                    .chain(rows)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        };
        for (name, formula) in [("_xlnm.Print_Area", area), ("_xlnm.Print_Titles", titles)] {
            if let Some(formula) = formula {
                self.names.push(Name {
                    name: name.into(),
                    sheet: Some(place),
                    formula,
                    hidden: false,
                });
            }
        }
    }

    fn finish(mut self, archive: &Archive) -> Result<Converted, Error> {
        if self.sheets.is_empty() {
            return Err(Error::NoWorksheet);
        }
        self.filters();
        let mut said = self.print_names();
        for place in 0..self.sheets.len() {
            self.printing(place, &mut said);
        }
        let mut parts: Vec<(String, String, Vec<u8>)> = Vec::new();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut part = |name: String, kind: &str, data: String| {
            parts.push((name, format!("{XML}{kind}+xml"), data.into_bytes()));
        };
        let mut related = String::new();
        let mut list = String::new();
        let mut drawings = Drawings::default();
        let mut notes = 0;
        // Excel opens no book without a sheet to look at.
        let first_shown = self.sheets.iter().position(|s| !s.hidden);
        if first_shown.is_none() {
            self.sheets[0].hidden = false;
        }
        let active = self
            .settings
            .active
            .as_ref()
            .and_then(|a| self.sheets.iter().position(|s| s.name == *a && !s.hidden))
            .or(first_shown)
            .unwrap_or(0);
        // A save finds a sheet's part by its number, wherever it was moved.
        // Those another program left out or gave twice are none.
        let numbers: HashSet<u32> = self.sheets.iter().filter_map(|s| s.number).collect();
        let is_numbered = numbers.len() == self.sheets.len();
        for (i, mut sheet) in std::mem::take(&mut self.sheets).into_iter().enumerate() {
            let n = i + 1;
            let number = sheet.number.filter(|_| is_numbered);
            let number = number.unwrap_or(n as u32);
            let state = if sheet.hidden {
                r#" state="hidden""#
            } else {
                ""
            };
            let _ = write!(
                list,
                r#"<sheet name="{}" sheetId="{number}"{state} r:id="rId{n}"/>"#,
                text_value(&sheet.shown)
            );
            let _ = write!(
                related,
                r#"<Relationship Id="rId{n}" Type="{OFFICE}worksheet" Target="worksheets/sheet{n}.xml"/>"#
            );
            sheet.xml.views = self.views(&sheet, i == active);
            self.grid(&mut sheet);
            self.rules(&mut sheet);
            sheet.xml.links = std::mem::take(&mut sheet.links);
            let mut links = std::mem::take(&mut sheet.relations);
            let column = |col: u32| {
                let at = sheet.columns.partition_point(|c| c.last < col);
                match sheet.columns.get(at) {
                    Some(c) if c.hidden => 0.,
                    Some(c) => (c.width.unwrap_or(9.) * 7.).round(),
                    None => 64.,
                }
            };
            let row = |row: u32| {
                let at = sheet.rows.partition_point(|r| r.first + r.count <= row);
                match sheet.rows.get(at) {
                    Some(r) if r.look.hidden => 0.,
                    Some(r) => (f64::from(r.look.height) / 15.).round(),
                    None => 20.,
                }
            };
            let boxes = drawings::notes(&mut sheet.notes, self.looks.fonts(), &column, &row);
            if let Some((comments, boxes)) = boxes {
                notes += 1;
                part(
                    format!("xl/comments{notes}.xml"),
                    "spreadsheetml.comments",
                    comments,
                );
                files.push((
                    format!("xl/drawings/vmlDrawing{notes}.vml"),
                    boxes.into_bytes(),
                ));
                let _ = write!(
                    links,
                    r#"<Relationship Id="notes" Type="{OFFICE}comments" Target="../comments{notes}.xml"/><Relationship Id="boxes" Type="{OFFICE}vmlDrawing" Target="../drawings/vmlDrawing{notes}.vml"/>"#
                );
                sheet.xml.legacy_drawing = r#"<legacyDrawing r:id="boxes"/>"#.into();
            }
            if let Some(d) = drawings.sheet(
                archive,
                &mut sheet.frames,
                &sheet.ids,
                (&column, &row),
                &mut self.lost,
            ) {
                let _ = write!(
                    links,
                    r#"<Relationship Id="drawing" Type="{OFFICE}drawing" Target="../drawings/drawing{d}.xml"/>"#
                );
                sheet.xml.drawing = r#"<drawing r:id="drawing"/>"#.into();
            }
            if let Some(href) = &sheet.background {
                match drawings.image(archive, href) {
                    Some(image) => {
                        let _ = write!(
                            links,
                            r#"<Relationship Id="background" Type="{OFFICE}image" Target="../media/{image}"/>"#
                        );
                        sheet.xml.picture = r#"<picture r:id="background"/>"#.into();
                    }
                    None => self.lost.add("some pictures"),
                }
            }
            if !links.is_empty() {
                files.push((
                    format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
                    relationships(&links).into_bytes(),
                ));
            }
            part(
                format!("xl/worksheets/sheet{n}.xml"),
                "spreadsheetml.worksheet",
                sheet.xml.xml(),
            );
        }
        for (i, table) in std::mem::take(&mut self.tables).into_iter().enumerate() {
            part(
                format!("xl/tables/table{}.xml", i + 1),
                "spreadsheetml.table",
                table,
            );
        }
        for (name, kind, data) in std::mem::take(&mut drawings.parts) {
            part(name, kind, data);
        }
        files.append(&mut drawings.files);
        part(
            "xl/workbook.xml".into(),
            "spreadsheetml.sheet.main",
            self.workbook(&list, active),
        );
        let mut strings = format!("{DECLARATION}<sst {MAIN}>");
        for text in &self.strings {
            let _ = write!(strings, "<si>{text}</si>");
        }
        part(
            "xl/sharedStrings.xml".into(),
            "spreadsheetml.sharedStrings",
            strings + "</sst>",
        );
        part(
            "xl/styles.xml".into(),
            "spreadsheetml.styles",
            self.looks.finish(),
        );
        if self.looks.full {
            self.lost.add("some cell styles");
        }
        part(
            "xl/theme/theme1.xml".into(),
            "theme",
            crate::package::OFFICE_2013_THEME.into(),
        );
        for (kind, target) in [
            ("styles", "styles.xml"),
            ("sharedStrings", "sharedStrings.xml"),
            ("theme", "theme/theme1.xml"),
        ] {
            let _ = write!(
                related,
                r#"<Relationship Id="{kind}" Type="{OFFICE}{kind}" Target="{target}"/>"#
            );
        }

        let mut top = format!(
            r#"<Relationship Id="rId1" Type="{OFFICE}officeDocument" Target="xl/workbook.xml"/>"#
        );
        for (name, relation, kind, data) in properties(archive) {
            let _ = write!(
                top,
                r#"<Relationship Id="{}" Type="{relation}" Target="{name}"/>"#,
                &name[9..name.len() - 4]
            );
            parts.push((name.into(), kind.into(), data.into_bytes()));
        }
        let mut types = format!(
            r#"{DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="vml" ContentType="{XML}vmlDrawing"/>"#
        );
        let mut kinds: Vec<&str> = drawings.kinds.iter().copied().collect();
        kinds.sort_unstable();
        for end in kinds {
            let _ = write!(
                types,
                r#"<Default Extension="{end}" ContentType="{}"/>"#,
                drawings::picture_type(end)
            );
        }
        for (name, kind, _) in &parts {
            let _ = write!(
                types,
                r#"<Override PartName="/{name}" ContentType="{kind}"/>"#
            );
        }
        types += "</Types>";
        let head = [
            ("[Content_Types].xml".to_owned(), types.into_bytes()),
            ("_rels/.rels".to_owned(), relationships(&top).into_bytes()),
            (
                "xl/_rels/workbook.xml.rels".to_owned(),
                relationships(&related).into_bytes(),
            ),
        ];
        let rest = parts
            .into_iter()
            .map(|(name, _, data)| (name, data))
            .chain(files);
        Ok(Converted {
            bytes: zip_parts(head.into_iter().chain(rest))?,
            lost: self.lost.0,
            damaged: Vec::new(),
            controls: 0,
        })
    }

    fn workbook(&self, sheets: &str, active: usize) -> String {
        let mut defined = String::new();
        for name in &self.names {
            // What is left of Excel's own names is no name of the user's.
            if name.name.starts_with("Excel_BuiltIn_")
                || (name.name.starts_with("_xlnm")
                    && !matches!(
                        name.name.as_str(),
                        "_xlnm.Print_Area" | "_xlnm.Print_Titles" | "_xlnm._FilterDatabase"
                    ))
            {
                continue;
            }
            let mut out = format!(r#"<definedName name="{}""#, text_value(&name.name));
            if let Some(sheet) = name.sheet {
                out += &attr("localSheetId", sheet);
            }
            out += &flag("hidden", name.hidden);
            let _ = write!(defined, "{out}>{}</definedName>", text_value(&name.formula));
        }
        if !defined.is_empty() {
            defined = format!("<definedNames>{defined}</definedNames>");
        }
        let protection = if self.protection {
            r#"<workbookProtection lockStructure="1"/>"#
        } else {
            ""
        };
        let view = if active == 0 {
            String::new()
        } else {
            attr("activeTab", active)
        };
        format!(
            "{DECLARATION}<workbook {MAIN}><workbookPr{}/>{protection}<bookViews><workbookView{view}/></bookViews><sheets>{sheets}</sheets>{defined}<calcPr{}/></workbook>",
            flag("date1904", self.from_1904),
            self.calculation
        )
    }
}

/// Whether the row or column is hidden, by hand or by a filter.
fn hidden(tag: &Tag) -> bool {
    matches!(
        tag.get("table:visibility"),
        Some("collapse" | "filter" | "hidden")
    )
}

/// What a protected sheet lets be done, added to its element. A file that
/// says nothing means what is usual.
fn allow(protection: &mut String, tag: &Tag) {
    let allowed = |name: &str| {
        ["table", "loext"]
            .iter()
            .any(|space| tag.is(&format!("{space}:{name}"), "true"))
    };
    if !tag.attrs.iter().any(|(_, value)| value == "true") {
        return;
    }
    let mut more = String::new();
    for (name, from, usual) in [
        ("selectLockedCells", "select-protected-cells", true),
        ("selectUnlockedCells", "select-unprotected-cells", true),
        ("insertColumns", "insert-columns", false),
        ("insertRows", "insert-rows", false),
        ("deleteColumns", "delete-columns", false),
        ("deleteRows", "delete-rows", false),
        ("autoFilter", "use-autofilter", false),
        ("pivotTables", "use-pivot", false),
    ] {
        // Excel writes what is not allowed.
        if allowed(from) != usual {
            more += &attr(name, u8::from(usual));
        }
    }
    protection.truncate(protection.len() - 2);
    *protection += &more;
    *protection += "/>";
}

/// The sheet an address names first.
fn sheet_of(address: &str) -> Option<String> {
    let text = address.strip_prefix('$').unwrap_or(address);
    if let Some(quoted) = text.strip_prefix('\'') {
        let mut out = String::new();
        let mut chars = quoted.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' && chars.next_if_eq(&'\'').is_none() {
                return Some(out);
            }
            out.push(c);
        }
        return None;
    }
    let first = text.split(':').next()?;
    first.rsplit_once('.').map(|(name, _)| name.to_owned())
}

/// Cells of a sheet as a name has them.
fn cells_of(sheet: &str, [r1, r2, c1, c2]: Rect) -> String {
    let cell = |row: u32, col: u32| format!("${}${}", zcel_core::column_name(col), row + 1);
    let mut out = format!("{}!{}", quote_sheet_name(sheet), cell(r1, c1));
    if (r1, c1) != (r2, c2) {
        out.push(':');
        out += &cell(r2, c2);
    }
    out
}

/// The error a cell shows: Excel's own names, or LibreOffice's numbers.
fn error(text: &str) -> &'static str {
    let text = text.trim();
    for known in [
        "#NULL!",
        "#DIV/0!",
        "#VALUE!",
        "#REF!",
        "#NAME?",
        "#NUM!",
        "#N/A",
        "#GETTING_DATA",
        "#SPILL!",
        "#CALC!",
        "#BLOCKED!",
        "#FIELD!",
        "#CONNECT!",
        "#UNKNOWN!",
        "#BUSY!",
    ] {
        if text.eq_ignore_ascii_case(known) {
            return known;
        }
    }
    match text.strip_prefix("Err:").and_then(|n| n.parse().ok()) {
        Some(503_u32) => "#NUM!",
        Some(504 | 524) => "#REF!",
        Some(508..=511 | 525) => "#NAME?",
        Some(521) => "#NULL!",
        Some(532) => "#DIV/0!",
        Some(32_767) => "#N/A",
        _ => "#VALUE!",
    }
}

/// `PT1H30M5.5S`, a part of a day.
fn duration(text: &str) -> Option<f64> {
    let text = text.trim();
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (-1., rest),
        None => (1., text),
    };
    let mut rest = text.strip_prefix('P')?;
    let mut total = 0.;
    let mut time = false;
    while !rest.is_empty() {
        if let Some(more) = rest.strip_prefix('T') {
            time = true;
            rest = more;
            continue;
        }
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
        let count = rest[..end].replace(',', ".").parse::<f64>().ok()?;
        let unit = rest[end..].chars().next()?;
        total += match (unit, time) {
            ('D', false) => count,
            ('H', true) => count / 24.,
            ('M', true) => count / 1440.,
            ('S', true) => count / 86_400.,
            _ => return None,
        };
        rest = &rest[end + unit.len_utf8()..];
    }
    let value = sign * total;
    value.is_finite().then_some(value)
}

/// `2024-02-29` or `2024-02-29T12:00:00` as Excel counts days; `None` for
/// one before it starts to.
fn day(text: &str, from_1904: bool) -> Option<f64> {
    let (date, time) = match text.trim().split_once('T') {
        Some((date, time)) => (date, Some(time)),
        None => (text.trim(), None),
    };
    let mut numbers = date.splitn(3, '-').map(|n| n.parse::<i64>().ok());
    let (year, month, day) = (numbers.next()??, numbers.next()??, numbers.next()??);
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days since 1970, by Howard Hinnant's way of counting years from
    // March.
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let serial = if from_1904 {
        days + 24_107
    } else {
        let serial = days + 25_569;
        // Excel has a 29 February 1900, so the days before it are one less.
        if serial < 61 { serial - 1 } else { serial }
    };
    if serial < 0 {
        return None;
    }
    let mut part = 0.;
    if let Some(time) = time {
        let time = time.trim_end_matches('Z');
        for (text, unit) in time.splitn(3, ':').zip([24., 1440., 86_400.]) {
            let value = text
                .parse::<f64>()
                .ok()
                .filter(|v| (0. ..61.).contains(v))?;
            part += value / unit;
        }
    }
    Some(serial as f64 + part)
}

/// The document's properties as the parts of an .xlsx package: each one's
/// name, relationship, content type and XML.
fn properties(archive: &Archive) -> Vec<(&'static str, &'static str, &'static str, String)> {
    let mut out = Vec::new();
    let Some(whole) = pulled(archive, "meta.xml", |pull| pull.all()) else {
        return out;
    };
    let Some(meta) = whole
        .child("office:document-meta")
        .and_then(|d| d.child("office:meta"))
    else {
        return out;
    };
    let text = |name: &str| {
        meta.child(name)
            .map(|n| n.text().trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    let time = |name: &str| text(name).and_then(|t| moment(&t));
    let keywords: Vec<String> = meta.all("meta:keyword").map(Node::text).collect();
    let mut core = String::new();
    for (tag, value) in [
        ("dc:title", text("dc:title")),
        ("dc:subject", text("dc:subject")),
        ("dc:creator", text("meta:initial-creator")),
        (
            "cp:keywords",
            (!keywords.is_empty()).then(|| keywords.join(", ")),
        ),
        ("dc:description", text("dc:description")),
        ("cp:lastModifiedBy", text("dc:creator")),
        ("cp:lastPrinted", time("meta:print-date")),
    ] {
        if let Some(value) = value {
            let _ = write!(core, "<{tag}>{}</{tag}>", text_value(&value));
        }
    }
    for (tag, value) in [
        ("dcterms:created", time("meta:creation-date")),
        ("dcterms:modified", time("dc:date")),
    ] {
        if let Some(value) = value {
            let _ = write!(core, r#"<{tag} xsi:type="dcterms:W3CDTF">{value}</{tag}>"#);
        }
    }
    if !core.is_empty() {
        out.push((
            "docProps/core.xml",
            "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
            "application/vnd.openxmlformats-package.core-properties+xml",
            format!(
                r#"{DECLARATION}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">{core}</cp:coreProperties>"#
            ),
        ));
    }
    let mut custom = String::new();
    let mut id = 2;
    let mut seen = HashSet::new();
    for node in meta.all("meta:user-defined") {
        // Excel's number, which LibreOffice takes for one of the user's.
        let Some(name) = node.get("meta:name").filter(|n| *n != "AppVersion") else {
            continue;
        };
        let value = node.text();
        if value.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        let value = match node.get("meta:value-type") {
            Some("float") => value
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| format!("<vt:r8>{}</vt:r8>", number(v))),
            Some("boolean") => Some(format!("<vt:bool>{}</vt:bool>", value == "true")),
            Some("date") => moment(&value).map(|t| format!("<vt:filetime>{t}</vt:filetime>")),
            _ => None,
        }
        .unwrap_or_else(|| format!("<vt:lpwstr>{}</vt:lpwstr>", text_value(&value)));
        let _ = write!(
            custom,
            r#"<property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="{id}" name="{}">{value}</property>"#,
            text_value(name)
        );
        id += 1;
    }
    if !custom.is_empty() {
        out.push((
            "docProps/custom.xml",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
            "application/vnd.openxmlformats-officedocument.custom-properties+xml",
            format!(
                r#"{DECLARATION}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">{custom}</Properties>"#
            ),
        ));
    }
    out
}

/// A time as an .xlsx file has it, without parts of a second; `None` for
/// what is none.
fn moment(text: &str) -> Option<String> {
    let mut time: String = text.trim().chars().take(19).collect();
    if time.len() == 10 {
        time += "T00:00:00";
    }
    let good = time.len() == 19
        && time.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            _ => b.is_ascii_digit(),
        });
    good.then(|| time + "Z")
}

fn relationships(list: &str) -> String {
    format!(
        r#"{DECLARATION}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of `inside`, in a file whose styles are `styles` and that
    /// has `before` ahead of its sheets, read by `reader`.
    fn read(mut reader: Converter, styles: &str, before: &str, inside: &str) -> Converter {
        let xml = format!(
            "<office:document-content><office:automatic-styles>{styles}</office:automatic-styles><office:body><office:spreadsheet>{before}<table:table table:name=\"A\">{inside}</table:table></office:spreadsheet></office:body></office:document-content>"
        );
        reader.content(&mut Pull::new(xml.as_bytes()));
        reader
    }

    const TEXT: &str =
        r#"<table:table-cell office:value-type="string"><text:p>x</text:p></table:table-cell>"#;

    /// What cells repeat is counted, and not what they are asked: with no
    /// room left for more repeats a file's own cells keep all they have.
    #[test]
    fn only_what_repeats_takes_room() {
        let styles = r#"<style:style style:name="c" style:family="table-cell"><style:map style:condition="cell-content()=1" style:apply-style-name="d"/></style:style>"#;
        let cell = r#"<table:table-cell table:style-name="c" table:content-validation-name="v" office:value-type="float" office:value="1"/>"#;
        let empty = r#"<table:table-cell table:number-columns-repeated="16383"/>"#;
        let columns = r#"<table:table-column table:default-cell-style-name="c"/><table:table-column table:number-columns-repeated="16383"/>"#;
        let row = format!("<table:table-row>{cell}{empty}</table:table-row>");
        let full = Converter {
            repeated: MAX_REPEATED,
            ..Converter::default()
        };
        let read = read(full, styles, "", &(columns.to_owned() + &row.repeat(3)));
        assert!(read.lost.0.is_empty(), "{:?}", read.lost.0);
        assert_eq!(read.repeated, MAX_REPEATED);
        let sheet = &read.sheets[0];
        assert_eq!(sheet.validations.list, [("v".into(), vec![[0, 2, 0, 0]])]);
        assert_eq!(sheet.conditional.list, [("c".into(), vec![[0, 2, 0, 0]])]);
        assert_eq!(sheet.cells.matches("<c ").count(), 3);
    }

    /// A cell repeated over columns that each look another way is written
    /// once for each, which counts.
    #[test]
    fn a_cell_over_many_looks_takes_room_for_each() {
        let styles: String = (0..2)
            .map(|n| format!(r#"<style:style style:name="s{n}" style:family="table-cell"><style:text-properties fo:font-weight="{}00"/></style:style>"#, 4 + 3 * n))
            .collect();
        let columns: String = (0..100)
            .map(|n| {
                format!(
                    r#"<table:table-column table:default-cell-style-name="s{}"/>"#,
                    n % 2
                )
            })
            .collect();
        let row = r#"<table:table-row><table:table-cell table:number-columns-repeated="100" office:value-type="float" office:value="1"/></table:table-row>"#;
        let read = read(Converter::default(), &styles, "", &(columns + row));
        let sheet = &read.sheets[0];
        assert_eq!(sheet.cells.matches("<c ").count(), 100);
        let first = sheet.cells.find("</c>").unwrap() + 4;
        assert_eq!(read.repeated, sheet.cells.len() - first);
    }

    /// Rows of one element over columns that differ are not gone through
    /// without end.
    #[test]
    fn rows_times_columns_are_looked_at_only_so_often() {
        let columns = r#"<table:table-column/>"#.repeat(1000);
        let row = r#"<table:table-row><table:table-cell table:number-columns-repeated="1000"/></table:table-row>"#;
        let almost = Converter {
            steps: MAX_STEPS - 1500,
            ..Converter::default()
        };
        let read = read(almost, "", "", &(columns + &row.repeat(3)));
        assert_eq!(read.sheets[0].next_row, 3);
        assert!(!read.lost.0.is_empty());
    }

    /// Any number of tables can start in one row of a sheet: it is read
    /// once, and the names of their columns only so often.
    #[test]
    fn the_first_row_of_many_tables_is_read_once() {
        let ranges: String = (0..3)
            .map(|n| format!(r#"<table:database-range table:name="table_{n}" table:target-range-address="A.A1:A.A3" table:display-filter-buttons="true"/>"#))
            .collect();
        let before = format!("<table:database-ranges>{ranges}</table:database-ranges>");
        let inside = format!("<table:table-row>{TEXT}</table:table-row>").repeat(3);
        let mut read = read(Converter::default(), "", &before, &inside);
        let text = read.strings.first().unwrap().len();
        read.heads = MAX_HEADS - 2 * (text + 32);
        read.filters();
        assert_eq!(read.tables.len(), 2, "there was room for two");
        let named = read.names.iter().filter(|n| n.name == "table_2").count();
        assert_eq!(named, 1);
        assert_eq!(read.head.unwrap().0, (0, 0));
    }

    /// Validations are kept until the file is read: a file has room for so
    /// many, however many lists they are in.
    #[test]
    fn a_rule_of_many_sheets_is_written_only_so_often() {
        let before = r#"<table:content-validations><table:content-validation table:name="v" table:condition="of:cell-content()=1"/></table:content-validations>"#;
        let cell = r#"<table:table-row><table:table-cell table:content-validation-name="v"/></table:table-row>"#;
        let full = Converter {
            rules: MAX_RULES,
            ..Converter::default()
        };
        for (reader, written) in [
            (Converter::default(), 1),
            (full, 1),
            (
                Converter {
                    rules: MAX_RULES + 1,
                    ..Converter::default()
                },
                0,
            ),
        ] {
            let mut read = read(reader, "", before, cell);
            let mut sheet = read.sheets.remove(0);
            read.rules(&mut sheet);
            assert_eq!(sheet.xml.validations.len(), written);
        }
    }
}
