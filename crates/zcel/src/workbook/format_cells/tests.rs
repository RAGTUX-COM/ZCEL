//! Tests of Format Cells: what its pages show, the keys between their
//! controls and what OK writes.

use gpui::accesskit::{Role, Toggled};
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::Book;

use super::font::SIZES;
use super::number::{CUSTOM, Category, NumberChoice, SYMBOLS};
use super::*;
use crate::state::Line;
use crate::workbook::a11y_shell::{Access, Press, seen};
use crate::workbook::key_bindings;

/// A workbook in a headless window with Format Cells open on its
/// Number page.
fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    (wb, vcx)
}

fn find(name: &str) -> Option<Access> {
    seen::last_frame().into_iter().find(|a| a.label == name)
}

fn of(role: Role, name: &str) -> Access {
    seen::last_frame()
        .into_iter()
        .find(|a| a.role == role && a.label == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The name of the control the keyboard is on.
fn current() -> String {
    seen::last_frame()
        .into_iter()
        .find(|a| a.current)
        .map(|a| a.label.to_string())
        .unwrap_or_default()
}

fn dialog<T>(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    f: impl FnOnce(&FormatDialog) -> T,
) -> T {
    vcx.update(|_, cx| f(wb.read(cx).format_cells.dialog.as_ref().unwrap()))
}

fn turn(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, tab: Tab) {
    wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, |d| d.show(tab)));
    vcx.run_until_parked();
}

#[test]
fn the_number_pages_boxes_make_the_format_code_and_a_code_finds_its_boxes() {
    let choice = |category| NumberChoice {
        category,
        ..NumberChoice::default()
    };
    let code = |c: NumberChoice| c.code().unwrap();
    assert_eq!(code(choice(Category::General)), "");
    assert_eq!(code(choice(Category::Number)), "0.00");
    let number = NumberChoice {
        thousands: true,
        negative: 3,
        decimals: 1,
        ..choice(Category::Number)
    };
    assert_eq!(code(number), "#,##0.0_);[Red](#,##0.0)");
    assert_eq!(code(choice(Category::Currency)), "$#,##0.00");
    assert_eq!(
        code(choice(Category::Accounting)),
        r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#
    );
    assert_eq!(code(choice(Category::Percentage)), "0.00%");
    assert_eq!(code(choice(Category::Scientific)), "0.00E+00");
    assert_eq!(code(choice(Category::Text)), "@");
    assert_eq!(code(choice(Category::Date)), "m/d/yyyy");
    assert_eq!(choice(Category::Custom).code(), None);
    // Every code a category makes is found again as that category's.
    let mut all = vec![number, choice(Category::General)];
    for category in Category::ALL {
        for kind in 0..category.types().len().max(1) {
            all.push(NumberChoice {
                kind,
                ..choice(category)
            });
        }
    }
    // The two Time formats with a date in them are Date's too, and
    // Excel opens them as dates.
    let date = |c: &str| Category::Date.types().iter().any(|(_, d)| *d == c);
    for c in all.into_iter().filter(|c| c.category != Category::Custom) {
        let found = NumberChoice::of(&code(c));
        let category = match c.category {
            Category::Time if date(&code(c)) => Category::Date,
            category => category,
        };
        assert_eq!((found.category, code(found)), (category, code(c)));
    }
    // The codes of Excel's own formats are the categories' too, and
    // what no category makes is Custom.
    assert_eq!(NumberChoice::of(CUSTOM[34]).category, Category::Accounting);
    assert_eq!(NumberChoice::of("0.0").decimals, 1);
    assert_eq!(NumberChoice::of("0.0 \"kg\"").category, Category::Custom);
    // Each code formats a number without failing to parse.
    for code in CUSTOM {
        let shown =
            NumberFormat::new(code.to_owned()).format_in(1234.5, zcel_core::DateSystem::default());
        assert!(!shown.is_empty(), "{code}");
    }
}

