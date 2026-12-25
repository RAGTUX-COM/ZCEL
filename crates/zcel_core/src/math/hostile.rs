//! Equations made to be too deep, too long or of no sense, as a file or a
//! paste can hold them: nothing here may panic, run out of stack or take
//! longer than a person waits.

use std::cell::Cell;
use std::sync::mpsc;
use std::time::Duration;

use super::edit::{self, ZONE_TREE};
use super::layout::{Setting, lay_out};
use super::linear::{self, ZONE_END, build};
use super::{Element, Equation, FractionKind, MAX_DEPTH, MAX_ELEMENTS, Row, Run, taller};
use crate::TextBuffer;
use crate::print::{ApproxMeasure, Font, Measure};
use crate::shape::color::Rgba;

/// Runs `f` on less stack than a program's first thread has, and fails if
/// it is not done in a time no honest input comes near.
fn soon(what: &str, f: impl FnOnce() + Send + 'static) {
    let (done, wait) = mpsc::channel();
    let thread = std::thread::Builder::new().stack_size(768 * 1024);
    let thread = thread.spawn(move || {
        f();
        let _ = done.send(());
    });
    let thread = thread.unwrap();
    match wait.recv_timeout(Duration::from_secs(30)) {
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what} goes on without end"),
        _ => thread.join().unwrap_or_else(|_| panic!("{what} failed")),
    }
}

fn r(text: &str) -> Element {
    Element::Run(Run::new(text))
}

fn whole(row: Row) -> Equation {
    Equation {
        display: true,
        row,
        ..Equation::default()
    }
}

/// Everything done with an equation once it is built.
fn used(row: Row) {
    assert!(!taller(&row, MAX_DEPTH), "deeper than an equation may be");
    let line = edit::encode(&row);
    let equation = whole(row);
    assert_eq!(whole(edit::decode(&line)).joined(), equation.joined());
    let _ = edit::places(&line);
    let _ = linear::write(&equation);
    let _ = laid(&equation, 20.);
}

fn laid(equation: &Equation, size: f64) -> super::layout::Laid {
    lay_out(
        equation,
        &Setting {
            measure: &ApproxMeasure,
            size,
            color: Rgba::BLACK,
            math_font: None,
            text_font: "Body",
        },
    )
}

#[test]
fn brackets_never_closed_are_not_read_again_and_again() {
    // Each bracket is tried, found open and taken for a sign; what is
    // after it must not be read twice for each.
    let signs = "+".repeat(19_000);
    for open in ["(", "[(", "(_", "├(", "|(", "√("] {
        let typed = open.repeat(20) + &signs;
        soon(open, move || used(build(&typed)));
    }
    let digits = "(".repeat(30) + &"1".repeat(19_000);
    soon("digits", move || used(build(&digits)));
    // Letters, each of which could begin the name of a function.
    let letters = "a".repeat(19_000);
    soon("letters", move || used(build(&letters)));
    // More than an equation is.
    let million = "(".repeat(1 << 20);
    soon("a million", move || assert_eq!(build(&million).len(), 1));
}

#[test]
fn what_is_built_is_no_deeper_than_an_equation() {
    // Fractions over fractions in brackets in fractions.
    let mut typed = "x".to_owned();
    for _ in 0..38 {
        typed = format!("[{typed}]{}", "/a".repeat(39));
    }
    soon("fractions", move || used(build(&typed)));
    let mut typed = "x".to_owned();
    for _ in 0..38 {
        typed = format!("[{typed}]{}", "\u{302}′".repeat(4));
    }
    soon("accents", move || used(build(&typed)));
    // Built up a little at a time, as it is typed.
    soon("typed", || {
        let mut line = "x".to_owned();
        for _ in 0..3 * MAX_DEPTH {
            line.push_str("/2 ");
            if let Some((built, _)) = edit::built_up(&line, line.len()) {
                line = built;
            }
            assert_eq!(edit::normal(&line), line, "something was dropped");
        }
        assert_eq!(line.matches('2').count(), 3 * MAX_DEPTH);
    });
}

#[test]
fn a_matrix_is_no_larger_than_what_was_typed() {
    // One row of many cells and many rows of one are not all their cells.
    let typed = format!("■({}{})", "&".repeat(9_000), "@".repeat(9_000));
    soon("a matrix", move || {
        let row = build(&typed);
        assert!(edit::encode(&row).len() < 1 << 20);
        used(row);
    });
}

/// A measure that counts the letters it is asked for: a font's own takes
/// far longer for each than [`ApproxMeasure`].
struct Counts(Cell<usize>);

impl Measure for Counts {
    fn width(&self, text: &str, font: &Font) -> f32 {
        self.0.set(self.0.get() + text.len());
        ApproxMeasure.width(text, font)
    }
}

#[test]
fn a_long_run_is_laid_out_in_a_time_that_grows_with_it() {
    for n in [1, 40] {
        let equation = whole((0..n).map(|_| r(&"x".repeat(20_000 / n))).collect());
        soon("a run", move || {
            let counts = Counts(Cell::new(0));
            let set = lay_out(
                &equation,
                &Setting {
                    measure: &counts,
                    size: 20.,
                    color: Rgba::BLACK,
                    math_font: None,
                    text_font: "Body",
                },
            );
            assert_eq!(set.rows[0].stops.len(), 20_001);
            assert!(set.rows[0].stops.is_sorted());
            // The letters measured, for all the places in them.
            assert!(counts.0.get() < 100 * 20_000, "{}", counts.0.get());
        });
    }
}

#[test]
fn no_size_breaks_the_layout() {
    let brackets = "(a/b)+[a/b]+{a/b}+⟨a/b⟩+√(3&x)+∑_(i=1)^n▒i+■(a&b@c)+x\u{302}";
    let row = build(brackets);
    for size in [
        0.,
        -20.,
        1e-300,
        1e30,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let set = laid(&whole(row.clone()), size);
        assert!(
            set.width.is_finite() && set.ascent.is_finite() && set.descent.is_finite(),
            "{size}"
        );
    }
}

#[test]
fn deep_and_wide_lines_are_read_and_placed() {
    let fraction = |num: Row| Element::Fraction {
        kind: FractionKind::Bar,
        num,
        den: vec![r("y")],
    };
    // The deepest an equation may be comes back whole.
    let mut deep = vec![r("x")];
    for _ in 0..MAX_DEPTH {
        deep = vec![fraction(deep)];
    }
    let kept = deep.clone();
    soon("the deepest", move || used(kept));
    // One deeper than that keeps its letters, and what is after it stays
    // where it was.
    let deeper = vec![fraction(deep), r("z")];
    let line = edit::encode(&deeper);
    let read = edit::decode(&line);
    assert_eq!(read.len(), 2);
    assert_eq!(read[1], r("z"));
    let letters = |line: &str| line.matches(['x', 'y', 'z']).count();
    assert_eq!(letters(&edit::encode(&read)), letters(&line));

    // Many structures side by side.
    let wide: Row = (0..MAX_ELEMENTS / 2).map(|_| fraction(vec![])).collect();
    let line = edit::encode(&wide);
    soon("many fractions", move || {
        let mut buffer = TextBuffer::new(format!("{ZONE_TREE}{line}{ZONE_END}"));
        buffer.move_to(ZONE_TREE.len_utf8(), false);
        let was = buffer.clone();
        buffer.insert("x");
        edit::settle(&was, &mut buffer);
        assert!(buffer.text().contains('x'));
    });
}
