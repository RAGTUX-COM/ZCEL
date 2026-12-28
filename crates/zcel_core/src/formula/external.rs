//! References to other workbooks as formula text has them:
//! `'C:\Money\[Budget.xlsx]Sheet1'!A1`, `[Budget.xlsx]Sheet1!A1` for a
//! workbook whose folder is not known (or, as Excel shows it, one that is
//! open), `[1]Sheet1!A1` as files write it, and a name of the other
//! workbook, `'C:\Money\Budget.xlsx'!Rate` or `[1]!Rate`.
//!
//! A workbook is called by its path in one piece, `C:\Money\Budget.xlsx`,
//! or by its number in a file.

use super::parse::{Token, parse_cell_ref, quote_sheet_name, rewrite_tokens, whole_lines_at};
use crate::CellRange;

/// The endings of files Excel links to, which tell `Budget.xlsx!Rate`
/// from a name on a sheet that is not there.
const WORKBOOKS: [&str; 10] = [
    ".xlsx", ".xlsm", ".xlsb", ".xls", ".xltx", ".xltm", ".xlt", ".xlam", ".ods", ".csv",
];

/// The part of a path after its folder: the workbook's file name.
pub fn book_file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The workbook and sheet a prefix (what stands before `!`, without its
/// quotes) names, with no sheet for the prefix of a workbook's own names.
/// `None` for a prefix that names no other workbook.
pub(crate) fn split_prefix(prefix: &str) -> Option<(String, Option<&str>)> {
    if let Some(open) = prefix.rfind('[') {
        let (folder, rest) = (&prefix[..open], &prefix[open + 1..]);
        let (name, sheet) = rest.split_once(']')?;
        if name.is_empty() {
            return None;
        }
        return Some((
            format!("{folder}{name}"),
            (!sheet.is_empty()).then_some(sheet),
        ));
    }
    let lower = prefix.to_ascii_lowercase();
    WORKBOOKS
        .iter()
        .any(|end| lower.ends_with(end) && lower.len() > end.len())
        .then(|| (prefix.to_owned(), None))
}

/// The prefix that names `sheet` of the workbook at `path`, or its names,
/// with its quotes where it needs them and without the `!`.
pub(crate) fn prefix(path: &str, sheet: Option<&str>) -> String {
    let name = book_file_name(path);
    let folder = &path[..path.len() - name.len()];
    let numbered = path.bytes().all(|b| b.is_ascii_digit());
    let (text, plain) = match sheet {
        Some(sheet) => (
            format!("{folder}[{name}]{sheet}"),
            folder.is_empty()
                && !quote_sheet_name(sheet).starts_with('\'')
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')),
        ),
        None if numbered => (format!("[{path}]"), true),
        None => (
            path.to_owned(),
            folder.is_empty() && !quote_sheet_name(name).starts_with('\''),
        ),
    };
    if plain {
        text
    } else {
        format!("'{}'", text.replace('\'', "''"))
    }
}

/// What a formula reads of another workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalRead {
    Cells {
        book: String,
        sheet: String,
        range: CellRange,
    },
    Name {
        book: String,
        name: String,
    },
}

impl ExternalRead {
    pub fn book(&self) -> &str {
        match self {
            Self::Cells { book, .. } | Self::Name { book, .. } => book,
        }
    }
}

/// Every reference to another workbook in formula text, found token by
/// token, so that a formula zcel cannot read gives its own too.
pub fn external_reads(src: &str) -> Vec<ExternalRead> {
    // Only these can name another workbook.
    if !src.contains('!') {
        return Vec::new();
    }
    let tokens = rewrite_tokens(src);
    let ident = |i: usize| match tokens.get(i) {
        Some((Token::Ident(text), _, _)) => Some(text.as_str()),
        _ => None,
    };
    let mut out = Vec::new();
    for (i, (token, _, _)) in tokens.iter().enumerate() {
        let Token::Sheet(text) = token else {
            continue;
        };
        let Some((book, sheet)) = split_prefix(text) else {
            continue;
        };
        let Some(sheet) = sheet else {
            if let Some(name) = ident(i + 1) {
                let name = name.to_owned();
                out.push(ExternalRead::Name { book, name });
            }
            continue;
        };
        let colon = matches!(tokens.get(i + 2), Some((Token::Colon, _, _)));
        let range = match ident(i + 1).and_then(parse_cell_ref) {
            Some(start) => {
                let end = colon
                    .then(|| ident(i + 3).and_then(parse_cell_ref))
                    .flatten();
                Some(CellRange::new(start, end.unwrap_or(start)))
            }
            None => whole_lines_at(&tokens, i + 1),
        };
        if let Some(range) = range {
            out.push(ExternalRead::Cells {
                book,
                sheet: sheet.to_owned(),
                range,
            });
        }
    }
    out
}

