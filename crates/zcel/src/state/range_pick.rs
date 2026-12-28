//! Cells picked on the sheet for a box of a dialog: what a press, a drag,
//! an arrow or a header writes into the box's text, and what F4 does
//! there. The selection takes no part: the sheet the dialog was opened on
//! keeps its own.
//!
//! As Excel has it (watched on its dialogs): what is picked takes the
//! place of the selected text, or of what was picked just before; after
//! an operator it goes on with the formula, and after anything else a
//! formula goes on with `+`. Shift takes the range on to another cell, and
//! Ctrl adds an area after the list separator.

use std::borrow::Cow;
use std::ops::Range;

use zcel_core::formula::{A1Text, FormulaLocale, from_r1c1, to_r1c1};
use zcel_core::{Axis, CellRange, CellRef, Direction, SheetId, TextBuffer};

use super::GridState;

/// How a box writes the cells picked for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BoxStyle {
    /// It starts with `=`.
    pub equals: bool,
    /// It takes a formula, which what is picked goes on with; without,
    /// what is picked takes the place of all the box holds.
    pub formula: bool,
    /// The sheet is named even when it is the dialog's own.
    pub named: bool,
    /// Without `$` signs.
    pub relative: bool,
    /// Whole rows or columns are meant, whichever cell is pressed.
    pub lines: Option<Axis>,
    /// The cell its relative references are counted from, where that is
    /// not the active one.
    pub from: Option<CellRef>,
    /// The sheet a reference is on that names none, where that is not the
    /// one the dialog was opened on.
    pub on: Option<SheetId>,
}

impl BoxStyle {
    /// `$C$4`: the box of a tool that asks for cells.
    pub const CELLS: Self = Self {
        equals: false,
        formula: false,
        named: false,
        relative: false,
        lines: None,
        from: None,
        on: None,
    };
    /// `=$C$4`: a box that takes a reference and no more.
    pub const REFERENCE: Self = Self {
        equals: true,
        ..Self::CELLS
    };
    /// `=$C$4`: a box that takes a formula.
    pub const FORMULA: Self = Self {
        formula: true,
        ..Self::REFERENCE
    };

    /// The same with the sheet always named.
    pub const fn named(self) -> Self {
        Self {
            named: true,
            ..self
        }
    }

    /// The same without `$` signs.
    pub const fn relative(self) -> Self {
        Self {
            relative: true,
            ..self
        }
    }

    /// What the references of a box of a dialog opened at `home` are
    /// counted from.
    pub fn home(self, home: Home) -> Home {
        (self.on.unwrap_or(home.0), self.from.unwrap_or(home.1))
    }
}

/// Where a dialog was opened: its sheet, and the cell the references of
/// its boxes are counted from.
pub type Home = (SheetId, CellRef);

/// What of the sheet is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    Cell(CellRef),
    Row(u32),
    Column(u32),
}

/// How it is picked: by itself, as the far end of the range (Shift, or a
/// drag), or as one more area (Ctrl).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    New,
    Extend,
    Add,
}

/// What was picked last, while the text is still as picking left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangePick {
    text: String,
    /// Where the areas picked together start in it.
    first: usize,
    /// The latest of them.
    span: Range<usize>,
    sheet: SheetId,
    anchor: CellRef,
    extent: CellRef,
    lines: Option<Axis>,
}

impl RangePick {
    /// What was picked last.
    pub fn picked(&self) -> Picked {
        match self.lines {
            Some(Axis::Rows) => Picked::Row(self.extent.row),
            Some(Axis::Cols) => Picked::Column(self.extent.col),
            None => Picked::Cell(self.extent),
        }
    }

    fn stands(&self, buffer: &TextBuffer) -> bool {
        buffer.text() == self.text
            && buffer.cursor() == self.span.end
            && buffer.selection().is_none()
    }
}

