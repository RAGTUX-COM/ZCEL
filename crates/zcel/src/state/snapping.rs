//! Snap to Grid and Snap to Shape: where the edges of a drawing go while
//! it is dragged, sized or drawn.

use zcel_core::{DrawingId, MAX_COLS, MAX_ROWS};

use super::GridState;
use super::drawings::{Handle, Rect};

/// What the edges of a dragged drawing go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Snaps {
    /// The nearest line between cells.
    pub grid: bool,
    /// The edges of the sheet's other drawings, when they are near.
    pub shapes: bool,
}

/// How near an edge of another drawing pulls, in pixels on screen.
const NEAR: f32 = 8.;

/// How far off the nearest of `lines` is from the nearest of `edges`.
fn nearest(edges: &[f32], lines: &[f32]) -> Option<f32> {
    let gaps = edges
        .iter()
        .flat_map(|edge| lines.iter().map(move |line| line - edge));
    gaps.min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

impl GridState {
    /// The lines between cells on either side of `x` or, for rows, `y`.
    fn lines_beside(&self, at: f32, rows: bool) -> [f32; 2] {
        let (x, y) = if rows { (0., at) } else { (at, 0.) };
        let here = self.marker_at(x, y);
        if rows {
            let next = (here.row + 1).min(MAX_ROWS - 1);
            [self.row_span(0, here.row), self.row_span(0, next)]
        } else {
            let next = (here.col + 1).min(MAX_COLS - 1);
            [self.col_span(0, here.col), self.col_span(0, next)]
        }
    }

    /// How far to move `edges`, which stand at places along the sheet, to
    /// where `snaps` puts them: to an edge of another drawing near one of
    /// them, or the first of them to the nearest line between cells.
    fn snap_by(&self, edges: &[f32], rows: bool, snaps: Snaps, but: &[DrawingId]) -> f32 {
        if snaps.shapes {
            let others = self
                .drawings()
                .filter(|d| !d.hidden && !but.contains(&d.id))
                .map(|d| self.anchor_rect(&d.anchor));
            let lines: Vec<f32> = others
                .flat_map(|r| match rows {
                    true => [r.y, r.y + r.h],
                    false => [r.x, r.x + r.w],
                })
                .collect();
            if let Some(by) = nearest(edges, &lines).filter(|by| by.abs() <= NEAR) {
                return by;
            }
        }
        match edges.first() {
            Some(first) if snaps.grid => {
                nearest(&[*first], &self.lines_beside(*first, rows)).unwrap_or(0.)
            }
            _ => 0.,
        }
    }

    /// `delta`, by which `from` is dragged, or one of its handles, so that
    /// the edges that move stand where `snaps` puts them. Drawings `but`
    /// are the ones dragged, which draw nothing to themselves.
    pub fn snapped(
        &self,
        from: Rect,
        handle: Option<Handle>,
        delta: (f32, f32),
        snaps: Snaps,
        but: &[DrawingId],
    ) -> (f32, f32) {
        let moved = |start: f32, len: f32, by: f32, pull: Option<i8>, rows: bool| {
            let edges = match pull {
                None => vec![start + by, start + len + by],
                Some(0) => return by,
                Some(way) if way < 0 => vec![start + by],
                Some(_) => vec![start + len + by],
            };
            by + self.snap_by(&edges, rows, snaps, but)
        };
        (
            moved(from.x, from.w, delta.0, handle.map(|h| h.dx), false),
            moved(from.y, from.h, delta.1, handle.map(|h| h.dy), true),
        )
    }

    /// `point` of the sheet where `snaps` puts it, for a corner of a shape
    /// being drawn.
    pub fn snapped_point(&self, point: (f32, f32), snaps: Snaps) -> (f32, f32) {
        (
            point.0 + self.snap_by(&[point.0], false, snaps, &[]),
            point.1 + self.snap_by(&[point.1], true, snaps, &[]),
        )
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;
    use zcel_core::shape::gallery::by_label;

    use super::*;

    const GRID: Snaps = Snaps {
        grid: true,
        shapes: false,
    };
    const SHAPES: Snaps = Snaps {
        grid: false,
        shapes: true,
    };

    #[test]
    fn edges_go_to_the_lines_between_cells_and_to_other_drawings() {
        let mut s = GridState::new(Book::new());
        let rect = |x, y, w, h| Rect { x, y, w, h };
        let shape = by_label("Rectangle").unwrap();
        s.insert_shape(shape, rect(301., 203., 50., 30.), (false, false));
        s.insert_shape(shape, rect(10., 10., 40., 30.), (false, false));
        let dragged = [s.selected_drawing().unwrap().id];
        let from = rect(10., 10., 40., 30.);
        let (col, row) = (s.col_span(0, 1), s.row_span(0, 1));
        let to = |handle, delta, snaps| s.snapped(from, handle, delta, snaps, &dragged);

        // Moved, its corner goes to a corner of a cell.
        let (dx, dy) = to(None, (col - 14., row - 7.), GRID);
        assert_eq!((from.x + dx, from.y + dy), (col, row));
        // Its right side alone, pulled by that handle.
        let right = Some(Handle { dx: 1, dy: 0 });
        let (dx, dy) = to(right, (2. * col - 45., 5.), GRID);
        assert_eq!((from.x + from.w + dx, dy), (2. * col, 5.));

        // Near another drawing, whichever edge is nearest goes to it.
        let other = s.drawings().next().unwrap();
        let other = s.anchor_rect(&other.anchor);
        let (dx, dy) = to(None, (other.x - 50. - 5., other.y + 3. - 10.), SHAPES);
        assert_eq!(from.x + from.w + dx, other.x);
        assert_eq!(from.y + dy, other.y);
        // Far from any, and with both off, it is where it is dragged.
        assert_eq!(to(None, (100., 60.), SHAPES), (100., 60.));
        assert_eq!(to(None, (7., 9.), Snaps::default()), (7., 9.));
        assert_eq!(s.snapped_point((col + 3., row - 2.), GRID), (col, row));
    }

    #[test]
    fn a_group_taken_apart_is_made_again() {
        let mut s = GridState::new(Book::new());
        let shape = by_label("Rectangle").unwrap();
        let mut ids = Vec::new();
        for x in [10., 60., 110., 160.] {
            let rect = Rect {
                x,
                y: 10.,
                w: 30.,
                h: 30.,
            };
            s.insert_shape(shape, rect, (false, false));
            ids.push(s.selected_drawing().unwrap().id);
        }
        assert!(!s.can_regroup(), "no group was taken apart");
        s.select_drawings(&ids[..3]);
        assert!(s.group_drawings(None) && !s.can_regroup());
        assert!(s.ungroup_drawings());
        let parts = s.selected_drawings();
        assert_eq!(parts.len(), 3);
        // One of them stands for the group; one that was in none does not.
        s.select_drawing(Some(ids[3]));
        assert!(!s.can_regroup() && !s.regroup_drawings(None));
        s.select_drawing(Some(parts[1]));
        assert!(s.can_regroup());
        let count = s.drawings().count();
        assert_eq!(count, 4);
        assert!(s.regroup_drawings(None));
        assert_eq!(s.drawings().count(), 2);
        assert!(s.can_ungroup(), "the group is selected");
        s.undo();
        assert_eq!(s.drawings().count(), 4, "one step");
        // What is left of a group is grouped; one alone cannot be.
        s.select_drawing(Some(parts[0]));
        s.delete_drawing();
        s.select_drawing(Some(parts[1]));
        assert!(s.can_regroup());
        s.select_drawing(Some(parts[2]));
        s.delete_drawing();
        s.select_drawing(Some(parts[1]));
        assert!(!s.can_regroup());
        // Nor can one whose group is a part of another.
        s.undo();
        s.select_drawings(&[parts[1], ids[3]]);
        assert!(s.group_drawings(None));
        s.select_drawing(Some(parts[2]));
        assert!(!s.can_regroup());
    }
}
