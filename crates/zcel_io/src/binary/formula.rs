//! Formulas of the binary formats as the text an xlsx file has for them.
//!
//! Both formats store a formula as tokens in reverse Polish order
//! ([MS-XLS] 2.5.198, [MS-XLSB] 2.5.97), with parentheses and spaces as
//! tokens of their own, so the text comes back as it was typed. The
//! tokens are the same; .xlsb has wider rows, columns and counts.

use std::cell::Cell as Shared;
use std::collections::HashMap;
use zcel_core::column_name;
use zcel_core::formula::quote_sheet_name;

use super::functions::function;
use super::model::text_value;
use super::reader::Bytes;

/// A table as a formula names it.
#[derive(Debug, Clone, Default)]
pub(super) struct TableNames {
    pub name: String,
    pub columns: Vec<String>,
}

/// What the tokens of a workbook's formulas refer to by number.
#[derive(Debug, Default)]
pub(super) struct Refs {
    /// The tokens are .xlsb's.
    pub wide: bool,
    /// The sheets references go to.
    pub sheets: Vec<SheetRef>,
    /// The defined names, the first being number 1, and what is written
    /// before those of a sheet from elsewhere.
    pub names: Vec<(String, String)>,
    /// The names other books define, by the book's number and their own,
    /// both from 1.
    pub others: HashMap<(usize, u32), String>,
    /// The tables, by their ids.
    pub tables: HashMap<u32, TableNames>,
    /// The fields and items the formula of a PivotTable at hand names, by
    /// their number in it.
    pub pivot: Vec<String>,
    /// How many bytes of tokens and of text there is still room for, when
    /// that is counted.
    pub room: Shared<Option<usize>>,
}

impl Refs {
    /// Room for the formulas of a file of `size` bytes, compressed or not.
    /// Every cell of a shared formula has its whole text, and every use of
    /// a name the whole name, so that a small file could ask for any
    /// amount; formulas past the end of the room are left out, and said to
    /// be. The room is many times what files have been seen to use.
    pub(super) fn room_for(size: usize) -> Shared<Option<usize>> {
        const LEAST: usize = 64 << 20;
        const MOST: usize = 512 << 20;
        Shared::new(Some(size.saturating_mul(64).clamp(LEAST, MOST)))
    }

    /// Takes `size` bytes of the room; `None` when there is not that much.
    pub(super) fn use_room(&self, size: usize) -> Option<()> {
        if let Some(room) = self.room.get() {
            let left = room.checked_sub(size);
            self.room.set(Some(left.unwrap_or(0)));
            left?;
        }
        Some(())
    }
}

/// Where a reference to a sheet, or to a run of sheets, goes.
#[derive(Debug, Clone, Default)]
pub(super) struct SheetRef {
    /// The other book it is in, by its number from 1.
    pub book: Option<usize>,
    /// What is written before the reference, with its `!`; empty for a
    /// name of the whole book, `None` when the sheet is gone.
    pub prefix: Option<String>,
}

impl SheetRef {
    /// The sheets `first` to `last` of a book with the sheets `names`, as
    /// both formats count them: -1 is a sheet that is gone, and -2 is the
    /// book itself.
    pub(super) fn new(book: Option<usize>, names: &[String], first: i32, last: i32) -> Self {
        let number = book.map(|n| format!("[{n}]")).unwrap_or_default();
        if first == -2 {
            return Self {
                prefix: Some(book.map(|_| number + "!").unwrap_or_default()),
                book,
            };
        }
        let name = |index: i32| {
            names
                .get(usize::try_from(index).ok()?)
                .filter(|n| n.len() <= MAX_SHEET_NAME)
        };
        let prefix = match (name(first), name(last)) {
            (Some(a), Some(b)) => {
                let run = if first == last {
                    a.clone()
                } else {
                    format!("{a}:{b}")
                };
                Some(if is_plain(a) && is_plain(b) {
                    format!("{number}{run}!")
                } else {
                    format!("'{number}{}'!", run.replace('\'', "''"))
                })
            }
            _ => None,
        };
        Self { book, prefix }
    }
}

