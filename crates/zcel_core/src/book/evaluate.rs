//! Evaluating a formula one step at a time, as Excel's Evaluate Formula
//! dialog shows it: the formula's text with the part worked out next
//! underlined; Evaluate puts that part's value in its place, Step In opens
//! the cell an underlined reference names, Step Out comes back with its
//! value.
//!
//! [`FormulaSteps`] holds the boxes the dialog shows, the formula's own and
//! one for every cell stepped into. It never changes the book: each step
//! reads values from it.
//!
//! The order is Excel's, read off its dialog for the formulas of
//! `tools/oracle/windows/make-evaluate.ps1`:
//!
//! - operands are worked out from left to right and an operator as soon as
//!   it has both, so `A1+A2*2` goes `5+A2*2`, `5+10*2`, `5+20`, `25`;
//! - a reference to one cell is replaced by the cell's value where a
//!   value is wanted (an operand, a condition, text for LEN), and left
//!   alone where the function takes cells (`SUM(A1,A2)` is one step);
//! - a range is never shown as its values, the function or operator
//!   that reads it is the step;
//! - IF works out its condition and then only the branch taken, IFS only
//!   as far as the first true condition, IFERROR its second argument
//!   only after an error, CHOOSE only the argument chosen; a skipped
//!   branch to the left of the one taken reads `#N/A` from then on;
//! - brackets round a value go as a step of their own, `(15)*2` then
//!   `15*2`;
//! - a name is replaced by its value, or by the cells it names where a
//!   function takes cells (`SUM(Total)` becomes `SUM($A$1:$A$2)`);
//!   Step In on a name shows its definition, with nothing to evaluate;
//! - a range an operator reads outside any function is shown as its
//!   values first, `{5;10}*2`, and
//!   the references already passed inside a function being worked on
//!   are shown absolute;
//! - the last step shows the result as the cell would, text without its
//!   quotes.
//!
//! LET and LAMBDA are worked out whole, in one step.

use std::ops::Range;

use super::Book;
use crate::formula::{self, Expr, UnaryOp};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId, column_name, format_general};

/// A stretch of the text being evaluated: as typed, or a value that has
/// taken the place of something worked out.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Typed(String),
    /// A value: the text that parses back to it exactly, and what the
    /// dialog shows for it (numbers to fifteen digits).
    Value {
        exact: String,
        shown: String,
    },
}

impl Piece {
    fn exact(&self) -> &str {
        match self {
            Self::Typed(s) | Self::Value { exact: s, .. } => s,
        }
    }

    fn shown(&self) -> &str {
        match self {
            Self::Typed(s) | Self::Value { shown: s, .. } => s,
        }
    }
}

/// One box of the dialog: a cell and its formula as far as it has been
/// worked out.
#[derive(Debug, Clone, PartialEq)]
struct Frame {
    /// The name whose definition the box shows, for a name stepped into.
    name: Option<String>,
    sheet: SheetId,
    at: CellRef,
    pieces: Vec<Piece>,
    /// Nothing is left to work out: the pieces are the result as shown.
    finished: bool,
}

/// What Evaluate does next in a box.
#[derive(Debug, Clone, PartialEq)]
enum Next {
    /// The cell a reference names gives its value.
    Cell {
        span: Range<usize>,
        sheet: SheetId,
        at: CellRef,
        others: Vec<(Range<usize>, Piece)>,
        /// The name that stands for the cell, when one does.
        name: Option<String>,
    },
    /// The part is worked out and replaced by its value; `others` are
    /// replaced with it (a skipped branch, references shown absolute).
    Part {
        span: Range<usize>,
        expr: Expr,
        root: bool,
        others: Vec<(Range<usize>, Piece)>,
        /// The name the part is, when it is one.
        name: Option<String>,
    },
    /// A name gives the cells it names (`name`), or a union its cells.
    Named {
        span: Range<usize>,
        text: String,
        name: Option<String>,
    },
    /// The brackets round a value go: the positions of the two.
    Brackets {
        open: usize,
        close: usize,
        span: Range<usize>,
    },
}

impl Next {
    fn span(&self) -> Range<usize> {
        match self {
            Self::Cell { span, .. }
            | Self::Part { span, .. }
            | Self::Named { span, .. }
            | Self::Brackets { span, .. } => span.clone(),
        }
    }
}

/// What a box of the dialog is for: a cell, or a name stepped into.
#[derive(Debug, Clone, PartialEq)]
pub enum StepPlace {
    Cell(SheetId, CellRef),
    /// A defined name: its box shows the definition, and has nothing to
    /// evaluate.
    Name(String),
}

/// A formula being evaluated step by step (see the module's head).
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaSteps {
    frames: Vec<Frame>,
}

impl Book {
    /// Starts evaluating the formula in a cell step by step. `None` for a
    /// cell without a formula.
    pub fn formula_steps(&self, sheet: SheetId, at: CellRef) -> Option<FormulaSteps> {
        if !self.is_formula(sheet, at) {
            return None;
        }
        Some(FormulaSteps {
            frames: vec![self.frame_for(sheet, at)],
        })
    }

