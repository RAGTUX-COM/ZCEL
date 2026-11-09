//! Seeds the fixture corpus: one small workbook per feature zcel reads or
//! writes, built with rust_xlsxwriter. The seeds are then saved through
//! Excel (`tools/oracle/oracle resave`, or `just fixtures`) so the files
//! under `tests/fixtures/corpus/` are Excel's own output, with the values
//! Excel computed cached in them.
//!
//!     cargo run -p zcel_io --example make_fixtures -- crates/zcel_io/tests/fixtures/corpus
//!
//! Every file is self-describing: cell A1 of its first sheet says what the
//! file is for.
//!
//! `lambda.xlsx` is not seeded here: Excel typed its formulas itself
//! (`tools/oracle/oracle enter`), since the LAMBDA storage forms (`_xlop.`
//! for optional parameters, `_xleta.` for a function passed by name) were
//! learnt from what Excel wrote.

use std::io::{Read, Write};
use std::path::PathBuf;

use rust_xlsxwriter::{
    Chart, ChartType, ConditionalFormat2ColorScale, ConditionalFormat3ColorScale,
    ConditionalFormatAverage, ConditionalFormatBlank, ConditionalFormatCell,
    ConditionalFormatCellRule, ConditionalFormatDataBar, ConditionalFormatDate,
    ConditionalFormatDateRule, ConditionalFormatDuplicate, ConditionalFormatError,
    ConditionalFormatFormula, ConditionalFormatIconSet, ConditionalFormatIconType,
    ConditionalFormatText, ConditionalFormatTextRule, ConditionalFormatTop,
    ConditionalFormatTopRule, DataValidation, DataValidationErrorStyle, DataValidationRule,
    ExcelDateTime, FilterCondition, FilterCriteria, Format, FormatAlign, FormatBorder,
    FormatUnderline, Image, Note, Table, TableColumn, TableFunction, Url, Workbook, Worksheet,
    XlsxError,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Builds one fixture's workbook.
type Build = fn(&mut Workbook) -> std::result::Result<(), XlsxError>;

fn main() -> Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("crates/zcel_io/tests/fixtures/corpus"));
    std::fs::create_dir_all(&dir)?;
    let fixtures: &[(&str, Build)] = &[
        ("values.xlsx", values),
        ("formulas.xlsx", formulas),
        ("styles.xlsx", styles),
        ("merges.xlsx", merges),
        ("conditional.xlsx", conditional),
        ("validation.xlsx", validation),
        ("names.xlsx", names),
        ("arrays.xlsx", arrays),
        ("references.xlsx", references),
        ("semantics.xlsx", semantics),
        ("functions1.xlsx", functions1),
        ("functions2.xlsx", functions2),
        ("functions3.xlsx", functions3),
        ("functions4.xlsx", functions4),
        ("functions5.xlsx", functions5),
        ("functions6.xlsx", functions6),
        ("dates-1904.xlsx", dates_1904),
        ("hidden-sheets.xlsx", hidden_sheets),
        ("filters.xlsx", filters),
        ("tables.xlsx", tables),
        ("notes.xlsx", notes),
        ("hyperlinks.xlsx", hyperlinks),
        ("charts.xlsx", charts),
        ("images.xlsx", images),
        ("print.xlsx", print),
        ("rich-text.xlsx", rich_text),
        ("macros.xlsm", macros),
    ];
    for (name, build) in fixtures {
        let mut workbook = Workbook::new();
        build(&mut workbook)?;
        let mut bytes = workbook.save_to_buffer()?;
        if *name == "dates-1904.xlsx" {
            bytes = with_1904_dates(&bytes)?;
        }
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        println!("{}", path.display());
    }
    Ok(())
}

fn title(sheet: &mut Worksheet, text: &str) -> std::result::Result<(), XlsxError> {
    sheet.write(0, 0, text)?;
    Ok(())
}

/// Every kind of value a cell can hold, typed and computed.
fn values(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Values")?;
    title(
        sheet,
        "Every kind of cell value, as typed (column B) and as computed (column C)",
    )?;
    let rows: &[(&str, &str)] = &[
        ("integer", "42"),
        ("negative", "-17"),
        ("decimal", "3.14159"),
        ("large", "123456789012"),
        ("small", "0.000001234"),
        ("exponent", "1.5E+20"),
        ("text", "hello"),
        ("unicode", "héllo wörld ✓"),
        ("number as text", "'007"),
        ("true", "TRUE"),
        ("false", "FALSE"),
        ("empty string", ""),
    ];
    let mut row = 1;
    for (label, input) in rows {
        sheet.write(row, 0, *label)?;
        match *input {
            "TRUE" => sheet.write(row, 1, true)?,
            "FALSE" => sheet.write(row, 1, false)?,
            "" => sheet.write_formula(row, 1, "=\"\"")?,
            s if s.starts_with('\'') => sheet.write_string(row, 1, &s[1..])?,
            s => match s.parse::<f64>() {
                Ok(n) => sheet.write(row, 1, n)?,
                Err(_) => sheet.write(row, 1, s)?,
            },
        };
        row += 1;
    }
    // Errors come from formulas; Excel writes their cached values as `e`.
    for (label, formula) in [
        ("#DIV/0!", "=1/0"),
        ("#N/A", "=NA()"),
        ("#VALUE!", "=1+\"a\""),
        ("#REF!", "=#REF!"),
        ("#NAME?", "=NOSUCHFUNCTION()"),
        ("#NUM!", "=SQRT(-1)"),
        ("#NULL!", "=SUM(A1:A2 C1:C2)"),
        ("#SPILL!", "=SEQUENCE(3)"),
        ("#CALC!", "=FILTER(A1:A3,A1:A3=\"nothing\")"),
    ] {
        sheet.write(row, 0, label)?;
        // The array functions go in as dynamic formulas; as plain ones
        // Excel would read them with implicit intersection (`@`).
        if matches!(label, "#SPILL!" | "#CALC!") {
            sheet.write_dynamic_formula(row, 2, formula)?;
        } else {
            sheet.write_formula(row, 2, formula)?;
        }
        // Something below the spill blocks it.
        if label == "#SPILL!" {
            sheet.write(row + 1, 2, "blocker")?;
        }
        row += 1;
    }
    row += 1;
    // Dates and times with formats.
    let dated = |code: &str| Format::new().set_num_format(code);
    for (label, serial, code) in [
        ("date", 46333.0, "yyyy-mm-dd"),
        ("date and time", 46333.75, "yyyy-mm-dd h:mm:ss"),
        ("time", 0.5, "h:mm:ss"),
        ("early date", 1.0, "yyyy-mm-dd"),
        ("leap day 1900", 60.0, "yyyy-mm-dd"),
        ("percent", 0.125, "0.00%"),
        ("currency", 1234.5, "$#,##0.00"),
        ("thousands", 1234567.891, "#,##0.00"),
        ("scientific", 123456.0, "0.00E+00"),
        ("fraction", 0.75, "# ?/?"),
    ] {
        sheet.write(row, 0, label)?;
        sheet.write_number_with_format(row, 1, serial, &dated(code))?;
        row += 1;
    }
    sheet.set_column_width(0, 18)?;
    sheet.set_column_width(1, 22)?;
    Ok(())
}

/// A spread of formulas across functions and sheets.
fn formulas(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let data = wb.add_worksheet();
    data.set_name("Data")?;
    title(data, "Formulas over this data, on the Calc sheet")?;
    for (i, (item, qty, price, date)) in [
        ("apple", 3.0, 0.5, 46330.0),
        ("pear", 7.0, 0.75, 46331.0),
        ("fig", 1.0, 2.25, 46332.0),
        ("kiwi", 12.0, 0.4, 46333.0),
        ("plum", 5.0, 1.1, 46334.0),
    ]
    .iter()
    .enumerate()
    {
        let row = i as u32 + 1;
        data.write(row, 0, *item)?;
        data.write(row, 1, *qty)?;
        data.write(row, 2, *price)?;
        data.write_number_with_format(row, 3, *date, &Format::new().set_num_format("yyyy-mm-dd"))?;
    }
    let calc = wb.add_worksheet();
    calc.set_name("Calc")?;
    title(
        calc,
        "Formulas; column A names them, column B computes them",
    )?;
    let formulas = [
        ("sum", "=SUM(Data!B2:B6)"),
        ("product", "=SUMPRODUCT(Data!B2:B6,Data!C2:C6)"),
        ("average", "=AVERAGE(Data!C2:C6)"),
        ("if", "=IF(B2>20,\"many\",\"few\")"),
        ("vlookup", "=VLOOKUP(\"fig\",Data!A2:C6,3,FALSE)"),
        ("xlookup", "=XLOOKUP(\"kiwi\",Data!A2:A6,Data!B2:B6)"),
        (
            "index match",
            "=INDEX(Data!C2:C6,MATCH(\"plum\",Data!A2:A6,0))",
        ),
        ("countif", "=COUNTIF(Data!B2:B6,\">4\")"),
        ("sumif", "=SUMIF(Data!B2:B6,\">4\",Data!C2:C6)"),
        ("text", "=TEXT(Data!D2,\"mmm d\")"),
        ("concat", "=CONCAT(Data!A2,\"-\",Data!A3)"),
        ("ampersand", "=Data!A2&\" and \"&Data!A3"),
        ("left upper", "=UPPER(LEFT(Data!A4,2))"),
        ("len trim", "=LEN(TRIM(\"  spaced  \"))"),
        ("round", "=ROUND(Data!C3*7,1)"),
        ("mod int", "=MOD(17,5)+INT(2.7)"),
        ("power", "=2^10"),
        ("date", "=DATE(2026,11,7)"),
        (
            "year month day",
            "=YEAR(Data!D2)*10000+MONTH(Data!D2)*100+DAY(Data!D2)",
        ),
        ("edate", "=EDATE(Data!D2,3)"),
        ("eomonth", "=EOMONTH(Data!D2,0)"),
        ("weekday", "=WEEKDAY(Data!D2)"),
        ("datedif", "=DATEDIF(Data!D2,Data!D6,\"d\")"),
        ("iferror", "=IFERROR(1/0,\"div\")"),
        ("and or not", "=AND(TRUE,NOT(FALSE),OR(FALSE,TRUE))"),
        (
            "nested if",
            "=IF(Data!B2>Data!B3,\"a\",IF(Data!B2=Data!B3,\"b\",\"c\"))",
        ),
        ("max min", "=MAX(Data!B2:B6)-MIN(Data!B2:B6)"),
        ("count counta", "=COUNT(Data!A2:D6)+COUNTA(Data!A2:A6)"),
        ("abs sign", "=ABS(-3)*SIGN(-2)"),
        ("pi", "=ROUND(PI(),4)"),
        ("percent", "=Data!B2/SUM(Data!B2:B6)"),
        ("comparison", "=Data!B2<Data!B3"),
        ("mixed", "=Data!B2+Data!C2*2-1/4"),
        ("text number", "=\"5\"+5"),
        ("value", "=VALUE(\"1,234.5\")"),
        ("rept", "=REPT(\"ab\",3)"),
        ("substitute", "=SUBSTITUTE(\"a-b-c\",\"-\",\"+\")"),
        ("find mid", "=MID(\"hello\",FIND(\"l\",\"hello\"),2)"),
        ("choose", "=CHOOSE(2,\"x\",\"y\",\"z\")"),
        ("rank", "=RANK(Data!B3,Data!B2:B6)"),
        ("large small", "=LARGE(Data!B2:B6,2)+SMALL(Data!B2:B6,2)"),
        ("stdev", "=STDEV(Data!B2:B6)"),
        ("median", "=MEDIAN(Data!B2:B6)"),
        ("floor ceiling", "=FLOOR(Data!C3,0.5)+CEILING(Data!C3,0.5)"),
        ("trunc", "=TRUNC(-2.7)"),
        ("pmt", "=PMT(0.05/12,60,-10000)"),
        ("fv", "=FV(0.04,10,-100)"),
        ("npv", "=NPV(0.1,100,200,300)"),
        ("hyperlink", "=HYPERLINK(\"https://example.com\",\"site\")"),
        (
            "isblank isnumber",
            "=IF(ISBLANK(Data!E2),ISNUMBER(Data!B2),FALSE)",
        ),
    ];
    for (i, (label, formula)) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        calc.write(row, 0, *label)?;
        calc.write_formula(row, 1, *formula)?;
    }
    calc.set_column_width(0, 18)?;
    calc.set_column_width(1, 22)?;
    Ok(())
}

