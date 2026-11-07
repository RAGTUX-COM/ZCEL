//! Reading and writing workbooks as CSV or xlsx.
//!
//! zcel has a single sheet, so xlsx files are read from their first
//! worksheet. CSV holds values only: saving writes what cells display, and
//! loading treats every field as data, never as a formula.

use std::fmt;
use std::path::Path;

use calamine::{Data, Reader};
use rust_xlsxwriter::{Format as CellStyle, Formula, Workbook};
use std::collections::HashMap;

use zcel_core::{
    CellError, CellRef, CellValue, MAX_COLS, MAX_ROWS, NumberFormat, Sheet, delimited, formula,
};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The xlsx reader or writer failed.
    Xlsx(String),
    /// The file has no worksheet to read.
    NoWorksheet,
    /// The data does not fit in a sheet.
    TooLarge,
    /// The file extension is not one we read or write.
    UnsupportedFormat(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Xlsx(e) => write!(f, "xlsx: {e}"),
            Self::NoWorksheet => f.write_str("the workbook has no worksheets"),
            Self::TooLarge => write!(
                f,
                "the data does not fit in {MAX_ROWS} rows by {MAX_COLS} columns"
            ),
            Self::UnsupportedFormat(ext) => write!(f, "unsupported file type \"{ext}\""),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<calamine::Error> for Error {
    fn from(e: calamine::Error) -> Self {
        Self::Xlsx(e.to_string())
    }
}

impl From<rust_xlsxwriter::XlsxError> for Error {
    fn from(e: rust_xlsxwriter::XlsxError) -> Self {
        Self::Xlsx(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Xlsx,
}

impl Format {
    /// The format implied by a file's extension.
    pub fn from_path(path: &Path) -> Result<Self, Error> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "csv" => Ok(Self::Csv),
            "xlsx" | "xlsm" => Ok(Self::Xlsx),
            _ => Err(Error::UnsupportedFormat(ext)),
        }
    }
}

/// Reads a CSV or xlsx file, chosen by extension.
pub fn load(path: &Path) -> Result<Sheet, Error> {
    match Format::from_path(path)? {
        Format::Csv => {
            let bytes = std::fs::read(path)?;
            read_csv(&String::from_utf8_lossy(&bytes))
        }
        Format::Xlsx => read_xlsx(path),
    }
}

/// Writes a CSV or xlsx file, chosen by extension.
pub fn save(sheet: &Sheet, path: &Path) -> Result<(), Error> {
    match Format::from_path(path)? {
        Format::Csv => Ok(std::fs::write(path, write_csv(sheet))?),
        Format::Xlsx => write_xlsx(sheet, path),
    }
}

/// Parses CSV text into a sheet, treating every field as data.
pub fn read_csv(text: &str) -> Result<Sheet, Error> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut edits = Vec::new();
    for (row, fields) in delimited::parse(text, ',').into_iter().enumerate() {
        for (col, field) in fields.into_iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            let at = cell_at(row, col).ok_or(Error::TooLarge)?;
            edits.push((at, data_input(&field)));
        }
    }
    let mut sheet = Sheet::new();
    sheet.apply(&edits);
    Ok(sheet)
}

/// The displayed values of the used range, as CSV with CRLF line endings.
pub fn write_csv(sheet: &Sheet) -> String {
    let Some(used) = sheet.used_range() else {
        return String::new();
    };
    let mut text = delimited::write(
        (used.start.row..=used.end.row).map(|row| {
            (used.start.col..=used.end.col)
                .map(move |col| sheet.display(CellRef::new(row, col)).unwrap_or_default())
        }),
        ',',
        "\r\n",
    );
    text.push_str("\r\n");
    text
}