/// The codes Excel 365's Format Cells writes for each symbol, read
/// back from the cell over COM (the dialog names the languages,
/// `[$€-de-DE]`; the cell and the file have their ids).
#[test]
fn the_number_pages_codes_are_the_ones_excel_writes() {
    let symbol = |name: &str| SYMBOLS.iter().position(|s| s.name == name).unwrap();
    let currency = |name: &str, negative| NumberChoice {
        category: Category::Currency,
        symbol: symbol(name),
        negative,
        ..NumberChoice::default()
    };
    let accounting = |name: &str, decimals| NumberChoice {
        category: Category::Accounting,
        symbol: symbol(name),
        decimals,
        ..NumberChoice::default()
    };
    let cases = [
        (currency("None", 2), "#,##0.00_);(#,##0.00)"),
        (currency("$", 3), "$#,##0.00_);[Red]($#,##0.00)"),
        (
            currency("$ English (United States)", 1),
            "[$$-409]#,##0.00;[Red][$$-409]#,##0.00",
        ),
        (
            currency("€ Euro (€ 123)", 2),
            "[$€-2] #,##0.00_);([$€-2] #,##0.00)",
        ),
        (currency("€ Euro (123 €)", 0), "#,##0.00 [$€-1]"),
        (
            currency("€ German (Germany)", 3),
            "#,##0.00 [$€-407];[Red]-#,##0.00 [$€-407]",
        ),
        (
            currency("€ French (France)", 2),
            "#,##0.00 [$€-40C];-#,##0.00 [$€-40C]",
        ),
        (
            currency("£ English (United Kingdom)", 2),
            "[$£-809]#,##0.00;-[$£-809]#,##0.00",
        ),
        (
            currency("¥ Japanese", 1),
            "[$¥-411]#,##0.00;[Red][$¥-411]#,##0.00",
        ),
        (
            currency("¥ Chinese (Simplified, Mainland China)", 3),
            "[$¥-804]#,##0.00;[Red][$¥-804]-#,##0.00",
        ),
        (
            accounting("None", 2),
            r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#,
        ),
        (
            accounting("$ English (United States)", 0),
            r#"_([$$-409]* #,##0_);_([$$-409]* (#,##0);_([$$-409]* "-"_);_(@_)"#,
        ),
        (
            accounting("€ Euro (€ 123)", 2),
            r#"_([$€-2] * #,##0.00_);_([$€-2] * (#,##0.00);_([$€-2] * "-"??_);_(@_)"#,
        ),
        (
            accounting("€ Euro (123 €)", 2),
            r#"_ * #,##0.00_) [$€-1]_ ;_ * (#,##0.00) [$€-1]_ ;_ * "-"??_) [$€-1]_ ;_ @_ "#,
        ),
        (
            accounting("€ German (Germany)", 0),
            r#"_-* #,##0 [$€-407]_-;-* #,##0 [$€-407]_-;_-* "-" [$€-407]_-;_-@_-"#,
        ),
        (
            accounting("£ English (United Kingdom)", 2),
            r#"_-[$£-809]* #,##0.00_-;-[$£-809]* #,##0.00_-;_-[$£-809]* "-"??_-;_-@_-"#,
        ),
        (
            accounting("¥ Chinese (Simplified, Mainland China)", 2),
            r#"_ [$¥-804]* #,##0.00_ ;_ [$¥-804]* -#,##0.00_ ;_ [$¥-804]* "-"??_ ;_ @_ "#,
        ),
    ];
    for (choice, code) in cases {
        assert_eq!(choice.code().as_deref(), Some(code));
        // The code finds its boxes again, also as a file writes it and
        // as Excel's dialog names its language.
        let file = match choice.category {
            Category::Currency => code.replace(" [$", "\\ [$").replace("] #", "]\\ #"),
            _ => code.to_owned(),
        };
        let named = code.replace("-407]", "-de-DE]").replace("-2]", "-x-euro2]");
        for spelt in [code, &file, &named] {
            let found = NumberChoice::of(spelt);
            assert_eq!(found.code().as_deref(), Some(code), "{spelt}");
        }
    }
    // The Date and Time lists are Excel's, with its system formats.
    let date = Category::Date.types();
    assert_eq!(date.len(), 18);
    assert_eq!(date[1].1, "[$-F800]dddd, mmmm dd, yyyy");
    assert_eq!(date[7].1, "[$-409]d-mmm-yy;@");
    let time = Category::Time.types();
    assert_eq!(time.len(), 9);
    assert_eq!(time[0].1, "[$-F400]h:mm:ss AM/PM");
    // A built-in code opens as the type that shows alike.
    assert_eq!(
        (
            NumberChoice::of("d-mmm-yy").category,
            NumberChoice::of("d-mmm-yy").kind
        ),
        (Category::Date, 7)
    );
    assert_eq!(NumberChoice::of("h:mm AM/PM").category, Category::Time);
    assert_eq!(
        NumberChoice::of("[$-en-US]d\\-mmm\\-yy;@"),
        NumberChoice {
            category: Category::Date,
            kind: 7,
            ..NumberChoice::default()
        }
    );
}

/// A workbook whose A1 holds `value` in the format `code`, with
/// Format Cells open on it.
fn open_on<'a>(
    cx: &'a mut TestAppContext,
    value: Option<&str>,
    code: &str,
) -> (Entity<Workbook>, &'a mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let a1: zcel_core::CellRef = "A1".parse().unwrap();
    if let Some(value) = value {
        book.set_input(sheet, a1, value).unwrap();
    }
    book.set_format(
        sheet,
        CellRange::new(a1, a1),
        NumberFormat::new(code.to_owned()),
    );
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    (wb, vcx)
}

#[gpui::test]
fn ok_with_nothing_changed_changes_nothing_on_a_code_from_a_file(cx: &mut TestAppContext) {
    // Excel's euro accounting format ends in a space; a file escapes
    // the spaces of a currency code.
    for code in [
        r#"_ * #,##0.00_) [$€-1]_ ;_ * (#,##0.00) [$€-1]_ ;_ * "-"??_) [$€-1]_ ;_ @_ "#,
        "#,##0.00\\ [$€-407]",
    ] {
        let (wb, vcx) = open_on(cx, Some("1234.5"), code);
        let category = dialog(&wb, vcx, |d| d.number.category);
        assert_ne!(category, Category::Custom, "{code}");
        let undo = vcx.update(|_, cx| wb.read(cx).state.undo_len());
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        vcx.update(|_, cx| {
            let wb = wb.read(cx);
            assert!(wb.format_cells.dialog.is_none());
            assert_eq!(wb.state.undo_len(), undo, "{code}");
            let a1 = "A1".parse().unwrap();
            assert_eq!(
                wb.state
                    .format_at(a1)
                    .map(|f| f.code().to_owned())
                    .as_deref(),
                Some(code)
            );
        });
    }
}