    fn frame_for(&self, sheet: SheetId, at: CellRef) -> Frame {
        let input = self.input(sheet, at);
        let is_formula = self.is_formula(sheet, at);
        match input.as_deref().and_then(|i| i.strip_prefix('=')) {
            Some(src) if is_formula => Frame {
                name: None,
                sheet,
                at,
                pieces: vec![Piece::Typed(src.to_owned())],
                finished: false,
            },
            _ => Frame {
                name: None,
                sheet,
                at,
                // A constant as its cell shows it; nothing for an empty cell.
                pieces: vec![Piece::Typed(
                    self.get(sheet, at)
                        .map(|v| result_text(Some(v)))
                        .unwrap_or_default(),
                )],
                finished: true,
            },
        }
    }
}

impl FormulaSteps {
    /// Each box with the text it shows, the formula's own first and
    /// the one being worked on last.
    pub fn boxes(&self) -> Vec<(StepPlace, String)> {
        self.frames.iter().map(|f| (f.place(), f.shown())).collect()
    }

    /// What is being worked on: the last box.
    pub fn reference(&self) -> StepPlace {
        self.frame().place()
    }

    /// The text of the box being worked on.
    pub fn text(&self) -> String {
        self.frame().shown()
    }

    /// The part of [`FormulaSteps::text`] Evaluate works out next, which
    /// the dialog underlines, as a byte range; `None` when the box has
    /// its result.
    pub fn underlined(&self, book: &Book) -> Option<Range<usize>> {
        let frame = self.frame();
        let next = frame.next(book)?;
        Some(frame.shown_range(next.span()))
    }

    /// Whether Evaluate has something to do in the box being worked on.
    /// When the formula's own box has not, the dialog offers Restart.
    pub fn can_evaluate(&self) -> bool {
        !self.frame().finished
    }

    /// What Step In would open: the cell the underlined reference
    /// names, or the underlined name.
    pub fn can_step_in(&self, book: &Book) -> Option<StepPlace> {
        match self.frame().next(book)? {
            Next::Cell {
                name: Some(name), ..
            }
            | Next::Part {
                name: Some(name), ..
            }
            | Next::Named {
                name: Some(name), ..
            } => Some(StepPlace::Name(name)),
            Next::Cell { sheet, at, .. } => Some(StepPlace::Cell(sheet, at)),
            _ => None,
        }
    }

    /// Whether a cell has been stepped into, for Step Out to leave.
    pub fn can_step_out(&self) -> bool {
        self.frames.len() > 1
    }

    /// Works out the underlined part. Returns whether anything was left
    /// to work out.
    pub fn evaluate(&mut self, book: &Book) -> bool {
        let frame = self.frames.last_mut().expect("a box");
        let Some(next) = frame.next(book) else {
            return false;
        };
        frame.apply(book, next);
        true
    }

    /// Opens the cell the underlined reference names, or the
    /// underlined name's definition, in a box of its own. Returns
    /// whether there was one.
    pub fn step_in(&mut self, book: &Book) -> bool {
        let frame = match self.can_step_in(book) {
            Some(StepPlace::Cell(sheet, at)) => book.frame_for(sheet, at),
            Some(StepPlace::Name(name)) => {
                let own = self.frame();
                let definition = book
                    .name_formula(&name, Some(own.sheet))
                    .or_else(|| book.name_formula(&name, None))
                    .unwrap_or_default()
                    .to_owned();
                Frame {
                    name: Some(name),
                    sheet: own.sheet,
                    at: own.at,
                    pieces: vec![Piece::Typed(definition)],
                    finished: true,
                }
            }
            None => return false,
        };
        self.frames.push(frame);
        true
    }

    /// Closes the box of the cell stepped into; its value takes the
    /// place of the reference in the box before. Returns whether a cell
    /// had been stepped into.
    pub fn step_out(&mut self, book: &Book) -> bool {
        if self.frames.len() < 2 {
            return false;
        }
        self.frames.pop();
        self.evaluate(book);
        true
    }

    /// Starts over from the formula as typed.
    pub fn restart(&mut self, book: &Book) {
        let first = &self.frames[0];
        self.frames = vec![book.frame_for(first.sheet, first.at)];
    }

    fn frame(&self) -> &Frame {
        self.frames.last().expect("a box")
    }
}

/// A node of the parsed text, with what the walk needs to know of it.
struct Node<'e> {
    expr: &'e Expr,
    span: Range<usize>,
    parent: Option<usize>,
    /// Which child of its parent it is.
    position: usize,
}

