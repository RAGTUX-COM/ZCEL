//! Hyperlinks on cells: a web address, a file or mail link, or a place in
//! the workbook. A link covers a block of cells, as in files; the blocks
//! of a sheet never overlap. The HYPERLINK function makes a link too, from
//! its first argument, without being stored here.

use super::{Book, Grid, validation::subtract};
use crate::formula::{self, Expr};
use crate::{Axis, CellRange, CellRef, CellValue, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

/// Where a hyperlink goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// Something outside the workbook: a web page, a mail address, a file.
    Url(String),
    /// Cells in this workbook, as a reference (`Sheet2!A1`, `'Q1 Data'!B2:C4`)
    /// or a defined name.
    Location(String),
}

impl LinkTarget {
    /// The target as typed into a link dialog or a HYPERLINK formula: a
    /// `#` prefix or a reference to cells means a place in the workbook,
    /// anything else an address outside it. A bare `www.` address gets
    /// its scheme.
    pub fn parse(text: &str) -> Self {
        let text = text.trim();
        if let Some(location) = text.strip_prefix('#') {
            return Self::Location(location.to_owned());
        }
        if text.contains('!') && formula::parse_with(text, &|_| Some(SheetId(0))).is_ok() {
            return Self::Location(text.to_owned());
        }
        if text.starts_with("www.") {
            return Self::Url(format!("https://{text}"));
        }
        if !text.contains("://")
            && !text.starts_with("mailto:")
            && text.contains('@')
            && !text.contains(' ')
        {
            return Self::Url(format!("mailto:{text}"));
        }
        Self::Url(text.to_owned())
    }

    /// The target as text: a location keeps its `#`, as HYPERLINK writes it.
    pub fn address(&self) -> String {
        match self {
            Self::Url(url) => url.clone(),
            Self::Location(location) => format!("#{location}"),
        }
    }
}

/// A link on cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hyperlink {
    pub target: LinkTarget,
    /// Text shown when the pointer rests on the cells.
    pub tooltip: Option<String>,
}

impl Hyperlink {
    pub fn new(target: LinkTarget) -> Self {
        Self {
            target,
            tooltip: None,
        }
    }

    pub fn to(address: &str) -> Self {
        Self::new(LinkTarget::parse(address))
    }
}

/// Every sheet's links, kept to undo a change to them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkSnapshot(Vec<(SheetId, Vec<(CellRange, Hyperlink)>)>);

impl LinkSnapshot {
    /// The links `sheet` had.
    pub fn of(&self, sheet: SheetId) -> &[(CellRange, Hyperlink)] {
        self.0
            .iter()
            .find(|(s, _)| *s == sheet)
            .map_or(&[], |(_, links)| links.as_slice())
    }
}

impl Book {
    /// The links of a sheet, each with the cells it covers, in no
    /// particular order.
    pub fn hyperlinks(&self, sheet: SheetId) -> &[(CellRange, Hyperlink)] {
        self.grid(sheet).map_or(&[], |g| g.links.as_slice())
    }

    /// The link stored on a cell, if any. See [`Book::link_target`] for
    /// the one a HYPERLINK formula gives.
    pub fn hyperlink_at(&self, sheet: SheetId, at: CellRef) -> Option<&Hyperlink> {
        self.grid(sheet)?.links.first_at(at).map(|(_, link)| link)
    }

    /// Puts `link` on the cells of `range`, taking them out of any other
    /// link.
    pub fn set_hyperlink(&mut self, sheet: SheetId, range: CellRange, link: Hyperlink) {
        self.clear_hyperlink(sheet, range);
        if let Some(grid) = self.grid_mut(sheet) {
            grid.links.push((range, link));
        }
    }

    /// Takes the cells of `range` out of every link.
    pub fn clear_hyperlink(&mut self, sheet: SheetId, range: CellRange) {
        if let Some(grid) = self.grid_mut(sheet) {
            // Left alone when nothing is cut, so the links' index is kept.
            if !grid
                .links
                .iter()
                .any(|(r, _)| r.intersection(&range).is_some())
            {
                return;
            }
            grid.links = std::mem::take(&mut grid.links)
                .into_iter()
                .flat_map(|(r, link)| {
                    subtract(r, &range)
                        .into_iter()
                        .map(move |part| (part, link.clone()))
                })
                .collect();
        }
    }