#[gpui::test]
fn a_merge_from_the_dialog_says_what_it_discarded(cx: &mut TestAppContext) {
    let (wb, vcx) = open_on(cx, Some("1"), "General");
    vcx.simulate_keystrokes("escape");
    wb.update(vcx, |wb, cx| {
        let b1 = "B1".parse().unwrap();
        wb.update(cx, |s| {
            s.set_cell(b1, "2").unwrap();
            s.select(b1, true);
        });
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, |d| d.merged = true));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let notice = wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()));
    assert!(
        notice
            .as_deref()
            .is_some_and(|n| n.contains("1 other value was discarded")),
        "{notice:?}"
    );
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.state.display("B1".parse().unwrap())),
        None
    );
}

#[gpui::test]
fn the_sample_of_an_empty_cell_is_empty_as_in_excel(cx: &mut TestAppContext) {
    let (wb, vcx) = open_on(cx, None, "0.00");
    vcx.update(|_, cx| assert_eq!(wb.read(cx).number_sample("0.00"), ""));
    let (wb, vcx) = open_on(cx, Some("2"), "0.00");
    vcx.update(|_, cx| assert_eq!(wb.read(cx).number_sample("0.00"), "2.00"));
}

#[gpui::test]
fn the_dialog_opens_on_its_tab_strip_and_tab_goes_round_as_in_excel(cx: &mut TestAppContext) {
    let (_wb, vcx) = open(cx);
    // Real tabs in a tab list, the page shown selected and focused.
    of(Role::TabList, "Format Cells");
    let number = of(Role::Tab, "Number");
    assert!(number.selected == Some(true) && number.current);
    assert_eq!(of(Role::Tab, "Font").selected, Some(false));
    // The round on a General cell: the category list, OK, Cancel,
    // and the strip again.
    let mut round = Vec::new();
    for _ in 0..4 {
        vcx.simulate_keystrokes("tab");
        round.push(current());
    }
    assert_eq!(round, ["General", "OK", "Cancel", "Number"]);
    // What zcel has of Excel's page is there by Excel's names.
    of(Role::ListBox, "Category");
    // Alt+C, the list's label's key, goes to its selected row.
    vcx.simulate_keystrokes("alt-c");
    assert_eq!(current(), "General");
}

#[gpui::test]
fn a_category_shows_its_boxes_and_they_make_the_code(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    // Down in the category list: Number, with its boxes.
    vcx.simulate_keystrokes("tab down");
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.00");
    of(Role::CheckBox, "Use 1000 Separator (,)");
    of(Role::ListBox, "Negative numbers");
    let places = of(Role::SpinButton, "Decimal places");
    assert_eq!(places.value.as_deref(), Some("2"));
    assert_eq!(places.shortcut.as_deref(), Some("Alt+D"));
    // Tab enters the spin box with its text selected: what is typed
    // is its value, and the arrows step it.
    vcx.simulate_keystrokes("tab");
    assert!(of(Role::SpinButton, "Decimal places").current);
    vcx.simulate_input("3");
    vcx.run_until_parked();
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.000");
    vcx.simulate_keystrokes("up");
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0000");
    vcx.simulate_keystrokes("down down");
    assert_eq!(dialog(&wb, vcx, |d| d.number.decimals), 2);
    // Alt with a label's letter goes to its control and presses a box.
    vcx.simulate_keystrokes("alt-u");
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "#,##0.00");
    vcx.simulate_keystrokes("alt-n down");
    assert_eq!(
        dialog(&wb, vcx, |d| d.code.text().to_owned()),
        "#,##0.00;[Red]#,##0.00"
    );
    // OK gives the cell the format.
    vcx.simulate_keystrokes("enter");
    vcx.update(|_, cx| {
        let wb = wb.read(cx);
        assert!(wb.format_cells.dialog.is_none());
        let format = wb
            .state
            .format_at(wb.state.active())
            .map(NumberFormat::code);
        assert_eq!(format, Some("#,##0.00;[Red]#,##0.00"));
    });
}

#[gpui::test]
fn custom_takes_a_typed_code_and_lists_excels(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("tab");
    for _ in 1..Category::ALL.len() {
        vcx.simulate_keystrokes("down");
    }
    assert_eq!(dialog(&wb, vcx, |d| d.number.category), Category::Custom);
    assert!(of(Role::Button, "Delete").disabled);
    of(Role::ListBox, "Format codes");
    // Tab enters the code; what is typed is the format.
    vcx.simulate_keystrokes("tab");
    assert!(of(Role::TextInput, "Type").current);
    vcx.simulate_input("0.0 \"kg\"");
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0 \"kg\"");
    // Nothing typed reaches a field of another page.
    turn(&wb, vcx, Tab::Protection);
    vcx.simulate_input("9");
    assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0 \"kg\"");
}

