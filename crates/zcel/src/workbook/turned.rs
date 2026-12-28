//! Turned and stacked text on the grid. The text system sets text level
//! only, so letters that stand at an angle are drawn from their outlines,
//! each kept as a small picture by its font, size and angle: a sheet full
//! of turned headings costs little more to draw than a level one. Chart
//! axes and the print preview draw their turned text the same way.
//!
//! Where the lines go is [`zcel_core::turned`]'s to say. A cell of turned
//! text runs on over its neighbours as far as its row allows, whatever is
//! in them, and when it has a border its fill and borders lean with the
//! text, as in Excel.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, Hsla, Pixels, Point, SharedString, Window, fill, point, px, size,
};
use zcel_core::shape::mark::Segment;
use zcel_core::turned::{TurnedCell, across, lean_offset, stack_columns};
use zcel_core::{
    Border, CellRef, CellStyle, CellValue, HAlign, RichText, Rotation, Side, VAlign, format_general,
};

use super::merges::{beside, opposite};
use super::rich::{self, Measure, Piece};
use super::{Workbook, border_lines, colors, styling};
use crate::state::metrics;

/// How many columns out of sight beside those on screen are looked at for
/// turned text that reaches in.
const COLUMNS_BESIDE: usize = 40;

/// Letters kept as pictures; past this many they are drawn anew.
const MOST_LETTERS: usize = 20_000;

/// The largest picture of a letter, in the screen's pixels: a larger one
/// is drawn from its outline each time, or a few headings of 400 points
/// would fill the graphics card's memory.
const LARGEST_PICTURE: f32 = 512.;

/// Texts kept laid out; past this many those not drawn of late are let go.
const MOST_TEXTS: usize = 8_000;

/// Text of a cell set at an angle, placed from the cell's corner.
pub(super) struct TurnedText {
    laid: Rc<Laid>,
    /// The colour of pieces without their own.
    color: Option<Hsla>,
}

/// The lines of turned text, which stay while the cell shows the same in
/// the same place: a frame that only scrolls lays nothing out again.
struct Laid {
    lines: Vec<Setting>,
    /// Anticlockwise; 0 for stacked letters.
    degrees: i16,
    /// How far across it reaches from the cell's left edge.
    reach: (f32, f32),
    /// The height of the cell, and that of the highest line.
    height: f32,
    largest: f32,
    /// Its letters and the lines under them, once it has been painted.
    marks: OnceCell<Vec<Mark>>,
}

/// All that decides how a cell's turned text is laid out.
#[derive(PartialEq, Eq, Hash)]
struct LaidKey {
    text: String,
    /// Its runs, when it has any.
    runs: Option<String>,
    style: CellStyle,
    turn: Rotation,
    align: HAlign,
    wraps: bool,
    leans: bool,
    /// The cell's size, the zoom and the screen's scale.
    sizes: [u32; 4],
    font: (zcel_core::FontFamily, u32),
}

/// Texts laid out: those asked for of late, and those before them.
#[derive(Default)]
struct Texts {
    late: HashMap<LaidKey, Rc<Laid>>,
    before: HashMap<LaidKey, Rc<Laid>>,
}

impl Texts {
    fn get(&mut self, key: LaidKey, lay_out: impl FnOnce(&LaidKey) -> Laid) -> Rc<Laid> {
        if let Some(laid) = self.late.get(&key) {
            return laid.clone();
        }
        let laid = self.before.remove(&key);
        let laid = laid.unwrap_or_else(|| Rc::new(lay_out(&key)));
        if self.late.len() >= MOST_TEXTS {
            self.before = std::mem::take(&mut self.late);
        }
        self.late.insert(key, laid.clone());
        laid
    }
}

/// A line of text by its top left corner before it is turned.
struct Setting {
    pieces: Vec<Piece>,
    at: (f32, f32),
    height: f32,
    /// How much smaller than their style its pieces are drawn.
    shrunk: f32,
}

/// A cell of turned text on the grid.
pub(super) struct TurnedOnGrid {
    /// The cell's corner from the cell area's.
    corner: (f32, f32),
    /// What it may draw over: from, to across, and from, to down.
    clip: [f32; 4],
    text: Option<TurnedText>,
    borders: Vec<Edge>,
}

/// How the ground of a cell leans: the tops of its left and right edge
/// lie that far to the right of their feet, and it is cut off outside
/// `clip`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Lean {
    pub left: f32,
    pub right: f32,
    /// The same for its fill, which stays upright beside a leaning cell
    /// that has none.
    pub fill: (f32, f32),
    pub clip: (f32, f32),
}

/// What the grid draws of the turned text of a row.
#[derive(Default)]
pub(super) struct TurnedRow {
    pub cells: Vec<TurnedOnGrid>,
    /// The columns on screen whose cells have an edge that leans.
    pub leans: HashMap<u32, Lean>,
    /// Those out of sight, with where their left edge would be.
    pub leans_in: Vec<(u32, f32, Lean)>,
    /// The stretches where the lines between cells are hidden, gridlines
    /// and upright borders alike, their ends included.
    pub hides: Vec<(f32, f32)>,
}

impl TurnedRow {
    /// Whether an upright line at `x` is hidden under turned text.
    pub(super) fn hides(&self, x: f32) -> bool {
        self.hides
            .iter()
            .any(|(from, to)| (*from..=*to).contains(&x))
    }
}

/// Measures text as the screen draws it: lines are as high as Excel's on
/// a screen of this scale, not as a whole row's.
struct Screen<'a>(&'a Window);

impl Measure for Screen<'_> {
    fn width(&mut self, text: &str, style: &CellStyle) -> f32 {
        styling::styled_text_width(self.0, text, style)
    }

    fn line(&self, style: &CellStyle) -> f32 {
        let scale = self.0.scale_factor();
        styling::device_line(style, scale) / scale * styling::zoom()
    }
}

/// The height in points of the row Excel gives a cell of turned text,
/// `col` pixels wide on the grid.
pub(super) fn fitted_points(
    window: &Window,
    text: &str,
    runs: Option<&RichText>,
    style: &CellStyle,
    col: f32,
) -> f32 {
    let scale = window.scale_factor();
    let whole = whole_text(text, runs, style);
    let digit = styling::device_digit(style, scale);
    let col = (col / styling::zoom() * scale).round();
    // Each letter with its advance and the height of its line.
    let mut letters: Vec<(char, f32)> = Vec::new();
    let (mut highest, mut stacked, mut overhang) = (0.0_f32, 0., 0.0_f32);
    for piece in rich::pieces(&whole, style) {
        let line = rich::raised(styling::device_line(&piece.style, scale), piece.script);
        let line = metrics::round(line);
        highest = highest.max(line);
        stacked += line * piece.text.chars().count() as f32;
        styling::device_advances(&piece.text, &piece.drawn(), scale, &mut letters);
        overhang = overhang.max(styling::device_overhang(&piece.style, scale));
    }
    let wraps = style.wraps();
    let lines = metrics::turned_lines(col, highest.max(1.), digit);
    let pixels = match style.turn() {
        Rotation::Stacked => {
            if wraps {
                let text: String = letters.iter().map(|l| l.0).collect();
                stacked = metrics::stacked_letters(&text, lines) as f32 * highest;
            }
            metrics::stacked_px(stacked, style.indent, scale)
        }
        Rotation::Degrees(degrees) => {
            let width = if wraps {
                metrics::narrowest(&letters, lines)
            } else {
                letters.iter().map(|l| l.1).sum()
            };
            // Both ends of upright italics are given room, one of slanted.
            let ends = if degrees.abs() == 90 { 2. } else { 1. };
            metrics::turned_px(degrees, width + ends * overhang, highest, digit)
        }
        Rotation::None => highest,
    };
    pixels / (metrics::PX_PER_POINT * scale)
}

