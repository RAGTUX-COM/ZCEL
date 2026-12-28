//! Structured references in formula text: writing one out again, and
//! rewriting the ones a formula holds, for a renamed table or column, for
//! the form files store, or for plain cell references when a table goes.

use super::StructuredRef;
use super::parse::{Token, tokenize};

impl StructuredRef {
    /// The reference as Excel shows it: `Sales[Q1]`, `[@Q1]`,
    /// `Sales[[#Headers],[Q1]:[Q2]]`.
    pub fn to_formula(&self) -> String {
        self.render(self.table.as_deref(), false)
    }

    /// The reference as files store it, in `table` when it names none:
    /// `Sales[[#This Row],[Q1]]` for `[@Q1]`.
    pub fn to_file(&self, table: &str) -> String {
        self.render(Some(self.table.as_deref().unwrap_or(table)), true)
    }

    fn render(&self, table: Option<&str>, file: bool) -> String {
        let columns: Vec<&str> = match &self.columns {
            None => Vec::new(),
            Some((a, None)) => vec![a.as_str()],
            Some((a, Some(b))) => vec![a.as_str(), b.as_str()],
        };
        let column_part = || match columns.as_slice() {
            [a] => format!("[{}]", escape(a)),
            [a, b] => format!("[{}]:[{}]", escape(a), escape(b)),
            _ => String::new(),
        };
        let mut items: Vec<&str> = Vec::new();
        let i = self.items;
        if i.this_row && file {
            items.push("#This Row");
        }
        if i.all {
            items.push("#All");
        }
        if i.data {
            items.push("#Data");
        }
        if i.headers {
            items.push("#Headers");
        }
        if i.totals {
            items.push("#Totals");
        }
        let inner = if i.this_row && !file {
            match columns.as_slice() {
                [] => "@".to_owned(),
                [a] if simple(a) && !a.contains(' ') => format!("@{}", escape(a)),
                _ => format!("@{}", column_part()),
            }
        } else if items.is_empty() {
            match columns.as_slice() {
                [] => String::new(),
                [a] if simple(a) => escape(a),
                _ => column_part(),
            }
        } else if columns.is_empty() && items.len() == 1 {
            items[0].to_owned()
        } else {
            let mut parts: Vec<String> = items.iter().map(|i| format!("[{i}]")).collect();
            if !columns.is_empty() {
                parts.push(column_part());
            }
            parts.join(",")
        };
        format!("{}[{inner}]", table.unwrap_or(""))
    }
}

/// A column name with `'` before the characters a reference escapes.
fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '\'' | '[' | ']' | '#') {
            out.push('\'');
        }
        out.push(c);
    }
    out
}

/// Whether a column name can stand in a reference without brackets of
/// its own.
fn simple(name: &str) -> bool {
    !name.is_empty() && name.trim() == name && !name.contains(['\'', '[', ']', '#', '@', ',', ':'])
}

/// `src` with each structured reference replaced by what `f` makes of it
/// (`None` leaves it as written). Text that does not tokenize is returned
/// unchanged. Brackets in a formula with a LAMBDA, which may be optional
/// parameters, are only taken after a table's name.
pub fn map_structured(src: &str, f: &mut dyn FnMut(&StructuredRef) -> Option<String>) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let lambda = src.to_ascii_uppercase().contains("LAMBDA(");
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (sref, start, end, used) = match (&tokens[i], tokens.get(i + 1)) {
            ((Token::Ident(name), start, _), Some((Token::Bracket(inner), _, end))) => (
                StructuredRef::parse(Some(name.clone()), inner),
                *start,
                *end,
                2,
            ),
            ((Token::Bracket(inner), start, end), _) if !lambda => {
                (StructuredRef::parse(None, inner), *start, *end, 1)
            }
            _ => {
                i += 1;
                continue;
            }
        };
        if let Some(text) = sref.as_ref().and_then(&mut *f) {
            out.push_str(&src[copied..start]);
            out.push_str(&text);
            copied = end;
        }
        i += used;
    }
    out.push_str(&src[copied..]);
    out
}