#[gpui::test]
fn a_custom_format_is_listed_and_deleted_from_every_cell(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("escape");
    let kg = "0 \"kg\"";
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| s.set_number_format(NumberFormat::new(kg)));
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    // The book's own code is under Excel's, and lit.
    assert_eq!(of(Role::ListBoxOption, kg).selected, Some(true));
    // It is at the end of the list, which has come to it.
    let hidden = wb.read_with(vcx, |wb, _| -wb.format_cells.codes.offset().y);
    let above = (CUSTOM.len() + 1) as f32 * controls::LIST_ROW_H - number::CUSTOM_H;
    assert!(hidden >= gpui::px(above), "{hidden:?}");
    vcx.simulate_keystrokes("alt-d");
    assert!(of(Role::Button, "Delete").disabled, "General is Excel's");
    assert!(!seen::last_frame().iter().any(|a| a.label == kg));
    vcx.simulate_keystrokes("alt-t enter");
    vcx.run_until_parked();
    let code = |wb: &Workbook| {
        let format = wb.state.format_at(wb.state.active());
        format.map(|f| f.code().to_owned())
    };
    assert_eq!(wb.read_with(vcx, |wb, _| code(wb)), None);
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
    assert_eq!(wb.read_with(vcx, |wb, _| code(wb)).as_deref(), Some(kg));
}

#[gpui::test]
fn the_alignment_page_has_excels_controls_in_excels_order(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Alignment);
    let horizontal = of(Role::ComboBox, "Horizontal");
    assert_eq!(horizontal.value.as_deref(), Some("General"));
    assert_eq!(horizontal.shortcut.as_deref(), Some("Alt+H"));
    assert_eq!(
        of(Role::ComboBox, "Vertical").value.as_deref(),
        Some("Bottom")
    );
    let direction = of(Role::ComboBox, "Text direction");
    assert_eq!(direction.value.as_deref(), Some("Context"));
    assert_eq!(direction.shortcut.as_deref(), Some("Alt+T"));
    assert!(of(Role::CheckBox, "Justify distributed").disabled);
    // Tab's order is Excel's.
    let mut round = Vec::new();
    for _ in 0..10 {
        vcx.simulate_keystrokes("tab");
        round.push(current());
    }
    assert_eq!(
        round,
        [
            "Horizontal",
            "Indent",
            "Vertical",
            "Wrap text",
            "Shrink to fit",
            "Merge cells",
            "Text direction",
            "Degrees",
            "Vertical Text",
            "OK"
        ]
    );
    // Alt+H goes to the box; Down steps through Excel's eight, Fill
    // and Center Across Selection among them.
    vcx.simulate_keystrokes("alt-h down");
    assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Left);
    vcx.simulate_keystrokes("down down down");
    assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Fill);
    vcx.simulate_keystrokes("down");
    assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Justify);
    let listed = || {
        seen::last_frame()
            .iter()
            .any(|a| a.role == Role::ListBoxOption && a.label == "Fill")
    };
    // Its list opens with Space, Alt+Down or F4; Alt+Down and F4 in
    // the open list choose the lit item.
    for key in ["space", "alt-down", "f4"] {
        vcx.simulate_keystrokes(key);
        assert!(!of(Role::ListBoxOption, "Fill").disabled, "{key}");
        vcx.simulate_keystrokes("escape");
        assert!(!listed(), "{key}");
        assert!(dialog(&wb, vcx, |_| true));
    }
    vcx.simulate_keystrokes("f4 up alt-down");
    assert!(!listed());
    assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Fill);
    vcx.simulate_keystrokes("f4 down down f4");
    assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::CenterAcross);
    // The text direction is Excel's three.
    vcx.simulate_keystrokes("alt-t down down");
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.reading_order),
        ReadingOrder::RightToLeft
    );
    // Alt+W ticks Wrap text; the spin boxes step.
    vcx.simulate_keystrokes("alt-w");
    assert!(dialog(&wb, vcx, |d| d.style.wrap));
    vcx.simulate_keystrokes("alt-i up up");
    assert_eq!(dialog(&wb, vcx, |d| d.style.indent), 2);
    // The indent goes up to 250, as Excel's does in an xlsx book.
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| {
            d.indent = TextBuffer::new("249");
            d.step(Field::Indent, true);
            d.step(Field::Indent, true);
        })
    });
    assert_eq!(dialog(&wb, vcx, |d| d.style.indent), 250);
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| d.indent = TextBuffer::new("2"))
    });
    wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, FormatDialog::sync));
    vcx.simulate_keystrokes("alt-d down");
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.rotation),
        Rotation::Degrees(-1)
    );
}

#[gpui::test]
fn the_font_page_lists_fonts_styles_and_sizes(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Font);
    for list in ["Font", "Font style", "Size"] {
        of(Role::ListBox, list);
        of(Role::EditableComboBox, list);
    }
    assert_eq!(
        of(Role::CheckBox, "Normal font").toggled,
        Some(Toggled::True)
    );
    // A whole cell is raised or lowered, one or the other.
    vcx.simulate_keystrokes("alt-e");
    assert_eq!(dialog(&wb, vcx, |d| d.style.script), Script::Superscript);
    vcx.simulate_keystrokes("alt-b");
    assert_eq!(dialog(&wb, vcx, |d| d.style.script), Script::Subscript);
    assert_eq!(
        of(Role::CheckBox, "Superscript").toggled,
        Some(Toggled::False)
    );
    // The accounting underlines are the last two of the box.
    vcx.simulate_keystrokes("alt-u down down down down");
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.underline),
        Underline::DoubleAccounting
    );
    // The style list: Down from Regular is Italic, then Bold.
    vcx.simulate_keystrokes("alt-o down down");
    assert_eq!(
        dialog(&wb, vcx, |d| (d.style.bold, d.style.italic)),
        (true, false)
    );
    assert_eq!(
        of(Role::CheckBox, "Normal font").toggled,
        Some(Toggled::False)
    );
    vcx.simulate_keystrokes("alt-s");
    for _ in 0..SIZES.len() {
        vcx.simulate_keystrokes("down");
    }
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.font_size.map(FontSize::points)),
        Some(72.)
    );
    vcx.simulate_keystrokes("alt-k");
    assert!(dialog(&wb, vcx, |d| d.style.strikethrough));
    // The colour box drops the palette: Down to its first row, Right
    // along it, Enter chooses.
    vcx.simulate_keystrokes("alt-c space down right enter");
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.font_color.map(|c| c.to_rgb())),
        Some(BASES[1])
    );
    // Normal font puts it all back.
    vcx.simulate_keystrokes("alt-n");
    assert!(dialog(&wb, vcx, |d| d.normal_font()));
}

