//! The grid's accessibility tree (0.2-E).
//!
//! The cells are drawn, not made of elements, so the grid's element takes
//! the Grid role and pushes synthetic nodes for what is on screen: a Row
//! of ColumnHeaders, then a Row per sheet row holding its RowHeader and its
//! GridCells. A merged cell is one node spanning its rows and columns, in
//! the first of its rows on screen. A node's id is derived from what it
//! stands for (a cell's address, a row's or column's number), so a cell
//! keeps its node as the sheet scrolls. The active cell is the grid's
//! active descendant: with the window's focus on the workbook, a screen
//! reader is told the active cell has focus, and follows it as it moves.
//! A reader's Focus or Click on a cell makes it the active cell.
//!
//! GPUI's builder pushes synthetic nodes only as leaves of the element
//! (`A11ySubtreeBuilder::push_child`), but it lets the element's own node
//! be changed (`parent_node`), and a leaf may carry children of its own.
//! So every node is pushed as a leaf, each Row is given its cells as
//! children, and the grid's children are then set to the Rows alone: each
//! node still has one parent, and the tree is nested.
//!
//! What is not done yet: what floats over the cells (drawings, notes) has
//! no nodes, and AccessKit has no relation from a cell to its headers, so
//! a reader finds them by position only.

use std::cell::RefCell;
use std::hash::Hash;
use std::rc::Rc;

use gpui::accesskit::{Action, Node, NodeId, Rect, Role};
use gpui::{A11ySubtreeBuilder, AnyElement, Context, IntoElement, Styled, Window, canvas};
use zcel_core::{CellRange, CellRef, MAX_COLS, MAX_ROWS, PaneId, column_name};

use super::Workbook;
use crate::state::{GridState, Picked, Reach};

/// Left, top, right, bottom in the window, in logical pixels.
pub(super) type Bounds = (f32, f32, f32, f32);

/// What a synthetic node stands for, hashed into its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Key {
    /// The row of column headers.
    HeaderRow,
    ColumnHeader(u32),
    Row(u32),
    RowHeader(u32),
    /// A cell, or a merged cell by its anchor.
    Cell(u32, u32),
}

/// One cell on screen, as a screen reader is told of it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CellNode {
    pub at: CellRef,
    /// Rows and columns it spans: more than one for a merged cell.
    pub span: (u32, u32),
    /// What the cell shows, numbers in their format.
    pub text: String,
    /// The formula behind the value in the formula language, as the
    /// formula bar shows it, unless the sheet hides it.
    pub formula: Option<String>,
    pub selected: bool,
    /// For a cell that shows a checkbox, whether it is ticked.
    pub ticked: Option<bool>,
    pub bounds: Bounds,
}

/// One sheet row on screen: its header and the cells that start in it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RowNode {
    pub row: u32,
    /// The row header's bounds; the row's run on to its last cell.
    pub header: Bounds,
    pub cells: Vec<CellNode>,
}

/// The rows and columns of one pane's grid, ready to push under its node.
#[derive(Debug, Clone, Default)]
pub(super) struct GridNodes {
    /// The column headers on screen, with their bounds.
    pub columns: Vec<(u32, Bounds)>,
    pub rows: Vec<RowNode>,
    /// The cell that has the keyboard (a merged cell's anchor), when it
    /// is on screen.
    pub active: Option<CellRef>,
    /// Whether the sheet's cells go by row and column number.
    pub r1c1: bool,
    pub scale: f32,
}

/// The nodes made from [`GridNodes`], before they are pushed.
#[derive(Debug, Default)]
pub(super) struct Tree {
    /// Every node, the Rows' cells and headers included.
    pub nodes: Vec<(NodeId, Node)>,
    /// The grid's own children: the Rows.
    pub children: Vec<NodeId>,
    pub active: Option<NodeId>,
    /// Each cell's node, for the actions a reader may ask of it.
    pub cells: Vec<(NodeId, CellRef)>,
}

/// The cells' node ids from the last tree pushed, for the actions.
pub(super) type CellIds = Rc<RefCell<Vec<(NodeId, CellRef)>>>;