/// Most bytes of tokens a formula has, a little more than Excel's own
/// limit, and most bytes of text it may come to: Excel's 8,192 characters
/// with room to spare. A file can ask for any amount of either.
const MAX_TOKENS: usize = 1 << 14;
const MAX_TEXT: usize = 1 << 16;
/// Most bytes in the name of a table or a column, which Excel
/// keeps to 255 characters.
const MAX_NAME: usize = 1 << 10;
/// Most bytes in a sheet's name in a reference: Excel's 31 characters are
/// no more than 93.
const MAX_SHEET_NAME: usize = 255;

/// The text of a formula in pieces, each saying which one follows it, so
/// that putting text round an operand does not copy what is in it: tokens
/// can nest a value in thousands of parentheses.
#[derive(Default)]
struct Pieces {
    pieces: Vec<(String, Option<usize>)>,
    len: usize,
}

/// A run of pieces, by its first and its last.
type Part = (usize, usize);

impl Pieces {
    /// A piece of `texts` one after another; `None` when the formula grows
    /// too long.
    fn add(&mut self, texts: &[&str]) -> Option<Part> {
        self.len = texts
            .iter()
            .fold(self.len, |n, t| n.saturating_add(t.len()));
        if self.len > MAX_TEXT {
            return None;
        }
        self.pieces.push((texts.concat(), None));
        let at = self.pieces.len() - 1;
        Some((at, at))
    }

    /// `parts` one after another.
    fn join(&mut self, parts: &[Part]) -> Option<Part> {
        for pair in parts.windows(2) {
            self.pieces[pair[0].1].1 = Some(pair[1].0);
        }
        Some((parts.first()?.0, parts.last()?.1))
    }

    fn text(&self, part: Part) -> String {
        let mut out = String::with_capacity(self.len);
        let mut at = Some(part.0);
        while let Some((text, next)) = at.and_then(|at| self.pieces.get(at)) {
            out += text;
            at = *next;
        }
        out
    }
}

/// What a formula's tokens are.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Formula {
    Text(String),
    /// The formula is held by the cell at this row and column: a shared
    /// or an array formula's first cell.
    At(u32, u32),
    /// The cell is a result of the data table that starts there.
    DataTable(u32, u32),
}