/// Cell styles, fonts, number formats, row heights, widths and hiding.
fn styles(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Styles")?;
    title(
        sheet,
        "Cell styles; each row's label says what its B cell has",
    )?;
    let styled: Vec<(&str, Format)> = vec![
        ("bold", Format::new().set_bold()),
        ("italic", Format::new().set_italic()),
        (
            "underline",
            Format::new().set_underline(FormatUnderline::Single),
        ),
        (
            "double underline",
            Format::new().set_underline(FormatUnderline::Double),
        ),
        ("strikethrough", Format::new().set_font_strikethrough()),
        ("red text", Format::new().set_font_color("#C00000")),
        ("yellow fill", Format::new().set_background_color("#FFFF00")),
        (
            "theme-ish fill",
            Format::new().set_background_color("#DDEBF7"),
        ),
        ("centered", Format::new().set_align(FormatAlign::Center)),
        ("right", Format::new().set_align(FormatAlign::Right)),
        ("top", Format::new().set_align(FormatAlign::Top)),
        (
            "middle",
            Format::new().set_align(FormatAlign::VerticalCenter),
        ),
        ("thin border", Format::new().set_border(FormatBorder::Thin)),
        (
            "thick red bottom",
            Format::new()
                .set_border_bottom(FormatBorder::Thick)
                .set_border_bottom_color("#FF0000"),
        ),
        ("dashed", Format::new().set_border(FormatBorder::Dashed)),
        ("double", Format::new().set_border(FormatBorder::Double)),
        ("wrap text", Format::new().set_text_wrap()),
        ("indent 2", Format::new().set_indent(2)),
        ("rotated 45", Format::new().set_rotation(45)),
        ("vertical text", Format::new().set_rotation(270)),
        ("shrink", Format::new().set_shrink()),
        (
            "Arial 14",
            Format::new().set_font_name("Arial").set_font_size(14),
        ),
        (
            "Courier 9",
            Format::new().set_font_name("Courier New").set_font_size(9),
        ),
        ("percent", Format::new().set_num_format("0.0%")),
        (
            "accounting",
            Format::new().set_num_format("_($* #,##0.00_)"),
        ),
        ("text format", Format::new().set_num_format("@")),
        (
            "everything",
            Format::new()
                .set_bold()
                .set_italic()
                .set_font_color("#FFFFFF")
                .set_background_color("#2F6FDE")
                .set_align(FormatAlign::Center)
                .set_border(FormatBorder::Medium)
                .set_num_format("#,##0.00"),
        ),
    ];
    for (i, (label, format)) in styled.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 0, *label)?;
        let text = if *label == "wrap text" {
            "a long line of text that wraps inside its cell"
        } else {
            "sample"
        };
        if matches!(*label, "percent" | "accounting" | "everything") {
            sheet.write_number_with_format(row, 1, 1234.5, format)?;
        } else {
            sheet.write_string_with_format(row, 1, text, format)?;
        }
    }
    // Styled empty cells, row heights, widths, hidden lines.
    sheet.write_blank(30, 1, &Format::new().set_background_color("#C6EFCE"))?;
    sheet.write(30, 0, "styled blank")?;
    sheet.set_row_height(17, 40)?; // the wrap text row
    sheet.set_row_height(31, 30)?;
    sheet.write(31, 0, "tall row")?;
    sheet.set_row_hidden(32)?;
    sheet.write(32, 0, "hidden row")?;
    sheet.set_column_width(0, 20)?;
    sheet.set_column_width(1, 30)?;
    sheet.set_column_width(3, 4)?;
    sheet.write(0, 3, "narrow")?;
    sheet.set_column_hidden(4)?;
    sheet.write(0, 4, "hidden column")?;
    sheet.set_default_row_height(18);
    sheet.set_freeze_panes(1, 1)?;
    Ok(())
}

fn merges(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Merges")?;
    let centered = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_bold();
    sheet.merge_range(0, 0, 0, 3, "Merged title across A1:D1", &centered)?;
    sheet.merge_range(2, 0, 4, 1, "Block A3:B5", &centered)?;
    sheet.merge_range(
        2,
        2,
        2,
        3,
        "",
        &Format::new().set_background_color("#FFF2CC"),
    )?;
    sheet.write_formula_with_format(6, 0, "=1+1", &centered)?;
    sheet.merge_range(6, 1, 7, 3, "Beside a formula", &centered)?;
    sheet.write(9, 0, "A merged cell holding a formula:")?;
    sheet.merge_range(10, 0, 10, 2, "", &Format::new())?;
    sheet.write_formula(10, 0, "=SUM(1,2,3)")?;
    Ok(())
}

fn conditional(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("CF")?;
    title(sheet, "Conditional formatting; each block is one rule kind")?;
    for row in 1..=10u32 {
        sheet.write(row, 0, f64::from(row) * 7. % 11. - 3.)?;
        sheet.write(row, 1, f64::from(row * row))?;
        sheet.write(
            row,
            2,
            ["red", "green", "blue", "red", "x"][row as usize % 5],
        )?;
        sheet.write(row, 3, 46320. + f64::from(row) * 3.)?;
        if row % 4 == 0 {
            sheet.write_formula(row, 4, "=1/0")?;
        } else if row % 3 != 0 {
            sheet.write(row, 4, f64::from(row))?;
        }
    }
    sheet.set_column_width(3, 12)?;
    let date = Format::new().set_num_format("yyyy-mm-dd");
    sheet.set_column_format(3, &date)?;
    let red = Format::new()
        .set_font_color("#9C0006")
        .set_background_color("#FFC7CE");
    let green = Format::new()
        .set_font_color("#006100")
        .set_background_color("#C6EFCE");
    let bold = Format::new().set_bold().set_italic();
    sheet.add_conditional_format(
        1,
        0,
        10,
        0,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(3))
            .set_format(&red),
    )?;
    sheet.add_conditional_format(
        1,
        0,
        10,
        0,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::Between(0, 2))
            .set_format(&green),
    )?;
    sheet.add_conditional_format(
        1,
        1,
        10,
        1,
        &ConditionalFormatTop::new()
            .set_rule(ConditionalFormatTopRule::Top(3))
            .set_format(&bold),
    )?;
    sheet.add_conditional_format(
        1,
        1,
        10,
        1,
        &ConditionalFormatAverage::new().set_format(&green),
    )?;
    sheet.add_conditional_format(1, 1, 10, 1, &ConditionalFormat2ColorScale::new())?;
    sheet.add_conditional_format(
        1,
        2,
        10,
        2,
        &ConditionalFormatText::new()
            .set_rule(ConditionalFormatTextRule::Contains("red".to_string()))
            .set_format(&red),
    )?;
    sheet.add_conditional_format(
        1,
        2,
        10,
        2,
        &ConditionalFormatDuplicate::new().set_format(&bold),
    )?;
    sheet.add_conditional_format(
        1,
        3,
        10,
        3,
        &ConditionalFormatDate::new()
            .set_rule(ConditionalFormatDateRule::Last7Days)
            .set_format(&green),
    )?;
    sheet.add_conditional_format(1, 3, 10, 3, &ConditionalFormat3ColorScale::new())?;
    sheet.add_conditional_format(1, 4, 10, 4, &ConditionalFormatError::new().set_format(&red))?;
    sheet.add_conditional_format(
        1,
        4,
        10,
        4,
        &ConditionalFormatBlank::new().set_format(&green),
    )?;
    sheet.add_conditional_format(
        1,
        0,
        10,
        4,
        &ConditionalFormatFormula::new()
            .set_rule("=$B2>50")
            .set_format(&bold),
    )?;
    // Excel 2010 forms: a data bar with a negative colour, and icon sets.
    sheet.add_conditional_format(
        1,
        5,
        10,
        5,
        &ConditionalFormatDataBar::new()
            .set_fill_color("#63C384")
            .set_negative_fill_color("#FF0000"),
    )?;
    sheet.add_conditional_format(
        1,
        6,
        10,
        6,
        &ConditionalFormatIconSet::new()
            .set_icon_type(ConditionalFormatIconType::ThreeTrafficLights),
    )?;
    sheet.add_conditional_format(
        1,
        7,
        10,
        7,
        &ConditionalFormatIconSet::new()
            .set_icon_type(ConditionalFormatIconType::FiveHistograms)
            .reverse_icons(true),
    )?;
    for row in 1..=10u32 {
        sheet.write(row, 5, f64::from(row) - 5.)?;
        sheet.write(row, 6, f64::from(row))?;
        sheet.write(row, 7, f64::from(row * 10))?;
    }
    Ok(())
}

fn validation(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Validation")?;
    title(sheet, "Data validation; column A says what column B allows")?;
    let lists = wb.add_worksheet();
    lists.set_name("Lists")?;
    for (i, item) in ["north", "south", "east", "west"].iter().enumerate() {
        lists.write(i as u32, 0, *item)?;
    }
    let sheet = wb.worksheet_from_index(0)?;
    let rules: Vec<(&str, DataValidation)> = vec![
        (
            "whole number 1-10",
            DataValidation::new()
                .allow_whole_number(DataValidationRule::Between(1, 10))
                .set_input_title("Whole")?
                .set_input_message("1 to 10")?
                .set_error_title("Nope")?
                .set_error_message("Whole numbers from 1 to 10 only.")?,
        ),
        (
            "decimal > 0",
            DataValidation::new()
                .allow_decimal_number(DataValidationRule::GreaterThan(0.0))
                .set_error_style(DataValidationErrorStyle::Warning),
        ),
        (
            "typed list",
            DataValidation::new().allow_list_strings(&["yes", "no", "maybe"])?,
        ),
        (
            "list from other sheet",
            DataValidation::new().allow_list_formula("=Lists!$A$1:$A$4".into()),
        ),
        (
            "date in 2026",
            DataValidation::new().allow_date(DataValidationRule::Between(
                ExcelDateTime::from_ymd(2026, 1, 1)?,
                ExcelDateTime::from_ymd(2026, 12, 31)?,
            )),
        ),
        (
            "time before noon",
            DataValidation::new().allow_time(DataValidationRule::LessThan(
                ExcelDateTime::from_hms(12, 0, 0)?,
            )),
        ),
        (
            "text length <= 5",
            DataValidation::new().allow_text_length(DataValidationRule::LessThanOrEqualTo(5)),
        ),
        (
            "custom: even",
            DataValidation::new().allow_custom("=MOD(B9,2)=0".into()),
        ),
        (
            "any, with message only",
            DataValidation::new()
                .allow_any_value()
                .set_input_title("Note")?
                .set_input_message("Anything goes here")?,
        ),
    ];
    for (i, (label, rule)) in rules.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 0, *label)?;
        sheet.add_data_validation(row, 1, row, 1, rule)?;
    }
    sheet.write(1, 1, 5)?;
    sheet.write(2, 1, 0.5)?;
    sheet.write(3, 1, "yes")?;
    sheet.write(4, 1, "east")?;
    sheet.write_number_with_format(5, 1, 46333., &Format::new().set_num_format("yyyy-mm-dd"))?;
    sheet.write_number_with_format(6, 1, 0.25, &Format::new().set_num_format("h:mm"))?;
    sheet.write(7, 1, "abc")?;
    sheet.write(8, 1, 4)?;
    sheet.set_column_width(0, 22)?;
    Ok(())
}

