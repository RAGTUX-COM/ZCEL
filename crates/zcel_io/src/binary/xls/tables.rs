//! Tables: Excel 97 has none, and Excel 2003 and 2007 describe them in
//! records after the sheet's others ([MS-XLS] 2.4.114, 2.4.115, 2.4.157),
//! over cells that are plain ones without them. They are read into the
//! parts an .xlsx file has. Formulas name the cells of a table and not it,
//! and that a column is calculated is all that is said of its formula: the
//! first cell under its title has it.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

use zcel_core::formula::shift_references_wrapping;

use super::super::filters::Filter;
use super::super::model::{DECLARATION, MAIN, attr, flag, text_value};
use super::super::reader::Bytes;
use super::super::xlsb::sorts::Sorting;
use super::super::xlsb::{Range, range_of};
use super::{Converter, FilterColumn, Wide, builtin_style, put_filter, read_range, text};

/// What is said of tables that cannot be read.
pub(super) const LOST: &str = "some tables, whose cells are plain ones now,";
/// Those of these kinds say more of where they come from than is read.
const LINKED: &str = "tables of SharePoint and of XML maps, whose cells are plain ones now,";
/// The most tables a sheet's are read of; each is compared with the others.
const MOST_TABLES: usize = 8192;
/// The rows of a column that are looked at for its formula.
const MOST_LOOKED_AT: u32 = 100;

/// The functions of a total row, by their numbers.
pub(super) const FUNCTIONS: [&str; 10] = [
    "none",
    "average",
    "count",
    "countNums",
    "max",
    "min",
    "sum",
    "stdDev",
    "var",
    "custom",
];
/// The options of a table's style, by their bits.
pub(super) const OPTIONS: [&str; 4] = [
    "showFirstColumn",
    "showLastColumn",
    "showRowStripes",
    "showColumnStripes",
];

/// A cell's formula as XML has it, and whether it is an array's.
pub(super) type Found = (String, bool);

/// The formula in the XML of a cell.
pub(super) fn formula_in(cell: &str) -> Option<Found> {
    let (_, rest) = cell.split_once("<f")?;
    let (tag, rest) = rest.split_once('>')?;
    let (text, _) = rest.split_once("</f>")?;
    let array = tag.contains(r#" t="array""#);
    // A data table's is no formula.
    (array || !tag.contains(" t=")).then(|| (text.to_owned(), array))
}

/// A table's records, as they come.
#[derive(Default)]
pub(super) struct Records {
    data: Vec<u8>,
    /// What newer records say of it, by the kind of thing they say.
    more: BTreeMap<u16, Vec<u8>>,
    /// What its columns are filtered by, where newer records say it.
    pub filters: BTreeMap<u16, FilterColumn>,
    pub sorting: Option<Sorting>,
}

impl Records {
    pub(super) fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            ..Self::default()
        }
    }

    /// Adds what a further record has of the table itself.
    pub(super) fn go_on(&mut self, data: &[u8]) {
        self.data.extend(data);
    }

    /// Its number, by which other records name it.
    pub(super) fn id(&self) -> Option<u32> {
        let mut r = Bytes(&self.data);
        cells(&mut r)?;
        r.u32()?;
        r.u32()
    }

    /// Adds a record that says more of the last table.
    pub(super) fn more(&mut self, r: &mut Bytes) -> Option<()> {
        r.take(12)?;
        let kind = r.u16()?;
        if r.u32() == self.id() {
            self.more.entry(kind).or_insert_with(|| r.0.to_vec());
        }
        Some(())
    }
}

/// The cells of a table, before what is said of it.
fn cells(r: &mut Bytes) -> Option<Range> {
    r.take(12)?;
    // Which feature of a sheet it is: a table.
    if r.u16()? != 5 {
        return None;
    }
    r.take(5)?;
    let count = r.u16()?;
    r.take(6)?;
    let cells = read_range(r)?;
    r.take(8 * usize::from(count.checked_sub(1)?))?;
    Some(cells)
}

/// The start of the sort of the last of `tables`; `None` for one of
/// something else.
pub(super) fn sorting(r: &mut Bytes, tables: &[Records]) -> Option<Sorting> {
    r.take(12)?;
    let flags = r.u16()?;
    let mut cells = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
    r.u32()?;
    let id = r.u32()?;
    let table = tables.last()?;
    if flags >> 3 & 7 != 1 || table.id() != Some(id) {
        return None;
    }
    let mut start = Bytes(&table.data);
    let first = self::cells(&mut start)?[0];
    start.take(8)?;
    // The titles are among the cells here, and not in .xlsx.
    if start.u32()? == 1 && first == cells[0] && cells[0] < cells[1] {
        cells[0] += 1;
    }
    let mut wide = Wide::default().u16(flags & 7);
    for n in cells {
        wide = wide.u32(n);
    }
    Sorting::new(&mut wide.bytes())
}