/// Decodes the tokens `rgce`, whose arrays are in `extra`, in the formula
/// of the cell at `at`, which shared formulas count from. `None` for a
/// formula that says something zcel cannot write.
pub(super) fn decode(refs: &Refs, rgce: &[u8], extra: &[u8], at: (u32, u32)) -> Option<Formula> {
    if rgce.len() > MAX_TOKENS {
        return None;
    }
    refs.use_room(rgce.len())?;
    let mut r = Bytes(rgce);
    let mut extra = Bytes(extra);
    let mut pieces = Pieces::default();
    let mut stack: Vec<Part> = Vec::new();
    // Spaces and line breaks before the next token, and before the next
    // parenthesis opened and closed.
    let (mut before, mut opening, mut closing) = (String::new(), String::new(), String::new());
    while !r.0.is_empty() {
        let token = r.u8()?;
        // The high bits say what kind of value is wanted, which the text
        // does not.
        let kind = if token >= 0x40 {
            token & 0x1F | 0x20
        } else {
            token
        };
        let text = match kind {
            0x01 => {
                let row = if refs.wide {
                    r.u32()?
                } else {
                    u32::from(r.u16()?)
                };
                let col = if refs.wide {
                    extra.u32()?
                } else {
                    u32::from(r.u16()?)
                };
                return (stack.is_empty() && r.0.is_empty()).then_some(Formula::At(row, col));
            }
            0x02 => {
                let (row, col) = if refs.wide {
                    (r.u32()?, r.u32()?)
                } else {
                    (u32::from(r.u16()?), u32::from(r.u16()?))
                };
                return Some(Formula::DataTable(row, col));
            }
            0x03..=0x11 => {
                const OPERATORS: [&str; 15] = [
                    "+", "-", "*", "/", "^", "&", "<", "<=", "=", ">=", ">", "<>", " ", ",", ":",
                ];
                let right = stack.pop()?;
                let left = stack.pop()?;
                let operator = OPERATORS[usize::from(kind) - 3];
                let operator = pieces.add(&[&std::mem::take(&mut before), operator])?;
                pieces.join(&[left, operator, right])?
            }
            0x12 | 0x13 => {
                let sign = if kind == 0x12 { "+" } else { "-" };
                let value = stack.pop()?;
                let sign = pieces.add(&[&std::mem::take(&mut before), sign])?;
                pieces.join(&[sign, value])?
            }
            0x14 => {
                let value = stack.pop()?;
                let sign = pieces.add(&[&std::mem::take(&mut before), "%"])?;
                pieces.join(&[value, sign])?
            }
            0x15 => {
                let value = stack.pop()?;
                let open = pieces.add(&[
                    &std::mem::take(&mut before),
                    &std::mem::take(&mut opening),
                    "(",
                ])?;
                let close = pieces.add(&[&std::mem::take(&mut closing), ")"])?;
                pieces.join(&[open, value, close])?
            }
            // An argument left out.
            0x16 => pieces.add(&[&std::mem::take(&mut before)])?,
            0x17 => {
                let text = if refs.wide {
                    let len = r.u16()?;
                    r.utf16(usize::from(len))?
                } else {
                    let len = r.u8()?;
                    r.chars(usize::from(len))?
                };
                let text = text.replace('"', "\"\"");
                pieces.add(&[&std::mem::take(&mut before), "\"", &text, "\""])?
            }
            0x18 => match r.u8()? {
                0x19 if refs.wide => {
                    let table = table_reference(refs, r.take(12)?)?;
                    pieces.add(&[&std::mem::take(&mut before), &table])?
                }
                0x1D if refs.wide => {
                    let name = refs.pivot.get(r.u32()? as usize)?;
                    pieces.add(&[&std::mem::take(&mut before), name])?
                }
                _ => return None,
            },
            0x19 => {
                let what = r.u8()?;
                let value = r.u16()?;
                match what {
                    0x04 => {
                        // Where each choice starts, counted from one less.
                        r.take(2 * (usize::from(value) + 1))?;
                        continue;
                    }
                    0x10 => {
                        let value = stack.pop()?;
                        let open = pieces.add(&[&std::mem::take(&mut before), "SUM("])?;
                        let close = pieces.add(&[&std::mem::take(&mut closing), ")"])?;
                        pieces.join(&[open, value, close])?
                    }
                    0x40 | 0x41 => {
                        let [kind, count] = value.to_le_bytes();
                        let (place, c) = match kind {
                            0 => (&mut before, " "),
                            1 => (&mut before, "\n"),
                            2 => (&mut opening, " "),
                            3 => (&mut opening, "\n"),
                            4 => (&mut closing, " "),
                            5 => (&mut closing, "\n"),
                            // Before the formula's `=` or after it all.
                            _ => continue,
                        };
                        place.push_str(&c.repeat(usize::from(count)));
                        continue;
                    }
                    // Jumps, and the mark of a volatile formula.
                    _ => continue,
                }
            }
            0x1C => pieces.add(&[&std::mem::take(&mut before), error_name(r.u8()?)?])?,
            0x1D => {
                let value = r.u8()?;
                let value = if value == 0 { "FALSE" } else { "TRUE" };
                pieces.add(&[&std::mem::take(&mut before), value])?
            }
            0x1E => pieces.add(&[&std::mem::take(&mut before), &r.u16()?.to_string()])?,
            0x1F => pieces.add(&[&std::mem::take(&mut before), &number(r.f64()?)])?,
            0x20 => {
                r.take(if refs.wide { 14 } else { 7 })?;
                let array = array(refs, &mut extra)?;
                pieces.add(&[&std::mem::take(&mut before), &array])?
            }
            0x21 | 0x22 => {
                let (index, count) = if kind == 0x22 {
                    let count = r.u8()? & 0x7F;
                    (r.u16()?, Some(usize::from(count)))
                } else {
                    (r.u16()?, None)
                };
                let (name, fixed) = function(index)?;
                let count = count.unwrap_or(fixed);
                let mut args = stack.split_off(stack.len().checked_sub(count)?);
                // An add-in's function, or one newer than the format: its
                // name is the first argument.
                let mut parts = vec![pieces.add(&[&std::mem::take(&mut before)])?];
                if index == 255 {
                    parts.push((!args.is_empty()).then(|| args.remove(0))?);
                } else {
                    parts.push(pieces.add(&[name])?);
                }
                parts.push(pieces.add(&["("])?);
                for (i, arg) in args.into_iter().enumerate() {
                    if i > 0 {
                        parts.push(pieces.add(&[","])?);
                    }
                    parts.push(arg);
                }
                parts.push(pieces.add(&[&std::mem::take(&mut closing), ")"])?);
                pieces.join(&parts)?
            }
            0x23 => {
                let index = r.u32()? as usize;
                let (name, _) = refs.names.get(index.checked_sub(1)?)?;
                pieces.add(&[&std::mem::take(&mut before), name])?
            }
            0x24 | 0x2C => {
                let cell = Cell::read(refs, &mut r)?;
                let cell = if kind == 0x2C {
                    cell.from(refs, at)
                } else {
                    cell
                };
                pieces.add(&[&std::mem::take(&mut before), &cell.text()])?
            }
            0x25 | 0x2D => {
                let area = Cell::read_area(refs, &mut r)?;
                let [a, b] = if kind == 0x2D {
                    area.map(|c| c.from(refs, at))
                } else {
                    area
                };
                pieces.add(&[&std::mem::take(&mut before), &area_text(refs, &a, &b)])?
            }
            // What the area computes to, kept beside it: the area's own
            // tokens follow.
            0x26 => {
                r.take(6)?;
                let count = if refs.wide {
                    (extra.u32()? as usize).checked_mul(16)?
                } else {
                    usize::from(extra.u16()?) * 8
                };
                extra.take(count)?;
                continue;
            }
            0x27 | 0x28 => {
                r.take(6)?;
                continue;
            }
            0x29 => {
                r.take(2)?;
                continue;
            }
            0x2A | 0x2B => {
                r.take(match (kind == 0x2B, refs.wide) {
                    (false, false) => 4,
                    (false, true) => 6,
                    (true, false) => 8,
                    (true, true) => 12,
                })?;
                pieces.add(&[&std::mem::take(&mut before), "#REF!"])?
            }
            0x39 => {
                let sheet = refs.sheets.get(usize::from(r.u16()?))?;
                let index = r.u32()?;
                let prefix = sheet.prefix.as_deref()?;
                let (name, scope) = match sheet.book {
                    Some(book) => (refs.others.get(&(book, index))?, ""),
                    None => {
                        let (name, scope) = refs.names.get((index as usize).checked_sub(1)?)?;
                        (name, scope.as_str())
                    }
                };
                let prefix = if prefix.is_empty() { scope } else { prefix };
                pieces.add(&[&std::mem::take(&mut before), prefix, name])?
            }
            0x3A..=0x3D => {
                let sheet = refs.sheets.get(usize::from(r.u16()?))?;
                let reference = match kind {
                    0x3A => {
                        let cell = Cell::read(refs, &mut r)?;
                        cell.text()
                    }
                    0x3B => {
                        let [a, b] = Cell::read_area(refs, &mut r)?;
                        area_text(refs, &a, &b)
                    }
                    _ => {
                        r.take(match (kind == 0x3D, refs.wide) {
                            (false, false) => 4,
                            (false, true) => 6,
                            (true, false) => 8,
                            (true, true) => 12,
                        })?;
                        "#REF!".to_owned()
                    }
                };
                let before = std::mem::take(&mut before);
                match &sheet.prefix {
                    Some(prefix) => pieces.add(&[&before, prefix, &reference])?,
                    None => pieces.add(&[&before, "#REF!"])?,
                }
            }
            _ => return None,
        };
        stack.push(text);
    }
    let text = stack.pop()?;
    stack.is_empty().then_some(())?;
    refs.use_room(pieces.len)?;
    Some(Formula::Text(pieces.text(text)))
}