fn walk<'e>(
    expr: &'e Expr,
    parent: Option<usize>,
    position: usize,
    spans: &[Range<usize>],
    out: &mut Vec<Node<'e>>,
    children: &mut Vec<(usize, usize)>,
) -> Option<usize> {
    // Children first, as `parse_spanned` lists spans; their parent is
    // filled in once its own index is known.
    let before = children.len();
    let mut child = |e: &'e Expr, k: usize, out: &mut Vec<Node<'e>>| -> Option<()> {
        let i = walk(e, None, k, spans, out, children)?;
        children.push((i, k));
        Some(())
    };
    match expr {
        Expr::Unary(_, e) => child(e, 0, out)?,
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            child(l, 0, out)?;
            child(r, 1, out)?;
        }
        Expr::Call(_, args) | Expr::Union(args) => {
            for (k, a) in args.iter().enumerate() {
                child(a, k, out)?;
            }
        }
        Expr::Apply(callee, args) => {
            child(callee, 0, out)?;
            for (k, a) in args.iter().enumerate() {
                child(a, k + 1, out)?;
            }
        }
        Expr::Array(rows) => {
            for (k, e) in rows.iter().flatten().enumerate() {
                child(e, k, out)?;
            }
        }
        _ => {}
    }
    let index = out.len();
    let span = spans.get(index)?.clone();
    for (i, _) in children.drain(before..) {
        out[i].parent = Some(index);
    }
    out.push(Node {
        expr,
        span,
        parent,
        position,
    });
    Some(index)
}

/// Functions whose arguments take cells as they are, so that a reference
/// written there is not replaced by its value: all their arguments, or
/// those the test names.
fn takes_cells(function: &str, position: usize) -> bool {
    match function {
        "SUM" | "SUMSQ" | "PRODUCT" | "AVERAGE" | "AVERAGEA" | "COUNT" | "COUNTA"
        | "COUNTBLANK" | "MAX" | "MAXA" | "MIN" | "MINA" | "MEDIAN" | "AND" | "OR" | "XOR"
        | "CONCAT" | "SUMPRODUCT" | "ROWS" | "COLUMNS" | "ROW" | "COLUMN" | "AREAS" | "SUMIFS"
        | "COUNTIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "FILTER" | "SORT" | "SORTBY"
        | "UNIQUE" | "TRANSPOSE" | "MMULT" | "TAKE" | "DROP" | "VSTACK" | "HSTACK" | "TOCOL"
        | "TOROW" | "IRR" | "ISREF" | "ISFORMULA" | "FORMULATEXT" | "SHEET" | "IFERROR"
        | "IFNA" | "STDEV" | "STDEV.S" | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P"
        | "VARP" | "MODE" | "MODE.SNGL" => true,
        "INDEX" | "OFFSET" | "LARGE" | "SMALL" | "COUNTIF" | "PERCENTILE" | "QUARTILE" => {
            position == 0
        }
        "SUMIF" | "AVERAGEIF" => position != 1,
        "MATCH" | "XMATCH" | "VLOOKUP" | "HLOOKUP" | "RANK" | "RANK.EQ" | "CELL" => position == 1,
        "LOOKUP" | "XLOOKUP" | "IF" => position >= 1,
        "CHOOSE" | "SUBTOTAL" | "NPV" | "TEXTJOIN" => position >= 1,
        "AGGREGATE" => position >= 2,
        "IFS" => position % 2 == 1,
        _ => false,
    }
}

/// Whether text is a value that counts as true, as false, or neither.
fn truth(text: &str) -> Option<bool> {
    match text.trim() {
        t if t.eq_ignore_ascii_case("TRUE") => Some(true),
        t if t.eq_ignore_ascii_case("FALSE") => Some(false),
        t => t.parse::<f64>().ok().map(|n| n != 0.),
    }
}

impl Frame {
    fn place(&self) -> StepPlace {
        match &self.name {
            Some(name) => StepPlace::Name(name.clone()),
            None => StepPlace::Cell(self.sheet, self.at),
        }
    }

    fn exact(&self) -> String {
        self.pieces.iter().map(Piece::exact).collect()
    }

    fn shown(&self) -> String {
        self.pieces.iter().map(Piece::shown).collect()
    }

    /// The ranges of the exact text that values stand in.
    fn value_ranges(&self) -> Vec<Range<usize>> {
        let mut at = 0;
        let mut out = Vec::new();
        for piece in &self.pieces {
            let end = at + piece.exact().len();
            if matches!(piece, Piece::Value { .. }) {
                out.push(at..end);
            }
            at = end;
        }
        out
    }

    /// A range of the exact text as a range of the shown text.
    fn shown_range(&self, range: Range<usize>) -> Range<usize> {
        let point = |offset: usize| {
            let (mut exact, mut shown) = (0, 0);
            for piece in &self.pieces {
                let len = piece.exact().len();
                if offset < exact + len {
                    return match piece {
                        Piece::Typed(_) => shown + (offset - exact),
                        Piece::Value { .. } => shown,
                    };
                }
                exact += len;
                shown += piece.shown().len();
            }
            shown
        };
        let end = if range.end > range.start {
            // The end of the piece the last character is in.
            let last = range.end - 1;
            let (mut exact, mut shown) = (0, 0);
            let mut found = None;
            for piece in &self.pieces {
                let len = piece.exact().len();
                if last < exact + len {
                    found = Some(match piece {
                        Piece::Typed(_) => shown + (last - exact) + 1,
                        Piece::Value { shown: s, .. } => shown + s.len(),
                    });
                    break;
                }
                exact += len;
                shown += piece.shown().len();
            }
            found.unwrap_or(shown)
        } else {
            point(range.end)
        };
        point(range.start)..end
    }