fn names(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Names")?;
    title(
        sheet,
        "Defined names: Rate (book), Local (this sheet), Items (a range), Pi (a constant)",
    )?;
    sheet.write(1, 0, "rate")?;
    sheet.write(1, 1, 0.07)?;
    sheet.write(2, 0, "local")?;
    sheet.write(2, 1, 100)?;
    for (i, n) in [3., 1., 4., 1., 5.].iter().enumerate() {
        sheet.write(4 + i as u32, 0, *n)?;
    }
    sheet.write(10, 0, "=Rate*Local")?;
    sheet.write_formula(10, 1, "=Rate*Local")?;
    sheet.write(11, 0, "=SUM(Items)")?;
    sheet.write_formula(11, 1, "=SUM(Items)")?;
    sheet.write(12, 0, "=Pi*2")?;
    sheet.write_formula(12, 1, "=Pi*2")?;
    sheet.write(13, 0, "=MAX(Items)+Local")?;
    sheet.write_formula(13, 1, "=MAX(Items)+Local")?;
    let other = wb.add_worksheet();
    other.set_name("Other")?;
    other.write(0, 0, "Local here is the other sheet's Local")?;
    other.write(1, 0, 5)?;
    other.write_formula(2, 0, "=Local*2")?;
    wb.define_name("Rate", "=Names!$B$2")?;
    wb.define_name("Names!Local", "=Names!$B$3")?;
    wb.define_name("Other!Local", "=Other!$A$2")?;
    wb.define_name("Items", "=Names!$A$5:$A$9")?;
    wb.define_name("Pi", "=3.14159")?;
    Ok(())
}

fn arrays(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Arrays")?;
    title(
        sheet,
        "Dynamic arrays (spilling), CSE arrays and spill references",
    )?;
    for (i, n) in [5., 3., 8., 3., 1., 9.].iter().enumerate() {
        sheet.write(1 + i as u32, 0, *n)?;
        sheet.write(1 + i as u32, 1, ["e", "c", "h", "c", "a", "i"][i])?;
    }
    sheet.write(8, 0, "SORT")?;
    sheet.write_dynamic_array_formula(9, 0, 14, 0, "=SORT(A2:A7)")?;
    sheet.write(8, 2, "UNIQUE")?;
    sheet.write_dynamic_array_formula(9, 2, 13, 2, "=UNIQUE(A2:A7)")?;
    sheet.write(8, 4, "FILTER")?;
    sheet.write_dynamic_array_formula(9, 4, 11, 5, "=FILTER(A2:B7,A2:A7>4)")?;
    sheet.write(8, 7, "SEQUENCE")?;
    sheet.write_dynamic_array_formula(9, 7, 10, 9, "=SEQUENCE(2,3)")?;
    sheet.write(16, 0, "spill ref")?;
    sheet.write_dynamic_formula(17, 0, "=SUM(_xlfn.ANCHORARRAY(A10))")?;
    sheet.write(16, 2, "COUNT(C10#)")?;
    sheet.write_dynamic_formula(17, 2, "=COUNT(_xlfn.ANCHORARRAY(C10))")?;
    sheet.write(19, 0, "CSE array")?;
    sheet.write_array_formula(20, 0, 22, 0, "{=A2:A4*2}")?;
    sheet.write(19, 2, "CSE single")?;
    sheet.write_array_formula(20, 2, 20, 2, "{=SUM(A2:A7*A2:A7)}")?;
    sheet.write(19, 4, "TRANSPOSE")?;
    sheet.write_dynamic_array_formula(20, 4, 20, 9, "=TRANSPOSE(A2:A7)")?;
    sheet.write(24, 0, "array constant")?;
    // A bare array constant must be parenthesised, or the writer takes its
    // braces for CSE braces and drops them.
    sheet.write_dynamic_array_formula(25, 0, 25, 2, "=({1,2,3})")?;
    sheet.write(24, 4, "SUMPRODUCT")?;
    sheet.write_formula(25, 4, "=SUMPRODUCT((A2:A7>3)*A2:A7)")?;
    Ok(())
}

/// Reference forms beyond plain ranges, and formulas from before dynamic
/// arrays: whole columns and rows, sheet spans, unions, intersections,
/// sheet-qualified names, computed range ends, implicit intersection and
/// Ctrl+Shift+Enter blocks.
fn references(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Refs")?;
    title(
        sheet,
        "Reference forms and legacy formulas; column D names them, E computes them",
    )?;
    for (i, n) in [1., 2., 3.].iter().enumerate() {
        sheet.write(1 + i as u32, 0, *n)?;
        sheet.write(1 + i as u32, 1, *n * 10.)?;
    }
    let formulas = [
        "=SUM(A:A)",
        "=SUM(2:2)",
        "=SUM(Refs:Three!A1)",
        "=SUM(Two:Three!A1:A2)",
        "=SUM((A2:A3,B2:B3))",
        "=SUM(A2:B3 B3:C4)",
        "=SUM(A2:INDEX(A2:A4,2))",
        "=AREAS((A2,B2))",
        "=INDEX((A2:A4,B2:B4),2,1,2)",
        "=SUM(Two!Total)",
        "=SUM(Total)",
        "=SUM(A2:A3 B2:B3)",
        "=A2:A4 3:3",
        "=COUNTA((A2:A4,B2:B4) 3:4)",
        // Legacy formulas, written without the dynamic marker.
        "=A2:A4*2",
        "=SUM(A2:A4*2)",
        "=INDEX(A2:A4,0)",
        "=LEN(A2:A4)",
        "=IF(A2>1,A2:A4,B2:B4)",
        "=SUM(IF(A2>1,A2:A4,B2:B4))",
        "=Total*2",
        "=SUM(ROW(A2:A4))",
        "=SUMPRODUCT(A2:A4*B2:B4)",
        "=MAX(IF(A2:A4>1,B2:B4))",
        // Parenthesised, or the writer takes the braces for CSE braces.
        "=({1,2,3})",
        "=_xlfn.SEQUENCE(3)",
        "=COUNT(_xlfn.SEQUENCE(3))",
        "=_xlfn.XLOOKUP(2,A2:A4*1,B2:B4)",
        "=_xlfn.SINGLE(INDEX(A2:A4,0))",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 3, *formula)?;
        sheet.write_formula(row, 4, *formula)?;
    }
    // Ctrl+Shift+Enter blocks: a column repeated across, one too tall.
    sheet.write(1, 6, "CSE blocks")?;
    sheet.write_array_formula(2, 6, 4, 7, "{=A2:A4*2}")?;
    sheet.write_array_formula(6, 6, 9, 6, "{=A2:A4+B2:B4}")?;
    sheet.write_array_formula(11, 6, 11, 6, "{=SUM(A2:A4*B2:B4)}")?;
    sheet.set_column_width(3, 30)?;
    let two = wb.add_worksheet();
    two.set_name("Two")?;
    two.write(0, 0, 100)?;
    two.write(1, 0, 200)?;
    let three = wb.add_worksheet();
    three.set_name("Three")?;
    three.write(0, 0, 1000)?;
    wb.define_name("Total", "=Refs!$A$2:$A$4")?;
    wb.define_name("Two!Total", "=Two!$A$1:$A$2")?;
    Ok(())
}

/// Calculation semantics: 15-digit equality and near-zero snapping, the
/// 1900 leap day, text coerced to numbers in arithmetic, criteria over
/// numbers stored as text, and binary-search lookups over unsorted data.
fn semantics(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Semantics")?;
    title(
        sheet,
        "Calculation semantics; column D names each case, E computes it",
    )?;
    // A2:A7 numbers stored as text and as numbers, B2:B9 unsorted lookup
    // keys with C2:C9 their values, G2:G9 sorted keys, H2:H9 sorted down.
    for (i, text) in ["5", "7", "12", "abc", "4.5", "5"].iter().enumerate() {
        sheet.write_string(1 + i as u32, 0, *text)?;
    }
    sheet.write(7, 0, 5.)?;
    sheet.write(8, 0, 6.)?;
    for (i, (key, value)) in [
        (3., "c"),
        (9., "i"),
        (5., "e"),
        (1., "a"),
        (7., "g"),
        (2., "b"),
        (8., "h"),
        (4., "d"),
    ]
    .iter()
    .enumerate()
    {
        sheet.write(1 + i as u32, 1, *key)?;
        sheet.write(1 + i as u32, 2, *value)?;
    }
    for (i, n) in [1., 2., 2., 5., 5., 5., 8., 9.].iter().enumerate() {
        sheet.write(1 + i as u32, 6, *n)?;
        sheet.write(1 + i as u32, 7, 10. - n)?;
    }
    let formulas = [
        "=0.1+0.2=0.3",
        "=0.5-0.4-0.1",
        "=1*(0.5-0.4-0.1)",
        "=(0.1+0.2)-0.3",
        "=0.1+0.2-0.3",
        "=1.0000000000000005=1",
        "=1.000000000000002=1",
        "=1.000000000000006=1",
        "=1/3*3=1",
        "=123456789012345678",
        "=4.35*100=435",
        "=DATE(1900,2,29)",
        "=DATE(1900,1,60)",
        "=DATE(1900,2,30)",
        "=DATE(1900,3,1)",
        "=DATE(1900,2,28)",
        "=\"10%\"+1",
        "=\"$1,000\"*2",
        "=\"12/25/2026\"+0",
        "=\"1,000.5\"+0",
        "=\" 3 \"+1",
        "=\"TRUE\"+1",
        "=\"1e3\"+0",
        "=\"2026-11-07\"+0",
        "=\"3:30 PM\"+0",
        "=-\"5\"",
        "=\"5\"%",
        "=\"5\"^2",
        "=COUNTIF(A2:A9,5)",
        "=COUNTIF(A2:A9,\">4\")",
        "=COUNTIF(A2:A9,\"5\")",
        "=COUNTIF(A2:A9,\"<>5\")",
        "=SUMIF(A2:A9,\">4\",B2:B9)",
        "=SUMIF(A2:A9,\">4\")",
        "=AVERAGEIF(A2:A9,\">4\")",
        "=COUNTIFS(A2:A9,\">=5\",A2:A9,\"<10\")",
        "=MATCH(5,B2:B9,1)",
        "=MATCH(6,B2:B9,1)",
        "=MATCH(0,B2:B9,1)",
        "=MATCH(9,B2:B9,-1)",
        "=MATCH(5,G2:G9,1)",
        "=MATCH(6,G2:G9,1)",
        "=MATCH(5,H2:H9,-1)",
        "=MATCH(6,H2:H9,-1)",
        "=VLOOKUP(5,B2:C9,2)",
        "=VLOOKUP(6,B2:C9,2,TRUE)",
        "=LOOKUP(5,B2:B9,C2:C9)",
        "=LOOKUP(6,G2:G9)",
        "=_xlfn.XLOOKUP(5,G2:G9,H2:H9,,0,2)",
        "=_xlfn.XLOOKUP(6,G2:G9,H2:H9,,1,2)",
        "=_xlfn.XLOOKUP(6,G2:G9,H2:H9,,-1,2)",
        "=_xlfn.XLOOKUP(5,H2:H9,G2:G9,,0,-2)",
        "=_xlfn.XLOOKUP(6,H2:H9,G2:G9,,-1,-2)",
        "=_xlfn.XLOOKUP(5,B2:B9,C2:C9,,0,2)",
        "=_xlfn.XLOOKUP(6,B2:B9,C2:C9,,1,2)",
        "=_xlfn.XLOOKUP(2,G2:G9,H2:H9,,0,-2)",
        "=_xlfn.XLOOKUP(5,G2:G9,H2:H9,,0,-1)",
        "=SUM(_xlfn.XLOOKUP(\"x\",C2:C9,B2:B9,{1,2,3}))",
        "=COUNTIF(A2:A9,A8)",
        "=COUNTIF(B2:B9,\"<\"&5)",
        "=\"abc\"+1",
        "=\"\"+1",
        "=\"12.5%\"*2",
        "=ROUND(0.1+0.2,15)=0.3",
        "=0.1+0.2>0.3",
        "=1E+300*1E+300",
        "=2^1024",
        "=COUNTIF(A2:A9,\"=5\")",
        "=COUNTIF(A2:A9,\"abc\")",
        "=SUMPRODUCT((A2:A9=5)*1)",
        "=SUMPRODUCT((A2:A9>4)*1)",
        "=A2=5",
        "=A2>4",
        "=A2+0",
        "=\"5\"=5",
        "=\"5\">4",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 3, *formula)?;
        sheet.write_formula(row, 4, *formula)?;
    }
    sheet.set_column_width(3, 36)?;
    Ok(())
}

