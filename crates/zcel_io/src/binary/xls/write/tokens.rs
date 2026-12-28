//! Formulas as the tokens of Excel 97 to 2003 ([MS-XLS] 2.5.198), made of
//! those .xlsb has: both formats have the same tokens in the same order
//! and of the same kinds, and differ in how large a reference is, in where
//! jumps go and in the functions that came after Excel 2003.
//!
//! What the format cannot say becomes what Excel makes of it: a reference
//! past the last row or column is `#REF!`, cells of a table are the cells
//! themselves, and a formula that is too long, too deep or made of `LET`
//! and `LAMBDA` is `#VALUE!`, with the result it had beside it.

use std::collections::{HashMap, HashSet};

use zcel_core::{MAX_COLS, MAX_ROWS};

use super::super::super::functions::function;
use super::super::super::xlsb::write::tokens::{Links, Place, Tokens};
use super::records::Put;

/// The rows and columns of a sheet.
pub(super) const ROWS: u32 = 1 << 16;
pub(super) const COLS: u32 = 1 << 8;

/// The most bytes a formula's tokens may have, counted as .xlsb has them:
/// so does Excel, whose tokens are those while it runs.
const MOST_BYTES: usize = 1800;
/// How deep functions may stand in one another, and how many arguments one
/// may have.
const MOST_DEEP: usize = 8;
const MOST_ARGUMENTS: usize = 30;

/// The number a run of the add-ins' functions has for its book.
pub(super) const ADD_INS: u32 = u32::MAX;

/// The functions Excel 2003 had from its Analysis ToolPak, which formulas
/// call as those of an add-in.
const ANALYSIS: &str = "\
    ACCRINT ACCRINTM AMORDEGRC AMORLINC BESSELI BESSELJ BESSELK BESSELY BIN2DEC BIN2HEX BIN2OCT \
    COMPLEX CONVERT COUPDAYBS COUPDAYS COUPDAYSNC COUPNCD COUPNUM COUPPCD CUMIPMT CUMPRINC \
    DEC2BIN DEC2HEX DEC2OCT DELTA DISC DOLLARDE DOLLARFR DURATION EDATE EFFECT EOMONTH ERF ERFC \
    FACTDOUBLE FVSCHEDULE GCD GESTEP HEX2BIN HEX2DEC HEX2OCT IMABS IMAGINARY IMARGUMENT \
    IMCONJUGATE IMCOS IMDIV IMEXP IMLN IMLOG10 IMLOG2 IMPOWER IMPRODUCT IMREAL IMSIN IMSQRT \
    IMSUB IMSUM INTRATE ISEVEN ISODD LCM MDURATION MROUND MULTINOMIAL NETWORKDAYS NOMINAL \
    OCT2BIN OCT2DEC OCT2HEX ODDFPRICE ODDFYIELD ODDLPRICE ODDLYIELD PRICE PRICEDISC PRICEMAT \
    QUOTIENT RANDBETWEEN RECEIVED SERIESSUM SQRTPI TBILLEQ TBILLPRICE TBILLYIELD WEEKNUM \
    WORKDAY XIRR XNPV YEARFRAC YIELD YIELDDISC YIELDMAT";

/// The first number of a function Excel 2003 does not have.
const NEWER: u16 = 368;

/// The tokens of a formula, and the arrays in it, which follow them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Narrow {
    pub tokens: Vec<u8>,
    pub arrays: Vec<u8>,
    /// Where in `arrays` a value starts: none is cut in two records.
    pub starts: Vec<usize>,
    /// The formula is one the format cannot say, and is `#VALUE!`.
    pub gone: bool,
    /// A reference went past the last row or column and is `#REF!`.
    pub beyond: bool,
}

impl Narrow {
    fn refused() -> Self {
        Self {
            tokens: vec![0x1C, 0x0F],
            gone: true,
            ..Self::default()
        }
    }

