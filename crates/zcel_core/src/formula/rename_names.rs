//! Renaming a defined name in the text of the formulas that use it.
//!
//! The text is read token by token, as for a renamed sheet, so everything
//! but the name stays as it was written and formulas the parser rejects
//! follow as far as they read. Text in quotes is no name, and neither is a
//! variable of LET or a parameter of LAMBDA spelt like one, from where it
//! is named to the end of the call.

use std::ops::Range;

use super::functions;
use super::parse::{
    RangeText, SheetLookup, Spanned, Token, quote_sheet_name, rewrite_tokens, split_qualified_ends,
};

/// A defined name being renamed, for the text of one formula.
pub(crate) struct Renaming<'a> {
    pub(crate) old: &'a str,
    pub(crate) new: &'a str,
    /// Whether the old name, written alone (`None`) or after a prefix
    /// (without its quotes and `!`), is the one being renamed: a sheet may
    /// have a name of its own spelt like the book's.
    pub(crate) ours: &'a dyn Fn(Option<&str>) -> bool,
    pub(crate) sheets: SheetLookup<'a>,
    /// Whether the word may be a table's too, with brackets after it.
    pub(crate) tables: bool,
    /// A sheet from which the new name is seen, to write before it where a
    /// variable of LET or LAMBDA spelt like it would be read instead.
    pub(crate) seen_from: &'a str,
}

/// Formula text (without its `=`) with the name renamed, or `None` when it
/// does not use it.
pub(crate) fn rename_name(src: &str, renaming: &Renaming) -> Option<String> {
    if !may_name(src, renaming.old) {
        return None;
    }
    let tokens = split_qualified_ends(rewrite_tokens(src), renaming.sheets);
    let old = renaming.old.to_lowercase();
    let new = renaming.new.to_lowercase();
    let bound = bindings(&tokens);
    let is_bound = |i: usize, name: &str| bound.iter().any(|(n, at)| n == name && at.contains(&i));
    let mut out = String::with_capacity(src.len() + 16);
    let mut copied = 0;
    // The end of whole columns, `OLD:ONE`, whose letters are no names.
    let mut columns_to = 0;
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        if i < columns_to {
            continue;
        }
        if let Some((_, last)) = RangeText::at(&tokens, i)
            && last > i
        {
            columns_to = last + 1;
            continue;
        }
        if name.to_lowercase() != old {
            continue;
        }
        let next = tokens.get(i + 1).map(|t| &t.0);
        let called = next == Some(&Token::LParen);
        // A table's name before its brackets, and a function's.
        if !renaming.tables && matches!(next, Some(Token::Bracket(_)))
            || called && functions::is_function(&name.to_ascii_uppercase())
        {
            continue;
        }
        let prefix = match i.checked_sub(1).map(|j| &tokens[j].0) {
            Some(Token::Sheet(prefix)) => Some(prefix.as_str()),
            _ => None,
        };
        if prefix.is_none() && is_bound(i, &old) || !(renaming.ours)(prefix) {
            continue;
        }
        out.push_str(&src[copied..*start]);
        // Only a name that is not called can have a sheet before it.
        if prefix.is_none() && !called && is_bound(i, &new) {
            out.push_str(&quote_sheet_name(renaming.seen_from));
            out.push('!');
        }
        out.push_str(renaming.new);
        copied = *end;
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&src[copied..]);
    (out != src).then_some(out)
}

/// Whether `name` may be in `src`: a quick look that never says no to text
/// that has it.
fn may_name(src: &str, name: &str) -> bool {
    if !src.is_ascii() || !name.is_ascii() {
        return src.to_lowercase().contains(&name.to_lowercase());
    }
    let name = name.as_bytes();
    let mut windows = src.as_bytes().windows(name.len());
    windows.any(|w| w.eq_ignore_ascii_case(name))
}