/// A reference to a cell: where, and which of its row and column move
/// with the formula.
#[derive(Debug, Clone, Copy)]
struct Cell {
    row: u32,
    col: u32,
    row_moves: bool,
    col_moves: bool,
}

impl Cell {
    fn new(refs: &Refs, row: u32, col: u16) -> Self {
        Self {
            row,
            col: u32::from(col & if refs.wide { 0x3FFF } else { 0xFF }),
            row_moves: col & 0x8000 != 0,
            col_moves: col & 0x4000 != 0,
        }
    }

    fn read_row(refs: &Refs, r: &mut Bytes) -> Option<u32> {
        if refs.wide {
            r.u32()
        } else {
            r.u16().map(u32::from)
        }
    }

    fn read(refs: &Refs, r: &mut Bytes) -> Option<Self> {
        let row = Self::read_row(refs, r)?;
        Some(Self::new(refs, row, r.u16()?))
    }

    fn read_area(refs: &Refs, r: &mut Bytes) -> Option<[Self; 2]> {
        let rows = [Self::read_row(refs, r)?, Self::read_row(refs, r)?];
        Some([
            Self::new(refs, rows[0], r.u16()?),
            Self::new(refs, rows[1], r.u16()?),
        ])
    }

    /// The cell when its moving parts are counted from `at`, round the
    /// sheet's edges.
    fn from(mut self, refs: &Refs, at: (u32, u32)) -> Self {
        let (rows, cols) = limits(refs);
        if self.row_moves {
            self.row = self.row.wrapping_add(at.0) & (rows - 1);
        }
        if self.col_moves {
            self.col = self.col.wrapping_add(at.1) & (cols - 1);
        }
        self
    }