/// The room before and after a line of turned text, along it.
fn pad(style: &CellStyle, window: &Window) -> f32 {
    let scale = window.scale_factor();
    metrics::turned_pad(styling::device_digit(style, scale)) / scale * styling::zoom()
}

/// A cell's text in runs.
pub(super) fn whole_text(text: &str, runs: Option<&RichText>, style: &CellStyle) -> RichText {
    match runs {
        Some(runs) => runs.clone(),
        None => rich::cell_text(text, style),
    }
}

impl Workbook {
    /// How text is turned on the sheet as it is shown: a slant leans the
    /// other way on a right-to-left sheet, as in Excel, whose cells are
    /// those of a left-to-right one in a mirror. Upright text reads the
    /// same way on both.
    fn seen_turn(&self, turn: Rotation) -> Rotation {
        match turn {
            Rotation::Degrees(d) if d.abs() != 90 && self.state.right_to_left() => {
                Rotation::Degrees(-d)
            }
            turn => turn,
        }
    }

    /// The turned text of the cell `cell`, `w` by `h` pixels and drawn in
    /// `style`, whose sides lean when `leans`. `None` when it has none, or
    /// its text is level.
    pub(super) fn turned_text(
        &self,
        cell: CellRef,
        style: &CellStyle,
        (w, h): (f32, f32),
        leans: bool,
        window: &Window,
    ) -> Option<TurnedText> {
        let turn = self.seen_turn(style.turn());
        if turn == Rotation::None {
            return None;
        }
        let shown = self.shown_value(cell)?;
        let value = &*shown;
        let format = self.state.shown_format(cell);
        let rendered = self.rendered(cell, value, format.as_ref());
        let style = &self.inked(cell, *style, rendered.as_ref());
        // Numbers are never cut to `###`: they run on as text does.
        let text = match (value, rendered) {
            (CellValue::Number(_), Some(rendered)) => rendered.text,
            (CellValue::Number(n), None) => format_general(*n),
            (other, _) => self.state.value_text(other),
        };
        if text.is_empty() {
            return None;
        }
        let runs = match value {
            CellValue::Text(_) if !self.state.show_formulas() => {
                self.state.book.rich_text(self.state.sheet(), cell)
            }
            _ => None,
        };
        // Upright text starts from the other side in the mirror.
        let align = match (style.h_align, turn) {
            (HAlign::General, Rotation::Degrees(d @ (90 | -90))) if self.state.right_to_left() => {
                across(HAlign::General, Rotation::Degrees(-d))
            }
            (align, _) => align,
        };
        let wraps = style.wraps() && matches!(value, CellValue::Text(_));
        let key = LaidKey {
            text,
            runs: runs.map(|runs| format!("{:?}", runs.runs)),
            style: *style,
            turn,
            align,
            wraps,
            leans,
            sizes: [w, h, styling::zoom(), window.scale_factor()].map(f32::to_bits),
            font: styling::book_font_key(),
        };
        let lay_out = |key: &LaidKey| {
            let whole = whole_text(&key.text, runs, style);
            let mut screen = Screen(window);
            let screen = &mut screen;
            let pad = pad(style, window);
            let (lines, reach, degrees) = match turn {
                Rotation::Degrees(degrees) => {
                    let cell = TurnedCell {
                        width: w,
                        height: h,
                        degrees,
                        h_align: align,
                        v_align: style.v_align,
                        pad,
                        leans,
                    };
                    let (lines, reach) = lines_at_angle(&whole, style, cell, wraps, screen);
                    (lines, reach, degrees)
                }
                _ => {
                    let (lines, reach) = stacked(&whole, style, (w, h), pad, wraps, screen);
                    (lines, reach, 0)
                }
            };
            let largest = lines.iter().map(|l| l.height).fold(0., f32::max);
            Laid {
                height: h,
                largest,
                lines,
                degrees,
                reach,
                marks: OnceCell::new(),
            }
        };
        Some(TurnedText {
            laid: TEXTS.with_borrow_mut(|texts| texts.get(key, lay_out)),
            color: styling::ground_color(style).map(|f| styling::automatic_text(f).into()),
        })
    }

    /// The turned text of the visible cells of `row`, `runs` of columns
    /// each with the stretch of the cell area it may draw in and whether it
    /// scrolls, and of cells beside them out of sight that reach in. Each
    /// pane shows its part of the sheet as if it went on past its edges,
    /// as in Excel: text of a frozen column goes on beyond the freeze line
    /// where the scrolled columns have it.
    pub(super) fn turned_row(
        &self,
        row: u32,
        runs: &[(&[u32], (f32, f32), bool)],
        window: &Window,
    ) -> TurnedRow {
        let mut out = TurnedRow::default();
        if !self.state.row_turns(row) {
            return out;
        }
        for (cols, clip, scrolls) in runs {
            let mut leaning = Vec::new();
            let paged = self.state.in_page_layout();
            let beside = (!paged).then(|| self.beside_run(row, cols));
            let beside = beside.into_iter().flatten().map(|col| {
                let x = self.pane_x(col, *scrolls);
                (col, self.state.view_x(x, self.state.col_width(col)))
            });
            let on_screen = cols.iter().map(|&col| (col, self.state.col_left(col)));
            for (col, x) in beside.chain(on_screen) {
                let cell = CellRef::new(row, col);
                if let Some((offset, seen)) = self.turned_cell(cell, x, *clip, &mut out, window) {
                    leaning.push((col, x, offset, seen));
                }
            }
            // One out of view still says how the edge it shares with one in
            // view leans.
            let seen: Vec<u32> = leaning.iter().filter(|l| l.3).map(|l| l.0).collect();
            let leaning: Vec<_> = leaning
                .into_iter()
                .filter(|l| seen.iter().any(|col| col.abs_diff(l.0) <= 1))
                .map(|(col, x, offset, _)| (col, x, offset))
                .collect();
            if !leaning.is_empty() {
                self.lean_around(row, cols, leaning, *clip, &mut out);
            }
        }
        out
    }