    /// Where a click on the cell goes: its stored link, or the first
    /// argument of the HYPERLINK formula it holds.
    pub fn link_target(&self, sheet: SheetId, at: CellRef) -> Option<LinkTarget> {
        if let Some(link) = self.hyperlink_at(sheet, at) {
            return Some(link.target.clone());
        }
        let cell = self.cell(super::Addr { sheet, at })?;
        let expr = cell.formula()?.expr();
        let Expr::Call(name, args) = &*expr else {
            return None;
        };
        if name != "HYPERLINK" {
            return None;
        }
        match formula::evaluate(args.first()?, self, sheet) {
            CellValue::Text(text) if !text.is_empty() => Some(LinkTarget::parse(&text)),
            CellValue::Number(n) => Some(LinkTarget::Url(crate::value::format_general(n))),
            _ => None,
        }
    }

    /// Every sheet's links, to put back with [`Book::restore_hyperlinks`].
    pub fn link_snapshot(&self) -> LinkSnapshot {
        LinkSnapshot(
            self.sheets
                .iter()
                .map(|s| (s.id, s.grid.links.to_vec()))
                .collect(),
        )
    }

    /// Puts back links from a snapshot, returning the ones they replaced.
    pub fn restore_hyperlinks(&mut self, snapshot: LinkSnapshot) -> LinkSnapshot {
        let current = self.link_snapshot();
        for (sheet, links) in snapshot.0 {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.links = links.into();
            }
        }
        current
    }

    /// The links on the cells of `range`, each cut to them, for a copy.
    pub fn links_in(&self, sheet: SheetId, range: CellRange) -> Vec<(CellRange, Hyperlink)> {
        self.hyperlinks(sheet)
            .iter()
            .filter_map(|(r, link)| Some((r.intersection(&range)?, link.clone())))
            .collect()
    }

    /// Pastes `links` (copied with [`Book::links_in`]) into `dest`, once
    /// for each of `offsets` (rows and columns from where each was), cut
    /// to `dest`; copies of one link that meet make one link, as Excel
    /// makes them. As Excel's Paste and fills do, every link with a cell
    /// in `dest` goes first, whole, even where it reaches beyond `dest`;
    /// with `skip_blanks` only those a pasted link lands on go. Links with
    /// a cell in `keep` (a fill's source) stay, but for the cells pasted
    /// on.
    pub fn paste_links(
        &mut self,
        sheet: SheetId,
        dest: CellRange,
        links: &[(CellRange, Hyperlink)],
        offsets: &[(i64, i64)],
        skip_blanks: bool,
        keep: Option<CellRange>,
    ) {
        let placed: Vec<(CellRange, Hyperlink)> = links
            .iter()
            .flat_map(|(r, link)| {
                let copies = offsets
                    .iter()
                    .filter_map(|&by| moved_within(*r, by, dest))
                    .collect();
                joined(copies).into_iter().map(move |r| (r, link.clone()))
            })
            .collect();
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let hit = |r: &CellRange| {
            if skip_blanks {
                placed.iter().any(|(p, _)| p.intersection(r).is_some())
            } else {
                dest.intersection(r).is_some()
            }
        };
        let kept = |r: &CellRange| keep.is_some_and(|k| k.intersection(r).is_some());
        if placed.is_empty() && !grid.links.iter().any(|(r, _)| hit(r) && !kept(r)) {
            return;
        }
        let mut all: Vec<(CellRange, Hyperlink)> = std::mem::take(&mut grid.links)
            .into_iter()
            .filter(|(r, _)| kept(r) || !hit(r))
            .collect();
        for (range, link) in placed {
            place(&mut all, range, link);
        }
        grid.links = all.into();
    }

    /// Moves the links wholly inside `source` on `from` to the same place
    /// from `to` on `onto`, as a cut and paste does in Excel: a link
    /// reaching out of the cut cells stays where it is, and the links
    /// wholly inside the cells pasted on go first.
    pub fn move_links(&mut self, from: SheetId, source: CellRange, onto: SheetId, to: CellRef) {
        let by = (
            i64::from(to.row) - i64::from(source.start.row),
            i64::from(to.col) - i64::from(source.start.col),
        );
        let Some(dest) = moved_within(source, by, sheet_range()) else {
            return;
        };
        let inside =
            |area: CellRange, r: &CellRange| area.contains(r.start) && area.contains(r.end);
        let mut moved = Vec::new();
        if let Some(grid) = self.grid_mut(from)
            && grid.links.iter().any(|(r, _)| inside(source, r))
        {
            let (taken, left): (Vec<_>, Vec<_>) = std::mem::take(&mut grid.links)
                .into_iter()
                .partition(|(r, _)| inside(source, r));
            moved = taken;
            grid.links = left.into();
        }
        let Some(grid) = self.grid_mut(onto) else {
            return;
        };
        if moved.is_empty() && !grid.links.iter().any(|(r, _)| inside(dest, r)) {
            return;
        }
        let mut all: Vec<(CellRange, Hyperlink)> = std::mem::take(&mut grid.links)
            .into_iter()
            .filter(|(r, _)| !inside(dest, r))
            .collect();
        for (r, link) in moved {
            if let Some(r) = moved_within(r, by, dest) {
                place(&mut all, r, link);
            }
        }
        grid.links = all.into();
    }

    /// Takes off every link with a cell in `range`, whole, as Excel's
    /// Clear Contents does. Returns whether any went.
    pub fn remove_links_touching(&mut self, sheet: SheetId, range: CellRange) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let touches = |r: &CellRange| r.intersection(&range).is_some();
        if !grid.links.iter().any(|(r, _)| touches(r)) {
            return false;
        }
        grid.links.retain(|(r, _)| !touches(r));
        true
    }

    /// Moves links with cells inserted or deleted in some lanes, as Excel's
    /// Insert and Delete Cells do: `edit` inserts or deletes its lines in
    /// the lanes `lanes` (columns, when `edit` is of rows) alone. A link
    /// wholly in the lanes moves, grows or shrinks as it would with whole
    /// lines, or goes with the cells deleted; one reaching out of them
    /// stays where it is.
    pub fn shift_links_in_lanes(&mut self, sheet: SheetId, edit: &LineEdit, lanes: (u32, u32)) {
        let within = |r: &CellRange| {
            let (lo, hi) = match edit.axis {
                Axis::Rows => (r.start.col, r.end.col),
                Axis::Cols => (r.start.row, r.end.row),
            };
            lanes.0 <= lo && hi <= lanes.1
        };
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        if !grid
            .links
            .iter()
            .any(|(r, _)| within(r) && edit.map_range(*r) != Some(*r))
        {
            return;
        }
        let (moving, mut all): (Vec<_>, Vec<_>) = std::mem::take(&mut grid.links)
            .into_iter()
            .partition(|(r, _)| within(r));
        for (r, link) in moving {
            if let Some(r) = edit.map_range(r) {
                place(&mut all, r, link);
            }
        }
        grid.links = all.into();
    }

    /// Locations that named the sheet `old` now name `new` (or lose the
    /// sheet, for a deleted one).
    pub(super) fn rename_sheet_in_links(&mut self, old: &str, new: Option<&str>) {
        for data in &mut self.sheets {
            for (_, link) in &mut data.grid.links {
                if let LinkTarget::Location(location) = &mut link.target {
                    *location = formula::rename_sheet_references(location, old, new);
                }
            }
        }
    }
}