impl GridState {
    /// Writes what is picked on the sheet shown into `buffer`, the text of
    /// a box that writes references in `style`. False where the sheet's
    /// protection lets nobody select, or there are no cells.
    pub fn pick_reference(
        &self,
        last: &mut Option<RangePick>,
        buffer: &mut TextBuffer,
        style: BoxStyle,
        home: Home,
        picked: Picked,
        reach: Reach,
    ) -> bool {
        let (at, lines) = match picked {
            Picked::Cell(at) => (at, None),
            Picked::Row(row) => (CellRef::new(row, 0), Some(Axis::Rows)),
            Picked::Column(col) => (CellRef::new(0, col), Some(Axis::Cols)),
        };
        if self.on_chart_sheet() || lines.is_none() && !self.selectable(at) {
            return false;
        }
        let live = last.take().filter(|p| p.stands(buffer));
        let anchor = match &live {
            Some(p) if reach == Reach::Extend && p.sheet == self.sheet && p.lines == lines => {
                p.anchor
            }
            None if reach == Reach::Extend && lines.is_none() => {
                self.picked_in(buffer, home).unwrap_or(self.active)
            }
            _ => at,
        };
        let reference = self.reference_to(style, home, anchor, at, lines);
        let separator = self.formula_locale.list_separator();
        let (place, lead, first) = match &live {
            Some(p) if reach == Reach::Add => {
                (p.span.end..p.span.end, separator.to_string(), Some(p.first))
            }
            Some(p) => (p.span.clone(), String::new(), Some(p.first)),
            None => {
                let (place, lead) = landing(buffer, style, separator);
                (place, lead.to_owned(), None)
            }
        };
        let start = place.start + lead.len();
        // A drag is one step to undo.
        if reach != Reach::Extend || live.is_none() {
            buffer.end_step();
        }
        buffer.replace(place, &format!("{lead}{reference}"));
        *last = Some(RangePick {
            text: buffer.text().to_owned(),
            first: first.unwrap_or(start),
            span: start..start + reference.len(),
            sheet: self.sheet,
            anchor,
            extent: at,
            lines,
        });
        true
    }

    /// An arrow in the box: picks the next cell from what was picked last,
    /// from the reference the box holds selected, or from the active cell;
    /// with `jump` the next edge of the data. Gives the cell gone to, for
    /// it to be scrolled into view.
    #[allow(clippy::too_many_arguments)]
    pub fn pick_step(
        &self,
        last: &mut Option<RangePick>,
        buffer: &mut TextBuffer,
        style: BoxStyle,
        home: Home,
        dir: Direction,
        extend: bool,
        jump: bool,
    ) -> Option<CellRef> {
        if self.on_chart_sheet() {
            return None;
        }
        let from = match last {
            Some(p) if p.stands(buffer) && p.sheet == self.sheet => p.extent,
            _ => self.picked_in(buffer, home).unwrap_or(self.active),
        };
        let dir = self.turned(dir);
        let back = matches!(dir, Direction::Up | Direction::Left);
        let to = if jump {
            let to = self.book.jump(self.sheet, from, dir);
            CellRef::new(
                self.nearest_visible(Axis::Rows, to.row, back),
                self.nearest_visible(Axis::Cols, to.col, back),
            )
        } else {
            let (rows, cols) = dir.delta();
            // Out of a merged cell from its edge, in the line it was come
            // to in.
            let mut from = from;
            if let Some(m) = self.merge_at(from) {
                let edge = if back { m.start } else { m.end };
                match rows {
                    0 => from.col = edge.col,
                    _ => from.row = edge.row,
                }
            }
            CellRef::new(
                self.book
                    .step_visible(self.sheet, Axis::Rows, from.row, rows),
                self.book
                    .step_visible(self.sheet, Axis::Cols, from.col, cols),
            )
        };
        let reach = if extend { Reach::Extend } else { Reach::New };
        // Extending keeps the lines a header picked whole.
        let picked = match last {
            Some(p) if extend && p.stands(buffer) => match p.lines {
                Some(Axis::Rows) => Picked::Row(to.row),
                Some(Axis::Cols) => Picked::Column(to.col),
                None => Picked::Cell(to),
            },
            _ => Picked::Cell(to),
        };
        self.pick_reference(last, buffer, style, home, picked, reach)
            .then_some(to)
    }

