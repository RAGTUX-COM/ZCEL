use gpui::accesskit::{Role, Toggled};
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::{Book, CellRef, Color};

use super::*;
use crate::workbook::a11y_shell::{Access, seen};
use crate::workbook::key_bindings;

fn all(role: Role) -> Vec<Access> {
    let drawn = seen::last_frame().into_iter();
    drawn.filter(|a| a.role == role).collect()
}

fn of(role: Role, name: &str) -> Access {
    let found = all(role).into_iter().find(|a| a.label == name);
    found.unwrap_or_else(|| panic!("no {name}"))
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn keys(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

fn run(vcx: &mut VisualTestContext, action: impl gpui::Action) {
    vcx.dispatch_action(action);
    vcx.run_until_parked();
}

fn look(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> CellStyle {
    wb.read_with(vcx, |wb, _| {
        let s = &wb.state;
        s.book.style_at(s.sheet(), s.active())
    })
}

fn style_name(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
    let name = look(wb, vcx).named_style?;
    Some(name.name().to_owned())
}

#[gpui::test]
fn the_gallery_lists_excels_groups_and_gives_a_style(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    run(vcx, CellStyles);
    of(Role::Dialog, "Cell Styles");
    let groups = [
        "Good, Bad and Neutral",
        "Data and Model",
        "Titles and Headings",
        "Themed Cell Styles",
        "Number Format",
    ];
    for group in groups {
        of(Role::ListBox, group);
    }
    assert!(all(Role::ListBox).iter().all(|l| l.label != "Custom"));
    // The style of the cell has the keyboard; the arrows go on from it.
    let normal = of(Role::ListBoxOption, "Normal");
    assert!(normal.current && normal.selected == Some(true));
    keys(vcx, "right right");
    assert!(of(Role::ListBoxOption, "Good").current);
    keys(vcx, "space");
    assert!(wb.read_with(vcx, |wb, _| !wb.is_modal()));
    assert_eq!(style_name(&wb, vcx).as_deref(), Some("Good"));
    // Opened again it is on the style in use; Escape leaves it.
    run(vcx, CellStyles);
    assert!(of(Role::ListBoxOption, "Good").current);
    keys(vcx, "escape");
    assert_eq!(style_name(&wb, vcx).as_deref(), Some("Good"));
    assert!(wb.read_with(vcx, |wb, _| !wb.is_modal()));
}

#[gpui::test]
fn a_new_style_is_made_by_example_and_formatted(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| s.set_number_format(NumberFormat::new("0.0")));
    });
    run(vcx, NewCellStyle);
    let name = of(Role::TextInput, "Style name");
    assert_eq!(name.value.as_deref(), Some("Style 1"));
    assert!(name.current);
    assert_eq!(name.shortcut.as_deref(), Some("Alt+S"));
    assert_eq!(
        of(Role::CheckBox, "Number: 0.0").toggled,
        Some(Toggled::True)
    );
    // The name is selected, so typing takes its place; one there is in
    // any case is refused in Excel's words.
    vcx.simulate_input("gOOD");
    keys(vcx, "enter");
    let error = wb.read_with(vcx, |wb, _| wb.cell_styles.dialog.as_ref().unwrap().error);
    assert_eq!(error, Some("This style name already exists."));
    keys(vcx, crate::workbook::primary("a"));
    vcx.simulate_input("Mine");
    keys(vcx, "alt-n");
    assert_eq!(of(Role::CheckBox, "Number:").toggled, Some(Toggled::False));
    // Format opens Format Cells over it, whose OK comes back to it.
    keys(vcx, "alt-o");
    of(Role::Dialog, "Format Cells");
    wb.update(vcx, |wb, cx| {
        wb.format_cells
            .set_style_for_tests(|style| style.bold = true);
        cx.notify();
    });
    vcx.run_until_parked();
    keys(vcx, "enter");
    of(Role::Dialog, "Style");
    let bold = all(Role::CheckBox).into_iter();
    let bold: Vec<_> = bold.filter(|c| c.label.contains("Bold")).collect();
    assert_eq!(bold.len(), 1);
    assert!(wb.read_with(vcx, |wb, _| wb.cell_styles.dialog.is_some()));
    keys(vcx, "alt-s enter");
    let made = wb.read_with(vcx, |wb, _| wb.state.book.named_style("Mine").unwrap());
    assert!(made.look.bold && made.builtin.is_none());
    assert!(!made.parts.has(StylePart::Number));
    // Making a style does not give it to the cell.
    assert_eq!(style_name(&wb, vcx), None);
}