/// Every cell of a sheet.
fn sheet_range() -> CellRange {
    CellRange::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1))
}

/// `range` moved by `by` (rows, columns) and cut to `within`, if any of it
/// is left.
fn moved_within(range: CellRange, by: (i64, i64), within: CellRange) -> Option<CellRange> {
    let (w, e) = (within.start, within.end);
    let span = |lo: u32, hi: u32, by: i64, min: u32, max: u32| {
        let (lo, hi) = (i64::from(lo) + by, i64::from(hi) + by);
        let (min, max) = (i64::from(min), i64::from(max));
        // Both within u32 once clamped to `min..=max`.
        (hi >= min && lo <= max).then(|| (lo.max(min) as u32, hi.min(max) as u32))
    };
    let (r0, r1) = span(range.start.row, range.end.row, by.0, w.row, e.row)?;
    let (c0, c1) = span(range.start.col, range.end.col, by.1, w.col, e.col)?;
    Some(CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1)))
}

/// Ranges that meet along a whole side joined into one, down the columns
/// and then across the rows.
fn joined(mut parts: Vec<CellRange>) -> Vec<CellRange> {
    fn join(parts: &mut Vec<CellRange>, down: bool) {
        let key = |r: &CellRange| {
            if down {
                (r.start.col, r.end.col, r.start.row)
            } else {
                (r.start.row, r.end.row, r.start.col)
            }
        };
        parts.sort_unstable_by_key(key);
        let mut out: Vec<CellRange> = Vec::with_capacity(parts.len());
        for r in parts.drain(..) {
            if let Some(last) = out.last_mut() {
                let meets = if down {
                    (last.start.col, last.end.col) == (r.start.col, r.end.col)
                        && last.end.row + 1 == r.start.row
                } else {
                    (last.start.row, last.end.row) == (r.start.row, r.end.row)
                        && last.end.col + 1 == r.start.col
                };
                if meets {
                    last.end = r.end;
                    continue;
                }
            }
            out.push(r);
        }
        *parts = out;
    }
    join(&mut parts, true);
    join(&mut parts, false);
    parts
}