/// Adds a key to a sort. The looks it may go by have the places `looks`.
pub(super) fn sort_by(sorting: &mut Sorting, r: &mut Bytes, looks: &[Option<u32>]) {
    let key = (|| {
        r.take(12)?;
        let flags = r.u16()? & 0x1F;
        let cells = r.take(16)?;
        let (mut first, second) = (r.u32()?, r.u32()?);
        if matches!(flags >> 1, 1 | 2) {
            first = looks.get(first as usize).copied().flatten()?;
        }
        let list = match r.u32()? {
            0 => None,
            count => Some(r.chars(count as usize)?),
        };
        let mut wide = Wide::default().u16(flags);
        wide.0.extend(cells);
        Some(wide.u32(first).u32(second).text_or_none(list.as_deref()))
    })();
    match key {
        Some(key) => sorting.key(&mut key.bytes(), false),
        None => sorting.broken = true,
    }
}

/// The tables read so far of the workbook.
#[derive(Default)]
pub(super) struct Tables {
    /// Their parts, in order.
    pub parts: Vec<String>,
    names: HashSet<String>,
    numbers: HashSet<u32>,
    next: u32,
}

impl Tables {
    /// A number no table has, `asked` if it is one.
    fn number(&mut self, asked: u32) -> u32 {
        if (1..=0x7FFF_FFFF).contains(&asked) && self.numbers.insert(asked) {
            return asked;
        }
        loop {
            self.next += 1;
            if self.numbers.insert(self.next) {
                return self.next;
            }
        }
    }
}

/// A column while it is read.
struct Column {
    /// Its attributes, and the formulas in it.
    tag: String,
    inner: String,
    calculated: bool,
}

/// The parts of the sheet's tables, among those of `book`: their numbers
/// from 1 on. `formula` gives the formula of a cell.
pub(super) fn read(
    list: Vec<Records>,
    book: &mut Converter,
    formula: &dyn Fn((u32, u32)) -> Option<Found>,
) -> Vec<usize> {
    let mut kept: Vec<Range> = Vec::new();
    let mut out = Vec::new();
    for records in list {
        let mut r = Bytes(&records.data);
        let place = cells(&mut r);
        let apart = |a: &Range, b: &Range| a[1] < b[0] || b[1] < a[0] || a[3] < b[2] || b[3] < a[2];
        let place = place.filter(|c| kept.len() < MOST_TABLES && kept.iter().all(|k| apart(k, c)));
        let part = place.and_then(|place| {
            let part = table(
                place,
                r,
                records.more,
                records.filters,
                records.sorting,
                book,
                formula,
            )?;
            kept.push(place);
            Some(part)
        });
        match part {
            Some(part) => {
                book.tables.parts.push(part);
                out.push(book.tables.parts.len());
            }
            None if !book.lost.contains(&LINKED) => book.lose(LOST),
            None => {}
        }
    }
    out
}

/// A look of `size` bytes, in the workbook's list; `None` for bytes that
/// are cut off.
fn look(book: &mut Converter, r: &mut Bytes, size: u32) -> Option<Option<u32>> {
    let mut data = Bytes(r.take(size as usize)?);
    if size == 0 {
        return Some(None);
    }
    let Some(xml) = book.read_look_and_more(&mut data) else {
        return Some(None);
    };
    book.out.conditional.push(xml);
    Some(Some(book.out.conditional.len() as u32 - 1))
}

/// The name of the style of cells `place` in the workbook's list.
fn style_name(book: &Converter, place: u32) -> Option<String> {
    let style = book.styles.get(place as usize)?;
    if style.name.is_empty() {
        return style.builtin.map(|(id, level)| builtin_style(id, level));
    }
    Some(style.name.clone())
}