    fn col_text(&self) -> String {
        let dollar = if self.col_moves { "" } else { "$" };
        format!("{dollar}{}", column_name(self.col))
    }

    fn row_text(&self) -> String {
        let dollar = if self.row_moves { "" } else { "$" };
        format!("{dollar}{}", u64::from(self.row) + 1)
    }

    fn text(&self) -> String {
        self.col_text() + &self.row_text()
    }
}

/// The rows and columns of the format's sheets, both powers of two.
fn limits(refs: &Refs) -> (u32, u32) {
    if refs.wide {
        (1 << 20, 1 << 14)
    } else {
        (1 << 16, 1 << 8)
    }
}

fn area_text(refs: &Refs, a: &Cell, b: &Cell) -> String {
    let (rows, cols) = limits(refs);
    if a.row == 0 && b.row == rows - 1 {
        format!("{}:{}", a.col_text(), b.col_text())
    } else if a.col == 0 && b.col == cols - 1 {
        format!("{}:{}", a.row_text(), b.row_text())
    } else {
        format!("{}:{}", a.text(), b.text())
    }
}

/// A number as Excel writes it in a formula: in full up to 21 characters,
/// else with an exponent of at least two digits.
pub(super) fn number(value: f64) -> String {
    let full = value.to_string();
    if full.trim_start_matches('-').len() <= 21 {
        return full;
    }
    let short = format!("{value:E}");
    let Some((digits, exponent)) = short.split_once('E') else {
        return short;
    };
    match exponent.strip_prefix('-') {
        Some(exponent) => format!("{digits}E-{exponent:0>2}"),
        None => format!("{digits}E+{exponent:0>2}"),
    }
}

