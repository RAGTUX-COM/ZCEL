//! Equations in linear form (UnicodeMath, Unicode Technical Note 28), the
//! way Office shows one on a single line and builds one up from what is
//! typed: `a/b` for a fraction, `x^2` and `x_i` for scripts, `√(n&x)` for
//! a root, `∑_(i=1)^n▒i^2` for a sum, `■(a&b@c&d)` for a matrix.
//!
//! [`write()`] gives the linear form of an equation, which is how the text
//! of a shape holds it while it is typed in. Letters stand as plain
//! letters there: the italic `𝑥` Office stores is written `x`.

use super::{Element, Equation, FractionKind, Row, from_alphabet};

mod build;

pub use build::{Typed, build, build_typed, is_function, named};

/// Marks the start and the end of an equation in the plain text of a
/// shape; what is between them is its linear form.
pub const ZONE_START: char = '\u{FFF9}';
pub const ZONE_END: char = '\u{FFFB}';

/// Ends the name of a function, which is applied to what follows.
pub const APPLY: char = '\u{2061}';
/// Invisible brackets around what belongs together.
pub(super) const GROUP: (char, char) = ('〖', '〗');
pub(super) const NARY_AND: char = '▒';

/// The equation in linear form.
pub fn write(equation: &Equation) -> String {
    let mut out = String::new();
    row(&equation.row, &mut out);
    out
}

/// The plain text an equation is in a shape's text: its linear form
/// between the marks.
pub fn zone(equation: &Equation) -> String {
    format!("{ZONE_START}{}{ZONE_END}", write(equation))
}

/// Whether a character is one of the two marks about an equation.
pub fn is_mark(c: char) -> bool {
    c == ZONE_START || c == ZONE_END
}

/// Whether a character is part of a name or a number, which stay together
/// as one operand: `2ab` in `1/2ab` is all under the bar.
pub(super) fn is_operand(c: char) -> bool {
    let c = from_alphabet(c).map_or(c, |(plain, _)| plain);
    c.is_alphanumeric()
        || matches!(
            c,
            '∞' | '∂' | '∇' | '∅' | '.' | '!' | 'ℏ' | 'ℓ' | '′' | '″' | '‴'
        )
}

pub(super) fn is_open(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '⟨' | '⌊' | '⌈' | '〖')
}

pub(super) fn is_close(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '⟩' | '⌋' | '⌉' | '〗')
}

/// A delimiter that opens and closes alike.
pub(super) fn is_bar(c: char) -> bool {
    matches!(c, '|' | '‖')
}

/// The large operators, which take limits and what they range over.
pub fn is_nary(c: char) -> bool {
    matches!(
        c,
        '∑' | '∏'
            | '∐'
            | '∫'
            | '∬'
            | '∭'
            | '∮'
            | '∯'
            | '∰'
            | '⋀'
            | '⋁'
            | '⋂'
            | '⋃'
            | '⨀'
            | '⨁'
            | '⨂'
            | '⨄'
            | '⨆'
            | '∱'
            | '∲'
            | '∳'
            | '⨌'
    )
}

fn row(row: &Row, out: &mut String) {
    for (i, element) in row.iter().enumerate() {
        // A fraction's numerator is all that stands before the sign
        // without a space: one keeps what is before it out.
        let glued = i.checked_sub(1).and_then(|i| row.get(i)).is_some_and(glues);
        if glued && matches!(element, Element::Fraction { num, .. } if is_bare(num, true)) {
            out.push(' ');
        }
        // What a sum ranges over ends at a space after letters; after
        // something built up it would go on.
        let on = row.get(i + 1).is_some_and(goes_on);
        if let Element::Nary {
            op, sub, sup, body, ..
        } = element
        {
            out.push(*op);
            scripts(sub.as_ref(), sup.as_ref(), out);
            if !body.is_empty() {
                out.push(NARY_AND);
                let open = !matches!(body.last(), Some(Element::Run(_)));
                ranged(body, is_ranged(body) && !(on && open), out);
            }
        } else {
            write_element(element, out);
        }
        // What ends in an operand without brackets is ended by a space
        // before anything that would go on in it.
        let open = matches!(
            element,
            Element::Fraction { .. }
                | Element::Script { .. }
                | Element::Radical { .. }
                | Element::Nary { .. }
                | Element::Function { .. }
                | Element::Limit { .. }
        );
        if open && row.get(i + 1).is_some_and(goes_on) {
            out.push(' ');
        }
        // Nor does a sum over nothing range over what follows it.
        let over_nothing = matches!(element, Element::Nary { body, .. } if body.is_empty());
        if over_nothing && i + 1 < row.len() {
            out.push(NARY_AND);
            out.push(GROUP.0);
            out.push(GROUP.1);
        }
    }
}

