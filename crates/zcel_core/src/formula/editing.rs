//! Help while a formula is being typed: where its references are (to
//! colour them), cycling `$` with F4, the function call the caret is in
//! (for an argument hint), the function name being typed (to complete
//! it), and the signatures those hints show.

use std::ops::Range;

use super::catalog;
use super::parse::{RangeText, RefText, Spanned, Token, tokenize};
use crate::CellRange;

/// A reference in formula text (without its `=`): where it sits, the
/// sheet it names (as written) and the cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefSpan {
    pub span: Range<usize>,
    pub sheet: Option<String>,
    pub range: CellRange,
}

/// The function call the caret is inside: its name and which argument
/// (from 0) the caret is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallContext {
    pub name: String,
    pub arg: usize,
}

/// Tokens of `src` as far as it tokenizes: an unfinished formula is cut
/// at its first fault.
pub(super) fn tokens_lenient(src: &str) -> Vec<Spanned> {
    match tokenize(src) {
        Ok(tokens) => tokens,
        Err(e) => tokenize(&src[..e.at]).unwrap_or_default(),
    }
}

/// The references in `src`, in order, with their sheet prefixes.
pub fn reference_spans(src: &str) -> Vec<RefSpan> {
    let tokens = tokens_lenient(src);
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.clone()), i + 1),
            _ => (None, i),
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        out.push(RefSpan {
            span: tokens[i].1..tokens[last].2,
            sheet,
            range: reference.range(),
        });
        i = last + 1;
    }
    out
}

/// F4: cycles the `$` markers of the reference at the caret (the one the
/// caret is in or just after) through `A1`, `$A$1`, `A$1`, `$A1`. Both
/// ends of a range cycle together, from the first end's state. Returns
/// the new text and where the caret goes (after the reference), or
/// `None` when the caret is not at a reference.
pub fn toggle_absolute(src: &str, cursor: usize) -> Option<(String, usize)> {
    let tokens = tokens_lenient(src);
    let mut i = 0;
    while i < tokens.len() {
        let first_at = match &tokens[i].0 {
            Token::Sheet(_) => i + 1,
            _ => i,
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        let (start, end) = (tokens[first_at].1, tokens[last].2);
        if (start..=end).contains(&cursor) {
            let text = reference.cycled().to_string();
            let mut out = String::with_capacity(src.len() + 4);
            out.push_str(&src[..start]);
            out.push_str(&text);
            out.push_str(&src[end..]);
            return Some((out, start + text.len()));
        }
        i = last + 1;
    }
    None
}

/// The innermost function call that is still open at `cursor`, and the
/// argument the caret is in. Commas inside array constants and nested
/// calls do not count.
pub fn call_context(src: &str, cursor: usize) -> Option<CallContext> {
    let tokens = tokens_lenient(src);
    // Open calls (name, argument index); `None` names are array braces
    // and bare parentheses, whose commas belong to nobody.
    let mut stack: Vec<(Option<String>, usize)> = Vec::new();
    for (i, (token, start, _)) in tokens.iter().enumerate() {
        if *start >= cursor {
            break;
        }
        match token {
            Token::LParen => {
                let name = match i.checked_sub(1).map(|j| &tokens[j].0) {
                    Some(Token::Ident(name)) => Some(name.to_ascii_uppercase()),
                    _ => None,
                };
                stack.push((name, 0));
            }
            Token::LBrace => stack.push((None, 0)),
            Token::RParen | Token::RBrace => {
                stack.pop();
            }
            Token::Comma => {
                if let Some((Some(_), arg)) = stack.last_mut() {
                    *arg += 1;
                }
            }
            _ => {}
        }
    }
    stack
        .into_iter()
        .rev()
        .find_map(|(name, arg)| name.map(|name| CallContext { name, arg }))
}

/// The start of the function name being typed up to `cursor`, if the
/// text there is a name (not a reference) where a function may go: at
/// the start of the formula or after an operator, `(` or `,`.
pub fn name_prefix_at(src: &str, cursor: usize) -> Option<Range<usize>> {
    let before = &src[..cursor];
    let start = before
        .rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    let name = &before[start..];
    if name.is_empty()
        || !name.starts_with(|c: char| c.is_alphabetic())
        || RefText::parse(name).is_some()
    {
        return None;
    }
    let preceding = before[..start].trim_end();
    let ok = preceding.is_empty()
        || preceding.ends_with([
            '(', ',', '+', '-', '*', '/', '^', '&', '=', '<', '>', '{', ';',
        ]);
    ok.then_some(start..cursor)
}

/// Every worksheet function zcel knows, in alphabetical order.
pub fn function_names() -> &'static [&'static str] {
    catalog::names()
}

/// Whether `name` (upper-cased) is in the function list.
pub(super) fn is_function_name(name: &str) -> bool {
    catalog::names().binary_search(&name).is_ok()
}

