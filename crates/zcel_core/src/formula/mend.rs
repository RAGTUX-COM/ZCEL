//! Formulas with a slip of the finger put right: brackets and quotes left
//! open closed, and what else Excel offers to correct, so far as what was
//! meant is plain. The cases are those of
//! `tools/oracle/windows/slips-cases.txt`.

/// A formula put right, without its `=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mended {
    /// Closing brackets or a closing quote at its end were all it lacked,
    /// and nobody can have meant anything else: it can be entered without
    /// asking.
    Closed(String),
    /// It reads otherwise than it was typed, or could be meant otherwise,
    /// so whoever typed it is asked.
    Offered(String),
}

/// Puts `src`, a formula that is not `good`, right if that is possible.
pub fn mend(src: &str, good: &dyn Fn(&str) -> bool) -> Option<Mended> {
    if let Some(quoted) = quote_before_brackets(src).filter(|s| good(s)) {
        return Some(Mended::Offered(quoted));
    }
    if let Some((closed, plain)) = closed(src).filter(|(s, _)| good(s)) {
        return Some(if plain {
            Mended::Closed(closed)
        } else {
            Mended::Offered(closed)
        });
    }
    let mended = without_loose_ends(&rewritten(&without_leading(src)))?;
    if mended.trim().is_empty() || has_words_apart(&mended) {
        return None;
    }
    if mended != src && good(&mended) {
        return Some(Mended::Offered(mended));
    }
    let (closed, _) = closed(&mended)?;
    good(&closed).then_some(Mended::Offered(closed))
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

/// The brackets `src` leaves open, as what closes them, the innermost
/// last. `None` when one is closed that was not open.
fn left_open(chars: &[(char, bool)]) -> Option<Vec<char>> {
    let mut wanted = Vec::new();
    for &(c, quoted) in chars {
        match c {
            _ if quoted => {}
            '(' => wanted.push(')'),
            '{' => wanted.push('}'),
            ')' | '}' if wanted.pop() != Some(c) => return None,
            _ => {}
        }
    }
    Some(wanted)
}

/// `src` with a quote and the brackets it leaves open closed, and whether
/// that is plainly what was meant. `None` when none are, or when a bracket
/// has nothing in it yet, as in `SUM(`.
fn closed(src: &str) -> Option<(String, bool)> {
    let (chars, open) = read(src);
    let wanted = left_open(&chars)?;
    let end = match open {
        Some('"') => "\"",
        Some(_) => return None,
        None => "",
    };
    if end.is_empty() && (wanted.is_empty() || src.trim_end().ends_with(['(', '{'])) {
        return None;
    }
    // Text left open may have taken in more of the formula than was meant:
    // only words are sure to be text. Nor does Excel close an array inside
    // a function, or the arguments of a function just made, unasked.
    let words = |s: &str| s.chars().all(|c| c.is_alphanumeric() || " .".contains(c));
    let text = src.rsplit('"').next().unwrap_or_default();
    let plain = (end.is_empty() || words(text))
        && !(wanted.len() > 1 && wanted.contains(&'}'))
        && !chars.windows(2).any(|w| w == [(')', false), ('(', false)]);
    let closing: String = wanted.iter().rev().collect();
    Some((format!("{src}{end}{closing}"), plain))
}

/// `src` with the quote it lacks put before the brackets typed at its end,
/// where the text left open took them in: `IF(A1,"yes)` is
/// `IF(A1,"yes")`. `None` where nothing is open but the text, or the
/// brackets at the end close some of the text's own.
fn quote_before_brackets(src: &str) -> Option<String> {
    let (chars, open) = read(src);
    let wanted = left_open(&chars)?;
    if open != Some('"') || wanted.is_empty() || wanted.contains(&'}') {
        return None;
    }
    let src = src.trim_end();
    let text = src.rsplit('"').next()?;
    let own = text
        .matches(')')
        .count()
        .checked_sub(text.matches('(').count())?;
    let last = text.len() - text.trim_end_matches(')').len();
    let taken = own.min(last).min(wanted.len());
    if taken == 0 {
        return None;
    }
    let (before, brackets) = src.split_at(src.len() - taken);
    let missing = ")".repeat(wanted.len() - taken);
    Some(format!("{before}\"{brackets}{missing}"))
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
    // Whether the `$` at `i` begins an amount, and not a row (`$5:$6`).
    let currency = |i: usize| {
        let after = (i + 1..).find(|&n| !digit(n)).and_then(at);
        let before = i.checked_sub(1).map(|n| at(n).unwrap_or('"'));
        at(i) == Some('$')
            && digit(i + 1)
            && after != Some(':')
            && !before.is_some_and(|c| c.is_alphanumeric() || "_$!:.\"".contains(c))
    };
    // Whether a number, and not a name or an address, ends before `i`.
    let number_before = |i: usize| {
        let mut start = i;
        while start > 0 && at(start - 1).is_some_and(|c| c.is_ascii_digit() || c == '.') {
            start -= 1;
        }
        // `$5` is an amount, the `$` of `A$5` and `$5:$6` is not.
        if start > 0 && currency(start - 1) {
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
            '$' if number_before(i) && !digit(i + 1) => {}
            '$' if currency(i) => {}
            '{' | '}' => {
                depth += if c == '{' { 1 } else { -1 };
                out.push(c);
            }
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
    let (chars, open) = read(&src);
    if open.is_some() {
        return Some(src);
    }
    let mut depth = 0;
    let mut at = 0;
    for &(c, quoted) in &chars {
        match c {
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth == 0 => {
                if src[at..].chars().any(|c| c != ')' && c != ' ') {
                    return None;
                }
                src.truncate(at);
                break;
            }
            ')' if !quoted => depth -= 1,
            _ => {}
        }
        at += c.len_utf8();
    }
    if depth == 0 {
        let loose = [' ', '+', '-', '*', '/', '^', '&', '=', '<', '>', ','];
        src.truncate(src.trim_end_matches(loose).len());
    }
    Some(src)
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

    /// Excel takes text left open to end where its words do, and drops the
    /// rest (`=COUNTIF(A1:A3,">1` became `COUNTIF(A1:A3,"">1)`): what is
    /// typed is not to be changed so, nor a bracket taken into the text,
    /// without a question.
    #[test]
    fn what_may_be_meant_otherwise_is_asked() {
        for (typed, entered) in [
            ("=IFERROR(A1/0,\"none)", "=IFERROR(A1/0,\"none\")"),
            ("=COUNTIF(A1:A3,\">1)", "=COUNTIF(A1:A3,\">1\")"),
            ("=COUNTIF(A1:A3,\">1", "=COUNTIF(A1:A3,\">1\")"),
            ("=LEN(\"a,b)", "=LEN(\"a,b\")"),
            ("=LEN(\"(x)", "=LEN(\"(x)\")"),
            ("=SUM(IF(A1>2,\"a)", "=SUM(IF(A1>2,\"a\"))"),
            ("=SUM(IF(A1>2,\"a))", "=SUM(IF(A1>2,\"a\"))"),
            ("=SUMIF(A1:A3,\"x,B1:B3)", "=SUMIF(A1:A3,\"x,B1:B3\")"),
            ("=\"it's", "=\"it's\""),
            ("=SUM({1,2", "=SUM({1,2})"),
            ("=LAMBDA(x,x+1)(2", "=LAMBDA(x,x+1)(2)"),
            ("=SUM(1,2) )", "=SUM(1,2)"),
            ("=$5", "=5"),
            ("=$5+1", "=5+1"),
            ("=SUM($5,2)", "=SUM(5,2)"),
            ("=$5,000", "=5000"),
            ("=$1,234.5+1", "=1234.5+1"),
            ("=A1*$5", "=A1*5"),
            ("=$A1+$5", "=$A1+5"),
            ("=$5x2", "=5*2"),
            // Not the number 1234.
            ("={1,234))", "={1,234}"),
            ("=SUM($1:$2))", "=SUM($1:$2)"),
            ("=SUM($A$1:$B$2,$5))", "=SUM($A$1:$B$2,5)"),
        ] {
            let offered = Mended::Offered(entered[1..].to_owned());
            assert_eq!(mended(typed), Some(offered), "{typed}");
        }
        for typed in ["=1$2", "=$"] {
            assert_eq!(mended(typed), None, "{typed}");
        }
    }

    /// Formulas of random pieces, whole and cut short: one that is good is
    /// never offered another, one that is closed holds what was typed and
    /// what closes it, and one that is offered is good and keeps its text.
    #[test]
    fn formulas_made_of_random_pieces() {
        const PIECES: [&str; 44] = [
            "A1",
            "$B$2",
            "$5",
            "5",
            "1,000",
            "2.5",
            "\"a b\"",
            "\"x)\"",
            "\"q\"\"(\"",
            "\"",
            "(",
            "(",
            ")",
            ")",
            ",",
            ",",
            "+",
            "-",
            "*",
            "/",
            "=",
            ">",
            "<",
            "&",
            "%",
            " ",
            "{1,2;3,4}",
            "{",
            "}",
            ";",
            "SUM(",
            "IF(",
            "LET(x,1,",
            "LAMBDA(x,x+",
            "Sheet1!A1",
            "'Sheet1'!A1",
            "'",
            "'It''s \"(\"'!A1",
            "Tab[[#Totals],[a'[b]]",
            "[",
            "]",
            "x",
            "#N/A",
            ":",
        ];
        let book = Book::new();
        let texts = |s: &str| -> String {
            let (chars, open) = read(s);
            let inside = chars.iter().filter(|(c, quoted)| *quoted && *c != '"');
            let text: String = inside.map(|(c, _)| *c).collect();
            // What was left open is the last of it, and may be cut shorter.
            if open.is_some() { String::new() } else { text }
        };
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % n
        };
        let (mut closed, mut offered) = (0, 0);
        for _ in 0..60_000 {
            let src: String = (0..1 + next(9))
                .map(|_| PIECES[next(PIECES.len())])
                .collect();
            let good = |s: &str| book.check_formula(s).is_ok();
            match book.mend_formula(&src) {
                Some(_) if good(&src) => panic!("{src} was good"),
                Some(Mended::Closed(s)) => {
                    closed += 1;
                    assert!(good(&s), "{src} became {s}");
                    let end = s.strip_prefix(&src).expect("all that was typed");
                    assert!(end.chars().all(|c| "\")}".contains(c)), "{src} became {s}");
                }
                Some(Mended::Offered(s)) => {
                    offered += 1;
                    assert!(good(&s) && s != src, "{src} became {s}");
                    assert!(texts(&s).starts_with(&texts(&src)), "{src} became {s}");
                }
                None => {}
            }
        }
        assert!(closed > 100 && offered > 100, "{closed} and {offered}");
    }

    /// On a stack as large as the program's main thread has.
    #[test]
    fn the_longest_formulas_are_mended_and_no_longer_ones() {
        let thread = std::thread::Builder::new().stack_size(8 << 20);
        thread.spawn(longest).unwrap().join().unwrap();
    }

    fn longest() {
        let long = |n: usize| {
            let start = "SUM(1";
            format!("{start}{}", "+1".repeat((n - start.len()) / 2))
        };
        let book = Book::new();
        // 8,191 characters and the bracket are as many as Excel takes.
        let src = long(8_191);
        assert_eq!(src.len(), 8_191);
        assert_eq!(
            book.mend_formula(&src),
            Some(Mended::Closed(format!("{src})")))
        );
        assert_eq!(book.mend_formula(&long(8_193)), None);
        let start = std::time::Instant::now();
        let _ = book.mend_formula(&format!("1{}", ")".repeat(200_000)));
        let _ = book.mend_formula(&format!("1{}", "+".repeat(200_000)));
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