#[gpui::test]
fn the_font_is_typed_over_its_lists(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Font);
    let size = |d: &FormatDialog| d.style.font_size.map(FontSize::points);
    // A size the list has not is taken; the box is the one stop.
    vcx.simulate_keystrokes("alt-s");
    vcx.simulate_input("10.5");
    vcx.run_until_parked();
    assert_eq!(dialog(&wb, vcx, size), Some(10.5));
    vcx.simulate_keystrokes("down");
    assert_eq!(dialog(&wb, vcx, size), None, "11 is the book's own");
    vcx.simulate_keystrokes("tab");
    assert_eq!(current(), "Strikethrough");
    // A style by its name, however it is written.
    vcx.simulate_keystrokes("alt-o");
    vcx.simulate_input("bold");
    vcx.run_until_parked();
    assert!(dialog(&wb, vcx, |d| d.style.bold && !d.style.italic));
    // What cannot be is said by OK, which stays.
    for (key, typed, said) in [
        (
            "alt-s",
            "410",
            "Font size must be between 1 and 409 points.",
        ),
        (
            "alt-s",
            "big",
            "Your entry cannot be used. An integer or decimal number may be required.",
        ),
        ("alt-o", "Wide", "This font style name does not exist."),
    ] {
        vcx.simulate_keystrokes("alt-n alt-n");
        vcx.simulate_keystrokes(key);
        vcx.simulate_input(typed);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(dialog(&wb, vcx, |d| d.error.clone()).as_deref(), Some(said));
    }
    vcx.simulate_keystrokes("alt-n alt-f");
    vcx.simulate_input("No Such Font");
    vcx.simulate_keystrokes("alt-s backspace enter");
    vcx.run_until_parked();
    let style = wb.read_with(vcx, |wb, _| wb.state.style_at(wb.state.active()));
    assert_eq!(
        style.font_family.map(FontFamily::name),
        Some("No Such Font")
    );
    assert_eq!((style.font_size, style.bold), (None, false));
}

#[gpui::test]
fn the_border_page_draws_the_line_chosen_on_the_sides_pressed(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Border);
    assert_eq!(of(Role::RadioButton, "Thin").toggled, Some(Toggled::True));
    assert!(of(Role::Button, "Inside").disabled);
    assert!(of(Role::CheckBox, "Vertical").disabled);
    // Alt+S goes to the line chosen; the arrows choose another.
    vcx.simulate_keystrokes("alt-s");
    assert!(of(Role::RadioButton, "Thin").current);
    vcx.simulate_keystrokes("down down down down down");
    assert_eq!(
        dialog(&wb, vcx, |d| d.border_style),
        Some(BorderStyle::Medium)
    );
    vcx.simulate_keystrokes("alt-t alt-o");
    let line = |d: &FormatDialog, zone| d.edges.get(zone).line().map(|b| b.style);
    let sides = dialog(&wb, vcx, |d| {
        [Zone::Top, Zone::Left, Zone::Bottom, Zone::Right].map(|z| line(d, z))
    });
    assert_eq!(sides, [Some(BorderStyle::Medium); 4]);
    assert_eq!(of(Role::CheckBox, "Top").toggled, Some(Toggled::True));
    // As in Excel, a line style chosen afterwards is for the lines
    // drawn from then on: those drawn keep theirs.
    vcx.simulate_keystrokes("alt-s up");
    let top = |vcx: &mut VisualTestContext| dialog(&wb, vcx, |d| line(d, Zone::Top));
    assert_ne!(
        dialog(&wb, vcx, |d| d.border_style),
        Some(BorderStyle::Medium)
    );
    assert_eq!(top(vcx), Some(BorderStyle::Medium));
    vcx.simulate_keystrokes("down");
    vcx.simulate_keystrokes("alt-l alt-u");
    dialog(&wb, vcx, |d| {
        assert_eq!(line(d, Zone::Left), None);
        assert!(d.edges.diagonal.line().is_some_and(|d| d.up && !d.down));
    });
    vcx.simulate_keystrokes("alt-n");
    dialog(&wb, vcx, |d| {
        assert!(Zone::ALL.iter().all(|z| d.edges.get(*z).line().is_none()));
        assert_eq!(d.edges.diagonal, Line::Same(None));
        assert!(d.original_edges.edits(&d.edges).is_empty());
    });
}