    /// Adds how the cells of `row` in a pane lean that do, given as column,
    /// left edge and how far the top is to the right of the bottom, and
    /// the cells beside them: every edge between two cells leans as the
    /// one after it does, or else as the one before it, and what lies
    /// on both sides of it, fills and lines, follows it.
    fn lean_around(
        &self,
        row: u32,
        on_screen: &[u32],
        mut leaning: Vec<(u32, f32, f32)>,
        clip: (f32, f32),
        out: &mut TurnedRow,
    ) {
        let state = &self.state;
        let rtl = state.right_to_left();
        // The cell further on in the sheet decides how an edge leans.
        leaning.sort_by_key(|l| l.0);
        // Places across to a quarter of a pixel, which tell edges apart.
        let place = |x: f32| (x * 4.).round() as i32;
        let mut edges: HashMap<i32, f32> = HashMap::new();
        // Those of cells with a fill, which their neighbours' fills follow.
        let mut filled: HashMap<i32, f32> = HashMap::new();
        let mut around: BTreeMap<i32, (u32, f32)> = BTreeMap::new();
        for &(col, x, offset) in &leaning {
            let w = state.col_width(col);
            let shown = self.shown_style(CellRef::new(row, col));
            let fills = styling::ground_color(&shown).is_some();
            for x in [x, x + w].map(place) {
                edges.insert(x, offset);
                if fills {
                    filled.insert(x, offset);
                }
            }
            around.insert(place(x), (col, x));
            for next in [col.checked_sub(1), Some(col + 1)].into_iter().flatten() {
                let wide = state.shown_col_width(next.min(zcel_core::MAX_COLS - 1));
                if next < zcel_core::MAX_COLS && wide > 0. {
                    let x = if (next > col) == rtl { x - wide } else { x + w };
                    around.insert(place(x), (next, x));
                }
            }
        }
        let (y, h) = (state.row_offset(row), state.row_height(row));
        let mut lined = Vec::new();
        for (at, &(col, x)) in &around {
            let cell = CellRef::new(row, col);
            if state.merge_at(cell).is_some() {
                continue;
            }
            let w = state.col_width(col);
            let leans = leaning.iter().any(|l| place(l.1) == *at);
            let of = |edges: &HashMap<i32, f32>, x: f32| {
                let lean = edges.get(&place(x)).copied();
                lean.unwrap_or(0.)
            };
            let beside = if leans { &edges } else { &filled };
            let lean = Lean {
                left: of(&edges, x),
                right: of(&edges, x + w),
                fill: (of(beside, x), of(beside, x + w)),
                clip,
            };
            if on_screen.contains(&col) {
                out.leans.insert(col, lean);
            } else {
                out.leans_in.push((col, x, lean));
            }
            let last = !around.contains_key(&place(x + w));
            let borders = self.leaning_borders(cell, (w, h), lean, leans, last);
            if !borders.is_empty() {
                lined.push(TurnedOnGrid {
                    corner: (x, y),
                    // The line over a row is the last pixel of the one
                    // above.
                    clip: [clip.0, clip.1, y - 1., y + h],
                    text: None,
                    borders,
                });
            }
        }
        // The lines lie under the text.
        out.cells.splice(0..0, lined);
    }

    /// The columns out of sight on both sides of `cols` whose cells in
    /// `row` hold something.
    fn beside_run(&self, row: u32, cols: &[u32]) -> Vec<u32> {
        let (Some(&first), Some(&last)) = (cols.first(), cols.last()) else {
            return Vec::new();
        };
        let reach = COLUMNS_BESIDE as u32;
        let from = CellRef::new(row, first.saturating_sub(reach));
        let to = CellRef::new(row, (last + reach).min(zcel_core::MAX_COLS - 1));
        self.state
            .values_in(zcel_core::CellRange::new(from, to))
            .map(|(at, _)| at.col)
            .filter(|col| (*col < first || *col > last) && !self.state.is_col_hidden(*col))
            .collect()
    }

    /// Adds the turned text of `cell`, whose left edge is at `x`, and says
    /// how far it leans, when it does, and whether it is in view.
    fn turned_cell(
        &self,
        cell: CellRef,
        x: f32,
        clip: (f32, f32),
        out: &mut TurnedRow,
        window: &Window,
    ) -> Option<(f32, bool)> {
        let state = &self.state;
        if state.style_at(cell).turn() == Rotation::None || state.merge_at(cell).is_some() {
            return None;
        }
        let y = state.row_offset(cell.row);
        let (w, h) = (state.col_width(cell.col), state.row_height(cell.row));
        let degrees = state.book.cell_lean(state.sheet(), cell);
        let degrees = degrees.map(|d| if state.right_to_left() { -d } else { d });
        let lean = degrees.map(|degrees| {
            let offset = lean_offset(degrees, h);
            (offset, x + offset.min(0.), x + w + offset.max(0.))
        });
        if let Some((offset, left, right)) = lean
            && (right <= clip.0 || left >= clip.1)
        {
            return Some((offset, false));
        }
        let hidden = state.conditional_look(cell).is_some_and(|l| l.hide_value)
            || state.editor().is_some() && cell == state.active() && !state.editing_away();
        let style = self.shown_style(cell);
        let text = (!hidden)
            .then(|| self.turned_text(cell, &style, (w, h), degrees.is_some(), window))
            .flatten();
        // Only the gridlines of its own pane are hidden.
        let mut hide = |from: f32, to: f32| {
            out.hides.push((from.max(clip.0), to.min(clip.1)));
        };
        if let Some((_, left, right)) = lean {
            let own = |side: &Side| style.borders.get(*side).is_some();
            if Side::ALL.iter().any(own) || styling::ground_color(&style).is_some() {
                hide(left - 0.5, right + 0.5);
            } else {
                // Only its neighbours have borders: nothing is hidden but
                // the upright line in place of which one leans.
                for (side, edge) in [(Side::Left, x), (Side::Right, x + w)] {
                    let side = border_lines::seen(side, state.right_to_left());
                    let line = beside(cell, side)
                        .and_then(|next| state.style_at(next).borders.get(opposite(side)));
                    if line.is_some() {
                        hide(edge - 0.5, edge + 0.5);
                    }
                }
            }
        }
        if let Some(text) = &text {
            let (from, to) = (x + text.laid.reach.0, x + text.laid.reach.1);
            if degrees.is_none() && (to <= clip.0 || from >= clip.1) {
                return None;
            }
            hide(from + 0.5, to - 0.5);
        }
        if text.is_some() {
            out.cells.push(TurnedOnGrid {
                corner: (x, y),
                clip: [clip.0, clip.1, y, y + h],
                text,
                borders: Vec::new(),
            });
        }
        lean.map(|(offset, ..)| (offset, true))
    }

