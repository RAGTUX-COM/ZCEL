//! Delimiter-separated text: CSV files and the tab-separated text that
//! spreadsheets exchange on the clipboard.
//!
//! Quoting follows RFC 4180: a field containing the delimiter, a quote or a
//! line break is wrapped in `"`, with embedded quotes doubled.

/// Splits `text` into rows of fields. Accepts `\n`, `\r\n` and `\r` line
/// endings; a final line ending does not add an empty row.
pub fn parse(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    let mut field_start = true;
    // Whether anything has been read since the last row ended.
    let mut pending = false;

    while let Some(c) = chars.next() {
        pending = true;
        if in_quotes {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field_start => {
                in_quotes = true;
                field_start = false;
            }
            c if c == delimiter => {
                row.push(std::mem::take(&mut field));
                field_start = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                field_start = true;
                pending = false;
            }
            c => {
                field.push(c);
                field_start = false;
            }
        }
    }
    if pending {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Joins rows of fields, quoting where needed.
pub fn write<R, F>(rows: R, delimiter: char, newline: &str) -> String
where
    R: IntoIterator,
    R::Item: IntoIterator<Item = F>,
    F: AsRef<str>,
{
    let mut out = String::new();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push_str(newline);
        }
        for (j, field) in row.into_iter().enumerate() {
            if j > 0 {
                out.push(delimiter);
            }
            let field = field.as_ref();
            if field.contains([delimiter, '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&field.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(field);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quotes_and_line_endings() {
        let text = "a,\"b,c\",\"say \"\"hi\"\"\"\r\n1,,\"multi\nline\"\n\nlast";
        assert_eq!(
            parse(text, ','),
            [
                vec!["a", "b,c", "say \"hi\""],
                vec!["1", "", "multi\nline"],
                vec![""],
                vec!["last"],
            ]
        );
        assert_eq!(parse("x\ty\n", '\t'), [vec!["x", "y"]]);
        assert!(parse("", ',').is_empty());
        assert_eq!(parse("\"\"", ','), [vec![""]]);
    }

    #[test]
    fn round_trips() {
        let rows = vec![
            vec!["plain", "with,comma", "with \"quote\""],
            vec!["line\nbreak", "", "x"],
        ];
        let text = write(&rows, ',', "\r\n");
        assert_eq!(
            text,
            "plain,\"with,comma\",\"with \"\"quote\"\"\"\r\n\"line\nbreak\",,x"
        );
        assert_eq!(parse(&text, ','), rows);
    }
}