fn read_xlsx(path: &Path) -> Result<Sheet, Error> {
    let mut workbook = calamine::open_workbook_auto(path)?;
    let name = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or(Error::NoWorksheet)?;
    let values = workbook.worksheet_range(&name)?;
    let formulas = workbook.worksheet_formula(&name)?;

    // Cached values first; formulas we can parse then replace them.
    let mut edits = Vec::new();
    if let Some((row0, col0)) = values.start() {
        for (r, c, data) in values.used_cells() {
            let at = cell_at(row0 as usize + r, col0 as usize + c).ok_or(Error::TooLarge)?;
            if let Some(input) = data_to_input(data) {
                edits.push((at, input));
            }
        }
    }
    if let Some((row0, col0)) = formulas.start() {
        for (r, c, text) in formulas.used_cells() {
            let src = text.replace("_xlfn.", "");
            if src.is_empty() || formula::parse(&src).is_err() {
                continue;
            }
            let at = cell_at(row0 as usize + r, col0 as usize + c).ok_or(Error::TooLarge)?;
            edits.push((at, format!("={src}")));
        }
    }
    let mut sheet = Sheet::new();
    sheet.apply(&edits);
    Ok(sheet)
}

fn write_xlsx(sheet: &Sheet, path: &Path) -> Result<(), Error> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    let mut styles: HashMap<String, CellStyle> = HashMap::new();
    if let Some(used) = sheet.used_range() {
        for (at, input) in sheet.inputs_in(used) {
            // MAX_COLS is 16 384, so every column fits in a u16.
            let (row, col) = (at.row, at.col as u16);
            let value = sheet.get(at);
            let format = match sheet.format_at(at) {
                Some(f) => styles
                    .entry(f.code().to_owned())
                    .or_insert_with(|| CellStyle::new().set_num_format(f.code()))
                    .clone(),
                None => CellStyle::new(),
            };
            match input.strip_prefix('=') {
                Some(src) if sheet.is_formula(at) => {
                    let mut f = Formula::new(format!("={}", formula::canonical(src)));
                    if let Some(v) = value {
                        f = f.set_result(v.to_string());
                    }
                    worksheet.write_formula_with_format(row, col, f, &format)?;
                }
                _ => match value {
                    Some(CellValue::Number(n)) => {
                        worksheet.write_number_with_format(row, col, *n, &format)?;
                    }
                    Some(CellValue::Bool(b)) => {
                        worksheet.write_boolean_with_format(row, col, *b, &format)?;
                    }
                    Some(CellValue::Text(s)) => {
                        worksheet.write_string_with_format(row, col, s, &format)?;
                    }
                    // Error constants are rare; keep them readable as text.
                    Some(CellValue::Error(e)) => {
                        worksheet.write_string(row, col, e.to_string())?;
                    }
                    None => {}
                },
            }
        }
    }
    workbook.save(path)?;
    Ok(())
}

fn cell_at(row: usize, col: usize) -> Option<CellRef> {
    let row = u32::try_from(row).ok().filter(|r| *r < MAX_ROWS)?;
    let col = u32::try_from(col).ok().filter(|c| *c < MAX_COLS)?;
    Some(CellRef::new(row, col))
}