/// The first batch of M4 functions: trigonometry, TEXTBEFORE/TEXTAFTER,
/// XMATCH, the text and information functions, DAYS360, the `.INTL` day
/// counts and descriptive statistics, plus names with relative references.
fn functions1(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Fn")?;
    title(sheet, "Functions; column D names each case, E computes it")?;
    for (i, (n, t)) in [
        (1., "apple pie"),
        (2., "banana split"),
        (3., "cherry tart"),
        (4., "date roll"),
        (5., "elder berry"),
    ]
    .iter()
    .enumerate()
    {
        sheet.write(1 + i as u32, 0, *n)?;
        sheet.write(1 + i as u32, 1, *t)?;
    }
    for (i, d) in [46333., 46340., 46420., 45000., 45291.].iter().enumerate() {
        sheet.write(1 + i as u32, 2, *d)?;
    }
    let formulas = [
        "=SIN(1)",
        "=COS(1)",
        "=TAN(1)",
        "=ASIN(0.5)",
        "=ACOS(0.5)",
        "=ATAN(1)",
        "=ATAN2(1,1)",
        "=ATAN2(0,0)",
        "=SINH(1)",
        "=COSH(1)",
        "=TANH(1)",
        "=DEGREES(PI())",
        "=RADIANS(180)",
        "=SQRTPI(2)",
        "=SQRTPI(-1)",
        "=ASIN(2)",
        "=ACOT(1)",
        "=COT(1)",
        "=CSC(1)",
        "=SEC(1)",
        "=ASINH(1)",
        "=ACOSH(2)",
        "=ATANH(0.5)",
        "=ACOTH(2)",
        "=COTH(1)",
        "=CSCH(1)",
        "=SECH(1)",
        "=TEXTBEFORE(\"apple pie\",\" \")",
        "=TEXTAFTER(\"apple pie\",\" \")",
        "=TEXTBEFORE(\"a-b-c\",\"-\",2)",
        "=TEXTAFTER(\"a-b-c\",\"-\",-1)",
        "=TEXTBEFORE(\"abc\",\"x\")",
        "=TEXTBEFORE(\"abc\",\"x\",,,,\"none\")",
        "=TEXTAFTER(\"abc\",\"x\",,,1)",
        "=TEXTBEFORE(\"Abc\",\"B\",,1)",
        "=TEXTBEFORE(\"Abc\",\"B\",,0)",
        "=TEXTAFTER(\"a-b-c\",\"-\",3)",
        "=TEXTBEFORE(\"a-b-c\",\"-\",0)",
        "=TEXTAFTER(\"abc\",\"\",1)",
        "=XMATCH(3,A2:A6)",
        "=XMATCH(2.5,A2:A6,-1)",
        "=XMATCH(2.5,A2:A6,1)",
        "=XMATCH(\"b*\",B2:B6,2)",
        "=XMATCH(9,A2:A6)",
        "=XMATCH(3,A2:A6,0,-1)",
        "=VALUETOTEXT(A2)",
        "=VALUETOTEXT(B2)",
        "=VALUETOTEXT(B2,1)",
        "=VALUETOTEXT(TRUE)",
        "=ARRAYTOTEXT(A2:B3)",
        "=ARRAYTOTEXT(A2:B3,1)",
        "=ARRAYTOTEXT(A2:A4)",
        "=FORMULATEXT(E2)",
        "=FORMULATEXT(A2)",
        "=SHEET()",
        "=SHEET(\"Third\")",
        "=SHEET(Second!A1)",
        "=SHEETS()",
        "=SHEET(\"Nope\")",
        "=ISNONTEXT(A2)",
        "=ISNONTEXT(B2)",
        "=DAYS360(C2,C4)",
        "=DAYS360(C2,C4,TRUE)",
        "=DAYS360(DATE(2026,1,31),DATE(2026,3,31))",
        "=DAYS360(DATE(2024,2,29),DATE(2024,3,31))",
        "=DAYS360(DATE(2026,3,31),DATE(2026,1,31))",
        "=DAYS360(DATE(2026,1,15),DATE(2026,3,31))",
        "=NETWORKDAYS.INTL(C2,C3)",
        "=NETWORKDAYS.INTL(C2,C3,2)",
        "=NETWORKDAYS.INTL(C2,C3,\"0000011\")",
        "=NETWORKDAYS.INTL(C2,C3,\"1111111\")",
        "=NETWORKDAYS.INTL(C2,C3,11)",
        "=NETWORKDAYS.INTL(C2,C3,1,C3)",
        "=NETWORKDAYS.INTL(C3,C2,17)",
        "=WORKDAY.INTL(C2,5)",
        "=WORKDAY.INTL(C2,5,2)",
        "=WORKDAY.INTL(C2,5,\"0000011\")",
        "=WORKDAY.INTL(C2,-5,11)",
        "=WORKDAY.INTL(C2,5,\"1111111\")",
        "=WORKDAY.INTL(C2,0)",
        "=WORKDAY.INTL(C2,3,1,C3)",
        "=GEOMEAN(A2:A6)",
        "=HARMEAN(A2:A6)",
        "=TRIMMEAN(A2:A6,0.4)",
        "=TRIMMEAN(A2:A6,0.2)",
        "=AVEDEV(A2:A6)",
        "=DEVSQ(A2:A6)",
        "=KURT(A2:A6)",
        "=SKEW(A2:A6)",
        "=STDEVA(A2:A6,TRUE)",
        "=STDEVPA(A2:A6,TRUE)",
        "=VARA(A2:A6,\"x\")",
        "=VARPA(A2:A6)",
        "=PERCENTRANK(A2:A6,2.5)",
        "=PERCENTRANK(A2:A6,4,1)",
        "=PERCENTRANK.INC(A2:A6,3)",
        "=PERCENTRANK.EXC(A2:A6,3)",
        "=PERCENTRANK.EXC(A2:A6,5)",
        "=SKEW.P(A2:A6)",
        "=SUM(FREQUENCY(A2:A6,{2,4}))",
        "=INDEX(FREQUENCY(A2:A6,{2,4}),3)",
        "=GEOMEAN(-1,2)",
        "=KURT(1,2,3)",
        "=TRIMMEAN(A2:A6,1)",
        // Names with relative references, read from this row.
        "=Below",
        "=MixedA",
        "=SUM(RangeBelow)",
        "=Abs",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 3, *formula)?;
        sheet.write_formula(row, 4, *formula)?;
    }
    sheet.set_column_width(3, 40)?;
    wb.add_worksheet().set_name("Second")?;
    wb.add_worksheet().set_name("Third")?;
    wb.define_name("Below", "=Fn!A2")?;
    wb.define_name("MixedA", "=Fn!$A2")?;
    wb.define_name("RangeBelow", "=Fn!A2:A3")?;
    wb.define_name("Abs", "=Fn!$A$2")?;
    Ok(())
}