    /// The first cell of the reference a box holds selected whole, when it
    /// is on the sheet shown.
    fn picked_in(&self, buffer: &TextBuffer, home: Home) -> Option<CellRef> {
        if buffer.selection() != Some(0..buffer.text().len()) {
            return None;
        }
        let (sheet, range) = self.references_in(buffer.text(), home).into_iter().next()?;
        (sheet == self.sheet).then_some(range.start)
    }

    /// The cells the references in `text` name, for the grid to outline:
    /// what a box shows, with or without its `=`.
    pub fn references_in(&self, text: &str, home: Home) -> Vec<(SheetId, CellRange)> {
        let typed = text.strip_prefix('=').unwrap_or(text);
        let a1 = self.typed_in_a1_at(typed, home.1);
        self.formula_locale
            .reference_spans(&a1)
            .into_iter()
            .filter_map(|r| {
                let sheet = match r.sheet {
                    Some(name) => self.book.sheet_by_name(&name)?,
                    None => home.0,
                };
                Some((sheet, r.range))
            })
            .collect()
    }

    /// The reference to the cells from `anchor` to `extent` of the sheet
    /// shown, as `style` writes it in the workbook's own reference style.
    fn reference_to(
        &self,
        style: BoxStyle,
        home: Home,
        anchor: CellRef,
        extent: CellRef,
        lines: Option<Axis>,
    ) -> String {
        // A merged cell is its first one, and a range takes in those it
        // touches.
        let merged = self.merge_at(anchor).filter(|m| m.contains(extent));
        let range = match (lines, merged) {
            (Some(_), _) => CellRange::new(anchor, extent),
            (None, Some(m)) => CellRange::single(m.start),
            (None, None) => self.selected(anchor, extent),
        };
        let sign = if style.relative { "" } else { "$" };
        let column = |col: u32| format!("{sign}{}", zcel_core::column_name(col));
        let row = |row: u32| format!("{sign}{}", row + 1);
        let cells = match style.lines.or(lines) {
            Some(Axis::Cols) => format!("{}:{}", column(range.start.col), column(range.end.col)),
            Some(Axis::Rows) => format!("{}:{}", row(range.start.row), row(range.end.row)),
            None => {
                let cell = |at: CellRef| format!("{}{}", column(at.col), row(at.row));
                if range.is_single() {
                    cell(range.start)
                } else {
                    format!("{}:{}", cell(range.start), cell(range.end))
                }
            }
        };
        let cells = if self.is_r1c1() {
            to_r1c1(&cells, home.1)
        } else {
            cells
        };
        if style.named || self.sheet != home.0 {
            let name = self.book.sheet_name(self.sheet);
            format!("{}!{cells}", zcel_core::formula::quote_sheet_name(name))
        } else {
            cells
        }
    }

    /// F4 in a box: cycles the `$` signs of the references picked last or
    /// selected, or else of the one at the caret. False when there is
    /// none.
    pub fn cycle_picked(
        &self,
        last: &mut Option<RangePick>,
        buffer: &mut TextBuffer,
        home: Home,
    ) -> bool {
        let live = last.take().filter(|p| p.stands(buffer));
        let reach = match &live {
            Some(p) => Some(p.first..p.span.end),
            None => buffer.selection(),
        };
        let skip = usize::from(buffer.text().starts_with('='));
        let mut text = buffer.text().to_owned();
        let before = text.len();
        let caret = match reach {
            None => {
                let at = buffer.cursor().saturating_sub(skip);
                let Some((out, caret)) = self.cycled(&text[skip..], at, home.1) else {
                    return false;
                };
                text.replace_range(skip.., &out);
                caret + skip
            }
            Some(reach) => {
                let ends: Vec<usize> = self
                    .reference_places(&text[skip..], home.1)
                    .into_iter()
                    .map(|r| r.start + skip..r.end + skip)
                    .filter(|r| r.start < reach.end && r.end > reach.start)
                    .map(|r| r.end)
                    .collect();
                if ends.is_empty() {
                    return false;
                }
                // From the last on, so that the places before stay.
                for end in ends.into_iter().rev() {
                    if let Some((out, _)) = self.cycled(&text[skip..], end - skip, home.1) {
                        text.replace_range(skip.., &out);
                    }
                }
                (reach.end + text.len()).saturating_sub(before)
            }
        };
        buffer.rewrite(text, caret);
        // What was picked can still be taken on from.
        if let Some(mut p) = live {
            let places = self.reference_places(&buffer.text()[skip..], home.1);
            if let Some(r) = places.into_iter().rfind(|r| r.end + skip <= caret) {
                p.text = buffer.text().to_owned();
                p.span = r.start + skip..caret;
                *last = Some(p);
            }
        }
        true
    }