    /// The formula of a cell in an array or a data table whose first cell
    /// is `at`.
    pub(super) fn first_cell(kind: u8, at: (u32, u32)) -> Self {
        let mut tokens = vec![kind];
        tokens.u16(at.0 as u16);
        tokens.u16(at.1 as u16);
        Self {
            tokens,
            ..Self::default()
        }
    }
}

/// The cells of a table.
#[derive(Debug, Clone, Copy)]
pub(super) struct Table {
    /// First and last row, first and last column.
    pub cells: [u32; 4],
    pub sheet: usize,
    pub header: u32,
    pub totals: u32,
}

impl Table {
    /// The rows `flags` ask for, for a formula in `row` of the sheet
    /// `sheet`; `None` where there are none.
    fn rows(&self, flags: u16, sheet: usize, row: u32) -> Option<[u32; 2]> {
        let [first, last, ..] = self.cells;
        let data = [
            first.checked_add(self.header)?,
            last.checked_sub(self.totals)?,
        ];
        let some = |[a, b]: [u32; 2]| (a <= b).then_some([a, b]);
        if flags & 0x40 != 0 {
            let here = sheet == self.sheet && (data[0]..=data[1]).contains(&row);
            return here.then_some([row, row]);
        }
        match flags >> 2 & 0x0F {
            0 | 4 => some(data),
            1 => some([first, last]),
            2 => (self.header > 0).then_some([first, first]),
            6 => some([first, data[1]]),
            8 => (self.totals > 0).then_some([last, last]),
            _ => some([data[0], last]),
        }
    }
}

/// What formulas are written with.
#[derive(Default)]
pub(super) struct Formulas {
    pub links: Links,
    /// The tables, by their numbers.
    pub tables: HashMap<u32, Table>,
    /// The names, by their places, whose own formulas the format cannot
    /// say: formulas that use them go the same way.
    pub gone: HashSet<usize>,
    /// The places of the names formulas have asked for.
    pub asked: HashSet<usize>,
    /// The add-ins' functions formulas call, in the order of their
    /// numbers.
    pub functions: Vec<&'static str>,
}

/// A token, what it holds and where it jumps to.
struct Piece {
    bytes: Vec<u8>,
    jump: Jump,
    /// What is called stands before its arguments.
    before: Vec<u8>,
}

/// Places in the .xlsb's tokens.
enum Jump {
    None,
    /// To the token there.
    To(usize),
    /// To the one before that, a function's number.
    Into(usize),
    /// One for each value to choose from.
    Table(Vec<usize>),
    /// The size of what follows up to there.
    Size(usize),
}

/// A value on the way: its first token, and how deep functions stand in it.
#[derive(Clone, Copy)]
struct Operand {
    start: usize,
    deep: usize,
}

/// Bytes of .xlsb's tokens.
struct Wide<'a>(&'a [u8]);

impl<'a> Wide<'a> {
    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        Some(now)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn units(&mut self, count: usize) -> Option<Vec<u16>> {
        let (pairs, _) = self.take(count * 2)?.as_chunks::<2>();
        Some(pairs.iter().map(|b| u16::from_le_bytes(*b)).collect())
    }
}

const MOVES: u16 = 0xC000;

impl Formulas {
    /// The tokens of the formula `text`, without its `=`; `None` for one
    /// that is no formula here.
    pub(super) fn compile(&mut self, text: &str, place: Place) -> Option<Narrow> {
        let wide = self.links.compile(text, place)?;
        self.narrow(&wide, place)
    }

    /// The tokens of a formula in the cache of a PivotTable, which are of
    /// fields and items; `None` for one the format cannot say.
    pub(super) fn of_pivot(&mut self, wide: &Tokens) -> Option<Vec<u8>> {
        let cell = Place::Cell {
            sheet: 0,
            at: (0, 0),
        };
        let made = self.narrow(wide, cell)?;
        // It has no place for arrays, and no name to call by what is newer.
        let whole = !made.gone && made.arrays.is_empty() && !self.has_names();
        whole.then_some(made.tokens)
    }

