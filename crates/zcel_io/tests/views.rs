//! How sheets are viewed: `excel-oracle/views.xlsx`, whose sheets Excel
//! 365 for Windows was told to show without zeros, headings and
//! gridlines and at other zooms (`tools/oracle/windows/make-views.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Book, CellRef, PaneId, PaneSplit, SheetId, SheetView, SheetViewMode, SheetVisibility,
};
use zcel_io::{load, save};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/views.xlsx")
}

/// Each sheet's name, and whether it shows gridlines, headings, zeros and
/// formulas, and its zoom.
fn settings(book: &Book) -> Vec<(String, [bool; 4], Option<u16>)> {
    book.sheet_ids()
        .into_iter()
        .map(|s| {
            let shows = [
                book.show_gridlines(s),
                book.show_headings(s),
                book.show_zeros(s),
                book.show_formulas(s),
            ];
            (book.sheet_name(s).to_owned(), shows, book.sheet_zoom(s))
        })
        .collect()
}

#[test]
fn excels_view_settings_are_read_and_kept() {
    let expected = vec![
        ("One".to_owned(), [false, true, false, false], Some(70)),
        ("Two it".to_owned(), [true, false, true, true], Some(150)),
        ("Three".to_owned(), [true, true, true, false], None),
    ];
    let book = load(&fixture()).unwrap().book;
    assert_eq!(settings(&book), expected);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("views.xlsx");
    save(&book, book.first_sheet(), &path).unwrap();
    assert_eq!(settings(&load(&path).unwrap().book), expected);
}

/// What `views.txt` says of a sheet after a view is shown: its zoom;
/// whether it shows gridlines, headings, zeros and formulas; the
/// selection; the frozen rows and columns; the hidden rows and columns,
/// as Excel numbers them; and whether a filter hides rows.
type Shown = (u16, [bool; 4], String, (u32, u32), Vec<u32>, Vec<u32>, bool);

fn shown(book: &Book, sheet: SheetId) -> Shown {
    (
        book.sheet_zoom(sheet).unwrap_or(100),
        [
            book.show_gridlines(sheet),
            book.show_headings(sheet),
            book.show_zeros(sheet),
            book.show_formulas(sheet),
        ],
        book.sheet_view(sheet)
            .unwrap_or_default()
            .selection
            .to_string(),
        (book.frozen(sheet).rows, book.frozen(sheet).cols),
        book.hidden_rows(sheet).map(|r| r + 1).collect(),
        book.hidden_cols(sheet).map(|c| c + 1).collect(),
        book.auto_filter(sheet)
            .is_some_and(|f| !f.columns.is_empty()),
    )
}

fn show(book: &mut Book, name: &str) {
    let view = book.custom_views().iter().find(|v| v.name == name);
    let id = view.unwrap().id.clone();
    assert!(book.show_custom_view(&id), "{name}");
}