/// The second batch of M4 functions: the array-shaping functions and
/// LET, as dynamic array formulas with room to spill. Each sits ten rows
/// below the one before, named in column F and computed from column G.
fn functions2(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Shape")?;
    title(
        sheet,
        "Array shaping and LET; column F names each case, G spills it",
    )?;
    for r in 0..3u32 {
        for c in 0..3u32 {
            sheet.write(1 + r, c as u16, f64::from(r * 3 + c + 1))?;
        }
    }
    sheet.write(1, 4, "x")?;
    sheet.write(2, 4, "y")?;
    sheet.write(3, 4, "z")?;
    let formulas = [
        "=TEXTSPLIT(\"a,b,c\",\",\")",
        "=TEXTSPLIT(\"a,b;c,d\",\",\",\";\")",
        "=TEXTSPLIT(\"a,,b\",\",\",,TRUE)",
        "=TEXTSPLIT(\"a,,b\",\",\")",
        "=TEXTSPLIT(\"a,b;c\",\",\",\";\",,,\"-\")",
        "=TEXTSPLIT(\"A-b-C\",\"B\",,,1)",
        "=TEXTSPLIT(\"a;b,c\",{\",\",\";\"})",
        "=VSTACK(A2:C2,A4:C4)",
        "=VSTACK(A2:B2,A3:C3)",
        "=HSTACK(A2:A4,C2:C4)",
        "=HSTACK(A2:A3,C2:C4)",
        "=TAKE(A2:C4,2)",
        "=TAKE(A2:C4,-1,2)",
        "=TAKE(A2:C4,0)",
        "=TAKE(A2:C4,5)",
        "=DROP(A2:C4,1)",
        "=DROP(A2:C4,-1,-1)",
        "=DROP(A2:C4,3)",
        "=CHOOSEROWS(A2:C4,3,1)",
        "=CHOOSEROWS(A2:C4,-1)",
        "=CHOOSECOLS(A2:C4,2,2)",
        "=CHOOSEROWS(A2:C4,5)",
        "=CHOOSECOLS(A2:C4,0)",
        "=EXPAND(A2:B3,3,3)",
        "=EXPAND(A2:B3,3,3,0)",
        "=EXPAND(A2:B3,1)",
        "=EXPAND(A2:B3,,3,\"-\")",
        "=TOCOL(A2:C4)",
        "=TOCOL(A2:C4,,TRUE)",
        "=TOROW(A2:C4)",
        "=TOCOL(A2:D4,1)",
        "=TOCOL(A2:D4)",
        "=TOCOL(A2:D4,2)",
        "=WRAPROWS(SEQUENCE(7),3)",
        "=WRAPROWS(SEQUENCE(7),3,\"x\")",
        "=WRAPCOLS(SEQUENCE(7),3)",
        "=WRAPROWS(A2:C4,2)",
        "=_xlfn.LET(_xlpm.x,2,_xlpm.x*3)",
        "=_xlfn.LET(_xlpm.x,A2,_xlpm.y,_xlpm.x+1,_xlpm.x*_xlpm.y)",
        "=_xlfn.LET(_xlpm.x,A2:C4,SUM(_xlpm.x))",
        "=_xlfn.LET(_xlpm.x,A2:A4,_xlpm.x*2)",
        "=_xlfn.LET(_xlpm.x,1,_xlpm.y,_xlpm.x+1,_xlpm.z,_xlpm.y+1,_xlpm.x+_xlpm.y+_xlpm.z)",
        "=SUM(_xlfn.LET(_xlpm.a,2,_xlpm.a)+A2)",
        "=TEXTSPLIT(\"abc\",\"\")",
        "=TEXTSPLIT(\"\",\",\")",
        "=TAKE(A2:C4,-5,-5)",
        "=DROP(A2:C4,0,0)",
        "=EXPAND(A2:C4,2,2)",
        "=TOCOL(A2:C4,3)",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = 2 + 10 * i as u32;
        sheet.write(row, 5, *formula)?;
        sheet.write_dynamic_formula(row, 6, *formula)?;
    }
    sheet.set_column_width(5, 40)?;
    Ok(())
}

/// The third batch of M4 functions: SUBTOTAL and AGGREGATE over hidden
/// and filtered rows, matrices, combinatorics and number bases, and
/// regression.
fn functions3(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Agg")?;
    title(
        sheet,
        "SUBTOTAL, AGGREGATE, matrices, combinatorics, regression",
    )?;
    // A2:B9: a filtered list (West rows hidden by the filter) and C2:C9
    // numbers with rows 4 and 7 hidden by hand; E2:E6 has an error.
    sheet.write(0, 0, "Region")?;
    sheet.write(0, 1, "Amount")?;
    let rows = [
        ("East", 100.),
        ("West", 250.),
        ("East", 75.),
        ("North", 300.),
        ("West", 50.),
        ("South", 125.),
        ("East", 10.),
        ("West", 20.),
    ];
    for (i, (region, amount)) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 0, *region)?;
        sheet.write(row, 1, *amount)?;
        sheet.write(row, 2, f64::from(row))?;
        sheet.write(row, 4, f64::from(row) * 1.5)?;
        if *region == "West" {
            sheet.set_row_hidden(row)?;
        }
    }
    sheet.autofilter(0, 0, 8, 1)?;
    sheet.filter_column(
        0,
        &FilterCondition::new()
            .add_list_filter("East")
            .add_list_filter("North")
            .add_list_filter("South"),
    )?;
    sheet.write(3, 4, "x")?;
    sheet.write_formula(5, 4, "=1/0")?;
    // Rows hidden by hand, outside the filter.
    sheet.write(11, 2, 1.)?;
    sheet.write(12, 2, 2.)?;
    sheet.write(13, 2, 3.)?;
    sheet.write(14, 2, 4.)?;
    sheet.set_row_hidden(12)?;
    sheet.set_row_hidden(13)?;
    // Data for regression: X in M2:M6, Y in N2:N6.
    for (i, (x, y)) in [(1., 2.1), (2., 3.9), (3., 6.2), (4., 7.8), (5., 10.1)]
        .iter()
        .enumerate()
    {
        sheet.write(1 + i as u32, 12, *x)?;
        sheet.write(1 + i as u32, 13, *y)?;
    }
    sheet.write_formula(9, 1, "=SUBTOTAL(9,B2:B9)")?;
    let formulas = [
        "=SUBTOTAL(9,B2:B9)",
        "=SUBTOTAL(109,B2:B9)",
        "=SUBTOTAL(1,B2:B9)",
        "=SUBTOTAL(2,B2:B9)",
        "=SUBTOTAL(3,A2:A9)",
        "=SUBTOTAL(4,B2:B9)",
        "=SUBTOTAL(5,B2:B9)",
        "=SUBTOTAL(6,C2:C9)",
        "=SUBTOTAL(7,B2:B9)",
        "=SUBTOTAL(8,B2:B9)",
        "=SUBTOTAL(10,B2:B9)",
        "=SUBTOTAL(11,B2:B9)",
        "=SUBTOTAL(9,C12:C15)",
        "=SUBTOTAL(109,C12:C15)",
        "=SUBTOTAL(9,B2:B10)",
        "=SUBTOTAL(9,E2:E9)",
        "=SUBTOTAL(12,B2:B9)",
        "=AGGREGATE(9,0,B2:B9)",
        "=AGGREGATE(9,1,B2:B9)",
        "=AGGREGATE(9,5,B2:B9)",
        "=AGGREGATE(9,6,E2:E9)",
        "=AGGREGATE(9,2,E2:E9)",
        "=AGGREGATE(9,3,B2:B10)",
        "=AGGREGATE(9,7,E2:E9)",
        "=AGGREGATE(14,6,E2:E9,2)",
        "=AGGREGATE(15,6,E2:E9,1)",
        "=AGGREGATE(16,6,E2:E9,0.5)",
        "=AGGREGATE(17,6,E2:E9,2)",
        "=AGGREGATE(18,6,E2:E9,0.5)",
        "=AGGREGATE(19,6,E2:E9,2)",
        "=AGGREGATE(12,6,E2:E9)",
        "=AGGREGATE(13,6,C2:C9)",
        "=AGGREGATE(14,6,E2:E9*2,1)",
        "=AGGREGATE(1,8,B2:B9)",
        "=AGGREGATE(20,0,B2:B9)",
        "=MMULT({1,2;3,4},{5,6;7,8})",
        "=MDETERM({1,2;3,4})",
        "=MDETERM({1,2,3;4,5,6;7,8,10})",
        "=MDETERM({1,2;2,4})",
        "=MDETERM({1,2,3;4,5,6})",
        "=MINVERSE({4,7;2,6})",
        "=MINVERSE({1,2;2,4})",
        "=MUNIT(2)",
        "=MMULT({1,2,3},{1;2;3})",
        "=MMULT({1,2},{1,2})",
        "=COMBIN(8,2)",
        "=COMBIN(8,9)",
        "=COMBINA(4,3)",
        "=PERMUT(10,3)",
        "=PERMUTATIONA(3,2)",
        "=ROMAN(1999)",
        "=ROMAN(499,1)",
        "=ROMAN(499,4)",
        "=ROMAN(4000)",
        "=ROMAN(0)",
        "=ARABIC(\"MCMXCIX\")",
        "=ARABIC(\"-XIV\")",
        "=ARABIC(\"abc\")",
        "=BASE(255,16)",
        "=BASE(255,2,10)",
        "=BASE(-1,2)",
        "=DECIMAL(\"FF\",16)",
        "=DECIMAL(\"zz\",36)",
        "=DECIMAL(\"12\",2)",
        "=SUMX2MY2({1,2,3},{4,5,6})",
        "=SUMX2PY2({1,2,3},{4,5,6})",
        "=SUMXMY2({1,2,3},{4,5,6})",
        "=SUMXMY2({1,2,3},{4,5})",
        "=SERIESSUM(2,1,1,{1,2,3})",
        "=SERIESSUM(PI()/4,0,2,{1,-0.5,0.041666667,-0.001388889})",
        "=CORREL(M2:M6,N2:N6)",
        "=PEARSON(M2:M6,N2:N6)",
        "=RSQ(M2:M6,N2:N6)",
        "=COVARIANCE.S(M2:M6,N2:N6)",
        "=COVARIANCE.P(M2:M6,N2:N6)",
        "=COVAR(M2:M6,N2:N6)",
        "=SLOPE(N2:N6,M2:M6)",
        "=INTERCEPT(N2:N6,M2:M6)",
        "=STEYX(N2:N6,M2:M6)",
        "=FORECAST.LINEAR(6,N2:N6,M2:M6)",
        "=FORECAST(6,N2:N6,M2:M6)",
        "=TREND(N2:N6,M2:M6,7)",
        "=GROWTH(N2:N6,M2:M6,6)",
        "=INDEX(LINEST(N2:N6,M2:M6),1)",
        "=INDEX(LINEST(N2:N6,M2:M6),2)",
        "=INDEX(LINEST(N2:N6,M2:M6,TRUE,TRUE),3,1)",
        "=INDEX(LINEST(N2:N6,M2:M6,TRUE,TRUE),3,2)",
        "=INDEX(LINEST(N2:N6,M2:M6,TRUE,TRUE),4,1)",
        "=INDEX(LINEST(N2:N6,M2:M6,TRUE,TRUE),5,2)",
        "=INDEX(LINEST(N2:N6,M2:M6,FALSE),1)",
        "=INDEX(LOGEST(N2:N6,M2:M6),1)",
        "=INDEX(LOGEST(N2:N6,M2:M6),2)",
        "=CORREL(M2:M6,M2:M6)",
        "=CORREL({1,1,1},{1,2,3})",
        "=SLOPE({1,2},{1,1})",
        "=SUMPRODUCT(TREND(N2:N6,M2:M6))",
        "=SUMPRODUCT(TREND(N2:N6,M2:M6,{6;7},FALSE))",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 6, *formula)?;
        sheet.write_dynamic_formula(row, 7, *formula)?;
    }
    sheet.set_column_width(6, 44)?;
    Ok(())
}