    /// Replaces a range of the exact text by a piece (or by nothing).
    fn replace(&mut self, range: Range<usize>, with: Option<Piece>) {
        let mut out = Vec::with_capacity(self.pieces.len() + 2);
        let mut at = 0;
        let mut placed = false;
        for piece in std::mem::take(&mut self.pieces) {
            let len = piece.exact().len();
            let (start, end) = (at, at + len);
            at = end;
            if end <= range.start || start >= range.end {
                if start >= range.end && !placed {
                    out.extend(with.clone());
                    placed = true;
                }
                out.push(piece);
                continue;
            }
            // The piece overlaps the range: what of it lies outside stays.
            let part = |text: &str| match &piece {
                Piece::Typed(_) => Piece::Typed(text.to_owned()),
                Piece::Value { .. } => Piece::Value {
                    exact: text.to_owned(),
                    shown: text.to_owned(),
                },
            };
            if piece.exact() == piece.shown() {
                let text = piece.exact();
                if start < range.start {
                    out.push(part(&text[..range.start - start]));
                }
                if !placed {
                    out.extend(with.clone());
                    placed = true;
                }
                if end > range.end {
                    out.push(part(&text[range.end - start..]));
                }
            } else if !placed {
                out.extend(with.clone());
                placed = true;
            }
        }
        if !placed {
            out.extend(with);
        }
        self.pieces = out;
    }

