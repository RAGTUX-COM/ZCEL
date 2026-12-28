//! What one print or export takes in: the sheet shown, those grouped with
//! it, the selection on it, or every visible sheet of the workbook in tab order, each sheet
//! paginated with its own setup. Pages of a whole workbook are numbered
//! straight on from sheet to sheet, as Excel numbers them; a sheet that
//! sets its own first page number starts there, and those after it go on
//! from it. A header for the first page is that of the job's first page
//! alone, and headers for odd and even pages take turns over the whole
//! job, whatever numbers the pages show (PDFs exported by Excel 365).

use super::{HeaderContext, PageSetup, Pagination, RunOn, paginate};
use crate::{Book, CellRange, SheetId, SheetVisibility};

/// What to print.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PrintWhat {
    /// The sheet shown, as its setup (and print area) says.
    #[default]
    Sheet,
    /// These sheets, in tab order: those whose tabs are selected.
    Sheets(Vec<SheetId>),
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
    /// The number its first page takes.
    pub first_page: i64,
    /// How many pages of the job come before it.
    pub before: usize,
}

/// The parts of a job printing `what` with the sheet `shown` in front.
pub fn print_job(book: &Book, shown: SheetId, what: PrintWhat) -> Vec<JobPart> {
    let sheets: Vec<(SheetId, PageSetup)> = match what {
        PrintWhat::Sheet => vec![(shown, book.print_setup(shown).into_owned())],
        PrintWhat::Sheets(of) => book
            .visible_sheet_ids()
            .into_iter()
            .filter(|id| of.contains(id))
            .map(|id| (id, book.print_setup(id).into_owned()))
            .collect(),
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
    let (mut next, mut before) = (1, 0);
    sheets
        .into_iter()
        .map(|(sheet, setup)| {
            let pagination = paginate(book, sheet, &setup);
            let pages = pagination.pages.len();
            let part = JobPart {
                sheet,
                first_page: setup.first_page_number.map_or(next, i64::from),
                before,
                setup,
                pagination,
            };
            // A sheet that prints nothing has no number to go on from.
            if pages > 0 {
                next = part.first_page + pages as i64;
                before += pages;
            }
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
/// job when that has more than one part.
pub fn part_context(
    book: &Book,
    parts: &[JobPart],
    part: &JobPart,
    base: &HeaderContext,
) -> HeaderContext {
    HeaderContext {
        sheet: book.sheet_name(part.sheet).to_owned(),
        run_on: (parts.len() > 1).then(|| RunOn {
            first_page: part.first_page,
            before: part.before,
            pages: job_pages(parts) as i64,
        }),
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
    fn grouped_sheets_print_in_tab_order_numbered_straight_on() {
        let (mut book, first, second) = book();
        let third = book.add_sheet(Some("Three"), None).unwrap();
        book.set_input(third, CellRef::new(0, 0), "c").unwrap();
        let parts = print_job(&book, third, PrintWhat::Sheets(vec![third, first]));
        let of: Vec<_> = parts.iter().map(|p| (p.sheet, p.first_page)).collect();
        assert_eq!(of, [(first, 1), (third, 3)]);
        assert!(!of.iter().any(|(sheet, _)| *sheet == second));
    }

    /// The headers of three sheets of 2, 3 and 2 pages printed as one job,
    /// as PDFs exported by Excel 365 have them: which sheets have a header
    /// of their own for the first page, which for even pages, and the
    /// first page number each sets.
    #[test]
    fn first_and_even_pages_count_over_the_whole_job() {
        type Case = ([bool; 3], [bool; 3], [i32; 3], [&'static str; 7]);
        let (all, none) = ([true; 3], [false; 3]);
        let cases: [Case; 7] = [
            (
                all,
                none,
                [0; 3],
                ["F1", "R2", "R3", "R4", "R5", "R6", "R7"],
            ),
            (
                all,
                none,
                [0, 1, 5],
                ["F1", "R2", "R1", "R2", "R3", "R5", "R6"],
            ),
            (
                all,
                none,
                [4, 0, 0],
                ["F4", "R5", "R6", "R7", "R8", "R9", "R10"],
            ),
            (
                [false, true, true],
                none,
                [0; 3],
                ["R1", "R2", "R3", "R4", "R5", "R6", "R7"],
            ),
            (all, all, [0; 3], ["F1", "E2", "R3", "E4", "R5", "E6", "R7"]),
            (
                all,
                all,
                [0, 1, 4],
                ["F1", "E2", "R1", "E2", "R3", "E4", "R5"],
            ),
            (
                none,
                all,
                [2, 0, 0],
                ["R2", "E3", "R4", "E5", "R6", "E7", "R8"],
            ),
        ];
        for (first, even, numbers, pages) in cases {
            let mut book = Book::new();
            let shown = book.first_sheet();
            for (i, count) in [2, 3, 2].into_iter().enumerate() {
                let sheet = match i {
                    0 => shown,
                    _ => book.add_sheet(None, None).unwrap(),
                };
                let mut setup = PageSetup::default();
                for page in 0..count {
                    let row = page * 10;
                    book.set_input(sheet, CellRef::new(row, 0), "x").unwrap();
                    if row > 0 {
                        setup.row_breaks.insert(row);
                    }
                }
                let hf = &mut setup.header_footer;
                hf.odd_header = "&CR&P".into();
                hf.first_header = "&CF&P".into();
                hf.even_header = "&CE&P".into();
                hf.different_first = first[i];
                hf.different_odd_even = even[i];
                setup.first_page_number = Some(numbers[i]).filter(|n| *n > 0);
                book.set_page_setup(sheet, setup);
            }
            let parts = print_job(&book, shown, PrintWhat::Workbook);
            let printed: Vec<String> = (0..job_pages(&parts))
                .map(|page| {
                    let (part, index) = job_page(&parts, page).unwrap();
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
                    let mut texts = page.items.iter().filter_map(|i| match i {
                        Item::Text { text, .. } if text != "x" => Some(text.clone()),
                        _ => None,
                    });
                    texts.next().unwrap()
                })
                .collect();
            assert_eq!(printed, pages, "{first:?} {even:?} {numbers:?}");
        }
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