/// The fourth batch of M4 functions: database functions over a small
/// table with a criteria block, the remaining financial functions, bonds
/// and securities, and the engineering functions.
fn functions4(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Db")?;
    title(sheet, "Database, financial and engineering functions")?;
    // A2:D8: a table; F2:G4 criteria.
    for (c, h) in ["Tree", "Height", "Age", "Yield"].iter().enumerate() {
        sheet.write(1, c as u16, *h)?;
    }
    let rows = [
        ("Apple", 18., 20., 14.),
        ("Pear", 12., 12., 10.),
        ("Cherry", 13., 14., 9.),
        ("Apple", 14., 15., 10.),
        ("Pear", 9., 8., 8.),
        ("Apple", 8., 9., 6.),
    ];
    for (i, (tree, h, a, y)) in rows.iter().enumerate() {
        let row = 2 + i as u32;
        sheet.write(row, 0, *tree)?;
        sheet.write(row, 1, *h)?;
        sheet.write(row, 2, *a)?;
        sheet.write(row, 3, *y)?;
    }
    sheet.write(1, 5, "Tree")?;
    sheet.write(1, 6, "Height")?;
    sheet.write(2, 5, "=Apple")?;
    sheet.write(2, 6, ">10")?;
    sheet.write(3, 5, "Pear")?;
    sheet.write(1, 8, "Height")?;
    sheet.write(2, 8, ">12")?;
    let formulas = [
        "=DSUM(A2:D8,\"Yield\",F2:G4)",
        "=DSUM(A2:D8,4,F2:G4)",
        "=DAVERAGE(A2:D8,\"Height\",F2:G4)",
        "=DCOUNT(A2:D8,\"Age\",F2:G4)",
        "=DCOUNT(A2:D8,,F2:G4)",
        "=DCOUNTA(A2:D8,\"Tree\",F2:G4)",
        "=DGET(A2:D8,\"Yield\",I2:I3)",
        "=DGET(A2:D8,\"Yield\",F2:G3)",
        "=DMAX(A2:D8,\"Yield\",F2:G3)",
        "=DMIN(A2:D8,\"Yield\",F2:G4)",
        "=DPRODUCT(A2:D8,\"Yield\",F2:G3)",
        "=DSTDEV(A2:D8,\"Yield\",F2:G4)",
        "=DSTDEVP(A2:D8,\"Yield\",F2:G4)",
        "=DVAR(A2:D8,\"Yield\",F2:G4)",
        "=DVARP(A2:D8,\"Yield\",F2:G4)",
        "=DSUM(A2:D8,\"Nope\",F2:G4)",
        "=DSUM(A2:D8,\"Yield\",F2:F2)",
        "=EFFECT(0.0525,4)",
        "=NOMINAL(0.053543,4)",
        "=CUMIPMT(0.09/12,30*12,125000,13,24,0)",
        "=CUMIPMT(0.09/12,30*12,125000,1,1,0)",
        "=CUMPRINC(0.09/12,30*12,125000,13,24,0)",
        "=CUMPRINC(0.09/12,30*12,125000,1,1,1)",
        "=MIRR({-120000,39000,30000,21000,37000,46000},0.1,0.12)",
        "=MIRR({-120000,39000,30000,21000},0.1,0.14)",
        "=SYD(30000,7500,10,1)",
        "=SYD(30000,7500,10,10)",
        "=VDB(2400,300,10,0,1)",
        "=VDB(2400,300,120,6,18)",
        "=VDB(2400,300,10,6,18,1.5)",
        "=VDB(2400,300,10,0,0.875,1.5)",
        "=VDB(2400,300,10,3,10,2,TRUE)",
        "=ISPMT(0.1/12,1,3*12,8000000)",
        "=ISPMT(0.1,1,3,8000000)",
        "=PDURATION(0.025,2000,2200)",
        "=PDURATION(0.025/12,1000,1200)",
        "=RRI(96,10000,11000)",
        "=FVSCHEDULE(1,{0.09,0.11,0.1})",
        "=DOLLARDE(1.02,16)",
        "=DOLLARDE(1.1,32)",
        "=DOLLARFR(1.125,16)",
        "=DOLLARFR(1.125,32)",
        "=DOLLARDE(1.02,0)",
        "=PRICE(DATE(2008,2,15),DATE(2017,11,15),0.0575,0.065,100,2,0)",
        "=YIELD(DATE(2008,2,15),DATE(2016,11,15),0.0575,95.04287,100,2,0)",
        "=DURATION(DATE(2008,1,1),DATE(2016,1,1),0.08,0.09,2,1)",
        "=MDURATION(DATE(2008,1,1),DATE(2016,1,1),0.08,0.09,2,1)",
        "=ACCRINT(DATE(2008,3,1),DATE(2008,8,31),DATE(2008,5,1),0.1,1000,2,0)",
        "=ACCRINT(DATE(2008,3,5),DATE(2008,8,31),DATE(2008,5,1),0.1,1000,2,0,FALSE)",
        "=ACCRINTM(DATE(2008,4,1),DATE(2008,6,15),0.1,1000,3)",
        "=COUPDAYBS(DATE(2011,1,25),DATE(2011,11,15),2,1)",
        "=COUPDAYS(DATE(2011,1,25),DATE(2011,11,15),2,1)",
        "=COUPDAYSNC(DATE(2011,1,25),DATE(2011,11,15),2,1)",
        "=COUPNCD(DATE(2011,1,25),DATE(2011,11,15),2,1)",
        "=COUPNUM(DATE(2007,1,25),DATE(2008,11,15),2,1)",
        "=COUPPCD(DATE(2011,1,25),DATE(2011,11,15),2,1)",
        "=TBILLEQ(DATE(2008,3,31),DATE(2008,6,1),0.0914)",
        "=TBILLPRICE(DATE(2008,3,31),DATE(2008,6,1),0.09)",
        "=TBILLYIELD(DATE(2008,3,31),DATE(2008,6,1),98.45)",
        "=PRICEDISC(DATE(2008,2,16),DATE(2008,3,1),0.0525,100,2)",
        "=YIELDDISC(DATE(2008,2,16),DATE(2008,3,1),99.795,100,2)",
        "=PRICEMAT(DATE(2008,2,15),DATE(2008,4,13),DATE(2007,11,11),0.061,0.061,0)",
        "=YIELDMAT(DATE(2008,3,15),DATE(2008,11,3),DATE(2007,11,8),0.0625,100.0123,0)",
        "=DISC(DATE(2018,7,1),DATE(2048,1,1),97.975,100,1)",
        "=INTRATE(DATE(2008,2,15),DATE(2008,5,15),1000000,1014420,2)",
        "=RECEIVED(DATE(2008,2,15),DATE(2008,5,15),1000000,0.0575,2)",
        "=PRICE(DATE(2008,2,15),DATE(2017,11,15),0.0575,0.065,100,2,1)",
        "=PRICE(DATE(2008,2,15),DATE(2017,11,15),0.0575,0.065,100,4,3)",
        "=YIELD(DATE(2008,2,15),DATE(2016,11,15),0.0575,95.04287,100,2,4)",
        "=DEC2BIN(9,4)",
        "=DEC2BIN(-100)",
        "=DEC2BIN(512)",
        "=DEC2HEX(100,4)",
        "=DEC2HEX(-54)",
        "=DEC2OCT(58,3)",
        "=BIN2DEC(1100100)",
        "=BIN2DEC(1111111111)",
        "=BIN2HEX(11111011,4)",
        "=BIN2OCT(1001,3)",
        "=HEX2DEC(\"A5\")",
        "=HEX2DEC(\"FFFFFFFF5B\")",
        "=HEX2BIN(\"F\",8)",
        "=HEX2OCT(\"F\",3)",
        "=OCT2DEC(54)",
        "=OCT2DEC(7777777533)",
        "=OCT2BIN(3,3)",
        "=OCT2HEX(100,4)",
        "=BITAND(13,25)",
        "=BITOR(23,10)",
        "=BITXOR(5,3)",
        "=BITLSHIFT(4,2)",
        "=BITRSHIFT(13,2)",
        "=BITLSHIFT(4,-2)",
        "=BITAND(-1,1)",
        "=DELTA(5,4)",
        "=DELTA(5,5)",
        "=GESTEP(5,4)",
        "=GESTEP(-4,-5)",
        "=GESTEP(-1)",
        "=ERF(0.745)",
        "=ERF(1)",
        "=ERF(0.5,1)",
        "=ERFC(1)",
        "=ERF.PRECISE(0.745)",
        "=ERFC.PRECISE(1)",
        "=CONVERT(1,\"lbm\",\"kg\")",
        "=CONVERT(68,\"F\",\"C\")",
        "=CONVERT(2.5,\"ft\",\"sec\")",
        "=CONVERT(CONVERT(100,\"ft\",\"m\"),\"ft\",\"m\")",
        "=CONVERT(1,\"km\",\"mi\")",
        "=CONVERT(1,\"gal\",\"l\")",
        "=CONVERT(1,\"hr\",\"sec\")",
        "=CONVERT(1,\"kg\",\"g\")",
        "=CONVERT(1,\"m\",\"yd\")",
        "=CONVERT(1,\"in\",\"cm\")",
        "=CONVERT(20,\"C\",\"K\")",
        "=CONVERT(1,\"GB\",\"MB\")",
        "=CONVERT(1,\"Gibyte\",\"byte\")",
        "=COMPLEX(3,4)",
        "=COMPLEX(3,4,\"j\")",
        "=COMPLEX(0,1)",
        "=COMPLEX(1,0)",
        "=COMPLEX(0,-2.5)",
        "=COMPLEX(1,1,\"k\")",
        "=IMABS(\"3+4i\")",
        "=IMAGINARY(\"3+4i\")",
        "=IMREAL(\"6-9i\")",
        "=IMARGUMENT(\"3+4i\")",
        "=IMCONJUGATE(\"3+4i\")",
        "=IMSUM(\"3+4i\",\"5-3i\")",
        "=IMSUB(\"13+4i\",\"5+3i\")",
        "=IMPRODUCT(\"3+4i\",\"5-3i\")",
        "=IMPRODUCT(\"1+2i\",30)",
        "=IMDIV(\"-238+240i\",\"10+24i\")",
        "=IMPOWER(\"2+3i\",3)",
        "=IMSQRT(\"1+i\")",
        "=IMEXP(\"1+i\")",
        "=IMLN(\"3+4i\")",
        "=IMLOG10(\"3+4i\")",
        "=IMLOG2(\"3+4i\")",
        "=IMSIN(\"4+3i\")",
        "=IMCOS(\"1+i\")",
        "=IMTAN(\"4+3i\")",
        "=IMSINH(\"4+3i\")",
        "=IMCOSH(\"4+3i\")",
        "=IMSEC(\"4+3i\")",
        "=IMCSC(\"4+3i\")",
        "=IMCOT(\"4+3i\")",
        "=IMSECH(\"4+3i\")",
        "=IMCSCH(\"4+3i\")",
        "=IMABS(\"3+4j\")",
        "=IMREAL(\"abc\")",
        "=IMSUM(\"3+4i\",\"5-3j\")",
        "=IMREAL(\"2.5\")",
        "=IMREAL(\"-i\")",
        "=IMAGINARY(\"1e2+3i\")",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 10, *formula)?;
        sheet.write_formula(row, 11, *formula)?;
    }
    sheet.set_column_width(10, 60)?;
    Ok(())
}

