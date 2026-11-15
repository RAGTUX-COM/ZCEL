//! Reading delimited text with the choices Excel's Text Import Wizard
//! offers: the delimiter, the decimal and thousands separators, the order
//! typed dates are in and the file's encoding.
//!
//! Excel's `Workbooks.OpenText` (with `DecimalSeparator`,
//! `ThousandsSeparator` and a `FieldInfo` date order) is the model, as the
//! tests below record: numbers are read with the chosen separators, and a
//! number written with the other ones stays text; a date in the chosen
//! order becomes a date shown as `m/d/yyyy`, Excel's short date on en-US
//! Windows, and one that is not a date in that order is read as typing it
//! would be (so `3/15/2024` is still a date with day-first chosen, as in
//! Excel).

use zcel_core::{Book, CellValue};

use crate::{Error, cell_at, data_input};

/// The order of a typed date's day, month and year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateOrder {
    /// Month, day, year: `3/15/2024`.
    #[default]
    Mdy,
    /// Day, month, year: `15/03/2024`.
    Dmy,
    /// Year, month, day: `2024/03/15`.
    Ymd,
}

impl DateOrder {
    pub const ALL: [Self; 3] = [Self::Mdy, Self::Dmy, Self::Ymd];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mdy => "MDY",
            Self::Dmy => "DMY",
            Self::Ymd => "YMD",
        }
    }
}

/// How a text file's bytes are read: Excel's "File origin".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8 (code page 65001), with or without a byte order mark.
    Utf8,
    /// UTF-16 little-endian (code page 1200), Windows' "Unicode".
    Utf16Le,
    /// UTF-16 big-endian (code page 1201).
    Utf16Be,
    /// Windows-1252 (Western European), Excel's default on en-US Windows.
    Windows1252,
}

impl Encoding {
    pub const ALL: [Self; 4] = [Self::Utf8, Self::Utf16Le, Self::Utf16Be, Self::Windows1252];

    /// The encoding the bytes are most likely in: the one a byte order
    /// mark names, else UTF-8 if they are valid UTF-8, else Windows-1252.
    pub fn detect(bytes: &[u8]) -> Self {
        if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            Self::Utf8
        } else if bytes.starts_with(&[0xFF, 0xFE]) {
            Self::Utf16Le
        } else if bytes.starts_with(&[0xFE, 0xFF]) {
            Self::Utf16Be
        } else {
            match std::str::from_utf8(bytes) {
                Ok(_) => Self::Utf8,
                // Cut short in a character: the start of a file read in part.
                Err(e) if e.error_len().is_none() => Self::Utf8,
                Err(_) => Self::Windows1252,
            }
        }
    }

    /// The name the import prompt shows, with Excel's code page number.
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "65001: Unicode (UTF-8)",
            Self::Utf16Le => "1200: Unicode (UTF-16 LE)",
            Self::Utf16Be => "1201: Unicode (UTF-16 BE)",
            Self::Windows1252 => "1252: Western European (Windows)",
        }
    }

    /// The text of `bytes` read in this encoding, without its byte order
    /// mark. Bytes that are not valid in it become U+FFFD.
    pub fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Utf8 => {
                let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
                String::from_utf8_lossy(rest).into_owned()
            }
            Self::Utf16Le | Self::Utf16Be => {
                let big = self == Self::Utf16Be;
                let bom: &[u8] = if big { &[0xFE, 0xFF] } else { &[0xFF, 0xFE] };
                let rest = bytes.strip_prefix(bom).unwrap_or(bytes);
                let units = rest.chunks(2).map(|pair| {
                    let (a, b) = (pair[0], pair.get(1).copied().unwrap_or(0));
                    if big {
                        u16::from_be_bytes([a, b])
                    } else {
                        u16::from_le_bytes([a, b])
                    }
                });
                char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect()
            }
            Self::Windows1252 => bytes.iter().map(|&b| crate::windows_1252(b)).collect(),
        }
    }
}

/// The choices of the import prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportOptions {
    pub delimiter: char,
    /// The decimal separator: `.` or `,`.
    pub decimal: char,
    /// The thousands separator, which must differ from the decimal one.
    pub thousands: char,
    pub date_order: DateOrder,
    pub encoding: Encoding,
}

impl Default for ImportOptions {
    /// Comma-separated UTF-8 as en-US Excel reads it.
    fn default() -> Self {
        Self {
            delimiter: ',',
            decimal: '.',
            thousands: ',',
            date_order: DateOrder::Mdy,
            encoding: Encoding::Utf8,
        }
    }
}