    /// Whether a formula has asked for a name or an add-in's function.
    fn has_names(&self) -> bool {
        !self.functions.is_empty() || !self.links.names.is_empty()
    }

    fn narrow(&mut self, wide: &Tokens, place: Place) -> Option<Narrow> {
        if wide.tokens.len() > MOST_BYTES {
            return Some(Narrow::refused());
        }
        let Some((arrays, starts, sizes)) = arrays(&wide.arrays)? else {
            return Some(Narrow::refused());
        };
        let mut sizes = sizes.into_iter();
        let (sheet, at) = match place {
            Place::Cell { sheet, at }
            | Place::Array { sheet, at }
            | Place::Look { sheet, at }
            | Place::Rule { sheet, at }
            | Place::List { sheet, at } => (sheet, at),
            Place::Name { sheet } => (sheet.unwrap_or(usize::MAX), (0, 0)),
        };
        let all = wide.tokens.len();
        let mut r = Wide(&wide.tokens);
        let mut pieces: Vec<Piece> = Vec::new();
        let mut places: Vec<usize> = Vec::new();
        let mut operands: Vec<Operand> = Vec::new();
        // References joined: where they end and the token that starts them.
        let mut joined: Vec<(usize, usize)> = Vec::new();
        let mut beyond = false;
        loop {
            let from = all - r.0.len();
            while let Some((_, start)) = joined.pop_if(|(end, _)| *end <= from) {
                operands.last_mut()?.start = start;
            }
            if r.0.is_empty() {
                break;
            }
            let here = pieces.len();
            let mut value = None;
            let mut before = Vec::new();
            let token = r.u8()?;
            let class = if token >= 0x20 { token & 0x60 } else { 0 };
            let mut bytes = vec![token];
            let mut jump = Jump::None;
            // Those of the three kinds differ only in what they give.
            match if token >= 0x20 {
                token & 0x1F | 0x20
            } else {
                token
            } {
                // Operators on two values, and on one.
                0x03..=0x11 => {
                    let second = operands.pop()?;
                    let first = operands.last_mut()?;
                    first.deep = first.deep.max(second.deep);
                }
                0x12..=0x15 => {
                    operands.last()?;
                }
                0x16 => value = Some(0),
                0x17 => {
                    let count = usize::from(r.u16()?);
                    let units = r.units(count)?;
                    let Ok(count) = u8::try_from(count) else {
                        return Some(Narrow::refused());
                    };
                    bytes.push(count);
                    bytes.units(&units);
                    value = Some(0);
                }
                // A field or an item of a PivotTable.
                0x18 if r.0.first() == Some(&0x1D) => {
                    bytes.extend(r.take(5)?);
                    value = Some(0);
                }
                0x18 => {
                    bytes = self.table(&mut r, sheet, at, &mut beyond)?;
                    value = Some(0);
                }
                0x19 => {
                    let kind = r.u8()?;
                    let data = r.u16()?;
                    bytes.push(kind);
                    let after = from + 4;
                    let there = after + usize::from(data);
                    match kind {
                        0x02 => jump = Jump::To(there),
                        0x04 => {
                            let mut places = Vec::new();
                            for _ in 0..=data {
                                places.push(after + usize::from(r.u16()?));
                            }
                            bytes.u16(data);
                            jump = Jump::Table(places);
                        }
                        0x08 => jump = Jump::Into(there + 1),
                        // IFERROR is a function like others here.
                        0x80 => bytes.clear(),
                        _ => bytes.u16(data),
                    }
                }
                0x1C | 0x1D => {
                    bytes.push(r.u8()?);
                    value = Some(0);
                }
                0x1E => {
                    bytes.u16(r.u16()?);
                    value = Some(0);
                }
                0x1F => {
                    bytes.extend(r.take(8)?);
                    value = Some(0);
                }
                0x20 => {
                    r.take(14)?;
                    let [cols, rows] = sizes.next()?;
                    bytes.push(cols as u8);
                    bytes.u16(rows as u16);
                    bytes.extend([0; 4]);
                    value = Some(0);
                }
                kind @ (0x21 | 0x22) => {
                    let mut count = match kind {
                        0x22 => usize::from(r.u8()?),
                        _ => 0,
                    };
                    let number = r.u16()?;
                    if kind == 0x21 {
                        count = function(number)?.1;
                    }
                    let first = operands.len().checked_sub(count)?;
                    let used = operands.split_off(first);
                    let deep = 1 + used.iter().map(|o| o.deep).max().unwrap_or(0);
                    let called = usize::from(number == 0xFF);
                    if deep > MOST_DEEP || count - called.min(count) > MOST_ARGUMENTS {
                        return Some(Narrow::refused());
                    }
                    let start = used.first().map_or(here, |o| o.start);
                    if (NEWER..0xFFFF).contains(&number) {
                        let name = function(number)?.0;
                        let callee = self.callee(name);
                        if start == here {
                            before = callee;
                        } else {
                            pieces[start].before.splice(0..0, callee);
                        }
                        bytes = vec![class | 0x02, count as u8 + 1, 0xFF, 0];
                        if name == "IFERROR"
                            && let Some(last) = pieces.last_mut()
                            && last.bytes.starts_with(&[0x19, 0x08])
                        {
                            last.bytes.clear();
                            last.jump = Jump::None;
                        }
                    } else {
                        if kind == 0x22 {
                            bytes.push(count as u8);
                        }
                        bytes.u16(number);
                    }
                    operands.push(Operand { start, deep });
                }
                0x23 => {
                    let place = r.u32()?;
                    if self.is_gone(place) {
                        return Some(Narrow::refused());
                    }
                    bytes.u32(place);
                    value = Some(0);
                }
                0x24 | 0x2C => {
                    let from = (kind_of(token) == 0x2C).then_some(at);
                    let (row, col) = (r.u32()?, r.u16()?);
                    let (row, one) = narrow_row(row, col, from);
                    let (col, other) = narrow_col(col, from);
                    if one || other {
                        beyond = true;
                        bytes[0] = class | 0x0A;
                    }
                    bytes.u16(row);
                    bytes.u16(col);
                    value = Some(0);
                }
                0x25 | 0x2D => {
                    let from = (kind_of(token) == 0x2D).then_some(at);
                    let out = narrow_area(&mut r, from)?;
                    if out.1 {
                        beyond = true;
                        bytes[0] = class | 0x0B;
                    }
                    bytes.extend(out.0);
                    value = Some(0);
                }
                0x29 => {
                    let size = usize::from(r.u16()?);
                    jump = Jump::Size(from + 3 + size);
                    joined.push((from + 3 + size, here));
                }
                0x39 => {
                    let run = r.u16()?;
                    let place = r.u32()?;
                    let book = self.links.runs.get(usize::from(run)).map(|run| run.0);
                    if book == Some(0) && self.is_gone(place) {
                        return Some(Narrow::refused());
                    }
                    bytes.u16(run);
                    bytes.u32(place);
                    value = Some(0);
                }
                0x3A => {
                    bytes.u16(r.u16()?);
                    let (row, col) = (r.u32()?, r.u16()?);
                    let (row, one) = narrow_row(row, col, None);
                    let (col, other) = narrow_col(col, None);
                    if one || other {
                        beyond = true;
                        bytes[0] = class | 0x1C;
                    }
                    bytes.u16(row);
                    bytes.u16(col);
                    value = Some(0);
                }
                0x3B => {
                    bytes.u16(r.u16()?);
                    let out = narrow_area(&mut r, None)?;
                    if out.1 {
                        beyond = true;
                        bytes[0] = class | 0x1D;
                    }
                    bytes.extend(out.0);
                    value = Some(0);
                }
                0x3C => {
                    bytes.u16(r.u16()?);
                    r.take(6)?;
                    bytes.extend([0; 4]);
                    value = Some(0);
                }
                _ => return None,
            }
            if let Some(deep) = value {
                operands.push(Operand { start: here, deep });
            }
            places.push(from);
            pieces.push(Piece {
                bytes,
                jump,
                before,
            });
        }
        (operands.len() == 1).then_some(())?;
        Some(Narrow {
            tokens: put_together(pieces, &places)?,
            arrays,
            starts,
            gone: false,
            beyond,
        })
    }