#[gpui::test]
fn several_cells_have_lines_between_them_and_mixed_ones(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("escape");
    let at = |cell: &str| cell.parse::<zcel_core::CellRef>().unwrap();
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.set_outside_borders(Border::thin());
            s.select(at("B2"), true);
        });
    });
    vcx.dispatch_action(FormatCellsOn { page: Tab::Border });
    vcx.run_until_parked();
    // A1 has a line all round: the top of the two is mixed, and so is
    // the line between the columns.
    assert_eq!(of(Role::CheckBox, "Top").toggled, Some(Toggled::Mixed));
    assert_eq!(of(Role::CheckBox, "Bottom").toggled, Some(Toggled::False));
    assert_eq!(of(Role::CheckBox, "Vertical").toggled, Some(Toggled::Mixed));
    assert!(!of(Role::Button, "Inside").disabled);
    vcx.simulate_keystrokes("alt-i");
    assert_eq!(of(Role::CheckBox, "Vertical").toggled, Some(Toggled::True));
    assert_eq!(of(Role::CheckBox, "Top").toggled, Some(Toggled::Mixed));
    vcx.simulate_keystrokes("alt-s enter");
    vcx.run_until_parked();
    wb.update(vcx, |wb, cx| {
        let sides = |wb: &Workbook, cell| {
            let b = wb.state.book.style_at(wb.state.sheet(), at(cell)).borders;
            [b.left, b.right, b.top, b.bottom].map(|l| l.is_some())
        };
        // What was mixed and not pressed is as it was.
        assert_eq!(sides(wb, "A1"), [true; 4]);
        assert_eq!(sides(wb, "B2"), [true, false, true, false]);
        wb.update(cx, |s| s.undo());
        assert_eq!(sides(wb, "B2"), [false; 4]);
        assert_eq!(sides(wb, "A1"), [true; 4]);
    });
}

#[gpui::test]
fn the_fill_page_has_a_palette_the_arrows_cross_and_more_colours(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Fill);
    assert_eq!(of(Role::CheckBox, "No Color").toggled, Some(Toggled::True));
    // Alt+C goes to the palette; the arrows cross it and Space
    // chooses the swatch they are on.
    vcx.simulate_keystrokes("alt-c");
    assert!(of(Role::ListBoxOption, BASE_NAMES[0]).current);
    vcx.simulate_keystrokes("right down space");
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.fill.map(|c| c.to_rgb())),
        Some(shade(BASES[1], 1))
    );
    // A pattern is drawn in its colour over the background.
    vcx.simulate_keystrokes("alt-p down");
    dialog(&wb, vcx, |d| {
        assert_eq!(d.style.fill_pattern, FillPattern::DarkGray);
        assert_eq!(d.style.fill, Some(Color::BLACK));
        assert_eq!(
            d.style.fill_background.map(|c| c.to_rgb()),
            Some(shade(BASES[1], 1))
        );
    });
    // More Colors opens the Colors dialog over this one, which waits;
    // its OK gives the colour and the focus back.
    vcx.simulate_keystrokes("alt-m");
    vcx.run_until_parked();
    assert_eq!(of(Role::Dialog, "Colors").label, "Colors");
    vcx.simulate_keystrokes("alt-h");
    vcx.simulate_input("FF0000");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(
        dialog(&wb, vcx, |d| d.background.map(|c| c.to_rgb())),
        Some(0xFF0000)
    );
    assert!(of(Role::Button, "More Colors\u{2026}").current);
    // Enter would press the button that has the focus again.
    vcx.simulate_keystrokes("alt-p enter");
    vcx.run_until_parked();
    vcx.update(|_, cx| {
        let wb = wb.read(cx);
        assert!(wb.format_cells.dialog.is_none());
        let style = wb.state.style_at(wb.state.active());
        assert_eq!(style.fill_background.map(|c| c.to_rgb()), Some(0xFF0000));
    });
}

#[gpui::test]
fn the_colour_boxes_open_the_colors_dialog_from_their_last_item(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Font);
    vcx.simulate_keystrokes("alt-c space down down down down down down down down enter");
    vcx.run_until_parked();
    of(Role::Dialog, "Colors");
    // Automatic opens on black; the next along is nearly so.
    vcx.simulate_keystrokes("alt-c left enter");
    vcx.run_until_parked();
    assert_eq!(
        dialog(&wb, vcx, |d| d.style.font_color.map(|c| c.to_rgb())),
        Some(0x111111)
    );
    let color = of(Role::ComboBox, "Color");
    assert_eq!(color.value.as_deref(), Some("#111111"));
    assert!(color.current);
    // While the list is closed the arrows stay among the colours.
    vcx.simulate_keystrokes("up up");
    assert!(!find("Colors").is_some_and(|a| a.role == Role::Dialog));
}