/// Shows the views in the order Excel did and checks each against what
/// Excel had then.
fn check_views(mut book: Book) {
    let names: Vec<&str> = book.custom_views().iter().map(|v| &*v.name).collect();
    let made = ["Filt", "Neither", "HiddenOnly", "PrintOnly", "All", "Plain"];
    assert_eq!(names, made);
    let ids = book.sheet_ids();
    let plain = || {
        let look = [true, true, true, false];
        (100, look, "A1".to_owned(), (0, 0), vec![], vec![], false)
    };
    let one = |rows: &[u32], cols: &[u32], filter: bool| {
        let look = [false, true, false, false];
        let selected = "B2:C5".to_owned();
        (
            70,
            look,
            selected,
            (0, 0),
            rows.to_vec(),
            cols.to_vec(),
            filter,
        )
    };
    let two = || {
        let look = [true, false, true, true];
        (150, look, "C13".to_owned(), (12, 2), vec![], vec![], false)
    };
    let (some, filtered): (&[u32], &[u32]) = (&[3, 4], &[2, 3, 4, 5, 6]);
    for (name, front, expected) in [
        ("Plain", 0, None),
        ("All", 1, Some(one(some, &[4, 5], false))),
        ("Filt", 0, Some(one(filtered, &[4, 5], true))),
        ("PrintOnly", 1, Some(one(filtered, &[4, 5], true))),
        ("HiddenOnly", 1, Some(one(some, &[4, 5], false))),
        ("Neither", 1, Some(one(some, &[4, 5], false))),
        ("Plain", 0, None),
        ("Neither", 1, Some(one(&[], &[], false))),
        ("PrintOnly", 1, Some(one(&[], &[], false))),
        ("HiddenOnly", 1, Some(one(some, &[4, 5], false))),
    ] {
        show(&mut book, name);
        assert_eq!(book.active_sheet(), Some(ids[front]), "{name}");
        let third = book.sheet_visibility(ids[2]) == SheetVisibility::Visible;
        assert_eq!(third, expected.is_none(), "{name}");
        let (first, second) = match expected {
            Some(first) => (first, two()),
            None => (plain(), plain()),
        };
        assert_eq!(shown(&book, ids[0]), first, "{name}");
        assert_eq!(shown(&book, ids[1]), second, "{name}");
    }
}

#[test]
fn showing_excels_custom_views_sets_what_excel_sets() {
    check_views(load(&fixture()).unwrap().book);
}

/// The part `name` of the package at `path`.
fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    let mut entry = zip.by_name(name).unwrap();
    entry.read_to_string(&mut text).unwrap();
    text
}

fn element<'a>(xml: &'a str, name: &str) -> &'a str {
    let start = xml.find(&format!("<{name}>")).unwrap();
    let end = format!("</{name}>");
    &xml[start..xml.find(&end).unwrap() + end.len()]
}