    /// The token that says which function newer than the format is called.
    fn callee(&mut self, name: &'static str) -> Vec<u8> {
        let mut out = Vec::new();
        if ANALYSIS.split_ascii_whitespace().any(|n| n == name) {
            let run = self.links.run((ADD_INS, -2, -2));
            let known = self.functions.iter().position(|f| *f == name);
            let place = known.unwrap_or_else(|| {
                self.functions.push(name);
                self.functions.len() - 1
            });
            out.push(0x39);
            out.u16(run);
            out.u32(place as u32 + 1);
        } else {
            let place = self.links.name(&format!("_xlfn.{name}"), None);
            out.push(0x23);
            out.u32(place as u32 + 1);
        }
        out
    }

    /// Whether the name numbered `place` is a part of what the format has
    /// no tokens for.
    fn is_gone(&mut self, place: u32) -> bool {
        let place = place as usize;
        let Some(name) = place.checked_sub(1).and_then(|p| self.links.names.get(p)) else {
            return true;
        };
        self.asked.insert(place - 1);
        self.gone.contains(&(place - 1))
            || ["_xlpm.", "_xleta.", "_xlop."]
                .iter()
                .any(|start| name.name.starts_with(start))
            || matches!(name.name.as_str(), "_xlfn.LET" | "_xlfn.LAMBDA")
    }