#[gpui::test]
fn fill_effects_puts_a_gradient_in_the_fill_and_a_colour_takes_it_away(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Fill);
    vcx.simulate_keystrokes("alt-i");
    vcx.run_until_parked();
    of(Role::Dialog, "Fill Effects");
    assert!(of(Role::RadioButton, "One color").disabled);
    assert_eq!(
        of(Role::RadioButton, "Horizontal").toggled,
        Some(Toggled::True)
    );
    // Escape is Cancel's, and the dialog under it stays.
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(
        dialog(&wb, vcx, |d| (d.effects, d.style.gradient)),
        (None, None)
    );
    vcx.simulate_keystrokes("alt-i alt-f alt-a right");
    let effects = dialog(&wb, vcx, |d| d.effects).unwrap();
    assert_eq!(effects.shading, effects::Shading::Corner);
    vcx.simulate_keystrokes("space enter");
    vcx.run_until_parked();
    assert!(dialog(&wb, vcx, |d| d.style.gradient.is_some()
        && d.effects.is_none()));
    vcx.simulate_keystrokes("alt-p enter");
    vcx.run_until_parked();
    let style = wb.read_with(vcx, |wb, _| wb.state.style_at(wb.state.active()));
    let gradient = style.gradient.unwrap().gradient();
    assert_eq!(
        gradient.kind,
        zcel_core::GradientKind::Path {
            left: 1.,
            right: 1.,
            top: 0.,
            bottom: 0.
        }
    );
    // It opens on the gradient again; a colour takes its place.
    vcx.dispatch_action(FormatCellsOn { page: Tab::Fill });
    vcx.run_until_parked();
    assert!(dialog(&wb, vcx, |d| d.patch().is_empty()));
    vcx.simulate_keystrokes("alt-i");
    assert_eq!(
        dialog(&wb, vcx, |d| d.effects),
        Some(effects::Effects {
            variant: 1,
            ..effects
        })
    );
    vcx.simulate_keystrokes("escape alt-c space alt-p enter");
    vcx.run_until_parked();
    let style = wb.read_with(vcx, |wb, _| wb.state.style_at(wb.state.active()));
    assert_eq!(style.gradient, None);
    assert_eq!(style.fill.map(|c| c.to_rgb()), Some(BASES[0]));
}

/// What a screen reader's press of the control `name` runs, of the last
/// frame drawn: one for each dialog that has it, the lowest first.
fn presses(name: &str) -> Vec<Press> {
    seen::presses()
        .into_iter()
        .filter_map(|(label, press)| (label == name).then_some(press))
        .collect()
}

#[gpui::test]
fn a_screen_reader_reaches_nothing_of_a_dialog_under_another(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let press = |vcx: &mut VisualTestContext, press: &Press| {
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
    };
    let covered =
        |vcx: &mut VisualTestContext| wb.read_with(vcx, |wb, _| wb.covered_panels().join(", "));
    turn(&wb, vcx, Tab::Fill);
    // The formula bar's comes after the dialogs'.
    assert_eq!(presses("Cancel").len(), 2);
    assert_eq!(covered(vcx), "");
    // Fill Effects is drawn inside Format Cells, over it.
    vcx.simulate_keystrokes("alt-i");
    vcx.run_until_parked();
    assert_eq!(covered(vcx), "Format Cells");
    let cancels = presses("Cancel");
    assert_eq!(cancels.len(), 3);
    for name in ["Cancel", "OK", "Close", "Font"] {
        let lowest = presses(name).remove(0);
        press(vcx, &lowest);
        assert!(
            dialog(&wb, vcx, |d| d.effects.is_some() && d.tab == Tab::Fill),
            "{name} of the dialog below was pressed"
        );
    }
    // Its own are pressed, and then those of the dialog below again.
    press(vcx, &cancels[1]);
    assert!(dialog(&wb, vcx, |d| d.effects.is_none()));
    assert_eq!(covered(vcx), "");
    // Colors is a dialog of its own, over the one that opened it.
    turn(&wb, vcx, Tab::Font);
    vcx.simulate_keystrokes("alt-c space down down down down down down down down enter");
    vcx.run_until_parked();
    of(Role::Dialog, "Colors");
    let cancels = presses("Cancel");
    assert_eq!(cancels.len(), 3);
    press(vcx, &cancels[0]);
    of(Role::Dialog, "Colors");
    press(vcx, &cancels[1]);
    assert!(!find("Colors").is_some_and(|a| a.role == Role::Dialog));
    let cancel = presses("Cancel").remove(0);
    press(vcx, &cancel);
    assert!(wb.read_with(vcx, |wb, _| wb.format_cells.dialog.is_none()));
}

/// UI Automation's SetFocus on a control of Format Cells does nothing
/// while Fill Effects is open over it, and moves the keyboard after.
#[gpui::test]
fn a_screen_reader_gives_the_keyboard_to_nothing_under_another_dialog(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    // The tab of the dialog below, which Fill Effects has none of.
    let focus = |vcx: &mut VisualTestContext| {
        let all = seen::focuses();
        let (_, focus) = all.into_iter().find(|(l, _)| l == "Font").expect("a tab");
        vcx.update(|window, cx| focus(window, cx));
        vcx.run_until_parked();
    };
    turn(&wb, vcx, Tab::Fill);
    vcx.simulate_keystrokes("alt-i");
    vcx.run_until_parked();
    assert!(dialog(&wb, vcx, |d| d.effects.is_some()));
    let before = current();
    assert_ne!(before, "Font");
    focus(vcx);
    assert_eq!(current(), before, "the keyboard went under Fill Effects");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(dialog(&wb, vcx, |d| d.effects.is_none()));
    focus(vcx);
    assert_eq!(current(), "Font");
}