/// Puts `link` on `range` in `links`, taking its cells out of the others.
fn place(links: &mut Vec<(CellRange, Hyperlink)>, range: CellRange, link: Hyperlink) {
    if links.iter().any(|(r, _)| r.intersection(&range).is_some()) {
        *links = std::mem::take(links)
            .into_iter()
            .flat_map(|(r, l)| {
                subtract(r, &range)
                    .into_iter()
                    .map(move |part| (part, l.clone()))
            })
            .collect();
    }
    links.push((range, link));
}

/// Moves the links of a sorted range with its rows: a link in one row
/// whose columns lie in the range (`cols`) goes where its row goes
/// (`dest`, for the rows that move); one over several rows, or reaching
/// out of the range's columns, stays, as in Excel.
pub(super) fn sort_rows(
    grid: &mut Grid,
    cols: (u32, u32),
    dest: &std::collections::HashMap<u32, u32>,
) {
    let moves = |r: &CellRange| {
        r.start.row == r.end.row
            && cols.0 <= r.start.col
            && r.end.col <= cols.1
            && dest.contains_key(&r.start.row)
    };
    if !grid.links.iter().any(|(r, _)| moves(r)) {
        return;
    }
    let (moving, mut all): (Vec<_>, Vec<_>) = std::mem::take(&mut grid.links)
        .into_iter()
        .partition(|(r, _)| moves(r));
    for (r, link) in moving {
        let row = dest[&r.start.row];
        let to = CellRange::new(CellRef::new(row, r.start.col), CellRef::new(row, r.end.col));
        place(&mut all, to, link);
    }
    grid.links = all.into();
}