/// Whether `element`, written after an operand, would be read as more of
/// it.
fn goes_on(element: &Element) -> bool {
    let Element::Run(run) = element else {
        return true;
    };
    if run.style.normal || run.style.literal {
        return true;
    }
    run.text
        .chars()
        .next()
        .is_none_or(|c| is_operand(c) || c.is_whitespace() || is_open(c) || is_bar(c))
}

/// Whether what follows `element` without a space would be read as one
/// operand with it.
fn glues(element: &Element) -> bool {
    match element {
        Element::Run(run) if run.style.literal => false,
        Element::Run(run) if run.style.normal => true,
        Element::Run(run) => run.text.chars().next_back().is_some_and(is_operand),
        Element::Fraction { .. }
        | Element::Script { .. }
        | Element::Radical { .. }
        | Element::Nary { .. }
        | Element::Function { .. }
        | Element::Limit { .. } => false,
        _ => true,
    }
}

/// Names and numbers.
fn is_name(element: &Element) -> bool {
    matches!(element, Element::Run(run)
        if !run.style.normal && !run.style.literal && run.text.chars().all(is_operand))
}

/// Brackets as they are typed, about one thing.
fn is_bracketed(element: &Element) -> bool {
    match element {
        Element::Delimited {
            open: Some(open),
            close: Some(close),
            parts,
            ..
        } => {
            let typed = (is_open(*open) && is_close(*close) && *open != GROUP.0)
                || (is_bar(*open) && open == close);
            typed && parts.len() == 1
        }
        _ => false,
    }
}

/// Whether an operand of a fraction, a script or a root is written
/// without brackets about it: a name, a number, one closed thing, or
/// names and brackets side by side. `scripts` says that a script, a root
/// or a function may be it as well.
fn is_bare(of: &Row, scripts: bool) -> bool {
    let quoted = matches!(of.as_slice(), [Element::Run(run)] if run.style.normal);
    let last = |e: &Element| {
        scripts
            && matches!(
                e,
                Element::Script { before: false, .. }
                    | Element::Radical { .. }
                    | Element::Function { .. }
            )
    };
    match of.as_slice() {
        [] => false,
        _ if quoted => true,
        [one] if is_closed(one) || last(one) => true,
        // Round brackets about all of it would vanish.
        [Element::Delimited { open, .. }] => *open != Some('(') && is_bracketed(&of[0]),
        all => all.iter().all(|e| is_name(e) || is_bracketed(e)),
    }
}

/// Whether what a sum ranges over is written as it is: operands side by
/// side, with no sign between them that would end it.
fn is_ranged(body: &Row) -> bool {
    match body.as_slice() {
        [one] => !matches!(one, Element::Nary { .. } | Element::Array { .. }) && !glues_not(one),
        all => all.iter().all(|e| is_name(e) || is_bracketed(e)),
    }
}

/// A run with a sign or a space in it, or brackets not as they are typed.
fn glues_not(element: &Element) -> bool {
    match element {
        Element::Run(_) => !is_name(element),
        Element::Delimited { .. } => !is_bracketed(element),
        _ => false,
    }
}

/// Only names and numbers.
fn is_simple(row: &Row) -> bool {
    !row.is_empty()
        && row.iter().all(|e| match e {
            Element::Run(run) => {
                !run.style.normal && !run.style.literal && run.text.chars().all(is_operand)
            }
            _ => false,
        })
}

/// What stands by itself with brackets of its own in linear form.
fn is_closed(element: &Element) -> bool {
    matches!(
        element,
        Element::Matrix { .. }
            | Element::Bar { .. }
            | Element::GroupChar { .. }
            | Element::Array { .. }
            | Element::Box(_)
            | Element::Border { .. }
            | Element::Phantom { .. }
    )
}

/// An operand of a fraction, a script or a root: bare when it is a name,
/// a number or one closed thing, in brackets that vanish otherwise.
/// `scripts` says whether a script may stand bare too.
fn operand(of: &Row, scripts: bool, out: &mut String) {
    if is_bare(of, scripts) {
        row(of, out);
    } else {
        out.push('(');
        row(of, out);
        out.push(')');
    }
}

/// What a sum ranges over, as it is or held together by invisible
/// brackets.
fn ranged(body: &Row, bare: bool, out: &mut String) {
    if bare {
        row(body, out);
    } else {
        out.push(GROUP.0);
        row(body, out);
        out.push(GROUP.1);
    }
}

/// What a function is applied to: brackets in it are kept, so what must
/// be held together is in invisible ones.
fn applied(to: &Row, out: &mut String) {
    let bare = is_simple(to)
        || matches!(
            to.as_slice(),
            [one] if is_closed(one)
                || matches!(one, Element::Delimited { .. } | Element::Function { .. })
        );
    if bare {
        row(to, out);
    } else {
        out.push(GROUP.0);
        row(to, out);
        out.push(GROUP.1);
    }
}