#[gpui::test]
fn ok_writes_the_formats_the_model_holds_and_keeps_the_style_and_checkbox(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("escape");
    let a1: zcel_core::CellRef = "A1".parse().unwrap();
    let good = zcel_core::StyleName::named("Good");
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.set_style(StylePatch {
                named_style: Some(Some(good)),
                checkbox: Some(true),
                ..StylePatch::default()
            });
        });
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| {
            d.style.h_align = HAlign::CenterAcross;
            d.style.underline = Underline::SingleAccounting;
            d.style.script = Script::Subscript;
            d.style.reading_order = ReadingOrder::RightToLeft;
        });
    });
    dialog(&wb, vcx, |d| {
        let p = d.patch();
        assert_eq!((p.named_style, p.checkbox), (None, None));
    });
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let style = wb.read_with(vcx, |wb, _| wb.state.style_at(a1));
    assert_eq!(
        (
            style.h_align,
            style.underline,
            style.script,
            style.reading_order
        ),
        (
            HAlign::CenterAcross,
            Underline::SingleAccounting,
            Script::Subscript,
            ReadingOrder::RightToLeft
        )
    );
    assert_eq!((style.named_style, style.checkbox), (Some(good), true));
    // One step undoes it all.
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
    let style = wb.read_with(vcx, |wb, _| wb.state.style_at(a1));
    assert_eq!(style.h_align, HAlign::General);
    assert_eq!(style.named_style, Some(good));
}

#[gpui::test]
fn the_dialog_opens_on_the_page_asked_for(cx: &mut TestAppContext) {
    // `open` leaves it on Number; close that one first.
    let (wb, vcx) = open(cx);
    assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Number);
    for page in Tab::ALL {
        vcx.simulate_keystrokes("escape");
        assert!(vcx.update(|_, cx| wb.read(cx).format_cells.dialog.is_none()));
        vcx.dispatch_action(FormatCellsOn { page });
        vcx.run_until_parked();
        assert_eq!(dialog(&wb, vcx, |d| d.tab), page);
        assert_eq!(of(Role::Tab, page.label()).selected, Some(true));
        // The page asked for is the one drawn.
        assert_eq!(find("Category").is_some(), page == Tab::Number);
    }
}

#[gpui::test]
fn while_text_is_edited_the_dialog_stays_on_its_font_page(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("escape");
    vcx.simulate_input("abc");
    vcx.dispatch_action(FormatCellsOn {
        page: Tab::Alignment,
    });
    vcx.run_until_parked();
    assert_eq!(
        dialog(&wb, vcx, |d| (d.tab, d.purpose)),
        (Tab::Font, Purpose::Characters)
    );
    // Characters can be raised and lowered.
    assert!(!of(Role::CheckBox, "Superscript").disabled);
}

#[gpui::test]
fn the_arrows_turn_the_pages_from_the_tab_strip(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("right");
    assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Alignment);
    assert!(of(Role::Tab, "Alignment").current);
    vcx.simulate_keystrokes("left left");
    assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Protection);
    // Tab from the strip goes into the page: its first box.
    vcx.simulate_keystrokes("tab");
    assert!(of(Role::CheckBox, "Locked").current);
    assert_eq!(
        of(Role::CheckBox, "Hidden").shortcut.as_deref(),
        Some("Alt+I")
    );
    vcx.simulate_keystrokes("space");
    assert!(dialog(&wb, vcx, |d| d.style.unlocked));
}

#[gpui::test]
fn the_font_list_starts_with_the_themes_fonts_which_a_cell_takes_by_reference(
    cx: &mut TestAppContext,
) {
    use zcel_core::ThemeFont;
    let (wb, vcx) = open(cx);
    turn(&wb, vcx, Tab::Font);
    // As Excel lists them, before the fonts by name.
    assert!(find("Calibri Light (Headings)").is_some());
    assert!(find("Calibri (Body)").is_some());
    let family = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        dialog(wb, vcx, |d| d.style.font_family)
    };
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| d.choose_font(Field::Family, 0));
    });
    let heading = FontFamily::themed(ThemeFont::Major, "Calibri Light");
    assert_eq!(family(&wb, vcx), Some(heading));
    // The font by its name is the cell's own, though it is the same font.
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| d.set_family("Calibri Light"));
    });
    assert_eq!(family(&wb, vcx), Some(FontFamily::named("Calibri Light")));
    // The body font is the book's own, and no font of the cell's.
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| d.choose_font(Field::Family, 1));
    });
    assert_eq!(family(&wb, vcx), None);
    // Typed as the list says it, it is the theme's font too.
    wb.update(vcx, |wb, cx| {
        wb.edit_format_cells(cx, |d| d.set_family("calibri light (headings)"));
    });
    assert_eq!(family(&wb, vcx), Some(heading));
}

/// The font and the size of the cell are in sight on the first frame of
/// their lists.
#[gpui::test]
fn the_font_page_opens_at_the_cells_font_and_size(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("escape");
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.set_font_size(Some(zcel_core::FontSize::from_points(48.)));
            s.set_font_family(Some(zcel_core::FontFamily::named("Verdana")));
        });
    });
    vcx.dispatch_action(FormatCells);
    vcx.run_until_parked();
    turn(&wb, vcx, Tab::Font);
    for name in ["48", "Verdana"] {
        let option = seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::ListBoxOption && a.label == name && a.selected == Some(true));
        assert!(option.is_some(), "{name}");
    }
    // Five rows show at once.
    let lists = dialog(&wb, vcx, |d| d.font.scrolled());
    assert_eq!(lists[1].0, 14);
    for (row, hidden) in lists {
        let above = (row as f32 - 4.) * controls::LIST_ROW_H;
        assert!(hidden >= above, "row {row}, {hidden}");
    }
}
