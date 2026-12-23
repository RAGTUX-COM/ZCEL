//! Text to Columns: the texts of one column split into pieces, each
//! written to a column of its own.
//!
//! What Excel does (Excel 365, run over the cases of
//! `tests/fixtures/text-to-columns.txt`):
//!
//! - Delimited: every character ticked splits, several together count as
//!   one if asked. A piece that begins with the qualifier runs to the
//!   next one (a doubled one is the character itself), and what follows
//!   it up to the delimiter belongs to it as well. Spaces stay. Fixed
//!   widths: the text is cut at the breaks and each piece is trimmed. A
//!   line break outside the qualifiers ends the text.
//! - A General piece is taken as if typed, formulas too, and a minus at
//!   its end makes a number negative. Text is kept as it is in a cell
//!   formatted as text. A date is read in the order chosen, with or
//!   without separators or with a month's name, and what is no date in
//!   that order (or has a time beside it) is taken as General. Two figures
//!   are a month and a day in the orders MDY, MYD and DYM, and a day and a
//!   month in the others.
//! - The Advanced settings say which characters a General number has for
//!   its decimal and thousands separators; a number written with others is
//!   text.
//! - The cells written are the rows of the column by the most pieces any
//!   row has, so those beside a shorter row (or an empty one) are
//!   emptied. Their formats stay.
//! - A cell that holds a number, a boolean or a formula is split by the
//!   text it is edited as; one that does not split keeps what it holds.

use std::borrow::Cow;
use std::fmt;

use super::{Book, SheetEdit};
use crate::{CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, NumberFormat, SheetId};

/// The order of a date's day, month and year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateFields {
    #[default]
    Mdy,
    Dmy,
    Ymd,
    Myd,
    Dym,
    Ydm,
}

impl DateFields {
    /// In the order Excel lists them.
    pub const ALL: [Self; 6] = [
        Self::Mdy,
        Self::Dmy,
        Self::Ymd,
        Self::Myd,
        Self::Dym,
        Self::Ydm,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Mdy => "MDY",
            Self::Dmy => "DMY",
            Self::Ymd => "YMD",
            Self::Myd => "MYD",
            Self::Dym => "DYM",
            Self::Ydm => "YDM",
        }
    }
}

/// How the pieces of a column are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnType {
    #[default]
    General,
    Text,
    Date(DateFields),
    /// Left out: the pieces after it take its place.
    Skip,
}

/// Where a text is split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextSplit {
    Delimited {
        delimiters: Vec<char>,
        /// Delimiters one after the other count as one.
        consecutive: bool,
        qualifier: Option<char>,
    },
    /// At these numbers of characters, in order, none of them 0.
    Fixed(Vec<u32>),
}

/// How the numbers of a text are written: the Advanced settings of the
/// wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextNumbers {
    pub decimal: char,
    pub thousands: char,
    /// A minus at the end makes a number negative.
    pub trailing_minus: bool,
}

impl Default for TextNumbers {
    fn default() -> Self {
        Self {
            decimal: '.',
            thousands: ',',
            trailing_minus: true,
        }
    }
}

impl TextNumbers {
    /// Sets the decimal separator, moving the thousands separator off it
    /// (to a period for a decimal comma, as in German, else a comma).
    pub fn set_decimal(&mut self, decimal: char) {
        self.decimal = decimal;
        if self.thousands == decimal {
            self.thousands = if decimal == ',' { '.' } else { ',' };
        }
    }

    /// Sets the thousands separator, moving the decimal separator off it.
    pub fn set_thousands(&mut self, thousands: char) {
        self.thousands = thousands;
        if self.decimal == thousands {
            self.decimal = if thousands == '.' { ',' } else { '.' };
        }
    }

