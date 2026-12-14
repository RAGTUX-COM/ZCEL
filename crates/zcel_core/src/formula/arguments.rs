//! Writing a function call argument by argument, for the Function
//! Arguments dialog: which call of a formula it opens on, the call's
//! arguments taken apart and put together again, the boxes a function
//! has, and the kind of value each takes.

use std::ops::Range;

use super::catalog::{FunctionInfo, function_info};
use super::editing::tokens_lenient;
use super::parse::Token;

/// A function call in formula text (without its `=`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallText {
    /// The function's name, upper-cased.
    pub name: String,
    /// Where the call is, from its name to its closing parenthesis, or to
    /// the end of the text when it is not closed yet.
    pub span: Range<usize>,
    /// Its arguments as written, without the spaces around them.
    pub args: Vec<String>,
}

/// The call of a known function that Function Arguments opens on: the
/// innermost one `caret` is in, or without a caret in one the last call
/// that is in no other.
pub fn call_to_edit(src: &str, caret: Option<usize>) -> Option<CallText> {
    struct Open {
        /// The call's name and where it starts, or `None` for a bare
        /// parenthesis or an array constant.
        call: Option<(String, usize)>,
        from: usize,
        args: Vec<String>,
    }
    let close = |open: Open, at: usize, end: usize| {
        let (name, start) = open.call?;
        let mut args = open.args;
        let last = src[open.from..at].trim();
        if !args.is_empty() || !last.is_empty() {
            args.push(last.to_owned());
        }
        function_info(&name).is_some().then_some(CallText {
            name,
            span: start..end,
            args,
        })
    };
    let tokens = tokens_lenient(src);
    let mut stack: Vec<Open> = Vec::new();
    // The innermost call around the caret closes first, so the first one
    // found stays.
    let mut around: Option<CallText> = None;
    let mut last: Option<CallText> = None;
    let mut note = |call: Option<CallText>, nested: bool| {
        let Some(call) = call else { return };
        let inside = caret.is_some_and(|c| c >= call.span.start && c <= call.span.end);
        if inside && around.is_none() {
            around = Some(call.clone());
        }
        if !nested {
            last = Some(call);
        }
    };
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        match token {
            Token::LParen | Token::LBrace => {
                let call = match i.checked_sub(1).map(|j| &tokens[j]) {
                    Some((Token::Ident(name), at, _)) if *token == Token::LParen => {
                        Some((name.to_ascii_uppercase(), *at))
                    }
                    _ => None,
                };
                stack.push(Open {
                    call,
                    from: *end,
                    args: Vec::new(),
                });
            }
            Token::Comma => {
                if let Some(open) = stack.last_mut() {
                    open.args.push(src[open.from..*start].trim().to_owned());
                    open.from = *end;
                }
            }
            Token::RParen | Token::RBrace => {
                if let Some(open) = stack.pop() {
                    let nested = stack.iter().any(|o| o.call.is_some());
                    note(close(open, *start, *end), nested);
                }
            }
            _ => {}
        }
    }
    while let Some(open) = stack.pop() {
        let nested = stack.iter().any(|o| o.call.is_some());
        note(close(open, src.len(), src.len()), nested);
    }
    around.or(last)
}

/// A call written from its arguments: those left empty at the end are
/// left out.
pub fn call_text(name: &str, args: &[String]) -> String {
    let used = args
        .iter()
        .rposition(|a| !a.trim().is_empty())
        .map_or(0, |i| i + 1);
    let args: Vec<&str> = args[..used].iter().map(|a| a.trim()).collect();
    format!("{name}({})", args.join(","))
}

/// `name` without the number it ends in.
fn stem(name: &str) -> &str {
    name.trim_end_matches(|c: char| c.is_ascii_digit())
}

