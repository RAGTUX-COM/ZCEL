//! Formulas with a slip of the finger put right: brackets and quotes left
//! open closed, and what else Excel offers to correct, so far as what was
//! meant is plain. The cases are those of
//! `tools/oracle/windows/slips-cases.txt`.

/// A formula put right, without its `=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mended {
    /// Closing brackets or a closing quote were all it lacked: it can be
    /// entered without asking.
    Closed(String),
    /// It reads otherwise than it was typed, so whoever typed it is asked.
    Offered(String),
}

/// Puts `src`, a formula that is not `good`, right if that is possible.
pub fn mend(src: &str, good: &dyn Fn(&str) -> bool) -> Option<Mended> {
    if let Some(closed) = closed(src).filter(|s| good(s)) {
        return Some(Mended::Closed(closed));
    }
    let mended = without_loose_ends(&rewritten(&without_leading(src)))?;
    if mended.trim().is_empty() || has_words_apart(&mended) {
        return None;
    }
    if mended != src && good(&mended) {
        return Some(Mended::Offered(mended));
    }
    closed(&mended).filter(|s| good(s)).map(Mended::Offered)
}

/// The characters of `src`, each with whether it is in quotes or in the
/// square brackets of a table or another workbook, where nothing is
/// changed; and what is left open at the end.
fn read(src: &str) -> (Vec<(char, bool)>, Option<char>) {
    let mut open: Option<char> = None;
    let mut square = 0;
    let mut out = Vec::new();
    for c in src.chars() {
        let inside = open.is_some() || square > 0;
        match (open, c) {
            (Some(quote), _) if c == quote => open = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if square == 0 => open = Some(c),
            (None, '[') => square += 1,
            (None, ']') if square > 0 => square -= 1,
            _ => {}
        }
        out.push((c, inside || matches!(c, '"' | '\'' | '[' | ']')));
    }
    (out, open.or((square > 0).then_some('[')))
}

/// Whether a space joins two words or addresses: what `SUM A1:A3)` lacks
/// is not at its end, though without the `)` it would read as cells that
/// `SUM` and `A1:A3` share.
fn has_words_apart(src: &str) -> bool {
    let (chars, _) = read(src);
    chars.windows(3).any(|w| {
        w.iter().all(|(_, quoted)| !quoted)
            && w[0].0.is_alphanumeric()
            && w[1].0 == ' '
            && (w[2].0.is_alphanumeric() || w[2].0 == ' ')
    })
}

/// `src` with a quote and the brackets it leaves open closed. `None` when
/// none are, or when a bracket has nothing in it yet, as in `SUM(`.
fn closed(src: &str) -> Option<String> {
    let (chars, open) = read(src);
    let mut wanted = Vec::new();
    for &(c, quoted) in &chars {
        match c {
            _ if quoted => {}
            '(' => wanted.push(')'),
            '{' => wanted.push('}'),
            ')' | '}' if wanted.pop() != Some(c) => return None,
            _ => {}
        }
    }
    let end = match open {
        Some('"') => "\"",
        Some(_) => return None,
        None => "",
    };
    if end.is_empty() && (wanted.is_empty() || src.trim_end().ends_with(['(', '{'])) {
        return None;
    }
    Some(format!(
        "{src}{end}{}",
        wanted.iter().rev().collect::<String>()
    ))
}

/// `src` without the operators no formula begins with.
fn without_leading(src: &str) -> String {
    src.trim()
        .trim_start_matches(['=', '*', '/', '^', '&'])
        .to_owned()
}

