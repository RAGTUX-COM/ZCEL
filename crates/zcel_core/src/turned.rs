//! Where turned and stacked text lies in its cell, and how the edges of
//! a cell of turned text lean: Excel's rules, read from pictures of Excel
//! 365 at 175 % on 2026-12-28. The grid and the pages share them, so
//! nothing here knows a unit; `y` grows downwards.

use crate::{Book, CellRef, CellStyle, HAlign, Rotation, SheetId, Side, VAlign};

impl CellStyle {
    /// How the cell's text is turned as Excel draws it. Text that is
    /// indented, repeated across its cell or centred across several stays
    /// level whatever its angle; stacked text takes an indent.
    pub fn turn(&self) -> Rotation {
        let level = matches!(self.h_align, HAlign::Fill | HAlign::CenterAcross)
            || self.indent > 0 && self.rotation != Rotation::Stacked;
        if level { Rotation::None } else { self.rotation }
    }

    /// The angle at which the cell's sides lean when it has a border:
    /// that of its text, unless it is upright.
    pub fn lean(&self) -> Option<i16> {
        match self.turn() {
            Rotation::Degrees(d) if d.abs() != 90 && d != 0 => Some(d),
            _ => None,
        }
    }
}

/// How far to the right the top edge of a leaning cell `height` high lies
/// from its bottom edge, which stays where it is.
pub fn lean_offset(degrees: i16, height: f32) -> f32 {
    height / f32::from(degrees).to_radians().tan()
}

/// The alignment across the cell of turned text, never General: rising
/// text starts at the left and falling text ends at the right, whatever
/// the value; upright text reading up is at the right, reading down at the
/// left; stacked text is in the middle.
pub fn across(align: HAlign, turn: Rotation) -> HAlign {
    match (align, turn) {
        (HAlign::Right, _) => HAlign::Right,
        (HAlign::Center | HAlign::Distributed | HAlign::CenterAcross, _) => HAlign::Center,
        (HAlign::General, Rotation::Stacked) => HAlign::Center,
        (HAlign::General, Rotation::Degrees(90)) => HAlign::Right,
        (HAlign::General, Rotation::Degrees(d)) if d < 0 && d != -90 => HAlign::Right,
        _ => HAlign::Left,
    }
}

/// A cell that text is turned in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurnedCell {
    pub width: f32,
    pub height: f32,
    /// Anticlockwise, from -90 to 90 and not 0.
    pub degrees: i16,
    pub h_align: HAlign,
    pub v_align: VAlign,
    /// The room kept before and after a line of text, along it.
    pub pad: f32,
    /// The sides of the cell lean with the text.
    pub leans: bool,
}

/// Lines of turned text placed in a cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The top left corner, before it is turned, of each line's text.
    pub lines: Vec<(f32, f32)>,
    /// How far the lines reach across, from the cell's left edge.
    pub reach: (f32, f32),
}

impl TurnedCell {
    fn sin_cos(&self) -> (f32, f32) {
        let angle = f32::from(self.degrees).to_radians();
        let cos = if self.degrees.abs() == 90 {
            0.
        } else {
            angle.cos()
        };
        (angle.sin().abs(), cos)
    }

    /// How long a line `line` high can be for the row's height: where
    /// wrapped text breaks.
    pub fn room(&self, line: f32) -> f32 {
        let (sin, cos) = self.sin_cos();
        ((self.height - line * cos) / sin - 2. * self.pad).max(0.)
    }

    /// Places lines of text, each `line` high and as wide as `widths`
    /// says. They stand side by side, each a line's height, measured
    /// square to the text, from the one before: to its right when the text
    /// rises and to its left when it falls. A line longer than the row
    /// allows shows its start.
    pub fn place(&self, widths: &[f32], line: f32) -> Placed {
        let (sin, cos) = self.sin_cos();
        let falls = self.degrees < 0;
        let room = self.room(line);
        let widest = widths.iter().copied().fold(0., f32::max).min(room);
        let long = widest + 2. * self.pad;
        let step = line / sin;
        let others = step * widths.len().saturating_sub(1) as f32;
        // Falling text is rising text seen in a mirror.
        let align = match across(self.h_align, Rotation::Degrees(self.degrees)) {
            HAlign::Left if falls => HAlign::Right,
            HAlign::Right if falls => HAlign::Left,
            align => align,
        };
        let between = |left: f32, right: f32| match align {
            HAlign::Right => right,
            HAlign::Center => (left + right) / 2.,
            _ => left,
        };
        // The corner of the first line's box that is furthest left, and
        // from the top.
        let (low, high) = (self.height - line * cos, long * sin);
        let y = match self.v_align {
            VAlign::Top => high,
            VAlign::Center => (low + high) / 2.,
            VAlign::Bottom => low,
        };
        let wide = long * cos + line * sin + others;
        let x = if self.leans {
            // The line's upper edge lies on the leaning side of the cell.
            let foot = between(step, self.width - others);
            foot - line * sin + (self.height - (y + line * cos)) * cos / sin
        } else {
            between(0., self.width - wide)
        };
        let lines = widths
            .iter()
            .enumerate()
            .map(|(i, wide)| {
                let spare = (widest - wide.min(widest)).max(0.);
                let before = self.before() * spare;
                // Along the line from the corner to the text's start.
                let along = if falls {
                    // Seen in the mirror the line ends at the corner's
                    // side: its text starts at the far end.
                    long - self.pad - before
                } else {
                    self.pad + before
                };
                let (cx, cy) = (x + step * i as f32 + along * cos, y - along * sin);
                (if falls { self.width - cx } else { cx }, cy)
            })
            .collect();
        let reach = if falls {
            (self.width - x - wide, self.width - x)
        } else {
            (x, x + wide)
        };
        Placed { lines, reach }
    }