impl FunctionInfo {
    /// The names of the boxes Function Arguments shows, `shown` at least:
    /// every argument, and for a function that takes any number as many
    /// of the repeating ones as are asked for.
    pub fn argument_boxes(&self, shown: usize) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut last: Vec<String> = Vec::new();
        let mut more = false;
        for arg in self.arg_list() {
            let arg = arg.trim_matches(['[', ']', ',']);
            if arg == "…" {
                more = true;
            } else if more {
                last.push(capitalised(arg));
            } else {
                names.push(capitalised(arg));
            }
        }
        if !more {
            return names;
        }
        // The arguments that repeat end in a number: `criteria_range1,
        // criteria1` and so on.
        let first = names.iter().position(|n| stem(n) != n);
        let Some(first) = first else {
            names.extend(last);
            return names;
        };
        let group: Vec<String> = names[first..]
            .iter()
            .filter_map(|name| name.strip_suffix('1'))
            .map(str::to_owned)
            .collect();
        // An argument of a name of its own after the first group, such as
        // SWITCH's default, is the next group's first.
        let end = shown.clamp(names.len(), MAX_ARGS.saturating_sub(last.len()));
        names.truncate(first + group.len());
        for i in names.len()..end {
            let at = i - first;
            names.push(format!(
                "{}{}",
                group[at % group.len()],
                at / group.len() + 1
            ));
        }
        names.extend(last);
        names
    }

    /// Whether more boxes can be shown than there are arguments listed.
    pub fn arguments_repeat(&self) -> bool {
        self.args.contains('…')
    }

    /// The kind of value box `index` takes.
    pub fn argument_kind(&self, index: usize) -> ArgumentKind {
        let _ = index;
        ArgumentKind::Any
    }

    /// Whether the argument in box `index` must be given.
    pub fn argument_required(&self, index: usize) -> bool {
        self.arg_list()
            .get(index)
            .is_some_and(|a| !a.starts_with('[') && *a != "…")
    }
}

/// The kind of value an argument takes, as far as Function Arguments
/// says: the word beside an empty box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgumentKind {
    Any,
    Number,
    Text,
    Logical,
    Reference,
}

impl ArgumentKind {
    /// The word Excel shows beside the box while it is empty.
    pub fn word(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Number => "number",
            Self::Text => "text",
            Self::Logical => "logical",
            Self::Reference => "reference",
        }
    }

    /// What can be written in the box.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Any => "A value of any kind, a formula, or the cells that hold it.",
            Self::Number => "A number, a formula that gives one, or the cells that hold it.",
            Self::Text => "Text, a formula that gives it, or the cells that hold it.",
            Self::Logical => "TRUE or FALSE, or a condition that gives one of them.",
            Self::Reference => "The cells to work on, or a name for them.",
        }
    }
}

/// How many arguments a function takes at most.
const MAX_ARGS: usize = 255;

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(src: &str, caret: Option<usize>) -> Option<(String, String, Vec<String>)> {
        call_to_edit(src, caret).map(|c| (c.name, src[c.span].to_owned(), c.args))
    }

    #[test]
    fn the_call_opened_is_the_one_at_the_caret_or_the_last() {
        let src = "SUM(1,2)+COUNT(B1:B5)";
        let (name, text, args) = call(src, None).unwrap();
        assert_eq!((name.as_str(), text.as_str()), ("COUNT", "COUNT(B1:B5)"));
        assert_eq!(args, ["B1:B5"]);
        assert_eq!(call(src, Some(4)).unwrap().2, ["1", "2"]);
        let src = "IF(SUM(A1,{1,2})>1, \"a,b\",)";
        assert_eq!(
            call(src, None).unwrap().2,
            ["SUM(A1,{1,2})>1", "\"a,b\"", ""]
        );
        assert_eq!(call(src, Some(8)).unwrap().2, ["A1", "{1,2}"]);
        // Not closed yet, and no call at all.
        assert_eq!(call("1+SUM(", Some(6)).unwrap().1, "SUM(");
        assert_eq!(call("1+2", None), None);
        assert_eq!(call("(1,2)", Some(2)), None);
        assert_eq!(call("NOW()", None).unwrap().2, Vec::<String>::new());
    }

    #[test]
    fn the_boxes_are_the_arguments_and_repeat_where_they_may() {
        let boxes = |name: &str, shown| function_info(name).unwrap().argument_boxes(shown);
        assert_eq!(
            boxes("IF", 9),
            ["Logical_test", "Value_if_true", "Value_if_false"]
        );
        assert_eq!(boxes("SUM", 1), ["Number1", "Number2"]);
        assert_eq!(
            boxes("CHOOSE", 4),
            ["Index_num", "Value1", "Value2", "Value3"]
        );
        assert_eq!(
            boxes("SUMIFS", 5),
            [
                "Sum_range",
                "Criteria_range1",
                "Criteria1",
                "Criteria_range2",
                "Criteria2"
            ]
        );
        assert_eq!(boxes("NOW", 3), Vec::<String>::new());
        // Every function's boxes are told apart by name.
        for f in super::super::functions() {
            let names = f.argument_boxes(12);
            let mut unique = names.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), names.len(), "{}: {names:?}", f.name);
        }
    }

    #[test]
    fn a_call_is_written_without_the_boxes_left_empty_at_its_end() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            call_text("PMT", &args(&["B1", " 10 ", "", "5", "", ""])),
            "PMT(B1,10,,5)"
        );
        assert_eq!(call_text("NOW", &[]), "NOW()");
    }
}