    /// What Evaluate does next, or `None` when the box has its result.
    fn next(&self, book: &Book) -> Option<Next> {
        if self.finished {
            return None;
        }
        let text = self.exact();
        let whole = || Next::Part {
            span: 0..text.len(),
            expr: Expr::Error(CellError::Value),
            root: true,
            others: Vec::new(),
            name: None,
        };
        let lookup = |name: &str| book.worksheet_by_name(name);
        let Ok((expr, spans)) = formula::parse_spanned(&text, &lookup) else {
            return Some(whole());
        };
        let mut nodes = Vec::new();
        let root = walk(&expr, None, 0, &spans, &mut nodes, &mut Vec::new());
        if root.is_none() || nodes.len() != spans.len() {
            return Some(Next::Part {
                span: 0..text.len(),
                expr,
                root: true,
                others: Vec::new(),
                name: None,
            });
        }
        let root = nodes.len() - 1;
        let values = self.value_ranges();
        let is_value = |span: &Range<usize>| {
            values
                .iter()
                .any(|v| v.start <= span.start && span.end <= v.end)
        };
        // What has a value already: a value put in, or a constant typed.
        let mut settled = vec![false; nodes.len()];
        for i in 0..nodes.len() {
            let node = &nodes[i];
            settled[i] = is_value(&node.span)
                || match node.expr {
                    Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) => true,
                    Expr::Array(_) | Expr::Empty | Expr::Optional(_) => true,
                    // A sign on a value goes with what uses the value.
                    Expr::Unary(UnaryOp::Neg | UnaryOp::Plus, _) if i != root => {
                        i.checked_sub(1).is_some_and(|child| settled[child])
                    }
                    _ => false,
                };
        }
        let function = |i: usize| match nodes[i].expr {
            Expr::Call(name, _) => Some(name.as_str().to_ascii_uppercase()),
            _ => None,
        };
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                children[parent].push(i);
            }
        }
        for kids in &mut children {
            kids.sort_by_key(|i| nodes[*i].position);
        }
        let children_of = |parent: usize| -> &[usize] { &children[parent] };
        let node_text = |i: usize| &text[nodes[i].span.clone()];
        // Whether a function leaves this argument alone for now.
        let skipped = |child: usize| -> bool {
            let Some(parent) = nodes[child].parent else {
                return false;
            };
            let Some(name) = function(parent) else {
                return false;
            };
            let kids = children_of(parent);
            let k = nodes[child].position;
            let value_of = |position: usize| {
                kids.iter()
                    .find(|i| nodes[**i].position == position)
                    .filter(|i| settled[**i])
                    .map(|i| node_text(*i))
            };
            match name.as_str() {
                "IF" if k >= 1 => match value_of(0).map(truth) {
                    Some(Some(true)) => k != 1,
                    Some(Some(false)) => k != 2,
                    _ => true,
                },
                "IFS" => {
                    let first_true = (0..kids.len())
                        .step_by(2)
                        .find(|c| value_of(*c).and_then(truth) != Some(false));
                    match first_true {
                        Some(c) if k % 2 == 0 => k > c,
                        Some(c) => k != c + 1 || value_of(c).and_then(truth) != Some(true),
                        None => true,
                    }
                }
                "IFERROR" | "IFNA" if k == 1 => {
                    !value_of(0).is_some_and(|v| CellError::parse(v.trim()).is_some())
                }
                "CHOOSE" if k >= 1 => value_of(0)
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .is_none_or(|n| n.trunc() != k as f64),
                _ => false,
            }
        };
        // Skipped by any function above it, or inside a LET or LAMBDA,
        // which are worked out whole.
        let left_out = |i: usize| -> bool {
            let mut at = i;
            loop {
                if skipped(at) {
                    return true;
                }
                let Some(parent) = nodes[at].parent else {
                    return false;
                };
                let whole = matches!(nodes[parent].expr, Expr::Apply(..))
                    || function(parent).is_some_and(|f| f == "LET" || f == "LAMBDA");
                if whole {
                    return true;
                }
                at = parent;
            }
        };
        // Whether the node is where cells are taken as they are.
        let among_cells = |i: usize| -> bool {
            match nodes[i].parent {
                None => false,
                Some(parent) => match nodes[parent].expr {
                    Expr::Call(..) => {
                        function(parent).is_some_and(|f| takes_cells(&f, nodes[i].position))
                    }
                    Expr::Union(_) | Expr::Intersect(..) | Expr::RangeOf(..) | Expr::Array(_) => {
                        true
                    }
                    _ => false,
                },
            }
        };
        for i in 0..nodes.len() {
            let node = &nodes[i];
            // An array is a value whole, however many elements it has.
            if node
                .parent
                .is_some_and(|p| matches!(nodes[p].expr, Expr::Array(_)))
                || left_out(i)
            {
                continue;
            }
            let span = self.with_space_before(&text, node.span.clone());
            if settled[i] {
                let own = &text[node.span.clone()];
                if matches!(node.expr, Expr::Union(_)) && own.starts_with('(') && own.ends_with(')')
                {
                    let (open, close) = (node.span.start, node.span.end - 1);
                    return Some(Next::Brackets {
                        open,
                        close,
                        span: open..close + 1,
                    });
                }
                if let Some((open, close)) = self.brackets(&text, &nodes, i) {
                    if text[..open].trim().is_empty() && text[close + 1..].trim().is_empty() {
                        // Round the whole formula: its value is next.
                        break;
                    }
                    return Some(Next::Brackets {
                        open,
                        close,
                        span: open..close + 1,
                    });
                }
                continue;
            }
            let single = |range: &CellRange| range.start == range.end;
            let others = || self.passed(&text, &nodes, i, &settled, &function, &children_of);
            // A range an operator reads outside any function is shown
            // as its values first.
            let operand = |i: usize| {
                let mut at = i;
                let mut first = true;
                while let Some(parent) = nodes[at].parent {
                    match nodes[parent].expr {
                        Expr::Unary(..) | Expr::Binary(..) => {}
                        _ if first => return false,
                        Expr::Call(..) | Expr::Apply(..) => return false,
                        _ => {}
                    }
                    first = false;
                    at = parent;
                }
                !first
            };
            match node.expr {
                Expr::Ref(at) if i == root || !among_cells(i) => {
                    return Some(Next::Cell {
                        span,
                        sheet: self.sheet,
                        at: *at,
                        others: others(),
                        name: None,
                    });
                }
                Expr::SheetRef(sheet, range) if single(range) && (i == root || !among_cells(i)) => {
                    return Some(Next::Cell {
                        span,
                        sheet: *sheet,
                        at: range.start,
                        others: others(),
                        name: None,
                    });
                }
                Expr::Name(_) | Expr::SheetName(..) => {
                    let (on, name): (SheetId, &str) = match node.expr {
                        Expr::SheetName(sheet, name) => (*sheet, name),
                        Expr::Name(name) => (self.sheet, name),
                        _ => unreachable!("matched above"),
                    };
                    let named = Some(name.to_owned());
                    match book.name_target(on, name) {
                        Some((sheet, range)) if single(&range) && !among_cells(i) => {
                            return Some(Next::Cell {
                                span,
                                sheet,
                                at: range.start,
                                others: others(),
                                name: named,
                            });
                        }
                        Some((sheet, range)) if i != root && among_cells(i) => {
                            let mut shown = absolute(range);
                            if sheet != self.sheet {
                                shown = format!(
                                    "{}!{shown}",
                                    formula::quote_sheet_name(book.sheet_name(sheet))
                                );
                            }
                            return Some(Next::Named {
                                span,
                                text: shown,
                                name: named,
                            });
                        }
                        _ => {
                            return Some(Next::Part {
                                span,
                                expr: node.expr.clone(),
                                root: i == root,
                                others: Vec::new(),
                                name: named,
                            });
                        }
                    }
                }
                Expr::Unary(..) | Expr::Binary(..) | Expr::Call(..) | Expr::Apply(..) => {
                    return Some(Next::Part {
                        span,
                        expr: node.expr.clone(),
                        root: i == root,
                        others: others(),
                        name: None,
                    });
                }
                Expr::Range(range) if !single(range) && operand(i) => {
                    return Some(Next::Part {
                        span,
                        expr: node.expr.clone(),
                        root: false,
                        others: Vec::new(),
                        name: None,
                    });
                }
                Expr::Union(_) if i != root => {
                    // Its cells, shown absolute, in the brackets it has.
                    let shown = union_text(node.expr)?;
                    return Some(Next::Named {
                        span,
                        text: shown,
                        name: None,
                    });
                }
                // References and the rest are read by what holds them;
                // alone, they are the formula.
                _ if i == root => {
                    return Some(Next::Part {
                        span,
                        expr: node.expr.clone(),
                        root: true,
                        others: Vec::new(),
                        name: None,
                    });
                }
                _ => {}
            }
        }
        // Nothing left but a value.
        Some(Next::Part {
            span: 0..text.len(),
            expr,
            root: true,
            others: Vec::new(),
            name: None,
        })
    }

    /// The span with the spaces before it, which go with what is replaced.
    fn with_space_before(&self, text: &str, span: Range<usize>) -> Range<usize> {
        let before = &text[..span.start];
        before.trim_end_matches(' ').len()..span.end
    }

    /// The brackets round a value, when they group it: not the brackets
    /// of a function's arguments.
    fn brackets(&self, text: &str, nodes: &[Node<'_>], i: usize) -> Option<(usize, usize)> {
        let span = &nodes[i].span;
        let open = text[..span.start]
            .trim_end_matches(' ')
            .len()
            .checked_sub(1)?;
        let after = &text[span.end..];
        let close = span.end + (after.len() - after.trim_start_matches(' ').len());
        if text.as_bytes().get(open) != Some(&b'(') || text.as_bytes().get(close) != Some(&b')') {
            return None;
        }
        if let Some(parent) = nodes[i].parent
            && matches!(nodes[parent].expr, Expr::Call(..) | Expr::Apply(..))
        {
            let call = &nodes[parent].span;
            let own_open = text[call.clone()].find('(').map(|p| call.start + p);
            if own_open == Some(open) || close + 1 == call.end {
                return None;
            }
        }
        Some((open, close))
    }

    /// What changes beside the part worked out: a branch IF skipped to
    /// the left of the one taken reads `#N/A`, and references already
    /// passed in the functions the part is inside are shown absolute.
    fn passed<'e>(
        &self,
        text: &str,
        nodes: &[Node<'_>],
        part: usize,
        settled: &[bool],
        function: &dyn Fn(usize) -> Option<String>,
        children_of: &dyn Fn(usize) -> &'e [usize],
    ) -> Vec<(Range<usize>, Piece)> {
        let mut others = Vec::new();
        let mut at = part;
        while let Some(parent) = nodes[at].parent {
            if let Some(name) = function(parent) {
                let position = nodes[at].position;
                for &sibling in children_of(parent) {
                    let k = nodes[sibling].position;
                    if k >= position {
                        continue;
                    }
                    let span = nodes[sibling].span.clone();
                    if name == "IF" && k == 1 && position == 2 {
                        if &text[span.clone()] != "#N/A" {
                            others.push((span, value_piece(&CellValue::Error(CellError::NA))));
                        }
                        continue;
                    }
                    if settled[sibling] {
                        continue;
                    }
                    let shown = match nodes[sibling].expr {
                        Expr::Ref(at) => Some(absolute(CellRange::single(*at))),
                        Expr::Range(range) => Some(absolute(*range)),
                        _ => None,
                    };
                    if let Some(shown) = shown
                        && shown != text[span.clone()]
                    {
                        others.push((span, Piece::Typed(shown)));
                    }
                }
            }
            at = parent;
        }
        others
    }

    fn apply(&mut self, book: &Book, next: Next) {
        match next {
            Next::Cell {
                span,
                sheet,
                at,
                mut others,
                ..
            } => {
                let value = book.get(sheet, at).cloned();
                if span == (0..self.exact().len()) {
                    self.finish(value.as_ref());
                } else {
                    others.push((span, value_piece(&value.unwrap_or(CellValue::Number(0.)))));
                    self.replace_all(others);
                }
            }
            Next::Named { span, text, .. } => self.replace(
                span,
                Some(Piece::Value {
                    exact: text.clone(),
                    shown: text,
                }),
            ),
            Next::Brackets { open, close, .. } => {
                self.replace(close..close + 1, None);
                self.replace(open..open + 1, None);
            }
            Next::Part {
                span,
                expr,
                root,
                mut others,
                ..
            } => {
                if root {
                    // The formula's value is the cell's, however far the
                    // steps had come.
                    let value = book.get(self.sheet, self.at).cloned();
                    self.finish(value.as_ref());
                    return;
                }
                let result = formula::evaluate_cell(&expr, book, self.sheet, self.at);
                let piece = match result.spill {
                    Some(spill) if spill.values.len() > 1 => array_piece(&spill),
                    _ => value_piece(&result.value),
                };
                others.push((span, piece));
                self.replace_all(others);
            }
        }
    }

    /// Replaces several ranges of the exact text at once.
    fn replace_all(&mut self, mut ranges: Vec<(Range<usize>, Piece)>) {
        // From the right, so that earlier ranges stay where they are.
        ranges.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, piece) in ranges {
            self.replace(range, Some(piece));
        }
    }

    fn finish(&mut self, value: Option<&CellValue>) {
        self.pieces = vec![Piece::Typed(result_text(value))];
        self.finished = true;
    }
}