    /// The input `text` amounts to with these separators, as it is typed
    /// with a decimal point; `None` when it reads as a number only with
    /// the separators it does not have, and is text.
    pub fn typed<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        if (self.decimal, self.thousands) == ('.', ',') {
            return Some(Cow::Borrowed(text));
        }
        // Whether typing it gives a number, not a date.
        let is_number = |text: &str| {
            matches!(
                CellValue::parse_input_with_format(text),
                Some((CellValue::Number(_), format)) if format.as_ref().is_none_or(|f| !f.is_date())
            )
        };
        let mapped: Option<String> = text
            .chars()
            .map(|c| match c {
                _ if c == self.thousands => Some(','),
                _ if c == self.decimal => Some('.'),
                '.' | ',' => None,
                _ => Some(c),
            })
            .collect();
        match mapped {
            Some(mapped) if is_number(&mapped) => Some(Cow::Owned(mapped)),
            _ if text.contains(['.', ',']) && is_number(text) => None,
            _ => Some(Cow::Borrowed(text)),
        }
    }
}

/// What Text to Columns is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextToColumns {
    pub split: TextSplit,
    /// The pieces' types, in order; General for those after the last.
    pub types: Vec<ColumnType>,
    pub numbers: TextNumbers,
    /// The first cell written.
    pub destination: CellRef,
}

/// Why a column cannot be split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextToColumnsError {
    /// The selection is wider than a column.
    OneColumn,
    NoData,
    /// The pieces reach past the sheet's last column or row.
    OffSheet,
}

impl fmt::Display for TextToColumnsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OneColumn => {
                "zcel can convert only one column at a time. The range can be many rows tall but \
                 no more than one column wide. Try again by selecting cells in one column only."
            }
            Self::NoData => "No data was selected to parse.",
            Self::OffSheet => "The columns do not fit on the sheet from that cell.",
        })
    }
}

impl std::error::Error for TextToColumnsError {}

impl TextSplit {
    /// The pieces of `text`.
    pub fn pieces(&self, text: &str) -> Vec<String> {
        match self {
            Self::Delimited {
                delimiters,
                consecutive,
                qualifier,
            } => delimited(text, delimiters, *consecutive, *qualifier),
            Self::Fixed(breaks) => fixed(text, breaks),
        }
    }

    /// What Excel's wizard starts with for `texts`: fixed widths when
    /// blanks stand in line in every text, with the breaks at them, else
    /// delimited by tabs.
    pub fn guess(texts: &[String]) -> Self {
        let delimited = Self::Delimited {
            delimiters: vec!['\t'],
            consecutive: false,
            qualifier: Some('"'),
        };
        if texts.is_empty() || texts.iter().any(|t| t.contains(['\t', ',', ';'])) {
            return delimited;
        }
        match Self::aligned(texts) {
            breaks if breaks.is_empty() => delimited,
            breaks => Self::Fixed(breaks),
        }
    }

    /// The breaks of texts in columns: where a blank begins that every
    /// text has, with something before it and after.
    pub fn aligned(texts: &[String]) -> Vec<u32> {
        let rows: Vec<Vec<char>> = texts
            .iter()
            .map(|t| t.trim_end().chars().collect::<Vec<_>>())
            .filter(|t| !t.is_empty())
            .collect();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let blank = |at: usize| rows.iter().all(|row| row.get(at).is_none_or(|c| *c == ' '));
        (1..width)
            .filter(|&at| blank(at) && !blank(at - 1))
            .filter_map(|at| u32::try_from(at).ok())
            .collect()
    }
}

fn delimited(
    text: &str,
    delimiters: &[char],
    consecutive: bool,
    qualifier: Option<char>,
) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut chars = text.chars().peekable();
    let mut start = true;
    while let Some(c) = chars.next() {
        if start && qualifier == Some(c) {
            while let Some(c) = chars.next() {
                if qualifier != Some(c) {
                    piece.push(c);
                } else if chars.peek() == Some(&c) {
                    chars.next();
                    piece.push(c);
                } else {
                    break;
                }
            }
            start = false;
        } else if matches!(c, '\n' | '\r') {
            break;
        } else if delimiters.contains(&c) {
            pieces.push(std::mem::take(&mut piece));
            while consecutive && chars.peek().is_some_and(|c| delimiters.contains(c)) {
                chars.next();
            }
            start = true;
        } else {
            piece.push(c);
            start = false;
        }
    }
    pieces.push(piece);
    pieces
}