/// `src` with the names of tables standing alone (`SUM(Sales)`) replaced by
/// what `f` makes of them (`None` leaves one as written), with the sheet
/// before one (`Sheet1!Sales`), which says nothing. `f` is given every name
/// that is not called, followed by brackets, or one the formula gives in a
/// LET or LAMBDA. Text that does not tokenize is returned unchanged.
pub fn map_table_names(src: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let own = given_names(&tokens);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        if matches!(
            tokens.get(i + 1),
            Some((Token::LParen | Token::Bracket(_), _, _))
        ) || own.iter().any(|o| o.eq_ignore_ascii_case(name))
        {
            continue;
        }
        if let Some(text) = f(name) {
            let start = match i.checked_sub(1).map(|i| &tokens[i]) {
                Some((Token::Sheet(_), sheet, _)) => *sheet,
                _ => *start,
            };
            out.push_str(&src[copied..start]);
            out.push_str(&text);
            copied = *end;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// The names a formula's LETs and LAMBDAs give: every other argument of a
/// LET, and those of a LAMBDA, that is a name alone and not the last.
fn given_names(tokens: &[(Token, usize, usize)]) -> Vec<&str> {
    let mut out = Vec::new();
    // For each bracket open, whether it is of a LET (`true`) or a LAMBDA,
    // and the argument it is at.
    let mut open: Vec<(Option<bool>, usize)> = Vec::new();
    for (i, (token, _, _)) in tokens.iter().enumerate() {
        match token {
            Token::LParen => {
                let of = match i.checked_sub(1).map(|i| &tokens[i].0) {
                    Some(Token::Ident(n)) if n.eq_ignore_ascii_case("LET") => Some(true),
                    Some(Token::Ident(n)) if n.eq_ignore_ascii_case("LAMBDA") => Some(false),
                    _ => None,
                };
                open.push((of, 0));
            }
            Token::RParen => {
                open.pop();
            }
            Token::Comma => {
                if let Some((_, at)) = open.last_mut() {
                    *at += 1;
                }
            }
            Token::Ident(name) => {
                let given = match open.last() {
                    Some((Some(true), at)) => at % 2 == 0,
                    Some((Some(false), _)) => true,
                    _ => false,
                };
                let alone = matches!(
                    tokens[i - usize::from(i > 0)].0,
                    Token::LParen | Token::Comma
                ) && matches!(tokens.get(i + 1), Some((Token::Comma, _, _)));
                if given && alone {
                    out.push(name.as_str());
                }
            }
            _ => {}
        }
    }
    out
}

/// Formula text from a file with a table's data, `Sales[]` there, written
/// as Excel shows it: `Sales`.
pub fn tables_from_file(src: &str) -> String {
    if !src.contains("[]") {
        return src.to_owned();
    }
    map_structured(src, &mut |sref| {
        let table = sref.table.as_ref()?;
        let all = StructuredRef {
            table: Some(table.clone()),
            ..StructuredRef::default()
        };
        (*sref == all).then(|| table.clone())
    })
}

/// Formula text with its structured references in the form files store:
/// each names its table (`table` for those that name none, the one around
/// the formula) and `@` is written `#This Row`.
pub fn structured_to_file(src: &str, table: Option<&str>) -> String {
    map_structured(src, &mut |sref| {
        let needs = sref.items.this_row || sref.table.is_none();
        match (needs, sref.table.as_deref().or(table)) {
            (true, Some(name)) => Some(sref.to_file(name)),
            _ => None,
        }
    })
}

/// Formula text with structured references into `table` (or, from a
/// formula inside it, those that name no table) renamed: the table to
/// `new_table`, and the column `old_column` to `new_column`.
pub fn rename_in_structured(
    src: &str,
    table: &str,
    inside: bool,
    new_table: Option<&str>,
    column: Option<(&str, &str)>,
) -> String {
    map_structured(src, &mut |sref| {
        let ours = match &sref.table {
            Some(t) => t.eq_ignore_ascii_case(table),
            None => inside,
        };
        if !ours {
            return None;
        }
        let mut renamed = sref.clone();
        let mut changed = false;
        if let (Some(name), Some(_)) = (new_table, &sref.table) {
            renamed.table = Some(name.to_owned());
            changed = true;
        }
        if let Some((old, new)) = column
            && let Some((a, b)) = &mut renamed.columns
        {
            for c in std::iter::once(a).chain(b.as_mut()) {
                if c.eq_ignore_ascii_case(old) {
                    *c = new.to_owned();
                    changed = true;
                }
            }
        }
        changed.then(|| renamed.to_formula())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) -> String {
        map_structured(text, &mut |s| Some(s.to_formula()))
    }

    #[test]
    fn references_are_written_out_as_excel_shows_them() {
        for text in [
            "Sales[Q1]",
            "[@Q1]+[@Q2]",
            "Sales[[#Headers],[Q1]]",
            "Sales[[Q1]:[Q2]]",
            "Sales[#All]",
            "Sales[[#Data],[#Totals],[Q1]]",
            "Sales[@[Unit Price]]",
            "Sales[[Col'#1]]",
            "SUM(Sales[Q1]:Sales[Q2])",
            "Sales[]",
            "[@]",
        ] {
            assert_eq!(round(text), text);
        }
        // The long form of a row reference comes out short.
        assert_eq!(round("Sales[[#This Row],[Q1]]"), "Sales[@Q1]");
    }

    #[test]
    fn files_get_the_table_name_and_this_row() {
        assert_eq!(
            structured_to_file("[@Q1]+[@Q2]", Some("Sales")),
            "Sales[[#This Row],[Q1]]+Sales[[#This Row],[Q2]]"
        );
        assert_eq!(
            structured_to_file("SUBTOTAL(109,[Q1])", Some("Sales")),
            "SUBTOTAL(109,Sales[Q1])"
        );
        assert_eq!(structured_to_file("Sales[Q1]*2", None), "Sales[Q1]*2");
        assert_eq!(
            structured_to_file("Sales[@[Unit Price]]", None),
            "Sales[[#This Row],[Unit Price]]"
        );
        assert_eq!(structured_to_file("[@]", Some("T")), "T[#This Row]");
    }

    #[test]
    fn a_tables_name_alone_is_found() {
        let to_file = |src: &str| {
            map_table_names(src, &mut |n| {
                n.eq_ignore_ascii_case("sales").then(|| "Sales[]".into())
            })
        };
        for (src, file) in [
            ("SUM(sales)", "SUM(Sales[])"),
            ("Sheet1!Sales", "Sales[]"),
            ("'My Sheet'!Sales*2", "Sales[]*2"),
            ("Sales:A1", "Sales[]:A1"),
            (
                "\"Sales\"&Sales[Q1]&Sales(1)",
                "\"Sales\"&Sales[Q1]&Sales(1)",
            ),
            ("LET(x,Sales,SUM(x))", "LET(x,Sales[],SUM(x))"),
            ("LET(Sales,1,Sales+2)", "LET(Sales,1,Sales+2)"),
            ("LAMBDA(Sales,Sales+2)(1)", "LAMBDA(Sales,Sales+2)(1)"),
            ("LAMBDA(x,Sales)(1)", "LAMBDA(x,Sales[])(1)"),
            ("SUM(Sales", "SUM(Sales[]"),
        ] {
            assert_eq!(to_file(src), file, "{src}");
        }
        assert_eq!(tables_from_file("SUM(Sales[])*2"), "SUM(Sales)*2");
        assert_eq!(tables_from_file("A[]+\"[]\"+B[Q]"), "A+\"[]\"+B[Q]");
        // Outside a table a bare bracket stays as typed.
        assert_eq!(structured_to_file("[Q1]", None), "[Q1]");
    }

    #[test]
    fn renaming_follows_the_table_and_its_columns() {
        let src = "SUM(Sales[Q1])+Other[Q1]+[@Q1]+Sales[[Q1]:[Q2]]";
        assert_eq!(
            rename_in_structured(src, "sales", true, None, Some(("q1", "Jan"))),
            "SUM(Sales[Jan])+Other[Q1]+[@Jan]+Sales[[Jan]:[Q2]]"
        );
        assert_eq!(
            rename_in_structured(src, "Sales", false, Some("Revenue"), None),
            "SUM(Revenue[Q1])+Other[Q1]+[@Q1]+Revenue[[Q1]:[Q2]]"
        );
    }
}