/// A union of plain references with each shown absolute, `($A$1,$B$2)`.
fn union_text(expr: &Expr) -> Option<String> {
    let Expr::Union(parts) = expr else {
        return None;
    };
    let parts: Option<Vec<String>> = parts
        .iter()
        .map(|part| match part {
            Expr::Ref(at) => Some(absolute(CellRange::single(*at))),
            Expr::Range(range) => Some(absolute(*range)),
            _ => None,
        })
        .collect();
    Some(format!("({})", parts?.join(",")))
}

/// `$A$1` or `$A$1:$B$2`.
fn absolute(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    if range.start == range.end {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    }
}

/// A value as it stands in for what gave it: text in quotes, numbers to
/// fifteen digits (and exactly, underneath).
fn value_piece(value: &CellValue) -> Piece {
    match value {
        CellValue::Number(n) => Piece::Value {
            exact: format!("{n}"),
            shown: format_general(*n),
        },
        CellValue::Text(t) => {
            let quoted = format!("\"{}\"", t.replace('"', "\"\""));
            Piece::Value {
                exact: quoted.clone(),
                shown: quoted,
            }
        }
        other => {
            let text = other.to_string();
            Piece::Value {
                exact: text.clone(),
                shown: text,
            }
        }
    }
}

/// An array as a constant, `{1,2;3,4}`.
fn array_piece(spill: &formula::Spilled) -> Piece {
    let cols = spill.cols.max(1) as usize;
    let (mut exact, mut shown) = (String::from("{"), String::from("{"));
    for (i, value) in spill.values.iter().enumerate() {
        if i > 0 {
            let separator = if i % cols == 0 { ';' } else { ',' };
            exact.push(separator);
            shown.push(separator);
        }
        let piece = value_piece(value);
        exact.push_str(piece.exact());
        shown.push_str(piece.shown());
    }
    exact.push('}');
    shown.push('}');
    Piece::Value { exact, shown }
}