/// The arguments of a known function as a hint shows them, optional ones
/// in brackets: `number1, [number2], …`, from the function table.
pub fn signature(name: &str) -> Option<Vec<String>> {
    let info = catalog::function_info(name)?;
    Some(info.arg_list().into_iter().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::functions::arity;

    fn r(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn references_are_found_with_sheets_and_ranges() {
        let spans = reference_spans("SUM(A1:B2, Sheet2!C3)+'My Sheet'!$D$4*E5");
        assert_eq!(spans.len(), 4);
        assert_eq!((spans[0].span.clone(), spans[0].range), (4..9, r("A1:B2")));
        assert_eq!(spans[0].sheet, None);
        assert_eq!(spans[1].sheet.as_deref(), Some("Sheet2"));
        assert_eq!(spans[1].span, 11..20);
        assert_eq!(spans[2].sheet.as_deref(), Some("My Sheet"));
        assert_eq!(spans[2].range, r("D4"));
        assert_eq!(spans[3].range, r("E5"));
        // Unfinished text is read as far as it goes.
        let spans = reference_spans("A1+\"oops");
        assert_eq!(spans.len(), 1);
        assert!(reference_spans("SUM(1,2)").is_empty());
    }

    #[test]
    fn f4_cycles_dollars_on_the_reference_at_the_caret() {
        let (t, c) = toggle_absolute("A1+B2", 5).unwrap();
        assert_eq!((t.as_str(), c), ("A1+$B$2", 7));
        let (t, c) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+B$2");
        let (t, c) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+$B2");
        let (t, _) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+B2");
        let (t, c) = toggle_absolute("SUM(A1:B2)", 6).unwrap();
        assert_eq!((t.as_str(), c), ("SUM($A$1:$B$2)", 13));
        assert_eq!(toggle_absolute("SUM(1)", 5), None);
        assert_eq!(toggle_absolute("Sheet2!A1", 9).unwrap().0, "Sheet2!$A$1");
        let (t, c) = toggle_absolute("SUM(A:A)", 6).unwrap();
        assert_eq!((t.as_str(), c), ("SUM($A:$A)", 9));
        assert_eq!(toggle_absolute(&t, c).unwrap().0, "SUM(A:A)");
        assert_eq!(toggle_absolute("SUM(2:2)", 6).unwrap().0, "SUM($2:$2)");
        assert_eq!(toggle_absolute("SUM($2:$2)", 6).unwrap().0, "SUM(2:2)");
        assert_eq!(toggle_absolute("SUM($A:$A)", 6).unwrap().0, "SUM(A:A)");
        let spans = reference_spans("SUM(A:B)+SUM(Data!3:3)");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].range, CellRange::columns(0, 1));
        assert_eq!(spans[1].range, CellRange::rows_span(2, 2));
        assert_eq!(spans[1].sheet.as_deref(), Some("Data"));
    }

    #[test]
    fn the_call_at_the_caret_and_its_argument() {
        let src = "IF(SUM(A1,{1,2}),ROUND(2.5,0),3)";
        let at = |needle: &str| src.find(needle).unwrap() + needle.len();
        assert_eq!(
            call_context(src, at("SUM(A1,{1,")),
            Some(CallContext {
                name: "SUM".into(),
                arg: 1
            })
        );
        assert_eq!(
            call_context(src, at("ROUND(2.5,")),
            Some(CallContext {
                name: "ROUND".into(),
                arg: 1
            })
        );
        assert_eq!(call_context(src, at("ROUND(2.5,0),")).unwrap().arg, 2);
        assert_eq!(call_context("(1+2)*3", 3), None);
        assert_eq!(call_context("SUM(1)+2", 8), None);
        assert_eq!(call_context("su", 2), None);
    }

    #[test]
    fn the_name_being_typed() {
        assert_eq!(name_prefix_at("su", 2), Some(0..2));
        assert_eq!(name_prefix_at("1+Ro", 4), Some(2..4));
        assert_eq!(name_prefix_at("SUM(co", 6), Some(4..6));
        assert_eq!(name_prefix_at("A1", 2), None);
        assert_eq!(name_prefix_at("SUM(A1)", 7), None);
        assert_eq!(name_prefix_at("SUM(A1) x", 9), None);
        assert_eq!(name_prefix_at("", 0), None);
    }

    #[test]
    fn every_listed_function_has_an_arity_and_a_signature() {
        let names = function_names();
        assert!(names.windows(2).all(|w| w[0] < w[1]), "sorted and unique");
        for name in names {
            assert!(arity(name).is_some(), "{name}");
            assert!(signature(name).is_some(), "{name}");
        }
        assert_eq!(signature("vlookup").unwrap().len(), 4);
        assert_eq!(
            signature("DATEDIF").unwrap(),
            ["start_date", "end_date", "unit"]
        );
        assert_eq!(signature("nothing"), None);
    }
}