    /// The lines round a cell with a leaning edge from its corner: over it,
    /// at its left if that leans, and at its right if that does and no
    /// cell follows to draw it. A cell that `leans` itself has those of
    /// its neighbours for its own.
    fn leaning_borders(
        &self,
        cell: CellRef,
        (w, h): (f32, f32),
        lean: Lean,
        leans: bool,
        last: bool,
    ) -> Vec<Edge> {
        let line = |side: Side| {
            // The side of the cell in the file that is drawn at `side`.
            let side = border_lines::seen(side, self.state.right_to_left());
            let own = self.state.style_at(cell).borders.get(side);
            own.or_else(|| {
                let next = beside(cell, side).filter(|_| leans || side != Side::Top)?;
                self.state.style_at(next).borders.get(opposite(side))
            })
        };
        // A line lies on the last pixel before the edge, as gridlines do.
        let half = 0.5;
        let up = |x: f32, by: f32| ((x - half, h - half), (x + by - half, -half));
        let top = ((lean.left - half, -half), (w + lean.right - half, -half));
        let mut out = vec![(top, line(Side::Top))];
        if lean.left != 0. {
            out.push((up(0., lean.left), line(Side::Left)));
        }
        if lean.right != 0. && last {
            out.push((up(w, lean.right), line(Side::Right)));
        }
        out.into_iter()
            .filter_map(|((from, to), line)| Some((from, to, line?)))
            .collect()
    }
}

/// A border line from one place to another.
type Edge = ((f32, f32), (f32, f32), Border);
type Placed = (Vec<Setting>, (f32, f32));

/// Lines of text at an angle in `cell`.
fn lines_at_angle(
    whole: &RichText,
    style: &CellStyle,
    cell: TurnedCell,
    wraps: bool,
    m: &mut Screen,
) -> Placed {
    let line = |pieces: Vec<Piece>, m: &Screen| (rich::line_height(&pieces, style, m), pieces);
    let mut lines: Vec<(f32, Vec<Piece>)> = if wraps {
        let room = cell.room(m.line(style)).max(1.);
        rich::lay_out(whole, style, Some(room), m)
            .into_iter()
            .map(|l| (l.height, l.pieces))
            .collect()
    } else {
        // Line breaks show nothing in text that does not wrap.
        let mut pieces = rich::pieces(whole, style);
        for piece in &mut pieces {
            piece.text.retain(|c| c != '\n');
        }
        vec![line(pieces, m)]
    };
    let mut widths = Vec::with_capacity(lines.len());
    for (_, pieces) in &mut lines {
        // Spaces at a line's end take no room.
        if let Some(last) = pieces.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        widths.push(pieces.iter().map(|p| m.width(&p.text, &p.drawn())).sum());
    }
    let mut high = lines.iter().map(|l| l.0).fold(0., f32::max);
    let mut shrunk = 1.;
    if style.shrink && !wraps {
        let widest = widths.iter().copied().fold(0., f32::max);
        shrunk = shrink(&cell, widest, high);
        high *= shrunk;
        widths.iter_mut().for_each(|w: &mut f32| *w *= shrunk);
    }
    let placed = cell.place(&widths, high);
    let settings = lines
        .into_iter()
        .zip(placed.lines)
        .map(|((_, pieces), at)| Setting {
            pieces,
            at,
            height: high,
            shrunk,
        })
        .collect();
    (settings, placed.reach)
}

/// How much smaller text `long` pixels long and `high` high must be to fit
/// the cell both ways.
fn shrink(cell: &TurnedCell, long: f32, high: f32) -> f32 {
    let cos = f32::from(cell.degrees).to_radians().cos();
    let sin = f32::from(cell.degrees).to_radians().sin().abs();
    let fits = |by: f32| {
        let (long, high) = (long * by + 2. * cell.pad, high * by);
        long * sin + high * cos <= cell.height && long * cos + high * sin <= cell.width
    };
    if fits(1.) {
        return 1.;
    }
    let (mut low, mut top) = (0.02, 1.);
    for _ in 0..12 {
        let middle = (low + top) / 2.;
        if fits(middle) {
            low = middle;
        } else {
            top = middle;
        }
    }
    low
}

/// Letters one under the other, each upright in the middle of its column.
fn stacked(
    whole: &RichText,
    style: &CellStyle,
    (w, h): (f32, f32),
    pad: f32,
    wraps: bool,
    m: &mut Screen,
) -> Placed {
    let mut letters: Vec<Piece> = Vec::new();
    for piece in rich::pieces(whole, style) {
        letters.extend(piece.text.chars().map(|c| Piece {
            text: c.to_string(),
            ..piece.clone()
        }));
    }
    // Spaces at its end take no room.
    while letters.last().is_some_and(|p| p.text == " ") {
        letters.pop();
    }
    let line = |p: &Piece, m: &Screen| rich::raised(m.line(&p.style), p.script);
    let mut pitch = letters.iter().map(|p| line(p, m)).fold(0., f32::max);
    let mut shrunk = 1.;
    if style.shrink && !wraps {
        let tall: f32 = letters.iter().map(|p| line(p, m)).sum();
        shrunk = (h / tall).min(1.);
        pitch *= shrunk;
    }
    let columns: Vec<Vec<Piece>> = if wraps {
        // The same letters again, without the spaces and breaks between
        // the columns.
        let text: String = letters.iter().map(|p| p.text.as_str()).collect();
        let mut rest = letters.into_iter().peekable();
        stack_columns(&text, (h / pitch.max(1.)).floor() as usize)
            .iter()
            .map(|column| {
                let mut out = Vec::new();
                for c in column.chars() {
                    let found = rest.by_ref().find(|p| p.text.starts_with(c));
                    out.extend(found);
                }
                out
            })
            .collect()
    } else {
        vec![letters]
    };
    let block = pitch * columns.len() as f32 + 2. * pad;
    let left = match across(style.h_align, Rotation::Stacked) {
        HAlign::Right => w - block,
        HAlign::Center => (w - block) / 2.,
        _ => 0.,
    };
    let mut settings = Vec::new();
    for (i, column) in columns.into_iter().enumerate() {
        let middle = left + pad + pitch * (i as f32 + 0.5);
        let tall: f32 = column.iter().map(|p| line(p, m) * shrunk).sum();
        let mut y = match style.v_align {
            VAlign::Top => 0.,
            VAlign::Center => (h - tall) / 2.,
            VAlign::Bottom => h - tall - styling::indent_px(style),
        };
        for mut piece in column {
            let height = line(&piece, m) * shrunk;
            if !piece.text.trim().is_empty() {
                piece.style.underline = zcel_core::Underline::None;
                let wide = m.width(&piece.text, &piece.drawn()) * shrunk;
                settings.push(Setting {
                    pieces: vec![piece],
                    at: (middle - wide / 2., y),
                    height,
                    shrunk,
                });
            }
            y += height;
        }
    }
    (settings, (left, left + block))
}