/// The base of a script, an accent or a limit.
fn base(of: &Row, out: &mut String) {
    let bare = is_simple(of)
        || matches!(
            of.as_slice(),
            [one] if is_closed(one) || matches!(one, Element::Delimited { .. })
        );
    if bare {
        row(of, out);
    } else {
        out.push(GROUP.0);
        row(of, out);
        out.push(GROUP.1);
    }
}

fn scripts(sub: Option<&Row>, sup: Option<&Row>, out: &mut String) {
    if let Some(sub) = sub {
        out.push('_');
        operand(sub, false, out);
    }
    if let Some(sup) = sup {
        out.push('^');
        operand(sup, false, out);
    }
}

fn write_element(element: &Element, out: &mut String) {
    match element {
        Element::Run(run) if run.style.normal => {
            out.push('"');
            out.push_str(&run.text.replace('"', "\\\""));
            out.push('"');
        }
        Element::Run(run) if run.style.literal => {
            for c in run.text.chars() {
                out.push('\\');
                out.push(c);
            }
        }
        Element::Run(run) => {
            for c in run.text.chars() {
                // The italic letters are what plain ones are built up to.
                out.push(match from_alphabet(c) {
                    Some((plain, style)) if style == super::Style::default() => plain,
                    _ => c,
                });
            }
        }
        Element::Fraction { kind, num, den } => {
            operand(num, true, out);
            out.push(match kind {
                FractionKind::Bar => '/',
                FractionKind::Skewed => '⁄',
                FractionKind::Linear => '∕',
                FractionKind::NoBar => '¦',
            });
            operand(den, true, out);
        }
        Element::Script {
            base: of,
            sub,
            sup,
            before: false,
        } => {
            base(of, out);
            scripts(sub.as_ref(), sup.as_ref(), out);
        }
        Element::Script {
            base: of, sub, sup, ..
        } => {
            out.push('(');
            scripts(sub.as_ref(), sup.as_ref(), out);
            out.push(')');
            base(of, out);
        }
        Element::Radical { degree, body } => {
            let small = degree.as_ref().and_then(|d| match d.as_slice() {
                [Element::Run(run)] if run.text == "3" => Some('∛'),
                [Element::Run(run)] if run.text == "4" => Some('∜'),
                _ => None,
            });
            match (degree, small) {
                (Some(degree), None) if !degree.is_empty() => {
                    out.push_str("√(");
                    row(degree, out);
                    out.push('&');
                    row(body, out);
                    out.push(')');
                }
                _ => {
                    out.push(small.unwrap_or('√'));
                    operand(body, false, out);
                }
            }
        }
        Element::Nary {
            op, sub, sup, body, ..
        } => {
            out.push(*op);
            scripts(sub.as_ref(), sup.as_ref(), out);
            if !body.is_empty() {
                out.push(NARY_AND);
                ranged(body, false, out);
            }
        }
        Element::Delimited {
            open,
            close,
            separator,
            parts,
        } => delimited(*open, *close, *separator, parts, out),
        Element::Matrix { rows, .. } => {
            out.push_str("■(");
            for (i, cells) in rows.iter().enumerate() {
                if i > 0 {
                    out.push('@');
                }
                for (j, cell) in cells.iter().enumerate() {
                    if j > 0 {
                        out.push('&');
                    }
                    row(cell, out);
                }
            }
            out.push(')');
        }
        Element::Accent { mark, body } => {
            operand(body, false, out);
            out.push(*mark);
        }
        Element::Bar { over, body } => bracketed(if *over { '¯' } else { '▁' }, body, out),
        Element::GroupChar { mark, body, .. } => bracketed(*mark, body, out),
        Element::Limit {
            over,
            base: of,
            limit,
        } => {
            base(of, out);
            out.push(if *over { '┴' } else { '┬' });
            operand(limit, false, out);
        }
        Element::Function { name, body } => {
            match name.as_slice() {
                // The limit under a function's name is written as a
                // subscript, which is built up to a limit again.
                [
                    Element::Limit {
                        over: false,
                        base: of,
                        limit,
                    },
                ] if is_simple(of) => {
                    row(of, out);
                    out.push('_');
                    operand(limit, false, out);
                }
                _ => row(name, out),
            }
            out.push(APPLY);
            applied(body, out);
        }
        Element::Array { rows } => {
            out.push_str("█(");
            lines(rows, out);
            out.push(')');
        }
        Element::Box(body) => bracketed('□', body, out),
        Element::Border { body, .. } => bracketed('▭', body, out),
        Element::Phantom { body, .. } => bracketed('⟡', body, out),
    }
}

fn lines(rows: &[Row], out: &mut String) {
    for (i, line) in rows.iter().enumerate() {
        if i > 0 {
            out.push('@');
        }
        row(line, out);
    }
}