fn fixed(text: &str, breaks: &[u32]) -> Vec<String> {
    let line: Vec<char> = text
        .chars()
        .take_while(|c| !matches!(c, '\n' | '\r'))
        .collect();
    let ends = breaks
        .iter()
        .map(|b| (*b as usize).min(line.len()))
        .chain([line.len()]);
    let mut from = 0;
    ends.map(|end| {
        let piece: String = line[from.min(end)..end].iter().collect();
        from = end;
        piece.trim_matches(' ').to_owned()
    })
    .collect()
}

/// What typing a General piece amounts to: a trailing minus goes first.
fn general_input(piece: &str, numbers: TextNumbers) -> String {
    if piece.starts_with('\'') {
        // The apostrophe is one of the piece's characters.
        return format!("'{piece}");
    }
    if piece.starts_with('=') {
        return piece.to_owned();
    }
    let Some(typed) = numbers.typed(piece) else {
        return format!("'{piece}");
    };
    let Some(rest) = piece
        .trim()
        .strip_suffix('-')
        .map(str::trim_end)
        .filter(|rest| !rest.starts_with(['-', '+']))
    else {
        return typed.into_owned();
    };
    let positive = numbers.typed(rest).filter(|rest| {
        matches!(
            CellValue::parse_input_with_format(rest),
            Some((CellValue::Number(_), format)) if format.as_ref().is_none_or(|f| !f.is_date())
        )
    });
    match positive {
        Some(rest) if numbers.trailing_minus => format!("-{rest}"),
        Some(_) => format!("'{piece}"),
        None => piece.to_owned(),
    }
}

/// `piece` as a date in the order of `fields`, as it is typed (`1/2/2024`),
/// and whether its month was a name.
fn date_input(piece: &str, fields: DateFields) -> Option<(String, bool)> {
    let is_date = |input: &str| {
        matches!(
            CellValue::parse_input_with_format(input),
            Some((CellValue::Number(_), Some(format))) if format.is_date()
        )
    };
    let parts = date_parts(piece.trim())?;
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    if let [a, b] = parts[..] {
        let short = |p: &str| p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit());
        let input = match fields {
            DateFields::Mdy | DateFields::Myd | DateFields::Dym => format!("{a}/{b}"),
            DateFields::Dmy | DateFields::Ymd | DateFields::Ydm => format!("{b}/{a}"),
        };
        return (short(a) && short(b) && is_date(&input)).then_some((input, false));
    }
    let [a, b, c] = parts[..] else {
        return None;
    };
    let month_name = [a, b, c].iter().position(|p| month_named(p).is_some());
    let (year, month, day) = match month_name {
        Some(at) => {
            let month = month_named([a, b, c][at])?;
            let rest: Vec<&str> = (0..3).filter(|i| *i != at).map(|i| [a, b, c][i]).collect();
            let year_first = rest[0].len() == 4
                || (rest[1].len() < 4
                    && matches!(fields, DateFields::Ymd | DateFields::Ydm | DateFields::Myd));
            if year_first {
                (rest[0], month, rest[1])
            } else {
                (rest[1], month, rest[0])
            }
        }
        None => {
            // A year of four figures says where it is.
            let order = match (a.len(), c.len(), fields) {
                (4, _, DateFields::Ydm) => DateFields::Ydm,
                (4, ..) => DateFields::Ymd,
                (_, 4, DateFields::Dmy) => DateFields::Dmy,
                (_, 4, _) => DateFields::Mdy,
                _ => fields,
            };
            let (y, m, d) = match order {
                DateFields::Mdy => (c, a, b),
                DateFields::Dmy => (c, b, a),
                DateFields::Ymd => (a, b, c),
                DateFields::Myd => (b, a, c),
                DateFields::Dym => (b, c, a),
                DateFields::Ydm => (a, c, b),
            };
            (y, m.parse().ok().filter(|_| m.len() <= 2)?, d)
        }
    };
    let year = match (year.len(), year.parse::<u32>().ok()?) {
        (1 | 2, year) if year < 30 => 2000 + year,
        (1 | 2, year) => 1900 + year,
        (4, year) => year,
        _ => return None,
    };
    let day: u32 = day.parse().ok().filter(|_| day.len() <= 2)?;
    let input = format!("{month}/{day}/{year}");
    // Only what typing takes as a date: not the 30th of February.
    is_date(&input).then_some((input, month_name.is_some()))
}