    /// Cells of a table as the cells they are.
    fn table(
        &self,
        r: &mut Wide,
        sheet: usize,
        (row, col): (u32, u32),
        beyond: &mut bool,
    ) -> Option<Vec<u8>> {
        r.u8()?;
        let run = r.u16()?;
        let flags = r.u16()?;
        let id = r.u32()?;
        let (first, last) = (u32::from(r.u16()?), u32::from(r.u16()?));
        let gone = Some(vec![0x1C, 0x17]);
        let Some(table) = self.tables.get(&id) else {
            return gone;
        };
        let Some([r1, r2]) = table.rows(flags, sheet, row) else {
            return gone;
        };
        let (c1, c2) = match flags & 3 {
            0 => (table.cells[2], table.cells[3]),
            _ => (table.cells[2] + first, table.cells[2] + last),
        };
        if c2 > table.cells[3] {
            return gone;
        }
        if r2 >= ROWS || c2 >= COLS {
            *beyond = true;
            return gone;
        }
        let class = match flags & 0x0C00 {
            0 => 0x20,
            0x0400 => 0x40,
            _ => 0x60,
        };
        // The row of the formula moves with it.
        let moves = if flags & 0x40 != 0 { 0x8000 } else { 0 };
        let one = r1 == r2 && c1 == c2;
        // A total names cells of its own table as those of its sheet: Excel
        // takes the total row for none where the sheet is said.
        let [_, end, left, right] = table.cells;
        let total =
            table.totals > 0 && (sheet, row) == (table.sheet, end) && (left..=right).contains(&col);
        let moves = if total { 0xC000 } else { moves };
        let mut out = vec![class | if one { 0x1A } else { 0x1B }];
        if total {
            out[0] -= 0x16;
        } else {
            out.u16(run);
        }
        out.u16(r1 as u16);
        if !one {
            out.u16(r2 as u16);
        }
        out.u16(c1 as u16 | moves);
        if !one {
            out.u16(c2 as u16 | moves);
        }
        Some(out)
    }
}