/// Operators written the wrong way round or twice, a `*` left out or
/// written as in print, and numbers written as they are shown.
fn rewritten(src: &str) -> String {
    let (chars, _) = read(src);
    let at = |i: usize| chars.get(i).filter(|(_, quoted)| !quoted).map(|(c, _)| *c);
    let digit = |i: usize| at(i).is_some_and(|c| c.is_ascii_digit());
    // Whether a number, and not a name or an address, ends before `i`.
    let number_before = |i: usize| {
        let mut start = i;
        while start > 0 && at(start - 1).is_some_and(|c| c.is_ascii_digit() || c == '.') {
            start -= 1;
        }
        let part_of_name = |c: char| c.is_alphanumeric() || "_$!:\\?".contains(c);
        start < i && !(start > 0 && at(start - 1).is_none_or(part_of_name))
    };
    let mut depth = 0;
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(c) = at(i) else {
            out.push(chars[i].0);
            i += 1;
            continue;
        };
        let pair = match (c, at(i + 1)) {
            ('=', Some('>')) => Some(">="),
            ('=', Some('<')) => Some("<="),
            ('>', Some('<')) => Some("<>"),
            ('/', Some('/')) => Some("/"),
            ('^', Some('^')) => Some("^"),
            ('&', Some('&')) => Some("&"),
            _ => None,
        };
        if let Some(pair) = pair {
            out.push_str(pair);
            i += 2;
            continue;
        }
        match c {
            '\u{d7}' => out.push('*'),
            '\u{f7}' => out.push('/'),
            'x' | 'X' if number_before(i) && digit(i + 1) => out.push('*'),
            // `1,000` is a number outside of a function's arguments.
            ',' if depth == 0
                && number_before(i)
                && (1..=3).all(|n| digit(i + n))
                && !digit(i + 4) => {}
            '$' if number_before(i) => {}
            '$' if digit(i + 1) && !(i > 0 && at(i - 1).is_none_or(char::is_alphanumeric)) => {}
            '(' => {
                depth += 1;
                if number_before(i) || i > 0 && at(i - 1) == Some(')') {
                    out.push('*');
                }
                out.push(c);
            }
            ')' => {
                depth -= 1;
                out.push(c);
                if digit(i + 1) {
                    out.push('*');
                }
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// `src` without the operators, commas and closing brackets too many at
/// its end. `None` when a bracket is closed too often before the end.
fn without_loose_ends(src: &str) -> Option<String> {
    let mut src = src.trim_end().to_owned();
    loop {
        let (chars, open) = read(&src);
        if open.is_some() {
            return Some(src);
        }
        let mut depth = 0;
        let mut too_many = None;
        for (i, &(c, quoted)) in chars.iter().enumerate() {
            match c {
                '(' if !quoted => depth += 1,
                ')' if !quoted && depth == 0 => {
                    too_many = Some(i);
                    break;
                }
                ')' if !quoted => depth -= 1,
                _ => {}
            }
        }
        let loose = match too_many {
            Some(i) if chars[i..].iter().all(|(c, _)| ")".contains(*c)) => true,
            Some(_) => return None,
            None => depth == 0 && src.ends_with(['+', '-', '*', '/', '^', '&', '=', '<', '>', ',']),
        };
        if !loose {
            return Some(src);
        }
        src.pop();
        src.truncate(src.trim_end().len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Book;

    fn mended(typed: &str) -> Option<Mended> {
        let book = Book::new();
        let src = typed.strip_prefix('=').unwrap();
        assert!(book.check_formula(src).is_err(), "{typed} is good as it is");
        mend(src, &|s| book.check_formula(s).is_ok())
    }

    /// What Excel 365 entered for each, watched on 2026-12-27.
    #[test]
    fn what_is_left_open_is_closed() {
        for (typed, entered) in [
            ("=SUM(A2", "=SUM(A2)"),
            ("=(1+2", "=(1+2)"),
            ("=((1+2)*3", "=((1+2)*3)"),
            ("=SUM(A1:A3)+(2", "=SUM(A1:A3)+(2)"),
            ("=IF(A1>2,\"a\"", "=IF(A1>2,\"a\")"),
            ("=IF(A1>2,\"a", "=IF(A1>2,\"a\")"),
            ("=\"abc", "=\"abc\""),
            ("=\"abc\"&\"d", "=\"abc\"&\"d\""),
            ("=MAX(1,MIN(2,3)", "=MAX(1,MIN(2,3))"),
            ("=SUM((A1:A3)", "=SUM((A1:A3))"),
            ("=SUM(A1:A3,", "=SUM(A1:A3,)"),
            ("=nope(1", "=nope(1)"),
            ("={1,2", "={1,2}"),
            ("=SUM(1,(2+3)*2", "=SUM(1,(2+3)*2)"),
            ("=LET(x,1,x+1", "=LET(x,1,x+1)"),
            ("=ABS(-1", "=ABS(-1)"),
        ] {
            let closed = Mended::Closed(entered[1..].to_owned());
            assert_eq!(mended(typed), Some(closed), "{typed}");
        }
    }

    #[test]
    fn known_slips_are_offered_as_excel_enters_them() {
        for (typed, entered) in [
            ("==1+1", "=1+1"),
            ("===1+1", "=1+1"),
            ("=SUM(1,2))", "=SUM(1,2)"),
            ("=1+2)", "=1+2"),
            ("=A1=>2", "=A1>=2"),
            ("=A1=<2", "=A1<=2"),
            ("=A1><2", "=A1<>2"),
            ("=1+", "=1"),
            ("=*2", "=2"),
            ("=/2", "=2"),
            ("=^2", "=2"),
            ("=1//2", "=1/2"),
            ("=1^^2", "=1^2"),
            ("=A1&&\"x\"", "=A1&\"x\""),
            ("=2x3", "=2*3"),
            ("=2(3)", "=2*(3)"),
            ("=(1)(2)", "=(1)*(2)"),
            ("=SUM(1,2)3", "=SUM(1,2)*3"),
            ("=1,000+2", "=1000+2"),
            ("=$5+1)", "=5+1"),
            ("=5$", "=5"),
            ("=1+2=", "=1+2"),
            ("=A1+-", "=A1"),
            ("=1+2,", "=1+2"),
            ("=&\"a\"", "=\"a\""),
            ("=1&", "=1"),
            ("=A1\u{d7}2", "=A1*2"),
            ("=3\u{f7}2", "=3/2"),
        ] {
            let offered = Mended::Offered(entered[1..].to_owned());
            assert_eq!(mended(typed), Some(offered), "{typed}");
        }
    }

    #[test]
    fn what_excel_refuses_is_refused() {
        for typed in [
            "=A1:",
            "=SUM A1:A3)",
            "=SUM(A1:A3]",
            "=SUM[A1:A3]",
            "=SUM{A1:A3}",
            "=SUM(",
            "=(",
            "=()",
            "='Sheet1!A1",
            "=+",
            "=--",
            "=A1::A3",
            "={1;2,3}",
            "=A1!",
            "=ROUND(1.234,2))+1",
            "=(1+2))*3",
            "=1+2;",
            "=:A1",
            "=SUM(+",
        ] {
            assert_eq!(mended(typed), None, "{typed}");
        }
    }

    #[test]
    fn text_in_quotes_is_not_touched() {
        for (typed, entered) in [
            ("==\"a=>b, 1,000 2x3\"", "=\"a=>b, 1,000 2x3\""),
            ("='Sheet1'!A1)", "='Sheet1'!A1"),
        ] {
            let offered = Mended::Offered(entered[1..].to_owned());
            assert_eq!(mended(typed), Some(offered), "{typed}");
        }
        // A long run of brackets takes no longer than its length.
        let deep = format!("={}1", "(".repeat(50_000));
        let _ = mended(&deep);
        let _ = mended(&format!("=1{}", ")".repeat(5_000)));
    }
}