/// The delimiters the prompt offers, with their names.
pub const DELIMITERS: [(char, &str); 5] = [
    (',', "Comma"),
    (';', "Semicolon"),
    ('\t', "Tab"),
    ('|', "Pipe"),
    (' ', "Space"),
];

/// The thousands separators the prompt offers, with their names.
pub const THOUSANDS: [(char, &str); 4] = [
    (',', "Comma"),
    ('.', "Period"),
    (' ', "Space"),
    ('\'', "Apostrophe"),
];

impl ImportOptions {
    /// What the prompt starts with for `bytes`: the encoding and the
    /// delimiter they appear to use, en-US numbers and dates.
    pub fn detect(bytes: &[u8]) -> Self {
        let encoding = Encoding::detect(bytes);
        let delimiter = crate::detect_delimiter(&encoding.decode(head(bytes)));
        Self {
            delimiter,
            encoding,
            ..Self::default()
        }
    }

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
}

/// The start of a file, enough for detecting and previewing it.
fn head(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.len().min(64 * 1024)]
}

/// Whether the bytes start with a UTF-8 byte order mark, as Excel's "CSV
/// UTF-8" files do.
pub fn has_utf8_bom(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xEF, 0xBB, 0xBF])
}

/// Reads a delimited file's bytes into a one-sheet book with `options`.
pub fn read(bytes: &[u8], options: &ImportOptions) -> Result<Book, Error> {
    read_text(&options.encoding.decode(bytes), options)
}

/// Reads delimited text into a one-sheet book with `options`, every field
/// as data, never as a formula.
pub fn read_text(text: &str, options: &ImportOptions) -> Result<Book, Error> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits = Vec::new();
    for (row, fields) in zcel_core::delimited::parse(text, options.delimiter)
        .into_iter()
        .enumerate()
    {
        for (col, field) in fields.into_iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            let at = cell_at(row, col).ok_or(Error::TooLarge)?;
            edits.push((sheet, at, field_input(&field, options)));
        }
    }
    book.apply(&edits);
    Ok(book)
}

