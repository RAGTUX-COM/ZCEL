//! Equations made to be too deep, too long or of no sense, as a file or a
//! paste can hold them: nothing here may panic, run out of stack or take
//! longer than a person waits.

use std::cell::Cell;
use std::sync::mpsc;
use std::time::Duration;

use super::layout::{Setting, lay_out};
use super::linear::build;
use super::{Element, Equation, Row, Run};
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
