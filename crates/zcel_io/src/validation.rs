//! Data validation rules in xlsx worksheets: `<dataValidations>`, and the
//! `x14:dataValidations` extension Excel writes for rules whose formulas
//! read other sheets. calamine does not expose either, so they are read
//! from the worksheet parts.

use std::collections::HashMap;
use std::io::BufRead;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use rust_xlsxwriter::{
    DataValidation as XlsxValidation, DataValidationErrorStyle, DataValidationRule, Formula,
    Worksheet, XlsxError,
};
use zcel_core::validation::{ErrorStyle, ValidationKind, ValidationOp};
use zcel_core::{Book, CellRange, CellRef, DataValidation, MAX_COLS, MAX_ROWS, SheetId, formula};

use crate::archive::Archive;
use crate::layout::attributes;
use crate::report::{LoadReport, NotUnderstood};

/// Longest alert and input titles Excel accepts, in UTF-16 units.
const MAX_TITLE: usize = 32;
/// Longest alert and input messages Excel accepts, in UTF-16 units.
const MAX_MESSAGE: usize = 255;

/// A rule as a worksheet has it: formulas are written for the first cell
/// of the first range.
#[derive(Debug, Clone, PartialEq)]
pub struct FileValidation {
    pub ranges: Vec<CellRange>,
    pub validation: DataValidation,
}

/// Every worksheet's rules, by sheet name, or `None` if the package
/// cannot be read.
pub(crate) fn read_validations(archive: &Archive) -> Option<HashMap<String, Vec<FileValidation>>> {
    let workbook = archive.read_entry("xl/workbook.xml")?;
    let rels = archive.read_entry("xl/_rels/workbook.xml.rels")?;
    let targets: HashMap<String, String> = elements(&rels, "Relationship")
        .into_iter()
        .filter_map(|mut a| Some((a.remove("Id")?, a.remove("Target")?)))
        .collect();
    let mut out = HashMap::new();
    for sheet in elements(&workbook, "sheet") {
        let Some(name) = sheet.get("name") else {
            continue;
        };
        let Some(target) = sheet
            .iter()
            .find(|(k, _)| k.ends_with(":id"))
            .and_then(|(_, id)| targets.get(id))
        else {
            continue;
        };
        let entry = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("xl/{target}"),
        };
        let Some(xml) = archive.read_entry(&entry) else {
            continue;
        };
        let rules = sheet_validations(xml.as_bytes());
        if !rules.is_empty() {
            out.insert(name.clone(), rules);
        }
    }
    Some(out)
}

/// Adds the rules read from the package to the book's sheets (`sheets`
/// pairs each sheet's name in the file with its id). Rules whose formulas
/// we cannot parse, such as references to other workbooks, are left out
/// and reported.
pub(crate) fn load(
    archive: &Archive,
    book: &mut Book,
    sheets: &[(String, SheetId)],
    report: &mut LoadReport,
) {
    let Some(mut rules) = read_validations(archive) else {
        report.unreadable("data validation");
        return;
    };
    for (name, sheet) in sheets {
        let mut skipped = 0;
        for rule in rules.remove(name).unwrap_or_default() {
            // Formulas are relative to the top-left corner of the rule's
            // cells, as Excel writes them (not to its first range's).
            let kept = !rule.ranges.is_empty()
                && book
                    .set_validation(*sheet, &rule.ranges, corner(&rule.ranges), rule.validation)
                    .is_ok();
            if !kept {
                skipped += 1;
            }
        }
        report.not_understood(NotUnderstood::Validations, Some(name), skipped);
    }
}

/// Attributes of every element named `tag` in `xml`.
fn elements(xml: &str, tag: &str) -> Vec<HashMap<String, String>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == tag => {
                out.push(attributes(&e));
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// Which text of a rule is being read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Formula1,
    Formula2,
    Sqref,
}

/// A rule being read: its settings, sqref and formula texts.
struct Open {
    validation: DataValidation,
    sqref: String,
    part: Option<Part>,
}