/// The names LET and LAMBDA give, lower-cased, each with the tokens in
/// which it is meant: where it is given, and from after its value on. The
/// value of a LET variable is worked out before there is one, so in
/// `LET(Rate,Rate+1,Rate)` the second is the name outside.
fn bindings(tokens: &[Spanned]) -> Vec<(String, Range<usize>)> {
    let mut out = Vec::new();
    for (i, (token, _, _)) in tokens.iter().enumerate() {
        let Token::Ident(function) = token else {
            continue;
        };
        let lambda = function.eq_ignore_ascii_case("LAMBDA");
        if !lambda && !function.eq_ignore_ascii_case("LET")
            || tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen)
        {
            continue;
        }
        let mut starts = vec![i + 2];
        let mut depth = 0usize;
        let mut end = tokens.len();
        for (j, (token, _, _)) in tokens.iter().enumerate().skip(i + 1) {
            match token {
                Token::LParen | Token::LBrace => depth += 1,
                Token::RParen | Token::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = j;
                        break;
                    }
                }
                Token::Comma if depth == 1 => starts.push(j + 1),
                _ => {}
            }
        }
        let named = starts.len() - 1;
        for (k, &at) in starts[..named].iter().enumerate() {
            if !lambda && k % 2 == 1 {
                continue;
            }
            let (Some((Token::Ident(name), _, _)) | Some((Token::Bracket(name), _, _))) =
                tokens.get(at)
            else {
                continue;
            };
            let name = name.trim().to_lowercase();
            let from = match lambda {
                true => at,
                false => starts.get(k + 2).copied().unwrap_or(end),
            };
            out.push((name.clone(), at..at + 1));
            out.push((name, from..end));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SheetId;

    fn renamed(src: &str) -> String {
        let renaming = Renaming {
            old: "Old",
            new: "New",
            ours: &|prefix| prefix.is_none_or(|p| p.eq_ignore_ascii_case("Data")),
            sheets: &|name| (name == "Data" || name == "My Data").then_some(SheetId(0)),
            seen_from: "My Data",
            tables: false,
        };
        rename_name(src, &renaming).unwrap_or_else(|| src.to_owned())
    }

    /// What Excel 16 (build 20625) made of these when `Old` was renamed.
    #[test]
    fn a_name_is_renamed_where_it_is_meant() {
        for (src, new) in [
            ("SUM(Old)", "SUM(New)"),
            ("old+OLD", "New+New"),
            ("SUM(  Old, One )", "SUM(  New, One )"),
            ("ROWS(Old Old)", "ROWS(New New)"),
            ("@Old", "@New"),
            ("Old(3)", "New(3)"),
            ("Old:B5", "New:B5"),
            ("Old%", "New%"),
            ("Data!Old", "Data!New"),
            ("SUM(Old:Data!B3)", "SUM(New:Data!B3)"),
            ("\"Old\"&COUNT(Old)", "\"Old\"&COUNT(New)"),
            ("INDIRECT(\"Old\")", "INDIRECT(\"Old\")"),
            ("SUM(OLD:ONE)", "SUM(OLD:ONE)"),
            ("Older+Old1+x.Old", "Older+Old1+x.Old"),
            ("Other!Old", "Other!Old"),
            ("Old[a]+Tab[Old]", "Old[a]+Tab[Old]"),
        ] {
            assert_eq!(renamed(src), new);
        }
    }

    /// The same for the names LET and LAMBDA give.
    #[test]
    fn variables_and_parameters_of_the_same_spelling_stay() {
        for (src, new) in [
            ("LET(Old,5,Old+1)", "LET(Old,5,Old+1)"),
            ("LET(Old,Old+1,Old)", "LET(Old,New+1,Old)"),
            ("LET(a,Old,Old,a+1,Old)", "LET(a,New,Old,a+1,Old)"),
            ("LET(z,Old,SUM(z))", "LET(z,New,SUM(z))"),
            ("LAMBDA(Old,Old+1)(3)+Old", "LAMBDA(Old,Old+1)(3)+New"),
            (
                "LAMBDA(x,[Old],IF(ISOMITTED(Old),1,Old))(1)",
                "LAMBDA(x,[Old],IF(ISOMITTED(Old),1,Old))(1)",
            ),
            (
                "SUM(LET(z,Old,LET(Old,3,Old)),Old)",
                "SUM(LET(z,New,LET(Old,3,Old)),New)",
            ),
            ("LET(a,{1,2},Old,3,a+Old)", "LET(a,{1,2},Old,3,a+Old)"),
            ("MAP(Old,LAMBDA(q,q*2))", "MAP(New,LAMBDA(q,q*2))"),
        ] {
            assert_eq!(renamed(src), new);
        }
    }

    /// Excel shows `LET(New,5,New+New)` and knows one from the other; a
    /// formula that is its text has to say which it means.
    #[test]
    fn a_variable_spelt_as_the_new_name_does_not_take_its_place() {
        assert_eq!(
            renamed("LET(New,5,New+Old)"),
            "LET(New,5,New+'My Data'!New)"
        );
        assert_eq!(renamed("LET(New,Old,New)+Old"), "LET(New,New,New)+New");
    }

    #[test]
    fn text_that_does_not_parse_follows_as_far_as_it_reads() {
        assert_eq!(renamed("SUM(Old;Old"), "SUM(New;New");
        assert_eq!(renamed("Old+\u{a7}+Old"), "New+\u{a7}+New");
        assert_eq!(renamed("Old+\"Old"), "New+\"Old");
    }
}