    /// What share of the room a shorter line leaves lies before it: each
    /// line goes to the top or the bottom of the row as the alignment says.
    fn before(&self) -> f32 {
        let falls = self.degrees < 0;
        match self.v_align {
            VAlign::Center => 0.5,
            VAlign::Top => f32::from(u8::from(!falls)),
            VAlign::Bottom => f32::from(u8::from(falls)),
        }
    }
}

/// Wrapped stacked text as its columns of letters, each at most `tall`
/// letters: broken after words, and inside a word taller than a column.
/// Spaces at the end of a column are left out.
pub fn stack_columns(text: &str, tall: usize) -> Vec<String> {
    let tall = tall.max(1);
    let mut columns: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut column = String::new();
        let mut used = 0;
        for word in paragraph.split_inclusive(' ') {
            let letters = word.trim_end().chars().count();
            if used > 0 && used + letters > tall {
                columns.push(std::mem::take(&mut column));
                used = 0;
            }
            for c in word.chars() {
                if used >= tall && c != ' ' {
                    columns.push(std::mem::take(&mut column));
                    used = 0;
                }
                column.push(c);
                used += 1;
            }
        }
        columns.push(column);
    }
    for column in &mut columns {
        column.truncate(column.trim_end().len());
    }
    columns
}

impl Book {
    /// The angle at which the sides of the cell `at` lean: that of its
    /// text when the cell has some, is not merged and has a border on any
    /// side, its own or its neighbour's.
    pub fn cell_lean(&self, sheet: SheetId, at: CellRef) -> Option<i16> {
        let style = self.style_at(sheet, at);
        let degrees = style.lean()?;
        if self.get(sheet, at).is_none() || self.merge_at(sheet, at).is_some() {
            return None;
        }
        let own = Side::ALL.iter().any(|s| style.borders.get(*s).is_some());
        let beside = |side: Side, back: Side| {
            let (dr, dc) = match side {
                Side::Left => (0, -1),
                Side::Right => (0, 1),
                Side::Top => (-1, 0),
                Side::Bottom => (1, 0),
            };
            let to = at.offset(dr, dc);
            to != at && self.style_at(sheet, to).borders.get(back).is_some()
        };
        let bordered = own
            || beside(Side::Left, Side::Right)
            || beside(Side::Right, Side::Left)
            || beside(Side::Top, Side::Bottom)
            || beside(Side::Bottom, Side::Top);
        bordered.then_some(degrees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(degrees: i16, h_align: HAlign, v_align: VAlign, leans: bool) -> TurnedCell {
        TurnedCell {
            width: 100.,
            height: 100.,
            degrees,
            h_align,
            v_align,
            pad: 4.,
            leans,
        }
    }

    fn near(a: (f32, f32), b: (f32, f32)) {
        assert!(
            (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1,
            "{a:?} {b:?}"
        );
    }

    const S: f32 = std::f32::consts::FRAC_1_SQRT_2;

    #[test]
    fn upright_text_starts_at_the_foot_or_the_head_of_the_cell() {
        use HAlign::{General, Left, Right};
        use VAlign::{Bottom, Center, Top};
        // Reading up, at the right for General: the line's top is at its
        // left, and it starts the padding above the bottom.
        near(
            cell(90, General, Bottom, false).place(&[50.], 20.).lines[0],
            (80., 96.),
        );
        near(
            cell(90, Left, Top, false).place(&[50.], 20.).lines[0],
            (0., 54.),
        );
        near(
            cell(90, Right, Center, false).place(&[50.], 20.).lines[0],
            (80., 75.),
        );
        // Reading down, at the left: the line's top is at its right.
        near(
            cell(-90, General, Bottom, false).place(&[50.], 20.).lines[0],
            (20., 46.),
        );
        near(
            cell(-90, General, Top, false).place(&[50.], 20.).lines[0],
            (20., 4.),
        );
        // Text longer than the row shows its start.
        near(
            cell(90, General, Bottom, false).place(&[500.], 20.).lines[0],
            (80., 96.),
        );
        near(
            cell(-90, General, Bottom, false).place(&[500.], 20.).lines[0],
            (20., 4.),
        );
    }

    #[test]
    fn slanting_text_has_the_box_it_takes_aligned_in_the_cell() {
        use HAlign::{General, Left};
        use VAlign::Bottom;
        let rises = cell(45, General, Bottom, false).place(&[50.], 20.);
        // The box is (58 + 20) sin 45 wide, and starts at the left edge.
        near(rises.reach, (0., 78. * S));
        near(rises.lines[0], (4. * S, 100. - 24. * S));
        let falls = cell(-45, General, Bottom, false).place(&[50.], 20.);
        near(falls.reach, (100. - 78. * S, 100.));
        near(falls.lines[0], (100. - 54. * S, 100. - 74. * S));
        // The second line lies to the right of rising text, to the left
        // of falling text, a line's height measured square to it.
        let two = cell(45, Left, Bottom, false).place(&[50., 50.], 20.);
        near((two.lines[1].0 - two.lines[0].0, 0.), (20. / S, 0.));
        let two = cell(-45, Left, Bottom, false).place(&[50., 50.], 20.);
        near((two.lines[1].0 - two.lines[0].0, 0.), (-20. / S, 0.));
        near((two.reach.0, 0.), (0., 0.));
    }

    #[test]
    fn text_in_a_leaning_cell_lies_along_its_side() {
        use HAlign::{Left, Right};
        use VAlign::{Bottom, Center, Top};
        assert!((lean_offset(45, 100.) - 100.).abs() < 0.01);
        assert!((lean_offset(-45, 100.) + 100.).abs() < 0.01);
        // At the left the line's top lies on the side, wherever it is up
        // and down: x + y is 100 along the side at 45 degrees.
        for v in [Top, Center, Bottom] {
            let (x, y) = cell(45, Left, v, true).place(&[50.], 20.).lines[0];
            near((x + y, 0.), (100., 0.));
            // At the right its foot lies on the other side.
            let (x, y) = cell(45, Right, v, true).place(&[50.], 20.).lines[0];
            near((x + y + 20. / S, 0.), (200., 0.));
            let (x, y) = cell(-45, Right, v, true).place(&[50.], 20.).lines[0];
            near((x - y, 0.), (0., 0.));
        }
    }

    #[test]
    fn stacked_text_breaks_into_columns_of_letters() {
        assert_eq!(
            stack_columns("aaaa bbbb cccc dddd eeee", 14),
            ["aaaa bbbb cccc", "dddd eeee"]
        );
        assert_eq!(stack_columns("abcdefg h", 3), ["abc", "def", "g h"]);
        assert_eq!(stack_columns("First\nTwo", 9), ["First", "Two"]);
    }

    #[test]
    fn a_cell_leans_with_a_border_on_any_side() {
        use crate::{Border, CellRange, StylePatch};
        let mut book = Book::new();
        let sheet = book.sheet_ids()[0];
        let at = CellRef::new(1, 1);
        let turn = |d| StylePatch {
            rotation: Some(Rotation::Degrees(d)),
            ..StylePatch::default()
        };
        book.set_input(sheet, at, "Text").unwrap();
        book.set_style(sheet, CellRange::single(at), turn(45));
        assert_eq!(book.cell_lean(sheet, at), None);
        // The border is the left one of the cell to its right.
        let next = CellRange::single(CellRef::new(1, 2));
        let edge = StylePatch {
            left: Some(Some(Border::thin())),
            ..StylePatch::default()
        };
        book.set_style(sheet, next, edge);
        assert_eq!(book.cell_lean(sheet, at), Some(45));
        assert_eq!(book.cell_lean(sheet, next.start), None);
        book.set_style(sheet, CellRange::single(at), turn(90));
        assert_eq!(book.cell_lean(sheet, at), None, "upright");
        book.set_style(sheet, CellRange::single(at), turn(45));
        book.set_input(sheet, at, "").unwrap();
        assert_eq!(book.cell_lean(sheet, at), None, "empty");
    }
}