impl GridNodes {
    fn rect(&self, (left, top, right, bottom): Bounds) -> Rect {
        let s = f64::from(self.scale);
        Rect {
            x0: f64::from(left) * s,
            y0: f64::from(top) * s,
            x1: f64::from(right) * s,
            y1: f64::from(bottom) * s,
        }
    }

    /// The AccessKit node for `cell`.
    pub fn node(&self, cell: &CellNode) -> Node {
        let mut node = Node::new(Role::GridCell);
        node.set_label(if self.r1c1 {
            format!("R{}C{}", cell.at.row + 1, cell.at.col + 1)
        } else {
            cell.at.to_string()
        });
        node.set_value(cell.text.clone());
        if let Some(formula) = &cell.formula {
            node.set_description(formula.clone());
        }
        node.set_selected(cell.selected);
        if let Some(ticked) = cell.ticked {
            node.set_toggled(ticked.into());
        }
        node.set_row_index(cell.at.row as usize);
        node.set_column_index(cell.at.col as usize);
        if cell.span != (1, 1) {
            node.set_row_span(cell.span.0 as usize);
            node.set_column_span(cell.span.1 as usize);
        }
        node.set_bounds(self.rect(cell.bounds));
        node.add_action(Action::Focus);
        node.add_action(Action::Click);
        node
    }

    /// The nodes, with ids from `id`.
    pub fn tree(&self, id: impl Fn(Key) -> NodeId) -> Tree {
        let mut tree = Tree::default();
        if self.columns.is_empty() && self.rows.is_empty() {
            return tree;
        }
        // The header row: one ColumnHeader per column on screen.
        let mut header_row = Node::new(Role::Row);
        for &(col, bounds) in &self.columns {
            let mut header = Node::new(Role::ColumnHeader);
            header.set_label(if self.r1c1 {
                (col + 1).to_string()
            } else {
                column_name(col)
            });
            header.set_column_index(col as usize);
            header.set_bounds(self.rect(bounds));
            let header_id = id(Key::ColumnHeader(col));
            header_row.push_child(header_id);
            tree.nodes.push((header_id, header));
        }
        if let (Some(first), Some(last)) = (self.columns.first(), self.columns.last()) {
            header_row.set_bounds(self.rect((first.1.0, first.1.1, last.1.2, last.1.3)));
        }
        let header_row_id = id(Key::HeaderRow);
        tree.nodes.push((header_row_id, header_row));
        tree.children.push(header_row_id);

        for row in &self.rows {
            let mut node = Node::new(Role::Row);
            node.set_row_index(row.row as usize);
            let mut header = Node::new(Role::RowHeader);
            header.set_label((row.row + 1).to_string());
            header.set_row_index(row.row as usize);
            header.set_bounds(self.rect(row.header));
            let header_id = id(Key::RowHeader(row.row));
            node.push_child(header_id);
            tree.nodes.push((header_id, header));
            let mut right = row.header.2;
            for cell in &row.cells {
                let cell_id = id(Key::Cell(cell.at.row, cell.at.col));
                node.push_child(cell_id);
                tree.nodes.push((cell_id, self.node(cell)));
                tree.cells.push((cell_id, cell.at));
                if Some(cell.at) == self.active {
                    tree.active = Some(cell_id);
                }
                if cell.at.row == row.row {
                    right = right.max(cell.bounds.2);
                }
            }
            let (left, top, _, bottom) = row.header;
            node.set_bounds(self.rect((left, top, right, bottom)));
            let row_id = id(Key::Row(row.row));
            tree.nodes.push((row_id, node));
            tree.children.push(row_id);
        }
        tree
    }