fn table(
    place: Range,
    mut r: Bytes,
    more: BTreeMap<u16, Vec<u8>>,
    mut filters: BTreeMap<u16, FilterColumn>,
    sorting: Option<Sorting>,
    book: &mut Converter,
    formula: &dyn Fn((u32, u32)) -> Option<Found>,
) -> Option<String> {
    let r = &mut r;
    let source = r.u32()?;
    let id = r.u32()?;
    let (headers, totals) = (r.u32()?, r.u32()?);
    r.u32()?;
    let fixed = r.u32()?;
    r.u32()?;
    let flags = r.u32()?;
    // What is kept of its source, and what more later versions have.
    r.take((fixed as usize).checked_sub(32)?)?;
    let name = text(r)?;
    let count = u32::from(r.u16()?);
    if matches!(source, 1 | 2) {
        book.lose(LINKED);
        return None;
    }
    let [r1, r2, c1, c2] = place;
    if headers > 1 || totals > 1 || r1 > r2 || c1 > c2 || c2 > 255 || count != c2 - c1 + 1 {
        return None;
    }
    // A row of its own under the title and above the total.
    let data = [r1 + headers, r2.checked_sub(totals)?];
    if data[0] > data[1] || name.is_empty() {
        return None;
    }
    if flags >> 14 & 1 != 0 {
        text(r)?;
    }
    if flags >> 20 & 1 != 0 {
        text(r)?;
    }
    let filtered = flags & 2 != 0 && headers == 1;

    let mut columns: Vec<Column> = Vec::new();
    let mut titles = HashSet::new();
    let mut numbers = HashSet::new();
    for at in 0..count {
        let id = r.u32()?;
        r.take(8)?;
        let function = r.u32()?;
        let (total_size, total_style) = (r.u32()?, r.u32()?);
        let bits = r.u32()?;
        let (data_size, data_style) = (r.u32()?, r.u32()?);
        text(r)?;
        let title = text(r)?;
        if title.is_empty() || !titles.insert(title.to_lowercase()) || !numbers.insert(id) {
            return None;
        }
        let total = look(book, r, total_size)?;
        let data = look(book, r, data_size)?;
        if flags & 2 != 0 {
            let size = r.u32()? as usize;
            r.u16()?;
            let mut filter = Bytes(r.take(size)?);
            let hidden = bits & 2 != 0;
            // What a newer record says goes for more.
            match filters.get_mut(&(at as u16)) {
                Some(column) => column.hidden |= hidden,
                None => {
                    let read = FilterColumn::read(&mut filter);
                    let mut column = read.map(|(_, column)| column).unwrap_or_default();
                    column.hidden = hidden;
                    if hidden || !column.records.is_empty() {
                        filters.insert(at as u16, column);
                    }
                }
            }
        }
        // The first has a place in an XML map, the second a formula of a
        // SharePoint list, which these tables do not have.
        if bits & 0b1100 != 0 {
            return None;
        }
        let mut total_formula = None;
        if bits & 0x80 != 0 {
            let size = usize::from(r.u16()?);
            let tokens = r.take(size)?;
            total_formula = book.formula(tokens, &[], (r2, c1 + at));
        }
        let label = if bits & 0x400 != 0 {
            Some(text(r)?)
        } else {
            None
        };
        if source == 3 {
            r.u32()?;
        }
        let (mut header, mut header_style) = (None, None);
        if headers == 0 {
            let size = r.u32()?;
            header = look(book, r, size)?;
            if bits & 0x200 != 0 {
                header_style = Some(text(r)?);
            }
        }

        let mut tag = attr("id", id);
        let title = text_value(&title).replace('\n', "_x000a_");
        let _ = write!(tag, r#" name="{title}""#);
        let function = FUNCTIONS.get(function as usize).filter(|f| **f != "none");
        if let Some(function) = function {
            tag += &attr("totalsRowFunction", function);
        }
        if let Some(label) = label {
            let _ = write!(tag, r#" totalsRowLabel="{}""#, text_value(&label));
        }
        for (name, look) in [
            ("headerRowDxfId", header),
            ("dataDxfId", data),
            ("totalsRowDxfId", total),
        ] {
            if let Some(look) = look {
                tag += &attr(name, look);
            }
        }
        for (name, style) in [
            ("headerRowCellStyle", header_style),
            ("dataCellStyle", style_name(book, data_style)),
            ("totalsRowCellStyle", style_name(book, total_style)),
        ] {
            if let Some(style) = style {
                let _ = write!(tag, r#" {name}="{}""#, text_value(&style));
            }
        }
        let mut inner = String::new();
        if function == Some(&"custom") {
            let found = total_formula.map(|text| (text_value(&text), false));
            if let Some(found) = found.or_else(|| formula((r2, c1 + at))) {
                inner = element("totalsRowFormula", &found);
            }
        }
        columns.push(Column {
            tag,
            inner,
            calculated: bits & 0x800 != 0,
        });
    }
    if !book.tables.names.insert(name.to_lowercase()) {
        return None;
    }

    let id = book.tables.number(id);
    let mut display = name.clone();
    let mut comment = String::new();
    if let Some(data) = more.get(&2) {
        let mut r = Bytes(data);
        display = text(&mut r).filter(|t| !t.is_empty()).unwrap_or(display);
        comment = text(&mut r).unwrap_or_default();
    }
    let mut out = format!(
        r#"<table {MAIN}{} name="{}" displayName="{}""#,
        attr("id", id),
        text_value(&name),
        text_value(&display)
    );
    if !comment.is_empty() {
        out += &attr("comment", comment);
    }
    out += &attr("ref", range_of(place));
    if headers == 0 {
        out += &attr("headerRowCount", 0);
    }
    if totals != 0 {
        out += &attr("totalsRowCount", 1);
    } else {
        // Whether a total row was ever shown.
        out += &attr("totalsRowShown", flags >> 6 & 1);
    }
    if let Some(data) = more.get(&0) {
        out += &block(book, &mut Bytes(data)).unwrap_or_default();
    }
    out.push('>');
    if filtered {
        let range = range_of([r1, data[1], c1, c2]);
        let mut filter = Filter::new(range);
        filters.retain(|column, _| u32::from(*column) < count);
        put_filter(&mut filter, filters);
        out += &filter.xml();
    }
    if let Some(sorting) = sorting {
        if sorting.broken {
            book.lose(super::super::xlsb::SORTING);
        } else {
            out += &sorting.xml();
        }
    }
    let _ = write!(out, r#"<tableColumns count="{count}">"#);
    for (at, mut column) in (c1..).zip(columns) {
        if column.calculated {
            let rows = data[0]..=data[1].min(data[0] + MOST_LOOKED_AT);
            let found = rows
                .into_iter()
                .find_map(|row| Some((row, formula((row, at))?)));
            if let Some((row, found)) = found {
                let up = i64::from(data[0]) - i64::from(row);
                let found = match found {
                    (text, false) if up != 0 => {
                        let text = quick_xml::escape::unescape(&text).unwrap_or_default();
                        let text = shift_references_wrapping(&text, up, 0);
                        (text_value(&text), false)
                    }
                    found => found,
                };
                column
                    .inner
                    .insert_str(0, &element("calculatedColumnFormula", &found));
            }
        }
        let _ = write!(
            out,
            "<tableColumn{}>{}</tableColumn>",
            column.tag, column.inner
        );
    }
    out += "</tableColumns>";
    if let Some(data) = more.get(&1) {
        let mut r = Bytes(data);
        let flags = r.u16()?;
        out += "<tableStyleInfo";
        if let Some(name) = text(&mut r).filter(|t| !t.is_empty()) {
            out += &attr("name", name);
        }
        for (bit, name) in OPTIONS.into_iter().enumerate() {
            out += &attr(name, flags >> bit & 1);
        }
        out += "/>";
    }
    Some(format!("{DECLARATION}{out}</table>"))
}

/// A formula of a column in the element `tag`.
fn element(tag: &str, (text, array): &Found) -> String {
    let array = flag("array", *array);
    format!("<{tag}{array}>{text}</{tag}>")
}

/// The looks and styles the parts of a table have as a whole, as its
/// attributes.
fn block(book: &mut Converter, r: &mut Bytes) -> Option<String> {
    let mut sizes = [0; 6];
    let mut styled = [false; 3];
    for i in 0..3 {
        sizes[i] = r.u32()?;
        styled[i] = r.u32()? != u32::MAX;
    }
    for size in &mut sizes[3..] {
        *size = r.u32()?;
    }
    let mut out = String::new();
    for (name, size) in [
        "headerRowDxfId",
        "dataDxfId",
        "totalsRowDxfId",
        "tableBorderDxfId",
        "headerRowBorderDxfId",
        "totalsRowBorderDxfId",
    ]
    .into_iter()
    .zip(sizes)
    {
        if let Some(look) = look(book, r, size)? {
            out += &attr(name, look);
        }
    }
    for (name, styled) in ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"]
        .into_iter()
        .zip(styled)
    {
        if styled {
            out += &attr(name, text(r)?);
        }
    }
    Some(out)
}