fn bracketed(mark: char, body: &Row, out: &mut String) {
    out.push(mark);
    out.push('(');
    row(body, out);
    out.push(')');
}

fn delimited(
    open: Option<char>,
    close: Option<char>,
    separator: char,
    parts: &[Row],
    out: &mut String,
) {
    // Cases: a brace before equations one under another.
    if let (Some('{'), None, [part]) = (open, close, parts)
        && let [Element::Array { rows }] = part.as_slice()
    {
        out.push_str("Ⓒ(");
        lines(rows, out);
        out.push(')');
        return;
    }
    let plain = match (open, close, parts) {
        (Some(open), Some(close), [_]) => {
            (is_open(open) && is_close(close) && open != GROUP.0 && close != GROUP.1)
                || (is_bar(open) && open == close)
        }
        _ => false,
    };
    if !plain {
        out.push('├');
    }
    match open {
        Some(open) => out.push(open),
        None => out.push(' '),
    }
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push(if separator == '|' { '│' } else { separator });
        }
        row(part, out);
    }
    if !plain {
        out.push('┤');
    }
    match close {
        Some(close) => out.push(close),
        None => out.push(' '),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Run, Style};
    use super::*;

    fn run(text: &str) -> Element {
        Element::Run(Run::new(text))
    }

    fn linear(row: Row) -> String {
        write(&Equation {
            row,
            ..Equation::default()
        })
    }

    #[test]
    fn structures_are_written_on_one_line() {
        let frac = |num: Row, den: Row| Element::Fraction {
            kind: FractionKind::Bar,
            num,
            den,
        };
        let sup = |base: Row, sup: Row| Element::Script {
            base,
            sub: None,
            sup: Some(sup),
            before: false,
        };
        assert_eq!(linear(vec![frac(vec![run("𝑎")], vec![run("𝑏")])]), "a/b");
        assert_eq!(
            linear(vec![frac(
                vec![run("𝑎"), run("+"), run("𝑏")],
                vec![run("2"), run("𝑐")]
            )]),
            "(a+b)/2c"
        );
        // A fraction in a fraction is in brackets, a script is not.
        assert_eq!(
            linear(vec![frac(
                vec![frac(vec![run("a")], vec![run("b")])],
                vec![sup(vec![run("x")], vec![run("2")])]
            )]),
            "(a/b)/x^2"
        );
        assert_eq!(
            linear(vec![
                sup(vec![run("x")], vec![sup(vec![run("b")], vec![run("c")])]),
                run("y"),
                run("+1")
            ]),
            "x^(b^c) y+1"
        );
        assert_eq!(
            linear(vec![Element::Radical {
                degree: Some(vec![run("3")]),
                body: vec![run("x"), run("+1")],
            }]),
            "∛(x+1)"
        );
        assert_eq!(
            linear(vec![Element::Nary {
                op: '∑',
                under_over: None,
                sub: Some(vec![run("i"), run("=1")]),
                sup: Some(vec![run("n")]),
                body: vec![sup(vec![run("i")], vec![run("2")])],
            }]),
            "∑_(i=1)^n▒i^2"
        );
        let delimited = |open: char, close: Option<char>, part: Row| Element::Delimited {
            open: Some(open),
            close,
            separator: '|',
            parts: vec![part],
        };
        assert_eq!(
            linear(vec![Element::Function {
                name: vec![Element::Run(Run {
                    text: "sin".into(),
                    style: Style::plain(),
                })],
                body: vec![delimited('(', Some(')'), vec![run("x")])],
            }]),
            "sin\u{2061}(x)"
        );
        assert_eq!(
            linear(vec![delimited('[', Some(')'), vec![run("x")])]),
            "[x)"
        );
        assert_eq!(
            linear(vec![delimited('|', Some('|'), vec![run("x")])]),
            "|x|"
        );
        assert_eq!(
            linear(vec![delimited(']', Some('['), vec![run("x")])]),
            "├]x┤["
        );
        assert_eq!(
            linear(vec![delimited(
                '{',
                None,
                vec![Element::Array {
                    rows: vec![vec![run("a")], vec![run("b")]]
                }]
            )]),
            "Ⓒ(a@b)"
        );
        assert_eq!(
            linear(vec![Element::Matrix {
                rows: vec![
                    vec![vec![run("a")], vec![run("b")]],
                    vec![vec![], vec![run("d")]]
                ],
                places: false,
            }]),
            "■(a&b@&d)"
        );
        let text = Element::Run(Run {
            text: "if".into(),
            style: Style {
                normal: true,
                ..Style::default()
            },
        });
        assert_eq!(linear(vec![text, run("𝑥"), run(">0")]), "\"if\"x>0");
    }
}
