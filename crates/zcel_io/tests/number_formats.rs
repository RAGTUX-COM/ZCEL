//! Number formats in the file as Excel writes them, so that Excel knows
//! its own Comma, Currency and Accounting again.

use std::io::Read;
use std::path::Path;

use zcel_core::{Book, CellRange, CellRef, NumberFormat, StylePatch};

/// Each code as zcel has it, the id Excel saves it with (0 for one of the
/// file's own) and, when Excel writes it out, its code there.
const CODES: [(&str, u32, Option<&str>); 10] = [
    // The ribbon's Comma Style and Accounting Number Format, and Format
    // Cells' without decimals.
    (
        r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#,
        43,
        Some(r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#),
    ),
    (
        r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
        44,
        Some(r#"_("$"* #,##0.00_);_("$"* \(#,##0.00\);_("$"* "-"??_);_(@_)"#),
    ),
    (
        r#"_(* #,##0_);_(* (#,##0);_(* "-"_);_(@_)"#,
        41,
        Some(r#"_(* #,##0_);_(* \(#,##0\);_(* "-"_);_(@_)"#),
    ),
    (
        r#"_($* #,##0_);_($* (#,##0);_($* "-"_);_(@_)"#,
        42,
        Some(r#"_("$"* #,##0_);_("$"* \(#,##0\);_("$"* "-"_);_(@_)"#),
    ),
    (
        "$#,##0.00_);[Red]($#,##0.00)",
        8,
        Some(r###""$"#,##0.00_);[Red]\("$"#,##0.00\)"###),
    ),
    ("#,##0.00_);(#,##0.00)", 39, None),
    ("0%", 9, None),
    ("m/d/yyyy", 14, None),
    ("$#,##0.00", 0, Some(r###""$"#,##0.00"###)),
    ("yyyy-mm-dd", 0, Some(r"yyyy\-mm\-dd")),
];

fn styles(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name("xl/styles.xml").unwrap();
    part.read_to_string(&mut xml).unwrap();
    xml.replace("&quot;", "\"")
}

#[test]
fn formats_are_saved_as_excel_saves_them() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let at = |row: usize| CellRef::new(row as u32, 0);
    for (row, (code, ..)) in CODES.iter().enumerate() {
        book.set_input(sheet, at(row), "1234.5").unwrap();
        book.set_format(sheet, CellRange::single(at(row)), NumberFormat::new(*code));
    }
    // The ribbon's button puts a cell in the style too.
    let style = StylePatch {
        named_style: Some(Some(zcel_core::StyleName::named("Comma"))),
        ..StylePatch::default()
    };
    book.set_style(sheet, CellRange::single(at(0)), style);
    let dir = std::env::var_os("ZCEL_ORACLE_DIR").map_or_else(
        || Path::new(env!("CARGO_TARGET_TMPDIR")).to_owned(),
        Into::into,
    );
    let path = dir.join("number-formats.xlsx");
    let _ = std::fs::remove_file(&path);
    zcel_io::save(&book, sheet, &path).unwrap();
    // Saved over itself, the file stays so.
    for _ in 0..2 {
        let xml = styles(&path);
        let formats = xml.split("</numFmts>").next().unwrap();
        for (code, id, excels) in CODES {
            let id_is = format!("numFmtId=\"{id}\"");
            let cells = xml.split("<cellXfs").nth(1).unwrap();
            assert!(cells.contains(&id_is), "{code}");
            match excels {
                Some(excels) if id == 0 => {
                    let own = format!(" formatCode=\"{excels}\"/>");
                    assert!(formats.contains(&own), "{own} in {formats}");
                }
                Some(excels) => {
                    let whole = format!("<numFmt {id_is} formatCode=\"{excels}\"/>");
                    assert!(formats.contains(&whole), "{whole} in {formats}");
                }
                None => assert!(!formats.contains(&id_is), "{code}"),
            }
        }
        let loaded = zcel_io::load(&path).unwrap().book;
        let sheet = loaded.first_sheet();
        for row in 0..CODES.len() {
            assert_eq!(loaded.display(sheet, at(row)), book.display(sheet, at(row)));
        }
        zcel_io::save(&loaded, sheet, &path).unwrap();
    }
}

/// The formats formulas give their cells when entered, and Ctrl+Shift+3's:
/// the short date is Excel's built-in format 14, which follows the
/// computer's settings there, and so for the others. Every kind of file
/// zcel writes gives them back.
#[test]
fn the_formats_formulas_give_are_excels_own_in_every_file() {
    const GIVEN: [(&str, &str, u32); 7] = [
        ("=DATE(2026,1,2)", "m/d/yyyy", 14),
        ("=A1+7", "m/d/yyyy", 14),
        ("=NOW()", "m/d/yyyy h:mm", 22),
        ("=TIME(9,0,0)", "h:mm AM/PM", 18),
        ("=PMT(0.05/12,12,1000)", "$#,##0.00_);[Red]($#,##0.00)", 8),
        ("=IRR({-5,3,4})", "0%", 9),
        ("46000", "d-mmm-yy", 15),
    ];
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let at = |row: usize| CellRef::new(row as u32, 0);
    for (row, (input, ..)) in GIVEN.iter().enumerate() {
        book.set_input(sheet, at(row), input).unwrap();
    }
    let chosen = CellRange::single(at(6));
    book.set_format(sheet, chosen, NumberFormat::new("d-mmm-yy"));
    // A formula in a file with no format: opening it gives it none.
    book.apply_inputs(&[(sheet, at(7), "=A1+1".into())]);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for kind in ["xlsx", "xlsb", "xls", "ods"] {
        let path = dir.join(format!("formula-formats.{kind}"));
        let _ = std::fs::remove_file(&path);
        zcel_io::save(&book, sheet, &path).unwrap();
        let loaded = zcel_io::load(&path).unwrap().book;
        let sheet = loaded.first_sheet();
        for (row, (input, code, _)) in GIVEN.iter().enumerate() {
            let format = loaded.format_at(sheet, at(row)).expect(input);
            // An .ods file has no codes: they are made again from its parts.
            if kind == "ods" {
                assert_eq!(loaded.display(sheet, at(1)).as_deref(), Some("1/9/2026"));
                continue;
            }
            let plain = format.code().replace("\"$\"", "$");
            assert_eq!(plain, *code, "{input} in .{kind}");
        }
        assert_eq!(loaded.format_at(sheet, at(7)), None, ".{kind}");
        // What it says of them in the end, as the ids of an .xlsx file.
        if kind != "ods" {
            let again = dir.join(format!("formula-formats-{kind}.xlsx"));
            let _ = std::fs::remove_file(&again);
            zcel_io::save(&loaded, sheet, &again).unwrap();
            let xml = styles(&again);
            let cells = xml.split("<cellXfs").nth(1).unwrap();
            for (input, _, id) in GIVEN {
                let id = format!("numFmtId=\"{id}\"");
                assert!(cells.contains(&id), "{input} in .{kind}: {cells}");
            }
        }
    }
}
