//! What one print or export takes in: the sheet shown, the selection on
//! it, or every visible sheet of the workbook in tab order, each sheet
//! paginated with its own setup. Pages of a whole workbook are numbered
//! straight on from sheet to sheet, as Excel numbers them, unless a sheet
//! sets its own first page number.

use super::{HeaderContext, PageSetup, Pagination, paginate};
use crate::{Book, CellRange, SheetId, SheetVisibility};

/// What to print.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PrintWhat {
    /// The sheet shown, as its setup (and print area) says.
    #[default]
    Sheet,
    /// Only these cells of the sheet shown, its print area set aside; each
    /// area on pages of its own.
    Selection(Vec<CellRange>),
    /// Every visible sheet, in tab order.
    Workbook,
}

/// One sheet's part of a print job.
#[derive(Debug, Clone, PartialEq)]
pub struct JobPart {
    pub sheet: SheetId,
    pub setup: PageSetup,
    pub pagination: Pagination,
    /// The number its first page takes, counting the job's pages from 1.
    pub first_page: i64,
}

/// The parts of a job printing `what` with the sheet `shown` in front.
pub fn print_job(book: &Book, shown: SheetId, what: PrintWhat) -> Vec<JobPart> {
    let sheets: Vec<(SheetId, PageSetup)> = match what {
        PrintWhat::Sheet => vec![(shown, book.print_setup(shown).into_owned())],
        PrintWhat::Selection(areas) => {
            let mut setup = book.print_setup(shown).into_owned();
            setup.print_area = areas;
            vec![(shown, setup)]
        }
        PrintWhat::Workbook => book
            .sheet_ids()
            .into_iter()
            .filter(|s| book.sheet_visibility(*s) == SheetVisibility::Visible)
            .map(|s| (s, book.print_setup(s).into_owned()))
            .collect(),
    };
    let mut next = 1;
    sheets
        .into_iter()
        .map(|(sheet, setup)| {
            let pagination = paginate(book, sheet, &setup);
            let part = JobPart {
                sheet,
                first_page: next,
                setup,
                pagination,
            };
            next += part.pagination.pages.len() as i64;
            part
        })
        .filter(|p| !p.pagination.pages.is_empty())
        .collect()
}

/// How many pages the job has.
pub fn job_pages(parts: &[JobPart]) -> usize {
    parts.iter().map(|p| p.pagination.pages.len()).sum()
}

/// The part and its own page index that page `index` of the job is.
pub fn job_page(parts: &[JobPart], index: usize) -> Option<(&JobPart, usize)> {
    let mut left = index;
    for part in parts {
        let n = part.pagination.pages.len();
        if left < n {
            return Some((part, left));
        }
        left -= n;
    }
    None
}

/// The header fields for a part: its sheet's name, and its place in the
/// job's numbering when the job has more than one part.
pub fn part_context(
    book: &Book,
    parts: &[JobPart],
    part: &JobPart,
    base: &HeaderContext,
) -> HeaderContext {
    HeaderContext {
        sheet: book.sheet_name(part.sheet).to_owned(),
        run_on: (parts.len() > 1).then(|| (part.first_page, job_pages(parts) as i64)),
        ..base.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CellRef;
    use crate::print::{ApproxMeasure, Item, layout_page};

    fn book() -> (Book, SheetId, SheetId) {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Two"), None).unwrap();
        for r in 0..60 {
            book.set_input(first, CellRef::new(r, 0), "a").unwrap();
            book.set_input(second, CellRef::new(r, 1), "b").unwrap();
        }
        (book, first, second)
    }

    #[test]
    fn a_workbook_job_numbers_its_pages_straight_on() {
        let (mut book, first, second) = book();
        let hidden = book.add_sheet(Some("Hidden"), None).unwrap();
        book.set_input(hidden, CellRef::new(0, 0), "x").unwrap();
        book.set_sheet_visibility(hidden, SheetVisibility::Hidden)
            .unwrap();
        let parts = print_job(&book, first, PrintWhat::Workbook);
        assert_eq!(parts.len(), 2, "the hidden sheet does not print");
        assert_eq!(job_pages(&parts), 4);
        assert_eq!((parts[0].first_page, parts[1].first_page), (1, 3));
        let (part, index) = job_page(&parts, 2).unwrap();
        assert_eq!((part.sheet, index), (second, 0));

        let mut setup = book.page_setup(second).clone();
        setup.header_footer.odd_header = "&P of &N &A".into();
        book.set_page_setup(second, setup);
        let parts = print_job(&book, first, PrintWhat::Workbook);
        let (part, index) = job_page(&parts, 3).unwrap();
        let ctx = part_context(&book, &parts, part, &HeaderContext::default());
        let page = layout_page(
            &book,
            part.sheet,
            &part.setup,
            &part.pagination,
            index,
            &ApproxMeasure,
            &ctx,
        );
        assert!(
            page.items
                .iter()
                .any(|i| matches!(i, Item::Text { text, .. } if text == "4 of 4 Two"))
        );
    }

    #[test]
    fn a_selection_prints_only_itself() {
        let (book, first, _) = book();
        let range = CellRange::new(CellRef::new(2, 0), CellRef::new(4, 0));
        let parts = print_job(&book, first, PrintWhat::Selection(vec![range]));
        assert_eq!(job_pages(&parts), 1);
        assert_eq!(parts[0].pagination.pages.get(0).unwrap().rows, (2, 4));
        // Several areas have a page each.
        let other = CellRange::single(CellRef::new(0, 0));
        let parts = print_job(&book, first, PrintWhat::Selection(vec![range, other]));
        assert_eq!(job_pages(&parts), 2);
    }
}