/// The rules of one worksheet part, in both the main and the x14 form.
fn sheet_validations(source: impl BufRead) -> Vec<FileValidation> {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    loop {
        let event = reader.read_event_into(&mut buf);
        match event {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "dataValidation" => {
                open = Some(start_rule(&e));
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "dataValidation" => {
                out.extend(finish(start_rule(&e)));
            }
            Ok(Event::Start(e)) => {
                if let Some(rule) = &mut open {
                    match e.local_name().as_ref() {
                        "formula1" => rule.part = Some(Part::Formula1),
                        "formula2" => rule.part = Some(Part::Formula2),
                        "sqref" => rule.part = Some(Part::Sqref),
                        _ => {}
                    }
                }
            }
            Ok(Event::Text(t)) => push_text(&mut open, &t.xml10_content()),
            Ok(Event::GeneralRef(r)) => {
                let text = if let Ok(Some(c)) = r.resolve_char_ref() {
                    Some(c.to_string())
                } else {
                    resolve_predefined_entity(&r.xml10_content()).map(str::to_owned)
                };
                if let Some(text) = text {
                    push_text(&mut open, &text);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "dataValidation" => out.extend(open.take().and_then(finish)),
                "formula1" | "formula2" | "sqref" => {
                    if let Some(rule) = &mut open {
                        rule.part = None;
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
        buf.clear();
    }
}

fn push_text(open: &mut Option<Open>, text: &str) {
    let Some(rule) = open else {
        return;
    };
    match rule.part {
        Some(Part::Formula1) => rule.validation.formula1.push_str(text),
        Some(Part::Formula2) => rule.validation.formula2.push_str(text),
        Some(Part::Sqref) => rule.sqref.push_str(text),
        None => {}
    }
}

fn start_rule(e: &BytesStart<'_>) -> Open {
    let a = attributes(e);
    let get = |k: &str| a.get(k).map(String::as_str);
    let flag = |k: &str| matches!(get(k), Some("1" | "true"));
    let text = |k: &str| get(k).unwrap_or_default().to_owned();
    let validation = DataValidation {
        kind: match get("type") {
            Some("whole") => ValidationKind::WholeNumber,
            Some("decimal") => ValidationKind::Decimal,
            Some("list") => ValidationKind::List,
            Some("date") => ValidationKind::Date,
            Some("time") => ValidationKind::Time,
            Some("textLength") => ValidationKind::TextLength,
            Some("custom") => ValidationKind::Custom,
            _ => ValidationKind::Any,
        },
        op: match get("operator") {
            Some("notBetween") => ValidationOp::NotBetween,
            Some("equal") => ValidationOp::Equal,
            Some("notEqual") => ValidationOp::NotEqual,
            Some("greaterThan") => ValidationOp::Greater,
            Some("lessThan") => ValidationOp::Less,
            Some("greaterThanOrEqual") => ValidationOp::GreaterOrEqual,
            Some("lessThanOrEqual") => ValidationOp::LessOrEqual,
            _ => ValidationOp::Between,
        },
        formula1: String::new(),
        formula2: String::new(),
        ignore_blank: flag("allowBlank"),
        // Despite its name, this attribute hides the dropdown.
        in_cell_dropdown: !flag("showDropDown"),
        show_input: flag("showInputMessage"),
        input_title: text("promptTitle"),
        input_message: text("prompt"),
        show_error: flag("showErrorMessage"),
        error_style: match get("errorStyle") {
            Some("warning") => ErrorStyle::Warning,
            Some("information") => ErrorStyle::Information,
            _ => ErrorStyle::Stop,
        },
        error_title: text("errorTitle"),
        error_message: text("error"),
    };
    Open {
        validation,
        sqref: text("sqref"),
        part: None,
    }
}

fn finish(open: Open) -> Option<FileValidation> {
    let Open {
        mut validation,
        sqref,
        ..
    } = open;
    let ranges: Vec<CellRange> = sqref.split_whitespace().filter_map(parse_range).collect();
    if ranges.is_empty() {
        return None;
    }
    for f in [&mut validation.formula1, &mut validation.formula2] {
        let text = f.trim();
        *f = crate::arrays::strip_prefixes(text.strip_prefix('=').unwrap_or(text));
    }
    Some(FileValidation { ranges, validation })
}

/// A range of an sqref: `B2`, `B2:D9`, or whole columns or rows (`A:C`, `2:5`).
pub(crate) fn parse_range(text: &str) -> Option<CellRange> {
    let text = text.replace('$', "");
    let (a, b) = text.split_once(':').unwrap_or((&text, &text));
    if let (Ok(a), Ok(b)) = (a.parse::<CellRef>(), b.parse::<CellRef>()) {
        return Some(CellRange::new(a, b));
    }
    let row = |s: &str| s.parse::<u32>().ok().filter(|r| (1..=MAX_ROWS).contains(r));
    if let (Some(a), Some(b)) = (row(a), row(b)) {
        return Some(CellRange::new(
            CellRef::new(a - 1, 0),
            CellRef::new(b - 1, MAX_COLS - 1),
        ));
    }
    let col = |s: &str| format!("{s}1").parse::<CellRef>().ok().map(|at| at.col);
    let (a, b) = (col(a)?, col(b)?);
    Some(CellRange::new(
        CellRef::new(0, a),
        CellRef::new(MAX_ROWS - 1, b),
    ))
}

// ---- Writing -----------------------------------------------------------------

/// `text` cut to at most `max` UTF-16 units, as Excel counts them.
fn fit(text: &str, max: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= max
        })
        .collect()
}

fn rule(op: ValidationOp, a: Formula, b: Formula) -> DataValidationRule<Formula> {
    match op {
        ValidationOp::Between => DataValidationRule::Between(a, b),
        ValidationOp::NotBetween => DataValidationRule::NotBetween(a, b),
        ValidationOp::Equal => DataValidationRule::EqualTo(a),
        ValidationOp::NotEqual => DataValidationRule::NotEqualTo(a),
        ValidationOp::Greater => DataValidationRule::GreaterThan(a),
        ValidationOp::Less => DataValidationRule::LessThan(a),
        ValidationOp::GreaterOrEqual => DataValidationRule::GreaterThanOrEqualTo(a),
        ValidationOp::LessOrEqual => DataValidationRule::LessThanOrEqualTo(a),
    }
}

/// The writer's form of a rule, its formulas written as files store them.
fn xlsx_validation(v: &DataValidation) -> Result<XlsxValidation, XlsxError> {
    let f = |text: &str| Formula::new(formula::canonical(text));
    let (a, b) = (f(&v.formula1), f(&v.formula2));
    let base = XlsxValidation::new();
    let mut x = match v.kind {
        ValidationKind::Any => base.allow_any_value(),
        ValidationKind::WholeNumber => base.allow_whole_number_formula(rule(v.op, a, b)),
        ValidationKind::Decimal => base.allow_decimal_number_formula(rule(v.op, a, b)),
        ValidationKind::Date => base.allow_date_formula(rule(v.op, a, b)),
        ValidationKind::Time => base.allow_time_formula(rule(v.op, a, b)),
        ValidationKind::TextLength => base.allow_text_length_formula(rule(v.op, a, b)),
        ValidationKind::List => base.allow_list_formula(a),
        ValidationKind::Custom => base.allow_custom(a),
    }
    .ignore_blank(v.ignore_blank)
    .show_dropdown(v.in_cell_dropdown)
    .show_input_message(v.show_input)
    .show_error_message(v.show_error)
    .set_error_style(match v.error_style {
        ErrorStyle::Stop => DataValidationErrorStyle::Stop,
        ErrorStyle::Warning => DataValidationErrorStyle::Warning,
        ErrorStyle::Information => DataValidationErrorStyle::Information,
    });
    if !v.input_title.is_empty() {
        x = x.set_input_title(fit(&v.input_title, MAX_TITLE))?;
    }
    if !v.input_message.is_empty() {
        x = x.set_input_message(fit(&v.input_message, MAX_MESSAGE))?;
    }
    if !v.error_title.is_empty() {
        x = x.set_error_title(fit(&v.error_title, MAX_TITLE))?;
    }
    if !v.error_message.is_empty() {
        x = x.set_error_message(fit(&v.error_message, MAX_MESSAGE))?;
    }
    Ok(x)
}

/// The top-left corner of a rule's cells, which need not be one of them:
/// what a file's formulas are relative to.
fn corner(ranges: &[CellRange]) -> CellRef {
    CellRef::new(
        ranges.iter().map(|r| r.start.row).min().unwrap_or(0),
        ranges.iter().map(|r| r.start.col).min().unwrap_or(0),
    )
}

/// Writes the sheet's rules. Formulas are rewritten for the top-left corner
/// of each rule's cells, which is what files make them relative to.
pub fn write(book: &Book, sheet: SheetId, worksheet: &mut Worksheet) -> Result<(), XlsxError> {
    for rule in book.validations(sheet) {
        let Some(first) = rule.ranges().first() else {
            continue;
        };
        let mut x = xlsx_validation(&rule.validation_for(corner(rule.ranges())))?;
        if rule.ranges().len() > 1 {
            let sqref: Vec<String> = rule.ranges().iter().map(ToString::to_string).collect();
            x = x.set_multi_range(sqref.join(" "));
        }
        // MAX_COLS is 16 384, so every column fits in a u16.
        worksheet.add_data_validation(
            first.start.row,
            first.start.col as u16,
            first.end.row,
            first.end.col as u16,
            &x,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Rules as Excel writes them: the main form, and the x14 extension
    /// for a list read from another sheet.
    const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x14ac xr xr2 xr3" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac"><dimension ref="A1:D5"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><dataValidations count="3"><dataValidation type="whole" allowBlank="1" showInputMessage="1" showErrorMessage="1" errorTitle="Too many" error="Between 1 and 10" promptTitle="Quantity" prompt="A whole number&#10;from 1 to 10" sqref="B2:B3 F1"><formula1>1</formula1><formula2>10</formula2></dataValidation><dataValidation type="list" allowBlank="1" showDropDown="1" sqref="A2:A3"><formula1>"Rent,Food &amp; Drink"</formula1></dataValidation><dataValidation type="custom" errorStyle="warning" operator="greaterThan" showErrorMessage="1" sqref="C2:C3"><formula1>C2&gt;_xlfn.DAYS(TODAY(),A1)</formula1></dataValidation><dataValidation allowBlank="1" showInputMessage="1" prompt="Notes go here" sqref="E:E"/></dataValidations><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><extLst><ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:dataValidations count="1" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:dataValidation type="list" errorStyle="information" allowBlank="1" showInputMessage="1" showErrorMessage="1"><x14:formula1><xm:f>'Q1 Data'!$A$1:$A$2</xm:f></x14:formula1><xm:sqref>D5 D7:D8</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst></worksheet>"#;

    #[test]
    fn reads_both_forms_excel_writes() {
        let rules = sheet_validations(SHEET.as_bytes());
        assert_eq!(rules.len(), 5);
        let whole = &rules[0];
        let r = |a: &str, b: &str| CellRange::new(at(a), at(b));
        assert_eq!(whole.ranges, [r("B2", "B3"), r("F1", "F1")]);
        let v = &whole.validation;
        assert_eq!(
            (v.kind, v.op, v.formula1.as_str(), v.formula2.as_str()),
            (
                ValidationKind::WholeNumber,
                ValidationOp::Between,
                "1",
                "10"
            )
        );
        assert!(v.ignore_blank && v.show_input && v.show_error && v.in_cell_dropdown);
        assert_eq!(v.input_message, "A whole number\nfrom 1 to 10");
        assert_eq!(
            (v.error_title.as_str(), v.error_style),
            ("Too many", ErrorStyle::Stop)
        );

        let list = &rules[1].validation;
        assert_eq!(list.formula1, "\"Rent,Food & Drink\"");
        assert!(!list.in_cell_dropdown && !list.show_error);

        let custom = &rules[2].validation;
        assert_eq!(custom.formula1, "C2>DAYS(TODAY(),A1)");
        assert_eq!(custom.error_style, ErrorStyle::Warning);

        let any = &rules[3];
        assert_eq!(any.validation.kind, ValidationKind::Any);
        assert_eq!(
            any.ranges,
            [CellRange::new(at("E1"), CellRef::new(MAX_ROWS - 1, 4))]
        );

        let x14 = &rules[4];
        assert_eq!(x14.validation.formula1, "'Q1 Data'!$A$1:$A$2");
        assert_eq!(x14.ranges, [r("D5", "D5"), r("D7", "D8")]);
        assert_eq!(x14.validation.error_style, ErrorStyle::Information);
    }

    #[test]
    fn sqref_ranges() {
        assert_eq!(parse_range("A1").unwrap().to_string(), "A1");
        assert_eq!(parse_range("$B$2:C9").unwrap().to_string(), "B2:C9");
        let rows = parse_range("2:3").unwrap();
        assert_eq!((rows.start, rows.end.col), (at("A2"), MAX_COLS - 1));
        assert_eq!(parse_range("nonsense"), None);
    }

    #[test]
    fn rules_round_trip_through_xlsx() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let data = book.add_sheet(Some("Q1 Data"), None).unwrap();
        book.set_input(data, at("A1"), "Red").unwrap();
        let r = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let rules = [
            (
                vec![r("B2", "B3"), r("F1", "F4")],
                at("B2"),
                DataValidation {
                    formula1: "1".into(),
                    formula2: "$H$1*2".into(),
                    input_title: "Quantity".into(),
                    input_message: "A whole number".into(),
                    error_title: "x".repeat(40),
                    error_message: "Between 1 and twice H1".into(),
                    ..DataValidation::new(ValidationKind::WholeNumber)
                },
            ),
            (
                vec![r("A2", "A9")],
                at("A2"),
                DataValidation::list(&["Rent", "Food & Drink"]),
            ),
            (
                vec![r("D2", "D9")],
                at("D2"),
                DataValidation {
                    formula1: "'Q1 Data'!$A$1:$A$9".into(),
                    in_cell_dropdown: false,
                    error_style: ErrorStyle::Information,
                    ..DataValidation::new(ValidationKind::List)
                },
            ),
            // Written for a cell in the middle of the range.
            (
                vec![r("C2", "C9")],
                at("C5"),
                DataValidation {
                    formula1: "C5>DAYS(TODAY(),A5)".into(),
                    ignore_blank: false,
                    error_style: ErrorStyle::Warning,
                    ..DataValidation::new(ValidationKind::Custom)
                },
            ),
            (
                vec![r("E2", "E9")],
                at("E2"),
                DataValidation {
                    op: ValidationOp::GreaterOrEqual,
                    formula1: "46023".into(),
                    ..DataValidation::new(ValidationKind::Date)
                },
            ),
            (
                vec![r("G2", "G9")],
                at("G2"),
                DataValidation {
                    op: ValidationOp::NotBetween,
                    formula1: "0.5".into(),
                    formula2: "0.75".into(),
                    show_error: false,
                    ..DataValidation::new(ValidationKind::Time)
                },
            ),
            (
                vec![r("H2", "H9")],
                at("H2"),
                DataValidation {
                    op: ValidationOp::LessOrEqual,
                    formula1: "LEN($H$1)".into(),
                    ..DataValidation::new(ValidationKind::TextLength)
                },
            ),
            (
                vec![r("I1", "I1")],
                at("I1"),
                DataValidation {
                    input_message: "Notes go here".into(),
                    show_error: false,
                    ..DataValidation::new(ValidationKind::Any)
                },
            ),
        ];
        for (ranges, anchor, v) in &rules {
            book.set_validation(s, ranges, *anchor, v.clone()).unwrap();
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.xlsx");
        crate::save(&book, s, &path).unwrap();
        let again = crate::load(&path).unwrap().book;
        let s2 = again.first_sheet();
        assert_eq!(again.validations(s2).len(), rules.len());
        for (ranges, anchor, v) in &rules {
            let rule = again.validation_at(s2, ranges[0].start).expect("rule kept");
            assert_eq!(rule.ranges(), ranges.as_slice());
            let mut expected = v.clone();
            expected.error_title = fit(&v.error_title, MAX_TITLE);
            assert_eq!(rule.validation_for(*anchor), expected);
        }
        assert_eq!(again.list_items(s2, at("D3")).unwrap(), ["Red"]);
    }

    #[test]
    fn long_titles_are_cut_to_fit() {
        assert_eq!(fit("short", 32), "short");
        assert_eq!(fit(&"x".repeat(40), 32).len(), 32);
        assert_eq!(fit("😀😀", 3), "😀");
    }
}