#[test]
fn custom_views_are_written_as_excel_writes_them() {
    let loaded = load(&fixture()).unwrap();
    assert!(
        loaded
            .book
            .names()
            .iter()
            .all(|n| !n.name().contains("wvu"))
    );
    let dir = tempfile::tempdir().unwrap();
    // Over the file they came from, and as a file of zcel's own.
    let over = dir.path().join("over.xlsx");
    std::fs::copy(fixture(), &over).unwrap();
    let new = dir.path().join("new.xlsx");
    for path in [&over, &new] {
        save(&loaded.book, loaded.book.first_sheet(), path).unwrap();
        let back = load(path).unwrap().book;
        assert_eq!(back.custom_views(), loaded.book.custom_views());
        for (a, b) in back.sheet_ids().into_iter().zip(loaded.book.sheet_ids()) {
            for view in back.custom_views() {
                assert_eq!(
                    back.sheet_custom_view(a, &view.id),
                    loaded.book.sheet_custom_view(b, &view.id),
                    "{}",
                    view.name
                );
            }
        }
        let (ours, excels) = (
            part(path, "xl/workbook.xml"),
            part(&fixture(), "xl/workbook.xml"),
        );
        assert_eq!(
            element(&ours, "customWorkbookViews"),
            element(&excels, "customWorkbookViews")
        );
        let names = |xml: &str| {
            let list = element(xml, "definedNames");
            let mut names: Vec<String> = list
                .split("<definedName ")
                .filter(|n| n.contains(".wvu."))
                .map(|n| n.replace("</definedNames>", "").replace("'One'", "One"))
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(&ours), names(&excels));
        assert_eq!(names(&ours).len(), 14);
        // Frozen with ten rows scrolled away above it.
        let sheet = part(path, "xl/worksheets/sheet2.xml");
        assert!(sheet.contains(r#"topLeftCell="A11"><pane xSplit="2" ySplit="2""#));
        check_views(back);
    }
}

#[test]
fn a_view_made_here_is_kept_and_a_deleted_one_is_not() {
    let mut book = load(&fixture()).unwrap().book;
    let one = book.first_sheet();
    show(&mut book, "All");
    for view in book.custom_views().to_vec() {
        book.delete_custom_view(&view.id);
    }
    book.add_custom_view("Mine & yours", true, true, Vec::new());
    let id = book.custom_views()[0].id.clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("views.xlsx");
    std::fs::copy(fixture(), &path).unwrap();
    save(&book, one, &path).unwrap();
    let back = load(&path).unwrap().book;
    let [view] = back.custom_views() else {
        panic!("{:?}", back.custom_views());
    };
    assert_eq!((&*view.name, &view.id), ("Mine & yours", &id));
    assert_eq!(view.active, Some(back.sheet_ids()[1]));
    assert_eq!(
        back.sheet_custom_view(back.first_sheet(), &id),
        book.sheet_custom_view(one, &id)
    );
    // With none left nothing of them stays.
    book.delete_custom_view(&id);
    save(&book, one, &path).unwrap();
    assert!(load(&path).unwrap().book.custom_views().is_empty());
    assert!(!part(&path, "xl/workbook.xml").contains("wvu"));
    assert!(!part(&path, "xl/worksheets/sheet1.xml").contains("customSheet"));
}

#[test]
fn a_split_in_a_view_is_counted_in_lines() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    // After column B and row 5, as a sheet's own view measures it.
    let split = PaneSplit {
        x: 2310,
        y: 1800,
        top_left: CellRef::new(0, 0),
        active: PaneId::TopLeft,
    };
    book.set_sheet_split(sheet, Some(split));
    book.set_sheet_view(
        sheet,
        Some(SheetView {
            top_left: CellRef::new(5, 2),
            ..SheetView::default()
        }),
    );
    book.add_custom_view("both", false, false, Vec::new());
    book.set_sheet_split(sheet, None);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("split.xlsx");
    save(&book, sheet, &path).unwrap();
    // As Excel writes it, which leaves out the selection of A1.
    let xml = part(&path, "xl/worksheets/sheet1.xml");
    let excels = r#"<pane xSplit="2" ySplit="5" topLeftCell="C6"/>"#;
    assert!(xml.contains(excels), "{xml}");
    let mut back = load(&path).unwrap().book;
    show(&mut back, "both");
    assert_eq!(back.sheet_split(back.first_sheet()), Some(split));
}

#[test]
fn a_view_of_several_areas_is_kept() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let range =
        |a: &str, b: &str| zcel_core::CellRange::new(a.parse().unwrap(), b.parse().unwrap());
    let areas = vec![range("C5", "D6"), range("F8", "F8")];
    let view = SheetView {
        active: CellRef::new(7, 5),
        selection: areas[1],
        top_left: CellRef::new(3, 0),
    };
    book.set_sheet_view(sheet, Some(view));
    book.set_selection_areas(sheet, areas.clone());
    book.add_custom_view("areas", true, true, Vec::new());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("areas.xlsx");
    save(&book, sheet, &path).unwrap();
    // As Excel writes it.
    let xml = part(&path, "xl/worksheets/sheet1.xml");
    let excels = r#"<selection activeCell="F8" activeCellId="1" sqref="C5:D6 F8"/>"#;
    assert!(element(&xml, "customSheetViews").contains(excels), "{xml}");
    let mut back = load(&path).unwrap().book;
    let sheet = back.first_sheet();
    back.set_sheet_view(sheet, None);
    back.set_selection_areas(sheet, Vec::new());
    show(&mut back, "areas");
    assert_eq!(back.selection_areas(sheet), areas);
    assert_eq!(back.sheet_view(sheet), Some(view));
}

fn page_views() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/page-views.xlsx")
}

/// Each sheet's name, the view it is in, and the zoom it keeps for the
/// normal view, Page Break Preview and Page Layout view.
fn views_of(book: &Book) -> Vec<(String, SheetViewMode, [Option<u16>; 3])> {
    book.sheet_ids()
        .into_iter()
        .map(|s| {
            let zoom = |mode| book.view_zoom(s, mode);
            let zooms = [
                zoom(SheetViewMode::Normal),
                zoom(SheetViewMode::PageBreakPreview),
                zoom(SheetViewMode::PageLayout),
            ];
            (book.sheet_name(s).to_owned(), book.view_mode(s), zooms)
        })
        .collect()
}