    /// Pushes the nodes under the grid's node, and points the grid's
    /// active descendant at the active cell. Returns the cells' ids.
    pub fn push(&self, builder: &mut A11ySubtreeBuilder) -> Vec<(NodeId, CellRef)> {
        let tree = self.tree(|key| builder.synthetic_node_id(key));
        let grid = builder.parent_node();
        grid.set_row_count(MAX_ROWS as usize);
        grid.set_column_count(MAX_COLS as usize);
        // What the element's own children put there stays first.
        let mut children = grid.children().to_vec();
        let mut pushed = std::collections::HashSet::new();
        for (id, node) in tree.nodes {
            if builder.push_child(id, node) {
                pushed.insert(id);
            }
        }
        // Pushing made every node the grid's child; the Rows are its
        // children, the rest theirs.
        children.extend(tree.children.iter().filter(|id| pushed.contains(id)));
        builder.parent_node().set_children(children);
        if let Some(id) = tree.active.filter(|id| pushed.contains(id)) {
            builder.parent_node().set_active_descendant(id);
        }
        tree.cells
            .into_iter()
            .filter(|(id, _)| pushed.contains(id))
            .collect()
    }
}

/// The formula behind `at` as the formula bar shows it: in the formula
/// language, a fixed array's in braces from each of its cells, and nothing
/// when the sheet hides it.
pub(super) fn shown_formula(state: &GridState, at: CellRef) -> Option<String> {
    let sheet = state.sheet();
    if let Some(block) = state.book.fixed_array(sheet, at) {
        if state.formula_hidden(block.start) {
            return None;
        }
        let formula = state.input(block.start)?;
        return Some(format!("{{{}}}", state.shown_input(&formula, block.start)));
    }
    if !state.book.is_formula(sheet, at) || state.formula_hidden(at) {
        return None;
    }
    let input = state.input(at)?;
    Some(state.shown_input(&input, at).into_owned())
}

/// The nodes for the cells `rows` by `cols` on screen, the cell area's top
/// left corner at `(left, top)` in the window.
pub(super) fn grid_nodes(
    state: &GridState,
    rows: &[u32],
    cols: &[u32],
    (left, top): (f32, f32),
    scale: f32,
) -> GridNodes {
    let active = state.merge_anchor(state.active());
    let (header_w, header_h) = (state.header_width(), state.header_height());
    // Where each column is drawn: on a right-to-left sheet the first is
    // at the right and the row headers past it.
    let x = |col: u32| left + state.col_left(col);
    let headers = if state.right_to_left() {
        left + state.viewport_width() + header_w
    } else {
        left
    };
    let y = |row: u32| top + state.row_offset(row);
    let mut nodes = GridNodes {
        columns: cols
            .iter()
            .map(|&col| {
                (
                    col,
                    (x(col), top - header_h, x(col) + state.col_width(col), top),
                )
            })
            .collect(),
        rows: Vec::with_capacity(rows.len()),
        active: None,
        r1c1: state.is_r1c1(),
        scale,
    };
    // A merged cell's bounds are those of its cells on screen.
    let span_bounds = |m: CellRange| -> Option<Bounds> {
        let r0 = *rows.iter().find(|&&r| r >= m.start.row && r <= m.end.row)?;
        let r1 = *rows
            .iter()
            .rfind(|&&r| r >= m.start.row && r <= m.end.row)?;
        let c0 = *cols.iter().find(|&&c| c >= m.start.col && c <= m.end.col)?;
        let c1 = *cols
            .iter()
            .rfind(|&&c| c >= m.start.col && c <= m.end.col)?;
        Some((
            x(c0).min(x(c1)),
            y(r0),
            (x(c1) + state.col_width(c1)).max(x(c0) + state.col_width(c0)),
            y(r1) + state.row_height(r1),
        ))
    };
    for &row in rows {
        let height = state.row_height(row);
        let mut cells = Vec::with_capacity(cols.len());
        for &col in cols {
            let here = CellRef::new(row, col);
            let (at, span, bounds) = match state.merge_at(here) {
                Some(m) => {
                    let Some(bounds) = span_bounds(m) else {
                        continue;
                    };
                    // Only the first of its cells on screen stands for it.
                    if (x(col), y(row)) != (bounds.0, bounds.1) {
                        continue;
                    }
                    let span = (m.end.row - m.start.row + 1, m.end.col - m.start.col + 1);
                    (m.start, span, bounds)
                }
                None => (
                    here,
                    (1, 1),
                    (
                        x(col),
                        y(row),
                        x(col) + state.col_width(col),
                        y(row) + height,
                    ),
                ),
            };
            cells.push(CellNode {
                at,
                span,
                text: match state.book.cell_picture(state.sheet(), at) {
                    // A picture is told by what describes it.
                    Some(picture) => picture.label().to_owned(),
                    None => state.display(at).unwrap_or_default(),
                },
                formula: shown_formula(state, at),
                selected: state.in_selection(at),
                ticked: state.checkbox(at).map(|t| t.unwrap_or(false)),
                bounds,
            });
            if at == active {
                nodes.active = Some(at);
            }
        }
        nodes.rows.push(RowNode {
            row,
            header: (headers - header_w, y(row), headers, y(row) + height),
            cells,
        });
    }
    nodes
}