/// The fifth batch of M4 functions: the probability distributions and the
/// statistical tests, with the samples Z.TEST and T.TEST read in A and B.
fn functions5(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Dist")?;
    for (i, v) in [3., 4., 5., 8., 9., 1., 2., 4., 5., 6.].iter().enumerate() {
        sheet.write(i as u32, 0, *v)?;
    }
    for (i, v) in [6., 19., 3., 2., 14., 4., 5., 17., 1., 11.]
        .iter()
        .enumerate()
    {
        sheet.write(i as u32, 1, *v)?;
    }
    let formulas = [
        "=NORM.DIST(42,40,1.5,TRUE)",
        "=NORM.DIST(42,40,1.5,FALSE)",
        "=NORM.INV(0.908789,40,1.5)",
        "=NORM.S.DIST(1.333333,TRUE)",
        "=NORM.S.DIST(1.333333,FALSE)",
        "=NORM.S.INV(0.908789)",
        "=NORMDIST(42,40,1.5,TRUE)",
        "=NORMINV(0.908789,40,1.5)",
        "=NORMSDIST(1.333333)",
        "=NORMSINV(0.908789)",
        "=NORM.S.INV(0)",
        "=NORM.INV(0.5,0,-1)",
        "=T.DIST(60,1,TRUE)",
        "=T.DIST(8,3,FALSE)",
        "=T.DIST.2T(1.959999998,60)",
        "=T.DIST.RT(1.959999998,60)",
        "=T.INV(0.75,2)",
        "=T.INV.2T(0.546449,60)",
        "=TDIST(1.959999998,60,2)",
        "=TDIST(1.959999998,60,1)",
        "=TINV(0.546449,60)",
        "=T.DIST(1,0.5,TRUE)",
        "=CHISQ.DIST(0.5,1,TRUE)",
        "=CHISQ.DIST(2,3,FALSE)",
        "=CHISQ.DIST.RT(18.307,10)",
        "=CHISQ.INV(0.93,1)",
        "=CHISQ.INV(0.6,2)",
        "=CHISQ.INV.RT(0.05,10)",
        "=CHIDIST(18.307,10)",
        "=CHIINV(0.05,10)",
        "=CHISQ.TEST({58,35;11,25;10,23},{45.35,47.65;17.56,18.44;16.09,16.91})",
        "=CHITEST({58,35;11,25;10,23},{45.35,47.65;17.56,18.44;16.09,16.91})",
        "=F.DIST(15.2069,6,4,TRUE)",
        "=F.DIST(15.2069,6,4,FALSE)",
        "=F.DIST.RT(15.2069,6,4)",
        "=F.INV(0.01,6,4)",
        "=F.INV.RT(0.01,6,4)",
        "=FDIST(15.2069,6,4)",
        "=FINV(0.01,6,4)",
        "=F.TEST({6,7,9,15,21},{20,28,31,38,40})",
        "=FTEST({6,7,9,15,21},{20,28,31,38,40})",
        "=BINOM.DIST(6,10,0.5,FALSE)",
        "=BINOM.DIST(6,10,0.5,TRUE)",
        "=BINOMDIST(6,10,0.5,FALSE)",
        "=BINOM.DIST.RANGE(60,0.75,48)",
        "=BINOM.DIST.RANGE(60,0.75,45,50)",
        "=BINOM.INV(6,0.5,0.75)",
        "=CRITBINOM(6,0.5,0.75)",
        "=NEGBINOM.DIST(10,5,0.25,TRUE)",
        "=NEGBINOM.DIST(10,5,0.25,FALSE)",
        "=NEGBINOMDIST(10,5,0.25)",
        "=POISSON.DIST(2,5,TRUE)",
        "=POISSON.DIST(2,5,FALSE)",
        "=POISSON(2,5,TRUE)",
        "=EXPON.DIST(0.2,10,TRUE)",
        "=EXPON.DIST(0.2,10,FALSE)",
        "=EXPONDIST(0.2,10,TRUE)",
        "=GAMMA.DIST(10.00001131,9,2,FALSE)",
        "=GAMMA.DIST(10.00001131,9,2,TRUE)",
        "=GAMMA.INV(0.068094,9,2)",
        "=GAMMADIST(10.00001131,9,2,TRUE)",
        "=GAMMAINV(0.068094,9,2)",
        "=GAMMA(2.5)",
        "=GAMMA(-3.75)",
        "=GAMMA(0)",
        "=GAMMALN(4)",
        "=GAMMALN.PRECISE(4)",
        "=GAMMA(171)",
        "=GAMMA(172)",
        "=BETA.DIST(2,8,10,TRUE,1,3)",
        "=BETA.DIST(2,8,10,FALSE,1,3)",
        "=BETA.INV(0.685470581,8,10,1,3)",
        "=BETADIST(2,8,10,1,3)",
        "=BETAINV(0.685470581,8,10,1,3)",
        "=BETA.DIST(0.5,2,3,TRUE)",
        "=LOGNORM.DIST(4,3.5,1.2,TRUE)",
        "=LOGNORM.DIST(4,3.5,1.2,FALSE)",
        "=LOGNORM.INV(0.039084,3.5,1.2)",
        "=LOGNORMDIST(4,3.5,1.2)",
        "=LOGINV(0.039084,3.5,1.2)",
        "=WEIBULL.DIST(105,20,100,TRUE)",
        "=WEIBULL.DIST(105,20,100,FALSE)",
        "=WEIBULL(105,20,100,TRUE)",
        "=HYPGEOM.DIST(1,4,8,20,TRUE)",
        "=HYPGEOM.DIST(1,4,8,20,FALSE)",
        "=HYPGEOMDIST(1,4,8,20)",
        "=CONFIDENCE.NORM(0.05,2.5,50)",
        "=CONFIDENCE.T(0.05,1,50)",
        "=CONFIDENCE(0.05,2.5,50)",
        "=Z.TEST(A1:A10,4)",
        "=Z.TEST(A1:A10,6)",
        "=ZTEST(A1:A10,4)",
        "=Z.TEST(A1:A10,4,2)",
        "=T.TEST(A1:A10,B1:B10,2,1)",
        "=T.TEST(A1:A10,B1:B10,1,2)",
        "=T.TEST(A1:A10,B1:B10,2,3)",
        "=TTEST(A1:A10,B1:B10,2,1)",
        "=STANDARDIZE(42,40,1.5)",
        "=PHI(0.75)",
        "=GAUSS(2)",
        "=PROB({0,1,2,3},{0.2,0.3,0.1,0.4},2)",
        "=PROB({0,1,2,3},{0.2,0.3,0.1,0.4},1,3)",
        "=FISHER(0.75)",
        "=FISHERINV(0.972955)",
        "=NORM.S.DIST(-8,TRUE)",
        "=NORM.S.INV(0.000001)",
        "=CHISQ.INV.RT(0.5,100)",
        "=T.INV(0.0001,5)",
        "=BETA.INV(0.001,0.5,0.5)",
        "=GAMMA.INV(0.999,0.3,1)",
        "=F.INV(0.999,2,3)",
        "=CHISQ.DIST(1000,2,TRUE)",
        "=T.DIST(-3,10,TRUE)",
        "=BINOM.DIST(300,1000,0.3,TRUE)",
        "=POISSON.DIST(100,100,TRUE)",
        "=GAMMALN.PRECISE(0.5)",
        "=GAMMA(0.5)^2",
        "=BETA.DIST(0.3,0.5,0.5,TRUE)",
        "=HYPGEOM.DIST(3,10,30,100,TRUE)",
        "=NEGBINOM.DIST(0,1,0.5,TRUE)",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32;
        sheet.write(row, 3, *formula)?;
        sheet.write_formula(row, 4, *formula)?;
    }
    sheet.set_column_width(3, 60)?;
    Ok(())
}

/// The sixth batch of M4 functions: regular expressions, and CELL and INFO
/// over cells with number formats, alignment, protection and a set width.
fn functions6(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Info")?;
    // A1:A12: numbers in the built-in formats CELL("format") codes; B1 a
    // right-aligned text, B2 an unlocked cell, column C 20 wide.
    let formats = [
        "0",
        "#,##0",
        "0.00",
        "#,##0.00",
        "$#,##0_);($#,##0)",
        "$#,##0_);[Red]($#,##0)",
        "0%",
        "0.00E+00",
        "m/d/yy",
        "d-mmm-yy",
        "h:mm AM/PM",
        "h:mm:ss",
    ];
    for (i, code) in formats.iter().enumerate() {
        let format = Format::new().set_num_format(*code);
        sheet.write_with_format(i as u32, 0, 1234.5, &format)?;
    }
    sheet.write_with_format(0, 1, "right", &Format::new().set_align(FormatAlign::Right))?;
    sheet.write_with_format(1, 1, 7, &Format::new().set_unlocked())?;
    sheet.write(2, 1, "left")?;
    sheet.set_column_width(2, 20)?;
    let formulas = [
        "=_xlfn.REGEXTEST(\"Hello World\",\"o W\")",
        "=_xlfn.REGEXTEST(\"Hello World\",\"^hello\")",
        "=_xlfn.REGEXTEST(\"Hello World\",\"^hello\",1)",
        "=_xlfn.REGEXTEST(\"abc123\",\"\\d+\")",
        "=_xlfn.REGEXTEST(\"abc\",\"[\")",
        "=_xlfn.REGEXTEST(123,\"2\")",
        "=_xlfn.REGEXEXTRACT(\"Phone: 555-1234 and 555-9876\",\"\\d{3}-\\d{4}\")",
        "=TEXTJOIN(\"|\",,_xlfn.REGEXEXTRACT(\"Phone: 555-1234 and 555-9876\",\"\\d{3}-\\d{4}\",1))",
        "=TEXTJOIN(\"|\",,_xlfn.REGEXEXTRACT(\"Phone: 555-1234 and 555-9876\",\"(\\d{3})-(\\d{4})\",2))",
        "=_xlfn.REGEXEXTRACT(\"abc\",\"\\d\")",
        "=_xlfn.REGEXEXTRACT(\"abc\",\"(x)?b\",2)",
        "=SUM(--_xlfn.REGEXEXTRACT(\"a1b22c333\",\"\\d+\",1))",
        "=_xlfn.REGEXEXTRACT(\"Hello World\",\"(?<first>\\w+)\")",
        "=_xlfn.REGEXREPLACE(\"Hello World\",\"o\",\"0\")",
        "=_xlfn.REGEXREPLACE(\"Hello World\",\"o\",\"0\",2)",
        "=_xlfn.REGEXREPLACE(\"Hello World\",\"(\\w+) (\\w+)\",\"$2 $1\")",
        "=_xlfn.REGEXREPLACE(\"Hello World\",\"o\",\"0\",-1)",
        "=_xlfn.REGEXREPLACE(\"Hello World\",\"o\",\"0\",5)",
        "=_xlfn.REGEXREPLACE(\"aaa\",\"a*\",\"-\")",
        "=_xlfn.REGEXREPLACE(\"Hello\",\"l\",\"$0$0\")",
        "=_xlfn.REGEXREPLACE(\"abc\",\"(a)(b)(c)\",\"$3$2$1\")",
        "=_xlfn.REGEXREPLACE(\"abc\",\"b\",\"$$\")",
        "=_xlfn.REGEXREPLACE(\"abc\",\"\",\"-\")",
        "=CELL(\"address\",B2)",
        "=CELL(\"col\",B2)",
        "=CELL(\"row\",B2)",
        "=CELL(\"contents\",A1)",
        "=CELL(\"contents\",D1:D3)",
        "=CELL(\"type\",A1)",
        "=CELL(\"type\",B1)",
        "=CELL(\"type\",D1)",
        "=CELL(\"format\",A1)",
        "=CELL(\"format\",A2)",
        "=CELL(\"format\",A3)",
        "=CELL(\"format\",A4)",
        "=CELL(\"format\",A5)",
        "=CELL(\"format\",A6)",
        "=CELL(\"format\",A7)",
        "=CELL(\"format\",A8)",
        "=CELL(\"format\",A9)",
        "=CELL(\"format\",A10)",
        "=CELL(\"format\",A11)",
        "=CELL(\"format\",A12)",
        "=CELL(\"format\",B1)",
        "=CELL(\"prefix\",B1)",
        "=CELL(\"prefix\",B3)",
        "=CELL(\"prefix\",A1)",
        "=CELL(\"protect\",A1)",
        "=CELL(\"protect\",B2)",
        "=INDEX(CELL(\"width\",A1),1)",
        "=INDEX(CELL(\"width\",A1),2)",
        "=INDEX(CELL(\"width\",C1),1)",
        "=INDEX(CELL(\"width\",C1),2)",
        "=CELL(\"color\",A5)",
        "=CELL(\"color\",A6)",
        "=CELL(\"parentheses\",A5)",
        "=CELL(\"nothing\",A1)",
        "=INFO(\"numfile\")",
        "=INFO(\"recalc\")",
        "=INFO(\"nothing\")",
    ];
    for (i, formula) in formulas.iter().enumerate() {
        let row = i as u32;
        sheet.write(row, 4, *formula)?;
        sheet.write_formula(row, 5, *formula)?;
    }
    sheet.set_column_width(4, 70)?;
    Ok(())
}

