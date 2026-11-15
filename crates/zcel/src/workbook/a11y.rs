//! The grid's accessibility tree (0.2-E, first step).
//!
//! The cells are drawn, not made of elements, so the grid's element takes
//! the Grid role and pushes a synthetic GridCell node for each cell on
//! screen. A node's id is derived from its cell's address, so a cell keeps
//! its node as the sheet scrolls. The active cell is the grid's active
//! descendant: with the window's focus on the workbook, a screen reader
//! is told the active cell has focus, and follows it as it moves.
//!
//! What is not done yet: no Row nodes (GPUI's builder pushes synthetic
//! nodes only as children of the element, so cells hang off the grid
//! directly with their row and column indices); merged cells, the headers
//! and what floats over the cells (drawings, notes) have no nodes; nothing
//! answers a screen reader's actions (focusing or selecting a cell).

use gpui::accesskit::{Node, NodeId, Rect, Role};
use gpui::{A11ySubtreeBuilder, Window};
use zcel_core::{CellRef, MAX_COLS, MAX_ROWS};

use super::{HEADER_H, HEADER_W, Workbook};

/// One cell on screen, as a screen reader is told of it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CellNode {
    pub at: CellRef,
    /// What the cell shows, numbers in their format.
    pub text: String,
    /// The formula behind the value, unless the sheet hides it.
    pub formula: Option<String>,
    pub selected: bool,
    /// Left, top, right, bottom in the window, in logical pixels.
    pub bounds: (f32, f32, f32, f32),
}

/// The cells of one pane's grid, ready to push under its node.
#[derive(Debug, Clone, Default)]
pub(super) struct GridNodes {
    pub cells: Vec<CellNode>,
    /// The cell that has the keyboard, when it is on screen.
    pub active: Option<CellRef>,
    pub scale: f32,
}

impl GridNodes {
    /// The AccessKit node for `cell`.
    pub fn node(&self, cell: &CellNode) -> Node {
        let mut node = Node::new(Role::GridCell);
        node.set_label(cell.at.to_string());
        node.set_value(cell.text.clone());
        if let Some(formula) = &cell.formula {
            node.set_description(formula.clone());
        }
        node.set_selected(cell.selected);
        node.set_row_index(cell.at.row as usize);
        node.set_column_index(cell.at.col as usize);
        let (left, top, right, bottom) = cell.bounds;
        let s = f64::from(self.scale);
        node.set_bounds(Rect {
            x0: f64::from(left) * s,
            y0: f64::from(top) * s,
            x1: f64::from(right) * s,
            y1: f64::from(bottom) * s,
        });
        node
    }

    /// Pushes a node for each cell under the grid's node, and points the
    /// grid's active descendant at the active cell.
    pub fn push(&self, builder: &mut A11ySubtreeBuilder) {
        let grid = builder.parent_node();
        grid.set_row_count(MAX_ROWS as usize);
        grid.set_column_count(MAX_COLS as usize);
        let mut active: Option<NodeId> = None;
        for cell in &self.cells {
            let id = builder.synthetic_node_id((cell.at.row, cell.at.col));
            if builder.push_child(id, self.node(cell)) && Some(cell.at) == self.active {
                active = Some(id);
            }
        }
        if let Some(id) = active {
            builder.parent_node().set_active_descendant(id);
        }
    }
}

impl Workbook {
    /// The grid's nodes for the cells on screen in the pane entered, or
    /// nothing when no assistive technology is listening.
    pub(super) fn grid_nodes(&self, rows: &[u32], cols: &[u32], window: &Window) -> GridNodes {
        if !window.is_a11y_active() {
            return GridNodes::default();
        }
        let pane = self.state.pane_bounds(self.state.entered_pane());
        let top = self.grid_top() + pane.top + HEADER_H;
        let left = pane.left + HEADER_W;
        let selection = self.state.selection();
        let active = self.state.active();
        let mut nodes = GridNodes {
            cells: Vec::with_capacity(rows.len() * cols.len()),
            active: None,
            scale: window.scale_factor(),
        };
        for &row in rows {
            let y = top + self.state.row_offset(row);
            let height = self.state.row_height(row);
            for &col in cols {
                let at = CellRef::new(row, col);
                let x = left + self.state.col_offset(col);
                let formula = (self.state.book.is_formula(self.state.sheet(), at)
                    && !self.state.formula_hidden(at))
                .then(|| self.state.input(at).map(|f| f.into_owned()))
                .flatten();
                nodes.cells.push(CellNode {
                    at,
                    text: self.state.display(at).unwrap_or_default(),
                    formula,
                    selected: selection.contains(at),
                    bounds: (x, y, x + self.state.col_width(col), y + height),
                });
                if at == active {
                    nodes.active = Some(at);
                }
            }
        }
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(row: u32, col: u32, text: &str, formula: Option<&str>) -> CellNode {
        CellNode {
            at: CellRef::new(row, col),
            text: text.into(),
            formula: formula.map(Into::into),
            selected: false,
            bounds: (10., 20., 74., 40.),
        }
    }

    #[test]
    fn a_cell_reads_as_its_address_value_and_formula() {
        let nodes = GridNodes {
            scale: 2.,
            ..Default::default()
        };
        let node = nodes.node(&cell(1, 2, "40", Some("=B2*2")));
        assert_eq!(node.role(), Role::GridCell);
        assert_eq!(node.label(), Some("C2"));
        assert_eq!(node.value(), Some("40"));
        assert_eq!(node.description(), Some("=B2*2"));
        assert_eq!((node.row_index(), node.column_index()), (Some(1), Some(2)));
        assert_eq!(node.is_selected(), Some(false));
        let b = node.bounds().unwrap();
        // Logical pixels scaled to the screen's.
        assert_eq!((b.x0, b.y0, b.x1, b.y1), (20., 40., 148., 80.));
    }

    #[test]
    fn a_plain_cell_has_no_description() {
        let nodes = GridNodes {
            scale: 1.,
            ..Default::default()
        };
        assert_eq!(nodes.node(&cell(0, 0, "Jan", None)).description(), None);
    }
}