/// A result as the last step shows it: as a cell of the default width
/// would, text without quotes and numbers to ten digits.
fn result_text(value: Option<&CellValue>) -> String {
    match value {
        None => "0".to_owned(),
        Some(CellValue::Number(n)) => {
            let full = format_general(*n);
            let digits = full.trim_start_matches('-');
            if digits.len() <= 11 || digits.contains('E') || !digits.contains('.') {
                return full;
            }
            let whole = digits.find('.').unwrap_or(digits.len());
            let decimals = 10usize.saturating_sub(whole);
            let rounded = format!("{n:.decimals$}");
            if !rounded.contains('.') {
                return rounded;
            }
            let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
            trimmed.to_owned()
        }
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::StepPlace;
    use crate::{Book, CellRef};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn book() -> Book {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("A1", "5"),
            ("A2", "10"),
            ("B1", "=A1*2"),
            ("C1", "=IF(A1>3,B1+1,A2) & \"!\""),
            ("C2", "=(A1+A2)*2"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book
    }

    #[test]
    fn the_underlined_part_is_what_the_next_step_replaces() {
        let book = book();
        let s = book.first_sheet();
        let mut steps = book.formula_steps(s, at("C2")).unwrap();
        let mut seen = Vec::new();
        loop {
            let text = steps.text();
            let part = steps.underlined(&book).map(|r| text[r].to_owned());
            seen.push((text, part));
            if !steps.evaluate(&book) {
                break;
            }
        }
        let expected = [
            ("(A1+A2)*2", Some("A1")),
            ("(5+A2)*2", Some("A2")),
            ("(5+10)*2", Some("5+10")),
            ("(15)*2", Some("(15)")),
            ("15*2", Some("15*2")),
            ("30", None),
        ];
        let seen: Vec<(&str, Option<&str>)> = seen
            .iter()
            .map(|(t, p)| (t.as_str(), p.as_deref()))
            .collect();
        assert_eq!(seen, expected);
        assert!(!steps.can_evaluate());
        steps.restart(&book);
        assert_eq!(steps.text(), "(A1+A2)*2");
        assert!(book.formula_steps(s, at("A1")).is_none());
    }

    #[test]
    fn stepping_in_and_out_of_a_cell() {
        let book = book();
        let s = book.first_sheet();
        let mut steps = book.formula_steps(s, at("C1")).unwrap();
        assert_eq!(steps.can_step_in(&book), Some(StepPlace::Cell(s, at("A1"))));
        assert!(steps.evaluate(&book));
        assert!(steps.evaluate(&book));
        assert_eq!(steps.text(), "IF(TRUE,B1+1,A2) & \"!\"");
        assert!(!steps.can_step_out());
        assert!(steps.step_in(&book));
        assert_eq!(steps.reference(), StepPlace::Cell(s, at("B1")));
        assert_eq!(steps.text(), "A1*2");
        assert_eq!(steps.boxes().len(), 2);
        assert!(steps.evaluate(&book));
        assert_eq!(steps.text(), "5*2");
        assert!(steps.step_out(&book));
        assert_eq!(steps.text(), "IF(TRUE,10+1,A2) & \"!\"");
        assert!(steps.evaluate(&book));
        assert!(steps.evaluate(&book));
        assert_eq!(steps.text(), "11 & \"!\"");
        assert!(steps.evaluate(&book));
        assert_eq!(steps.text(), "11!");
        assert!(!steps.evaluate(&book));
    }

    #[test]
    fn a_long_result_keeps_its_zeros() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (input, shown) in [
            ("=12345678900.4+0", "12345678900"),
            ("=1234567890.4+0", "1234567890"),
            ("=1/3", "0.333333333"),
        ] {
            book.set_input(s, at("A1"), input).unwrap();
            let mut steps = book.formula_steps(s, at("A1")).unwrap();
            while steps.evaluate(&book) {}
            assert_eq!(steps.text(), shown, "{input}");
        }
    }

    /// The value of a name is kept while one formula is worked out, and
    /// no longer than that.
    #[test]
    fn a_name_is_worked_out_anew_after_each_change() {
        let mut book = book();
        let s = book.first_sheet();
        let check = |book: &Book, cell: &str, want: &str| {
            assert_eq!(book.display(s, at(cell)).as_deref(), Some(want));
            let mut steps = book.formula_steps(s, at(cell)).unwrap();
            while steps.evaluate(book) {}
            assert_eq!(steps.text(), want);
        };
        book.define_name("one", None, "Sheet1!$A$1").unwrap();
        book.define_name("two", None, "one+one").unwrap();
        book.set_input(s, at("D2"), "=two+one+two").unwrap();
        check(&book, "D2", "25");
        book.set_input(s, at("A1"), "6").unwrap();
        check(&book, "D2", "30");
        book.define_name("one", None, "Sheet1!$A$2").unwrap();
        check(&book, "D2", "50");
        let row = crate::LineEdit::insert(crate::Axis::Rows, 1, 1);
        book.edit_lines(s, row).unwrap();
        check(&book, "D3", "50");
        book.set_input(s, at("A3"), "1").unwrap();
        check(&book, "D3", "5");
        book.remove_name("one", None);
        check(&book, "D3", "#NAME?");
    }

    /// Formulas thrown together from pieces, right and wrong: every one
    /// ends, and what is underlined is always a part of the text.
    #[test]
    fn any_formula_comes_to_an_end() {
        const PIECES: &[&str] = &[
            "A1",
            "A2",
            "B1",
            "A1:A2",
            "Sheet1!A1",
            "Z9",
            "A1#",
            "Name",
            "Loop",
            "é",
            "\"aé\"\"b\"",
            "1",
            "2.5",
            "1E+300",
            "TRUE",
            "#N/A",
            "{1,2;3,4}",
            "{\"x\",#REF!}",
            "+",
            "-",
            "*",
            "/",
            "^",
            "&",
            "=",
            "<>",
            "%",
            " ",
            ",",
            "(",
            ")",
            "SUM(",
            "IF(",
            "IFS(",
            "IFERROR(",
            "CHOOSE(",
            "INDEX(",
            "LET(x,",
            "LAMBDA(x,",
            "OFFSET(",
            "SEQUENCE(",
            "NOPE(",
            "A1:A2*2",
            "(A1,A2)",
            "@A1:A2",
        ];
        let mut book = book();
        let s = book.first_sheet();
        book.define_name("Name", None, "Sheet1!$A$1:$A$2").unwrap();
        book.define_name("Loop", None, "Loop+1").unwrap();
        book.set_input(s, at("A2"), "'é\"x").unwrap();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut stepped = 0;
        for _ in 0..20_000 {
            let mut text = String::from("=");
            let mut open = 0;
            for _ in 0..1 + random(9) {
                let piece = PIECES[random(PIECES.len())];
                open += piece.matches('(').count() as i32 - piece.matches(')').count() as i32;
                text.push_str(piece);
            }
            for _ in 0..open {
                text.push(')');
            }
            if book.set_input(s, at("D1"), &text).is_err() {
                continue;
            }
            let Some(mut steps) = book.formula_steps(s, at("D1")) else {
                continue;
            };
            stepped += 1;
            for n in 0.. {
                assert!(n < 200, "{text} never ends: {}", steps.text());
                if let Some(part) = steps.underlined(&book) {
                    assert!(steps.text().get(part).is_some(), "{text}");
                }
                if random(4) == 0 && steps.boxes().len() < 4 {
                    steps.step_in(&book);
                }
                if !steps.evaluate(&book) && !steps.step_out(&book) {
                    break;
                }
            }
        }
        assert!(stepped > 1000, "{stepped}");
    }

    /// An array of many elements is one value to walk past, not one each.
    #[test]
    fn a_long_array_is_stepped_past_quickly() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "=SUM(IF(1,SEQUENCE(30000)*2))")
            .unwrap();
        let mut steps = book.formula_steps(s, at("A1")).unwrap();
        let started = std::time::Instant::now();
        while steps.evaluate(&book) {}
        assert_eq!(steps.text(), "900030000");
        assert!(started.elapsed().as_secs() < 120);
    }
}