impl Workbook {
    /// The grid's nodes for the cells on screen in the pane entered, or
    /// nothing when no assistive technology is listening.
    pub(super) fn grid_nodes(&self, rows: &[u32], cols: &[u32], window: &Window) -> GridNodes {
        if !window.is_a11y_active() {
            return GridNodes::default();
        }
        let pane = self.state.pane_bounds(self.state.entered_pane());
        let top = self.grid_top() + pane.top + self.state.header_height();
        let across = self.state.pane_left(self.state.entered_pane());
        let left = self.grid_left() + across + self.state.header_width();
        grid_nodes(&self.state, rows, cols, (left, top), window.scale_factor())
    }

    /// An empty element that, as it paints, answers a reader's Focus and
    /// Click on each cell node in `ids` by making that cell the active
    /// one (in `pane`, when the view is split).
    pub(super) fn a11y_actions(
        &self,
        ids: CellIds,
        pane: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workbook = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                for &(id, at) in ids.borrow().iter() {
                    for action in [Action::Focus, Action::Click] {
                        let workbook = workbook.clone();
                        window.on_a11y_action(id, action, move |_, window, cx| {
                            workbook
                                .update(cx, |this, cx| {
                                    // A dialog's box may ask for the cell;
                                    // the grid waits behind it otherwise.
                                    let picked = Picked::Cell(at);
                                    if action == Action::Click
                                        && this.pick_on_sheet(picked, Reach::New, window, cx)
                                    {
                                        return;
                                    }
                                    // The grid waits behind a dialog, and for no
                                    // calculation.
                                    if this.press_waits_for_part(
                                        Some(super::keyboard::Part::Grid),
                                        window,
                                    ) {
                                        return;
                                    }
                                    window.focus(&this.focus, cx);
                                    if let Some(pane) = pane {
                                        this.state.activate_pane(pane);
                                    }
                                    this.update_at_once(cx, |s| s.select(at, false));
                                })
                                .ok();
                        });
                    }
                }
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::DEFAULT_ROW_H;
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    use zcel_core::Book;
    use zcel_core::formula::FormulaLocale;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn cell(row: u32, col: u32, text: &str, formula: Option<&str>) -> CellNode {
        CellNode {
            at: CellRef::new(row, col),
            span: (1, 1),
            text: text.into(),
            formula: formula.map(Into::into),
            selected: false,
            ticked: None,
            bounds: (10., 20., 74., 40.),
        }
    }

    fn id(key: Key) -> NodeId {
        NodeId(BuildHasherDefault::<DefaultHasher>::default().hash_one(key))
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * DEFAULT_ROW_H, 5. * s.default_col_width());
        s
    }

    /// The tree for the first `rows` by `cols` cells of `s`.
    fn tree_of(s: &GridState, rows: u32, cols: u32) -> (GridNodes, Tree) {
        let rows: Vec<u32> = (0..rows).collect();
        let cols: Vec<u32> = (0..cols).collect();
        let nodes = grid_nodes(s, &rows, &cols, (s.header_width(), s.header_height()), 1.);
        let tree = nodes.tree(id);
        (nodes, tree)
    }

    fn node(tree: &Tree, key: Key) -> &Node {
        let want = id(key);
        &tree.nodes.iter().find(|(id, _)| *id == want).unwrap().1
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
        assert_eq!((node.row_span(), node.column_span()), (None, None));
        let b = node.bounds().unwrap();
        // Logical pixels scaled to the screen's.
        assert_eq!((b.x0, b.y0, b.x1, b.y1), (20., 40., 148., 80.));
    }