/// The first `rows` lines of the file as the cells they would become,
/// shown as the sheet would show them, for the prompt's preview.
pub fn preview(bytes: &[u8], options: &ImportOptions, rows: usize) -> Vec<Vec<String>> {
    let text = options.encoding.decode(head(bytes));
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // Whole lines only: the last one read may have been cut short.
    let lines: Vec<&str> = text.split_inclusive('\n').take(rows).collect();
    let Ok(book) = read_text(&lines.concat(), options) else {
        return Vec::new();
    };
    let sheet = book.first_sheet();
    let Some(used) = book.used_range(sheet) else {
        return Vec::new();
    };
    (0..=used.end.row)
        .map(|row| {
            (0..=used.end.col)
                .map(|col| {
                    book.display(sheet, zcel_core::CellRef::new(row, col))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// The input a field is stored as: a date in the chosen order, a number
/// with the chosen separators, or else what typing it would give, except
/// that text which only typing en-US numbers would make a number stays
/// text.
pub fn field_input(field: &str, options: &ImportOptions) -> String {
    if let Some(date) = date_input(field.trim(), options.date_order) {
        return date;
    }
    let is_number = |s: &str| matches!(CellValue::parse_input(s), Some(CellValue::Number(_)));
    let mapped = en_us_number(field, options);
    if let Some(mapped) = &mapped
        && is_number(mapped)
    {
        return data_input(mapped);
    }
    if mapped.as_deref() != Some(field) && is_number(field) {
        // `1.5` with a decimal comma: Excel keeps it as text.
        return format!("'{field}");
    }
    data_input(field)
}

/// `field` with the chosen separators turned into en-US ones, or `None`
/// when it has a `.` or `,` that is neither.
fn en_us_number(field: &str, options: &ImportOptions) -> Option<String> {
    field
        .chars()
        .map(|c| {
            if c == options.thousands {
                Some(',')
            } else if c == options.decimal {
                Some('.')
            } else if matches!(c, '.' | ',') {
                None
            } else {
                Some(c)
            }
        })
        .collect()
}

/// A date of three numbers split by `/`, `-` or `.` in `order` (or with
/// a four-digit year first, whatever the order) as input typing gives a
/// date with Excel's short date format, `m/d/yyyy`. Two-digit years are
/// 1930 to 2029, as Excel takes them.
fn date_input(field: &str, order: DateOrder) -> Option<String> {
    let sep = field.chars().find(|c| matches!(c, '/' | '-' | '.'))?;
    let parts: Vec<&str> = field.split(sep).collect();
    let [a, b, c] = parts[..] else {
        return None;
    };
    if [a, b, c]
        .iter()
        .any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (y, m, d) = if a.len() == 4 {
        (a, b, c)
    } else {
        match order {
            DateOrder::Mdy => (c, a, b),
            DateOrder::Dmy => (c, b, a),
            DateOrder::Ymd => (a, b, c),
        }
    };
    if m.len() > 2 || d.len() > 2 || y.len() == 3 {
        return None;
    }
    let year: u32 = y.parse().ok()?;
    let year = match y.len() {
        1 | 2 if year < 30 => 2000 + year,
        1 | 2 => 1900 + year,
        _ => year,
    };
    let (month, day): (u32, u32) = (m.parse().ok()?, d.parse().ok()?);
    let input = format!("{month}/{day}/{year}");
    matches!(CellValue::parse_input(&input), Some(CellValue::Number(_))).then_some(input)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use zcel_core::{Book, CellRef, CellValue};

    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/delimited")
            .join(name);
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// What a cell holds and shows, by its A1 name.
    fn cell(book: &Book, a1: &str) -> (Option<CellValue>, String) {
        let sheet = book.first_sheet();
        let at: CellRef = a1.parse().unwrap();
        (
            book.get(sheet, at).cloned(),
            book.display(sheet, at).unwrap_or_default(),
        )
    }

    fn number(n: f64) -> Option<CellValue> {
        Some(CellValue::Number(n))
    }

    fn text(s: &str) -> Option<CellValue> {
        Some(CellValue::Text(s.to_owned()))
    }

    /// The day-first, decimal-comma file read as Excel 365 for Windows
    /// read it through `Workbooks.OpenText` with `Semicolon`,
    /// `DecimalSeparator:=","`, `ThousandsSeparator:="."` and column C
    /// as `xlDMYFormat` (2026-11-15).
    #[test]
    fn day_first_dates_and_decimal_commas_read_as_excel_reads_them() {
        let bytes = fixture("dmy-semicolon.txt");
        let options = ImportOptions::detect(&bytes);
        assert_eq!(options.delimiter, ';');
        let options = ImportOptions {
            decimal: ',',
            thousands: '.',
            date_order: DateOrder::Dmy,
            ..options
        };
        let book = read(&bytes, &options).unwrap();
        // 2024-03-15 is serial 45366, 2024-02-01 is 45323.
        for (a1, want) in [
            ("B2", (number(1.5), "1.5")),
            ("B3", (number(-2.25), "-2.25")),
            ("B4", (number(3.), "3")),
            // A period is not this file's decimal point.
            ("B5", (text("1.5"), "1.5")),
            ("B6", (text("1 234,5"), "1 234,5")),
            ("D2", (number(1234.), "1,234")),
            ("D3", (number(1_234_567.), "1,234,567")),
            ("D5", (number(1.5), "1.5")),
            ("D8", (text("1.23"), "1.23")),
            ("D9", (text("12.34.5"), "12.34.5")),
        ] {
            assert_eq!(cell(&book, a1), (want.0, want.1.to_owned()), "{a1}");
        }
        for (a1, serial, shown) in [
            ("C2", 45366., "3/15/2024"),
            ("C3", 45323., "2/1/2024"),
            ("C4", 45291., "12/31/2023"),
            // Not a day-first date: Excel reads it month first.
            ("C5", 45366., "3/15/2024"),
            ("C6", 45366., "3/15/2024"),
            ("C7", 45366., "3/15/2024"),
            ("C8", 45366., "3/15/2024"),
            ("C10", 45366., "3/15/2024"),
        ] {
            assert_eq!(cell(&book, a1), (number(serial), shown.to_owned()), "{a1}");
        }
        assert_eq!(cell(&book, "B8").0, number(0.125));
        // With a time, Excel keeps the field as text.
        assert_eq!(cell(&book, "C9").0, text("15/03/2024 10:30"));
    }

    /// The same file read month first, with en-US separators, as Excel
    /// read it with `xlMDYFormat` and `DecimalSeparator:="."`.
    #[test]
    fn month_first_leaves_day_first_dates_and_decimal_commas_as_text() {
        let bytes = fixture("dmy-semicolon.txt");
        let options = ImportOptions::detect(&bytes);
        let book = read(&bytes, &options).unwrap();
        for (a1, want) in [
            ("B2", text("1,5")),
            ("B3", text("-2,25")),
            ("B5", number(1.5)),
            ("C2", text("15/03/2024")),
            ("C3", number(45293.)),
            ("C4", text("31/12/2023")),
            ("C5", number(45366.)),
            ("C6", number(45366.)),
            ("C8", text("15/03/24")),
            ("D2", number(1.234)),
            ("D5", text("1,5")),
            ("D8", number(1.23)),
        ] {
            assert_eq!(cell(&book, a1).0, want, "{a1}");
        }
    }

    #[test]
    fn year_first_dates_read_in_that_order() {
        let options = ImportOptions {
            date_order: DateOrder::Ymd,
            ..ImportOptions::default()
        };
        let book = read_text("2024/03/15,24.3.15,2024-3-15\n", &options).unwrap();
        for a1 in ["A1", "B1", "C1"] {
            assert_eq!(
                cell(&book, a1),
                (number(45366.), "3/15/2024".into()),
                "{a1}"
            );
        }
    }

    #[test]
    fn space_and_apostrophe_thousands_group_digits() {
        let options = ImportOptions {
            delimiter: ';',
            decimal: ',',
            thousands: ' ',
            ..ImportOptions::default()
        };
        let book = read_text("1 234,5;1.5;007\n", &options).unwrap();
        assert_eq!(cell(&book, "A1").0, number(1234.5));
        assert_eq!(cell(&book, "B1").0, text("1.5"));
        assert_eq!(cell(&book, "C1").0, text("007"), "leading zeros stay");
        let options = ImportOptions {
            thousands: '\'',
            ..ImportOptions::default()
        };
        let book = read_text("1'234.5\n", &options).unwrap();
        assert_eq!(cell(&book, "A1").0, number(1234.5));
    }

    #[test]
    fn the_encoding_chosen_reads_the_bytes() {
        let bytes = fixture("latin1-comma.csv");
        let options = ImportOptions::detect(&bytes);
        assert_eq!(options.encoding, Encoding::Windows1252);
        let book = read(&bytes, &options).unwrap();
        assert_eq!(cell(&book, "A1").0, text("caf\u{e9}"));
        assert_eq!(cell(&book, "B1").0, text("\u{20ac}"));
        // Read as UTF-8, the bytes are not characters.
        let utf8 = ImportOptions {
            encoding: Encoding::Utf8,
            ..options
        };
        assert_eq!(
            cell(&read(&bytes, &utf8).unwrap(), "A1").0,
            text("caf\u{fffd}")
        );
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("a;b\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let options = ImportOptions::detect(&utf16);
        assert_eq!(
            (options.encoding, options.delimiter),
            (Encoding::Utf16Le, ';')
        );
        assert_eq!(cell(&read(&utf16, &options).unwrap(), "B1").0, text("b"));
    }

    #[test]
    fn choosing_a_decimal_separator_moves_the_thousands_one_off_it() {
        let mut options = ImportOptions::default();
        options.set_decimal(',');
        assert_eq!((options.decimal, options.thousands), (',', '.'));
        options.set_thousands(',');
        assert_eq!((options.decimal, options.thousands), ('.', ','));
        options.set_thousands(' ');
        assert_eq!((options.decimal, options.thousands), ('.', ' '));
    }

    #[test]
    fn the_preview_shows_the_first_lines_as_cells() {
        let bytes = fixture("dmy-semicolon.txt");
        let options = ImportOptions {
            decimal: ',',
            thousands: '.',
            date_order: DateOrder::Dmy,
            ..ImportOptions::detect(&bytes)
        };
        let rows = preview(&bytes, &options, 3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], ["name", "amount", "when", "count"]);
        assert_eq!(rows[1], ["a", "1.5", "3/15/2024", "1,234"]);
    }

    #[test]
    fn fields_are_never_formulas() {
        let book = read_text("=1+1,@SUM(A1)\n", &ImportOptions::default()).unwrap();
        assert_eq!(cell(&book, "A1").0, text("=1+1"));
        assert!(!book.has_formulas(book.first_sheet()));
    }

    /// Excel 365's "CSV UTF-8" (`xlCSVUTF8`, 62) starts the file with
    /// EF BB BF and writes `café` as UTF-8; its plain "CSV" (6) writes
    /// the system code page, E9 for the é (2026-11-15). zcel writes UTF-8
    /// either way, with the mark when asked.
    #[test]
    fn a_csv_saved_with_a_byte_order_mark_starts_with_one_as_excel_csv_utf8_does() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.apply(&[
            (sheet, "A1".parse().unwrap(), "caf\u{e9}".to_owned()),
            (sheet, "B1".parse().unwrap(), "1.5".to_owned()),
        ]);
        let path = dir.path().join("utf8.csv");
        let bom = crate::SaveOptions { utf8_bom: true };
        crate::save_with(&book, sheet, &path, None, bom).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes, b"\xEF\xBB\xBFcaf\xC3\xA9,1.5\r\n");
        assert!(has_utf8_bom(&bytes));
        crate::save(&book, sheet, &path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"caf\xC3\xA9,1.5\r\n");
        let again = crate::load(&path).unwrap().book;
        assert_eq!(cell(&again, "A1").0, text("caf\u{e9}"));
    }
}