/// Whether Excel writes the sheet's name in a formula without quotes. It
/// leaves them out of a name like a column's, which zcel adds.
fn is_plain(name: &str) -> bool {
    let letters = name.len() <= 3 && name.bytes().all(|b| b.is_ascii_alphabetic());
    let row_or_column = ["R", "C", "RC"]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n));
    quote_sheet_name(name) == name || (letters && !name.is_empty() && !row_or_column)
}

/// The `<definedName>` of a name of another workbook, whose sheets are
/// `sheets`. `tokens` are what it stands for there: cells of one of them,
/// which the formats say by the place of the sheet and not as formulas
/// do, or an error. Without them the name is written alone.
pub(super) fn external_name(name: &str, tokens: &[u8], sheets: &[String]) -> String {
    let meaning = (|| {
        let mut r = Bytes(tokens);
        let ends = match r.u8()? {
            0x1C => return error_name(r.u8()?).map(str::to_owned),
            0x3A => 1,
            0x3B => 2,
            _ => return None,
        };
        let (first, last) = (r.u16()?, r.u16()?);
        let sheet = sheets.get(usize::from(first)).filter(|_| first == last)?;
        let rows = (0..ends).map(|_| r.u16()).collect::<Option<Vec<_>>>()?;
        let mut cells = Vec::new();
        for row in rows {
            let col = column_name((r.u16()? & 0x3FFF).into());
            cells.push(format!("${col}${}", u32::from(row) + 1));
        }
        Some(format!(
            "'{}'!{}",
            sheet.replace('\'', "''"),
            cells.join(":")
        ))
    })();
    let meaning = meaning.map_or_else(String::new, |m| {
        format!(r#" refersTo="={}""#, text_value(&m))
    });
    format!(r#"<definedName name="{}"{meaning}/>"#, text_value(name))
}

/// The error a byte stands for.
pub(super) fn error_name(code: u8) -> Option<&'static str> {
    Some(match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        0x2B => "#GETTING_DATA",
        _ => return None,
    })
}

/// An array constant, `{1,2;3,4}`.
fn array(refs: &Refs, r: &mut Bytes) -> Option<String> {
    let (cols, rows) = if refs.wide {
        let rows = r.u32()?;
        (r.u32()?, rows)
    } else {
        let cols = u32::from(r.u8()?) + 1;
        (cols, u32::from(r.u16()?) + 1)
    };
    // Rows of nothing would go on for as many as the file says.
    if cols == 0 {
        return None;
    }
    let mut out = String::from("{");
    for row in 0..rows {
        for col in 0..cols {
            if col > 0 {
                out.push(',');
            } else if row > 0 {
                out.push(';');
            }
            if out.len() > MAX_TEXT {
                return None;
            }
            let kind = r.u8()?;
            match (kind, refs.wide) {
                (0, true) | (1, false) => out += &number(r.f64()?),
                (1, true) | (2, false) => {
                    let len = usize::from(r.u16()?);
                    let text = if refs.wide {
                        r.utf16(len)?
                    } else {
                        r.chars(len)?
                    };
                    out.push('"');
                    out += &text.replace('"', "\"\"");
                    out.push('"');
                }
                (2, true) | (4, false) => {
                    out += if r.u8()? == 0 { "FALSE" } else { "TRUE" };
                    if !refs.wide {
                        r.take(7)?;
                    }
                }
                (4, true) | (16, false) => {
                    out += error_name(r.u8()?)?;
                    r.take(if refs.wide { 3 } else { 7 })?;
                }
                _ => return None,
            }
        }
    }
    out.push('}');
    Some(out)
}