fn kind_of(token: u8) -> u8 {
    token & 0x1F | 0x20
}

/// A row in two bytes, and whether it is past the last one. One that
/// counts from the cell `from` is said by how far it is from it.
fn narrow_row(row: u32, col: u16, from: Option<(u32, u32)>) -> (u16, bool) {
    match from.filter(|_| col & 0x8000 != 0) {
        Some((at, _)) => {
            let there = at.wrapping_add(row) & (MAX_ROWS - 1);
            (there.wrapping_sub(at) as u16, there >= ROWS)
        }
        None => (row as u16, row >= ROWS),
    }
}

/// A column in one byte with the two bits of what moves.
fn narrow_col(col: u16, from: Option<(u32, u32)>) -> (u16, bool) {
    let place = u32::from(col & !MOVES);
    let (place, beyond) = match from.filter(|_| col & 0x4000 != 0) {
        Some((_, at)) => {
            let there = at.wrapping_add(place) & (MAX_COLS - 1);
            (there.wrapping_sub(at), there >= COLS)
        }
        None => (place, place >= COLS),
    };
    (place as u16 & 0xFF | col & MOVES, beyond)
}

/// An area. Whole rows and columns stay whole.
fn narrow_area(r: &mut Wide, from: Option<(u32, u32)>) -> Option<(Vec<u8>, bool)> {
    let (r1, mut r2, c1, mut c2) = (r.u32()?, r.u32()?, r.u16()?, r.u16()?);
    let fixed = from.is_none();
    if r1 == 0 && r2 == MAX_ROWS - 1 && (fixed || (c1 | c2) & 0x8000 == 0) {
        r2 = ROWS - 1;
    }
    let last = MAX_COLS as u16 - 1;
    if c1 & !MOVES == 0 && c2 & !MOVES == last && (fixed || (c1 | c2) & 0x4000 == 0) {
        c2 = c2 & MOVES | (COLS as u16 - 1);
    }
    let rows = [narrow_row(r1, c1, from), narrow_row(r2, c2, from)];
    let cols = [narrow_col(c1, from), narrow_col(c2, from)];
    let mut out = Vec::new();
    let mut beyond = false;
    for (value, past) in rows.into_iter().chain(cols) {
        out.u16(value);
        beyond |= past;
    }
    Some((out, beyond))
}

/// The tokens one after another, each jump to where its token is now.
fn put_together(pieces: Vec<Piece>, places: &[usize]) -> Option<Vec<u8>> {
    let mut starts = Vec::with_capacity(pieces.len() + 1);
    let mut size = 0;
    for piece in &pieces {
        starts.push(size);
        let jump = match &piece.jump {
            Jump::To(_) | Jump::Into(_) | Jump::Size(_) => 2,
            Jump::Table(list) => list.len() * 2,
            Jump::None => 0,
        };
        size += piece.before.len() + piece.bytes.len() + jump;
    }
    starts.push(size);
    // A place in the old tokens is one of theirs, or their end.
    let place = |old: usize| starts[places.partition_point(|p| *p < old)];
    let mut out = Vec::with_capacity(size);
    for piece in pieces {
        out.extend(piece.before);
        out.extend(piece.bytes);
        let here = out.len();
        let mut put = |to: usize, from: usize| -> Option<()> {
            out.u16(u16::try_from(to.checked_sub(from)?).ok()?);
            Some(())
        };
        match piece.jump {
            Jump::None => {}
            Jump::To(old) | Jump::Size(old) => put(place(old), here + 2)?,
            Jump::Into(old) => put(place(old), here + 3)?,
            Jump::Table(list) => {
                for old in list {
                    put(place(old), here)?;
                }
            }
        }
    }
    Some(out)
}