    /// Where the references of `src`, a formula without its `=`, were
    /// typed.
    fn reference_places(&self, src: &str, at: CellRef) -> Vec<Range<usize>> {
        let a1 = self.is_r1c1().then(|| A1Text::of(src, at));
        let place = |p: usize| a1.as_ref().map_or(p, |a1| a1.typed_place(p));
        self.formula_locale
            .reference_spans(a1.as_ref().map_or(src, |a1| &a1.text))
            .into_iter()
            .map(|r| place(r.span.start)..place(r.span.end))
            .collect()
    }

    /// `src`, a formula of the cell `at` without its `=`, with the `$`
    /// signs of the reference at `cursor` cycled, and where the caret goes
    /// then. In R1C1 a reference goes round the same way: `RC[1]`, `R1C2`,
    /// `R1C[1]`, `RC2`.
    pub(super) fn cycled(&self, src: &str, cursor: usize, at: CellRef) -> Option<(String, usize)> {
        if !self.is_r1c1() {
            return self.formula_locale.toggle_absolute(src, cursor);
        }
        let a1 = A1Text::of(src, at);
        let (typed_at, a1_at) = a1.reference_at(cursor)?;
        let (toggled, _) = self.formula_locale.toggle_absolute(&a1.text, a1_at.end)?;
        // Only the reference changed: what follows it is as long as it was.
        let end = toggled.len() - (a1.text.len() - a1_at.end);
        let reference = to_r1c1(&toggled[a1_at.start..end], at);
        let caret = typed_at.start + reference.len();
        let text = format!(
            "{}{reference}{}",
            &src[..typed_at.start],
            &src[typed_at.end..]
        );
        Some((text, caret))
    }

    /// Shows a sheet for cells to be picked on it, or the dialog's own
    /// again. The group of sheets selected stays as it is.
    pub fn show_for_picking(&mut self, sheet: SheetId) {
        let group = self.group.clone();
        self.switch_sheet(sheet);
        self.group = group;
    }

    /// Scrolls the sheet shown the least that shows `cell`.
    pub fn show_cell(&mut self, cell: CellRef) {
        self.reveal(Some(cell.row), Some(cell.col));
    }

    /// Where the references of a dialog's box are counted from: the active
    /// cell, or the one the formula being typed belongs to.
    pub fn pick_home(&self) -> Home {
        self.editor
            .as_ref()
            .map_or((self.sheet, self.active), |e| e.home)
    }

    /// How a dialog's boxes write formulas and references, the relative
    /// ones counted from `at`.
    pub fn writing_at(&self, at: CellRef) -> Writing {
        Writing {
            locale: self.formula_locale,
            r1c1: self.is_r1c1().then_some(at),
        }
    }

    /// [`Self::writing_at`] the active cell.
    pub fn writing(&self) -> Writing {
        self.writing_at(self.pick_home().1)
    }

    /// The reference typed in a dialog's box, in A1 and in the form
    /// formulas are kept in.
    pub fn typed_reference(&self, typed: &str) -> String {
        self.writing().typed(typed)
    }