const MONTH_NAMES: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The month an English name, whole or of three letters, is of.
fn month_named(name: &str) -> Option<u32> {
    let name = name.to_lowercase();
    (1..)
        .zip(MONTH_NAMES)
        .find(|(_, month)| *month == name || month[..3] == name)
        .map(|(number, _)| number)
}

/// The three parts of a date: split at its separators and where figures
/// meet letters, or, of six or eight figures run together, by their
/// places (a zero left off the front is put back).
fn date_parts(date: &str) -> Option<Vec<String>> {
    if !date.is_empty() && date.bytes().all(|b| b.is_ascii_digit()) {
        // Where the year is, of eight figures, depends on the order; it
        // is asked for by `run_together`.
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in date.chars() {
        if c.is_ascii_digit() || c.is_alphabetic() {
            let joins = last.is_alphanumeric() && last.is_ascii_digit() == c.is_ascii_digit();
            match parts.last_mut() {
                Some(part) if joins => part.push(c),
                _ => parts.push(c.into()),
            }
        } else if !matches!(c, '/' | '-' | '.' | ' ' | ',') {
            return None;
        }
        last = c;
    }
    Some(parts)
}

/// A date of five, six or eight figures run together, split with `/`.
fn run_together(piece: &str, fields: DateFields) -> Option<String> {
    let piece = piece.trim();
    if !piece.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let padded = match piece.len() {
        5 => format!("0{piece}"),
        6 | 8 => piece.to_owned(),
        _ => return None,
    };
    let year = padded.len() - 4;
    let lengths = match fields {
        DateFields::Mdy | DateFields::Dmy => [2, 2, year],
        DateFields::Ymd | DateFields::Ydm => [year, 2, 2],
        DateFields::Myd | DateFields::Dym => [2, year, 2],
    };
    let (a, rest) = padded.split_at(lengths[0]);
    let (b, c) = rest.split_at(lengths[1]);
    Some(format!("{a}/{b}/{c}"))
}

impl DateFields {
    /// The input that gives `piece` read as a date in this order, and the
    /// format it brings, a month's name for one with a name in it. `None`
    /// when it is no such date.
    pub fn input(self, piece: &str) -> Option<(String, Option<&'static str>)> {
        let spelled = run_together(piece, self);
        date_input(spelled.as_deref().unwrap_or(piece), self)
            .map(|(input, named)| (input, named.then_some("d-mmm-yy")))
    }
}

impl ColumnType {
    /// The input a piece is stored as, and the format it brings: text is
    /// formatted as such, and a date with a month's name shows one.
    fn input(self, piece: &str, numbers: TextNumbers) -> (String, Option<&'static str>) {
        if piece.is_empty() {
            return (String::new(), None);
        }
        match self {
            Self::General => (general_input(piece, numbers), None),
            Self::Text => (format!("'{piece}"), Some("@")),
            Self::Skip => (String::new(), None),
            Self::Date(fields) => fields
                .input(piece)
                .unwrap_or_else(|| (general_input(piece, numbers), None)),
        }
    }
}

impl Book {
    /// The text Text to Columns splits in a cell: what editing it in Excel
    /// shows, a date or a percentage as it is typed.
    pub fn splitting_text(&self, sheet: SheetId, at: CellRef) -> String {
        let input = self.input(sheet, at).unwrap_or_default();
        if let Some(text) = input.strip_prefix('\'') {
            return text.to_owned();
        }
        let shown_as =
            |code: &str, n: f64| NumberFormat::new(code).format_in(n, self.date_system());
        if !self.is_formula(sheet, at)
            && let Some(CellValue::Number(n)) = self.get(sheet, at)
            && let Some(format) = self.format_at(sheet, at)
        {
            if format.is_date() {
                return match (*n >= 1., n.fract() != 0.) {
                    (true, false) => shown_as("m/d/yyyy", *n),
                    (true, true) => shown_as("m/d/yyyy h:mm:ss AM/PM", *n),
                    _ => shown_as("h:mm:ss AM/PM", *n),
                };
            }
            if format.code().contains('%') {
                return format!("{}%", crate::format_general(n * 100.));
            }
        }
        input.into_owned()
    }

    /// The part of `selection` Text to Columns splits: its filled rows.
    pub fn text_to_columns_source(
        &self,
        sheet: SheetId,
        selection: CellRange,
    ) -> Result<CellRange, TextToColumnsError> {
        if selection.cols() > 1 {
            return Err(TextToColumnsError::OneColumn);
        }
        self.values_in(sheet, selection)
            .map(|(at, _)| at.row)
            .fold(None, |rows: Option<(u32, u32)>, row| {
                let (lo, hi) = rows.unwrap_or((row, row));
                Some((lo.min(row), hi.max(row)))
            })
            .map(|(_, last)| {
                CellRange::new(selection.start, CellRef::new(last, selection.start.col))
            })
            .ok_or(TextToColumnsError::NoData)
    }

    /// Plans Text to Columns over `selection`: the cells it writes, and
    /// the edits.
    pub fn text_to_columns_edits(
        &self,
        sheet: SheetId,
        selection: CellRange,
        options: &TextToColumns,
    ) -> Result<(CellRange, Vec<SheetEdit>), TextToColumnsError> {
        let source = self.text_to_columns_source(sheet, selection)?;
        let type_of = |i: usize| options.types.get(i).copied().unwrap_or_default();
        let to = options.destination;
        let mut inputs: Vec<(CellRef, String)> = Vec::new();
        // The cells that get a format, joined down each column.
        let mut formats: Vec<(CellRange, &'static str)> = Vec::new();
        let mut width = 1;
        let mut rows: Vec<Vec<String>> = Vec::new();
        for row in source.start.row..=source.end.row {
            let from = CellRef::new(row, source.start.col);
            let target_row = to.row + (row - source.start.row);
            let pieces = options.split.pieces(&self.splitting_text(sheet, from));
            let whole = pieces.len() == 1
                && type_of(0) == ColumnType::General
                && (self.is_formula(sheet, from)
                    || !matches!(self.get(sheet, from), None | Some(CellValue::Text(_))));
            if whole {
                // Not split, so what it holds is not typed again.
                rows.push(vec![
                    self.input(sheet, from).unwrap_or_default().into_owned(),
                ]);
                continue;
            }
            let mut written = Vec::new();
            for (i, piece) in pieces.iter().enumerate() {
                let kind = type_of(i);
                if kind == ColumnType::Skip {
                    continue;
                }
                let col = to.col + written.len() as u32;
                let at = CellRef::new(target_row, col);
                // A cell already formatted as text keeps what is typed as
                // text.
                let beneath = self.format_at(sheet, at).map(NumberFormat::code);
                let kind = match beneath {
                    Some("@") => ColumnType::Text,
                    _ => kind,
                };
                let (input, format) = kind.input(piece, options.numbers);
                written.push(input);
                // A date's format gives way to one the cell has.
                let Some(code) = format.filter(|code| {
                    *code == "@" || beneath.is_none_or(|beneath| beneath == "General")
                }) else {
                    continue;
                };
                let run = formats.iter_mut().find(|(run, of)| {
                    *of == code && run.start.col == col && run.end.row + 1 == target_row
                });
                match run {
                    Some((run, _)) => run.end.row = target_row,
                    None => formats.push((CellRange::new(at, at), code)),
                }
            }
            width = width.max(written.len());
            rows.push(written);
        }
        let end = CellRef::new(
            to.row + (source.end.row - source.start.row),
            to.col + width as u32 - 1,
        );
        if end.row >= MAX_ROWS || end.col >= MAX_COLS {
            return Err(TextToColumnsError::OffSheet);
        }
        for (row, written) in (to.row..).zip(rows) {
            let mut written = written.into_iter();
            for col in to.col..=end.col {
                let input = written.next().unwrap_or_default();
                let at = CellRef::new(row, col);
                if !input.is_empty() || self.is_occupied(sheet, at) {
                    inputs.push((at, input));
                }
            }
        }
        let mut edits: Vec<SheetEdit> = formats
            .into_iter()
            .map(|(range, code)| SheetEdit::Format(range, NumberFormat::new(code)))
            .collect();
        edits.push(SheetEdit::Inputs(inputs));
        Ok((CellRange::new(to, end), edits))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tool_cases::{S, check, range};
    use super::*;

    fn date(number: &str) -> ColumnType {
        match number {
            "1" => ColumnType::General,
            "2" => ColumnType::Text,
            "9" => ColumnType::Skip,
            n => ColumnType::Date(DateFields::ALL[n.parse::<usize>().unwrap() - 3]),
        }
    }

    fn run(book: &mut Book, on: &str, words: &[&str]) -> Result<crate::BatchUndo, String> {
        assert_eq!(words[0], "TextToColumns");
        let mut words = words.to_vec();
        let mut numbers = TextNumbers::default();
        if let Some(read) = words.last().and_then(|w| w.strip_prefix("read:")) {
            let sign = |name: &str| match name {
                "comma" => ',',
                "period" => '.',
                "space" => ' ',
                _ => '\'',
            };
            let read: Vec<&str> = read.split(',').collect();
            numbers = TextNumbers {
                decimal: sign(read[0]),
                thousands: sign(read[1]),
                trailing_minus: read[2] == "yes",
            };
            words.pop();
        }
        let pairs = |text: &str| -> Vec<(u32, ColumnType)> {
            text.split(',')
                .map(|pair| {
                    let (at, kind) = pair.split_once(':').unwrap();
                    (at.parse().unwrap(), date(kind))
                })
                .collect()
        };
        let (split, types) = if words[2] == "fixed" {
            let breaks = pairs(words[3]);
            (
                TextSplit::Fixed(breaks.iter().skip(1).map(|(at, _)| *at).collect()),
                breaks.iter().map(|(_, kind)| *kind).collect(),
            )
        } else {
            let types = words.get(6).map(|t| pairs(t)).unwrap_or_default();
            let types = types.into_iter().map(|(_, kind)| kind).collect();
            let split = TextSplit::Delimited {
                delimiters: words[5]
                    .split(',')
                    .map(|name| match name {
                        "tab" => '\t',
                        "semicolon" => ';',
                        "comma" => ',',
                        "space" => ' ',
                        other => other.chars().next().unwrap(),
                    })
                    .collect(),
                qualifier: match words[3] {
                    "double" => Some('"'),
                    "single" => Some('\''),
                    _ => None,
                },
                consecutive: words[4] == "true",
            };
            (split, types)
        };
        let options = TextToColumns {
            split,
            types,
            numbers,
            destination: words[1].parse().unwrap(),
        };
        let (_, edits) = book
            .text_to_columns_edits(S, range(on), &options)
            .map_err(|e| e.to_string())?;
        Ok(book.apply_batch(S, edits).unwrap())
    }

    #[test]
    fn the_pieces_are_the_cells_excel_writes() {
        let fixture = include_str!("../../tests/fixtures/text-to-columns.txt");
        assert_eq!(check(fixture, run), 57);
    }

    #[test]
    fn aligned_columns_are_cut_where_their_blanks_begin() {
        let texts = |t: &[&str]| t.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            TextSplit::guess(&texts(&["12  34 5", "ab  cd e"])),
            TextSplit::Fixed(vec![2, 6])
        );
        for other in [&["a,b;c d", "1,2"][..], &["ab cd", "abc d"], &["one"], &[]] {
            let guess = TextSplit::guess(&texts(other));
            assert!(matches!(guess, TextSplit::Delimited { .. }), "{other:?}");
        }
    }
}