    #[test]
    fn in_r1c1_cells_and_columns_read_by_number() {
        let mut s = GridState::new(zcel_core::Book::new());
        s.set_viewport(400., 800.);
        s.set_book_settings(crate::state::BookSettings {
            style: zcel_core::RefStyle::R1C1,
            ..s.book_settings()
        });
        let (nodes, tree) = tree_of(&s, 2, 3);
        let node = nodes.node(&cell(1, 2, "40", None));
        assert_eq!(node.label(), Some("R2C3"));
        let headers: Vec<&str> = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::ColumnHeader)
            .filter_map(|(_, n)| n.label())
            .collect();
        assert_eq!(headers, ["1", "2", "3"]);
    }

    #[test]
    fn a_plain_cell_has_no_description() {
        let nodes = GridNodes {
            scale: 1.,
            ..Default::default()
        };
        assert_eq!(nodes.node(&cell(0, 0, "Jan", None)).description(), None);
    }

    #[test]
    fn the_grid_holds_a_header_row_then_a_row_per_sheet_row_with_its_header_and_cells() {
        let (_, tree) = tree_of(&state(), 3, 2);
        let ids: Vec<NodeId> = [Key::HeaderRow, Key::Row(0), Key::Row(1), Key::Row(2)]
            .into_iter()
            .map(id)
            .collect();
        assert_eq!(tree.children, ids);

        let head = node(&tree, Key::HeaderRow);
        assert_eq!(head.role(), Role::Row);
        assert_eq!(
            head.children(),
            [id(Key::ColumnHeader(0)), id(Key::ColumnHeader(1))]
        );
        let b = node(&tree, Key::ColumnHeader(1));
        assert_eq!(b.role(), Role::ColumnHeader);
        assert_eq!((b.label(), b.column_index()), (Some("B"), Some(1)));

        let row = node(&tree, Key::Row(1));
        assert_eq!((row.role(), row.row_index()), (Role::Row, Some(1)));
        assert_eq!(
            row.children(),
            [
                id(Key::RowHeader(1)),
                id(Key::Cell(1, 0)),
                id(Key::Cell(1, 1))
            ]
        );
        let header = node(&tree, Key::RowHeader(1));
        assert_eq!(header.role(), Role::RowHeader);
        assert_eq!((header.label(), header.row_index()), (Some("2"), Some(1)));
        let a2 = node(&tree, Key::Cell(1, 0));
        assert_eq!((a2.role(), a2.label()), (Role::GridCell, Some("A2")));

        // Every node but the Rows has exactly one parent among them.
        for (child, _) in &tree.nodes {
            let parents = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.children().contains(child))
                .count();
            let expected = usize::from(!tree.children.contains(child));
            assert_eq!(parents, expected, "{child:?}");
        }
    }

    #[test]
    fn a_row_spans_from_its_header_to_its_last_cell() {
        let s = state();
        let (_, tree) = tree_of(&s, 2, 3);
        let b = node(&tree, Key::Row(1)).bounds().unwrap();
        let w = f64::from(s.default_col_width());
        let (h, hw) = (f64::from(DEFAULT_ROW_H), f64::from(s.header_width()));
        let header_h = f64::from(s.header_height());
        assert_eq!(
            (b.x0, b.y0, b.x1, b.y1),
            (0., header_h + h, hw + 3. * w, header_h + 2. * h)
        );
    }

    #[test]
    fn a_merged_cell_is_one_node_spanning_its_rows_and_columns() {
        let mut s = state();
        s.select(at("B2"), false);
        s.type_text("merged");
        assert!(s.commit());
        s.select(at("B2"), false);
        s.select(at("C4"), true);
        assert_eq!(s.merge_cells(crate::state::MergeKind::Merge), Ok(0));
        let (_, tree) = tree_of(&s, 5, 4);

        let b2 = node(&tree, Key::Cell(1, 1));
        assert_eq!((b2.label(), b2.value()), (Some("B2"), Some("merged")));
        assert_eq!((b2.row_span(), b2.column_span()), (Some(3), Some(2)));
        let b = b2.bounds().unwrap();
        let w = f64::from(s.default_col_width());
        let h = f64::from(DEFAULT_ROW_H);
        assert_eq!((b.x1 - b.x0, b.y1 - b.y0), (2. * w, 3. * h));
        // No node for the cells it covers; the rows below hold the others.
        for (row, col) in [(1, 2), (2, 1), (2, 2), (3, 1), (3, 2)] {
            let covered = id(Key::Cell(row, col));
            assert!(tree.nodes.iter().all(|(id, _)| *id != covered));
        }
        assert_eq!(
            node(&tree, Key::Row(2)).children(),
            [
                id(Key::RowHeader(2)),
                id(Key::Cell(2, 0)),
                id(Key::Cell(2, 3))
            ]
        );
        // Selecting any cell of it makes the merged cell active.
        assert_eq!(tree.active, Some(id(Key::Cell(1, 1))));
    }

    #[test]
    fn a_merged_cell_scrolled_partly_off_screen_stands_in_its_first_row_on_screen() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        assert_eq!(s.merge_cells(crate::state::MergeKind::Merge), Ok(0));
        // Rows 2 and 3 on screen only.
        let rows = [1, 2];
        let nodes = grid_nodes(
            &s,
            &rows,
            &[0, 1],
            (s.header_width(), s.header_height()),
            1.,
        );
        let tree = nodes.tree(id);
        assert!(
            node(&tree, Key::Row(1))
                .children()
                .contains(&id(Key::Cell(0, 0)))
        );
        let a1 = node(&tree, Key::Cell(0, 0));
        assert_eq!((a1.label(), a1.row_span()), (Some("A1"), Some(3)));
        assert!(
            !node(&tree, Key::Row(2))
                .children()
                .contains(&id(Key::Cell(0, 0)))
        );
    }

    #[test]
    fn the_active_cell_is_the_active_descendant_and_follows_the_selection() {
        let mut s = state();
        let (_, tree) = tree_of(&s, 3, 3);
        assert_eq!(tree.active, Some(id(Key::Cell(0, 0))));
        assert_eq!(node(&tree, Key::Cell(0, 0)).is_selected(), Some(true));
        s.select(at("C2"), false);
        let (_, tree) = tree_of(&s, 3, 3);
        assert_eq!(tree.active, Some(id(Key::Cell(1, 2))));
        assert_eq!(node(&tree, Key::Cell(0, 0)).is_selected(), Some(false));
        // Off screen, nothing is active.
        s.select(at("J20"), false);
        assert_eq!(tree_of(&s, 3, 3).1.active, None);
    }

    #[test]
    fn a_reader_may_focus_or_click_each_cell() {
        let (_, tree) = tree_of(&state(), 2, 2);
        assert_eq!(tree.cells.len(), 4);
        for (cell_id, _) in &tree.cells {
            let n = &tree.nodes.iter().find(|(id, _)| id == cell_id).unwrap().1;
            assert!(n.supports_action(Action::Focus));
            assert!(n.supports_action(Action::Click));
        }
    }

    #[test]
    fn the_formula_reads_in_the_formula_language_as_the_formula_bar_shows_it() {
        let mut s = state();
        s.set_formula_locale(FormulaLocale::DeDe);
        s.type_text("=SUMME(1,5;2)");
        assert!(s.commit());
        let (_, tree) = tree_of(&s, 2, 1);
        assert_eq!(
            node(&tree, Key::Cell(0, 0)).description(),
            Some("=SUMME(1,5;2)")
        );
        s.select(at("A1"), false);
        assert_eq!(
            node(&tree, Key::Cell(0, 0))
                .description()
                .map(str::to_owned),
            Some(s.formula_text().into_owned())
        );
        // Plain values have none.
        s.type_text("12");
        assert!(s.commit());
        assert_eq!(
            node(&tree_of(&s, 2, 1).1, Key::Cell(1, 0)).description(),
            None
        );
    }
}