    /// [`Self::typed_reference`] without its `=`, which a box that takes
    /// no formula may still be given.
    pub fn typed_range(&self, typed: &str) -> String {
        let typed = typed.trim();
        self.typed_reference(typed.strip_prefix('=').unwrap_or(typed))
    }

    /// A reference in A1 as a dialog's box shows it.
    pub fn shown_reference(&self, reference: &str) -> String {
        self.writing().shown(reference)
    }
}

/// How formulas are shown and typed: in the workbook's reference style and
/// the formula language. A dialog keeps it and needs no more of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Writing {
    pub locale: FormulaLocale,
    /// In R1C1, the cell relative references are counted from.
    r1c1: Option<CellRef>,
}

impl Writing {
    /// A1, in `locale`.
    pub const fn a1(locale: FormulaLocale) -> Self {
        Self { locale, r1c1: None }
    }

    /// Whether formulas are written as they are kept.
    pub fn is_plain(self) -> bool {
        self.r1c1.is_none() && self.locale.is_invariant()
    }

    /// `formula`, in A1 and the form formulas are kept in and with or
    /// without its `=`, as it is shown.
    pub fn shown(self, formula: &str) -> String {
        let styled = match self.r1c1 {
            Some(at) => to_r1c1(formula, at).into(),
            None => Cow::Borrowed(formula),
        };
        match styled.starts_with('=') {
            true => self.locale.localize_input(&styled).into_owned(),
            false => self.locale.localize_input(&format!("={styled}"))[1..].to_owned(),
        }
    }

    /// What was typed for a formula, the other way round.
    pub fn typed(self, typed: &str) -> String {
        let a1 = match self.r1c1 {
            Some(at) => from_r1c1(typed, at).into(),
            None => Cow::Borrowed(typed),
        };
        match a1.starts_with('=') {
            true => self.locale.delocalize_input(&a1).into_owned(),
            false => self.locale.delocalize_input(&format!("={a1}"))[1..].to_owned(),
        }
    }

    /// An entry as it is shown: a formula as [`Self::shown`] has it, and
    /// anything else as the language writes it.
    pub fn shown_entry(self, entry: &str) -> String {
        match entry.starts_with('=') {
            true => self.shown(entry),
            false => self.locale.localize_input(entry).into_owned(),
        }
    }

    /// What was typed for an entry, the other way round.
    pub fn typed_entry(self, typed: &str) -> String {
        match typed.starts_with('=') {
            true => self.typed(typed),
            false => self.locale.delocalize_input(typed).into_owned(),
        }
    }
}

