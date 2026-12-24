//! The box a checkbox cell shows for TRUE and FALSE (Insert > Checkbox):
//! where it is in its cell and what it is made of, for the grid and for
//! print. The sizes were measured off Excel's screen and its PDF
//! (`tools/oracle/windows/make-checkboxes.ps1`).

use crate::{CellStyle, HAlign, VAlign};

/// The box's side to the font's size, and to the side the width of its
/// line and the radius of its corners.
const SIDE: f32 = 1.03;
const LINE: f32 = 0.1;
const RADIUS: f32 = 0.17;
/// How far it is from the edge it is aligned to, in points.
const LEFT: f32 = 1.5;
const RIGHT: f32 = 3.;
const TOP: f32 = 1.7;
const BOTTOM: f32 = 1.3;

/// A box in a cell, measured from the cell's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckBox {
    pub x: f32,
    pub y: f32,
    pub side: f32,
    /// How thick its line is, and the tick.
    pub line: f32,
    pub radius: f32,
}

impl CheckBox {
    /// The box in a cell `w` by `h` large with a font `font` high, where a
    /// point is `point` long. It is centred where text would be on
    /// neither side; an indent does not move it, as in Excel.
    pub fn new((w, h): (f32, f32), style: &CellStyle, font: f32, point: f32) -> Self {
        let side = font * SIDE;
        let x = match style.h_align {
            HAlign::Left => LEFT * point,
            HAlign::Right => w - side - RIGHT * point,
            _ => (w - side) / 2.,
        };
        let y = match style.v_align {
            VAlign::Top => TOP * point,
            VAlign::Center => (h - side) / 2.,
            VAlign::Bottom => h - side - BOTTOM * point,
        };
        Self {
            x,
            y,
            side,
            line: side * LINE,
            radius: side * RADIUS,
        }
    }

    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        (self.x..=self.x + self.side).contains(&x) && (self.y..=self.y + self.side).contains(&y)
    }

    /// The box with its round corners as straight lines, `inset` in from
    /// its edge.
    pub fn outline(&self, inset: f32) -> Vec<(f32, f32)> {
        const STEPS: u8 = 6;
        let r = (self.radius - inset).max(0.);
        let (near, far) = (inset + r, self.side - inset - r);
        // The corners' centres, each turning a quarter on from the last.
        let corners = [(far, near), (far, far), (near, far), (near, near)];
        let mut out = Vec::with_capacity(4 * (usize::from(STEPS) + 1));
        for (quarter, (cx, cy)) in (0_u8..).zip(corners) {
            for step in 0..=STEPS {
                let turn = f32::from(quarter) - 1. + f32::from(step) / f32::from(STEPS);
                let (sin, cos) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
                out.push((self.x + cx + r * cos, self.y + cy + r * sin));
            }
        }
        out
    }

    /// The tick of a box that is on.
    pub fn tick(&self) -> [(f32, f32); 3] {
        [(0.24, 0.52), (0.41, 0.69), (0.77, 0.32)]
            .map(|(x, y)| (self.x + x * self.side, self.y + y * self.side))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against Excel's PDF of `checkboxes.xlsx`: 72 points to the inch,
    /// 11-point boxes in cells 52 points wide.
    #[test]
    fn boxes_are_where_excel_prints_them() {
        let at = |h_align, v_align, h| {
            let style = CellStyle {
                h_align,
                v_align,
                indent: 2,
                ..CellStyle::default()
            };
            CheckBox::new((52., h), &style, 11., 1.)
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.8, "{a} {b}");
        near(at(HAlign::General, VAlign::Bottom, 14.5).x, 20.);
        near(at(HAlign::General, VAlign::Bottom, 14.5).side, 11.4);
        near(at(HAlign::Left, VAlign::Bottom, 14.5).x, 1.4);
        near(at(HAlign::Right, VAlign::Bottom, 14.5).x, 38.3);
        near(at(HAlign::General, VAlign::Top, 40.).y, 2.3);
        near(at(HAlign::General, VAlign::Center, 40.).y, 14.6);
        near(at(HAlign::General, VAlign::Bottom, 40.).y, 27.2);
    }

    #[test]
    fn the_outline_goes_round_the_box() {
        let b = CheckBox::new((50., 20.), &CellStyle::default(), 10., 1.);
        let points = b.outline(0.);
        let of = |f: fn(f32, f32) -> f32, pick: fn(&(f32, f32)) -> f32| {
            points.iter().map(pick).reduce(f).unwrap()
        };
        assert!((of(f32::min, |p| p.0) - b.x).abs() < 1e-3);
        assert!((of(f32::max, |p| p.0) - b.x - b.side).abs() < 1e-3);
        assert!((of(f32::min, |p| p.1) - b.y).abs() < 1e-3);
        assert!((of(f32::max, |p| p.1) - b.y - b.side).abs() < 1e-3);
        assert!(b.tick().iter().all(|p| b.contains(*p)));
    }
}