/// The arrays of a formula: their bytes, where each value starts, and for
/// each its last column and row. Inside, `None` is for one with more
/// columns or rows than there are.
#[allow(clippy::type_complexity, clippy::option_option)]
fn arrays(wide: &[u8]) -> Option<Option<(Vec<u8>, Vec<usize>, Vec<[u32; 2]>)>> {
    let mut r = Wide(wide);
    let (mut out, mut starts, mut sizes) = (Vec::new(), Vec::new(), Vec::new());
    while !r.0.is_empty() {
        let (rows, cols) = (r.u32()?, r.u32()?);
        if rows > ROWS || cols > COLS {
            return Some(None);
        }
        let last = [cols.checked_sub(1)?, rows.checked_sub(1)?];
        starts.push(out.len());
        out.push(last[0] as u8);
        out.u16(last[1] as u16);
        for _ in 0..u64::from(rows) * u64::from(cols) {
            starts.push(out.len());
            match r.u8()? {
                0 => {
                    out.push(1);
                    out.extend(r.take(8)?);
                }
                1 => {
                    let count = usize::from(r.u16()?);
                    let units = r.units(count)?;
                    if count > 255 {
                        return Some(None);
                    }
                    out.push(2);
                    out.u16(count as u16);
                    out.units(&units);
                }
                2 => {
                    out.extend([4, r.u8()?]);
                    out.extend([0; 7]);
                }
                _ => {
                    out.extend([0x10, r.take(4)?[0]]);
                    out.extend([0; 7]);
                }
            }
        }
        sizes.push(last);
    }
    Some(Some((out, starts, sizes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binary::functions::function_number;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn book() -> Formulas {
        let mut out = Formulas::default();
        out.links.sheets = (1..5).map(|n| format!("Sheet{n}")).collect();
        out
    }

    /// Formulas with the tokens Excel 365 saved for them in an .xls file:
    /// `N` a name, `R` a run of sheets and `E` an add-in's function, in the
    /// order of their numbers; `C` a cell's formula and `A` an array
    /// formula, with the sheet, row and column, the text, the tokens and
    /// the arrays. As in the .xlsb's lines, joined references are to be
    /// worked out and the two bytes after a volatile formula's mark are 0.
    fn check(all: &str) {
        let mut formulas = book();
        let (mut count, mut wrong) = (0, Vec::new());
        for line in all.lines() {
            if let Some(name) = line.strip_prefix("N ") {
                formulas.links.add_name(name, None);
                continue;
            }
            if let Some(run) = line.strip_prefix("R ") {
                let n: Vec<i32> = run.split(' ').map(|n| n.parse().unwrap()).collect();
                let book = if n[0] == 1 { ADD_INS } else { 0 };
                formulas.links.runs.push((book, n[1], n[2]));
                continue;
            }
            if let Some(name) = line.strip_prefix("E ") {
                let number = function_number(name).unwrap();
                formulas.functions.push(function(number).unwrap().0);
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            let place: Vec<&str> = parts[0].split(' ').collect();
            let n = |i: usize| place[i].parse::<u32>().unwrap();
            let (sheet, at) = (n(1) as usize, (n(2), n(3)));
            let place = match place[0] {
                "A" => Place::Array { sheet, at },
                _ => Place::Cell { sheet, at },
            };
            let found = formulas.compile(parts[1], place).map_or_else(
                || "nothing".to_owned(),
                |t| format!("{} {}", hex(&t.tokens), hex(&t.arrays)),
            );
            let expected = format!("{} {}", parts[2], parts[3]);
            count += 1;
            if found != expected {
                wrong.push(format!("{}\n  {found}\n  {expected}", parts[1]));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {count}\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn functions_are_called_as_excel_calls_them() {
        check(include_str!(
            "../../../../tests/fixtures/tokens/xls-forms.txt"
        ));
    }

    #[test]
    fn formulas_made_at_random_are_excels_tokens() {
        check(include_str!(
            "../../../../tests/fixtures/tokens/xls-rand.txt"
        ));
    }

    /// What Excel 365 made of each when it saved it in an .xls file.
    #[test]
    fn what_the_format_cannot_say_is_what_excel_makes_of_it() {
        let deep = |n: usize| format!("{}1{}", "ABS(".repeat(n), ")".repeat(n));
        let many = |n: usize| format!("SUM(1{})", ",1".repeat(n - 1));
        let long = |n: usize| format!("A1{}", "+A1".repeat(n - 1));
        let mut formulas = book();
        let mut compile = |text: &str| {
            let place = Place::Cell {
                sheet: 0,
                at: (0, 3),
            };
            formulas.compile(text, place).unwrap()
        };
        for (text, expected) in [
            ("A70000", "4a6f1100c0"),
            ("SUM(A1:A70000)", "2b00006f1100c000c019100000"),
            ("SUM(A:A)", "250000ffff0040004019100000"),
            ("SUM($5:$7)", "25040006000000ff0019100000"),
            ("SUM(1:70000)", "2b00006f110080ff8019100000"),
            ("SUM(C5:XFD5)", "2b0400040002c0ffc019100000"),
            ("SUM(A5:A1048576)", "2b0400ffff00c000c019100000"),
            ("SUM(B:XX)", "2b0000ffff0140874019100000"),
            ("Sheet2!A70000", "5c00006f1100c0"),
        ] {
            let found = compile(text);
            let whole = expected.starts_with("25");
            assert_eq!(hex(&found.tokens), expected, "{text}");
            assert_eq!(found.beyond, !whole, "{text}");
        }
        for text in [
            deep(9),
            many(31),
            long(228),
            format!("SUM({{1{}}})", ",1".repeat(256)),
            "_xlfn.LET(_xlpm.x,1,_xlpm.x)".into(),
            "_xlfn.BYROW(A1:B2,_xleta.SUM)".into(),
        ] {
            let found = compile(&text);
            assert_eq!((&found.tokens[..], found.gone), (&[0x1C, 0x0F][..], true));
        }
        for text in [deep(8), many(30), long(224)] {
            assert!(!compile(&text).gone, "{text}");
        }
    }

    #[test]
    fn cells_of_a_table_are_the_cells() {
        use crate::binary::xlsb::write::tokens::Table as Named;
        let mut formulas = book();
        formulas.links.tables.insert(
            "sales".into(),
            Named {
                id: 7,
                sheet: 0,
                columns: ["Item", "Q1", "Q2"].map(str::to_owned).into(),
            },
        );
        formulas.tables.insert(
            7,
            Table {
                cells: [2, 6, 0, 2],
                sheet: 0,
                header: 1,
                totals: 1,
            },
        );
        for (row, text, expected) in [
            (0, "SUM(Sales[Q1])", "3b0000030005000100010019100000"),
            (0, "ROWS(Sales[#All])", "3b00000200060000000200414c00"),
            (3, "Sales[[#This Row],[Q1]]", "5a000003000180"),
            (9, "Sales[[#This Row],[Q1]]", "1c17"),
            (0, "Sales[[#Headers],[Q1]]", "5a000002000100"),
            (0, "Sales[[#Totals],[Q1]]", "5a000006000100"),
            (
                0,
                "SUM(Sales[[#Data],[#Totals],[Q1]])",
                "3b0000030006000100010019100000",
            ),
        ] {
            let place = Place::Cell {
                sheet: 0,
                at: (row, 5),
            };
            let found = formulas.compile(text, place).unwrap();
            assert_eq!(hex(&found.tokens), expected, "{text}");
        }
        // In the total row they are cells of the sheet.
        let place = Place::Cell {
            sheet: 0,
            at: (6, 1),
        };
        let found = formulas.compile("SUBTOTAL(109,Sales[Q1])", place).unwrap();
        assert_eq!(
            hex(&found.tokens),
            "1e6d002503000500 01c001c042025801".replace(' ', "")
        );
    }
}