/// `page-views.xlsx`, whose sheets Excel 365 put in its three views at
/// the zooms `page-views.txt` lists
/// (`tools/oracle/windows/make-page-views.ps1`).
#[test]
fn excels_views_and_their_zooms_are_read_and_kept() {
    use SheetViewMode::{Normal, PageBreakPreview, PageLayout};
    let expected = vec![
        (
            "Preview".to_owned(),
            PageBreakPreview,
            [Some(100), Some(85), None],
        ),
        (
            "Area".to_owned(),
            PageBreakPreview,
            [Some(100), Some(60), None],
        ),
        ("Zooms".to_owned(), Normal, [Some(120), Some(75), Some(90)]),
        (
            "Layout".to_owned(),
            PageLayout,
            [Some(100), None, Some(100)],
        ),
    ];
    let book = load(&page_views()).unwrap().book;
    assert_eq!(views_of(&book), expected);
    // What the preview shows: the break Excel was told to put above row
    // 30, and its two print areas.
    let ids = book.sheet_ids();
    let preview = zcel_core::print::break_preview(&book, ids[0], book.page_setup(ids[0]));
    let manual: Vec<u32> = preview
        .breaks
        .iter()
        .filter(|b| b.manual)
        .map(|b| b.at)
        .collect();
    assert_eq!(manual, [29]);
    let areas = zcel_core::print::break_preview(&book, ids[1], book.page_setup(ids[1])).areas;
    let shown: Vec<String> = areas.iter().map(ToString::to_string).collect();
    assert_eq!(shown, ["C3:H20", "J5:K12"]);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page-views.xlsx");
    save(&book, book.first_sheet(), &path).unwrap();
    assert_eq!(views_of(&load(&path).unwrap().book), expected);
    // Written as Excel wrote them.
    let view = |n: usize| {
        let xml = part(&path, &format!("xl/worksheets/sheet{n}.xml"));
        let from = xml.find("<sheetView ").unwrap();
        xml[from..from + xml[from..].find('>').unwrap()].to_owned()
    };
    for attr in [
        r#"view="pageBreakPreview""#,
        r#"zoomScale="85""#,
        r#"zoomScaleNormal="100""#,
        r#"zoomScaleSheetLayoutView="85""#,
    ] {
        assert!(view(1).contains(attr), "{attr} in {}", view(1));
    }
    for attr in [
        r#"zoomScale="120""#,
        r#"zoomScaleNormal="120""#,
        r#"zoomScaleSheetLayoutView="75""#,
        r#"zoomScalePageLayoutView="90""#,
    ] {
        assert!(view(3).contains(attr), "{attr} in {}", view(3));
    }
    assert!(!view(3).contains("view="), "{}", view(3));
    assert!(view(4).contains(r#"view="pageLayout""#), "{}", view(4));
    assert!(!view(4).contains("zoomScale="), "at 100%: {}", view(4));
}

#[test]
fn a_view_changed_since_the_file_was_read_is_written_over_the_files() {
    let mut book = load(&page_views()).unwrap().book;
    let ids = book.sheet_ids();
    // Back to the normal view, into the preview, and to another zoom.
    book.set_view_mode(ids[0], SheetViewMode::Normal);
    book.set_view_mode(ids[2], SheetViewMode::PageBreakPreview);
    book.set_view_zoom(ids[1], SheetViewMode::PageBreakPreview, Some(40));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("changed.xlsx");
    save(&book, book.first_sheet(), &path).unwrap();
    let saved = load(&path).unwrap().book;
    assert_eq!(views_of(&saved), views_of(&book));
    let first = part(&path, "xl/worksheets/sheet1.xml");
    assert!(
        !first.contains("pageBreakPreview"),
        "the file's view is gone"
    );
    assert!(first.contains(r#"zoomScaleSheetLayoutView="85""#));
}

#[test]
fn a_new_books_views_are_written_and_read_back() {
    let mut book = Book::new();
    let first = book.first_sheet();
    let second = book.add_sheet(None, None).unwrap();
    book.set_input(first, CellRef::new(0, 0), "1").unwrap();
    book.set_view_mode(first, SheetViewMode::PageBreakPreview);
    book.set_view_mode(second, SheetViewMode::PageBreakPreview);
    book.set_view_zoom(second, SheetViewMode::PageBreakPreview, Some(100));
    book.set_sheet_zoom(second, Some(150));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    save(&book, first, &path).unwrap();
    let saved = load(&path).unwrap().book;
    use SheetViewMode::PageBreakPreview;
    // A preview nobody zoomed is at Excel's 60%.
    let expected = vec![
        (
            "Sheet1".to_owned(),
            PageBreakPreview,
            [Some(100), Some(60), None],
        ),
        (
            "Sheet2".to_owned(),
            PageBreakPreview,
            [Some(150), Some(100), None],
        ),
    ];
    assert_eq!(views_of(&saved), expected);
}

/// A book as Page Layout view leaves it: the sheet in the view at 90%,
/// with a header and a footer typed in place (`&[Page]` is what the
/// view shows for `&P`), the first page with a header of its own, and a
/// left margin dragged on the ruler.
fn page_layout_book() -> Book {
    use zcel_core::print::{join_sections, section_from_edit};
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for row in 0..120 {
        for col in 0..20 {
            book.set_input(sheet, CellRef::new(row, col), "1").unwrap();
        }
    }
    let typed = |sections: [&str; 3]| join_sections(&sections.map(section_from_edit));
    let mut setup = book.page_setup(sheet).clone();
    setup.header_footer.odd_header = typed(["Left", "Page &[Page] of &[Pages]", "&[Date] &[Time]"]);
    setup.header_footer.odd_footer = typed(["&[Path]&[File]", "", "&[Tab]\nsecond line"]);
    setup.header_footer.first_header = typed(["", "Cover", ""]);
    setup.header_footer.different_first = true;
    setup.header_footer.align_with_margins = false;
    setup.header_footer.scale_with_doc = false;
    setup.margins.left = 1.25;
    book.set_page_setup(sheet, setup);
    book.set_view_mode(sheet, SheetViewMode::PageLayout);
    book.set_view_zoom(sheet, SheetViewMode::PageLayout, Some(90));
    book
}

#[test]
fn a_header_typed_in_page_layout_view_is_written_as_excel_writes_it() {
    let book = page_layout_book();
    let first = book.first_sheet();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.xlsx");
    save(&book, first, &path).unwrap();
    let xml = part(&path, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"view="pageLayout""#), "{xml}");
    assert!(xml.contains(r#"zoomScalePageLayoutView="90""#), "{xml}");
    assert_eq!(
        element(&xml, "oddHeader"),
        "<oddHeader>&amp;LLeft&amp;CPage &amp;P of &amp;N&amp;R&amp;D &amp;T</oddHeader>"
    );
    assert_eq!(
        element(&xml, "oddFooter"),
        "<oddFooter>&amp;L&amp;Z&amp;F&amp;R&amp;A\nsecond line</oddFooter>"
    );
    assert_eq!(
        element(&xml, "firstHeader"),
        "<firstHeader>&amp;CCover</firstHeader>"
    );
    assert!(xml.contains(r#"differentFirst="1""#), "{xml}");
    assert!(xml.contains(r#"scaleWithDoc="0""#), "{xml}");
    assert!(xml.contains(r#"alignWithMargins="0""#), "{xml}");
    assert!(xml.contains(r#"<pageMargins left="1.25""#), "{xml}");

    let saved = load(&path).unwrap().book;
    let sheet = saved.first_sheet();
    assert_eq!(saved.page_setup(sheet), book.page_setup(first));
    assert_eq!(saved.view_mode(sheet), SheetViewMode::PageLayout);
    assert_eq!(saved.view_zoom(sheet, SheetViewMode::PageLayout), Some(90));
}

/// Files for Excel to open (`tools/oracle/windows/open-check.ps1`), with
/// `ZCEL_ORACLE_DIR` set and `--ignored`: a new book with a sheet in
/// Page Break Preview at its first zoom and one at 100% there, 150% in
/// the normal view; and Excel's own book with the first sheet back in
/// the normal view, the third in the preview and the second's at 40%.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_page_views_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut book = Book::new();
    let first = book.first_sheet();
    let second = book.add_sheet(None, None).unwrap();
    for sheet in [first, second] {
        for row in 0..120 {
            for col in 0..20 {
                book.set_input(sheet, CellRef::new(row, col), "1").unwrap();
            }
        }
        book.set_view_mode(sheet, SheetViewMode::PageBreakPreview);
    }
    book.set_view_zoom(second, SheetViewMode::PageBreakPreview, Some(100));
    book.set_sheet_zoom(second, Some(150));
    save(&book, first, &out.join("page-views-new.xlsx")).unwrap();

    let mut book = load(&page_views()).unwrap().book;
    let ids = book.sheet_ids();
    book.set_view_mode(ids[0], SheetViewMode::Normal);
    book.set_view_mode(ids[2], SheetViewMode::PageBreakPreview);
    book.set_view_zoom(ids[1], SheetViewMode::PageBreakPreview, Some(40));
    save(&book, ids[0], &out.join("page-views-changed.xlsx")).unwrap();

    // And a book as Page Layout view leaves it.
    let book = page_layout_book();
    save(&book, book.first_sheet(), &out.join("page-layout-new.xlsx")).unwrap();

    // And one without its rulers, and with its white space hidden.
    let mut book = page_layout_book();
    let first = book.first_sheet();
    book.set_show_ruler(first, false);
    book.set_show_white_space(first, false);
    save(&book, first, &out.join("page-layout-bare.xlsx")).unwrap();
}

fn direction() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/direction.xlsx")
}

/// Each sheet's name and whether it runs from right to left.
fn directions(book: &Book) -> Vec<(String, bool)> {
    book.sheet_ids()
        .into_iter()
        .map(|s| (book.sheet_name(s).to_owned(), book.right_to_left(s)))
        .collect()
}

/// `direction.xlsx`, whose second and third sheets Excel 365 was told to
/// show from right to left (`tools/oracle/windows/make-direction.ps1`).
#[test]
fn excels_sheet_directions_are_read_and_kept() {
    let expected = vec![
        ("Ltr".to_owned(), false),
        ("Rtl".to_owned(), true),
        ("Frozen".to_owned(), true),
    ];
    let book = load(&direction()).unwrap().book;
    assert_eq!(directions(&book), expected);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("direction.xlsx");
    save(&book, book.first_sheet(), &path).unwrap();
    let back = load(&path).unwrap().book;
    assert_eq!(directions(&back), expected);
    // The frozen panes of the third come back with its direction.
    let frozen = back.sheet_ids()[2];
    assert_eq!(back.frozen(frozen), book.frozen(frozen));
    assert_eq!((book.frozen(frozen).rows, book.frozen(frozen).cols), (1, 1));
}

#[test]
fn a_direction_changed_since_the_file_was_read_is_written_over_the_files() {
    let mut book = load(&direction()).unwrap().book;
    let ids = book.sheet_ids();
    book.set_right_to_left(ids[0], true);
    book.set_right_to_left(ids[1], false);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("direction.xlsx");
    save(&book, ids[0], &path).unwrap();
    for (sheet, flag) in [(1, true), (2, false), (3, true)] {
        let xml = part(&path, &format!("xl/worksheets/sheet{sheet}.xml"));
        let views = element(&xml, "sheetViews");
        assert_eq!(views.contains(r#"rightToLeft="1""#), flag, "{views}");
    }
    let back = load(&path).unwrap().book;
    let flags: Vec<bool> = directions(&back).into_iter().map(|d| d.1).collect();
    assert_eq!(flags, [true, false, true]);
}

#[test]
fn a_new_books_direction_is_written_and_read_back() {
    let mut book = Book::new();
    let first = book.first_sheet();
    assert!(!book.right_to_left(first));
    let second = book.add_sheet(None, None).unwrap();
    book.set_right_to_left(second, true);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    save(&book, first, &path).unwrap();
    let back = load(&path).unwrap().book;
    let flags: Vec<bool> = directions(&back).into_iter().map(|d| d.1).collect();
    assert_eq!(flags, [false, true]);
}

/// Files for Excel to open (`tools/oracle/windows/open-check.ps1`, then
/// `dump-direction.ps1`), with `ZCEL_ORACLE_DIR` set and `--ignored`: a
/// new book whose second sheet runs from right to left, with a column
/// frozen; and Excel's own book with the direction of its first two
/// sheets turned.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_directions_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut book = Book::new();
    let first = book.first_sheet();
    let second = book.add_sheet(None, None).unwrap();
    for sheet in [first, second] {
        book.set_input(sheet, CellRef::new(0, 0), "first").unwrap();
        book.set_input(sheet, CellRef::new(0, 1), "2").unwrap();
    }
    book.set_right_to_left(second, true);
    book.set_frozen(second, zcel_core::Frozen { rows: 0, cols: 1 });
    save(&book, first, &out.join("direction-new.xlsx")).unwrap();

    let mut book = load(&direction()).unwrap().book;
    let ids = book.sheet_ids();
    book.set_right_to_left(ids[0], true);
    book.set_right_to_left(ids[1], false);
    save(&book, ids[0], &out.join("direction-changed.xlsx")).unwrap();
}

/// Whether a sheet shows its rulers and the white space round its pages
/// in Page Layout view is the sheet's, written as Excel writes it
/// (`showRuler="0"`, `showWhiteSpace="0"`) and read back.
#[test]
fn the_ruler_and_the_white_space_of_page_layout_view_are_kept() {
    let mut book = load(&page_views()).unwrap().book;
    let ids = book.sheet_ids();
    assert!(
        ids.iter()
            .all(|s| book.show_ruler(*s) && book.show_white_space(*s))
    );
    book.set_show_ruler(ids[3], false);
    book.set_show_white_space(ids[2], false);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page-views.xlsx");
    save(&book, ids[0], &path).unwrap();
    let views = |sheet: usize| {
        let xml = part(&path, &format!("xl/worksheets/sheet{sheet}.xml"));
        element(&xml, "sheetViews").to_owned()
    };
    assert!(views(4).contains(r#"showRuler="0""#), "{}", views(4));
    assert!(!views(4).contains("showWhiteSpace"));
    assert!(views(3).contains(r#"showWhiteSpace="0""#), "{}", views(3));
    assert!(!views(1).contains("showRuler") && !views(1).contains("showWhiteSpace"));
    let mut back = load(&path).unwrap().book;
    let shows = |book: &Book| -> Vec<(bool, bool)> {
        book.sheet_ids()
            .into_iter()
            .map(|s| (book.show_ruler(s), book.show_white_space(s)))
            .collect()
    };
    let expected = [(true, true), (true, true), (true, false), (false, true)];
    assert_eq!(shows(&back), expected);
    // Shown again, the attributes of the file read are not left behind.
    let ids = back.sheet_ids();
    back.set_show_ruler(ids[3], true);
    back.set_show_white_space(ids[2], true);
    save(&back, ids[0], &path).unwrap();
    assert!(!views(4).contains("showRuler") && !views(3).contains("showWhiteSpace"));
    assert_eq!(shows(&load(&path).unwrap().book), [(true, true); 4]);
}