/// A reference to a table's parts, `Items[[#Headers],[Item]:[Price]]`.
fn table_reference(refs: &Refs, token: &[u8]) -> Option<String> {
    let mut r = Bytes(token);
    r.u16()?;
    let flags = r.u16()?;
    let table = refs.tables.get(&r.u32()?)?;
    let (first, last) = (r.u16()?, r.u16()?);
    let column = |index: u16| -> Option<String> {
        let mut out = String::new();
        let name = table.columns.get(usize::from(index))?;
        if name.len() > MAX_NAME {
            return None;
        }
        for c in name.chars() {
            if matches!(c, '[' | ']' | '#' | '\'') {
                out.push('\'');
            }
            out.push(c);
        }
        Some(out)
    };
    if table.name.len() > MAX_NAME {
        return None;
    }
    let rows: &[&str] = match flags >> 2 & 0x1F {
        0x00 => &[],
        0x04 => &["[#Data]"],
        0x01 => &["[#All]"],
        0x02 => &["[#Headers]"],
        0x06 => &["[#Headers]", "[#Data]"],
        0x08 => &["[#Totals]"],
        0x0C => &["[#Data]", "[#Totals]"],
        0x10 => &["[#This Row]"],
        _ => return None,
    };
    let columns = match flags & 3 {
        0 => String::new(),
        1 => format!("[{}]", column(first)?),
        _ => format!("[{}]:[{}]", column(first)?, column(last)?),
    };
    let parts: Vec<&str> = rows
        .iter()
        .copied()
        .chain((!columns.is_empty()).then_some(columns.as_str()))
        .collect();
    Some(match parts.as_slice() {
        [] => format!("{}[]", table.name),
        // One part has the brackets of the reference for its own.
        [one] if flags & 3 != 2 => format!("{}{one}", table.name),
        _ => format!("{}[{}]", table.name, parts.join(",")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs() -> Refs {
        Refs {
            wide: false,
            sheets: vec![
                SheetRef::new(None, &["My sheet".into()], 0, 0),
                SheetRef::new(None, &[], -1, -1),
            ],
            names: vec![("Rate".into(), String::new())],
            ..Default::default()
        }
    }

    fn text(tokens: &[u8]) -> Option<String> {
        match decode(&refs(), tokens, &[], (4, 2))? {
            Formula::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The tokens are those Excel writes in .xls and .xlsb alike.
    #[test]
    fn names_of_other_books_say_what_they_stand_for() {
        let sheets = ["Rates".to_owned(), "It's".to_owned()];
        let cell = [0x3A, 0, 0, 0, 0, 1, 0, 0, 0];
        assert_eq!(
            external_name("Factor", &cell, &sheets),
            r#"<definedName name="Factor" refersTo="=&apos;Rates&apos;!$A$2"/>"#
        );
        let area = [0x3B, 1, 0, 1, 0, 1, 0, 2, 0, 0, 0, 27, 0];
        let written = external_name("Area", &area, &sheets);
        assert!(written.contains("$A$2:$AB$3"), "{written}");
        let gone = external_name("Gone", &[0x1C, 0x17], &sheets);
        assert_eq!(gone, r##"<definedName name="Gone" refersTo="=#REF!"/>"##);
        for unknown in [&[][..], &cell[..5], &[0x3A, 9, 0, 9, 0, 1, 0, 0, 0]] {
            assert_eq!(
                external_name("Other", unknown, &sheets),
                r#"<definedName name="Other"/>"#
            );
        }
    }

    #[test]
    fn tokens_come_back_as_typed() {
        // 1+2*(3)
        let sum = [0x1E, 1, 0, 0x1E, 2, 0, 0x1E, 3, 0, 0x15, 0x05, 0x03];
        assert_eq!(text(&sum).as_deref(), Some("1+2*(3)"));
        // -$B3%, on another sheet and with a name.
        let cell = [
            0x5A, 0, 0, 2, 0, 1, 0x80, 0x14, 0x13, 0x43, 1, 0, 0, 0, 0x08,
        ];
        assert_eq!(text(&cell).as_deref(), Some("-'My sheet'!$B3%&Rate"));
        // SUM( A:A ) with its spaces.
        let spaces = [
            0x19, 0x40, 0, 1, 0x25, 0, 0, 0xFF, 0xFF, 0, 0xC0, 0, 0xC0, 0x19, 0x40, 4, 1, 0x19,
            0x10, 0, 0,
        ];
        assert_eq!(text(&spaces).as_deref(), Some("SUM( A:A )"));
        // A sheet that is gone.
        assert_eq!(text(&[0x3A, 1, 0, 0, 0, 0, 0]).as_deref(), Some("#REF!"));
    }

    #[test]
    fn numbers_are_written_as_excel_writes_them() {
        for (value, text) in [
            (1e-6, "0.000001"),
            (1e-19, "0.0000000000000000001"),
            (1e-20, "1E-20"),
            (1.23456789012345e-6, "1.23456789012345E-06"),
            (-1e-5, "-0.00001"),
            (1e20, "100000000000000000000"),
            (1e21, "1E+21"),
            (1e300, "1E+300"),
        ] {
            assert_eq!(number(value), text);
        }
    }

    #[test]
    fn a_shared_formula_counts_from_its_cell_round_the_edges() {
        // One row up and one column left of C5, then three rows up of A1.
        let tokens = [0x2C, 0xFF, 0xFF, 0xFF, 0xC0];
        assert_eq!(text(&tokens).as_deref(), Some("B4"));
        let moved = decode(&refs(), &tokens, &[], (0, 0));
        assert_eq!(moved, Some(Formula::Text("IV65536".into())));
    }

    /// What a file asks for is refused before it takes long or much room.
    #[test]
    fn tokens_that_ask_for_too_much_are_no_formula() {
        // As many signs and parentheses as there is room for, all round
        // one value, many times: each cell can share such a formula.
        let nested = [&[0x1E, 1, 0][..], &[0x15, 0x13].repeat(8000)].concat();
        let started = std::time::Instant::now();
        for _ in 0..300 {
            assert_eq!(text(&nested).unwrap().len(), 24_001);
        }
        assert!(started.elapsed().as_secs() < 120);
        assert_eq!(text(&[&nested[..], &[0x13; 1000]].concat()), None);

        let mut wide = refs();
        wide.wide = true;
        // An array of four billion rows of nothing.
        let array = [&[0x20][..], &[0; 14]].concat();
        let size = |rows: u32, cols: u32| [rows.to_le_bytes(), cols.to_le_bytes()].concat();
        assert_eq!(decode(&wide, &array, &size(u32::MAX, 0), (0, 0)), None);
        assert_eq!(decode(&wide, &array, &size(u32::MAX, 9), (0, 0)), None);
        // An area kept beside the tokens, longer than there are numbers.
        let area = [0x26, 0, 0, 0, 0, 0, 0, 0x1E, 1, 0];
        assert_eq!(decode(&wide, &area, &[0xFF; 4], (0, 0)), None);
        // A long name, used often.
        wide.names = vec![("n".repeat(60_000), String::new())];
        let name = [0x23, 1, 0, 0, 0];
        assert!(decode(&wide, &name, &[], (0, 0)).is_some());
        let twice = [&name[..], &name, &[0x03]].concat();
        assert_eq!(decode(&wide, &twice, &[], (0, 0)), None);
        // Every use of a formula takes of the room there is for all.
        wide.room = Refs::room_for(1000);
        let used = (0..)
            .take_while(|_| decode(&wide, &name, &[], (0, 0)).is_some())
            .count();
        assert_eq!(used, (64 << 20) / 60_005);
        let long = "s".repeat(5000);
        assert_eq!(SheetRef::new(None, &[long], 0, 0).prefix, None);
    }

    #[test]
    fn broken_tokens_are_no_formula() {
        for tokens in [
            &[0x03][..],
            &[0x1E, 1],
            &[0x1E, 1, 0, 0x1E, 1, 0],
            &[0x43, 9, 0, 0, 0],
            &[0x43, 0, 0, 0, 0],
            &[0x42, 5, 4, 0],
            &[0x17, 200, 0, b'a'],
            &[0x7F, 0],
            &[0x20, 0, 0, 0, 0, 0, 0, 0],
            &[],
        ] {
            assert_eq!(text(tokens), None, "{tokens:?}");
        }
    }
}