/// Formula text with the workbooks and sheets of its external references
/// changed: `f` is given what the text calls the workbook (its path, or
/// its number in a file) and the sheet, and gives what to call them, or
/// `None` to leave the reference as it is.
pub fn map_externals(src: &str, f: &dyn Fn(&str, Option<&str>) -> Option<ExternalPlace>) -> String {
    if !src.contains('!') {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (token, start, end) in &rewrite_tokens(src) {
        let Token::Sheet(text) = token else {
            continue;
        };
        let Some((book, sheet)) = split_prefix(text) else {
            continue;
        };
        let Some(place) = f(&book, sheet) else {
            continue;
        };
        out.push_str(&src[copied..*start]);
        out.push_str(&prefix(&place.book, place.sheet.as_deref().or(sheet)));
        out.push('!');
        copied = *end;
    }
    out.push_str(&src[copied..]);
    out
}

/// What [`map_externals`] calls a workbook, and the sheet where that
/// changes too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalPlace {
    pub book: String,
    pub sheet: Option<String>,
}

/// Formula text with the workbooks of its external references renamed:
/// `f` maps the path or number of each to its replacement, or `None` to
/// leave it. Files number the workbooks; zcel holds their paths.
pub fn map_external_books(src: &str, f: &dyn Fn(&str) -> Option<String>) -> String {
    map_externals(src, &|book, _| {
        f(book).map(|book| ExternalPlace { book, sheet: None })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_are_read_and_written() {
        for (text, book, sheet) in [
            ("[1]Sheet1", "1", Some("Sheet1")),
            ("[Budget.xlsx]Q 1", "Budget.xlsx", Some("Q 1")),
            (r"C:\a b\[B.xlsx]S", r"C:\a b\B.xlsx", Some("S")),
            ("[1]", "1", None),
            (r"C:\a\B.xlsx", r"C:\a\B.xlsx", None),
            ("B.XLSX", "B.XLSX", None),
        ] {
            let expected = Some((book.to_owned(), sheet));
            assert_eq!(split_prefix(text), expected, "{text}");
        }
        for text in ["Sheet1", "Sheet1:Sheet3", "Q1.Data", ".xlsx", "[]S"] {
            assert_eq!(split_prefix(text), None, "{text}");
        }
        // As Excel writes them.
        assert_eq!(prefix("Source.xlsx", Some("Sheet1")), "[Source.xlsx]Sheet1");
        assert_eq!(
            prefix("Source.xlsx", Some("My Data's")),
            "'[Source.xlsx]My Data''s'"
        );
        assert_eq!(
            prefix("Other one.xlsx", Some("Sheet1")),
            "'[Other one.xlsx]Sheet1'"
        );
        assert_eq!(
            prefix(r"C:\a\Source.xlsx", Some("Sheet1")),
            r"'C:\a\[Source.xlsx]Sheet1'"
        );
        assert_eq!(prefix("Source.xlsx", None), "Source.xlsx");
        assert_eq!(prefix(r"C:\a\Source.xlsx", None), r"'C:\a\Source.xlsx'");
        assert_eq!(prefix("2", Some("Sheet1")), "[2]Sheet1");
        assert_eq!(prefix("2", None), "[2]");
    }

    #[test]
    fn workbooks_are_renamed_in_text() {
        let to = |book: &str| (book == "1").then(|| r"C:\a\B.xlsx".to_owned());
        let text = r#"SUM([1]Sheet1!A1:B2,"[1]Sheet1!A1")+[1]!Rate*[2]Sheet1!A1+'[1]My Data'!B2"#;
        let named = r#"SUM('C:\a\[B.xlsx]Sheet1'!A1:B2,"[1]Sheet1!A1")+'C:\a\B.xlsx'!Rate*[2]Sheet1!A1+'C:\a\[B.xlsx]My Data'!B2"#;
        assert_eq!(map_external_books(text, &to), named);
        let back = |book: &str| (book == r"C:\a\B.xlsx").then(|| "1".to_owned());
        assert_eq!(map_external_books(named, &back), text);
    }

    #[test]
    fn what_a_formula_reads_of_other_workbooks() {
        let cells = |book: &str, sheet: &str, from: &str, to: &str| ExternalRead::Cells {
            book: book.into(),
            sheet: sheet.into(),
            range: CellRange::new(from.parse().unwrap(), to.parse().unwrap()),
        };
        assert_eq!(
            external_reads(r"[1]S!$A$1+SUM('C:\a\[B.xlsx]T'!B2:C$9)+Sheet1!A1+B.xlsx!Rate"),
            [
                cells("1", "S", "A1", "A1"),
                cells(r"C:\a\B.xlsx", "T", "B2", "C9"),
                ExternalRead::Name {
                    book: "B.xlsx".into(),
                    name: "Rate".into()
                },
            ]
        );
        let ExternalRead::Cells { range, .. } = &external_reads("SUM([1]S!D:E)")[0] else {
            panic!("cells");
        };
        assert_eq!(*range, CellRange::columns(3, 4));
        let ExternalRead::Cells { range, .. } = &external_reads("SUM([1]S!$2:$5)")[0] else {
            panic!("cells");
        };
        assert_eq!(*range, CellRange::rows_span(1, 4));
    }
}