/// A workbook on the 1904 date system, which Mac Excel offered as the
/// default for years. Its serials are 1462 lower than 1900 ones.
fn dates_1904(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Dates1904")?;
    title(
        sheet,
        "1904 date system: B2 shows 2026-11-07 as serial 44871",
    )?;
    let date = Format::new().set_num_format("yyyy-mm-dd");
    let datetime = Format::new().set_num_format("yyyy-mm-dd h:mm");
    sheet.write(1, 0, "typed date")?;
    sheet.write_number_with_format(1, 1, 44871., &date)?;
    sheet.write(2, 0, "epoch")?;
    sheet.write_number_with_format(2, 1, 0., &date)?;
    sheet.write(3, 0, "DATE()")?;
    sheet.write_formula_with_format(3, 1, "=DATE(2026,11,7)", &date)?;
    sheet.write(4, 0, "YEAR of B2")?;
    sheet.write_formula(4, 1, "=YEAR(B2)")?;
    sheet.write(5, 0, "B2+1 day")?;
    sheet.write_formula_with_format(5, 1, "=B2+1", &date)?;
    sheet.write(6, 0, "with time")?;
    sheet.write_number_with_format(6, 1, 44871.5, &datetime)?;
    sheet.write(7, 0, "WEEKDAY of B2")?;
    sheet.write_formula(7, 1, "=WEEKDAY(B2)")?;
    sheet.write(8, 0, "EDATE +1")?;
    sheet.write_formula_with_format(8, 1, "=EDATE(B2,1)", &date)?;
    sheet.write(9, 0, "TEXT")?;
    sheet.write_formula(9, 1, "=TEXT(B2,\"dddd d mmmm yyyy\")")?;
    sheet.set_column_width(0, 16)?;
    sheet.set_column_width(1, 20)?;
    Ok(())
}

fn hidden_sheets(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let first = wb.add_worksheet();
    first.set_name("Visible")?;
    title(
        first,
        "Hidden and very hidden sheets, read through formulas",
    )?;
    first.write_formula(1, 0, "=Hidden!A1+VeryHidden!A1")?;
    first.set_tab_color("#FF9900");
    let hidden = wb.add_worksheet();
    hidden.set_name("Hidden")?;
    hidden.write(0, 0, 10)?;
    hidden.set_hidden(true);
    let very = wb.add_worksheet();
    very.set_name("VeryHidden")?;
    very.write(0, 0, 32)?;
    very.set_very_hidden(true);
    let last = wb.add_worksheet();
    last.set_name("Also visible")?;
    last.write(0, 0, "the second visible sheet")?;
    last.set_tab_color("#00B050");
    Ok(())
}

fn filters(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Filters")?;
    sheet.write(0, 0, "Region")?;
    sheet.write(0, 1, "Amount")?;
    sheet.write(0, 2, "Note")?;
    let rows = [
        ("East", 100., "a"),
        ("West", 250., "b"),
        ("East", 75., "c"),
        ("North", 300., "d"),
        ("West", 50., "e"),
        ("South", 125., "f"),
    ];
    for (i, (region, amount, note)) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write(row, 0, *region)?;
        sheet.write(row, 1, *amount)?;
        sheet.write(row, 2, *note)?;
    }
    sheet.autofilter(0, 0, 6, 2)?;
    sheet.filter_column(
        0,
        &FilterCondition::new()
            .add_list_filter("East")
            .add_list_filter("West"),
    )?;
    sheet.filter_column(
        1,
        &FilterCondition::new().add_custom_filter(FilterCriteria::GreaterThan, 60),
    )?;
    Ok(())
}

fn tables(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Tables")?;
    title(
        sheet,
        "A table named Sales with a totals row, and a structured reference",
    )?;
    for (i, (item, q1, q2)) in [("apples", 10., 12.), ("pears", 7., 9.), ("figs", 3., 4.)]
        .iter()
        .enumerate()
    {
        let row = i as u32 + 3;
        sheet.write(row, 0, *item)?;
        sheet.write(row, 1, *q1)?;
        sheet.write(row, 2, *q2)?;
    }
    let table = Table::new()
        .set_name("Sales")
        .set_total_row(true)
        .set_columns(&[
            TableColumn::new()
                .set_header("Item")
                .set_total_label("Total"),
            TableColumn::new()
                .set_header("Q1")
                .set_total_function(TableFunction::Sum),
            TableColumn::new()
                .set_header("Q2")
                .set_total_function(TableFunction::Sum),
            TableColumn::new()
                .set_header("Both")
                .set_formula("=[@Q1]+[@Q2]")
                .set_total_function(TableFunction::Sum),
        ]);
    sheet.add_table(2, 0, 6, 3, &table)?;
    sheet.write(8, 0, "=SUM(Sales[Q1])")?;
    sheet.write_formula(8, 1, "=SUM(Sales[Q1])")?;
    Ok(())
}

fn notes(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Notes")?;
    title(sheet, "Cell notes (legacy comments) on B2 and C4")?;
    sheet.write(1, 1, 42)?;
    sheet.insert_note(1, 1, &Note::new("The answer.").set_author("zcel"))?;
    sheet.write(3, 2, "text")?;
    sheet.insert_note(
        3,
        2,
        &Note::new("A longer note\nover two lines.").set_author("zcel"),
    )?;
    Ok(())
}

fn hyperlinks(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Links")?;
    title(
        sheet,
        "Hyperlinks: web, mail, internal, and the HYPERLINK function",
    )?;
    sheet.write_url(1, 0, Url::new("https://example.com").set_text("Example"))?;
    sheet.write_url(2, 0, Url::new("mailto:nobody@example.com"))?;
    sheet.write_url(
        3,
        0,
        Url::new("internal:Links!A1").set_text("Back to the top"),
    )?;
    sheet.write_formula(4, 0, "=HYPERLINK(\"https://example.org\",\"function\")")?;
    Ok(())
}

fn charts(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Charts")?;
    title(sheet, "A column chart and a line chart over B2:C6")?;
    for (i, (label, a, b)) in [
        ("Jan", 10., 4.),
        ("Feb", 40., 8.),
        ("Mar", 50., 15.),
        ("Apr", 20., 16.),
        ("May", 10., 23.),
    ]
    .iter()
    .enumerate()
    {
        let row = i as u32 + 1;
        sheet.write(row, 0, *label)?;
        sheet.write(row, 1, *a)?;
        sheet.write(row, 2, *b)?;
    }
    let mut column = Chart::new(ChartType::Column);
    column
        .add_series()
        .set_categories(("Charts", 1, 0, 5, 0))
        .set_values(("Charts", 1, 1, 5, 1))
        .set_name("A");
    column.title().set_name("Columns");
    sheet.insert_chart(1, 4, &column)?;
    let mut line = Chart::new(ChartType::Line);
    line.add_series()
        .set_categories(("Charts", 1, 0, 5, 0))
        .set_values(("Charts", 1, 2, 5, 2))
        .set_name("B");
    sheet.insert_chart(17, 4, &line)?;
    Ok(())
}

fn images(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Images")?;
    title(sheet, "A small picture at B3 and another, scaled, at E3")?;
    let image = Image::new_from_buffer(include_bytes!("data/dot.png"))?;
    sheet.insert_image(2, 1, &image)?;
    let scaled = Image::new_from_buffer(include_bytes!("data/dot.png"))?
        .set_scale_width(3.)
        .set_scale_height(2.)
        .set_alt_text("a blue square");
    sheet.insert_image(2, 4, &scaled)?;
    Ok(())
}

fn print(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Print")?;
    title(
        sheet,
        "Landscape, a header and footer, a print area, and sheet protection",
    )?;
    for row in 1..=20u32 {
        sheet.write(row, 0, f64::from(row))?;
        sheet.write(row, 1, f64::from(row * row))?;
    }
    sheet.set_landscape();
    sheet.set_header("&CReport &P of &N");
    sheet.set_footer("&L&D&RConfidential");
    sheet.set_print_area(0, 0, 20, 1)?;
    sheet.set_repeat_rows(0, 0)?;
    sheet.protect();
    let unlocked = Format::new().set_unlocked();
    sheet.write_with_format(22, 0, "unlocked", &unlocked)?;
    Ok(())
}

fn rich_text(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Rich")?;
    title(sheet, "Rich text: formatting runs inside one cell")?;
    let bold = Format::new().set_bold();
    let red = Format::new().set_font_color("#FF0000").set_italic();
    let plain = Format::new();
    sheet.write_rich_string(
        1,
        0,
        &[(&bold, "Bold"), (&plain, " then "), (&red, "red italic")],
    )?;
    sheet.write_rich_string(2, 0, &[(&plain, "Plain "), (&bold, "end")])?;
    sheet.write(3, 0, "plain text")?;
    Ok(())
}

fn macros(wb: &mut Workbook) -> std::result::Result<(), XlsxError> {
    let sheet = wb.add_worksheet();
    sheet.set_name("Macros")?;
    title(
        sheet,
        "An .xlsm with a VBA project (the rust_xlsxwriter sample)",
    )?;
    sheet.write(1, 0, 1)?;
    sheet.write_formula(2, 0, "=A2+1")?;
    let dir = tempfile_dir();
    let project = dir.join("vbaProject.bin");
    std::fs::write(&project, include_bytes!("data/vbaProject.bin")).map_err(XlsxError::IoError)?;
    wb.add_vba_project(&project)?;
    wb.set_vba_name("ThisWorkbook")?;
    let sheet = wb.worksheet_from_index(0)?;
    sheet.set_vba_name("Sheet1")?;
    Ok(())
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("zcel-make-fixtures");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `bytes` with `date1904="1"` on `<workbookPr>`, which the writer cannot
/// set itself.
fn with_1904_dates(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        if name == "xl/workbook.xml" {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            let xml = if xml.contains("<workbookPr/>") {
                xml.replace("<workbookPr/>", "<workbookPr date1904=\"1\"/>")
            } else {
                xml.replacen("<workbookPr", "<workbookPr date1904=\"1\"", 1)
            };
            assert!(
                xml.contains("date1904"),
                "workbook.xml has a workbookPr element"
            );
            out.start_file(name, zip::write::SimpleFileOptions::default())?;
            out.write_all(xml.as_bytes())?;
        } else {
            out.raw_copy_file(entry)?;
        }
    }
    Ok(out.finish()?.into_inner())
}
