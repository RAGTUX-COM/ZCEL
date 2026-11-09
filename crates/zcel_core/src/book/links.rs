//! Hyperlinks on cells: a web address, a file or mail link, or a place in
//! the workbook. A link covers a block of cells, as in files; the blocks
//! of a sheet never overlap. The HYPERLINK function makes a link too, from
//! its first argument, without being stored here.

use super::{Book, Grid, validation::subtract};
use crate::formula::{self, Expr};
use crate::{CellRange, CellRef, CellValue, LineEdit, SheetId};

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
        let super::Content::Formula(f) = &cell.content else {
            return None;
        };
        let Expr::Call(name, args) = &f.expr else {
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