/// Moves a sheet's links with its rows and columns.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.links = std::mem::take(&mut grid.links)
        .into_iter()
        .filter_map(|(r, link)| Some((edit.map_range(r)?, link)))
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    #[test]
    fn targets_are_told_apart_from_what_was_typed() {
        assert_eq!(
            LinkTarget::parse("https://example.com/a?b=1"),
            LinkTarget::Url("https://example.com/a?b=1".into())
        );
        assert_eq!(
            LinkTarget::parse("www.example.com"),
            LinkTarget::Url("https://www.example.com".into())
        );
        assert_eq!(
            LinkTarget::parse("nobody@example.com"),
            LinkTarget::Url("mailto:nobody@example.com".into())
        );
        assert_eq!(
            LinkTarget::parse("#Sheet2!A1"),
            LinkTarget::Location("Sheet2!A1".into())
        );
        assert_eq!(
            LinkTarget::parse("'Q1 Data'!B2:C4"),
            LinkTarget::Location("'Q1 Data'!B2:C4".into())
        );
        assert_eq!(
            LinkTarget::parse("#Sales"),
            LinkTarget::Location("Sales".into())
        );
        assert_eq!(
            LinkTarget::parse("file:///tmp/x.pdf"),
            LinkTarget::Url("file:///tmp/x.pdf".into())
        );
        assert_eq!(
            LinkTarget::Location("Sheet2!A1".into()).address(),
            "#Sheet2!A1"
        );
    }

    /// The sheet's links as `range->host`, in order.
    fn listed(book: &Book) -> Vec<String> {
        let mut out: Vec<String> = book
            .hyperlinks(S)
            .iter()
            .map(|(r, l)| {
                let r = if r.is_single() {
                    r.start.to_string()
                } else {
                    format!("{}:{}", r.start, r.end)
                };
                let host = l.target.address();
                let host = host.trim_start_matches("https://").trim_end_matches('/');
                format!("{r}->{host}")
            })
            .collect();
        out.sort();
        out
    }

    /// A book with links to `https://host/` on the cells given, in order.
    fn linked(cells: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (cells, host) in cells {
            book.set_hyperlink(S, range(cells), Hyperlink::to(&format!("https://{host}/")));
        }
        book
    }

    // Each case below is one Excel 365 for Windows was asked over COM.
    #[test]
    fn copies_bring_links_cut_to_the_cells_and_replace_those_they_land_on_whole() {
        // A1:A2 (A1 linked) pasted on C1 over links on C1:C3: C2's goes
        // with the unlinked cell landing on it, C3's stays.
        let mut book = linked(&[("A1", "a"), ("C1", "c1"), ("C2", "c2"), ("C3", "c3")]);
        let copied = book.links_in(S, range("A1:A2"));
        book.paste_links(S, range("C1:C2"), &copied, &[(0, 2)], false, None);
        assert_eq!(listed(&book), ["A1->a", "C1->a", "C3->c3"]);

        // Part of a link copies as the part; a link the paste touches goes
        // whole, beyond the pasted cells too.
        let mut book = linked(&[("B1:B3", "b"), ("F1:F3", "f"), ("D1:E3", "d")]);
        let copied = book.links_in(S, range("A1:B2"));
        assert_eq!(copied[0].0, range("B1:B2"));
        book.paste_links(S, range("H5:I6"), &copied, &[(4, 7)], false, None);
        book.paste_links(S, range("F2"), &[], &[(0, 0)], false, None);
        let one = book.links_in(S, range("B1"));
        book.paste_links(S, range("E2"), &one, &[(1, 3)], false, None);
        assert_eq!(listed(&book), ["B1:B3->b", "E2->b", "I5:I6->b"]);

        // Tiled, each tile has its copy, and copies that meet are one
        // link, as Excel fills a link down.
        let mut book = linked(&[("A1", "a")]);
        let copied = book.links_in(S, range("A1:A2"));
        let tiles = [(0, 2), (2, 2), (4, 2)];
        book.paste_links(S, range("C1:C6"), &copied, &tiles, false, None);
        let whole = book.links_in(S, range("A1"));
        let tiles = [(0, 4), (1, 4), (2, 4)];
        book.paste_links(S, range("E1:E3"), &whole, &tiles, false, None);
        assert_eq!(
            listed(&book),
            ["A1->a", "C1->a", "C3->a", "C5->a", "E1:E3->a"]
        );

        // Skipping blanks, only the links a pasted link lands on go.
        let mut book = linked(&[("A1", "a"), ("D1:D3", "d"), ("F1:F3", "f"), ("C3", "c3")]);
        let copied = book.links_in(S, range("A1:A2"));
        book.paste_links(S, range("D2:D3"), &copied, &[(1, 3)], true, None);
        book.paste_links(S, range("C2:C3"), &[], &[(1, 2)], true, None);
        assert_eq!(listed(&book), ["A1->a", "C3->c3", "D2->a", "F1:F3->f"]);

        // A fill keeps a link reaching into its source, but for the cells
        // filled.
        let mut book = linked(&[("A1:A3", "a"), ("B2:B5", "b")]);
        let copied = book.links_in(S, range("A1"));
        let tiles = [(1, 0), (2, 0), (3, 0), (4, 0)];
        book.paste_links(S, range("A2:A5"), &copied, &tiles, false, Some(range("A1")));
        assert_eq!(listed(&book), ["A1->a", "A2:A5->a", "B2:B5->b"]);
    }

    #[test]
    fn a_cut_moves_only_the_links_wholly_inside_it_as_excel_does() {
        let mut book = linked(&[("A1", "a"), ("C2", "c2")]);
        book.move_links(S, range("A1:A2"), S, at("C1"));
        assert_eq!(listed(&book), ["C1->a"], "C2's is pasted over");

        // A link reaching out of the cut stays where it is; one wholly
        // inside moves.
        let mut book = linked(&[("B1:B3", "b")]);
        book.move_links(S, range("B2"), S, at("K2"));
        book.move_links(S, range("A2:B4"), S, at("H1"));
        assert_eq!(listed(&book), ["B1:B3->b"]);
        book.move_links(S, range("A1:E5"), S, at("A11"));
        assert_eq!(listed(&book), ["B11:B13->b"]);

        // Only the links wholly inside the cells pasted on go; the moved
        // link takes its cells out of one reaching beyond them (Excel
        // keeps both, overlapping).
        let mut book = linked(&[("A1:A2", "a"), ("D1:D3", "d"), ("E2", "e")]);
        book.move_links(S, range("A1:B2"), S, at("D2"));
        assert_eq!(listed(&book), ["D1->d", "D2:D3->a"]);

        // Cut over itself, and onto another sheet.
        let mut book = linked(&[("A1:A2", "a"), ("A3", "a3")]);
        book.move_links(S, range("A1:A2"), S, at("A2"));
        assert_eq!(listed(&book), ["A2:A3->a"]);
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.move_links(S, range("A1:A9"), other, at("D1"));
        assert!(book.hyperlinks(S).is_empty());
        assert_eq!(book.hyperlinks(other)[0].0, range("D2:D3"));
    }

    #[test]
    fn inserting_and_deleting_cells_moves_the_links_in_their_lanes() {
        // Excel keeps a link reaching out of the lane where it was, under
        // one moved onto it; here the moved one takes those cells.
        let cells = [
            ("A2", "a2"),
            ("A3", "a3"),
            ("A4:B4", "ab4"),
            ("A5:A6", "a56"),
            ("B5", "b5"),
        ];
        let mut book = linked(&cells);
        book.shift_links_in_lanes(S, &LineEdit::insert(Axis::Rows, 1, 1), (0, 0));
        assert_eq!(
            listed(&book),
            ["A3->a2", "A4->a3", "A6:A7->a56", "B4->ab4", "B5->b5"]
        );
        let mut book = linked(&cells);
        book.shift_links_in_lanes(S, &LineEdit::delete(Axis::Rows, 1, 1), (0, 0));
        assert_eq!(listed(&book), ["A2->a3", "A4:A5->a56", "B4->ab4", "B5->b5"]);

        // A link across the cells grows or shrinks.
        let mut book = linked(&[("A1:A3", "a")]);
        book.shift_links_in_lanes(S, &LineEdit::insert(Axis::Rows, 1, 1), (0, 0));
        assert_eq!(listed(&book), ["A1:A4->a"]);
        book.shift_links_in_lanes(S, &LineEdit::delete(Axis::Rows, 1, 2), (0, 0));
        assert_eq!(listed(&book), ["A1:A2->a"]);

        // Shifting right, then left, in the first row.
        let mut book = linked(&[("B1", "b1"), ("C1:C2", "c12"), ("B2", "b2")]);
        book.shift_links_in_lanes(S, &LineEdit::insert(Axis::Cols, 0, 1), (0, 0));
        assert_eq!(listed(&book), ["B2->b2", "C1->b1", "C2->c12"]);
        book.shift_links_in_lanes(S, &LineEdit::delete(Axis::Cols, 0, 2), (0, 0));
        assert_eq!(listed(&book), ["A1->b1", "B2->b2", "C2->c12"]);
    }

    #[test]
    fn clearing_contents_takes_off_every_link_it_touches_whole() {
        let mut book = linked(&[("B1:B3", "b"), ("D1", "d")]);
        assert!(book.remove_links_touching(S, range("B2")));
        assert_eq!(listed(&book), ["D1->d"]);
        assert!(!book.remove_links_touching(S, range("A1:A9")));
    }

    #[test]
    fn links_cover_blocks_that_never_overlap() {
        let mut book = Book::new();
        book.set_hyperlink(S, range("A1:B2"), Hyperlink::to("https://a.example"));
        book.set_hyperlink(S, range("B2:C3"), Hyperlink::to("https://b.example"));
        fn a(book: &Book, cell: &str) -> Option<String> {
            book.hyperlink_at(S, at(cell)).map(|l| l.target.address())
        }
        assert_eq!(a(&book, "A1").as_deref(), Some("https://a.example"));
        assert_eq!(a(&book, "B2").as_deref(), Some("https://b.example"));
        assert_eq!(a(&book, "C3").as_deref(), Some("https://b.example"));
        assert_eq!(a(&book, "D4"), None);
        let covered: usize = book
            .hyperlinks(S)
            .iter()
            .map(|(r, _)| u64::from(r.rows()) * u64::from(r.cols()))
            .sum::<u64>() as usize;
        assert_eq!(covered, 4 + 4 - 1);

        book.clear_hyperlink(S, range("B2"));
        assert_eq!(a(&book, "B2"), None);
        assert_eq!(a(&book, "A1").as_deref(), Some("https://a.example"));
        assert_eq!(a(&book, "C3").as_deref(), Some("https://b.example"));

        let before = book.link_snapshot();
        book.clear_hyperlink(S, range("A1:Z9"));
        assert!(book.hyperlinks(S).is_empty());
        book.restore_hyperlinks(before);
        assert_eq!(a(&book, "A1").as_deref(), Some("https://a.example"));
    }

    #[test]
    fn links_move_with_rows_and_follow_sheet_names() {
        let mut book = Book::new();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        book.set_hyperlink(S, range("B3"), Hyperlink::to("Data!A1"));
        book.set_hyperlink(S, range("B5"), Hyperlink::to("https://x.example"));
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.hyperlink_at(S, at("B5")).map(|l| l.target.address()),
            Some("#Data!A1".into())
        );
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 6, 1))
            .unwrap();
        assert_eq!(book.hyperlink_at(S, at("B7")), None, "deleted with its row");
        book.undo_lines(undo);
        assert_eq!(
            book.hyperlink_at(S, at("B7")).map(|l| l.target.address()),
            Some("https://x.example".into())
        );

        book.rename_sheet(data, "Figures").unwrap();
        assert_eq!(
            book.hyperlink_at(S, at("B5")).map(|l| l.target.address()),
            Some("#Figures!A1".into())
        );
        book.remove_sheet(data).unwrap();
        assert_eq!(
            book.hyperlink_at(S, at("B5")).map(|l| l.target.address()),
            Some("##REF!".into())
        );
    }

    #[test]
    fn hyperlink_formulas_show_their_text_and_give_a_target() {
        let mut book = Book::new();
        book.set_input(S, at("A1"), "=HYPERLINK(\"https://example.org\", \"Docs\")")
            .unwrap();
        book.set_input(S, at("A2"), "=HYPERLINK(\"https://example.org\")")
            .unwrap();
        book.set_input(S, at("A3"), "=HYPERLINK(\"#Sheet1!A1\", 42)")
            .unwrap();
        book.set_input(S, at("B1"), "https://b.example").unwrap();
        book.set_input(S, at("A4"), "=HYPERLINK(B1, \"B\")")
            .unwrap();
        assert!(
            book.set_input(
                S,
                at("A5"),
                "=HYPERLINK(\"https://example.org\", \"a\", \"b\")"
            )
            .is_err(),
            "two arguments at most"
        );
        let show = |cell: &str| book.display(S, at(cell)).unwrap_or_default();
        assert_eq!(show("A1"), "Docs");
        assert_eq!(show("A2"), "https://example.org");
        assert_eq!(show("A3"), "42");
        assert_eq!(show("A4"), "B");
        assert_eq!(
            book.link_target(S, at("A1")),
            Some(LinkTarget::Url("https://example.org".into()))
        );
        assert_eq!(
            book.link_target(S, at("A3")),
            Some(LinkTarget::Location("Sheet1!A1".into()))
        );
        assert_eq!(
            book.link_target(S, at("A4")),
            Some(LinkTarget::Url("https://b.example".into()))
        );
        assert_eq!(book.link_target(S, at("B1")), None);
        // A stored link wins over the formula's.
        book.set_hyperlink(S, range("A1"), Hyperlink::to("https://stored.example"));
        assert_eq!(
            book.link_target(S, at("A1")),
            Some(LinkTarget::Url("https://stored.example".into()))
        );
    }
}