/// Where what is picked goes in a text nothing was picked for yet, and
/// what is written before it.
fn landing(buffer: &TextBuffer, style: BoxStyle, separator: char) -> (Range<usize>, &'static str) {
    let text = buffer.text();
    let whole = (0..text.len(), if style.equals { "=" } else { "" });
    if let Some(selected) = buffer.selection() {
        // Selected from its start, the `=` goes with it.
        return match selected.start {
            0 => (selected, whole.1),
            _ => (selected, ""),
        };
    }
    let before = text[..buffer.cursor()].trim_end();
    let goes_on = before.ends_with(separator)
        || before.ends_with(['=', '+', '-', '*', '/', '^', '&', '<', '>', '(', '{', ':']);
    let at = buffer.cursor()..buffer.cursor();
    match style.formula {
        // A list typed out, a number or a text is no formula to go on with.
        true if style.equals && !text.starts_with('=') => whole,
        true if before.is_empty() => whole,
        true if goes_on => (at, ""),
        true => (at, "+"),
        false if before.ends_with(separator) => (at, ""),
        false => whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(400., 800.);
        s
    }

    struct Typed {
        last: Option<RangePick>,
        text: TextBuffer,
        style: BoxStyle,
        home: Home,
    }

    impl Typed {
        fn new(s: &GridState, style: BoxStyle, text: &str) -> Self {
            let mut text = TextBuffer::new(text);
            text.select_all();
            Self {
                last: None,
                text,
                style,
                home: (s.sheet(), s.active()),
            }
        }

        fn pick(&mut self, s: &GridState, picked: Picked, reach: Reach) -> String {
            let (last, text) = (&mut self.last, &mut self.text);
            s.pick_reference(last, text, self.style, self.home, picked, reach);
            self.text.text().to_owned()
        }

        fn cell(&mut self, s: &GridState, cell: &str, reach: Reach) -> String {
            self.pick(s, Picked::Cell(at(cell)), reach)
        }

        fn step(&mut self, s: &GridState, dir: Direction, extend: bool, jump: bool) -> String {
            let (last, text) = (&mut self.last, &mut self.text);
            s.pick_step(last, text, self.style, self.home, dir, extend, jump);
            self.text.text().to_owned()
        }

        fn f4(&mut self, s: &GridState) -> String {
            s.cycle_picked(&mut self.last, &mut self.text, self.home);
            self.text.text().to_owned()
        }
    }

    /// What Excel wrote into its boxes for the same presses.
    #[test]
    fn presses_shift_and_ctrl_write_what_excel_writes() {
        let mut s = state();
        s.select(at("B3"), false);
        let mut b = Typed::new(&s, BoxStyle::FORMULA.named(), "=Sheet1!$B$3");
        assert_eq!(b.cell(&s, "C4", Reach::New), "=Sheet1!$C$4");
        assert_eq!(b.cell(&s, "C5", Reach::Extend), "=Sheet1!$C$4:$C$5");
        assert_eq!(
            b.cell(&s, "G2", Reach::Add),
            "=Sheet1!$C$4:$C$5,Sheet1!$G$2"
        );
        assert_eq!(b.f4(&s), "=Sheet1!C$4:C$5,Sheet1!G$2");
        assert_eq!(b.f4(&s), "=Sheet1!$C4:$C5,Sheet1!$G2");
        // A new press takes the place of the area picked last.
        assert_eq!(
            b.cell(&s, "A1", Reach::Extend),
            "=Sheet1!$C4:$C5,Sheet1!$A$1:$G$2"
        );

        let mut b = Typed::new(&s, BoxStyle::CELLS, "E1");
        assert_eq!(b.cell(&s, "C4", Reach::New), "$C$4");
        assert_eq!(b.cell(&s, "G2", Reach::Add), "$C$4,$G$2");
        let mut b = Typed::new(&s, BoxStyle::FORMULA, "=$A$2:$A$4");
        assert_eq!(b.step(&s, Direction::Down, false, false), "=$A$3");
        assert_eq!(b.pick(&s, Picked::Column(2), Reach::New), "=$C:$C");
        assert_eq!(b.pick(&s, Picked::Column(3), Reach::Extend), "=$C:$D");
        assert_eq!(b.pick(&s, Picked::Row(3), Reach::New), "=$4:$4");
        let titles = BoxStyle {
            lines: Some(Axis::Rows),
            ..BoxStyle::CELLS
        };
        let mut b = Typed::new(&s, titles, "");
        assert_eq!(b.cell(&s, "C4", Reach::New), "$4:$4");
        assert_eq!(b.cell(&s, "A5", Reach::Extend), "$4:$5");
    }

    #[test]
    fn a_formula_goes_on_with_what_is_picked() {
        let mut s = state();
        s.select(at("B3"), false);
        let typed = |text: &str| {
            let mut b = Typed::new(&s, BoxStyle::FORMULA.named(), "");
            b.text = TextBuffer::new(text);
            b.text.move_end();
            b
        };
        let mut b = typed("=A1+");
        assert_eq!(b.step(&s, Direction::Down, false, false), "=A1+Sheet1!$B$4");
        assert_eq!(b.step(&s, Direction::Down, false, false), "=A1+Sheet1!$B$5");
        b.text.insert("*2");
        assert_eq!(
            b.cell(&s, "C4", Reach::New),
            "=A1+Sheet1!$B$5*2+Sheet1!$C$4"
        );
        let mut b = typed("=A1>5");
        assert_eq!(b.cell(&s, "C4", Reach::New), "=A1>5+Sheet1!$C$4");
        // Undo takes back what was picked.
        assert!(b.text.undo());
        assert_eq!(b.text.text(), "=A1>5");
        // A list typed out is no formula.
        let mut b = typed("Yes,No");
        assert_eq!(b.cell(&s, "C4", Reach::New), "=Sheet1!$C$4");
        let mut b = Typed::new(&s, BoxStyle::FORMULA.relative(), "");
        assert_eq!(b.cell(&s, "C4", Reach::New), "=C4");
    }

    #[test]
    fn arrows_extend_jump_and_pass_hidden_lines() {
        let mut s = state();
        for cell in ["C4", "C5", "C6"] {
            s.set_cell(at(cell), "1").unwrap();
        }
        s.select(at("C4"), false);
        let mut b = Typed::new(&s, BoxStyle::CELLS, "");
        assert_eq!(b.step(&s, Direction::Down, true, false), "$C$4:$C$5");
        assert_eq!(b.step(&s, Direction::Right, true, false), "$C$4:$D$5");
        assert_eq!(b.step(&s, Direction::Left, false, false), "$C$5");
        assert_eq!(b.step(&s, Direction::Down, true, true), "$C$5:$C$6");
        s.select_rows(5, false);
        s.hide_lines(Axis::Rows).unwrap();
        let mut b = Typed::new(&s, BoxStyle::CELLS, "$C$5");
        assert_eq!(b.step(&s, Direction::Down, false, false), "$C$7");
    }

    /// As Excel wrote them, H10 to I11 being one cell.
    #[test]
    fn a_merged_cell_is_picked_as_one() {
        let mut s = state();
        s.select(at("H10"), false);
        s.select(at("I11"), true);
        s.merge_cells(crate::state::MergeKind::Merge).unwrap();
        s.select(at("G5"), false);
        let mut b = Typed::new(&s, BoxStyle::FORMULA, "=$A$2:$A$4");
        let (right, down) = (Direction::Right, Direction::Down);
        assert_eq!(b.cell(&s, "H10", Reach::New), "=$H$10");
        assert_eq!(b.step(&s, right, false, false), "=$J$10");
        assert_eq!(b.cell(&s, "I11", Reach::New), "=$H$10");
        assert_eq!(b.step(&s, down, false, false), "=$I$12");
        assert_eq!(b.cell(&s, "G11", Reach::New), "=$G$11");
        assert_eq!(b.step(&s, right, false, false), "=$H$10");
        assert_eq!(b.cell(&s, "G10", Reach::New), "=$G$10");
        assert_eq!(b.step(&s, right, true, false), "=$G$10:$I$11");
        assert_eq!(b.cell(&s, "H10", Reach::New), "=$H$10");
        assert_eq!(b.step(&s, right, true, false), "=$H$10:$J$11");
        assert_eq!(b.cell(&s, "J11", Reach::New), "=$J$11");
        assert_eq!(b.step(&s, Direction::Left, false, false), "=$H$10");
        assert_eq!(b.step(&s, Direction::Left, false, false), "=$G$11");
    }

    #[test]
    fn another_sheet_is_named_and_the_group_and_selection_stay() {
        let mut s = state();
        let home = s.sheet();
        s.add_sheet();
        let other = s.sheet();
        s.switch_sheet(home);
        s.select(at("B2"), false);
        s.group_all_sheets();
        let group = s.grouped_sheets();
        let mut b = Typed::new(&s, BoxStyle::CELLS, "");
        s.show_for_picking(other);
        assert_eq!(b.step(&s, Direction::Down, false, false), "Sheet2!$A$2");
        s.show_for_picking(home);
        assert_eq!((s.sheet(), s.active()), (home, at("B2")));
        assert_eq!(s.grouped_sheets(), group);
        assert_eq!(b.cell(&s, "A1", Reach::Add), "Sheet2!$A$2,$A$1");
        let found = s.references_in(b.text.text(), b.home);
        assert_eq!(
            found,
            [
                (other, CellRange::single(at("A2"))),
                (home, CellRange::single(at("A1")))
            ]
        );
    }

    #[test]
    fn r1c1_and_the_formula_language_are_written_and_read() {
        let mut s = state();
        s.set_formula_locale(FormulaLocale::from_tag("de-DE").unwrap());
        s.select(at("B3"), false);
        s.set_book_settings(crate::state::BookSettings {
            style: zcel_core::RefStyle::R1C1,
            ..s.book_settings()
        });
        let mut b = Typed::new(&s, BoxStyle::CELLS, "");
        assert_eq!(b.cell(&s, "C4", Reach::New), "R4C3");
        assert_eq!(b.cell(&s, "C5", Reach::Extend), "R4C3:R5C3");
        assert_eq!(b.cell(&s, "G2", Reach::Add), "R4C3:R5C3;R2C7");
        assert_eq!(b.f4(&s), "R4C[1]:R5C[1];R2C[5]");
        assert_eq!(s.references_in(b.text.text(), b.home).len(), 2);
        let mut b = Typed::new(&s, BoxStyle::FORMULA.relative(), "");
        assert_eq!(b.cell(&s, "C4", Reach::New), "=R[1]C[1]");
        assert_eq!(s.typed_reference("=R[1]C[1]"), "=C4");
        assert_eq!(s.typed_reference("R4C3:R5C3"), "$C$4:$C$5");
        assert_eq!(s.shown_reference("$C$4:$C$5"), "R4C3:R5C3");
        assert_eq!(s.shown_reference("=SUM(C4,1.5)"), "=SUMME(R[1]C[1];1,5)");
        assert_eq!(s.typed_reference("=SUMME(R[1]C[1];1,5)"), "=SUM(C4,1.5)");
    }

    #[test]
    fn a_protected_sheet_gives_the_cells_that_may_be_selected() {
        let mut s = state();
        let protection = zcel_core::SheetProtection {
            select_locked_cells: false,
            select_unlocked_cells: false,
            ..Default::default()
        };
        s.protect_sheet(protection, "");
        let mut b = Typed::new(&s, BoxStyle::CELLS, "E1");
        assert_eq!(b.cell(&s, "C4", Reach::New), "E1");
    }

    /// What is written is read back as the same cells, whatever the sheet
    /// is called, in both reference styles.
    #[test]
    fn any_sheet_name_is_written_so_that_it_is_read() {
        for r1c1 in [false, true] {
            let mut s = state();
            if r1c1 {
                s.set_book_settings(crate::state::BookSettings {
                    style: zcel_core::RefStyle::R1C1,
                    ..s.book_settings()
                });
            }
            let home = (s.sheet(), at("B3"));
            for name in [
                "It's 1st",
                "\u{65e5}\u{672c}",
                "\u{c9}t\u{e9} 1",
                "R1C1",
                "A1",
                "RC",
                "2026",
                "a-b",
                "a,b;c",
                "TRUE",
                "x!y",
            ] {
                let sheet = s.book.add_sheet(Some(name), None).unwrap();
                s.show_for_picking(sheet);
                for style in [BoxStyle::CELLS, BoxStyle::FORMULA, BoxStyle::REFERENCE] {
                    let mut b = Typed::new(&s, style, "");
                    b.home = home;
                    b.cell(&s, "C4", Reach::New);
                    b.cell(&s, "D5", Reach::Extend);
                    b.cell(&s, "F7", Reach::Add);
                    let cells = CellRange::new(at("C4"), at("D5"));
                    let read = s.references_in(b.text.text(), home);
                    let picked = [(sheet, cells), (sheet, CellRange::single(at("F7")))];
                    assert_eq!(read, picked, "{name}: {}", b.text.text());
                    b.f4(&s);
                    let read = s.references_in(b.text.text(), home);
                    assert_eq!(read, picked, "{name}: {}", b.text.text());
                }
            }
        }
    }
}