/// Something painted of turned text, by its place from the corner of its
/// cell; without a colour in that of the text.
struct Mark {
    at: Point<Pixels>,
    color: Option<Hsla>,
    what: Drawn,
}

enum Drawn {
    /// A letter's picture.
    Turned(Rc<Letter>),
    /// An upright letter, which is the text system's to draw.
    Level(gpui::FontId, gpui::GlyphId, f32, bool),
    /// A bar in the plane of the text whose line starts at the place:
    /// a line under it or through it.
    Rule([(f32, f32); 2]),
}

impl TurnedText {
    /// Paints the text in the cell whose corner is at `corner`.
    pub(super) fn paint(&self, corner: Point<Pixels>, window: &mut Window, cx: &App) {
        let turn = Turn::anticlockwise(f32::from(self.laid.degrees));
        let marks = self.laid.marks.get_or_init(|| {
            let mut marks = Vec::new();
            for line in &self.laid.lines {
                line.marks(&turn, window, &mut marks);
            }
            // The row cuts the text off: of a very long one, most of it is
            // never seen.
            let reach = 2. * self.laid.largest;
            marks.retain(|mark| {
                let y = f32::from(mark.at.y);
                matches!(mark.what, Drawn::Rule(_))
                    || (-reach..=self.laid.height + reach).contains(&y)
            });
            marks
        });
        let color = self.color.unwrap_or_else(|| window.text_style().color);
        paint_marks(marks, corner, color, &turn, window, cx);
    }
}

impl Setting {
    /// Adds what is painted of the line.
    fn marks(&self, turn: &Turn, window: &Window, out: &mut Vec<Mark>) {
        let from = point(px(self.at.0), px(self.at.1));
        let shaped: Vec<_> = self
            .pieces
            .iter()
            .filter(|p| !p.text.is_empty())
            .map(|piece| {
                let drawn = piece.drawn();
                let mut look = styling::paint_text_style(window, &drawn);
                (look.underline, look.strikethrough) = (None, None);
                let size = styling::font_px(&drawn) * self.shrunk;
                let run = look.to_run(piece.text.len());
                let text = SharedString::from(piece.text.clone());
                let shaped = window.text_system().shape_line(
                    text,
                    px(size),
                    std::slice::from_ref(&run),
                    None,
                );
                let color = piece.style.font_color.map(|c| styling::color(c).into());
                (piece, shaped, run.font, size, color)
            })
            .collect();
        // The pieces share the baseline of the tallest.
        let tallest = shaped
            .iter()
            .map(|(_, l, ..)| (f32::from(l.ascent), f32::from(l.descent)))
            .fold((0., 0.), |a, b| if b.0 > a.0 { b } else { a });
        let baseline = (self.height + tallest.0 - tallest.1) / 2.;
        let mut along = 0.;
        for (piece, shaped, font, size, color) in &shaped {
            let wide = f32::from(shaped.width);
            let whole = styling::font_px(&piece.style) * self.shrunk;
            let shift = rich::script_shift(whole, piece.script);
            let start = from + turn.by(along, baseline + shift);
            shaped_marks(shaped, font, *size, *color, start, turn, window, out);
            let scale = window.scale_factor();
            let mut rule = |down: f32, thick: f32| {
                out.push(Mark {
                    at: from,
                    color: *color,
                    what: Drawn::Rule([(along, down), (along + wide, down + thick)]),
                });
            };
            use zcel_core::Underline::{Double, DoubleAccounting, None as Plain};
            match piece.style.underline {
                Plain => {}
                Double | DoubleAccounting => {
                    for (top, thick) in styling::double_lines(*size, scale) {
                        rule(baseline + top, thick);
                    }
                }
                _ => rule(baseline + f32::from(shaped.descent) * 0.618, 1.),
            }
            if piece.style.strikethrough {
                rule(baseline + shift - f32::from(shaped.ascent) * 0.27, 1.);
            }
            along += wide;
        }
    }
}

/// Paints marks placed from `corner`, those without a colour in `color`.
fn paint_marks(
    marks: &[Mark],
    corner: Point<Pixels>,
    color: Hsla,
    turn: &Turn,
    window: &mut Window,
    cx: &App,
) {
    for mark in marks {
        let at = corner + mark.at;
        let color = mark.color.unwrap_or(color);
        match &mark.what {
            Drawn::Turned(letter) => paint_letter(letter, color, at, window, cx),
            Drawn::Level(font, glyph, size, emoji) => {
                let _ = if *emoji {
                    window.paint_emoji(at, *font, *glyph, px(*size))
                } else {
                    window.paint_glyph(at, *font, *glyph, px(*size), color)
                };
            }
            Drawn::Rule(bar) => paint_rule(*bar, at, turn, color, window),
        }
    }
}

/// An angle, clockwise in degrees, and its sine and cosine.
struct Turn {
    degrees: f32,
    sin: f32,
    cos: f32,
}

impl Turn {
    fn clockwise(degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self { degrees, sin, cos }
    }

    fn anticlockwise(degrees: f32) -> Self {
        Self::clockwise(-degrees)
    }

    /// Where a place `along` a line and `down` from it is, turned.
    fn by(&self, along: f32, down: f32) -> Point<Pixels> {
        point(
            px(along * self.cos - down * self.sin),
            px(along * self.sin + down * self.cos),
        )
    }
}

/// Paints a bar in the plane of a line of text that starts at `from`: a
/// line under it or through it.
fn paint_rule(
    [(left, top), (right, bottom)]: [(f32, f32); 2],
    from: Point<Pixels>,
    turn: &Turn,
    color: Hsla,
    window: &mut Window,
) {
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)]
        .map(|(x, y)| from + turn.by(x, y));
    if turn.sin.abs() < 1e-3 || turn.cos.abs() < 1e-3 {
        // Straight up or across: on the screen's pixels.
        let hairline = styling::hairline();
        let snap = |p: Point<Pixels>| p.map(|v| px(styling::snap(f32::from(v))));
        let (a, b) = (snap(corners[0]), snap(corners[2]));
        let from = point(a.x.min(b.x), a.y.min(b.y));
        let to = point(
            a.x.max(b.x).max(from.x + px(hairline)),
            a.y.max(b.y).max(from.y + px(hairline)),
        );
        window.paint_quad(fill(Bounds::from_corners(from, to), color));
    } else {
        paint_corners(&corners, color, window);
    }
}