#[gpui::test]
fn the_menu_of_a_style_modifies_duplicates_and_deletes_it(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    run(vcx, CellStyles);
    // Normal is applied and duplicated only.
    keys(vcx, "shift-f10");
    assert!(of(Role::MenuItem, "Delete").disabled);
    assert!(!of(Role::MenuItem, "Duplicate\u{2026}").disabled);
    keys(vcx, "escape right right shift-f10 down down enter");
    let name = of(Role::TextInput, "Style name");
    assert_eq!(name.value.as_deref(), Some("Good 2"));
    keys(vcx, "enter");
    let good = wb.read_with(vcx, |wb, _| wb.state.book.named_style("Good 2").unwrap());
    assert_eq!(
        good.parts,
        StyleParts::NONE
            .with(StylePart::Font, true)
            .with(StylePart::Fill, true)
    );
    wb.update_in(vcx, |wb, window, cx| {
        wb.pick_cell_style(good.name, window, cx);
        wb.open_cell_styles(window, cx);
    });
    vcx.run_until_parked();
    of(Role::ListBox, "Custom");
    assert!(of(Role::ListBoxOption, "Good 2").current);
    // Modify, with a colour changed, reaches the cell; Delete takes it.
    // A screen reader's press reaches the menu over the gallery.
    keys(vcx, "shift-f10");
    let mut presses = seen::presses().into_iter();
    let modify = presses.rfind(|(name, _)| name == "Modify\u{2026}");
    let press = modify.unwrap().1;
    wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
    vcx.run_until_parked();
    wb.update(vcx, |wb, _| {
        let d = wb.cell_styles.dialog.as_mut().unwrap();
        assert_eq!(d.old, Some(good.clone()));
        d.look.fill = Some(Color::rgb(0x112233));
    });
    keys(vcx, "enter");
    assert_eq!(look(&wb, vcx).fill, Some(Color::rgb(0x112233)));
    run(vcx, DeleteCellStyle);
    assert_eq!(look(&wb, vcx), CellStyle::default());
    assert!(wb.read_with(vcx, |wb, _| wb.state.book.named_styles().is_empty()));
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
    assert_eq!(style_name(&wb, vcx).as_deref(), Some("Good 2"));
}

#[gpui::test]
fn merging_takes_the_styles_of_another_window(cx: &mut TestAppContext) {
    let mut theirs = Book::new();
    let mut good = theirs.named_style("Good").unwrap();
    good.look.bold = true;
    let extra = NamedStyle::new("Extra", CellStyle::default(), NumberFormat::general());
    theirs.add_named_style(&good);
    theirs.add_named_style(&extra);
    cx.add_window_view(|_, cx| Workbook::new(theirs, None, None, cx));
    let (wb, vcx) = open(cx);
    run(vcx, MergeCellStyles);
    assert!(of(Role::Button, "OK").disabled);
    of(Role::ListBoxOption, "Untitled");
    let books = wb.read_with(vcx, |wb, _| {
        wb.cell_styles.merge.as_ref().unwrap().books.len()
    });
    assert_eq!(books, 1);
    wb.update(vcx, |wb, cx| {
        wb.cell_styles.merge.as_mut().unwrap().chosen = Some(0);
        cx.notify();
    });
    vcx.run_until_parked();
    keys(vcx, "enter");
    let asked = vcx.pending_prompt().unwrap().0;
    assert_eq!(asked, "Merge styles that have the same names?");
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.book.named_style("extra"), Some(extra));
        assert_eq!(wb.state.book.named_style("Good"), Some(good));
    });
    // Nothing is picked out of the grid by the dialog: it has the cell.
    let at = wb.read_with(vcx, |wb, _| wb.state.active());
    assert_eq!(at, CellRef::new(0, 0));
}