/// Input that stores `text` as data: numbers, booleans and error names stay
/// as they would be typed, while anything that would turn into a formula or
/// lose a leading `'` is forced to text.
fn data_input(text: &str) -> String {
    if text.starts_with(['=', '\'']) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// Input that reproduces an xlsx cell value, keeping text as text.
fn data_to_input(data: &Data) -> Option<String> {
    Some(match data {
        Data::Empty => return None,
        Data::Int(n) => n.to_string(),
        Data::Float(n) => n.to_string(),
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        // Dates come back as input that implies a date or time format.
        Data::DateTime(d) if d.is_datetime() => {
            let serial = d.as_f64();
            let code = match (serial >= 1., serial.fract() != 0.) {
                (true, false) => "yyyy-mm-dd",
                (true, true) => "yyyy-mm-dd h:mm:ss",
                (false, _) => "h:mm:ss",
            };
            NumberFormat::new(code).format(serial)
        }
        Data::DateTime(d) => d.as_f64().to_string(),
        Data::Error(e) => error_name(e).to_string(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => {
            let is_text = CellValue::parse_input(s) == Some(CellValue::Text(s.clone()));
            if is_text && !s.starts_with('=') {
                s.clone()
            } else {
                format!("'{s}")
            }
        }
    })
}

fn error_name(e: &calamine::CellErrorType) -> CellError {
    use calamine::CellErrorType as E;
    match e {
        E::Div0 => CellError::Div0,
        E::Name => CellError::Name,
        E::Num => CellError::Num,
        E::Ref => CellError::Ref,
        E::Value => CellError::Value,
        E::NA | E::Null | E::GettingData => CellError::NA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn sample() -> Sheet {
        let mut sheet = Sheet::new();
        for (cell, input) in [
            ("A1", "Item"),
            ("B1", "Qty"),
            ("A2", "Apples, red"),
            ("B2", "3"),
            ("C2", "=b2*2"),
            ("D2", "=CONCAT(A2, \"!\")"),
            ("A3", "'007"),
            ("B3", "TRUE"),
            ("C3", "=1/0"),
            ("E5", "0.1"),
            ("F1", "2026-11-07"),
            ("F2", "12.5%"),
            ("F3", "14:30"),
        ] {
            sheet.set_input(at(cell), input).unwrap();
        }
        sheet
    }

    #[test]
    fn csv_writes_displayed_values() {
        assert_eq!(
            write_csv(&sample()),
            "Item,Qty,,,,2026-11-07\r\n\
             \"Apples, red\",3,6,\"Apples, red!\",,12.50%\r\n\
             007,TRUE,#DIV/0!,,,14:30\r\n\
             ,,,,,\r\n\
             ,,,,0.1,\r\n"
        );
        assert_eq!(write_csv(&Sheet::new()), "");
    }

    #[test]
    fn csv_reads_fields_as_data() {
        let sheet = read_csv("\u{feff}a,1,=1+1\r\n'x,TRUE,\"q,\"\"\"\n").unwrap();
        assert_eq!(sheet.get(at("B1")), Some(&CellValue::Number(1.0)));
        assert_eq!(sheet.get(at("C1")), Some(&CellValue::Text("=1+1".into())));
        assert!(!sheet.is_formula(at("C1")));
        assert_eq!(sheet.get(at("A2")), Some(&CellValue::Text("'x".into())));
        assert_eq!(sheet.get(at("B2")), Some(&CellValue::Bool(true)));
        assert_eq!(sheet.get(at("C2")), Some(&CellValue::Text("q,\"".into())));
        assert_eq!(sheet.len(), 6);
    }

    #[test]
    fn csv_rejects_too_many_columns() {
        let wide = ",".repeat(MAX_COLS as usize) + "x";
        assert!(matches!(read_csv(&wide), Err(Error::TooLarge)));
    }

    #[test]
    fn xlsx_round_trips_values_and_formulas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        save(&sample(), &path).unwrap();
        let sheet = load(&path).unwrap();

        assert_eq!(sheet.input(at("A2")), Some("Apples, red"));
        assert_eq!(sheet.get(at("B2")), Some(&CellValue::Number(3.0)));
        // Formulas come back upper-cased, and are recalculated on load.
        assert_eq!(sheet.input(at("C2")), Some("=B2*2"));
        assert_eq!(sheet.get(at("C2")), Some(&CellValue::Number(6.0)));
        assert_eq!(sheet.input(at("D2")), Some("=CONCAT(A2, \"!\")"));
        assert_eq!(sheet.input(at("A3")), Some("'007"));
        assert_eq!(sheet.get(at("B3")), Some(&CellValue::Bool(true)));
        assert_eq!(
            sheet.get(at("C3")),
            Some(&CellValue::Error(CellError::Div0))
        );
        assert_eq!(sheet.get(at("E5")), Some(&CellValue::Number(0.1)));
        // Dates and times keep their meaning; other formats are not read back.
        assert_eq!(sheet.display(at("F1")).as_deref(), Some("2026-11-07"));
        assert_eq!(sheet.display(at("F3")).as_deref(), Some("14:30:00"));
        assert_eq!(sheet.get(at("F2")), Some(&CellValue::Number(0.125)));
        assert_eq!(sheet.len(), sample().len());
    }

    #[test]
    fn csv_round_trips_through_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.CSV");
        save(&sample(), &path).unwrap();
        let sheet = load(&path).unwrap();
        assert_eq!(sheet.get(at("C2")), Some(&CellValue::Number(6.0)));
        assert!(
            !sheet.is_formula(at("C2")),
            "CSV keeps values, not formulas"
        );
    }

    #[test]
    fn unknown_extensions_are_rejected() {
        assert!(matches!(
            load(Path::new("notes.txt")),
            Err(Error::UnsupportedFormat(ext)) if ext == "txt"
        ));
    }
}