/// Fills the shape with these corners.
pub(super) fn paint_corners(corners: &[Point<Pixels>], color: Hsla, window: &mut Window) {
    let mut path = gpui::PathBuilder::fill();
    path.add_polygon(corners, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Paints the turned text of the grid, whose cell area starts at `origin`.
pub(super) fn paint_cells(
    cells: &[TurnedOnGrid],
    origin: Point<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    let Some(first) = cells.first() else {
        return;
    };
    let area = cells.iter().fold(first.clip, |a, c| {
        let c = c.clip;
        [
            a[0].min(c[0]),
            a[1].max(c[1]),
            a[2].min(c[2]),
            a[3].max(c[3]),
        ]
    });
    let within = |[left, right, top, bottom]: [f32; 4]| {
        Bounds::from_corners(
            origin + point(px(left), px(top)),
            origin + point(px(right), px(bottom)),
        )
    };
    // In one layer: the window need not find out of each letter which of
    // the others it lies over. In it lines are drawn before letters.
    window.paint_layer(within(area), |window| {
        for cell in cells {
            let bounds = within(cell.clip);
            let corner = origin + point(px(cell.corner.0), px(cell.corner.1));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (from, to, border) in &cell.borders {
                    let color = border.color.map_or(colors::auto_border(), styling::color);
                    let at = |p: &(f32, f32)| corner + point(px(p.0), px(p.1));
                    border_lines::paint_slant(window, at(from), at(to), border.style, color.into());
                }
                if let Some(text) = &cell.text {
                    text.paint(corner, window, cx);
                }
            });
        }
    });
}

/// Paints `text` turned `degrees` clockwise about its middle at `centre`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_centred(
    centre: Point<Pixels>,
    text: &str,
    font: &gpui::Font,
    size: f32,
    color: Hsla,
    degrees: f32,
    window: &mut Window,
    cx: &App,
) {
    let run = gpui::TextRun {
        len: text.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    let turn = Turn::clockwise(degrees);
    let below = f32::from(shaped.ascent - shaped.descent) / 2.;
    let start = centre + turn.by(-f32::from(shaped.width) / 2., below);
    let mut marks = Vec::new();
    shaped_marks(&shaped, font, size, None, start, &turn, window, &mut marks);
    paint_marks(&marks, Point::default(), color, &turn, window, cx);
}

/// Adds the letters of a line of text turned about its `start` on the
/// baseline.
#[allow(clippy::too_many_arguments)]
fn shaped_marks(
    line: &gpui::ShapedLine,
    font: &gpui::Font,
    size: f32,
    color: Option<Hsla>,
    start: Point<Pixels>,
    turn: &Turn,
    window: &Window,
    out: &mut Vec<Mark>,
) {
    let main = window.text_system().resolve_font(font);
    let size_d = size * window.scale_factor();
    for run in &line.runs {
        for glyph in &run.glyphs {
            let at = start + turn.by(f32::from(glyph.position.x), 0.);
            let what = if turn.degrees == 0. {
                Drawn::Level(run.font_id, glyph.id, size, glyph.is_emoji)
            } else {
                let which = if run.font_id == main {
                    zcel_io::raster::Letter::Numbered(glyph.id.0)
                } else {
                    // Another font stood in for it.
                    match line.text.get(glyph.index..).and_then(|t| t.chars().next()) {
                        Some(c) => zcel_io::raster::Letter::Char(c),
                        None => continue,
                    }
                };
                match picture(font, main, which, size_d, turn.degrees) {
                    Some(letter) => Drawn::Turned(letter),
                    None => continue,
                }
            };
            out.push(Mark { at, color, what });
        }
    }
}

/// A letter turned, kept as a picture or, when it is large, its outline.
struct Letter {
    name: SharedString,
    svg: String,
    outline: Vec<Segment>,
    /// Its left and top edge from its place on the baseline, and its size,
    /// in the screen's pixels.
    at: (f32, f32),
    size: (f32, f32),
}

type LetterKey = (gpui::FontId, (bool, u32), u32, u32);

thread_local! {
    static TEXTS: RefCell<Texts> = RefCell::default();
    static LETTERS: RefCell<HashMap<LetterKey, Option<Rc<Letter>>>> = RefCell::default();
}

/// The picture of a letter `size` screen pixels large at an angle.
fn letter(
    font: &gpui::Font,
    key: LetterKey,
    letter: zcel_io::raster::Letter,
    size: f32,
    degrees: f32,
) -> Option<Rc<Letter>> {
    if let Some(known) = LETTERS.with_borrow(|l| l.get(&key).cloned()) {
        return known;
    }
    let book = zcel_io::FontBook::system();
    let named = zcel_core::print::Font {
        family: font.family.to_string(),
        size,
        bold: font.weight >= gpui::FontWeight::SEMIBOLD,
        italic: font.style != gpui::FontStyle::Normal,
    };
    let drawn = zcel_io::raster::letter_outline(book, &named, letter, degrees);
    let drawn = drawn.map(|(path, [left, top, right, bottom])| {
        let (left, top) = (left.floor() - 1., top.floor() - 1.);
        let size = (right.ceil() + 1. - left, bottom.ceil() + 1. - top);
        let large = size.0.max(size.1) > LARGEST_PICTURE;
        let svg = if large {
            String::new()
        } else {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{left} {top} {w} {h}"><path d="{d}"/></svg>"#,
                w = size.0,
                h = size.1,
                d = path_data(&path),
            )
        };
        let (font, (numbered, letter), points, turn) = key;
        // What the picture is found by at every drawing: short.
        let name = format!("/{}.{letter:x}.{points:x}.{turn:x}.{numbered}", font.0);
        Rc::new(Letter {
            name: name.into(),
            svg,
            outline: if large { path } else { Vec::new() },
            at: (left, top),
            size,
        })
    });
    LETTERS.with_borrow_mut(|letters| {
        if letters.len() >= MOST_LETTERS {
            letters.clear();
        }
        letters.insert(key, drawn.clone());
    });
    drawn
}

/// A path as SVG writes it.
fn path_data(path: &[Segment]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for segment in path {
        let _ = match *segment {
            Segment::Move((x, y)) => write!(out, "M{x:.3} {y:.3}"),
            Segment::Line((x, y)) => write!(out, "L{x:.3} {y:.3}"),
            Segment::Cubic((a, b), (c, d), (x, y)) => {
                write!(out, "C{a:.3} {b:.3} {c:.3} {d:.3} {x:.3} {y:.3}")
            }
            Segment::Close => write!(out, "Z"),
        };
    }
    out
}

/// [`letter`] by what it is, `size` screen pixels large.
fn picture(
    font: &gpui::Font,
    main: gpui::FontId,
    which: zcel_io::raster::Letter,
    size: f32,
    degrees: f32,
) -> Option<Rc<Letter>> {
    let name = match which {
        zcel_io::raster::Letter::Numbered(n) => (true, n),
        zcel_io::raster::Letter::Char(c) => (false, u32::from(c)),
    };
    let key = (main, name, size.to_bits(), degrees.to_bits());
    letter(font, key, which, size, degrees)
}

/// Paints one letter turned, its place on the baseline at `at`: to half a
/// pixel, which is as fine as the picture of it is.
fn paint_letter(letter: &Letter, color: Hsla, at: Point<Pixels>, window: &mut Window, cx: &App) {
    let scale = window.scale_factor();
    if !letter.outline.is_empty() {
        paint_outline(&letter.outline, color, at, window);
        return;
    }
    let halves = |v: Pixels| (f32::from(v) * scale * 2.).round() / 2.;
    let (x, y) = (halves(at.x), halves(at.y));
    let bounds = Bounds::new(
        point(
            px((x.floor() + letter.at.0) / scale),
            px((y.floor() + letter.at.1) / scale),
        ),
        size(px(letter.size.0 / scale), px(letter.size.1 / scale)),
    );
    let part = gpui::TransformationMatrix {
        translation: [x - x.floor(), y - y.floor()],
        ..gpui::TransformationMatrix::unit()
    };
    let svg = Some(letter.svg.as_bytes());
    let _ = window.paint_svg(bounds, letter.name.clone(), svg, part, color, cx);
}

/// Fills the outline of a letter, given in the screen's pixels from its
/// place `at`.
fn paint_outline(outline: &[Segment], color: Hsla, at: Point<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let options = gpui::FillOptions::default().with_fill_rule(gpui::FillRule::NonZero);
    let mut path = gpui::PathBuilder::fill().with_style(gpui::PathStyle::Fill(options));
    let to = |(x, y): (f64, f64)| at + point(px(x as f32 / scale), px(y as f32 / scale));
    for segment in outline {
        match *segment {
            Segment::Move(p) => path.move_to(to(p)),
            Segment::Line(p) => path.line_to(to(p)),
            Segment::Cubic(a, b, p) => path.cubic_bezier_to(to(p), to(a), to(b)),
            Segment::Close => path.close(),
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRange, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn turn(degrees: i16) -> StylePatch {
        StylePatch {
            rotation: Some(Rotation::Degrees(degrees)),
            ..StylePatch::default()
        }
    }

    fn bordered(degrees: i16) -> StylePatch {
        StylePatch {
            rotation: Some(Rotation::Degrees(degrees)),
            ..StylePatch::borders(Some(Border::thin()))
        }
    }

    /// What the row of `cell` draws turned, its columns in one run.
    fn row(wb: &Workbook, row: u32, window: &Window) -> TurnedRow {
        let cols = wb.state.cols_on_screen(wb.state.viewport_width());
        let clip = (0., wb.state.viewport_width());
        wb.turned_row(row, &[(&cols, clip, true)], window)
    }

    #[gpui::test]
    fn cells_beside_a_leaning_one_follow_its_edges(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, patch) in [
            ("C2", bordered(45)),
            ("D2", bordered(-60)),
            ("C4", turn(45)),
        ] {
            book.set_input(sheet, at(cell), "Heading").unwrap();
            book.set_style(sheet, CellRange::single(at(cell)), patch);
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let second = row(wb, 1, window);
            let h = wb.state.row_height(1);
            assert!(h > 40., "the row has grown: {h}");
            let (up, down) = (lean_offset(45, h), lean_offset(-60, h));
            let edges = |col: u32| second.leans.get(&col).map(|l| (l.left, l.right));
            // An edge leans as the cell at its right does.
            assert_eq!(edges(1), Some((0., up)));
            assert_eq!(edges(2), Some((up, down)));
            assert_eq!(edges(3), Some((down, down)));
            assert_eq!(edges(4), Some((down, 0.)));
            assert_eq!(edges(5), None);
            // The upright lines the leaning cells go over are hidden.
            let left = |col| wb.state.col_left(col);
            assert!(second.hides(left(2)) && second.hides(left(4)));
            assert!(!second.hides(left(7)));
            // Without a border the cell stays upright, and only the text
            // runs on.
            let fourth = row(wb, 3, window);
            assert!(fourth.leans.is_empty());
            assert_eq!(fourth.cells.len(), 1);
            assert!(row(wb, 6, window).cells.is_empty());
        });
    }

    /// The edge a heading in view shares with one that is not leans as the
    /// other one says.
    #[gpui::test]
    fn a_leaning_cell_out_of_view_still_decides_its_edge(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, patch) in [("B2", bordered(45)), ("C2", bordered(-45))] {
            book.set_input(sheet, at(cell), "A long heading").unwrap();
            book.set_style(sheet, CellRange::single(at(cell)), patch);
        }
        book.set_row_height(sheet, 1, Some(zcel_core::RowHeight::custom(200.)));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(0, 3)));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let second = row(wb, 1, window);
            let h = wb.state.row_height(1);
            let lean = |col: u32| second.leans_in.iter().find(|l| l.0 == col).unwrap().2;
            let of = lean(1);
            assert_eq!(
                (of.left, of.right),
                (lean_offset(45, h), lean_offset(-45, h))
            );
        });
    }

    #[gpui::test]
    fn a_fill_stays_upright_beside_a_leaning_cell_without_one(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let filled = |patch: StylePatch| StylePatch {
            fill: Some(Some(zcel_core::Color::rgb(0xe2_efda))),
            ..patch
        };
        for (cell, patch) in [
            ("C2", bordered(45)),
            ("C3", filled(bordered(45))),
            ("B2", filled(StylePatch::default())),
            ("B3", filled(StylePatch::default())),
        ] {
            book.set_input(sheet, at(cell), "Heading").unwrap();
            book.set_style(sheet, CellRange::single(at(cell)), patch);
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let up = |row| lean_offset(45, wb.state.row_height(row));
            let of = |line| row(wb, line, window).leans[&1];
            // The line between them leans all the same.
            assert_eq!((of(1).right, of(1).fill), (up(1), (0., 0.)));
            assert_eq!((of(2).right, of(2).fill), (up(2), (0., up(2))));
        });
    }

    /// As in Excel: headings under a line and with none of their own keep
    /// the gridlines between them.
    #[gpui::test]
    fn a_neighbours_border_hides_no_gridlines(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, patch) in [
            ("B2", StylePatch::borders(Some(Border::thin()))),
            ("C1", StylePatch::borders(Some(Border::thin()))),
            ("C2", turn(45)),
            ("D1", StylePatch::borders(Some(Border::thin()))),
            ("D2", turn(45)),
        ] {
            book.set_input(sheet, at(cell), "Hd").unwrap();
            book.set_style(sheet, CellRange::single(at(cell)), patch);
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let second = row(wb, 1, window);
            let left = |col| wb.state.col_left(col);
            assert!(second.leans.contains_key(&2) && second.leans.contains_key(&3));
            // The right border of B2 leans; there is no other upright one.
            assert!(second.hides(left(2)));
            assert!(!second.hides(left(3)) && !second.hides(left(4)));
        });
    }

    #[gpui::test]
    fn turned_text_reaches_in_from_a_column_scrolled_away(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let long = "A heading that goes on over several columns";
        book.set_input(sheet, at("B2"), long).unwrap();
        book.set_style(sheet, CellRange::single(at("B2")), turn(10));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(0, 2)));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            assert_eq!(wb.state.origin().col, 2);
            let second = row(wb, 1, window);
            assert_eq!(second.cells.len(), 1);
            assert_eq!(second.cells[0].corner.0, -wb.state.col_width(1));
        });
        // While the cell is edited its entry stands in for it, level.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.scroll_by(0, -2);
                s.select(at("B2"), false);
                s.begin_edit();
            });
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            assert!(row(wb, 1, window).cells.is_empty());
        });
    }

    #[gpui::test]
    fn turned_text_is_laid_out_line_by_line(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "First\nSecond").unwrap();
        book.set_input(sheet, at("A2"), "1234567.5").unwrap();
        book.set_style(sheet, CellRange::single(at("A1")), turn(30));
        let stacked = StylePatch {
            rotation: Some(Rotation::Stacked),
            ..StylePatch::default()
        };
        book.set_style(sheet, CellRange::single(at("A2")), stacked);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let text = |cell: &str, size| {
                let style = wb.shown_style(at(cell));
                wb.turned_text(at(cell), &style, size, false, window)
            };
            // Its break ends a line only when it wraps.
            let one = text("A1", (60., 90.)).unwrap().laid;
            let one = &one.lines;
            assert_eq!((one.len(), &*one[0].pieces[0].text), (1, "FirstSecond"));
            let mut wraps = wb.shown_style(at("A1"));
            wraps.wrap = true;
            let two = wb.turned_text(at("A1"), &wraps, (60., 90.), false, window);
            let lines = &two.unwrap().laid.lines;
            assert_eq!(lines.len(), 2);
            assert!(lines[1].at.0 > lines[0].at.0, "the second at the right");
            // A number too wide for its column is no row of `#`.
            let letters = &text("A2", (30., 200.)).unwrap().laid.lines;
            let shown: String = letters.iter().map(|l| l.pieces[0].text.as_str()).collect();
            assert_eq!(shown, "1234567.5");
            assert!(text("A3", (30., 20.)).is_none());
        });
    }

    /// As in Excel, whose cells of a right-to-left sheet are those of a
    /// left-to-right one in a mirror.
    #[gpui::test]
    fn cells_lean_the_other_way_on_a_right_to_left_sheet(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, patch) in [
            ("B2", bordered(45)),
            ("C2", bordered(-60)),
            ("E2", turn(90)),
        ] {
            book.set_input(sheet, at(cell), "Heading").unwrap();
            book.set_style(sheet, CellRange::single(at(cell)), patch);
        }
        book.set_right_to_left(sheet, true);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let second = row(wb, 1, window);
            let h = wb.state.row_height(1);
            let (b, c) = (lean_offset(-45, h), lean_offset(60, h));
            let edges = |col: u32| second.leans.get(&col).map(|l| (l.left, l.right));
            // The edge between two cells is still the later one's.
            assert_eq!(edges(1), Some((c, b)));
            assert_eq!(edges(2), Some((c, c)));
            let reach = |wb: &Workbook, cell: &str| {
                let size = (wb.state.col_width(0), h);
                let text = wb.turned_text(at(cell), &wb.shown_style(at(cell)), size, true, window);
                text.unwrap().laid.reach
            };
            let mirrored = ["B2", "C2", "E2"].map(|cell| reach(wb, cell));
            wb.state.book.set_right_to_left(sheet, false);
            for (cell, seen) in ["B2", "C2", "E2"].into_iter().zip(mirrored) {
                let (from, to) = reach(wb, cell);
                let w = wb.state.col_width(0);
                let off = (seen.0 - (w - to)).abs() + (seen.1 - (w - from)).abs();
                assert!(off < 0.1, "{cell}: {seen:?} {from} {to}");
            }
        });
    }

    #[gpui::test]
    fn turned_text_is_laid_out_once_while_it_stays_the_same(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "Heading").unwrap();
        book.set_style(sheet, CellRange::single(at("A1")), turn(30));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let lay = |wb: &Workbook, w| {
                let style = wb.shown_style(at("A1"));
                wb.turned_text(at("A1"), &style, (w, 60.), false, window)
                    .unwrap()
                    .laid
            };
            let first = lay(wb, 60.);
            assert!(Rc::ptr_eq(&first, &lay(wb, 60.)));
            assert!(!Rc::ptr_eq(&first, &lay(wb, 70.)), "a wider column");
            wb.state.set_cell(at("A1"), "Head").unwrap();
            assert!(!Rc::ptr_eq(&first, &lay(wb, 60.)), "another text");
            styling::set_zoom(2.);
            wb.state.set_cell(at("A1"), "Heading").unwrap();
            assert!(!Rc::ptr_eq(&first, &lay(wb, 60.)), "another zoom");
            styling::set_zoom(1.);
        });
    }

    #[test]
    fn a_letter_is_kept_as_a_picture_of_its_own_size_and_angle() {
        use zcel_io::raster::Letter;
        let font = gpui::font("Arial");
        let id = gpui::FontId(0);
        let picture = |degrees: f32| {
            let key = (id, (false, 108), 40.0_f32.to_bits(), degrees.to_bits());
            letter(&font, key, Letter::Char('l'), 40., degrees)
        };
        if zcel_io::FontBook::system().is_empty() {
            return;
        }
        let (up, across) = (picture(-0.).unwrap(), picture(-90.).unwrap());
        assert!(up.size.1 > 2. * up.size.0, "{:?}", up.size);
        assert!(across.size.0 > 2. * across.size.1, "{:?}", across.size);
        assert_ne!(up.name, across.name);
        assert!(Rc::ptr_eq(&up, &picture(-0.).unwrap()));
        assert!(up.outline.is_empty() && !up.svg.is_empty());
        // 409 points at 400 % take no picture of 15 million pixels.
        let key = (id, (false, 108), 3817.0_f32.to_bits(), 0);
        let large = letter(&font, key, Letter::Char('l'), 3817., 45.).unwrap();
        assert!(large.svg.is_empty() && !large.outline.is_empty());
    }

    #[gpui::test]
    fn only_the_letters_a_row_has_room_for_are_kept_to_be_drawn(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), &"long ".repeat(4000))
            .unwrap();
        let stacked = StylePatch {
            rotation: Some(Rotation::Stacked),
            ..StylePatch::default()
        };
        book.set_style(sheet, CellRange::single(at("A1")), stacked);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let first = row(wb, 0, window);
            let marks = first.cells[0].text.as_ref().unwrap().laid.marks.get();
            let marks = marks.expect("it has been drawn");
            assert!((1..200).contains(&marks.len()), "{}", marks.len());
            // Its last letter stands at the foot of the row, the space
            // after it left out.
            let low = marks.iter().map(|m| f32::from(m.at.y));
            let low = low.fold(0., f32::max);
            assert!(wb.state.row_height(0) - low < 10., "{low}");
        });
    }
}
