use std::collections::BTreeSet;

use gpui::accesskit::Toggled;
use gpui::{Entity, TestAppContext, VisualTestContext, size};
use zcel_core::Book;

use super::*;
use crate::ribbon::facts::SparklineFacts;
use crate::ribbon::model;
use crate::ribbon::model::Context as Selection;
use crate::workbook::a11y_shell::{RootFocus, seen};
use crate::workbook::format_cells::Tab;
use crate::workbook::key_bindings;

/// A workbook in a headless window `width` wide, its grid with the
/// keyboard.
fn open(cx: &mut TestAppContext, width: f32) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(width), px(800.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn all(role: Role) -> Vec<Access> {
    seen::last_frame()
        .into_iter()
        .filter(|a| a.role == role)
        .collect()
}

/// What the window was last drawn with, by role and name.
fn find(role: Role, name: &str) -> Access {
    try_find(role, name).unwrap_or_else(|| {
        let names: Vec<_> = all(role).iter().map(|a| a.label.to_string()).collect();
        panic!("no {role:?} named {name:?} among {names:?}")
    })
}

fn try_find(role: Role, name: &str) -> Option<Access> {
    all(role).into_iter().find(|a| a.label == name)
}

fn press(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, item: Item, half: Half) {
    wb.update_in(vcx, |wb, window, cx| {
        wb.ribbon_press(item, half, window, cx)
    });
    vcx.run_until_parked();
}

fn bold(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> bool {
    wb.read_with(vcx, |wb, _| wb.state.style_at(wb.state.active()).bold)
}

fn root(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> RootFocus {
    wb.read_with(vcx, |wb, _| wb.root_focus())
}

fn stops(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<Item> {
    wb.update_in(vcx, |wb, window, cx| {
        let frame = wb.ribbon_frame(window, cx);
        wb.ribbon_stops(&frame, window, cx)
    })
}

fn stage(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, group: &str) -> Stage {
    wb.update_in(vcx, |wb, window, cx| {
        let frame = wb.ribbon_frame(window, cx);
        let (index, _) = frame.group(group).unwrap();
        frame.layout.groups[index].stage
    })
}

#[gpui::test]
fn the_ribbon_reads_as_tabs_groups_and_controls(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    assert_eq!(all(Role::Pane)[0].label, "Ribbon");
    assert_eq!(find(Role::TabList, "Ribbon Tabs").role, Role::TabList);
    let file = find(Role::Button, "File Tab");
    // File opens a view, not a menu.
    assert_eq!((file.popup, file.expanded), (None, Some(false)));

    let tabs: Vec<_> = all(Role::Tab)
        .into_iter()
        .filter(|t| t.label != "Sheet1")
        .map(|t| (t.label.to_string(), t.selected, t.place))
        .collect();
    let labels: Vec<&str> = tabs.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Home",
            "Insert",
            "Page Layout",
            "Formulas",
            "Data",
            "Review",
            "View"
        ]
    );
    assert_eq!(tabs[0], ("Home".into(), Some(true), Some((1, 7))));
    assert_eq!(tabs[1].1, Some(false));
    assert_eq!(
        find(Role::Tab, "Home").access_key.as_deref(),
        Some("Alt, H")
    );
    assert_eq!(all(Role::TabPanel)[0].label, "Home");

    // Home's groups, in order, each with the key that opens it folded.
    let home = content::tab("home").unwrap();
    let groups: Vec<_> = all(Role::Group)
        .into_iter()
        .filter(|g| {
            let key = g.access_key.as_deref().unwrap_or("");
            key.starts_with("Alt, H, Z") && home.groups.iter().any(|h| g.label == h.label)
        })
        .map(|g| g.label.to_string())
        .collect();
    let wanted: Vec<_> = home.groups.iter().map(|g| g.label.to_owned()).collect();
    assert_eq!(groups, wanted);

    // A toggle says on or off, with its keys and what it does.
    let b = find(Role::Button, "Bold");
    assert_eq!(b.toggled, Some(Toggled::False));
    assert_eq!(b.access_key.as_deref(), Some("Alt, H, 1"));
    let bold_keys = if cfg!(target_os = "macos") {
        "\u{2318}B"
    } else {
        "Ctrl+B"
    };
    assert_eq!(b.shortcut.as_deref(), Some(bold_keys));
    assert!(b.description.is_some() && !b.disabled);
    vcx.dispatch_action(crate::workbook::ribbon_actions::ToggleBold);
    assert_eq!(find(Role::Button, "Bold").toggled, Some(Toggled::True));
    assert_eq!(find(Role::Button, "Increase Decimal").toggled, None);
    // The vertical alignments read the cell's: a new cell's is Bottom.
    assert_eq!(
        find(Role::Button, "Top Align").toggled,
        Some(Toggled::False)
    );
    assert_eq!(
        find(Role::Button, "Bottom Align").toggled,
        Some(Toggled::True)
    );

    // The Format Painter is a toggle that runs.
    let painter = find(Role::Button, "Format Painter");
    assert!(!painter.disabled);
    assert_eq!(painter.toggled, Some(Toggled::False));

    // A combo box reads its value; a cell in the workbook's own font
    // reads the font's name.
    let font = find(Role::ComboBox, "Font");
    assert_eq!(
        (font.value.as_deref(), font.popup, font.expanded),
        (Some("Calibri"), Some(HasPopup::Listbox), Some(false))
    );
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("11")
    );
    assert_eq!(
        find(Role::ComboBox, "Number Format").value.as_deref(),
        Some("General")
    );
    // A dropdown has a menu; a split button is a group of its command
    // and the arrow that opens its menu; a launcher is a button.
    let conditional = find(Role::Button, "Conditional Formatting");
    assert_eq!(conditional.popup, Some(HasPopup::Menu));
    assert_eq!(find(Role::Group, "Paste").role, Role::Group);
    assert!(all(Role::Button).iter().any(|b| b.label == "More Options"));
    assert!(find(Role::Button, "Format Cell Font").description.is_some());
    let options = find(Role::Button, "Ribbon Display Options");
    assert_eq!(options.popup, Some(HasPopup::Menu));

    // A command zcel lacks is there, disabled, and says why.
    for (tab, control) in lacking() {
        press(&wb, vcx, Item::Tab(tab.id), Half::Main);
        let name = control.label.trim_end_matches("...");
        let found = all(Role::Button).into_iter().find(|b| b.label == name);
        // One in a folded group is not drawn.
        if let Some(lacking) = found {
            assert!(lacking.disabled, "{name}");
            assert_eq!(lacking.description.as_deref(), Some(MISSING), "{name}");
        }
    }
}

/// The buttons whose command zcel lacks, on tabs that are always there: as
/// they come to be, fewer and in the end none.
fn lacking() -> Vec<(&'static model::Tab, &'static model::Control)> {
    let tabs = crate::ribbon::content::TABS.iter();
    let tabs = tabs.filter(|t| t.context.is_none());
    let all = tabs.flat_map(|t| {
        let controls = t.groups.iter().flat_map(|g| g.controls);
        controls.map(move |c| (t, c))
    });
    all.filter(|(_, c)| matches!(c.run, model::Run::Missing))
        .filter(|(_, c)| !matches!(c.kind, model::Kind::Split { .. }))
        .collect()
}

#[gpui::test]
fn a_press_runs_the_command_or_opens_the_menu(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    assert!(!bold(&wb, vcx));
    press(&wb, vcx, Item::Control("home.font.bold"), Half::Main);
    assert!(bold(&wb, vcx));

    // A combo box's arrow opens its list, and it reads as expanded
    // while the list is open.
    press(&wb, vcx, Item::Control("home.font.font"), Half::Arrow);
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.font.font")));
    assert_eq!(find(Role::ComboBox, "Font").expanded, Some(true));
    assert_eq!(find(Role::ComboBox, "Font Size").expanded, Some(false));
    // Pressed again it closes.
    press(&wb, vcx, Item::Control("home.font.font"), Half::Arrow);
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));

    // A split button's arrow opens its menu; its main half runs.
    press(&wb, vcx, Item::Control("home.font.fill_color"), Half::Arrow);
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.font.fill_color")));
    press(&wb, vcx, Item::Control("home.font.fill_color"), Half::Arrow);
    press(&wb, vcx, Item::Control("home.font.fill_color"), Half::Main);
    let filled = wb.read_with(vcx, |wb, _| {
        wb.state.style_at(wb.state.active()).shown_fill().is_some()
    });
    assert!(filled);

    // A command zcel lacks does nothing; a launcher opens its dialog.
    let painter = Item::Control("home.clipboard.format_painter");
    press(&wb, vcx, painter, Half::Main);
    assert!(!wb.read_with(vcx, |wb, _| wb.is_modal()));
    press(&wb, vcx, Item::Launcher("home.font"), Half::Main);
    assert!(wb.read_with(vcx, |wb, _| wb.format_cells.dialog.is_some()));
    // Under a dialog the ribbon's commands wait.
    assert!(find(Role::Button, "Bold").disabled);

    // File opens the backstage view.
    vcx.simulate_keystrokes("escape");
    press(&wb, vcx, Item::File, Half::Main);
    assert!(wb.read_with(vcx, |wb, _| wb.backstage_open()));
    assert_eq!(find(Role::Button, "File Tab").expanded, Some(true));
}

#[gpui::test]
fn the_groups_fold_as_the_window_narrows_and_a_folded_group_opens(cx: &mut TestAppContext) {
    // (The test window's font is not Segoe UI, so the widths at which
    // the steps come are not Excel's here; `fold`'s own tests check
    // those. This checks that the window follows the fold.)
    let (wb, vcx) = open(cx, 2600.);
    assert_eq!(stage(&wb, vcx, "home.clipboard"), Stage::Template(0));
    assert_eq!(stage(&wb, vcx, "home.styles"), Stage::Template(0));
    assert!(try_find(Role::Button, "Cut").is_some());

    // Narrower, Styles gives way first and Clipboard folds near the end,
    // and what is drawn fits the card.
    let (mut styles_at, mut folded_at) = (None, None);
    for width in (400..=2600).rev().step_by(25) {
        vcx.simulate_resize(size(px(width as f32), px(800.)));
        vcx.run_until_parked();
        if styles_at.is_none() && stage(&wb, vcx, "home.styles") != Stage::Template(0) {
            styles_at = Some(width);
        }
        if folded_at.is_none() && stage(&wb, vcx, "home.clipboard") == Stage::Folded {
            folded_at = Some(width);
            break;
        }
        let (groups, room) = wb.update_in(vcx, |wb, window, cx| {
            let frame = wb.ribbon_frame(window, cx);
            (frame.layout.width, frame.card_w() - OPTIONS_ROOM)
        });
        assert!(groups <= room, "{groups} in {room} at {width}");
    }
    let styles_at = styles_at.expect("Styles gives way");
    let folded_at = folded_at.expect("Clipboard folds");
    assert!(folded_at < styles_at - 500, "{folded_at} and {styles_at}");

    // Folded, it is one button; its controls are not drawn until it opens.
    let button = find(Role::Button, "Clipboard");
    assert_eq!(
        (button.popup, button.expanded),
        (Some(HasPopup::Dialog), Some(false))
    );
    assert!(try_find(Role::Button, "Cut").is_none());
    press(&wb, vcx, Item::Folded("home.clipboard"), Half::Main);
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(true));
    assert!(try_find(Role::Button, "Cut").is_some());
    assert_eq!(find(Role::Group, "Clipboard").role, Role::Group);

    // A command from the popup runs and closes it.
    press(&wb, vcx, Item::Control("home.clipboard.cut"), Half::Main);
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(false));
    assert!(try_find(Role::Button, "Cut").is_none());
}

#[gpui::test]
fn ctrl_f1_keeps_only_the_tabs_and_a_tab_shows_the_band_over_the_grid(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1400.);
    let top = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| (wb.ribbon_height(), wb.grid_top()))
    };
    let (height, grid) = top(&wb, vcx);
    assert_eq!(height, TAB_STRIP_H + BODY_H);
    assert_eq!(all(Role::TabPanel).len(), 1);

    vcx.simulate_keystrokes("ctrl-f1");
    assert_eq!(wb.read_with(vcx, |wb, _| wb.ribbon_mode()), Mode::TabsOnly);
    assert_eq!(top(&wb, vcx), (TAB_STRIP_H, grid - BODY_H));
    assert_eq!(find(Role::TabList, "Ribbon Tabs").role, Role::TabList);
    assert!(all(Role::TabPanel).is_empty());

    // A tab shows the band over the grid, which does not move.
    press(&wb, vcx, Item::Tab("insert"), Half::Main);
    assert_eq!(all(Role::TabPanel)[0].label, "Insert");
    assert_eq!(top(&wb, vcx), (TAB_STRIP_H, grid - BODY_H));
    // A command runs and the band goes.
    press(&wb, vcx, Item::Tab("home"), Half::Main);
    press(&wb, vcx, Item::Control("home.font.bold"), Half::Main);
    assert!(bold(&wb, vcx));
    assert!(all(Role::TabPanel).is_empty());
    // So it does when the selected tab is pressed again.
    press(&wb, vcx, Item::Tab("home"), Half::Main);
    assert_eq!(all(Role::TabPanel).len(), 1);
    press(&wb, vcx, Item::Tab("home"), Half::Main);
    assert!(all(Role::TabPanel).is_empty());

    // Ctrl+F1 again brings the band back into the window.
    vcx.simulate_keystrokes("ctrl-f1");
    assert_eq!(top(&wb, vcx), (height, grid));

    // Ribbon Display Options lists Excel's three, the one in force ticked.
    let names: Vec<(String, bool)> = options_menu(Mode::Always)
        .into_iter()
        .filter_map(|i| match i {
            MenuItem::Action { name, checked, .. } => Some((name.to_string(), checked)),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            ("Full-screen mode".to_owned(), false),
            ("Show tabs only".to_owned(), false),
            ("Always show Ribbon".to_owned(), true),
        ]
    );
    // Full-screen mode leaves a line; the keyboard shows tabs and band
    // over the grid, and Escape puts them away.
    vcx.dispatch_action(RibbonFullScreen);
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.ribbon_mode()),
        Mode::FullScreen
    );
    assert_eq!(top(&wb, vcx).0, EDGE_H);
    assert!(all(Role::TabList).iter().all(|t| t.label != "Ribbon Tabs"));
    vcx.simulate_keystrokes("f10");
    assert_eq!(all(Role::TabPanel).len(), 1);
    assert!(find(Role::Tab, "Home").current);
    assert_eq!(top(&wb, vcx).0, EDGE_H);
    vcx.simulate_keystrokes("escape");
    assert!(all(Role::TabPanel).is_empty());
    vcx.dispatch_action(RibbonAlwaysShow);
    assert_eq!(top(&wb, vcx), (height, grid));
}

#[gpui::test]
fn the_keyboard_reaches_every_part_of_the_ribbon(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    assert_eq!(root(&wb, vcx), RootFocus::Grid);

    // F10 puts the keyboard on the selected tab; the arrows change tabs.
    vcx.simulate_keystrokes("f10");
    assert_eq!(root(&wb, vcx), RootFocus::Ribbon);
    assert!(find(Role::Tab, "Home").current);
    vcx.simulate_keystrokes("right");
    let insert = find(Role::Tab, "Insert");
    assert!(insert.current && insert.selected == Some(true));
    assert_eq!(all(Role::TabPanel)[0].label, "Insert");
    vcx.simulate_keystrokes("left left");
    assert!(find(Role::Button, "File Tab").current);
    vcx.simulate_keystrokes("right");
    assert!(find(Role::Tab, "Home").current);

    // Down goes into the band; Tab and the arrows move along it; Up
    // goes back to the tab; End and Home go to the ends.
    vcx.simulate_keystrokes("down");
    assert!(find(Role::Button, "Paste").current);
    vcx.simulate_keystrokes("tab");
    assert!(find(Role::Button, "Cut").current);
    vcx.simulate_keystrokes("shift-tab right right");
    assert!(find(Role::Button, "Copy").current);
    vcx.simulate_keystrokes("up");
    assert!(find(Role::Tab, "Home").current);
    vcx.simulate_keystrokes("end");
    assert!(find(Role::Button, "Ribbon Display Options").current);
    vcx.simulate_keystrokes("tab");
    assert!(find(Role::Button, "File Tab").current, "Tab goes round");

    // Every control of the tab is a stop, once.
    let all_stops = stops(&wb, vcx);
    let unique: BTreeSet<String> = all_stops.iter().map(|s| format!("{s:?}")).collect();
    assert_eq!(unique.len(), all_stops.len(), "a stop is listed twice");
    let home = content::tab("home").unwrap();
    for group in home.groups {
        for control in group.controls {
            assert!(
                all_stops.contains(&Item::Control(control.id)),
                "{}",
                control.id
            );
        }
    }

    // Enter on Bold runs it and gives the grid the keyboard.
    vcx.simulate_keystrokes("escape");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    vcx.simulate_keystrokes("f10 down");
    let at = |item: Item| all_stops.iter().position(|s| *s == item).unwrap();
    let to_bold = at(Item::Control("home.font.bold")) - at(Item::Control("home.clipboard.paste"));
    for _ in 0..to_bold {
        vcx.simulate_keystrokes("tab");
    }
    assert!(find(Role::Button, "Bold").current);
    vcx.simulate_keystrokes("enter");
    assert!(bold(&wb, vcx));
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    // Typing goes to the cell again.
    vcx.simulate_input("7");
    assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_some()));
    vcx.simulate_keystrokes("escape");

    // Down on a control with a menu opens it, and Escape comes back.
    vcx.simulate_keystrokes("f10 down");
    vcx.simulate_keystrokes("down");
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.clipboard.paste")));
    vcx.simulate_keystrokes("escape");
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    assert_eq!(root(&wb, vcx), RootFocus::Ribbon);
    // A shortcut takes the keyboard back and runs.
    vcx.simulate_keystrokes(crate::workbook::primary("b"));
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    assert!(!bold(&wb, vcx));
}

#[gpui::test]
fn a_folded_groups_popup_keeps_the_keyboard_among_its_controls(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 520.);
    assert_eq!(stage(&wb, vcx, "home.clipboard"), Stage::Folded);
    vcx.simulate_keystrokes("f10 down");
    assert!(find(Role::Button, "Clipboard").current);
    vcx.simulate_keystrokes("enter");
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(true));
    assert!(find(Role::Button, "Paste").current);
    let inside = stops(&wb, vcx);
    assert!(inside.iter().all(|s| match s {
        Item::Control(id) => id.starts_with("home.clipboard."),
        Item::Launcher(id) => *id == "home.clipboard",
        _ => false,
    }));
    // Escape closes the popup and stays on its button.
    vcx.simulate_keystrokes("escape");
    let button = find(Role::Button, "Clipboard");
    assert!(button.current && button.expanded == Some(false));
    vcx.simulate_keystrokes("escape");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn alt_and_a_tabs_keytip_goes_to_that_tab(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    vcx.simulate_keystrokes("alt-n");
    let insert = find(Role::Tab, "Insert");
    assert!(insert.current && insert.selected == Some(true));
    vcx.simulate_keystrokes("alt-w");
    assert!(find(Role::Tab, "View").current);
    // Alt and F opens File's backstage view.
    vcx.simulate_keystrokes("alt-f");
    assert!(wb.read_with(vcx, |wb, _| wb.backstage_open()));
    vcx.simulate_keystrokes("escape escape");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    // A letter no tab has is left to its own binding.
    vcx.simulate_keystrokes("alt-q");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
}

#[gpui::test]
fn the_colour_buttons_apply_the_colour_last_chosen_from_their_menus(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let fill = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            wb.state.style_at(wb.state.active()).shown_fill()
        })
    };
    let button = Item::Control("home.font.fill_color");
    press(&wb, vcx, button, Half::Main);
    let yellow = fill(&wb, vcx);
    assert!(yellow.is_some());
    // Blue from the menu, by its access letter: the cell is blue, and
    // the button gives blue from now on.
    press(&wb, vcx, button, Half::Arrow);
    wb.update(vcx, |wb, _| wb.show_menu_cues());
    vcx.simulate_keystrokes("b");
    let blue = fill(&wb, vcx);
    assert!(blue.is_some() && blue != yellow);
    vcx.simulate_keystrokes("down");
    assert_eq!(fill(&wb, vcx), None);
    press(&wb, vcx, button, Half::Main);
    assert_eq!(fill(&wb, vcx), blue);
    // No Fill clears the cell and leaves the button blue.
    press(&wb, vcx, button, Half::Arrow);
    vcx.simulate_keystrokes("n");
    assert_eq!(fill(&wb, vcx), None);
    press(&wb, vcx, button, Half::Main);
    assert_eq!(fill(&wb, vcx), blue);
}

#[gpui::test]
fn the_font_size_and_number_format_boxes_are_typed_in(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let style = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.state.style_at(wb.state.active()))
    };
    // A press on the Size box selects its text; what is typed replaces
    // it, and Enter applies it and gives the grid the keyboard.
    press(&wb, vcx, Item::Control("home.font.font_size"), Half::Main);
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb
            .ribbon_text()
            .map(|t| t.selected_text().to_owned())),
        Some("11".to_owned())
    );
    vcx.simulate_input("10.5");
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("10.5")
    );
    vcx.simulate_keystrokes("enter");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("10.5")
    );
    vcx.simulate_keystrokes(crate::workbook::primary("z"));
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("11")
    );
    // A size Excel refuses changes nothing; Escape drops what was typed.
    press(&wb, vcx, Item::Control("home.font.font_size"), Half::Main);
    vcx.simulate_input("500");
    vcx.simulate_keystrokes("enter");
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("11")
    );
    press(&wb, vcx, Item::Control("home.font.font_size"), Half::Main);
    vcx.simulate_input("20");
    vcx.simulate_keystrokes("escape");
    assert_eq!(
        find(Role::ComboBox, "Font Size").value.as_deref(),
        Some("11")
    );
    assert!(wb.read_with(vcx, |wb, _| wb.ribbon_text().is_none()));
    assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_none()));

    // The Font box takes a name, in the list's spelling if it is there.
    // KeyTips reach it where they are offered; macOS has none.
    if cfg!(target_os = "macos") {
        press(&wb, vcx, Item::Control("home.font.font"), Half::Main);
    } else {
        vcx.simulate_keystrokes("alt-h f f");
    }
    assert!(wb.read_with(vcx, |wb, _| wb.ribbon_text().is_some()));
    vcx.simulate_input("Some Font");
    vcx.simulate_keystrokes("enter");
    assert_eq!(
        style(&wb, vcx).font_family,
        Some(FontFamily::named("Some Font"))
    );
    // The Number Format box takes a format's name or a format code.
    press(
        &wb,
        vcx,
        Item::Control("home.number.number_format"),
        Half::Main,
    );
    vcx.simulate_input("percent");
    vcx.simulate_keystrokes("enter");
    assert_eq!(
        find(Role::ComboBox, "Number Format").value.as_deref(),
        Some("Percent")
    );
    press(
        &wb,
        vcx,
        Item::Control("home.number.number_format"),
        Half::Main,
    );
    vcx.simulate_input("0.000");
    vcx.simulate_keystrokes("enter");
    let code = wb.read_with(vcx, |wb, _| {
        wb.state
            .format_at(wb.state.active())
            .map(|f| f.code().to_owned())
    });
    assert_eq!(code.as_deref(), Some("0.000"));
    // Down in a box opens its list.
    press(&wb, vcx, Item::Control("home.font.font"), Half::Main);
    vcx.simulate_keystrokes("down");
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.font.font")));
}

#[gpui::test]
fn the_font_box_completes_a_name_as_it_is_typed(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    press(&wb, vcx, Item::Control("home.font.font"), Half::Main);
    let fonts = ["Arial", "Arial Narrow", "Calibri", "Cambria"].map(String::from);
    wb.update(vcx, |wb, _| wb.ribbon.fonts = fonts.to_vec());
    let shown = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let text = wb.ribbon_text().unwrap();
            (text.text().to_owned(), text.selected_text().to_owned())
        })
    };
    vcx.simulate_input("c");
    assert_eq!(shown(&wb, vcx), ("Calibri".to_owned(), "alibri".to_owned()));
    vcx.simulate_input("a");
    vcx.simulate_input("m");
    assert_eq!(shown(&wb, vcx), ("Cambria".to_owned(), "bria".to_owned()));
    // Backspace takes the completion away and does not bring it back.
    vcx.simulate_keystrokes("backspace");
    assert_eq!(shown(&wb, vcx), ("Cam".to_owned(), String::new()));
    vcx.simulate_input("b");
    vcx.simulate_keystrokes("enter");
    let family = wb.read_with(vcx, |wb, _| {
        wb.state.style_at(wb.state.active()).font_family
    });
    assert_eq!(family, Some(FontFamily::named("Cambria")));
}

#[gpui::test]
fn a_band_too_narrow_for_its_folded_groups_scrolls_under_two_arrows(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 300.);
    let scrolled = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.update_in(vcx, |wb, window, cx| {
            let frame = wb.ribbon_frame(window, cx);
            (frame.scroll, frame.overflow())
        })
    };
    let (at, overflow) = scrolled(&wb, vcx);
    assert!(at == 0. && overflow > 0., "{overflow}");
    // At the start only the arrow to the right is there.
    assert!(try_find(Role::Button, "Scroll Left").is_none());
    assert!(try_find(Role::Button, "Scroll Right").is_some());
    // The keyboard brings what it goes to into view: End is the last
    // group, and then both arrows are there or only the left one.
    vcx.simulate_keystrokes("f10 down end left");
    let (at, _) = scrolled(&wb, vcx);
    assert!(at > 0., "{at}");
    assert!(try_find(Role::Button, "Scroll Left").is_some());
    vcx.simulate_keystrokes("escape");
    // A wide window has none, and nothing stays scrolled.
    vcx.simulate_resize(size(px(1900.), px(800.)));
    vcx.run_until_parked();
    assert_eq!(scrolled(&wb, vcx), (0., 0.));
    assert!(try_find(Role::Button, "Scroll Right").is_none());

    assert_eq!(reveal(0., 300., 50., 200., 16.), 166.);
    assert_eq!(reveal(166., 100., 50., 200., 16.), 84.);
    assert_eq!(reveal(84., 150., 50., 200., 16.), 84.);
    assert!(scroll_step(200.) < 200.);
}

#[gpui::test]
fn the_table_styles_gallery_shows_styles_and_a_press_applies_one(cx: &mut TestAppContext) {
    use zcel_core::{CellRange, CellRef};
    let (wb, vcx) = open(cx, 2400.);
    wb.update(vcx, |wb, cx| {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        wb.state.insert_table(range, true).unwrap();
        wb.state.select(CellRef::new(1, 1), false);
        cx.notify();
    });
    press(&wb, vcx, Item::Tab("table_design"), Half::Main);
    let gallery = find(Role::ListBox, "Quick Styles");
    assert!(!gallery.disabled);
    let styles: Vec<Access> = all(Role::ListBoxOption)
        .into_iter()
        .filter(|a| a.label.starts_with("TableStyle"))
        .collect();
    assert!(styles.len() >= 3, "{}", styles.len());
    assert_eq!(styles[0].place, Some((1, styles.len())));
    // All in one row: none under the band.
    let mut at = |i: usize| {
        let id = format!("table_design.table_styles.quick_styles-{i}");
        vcx.debug_bounds(id.leak()).expect("shown")
    };
    assert_eq!(at(styles.len() - 1).top(), at(0).top());
    let style = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let table = wb.state.active_table().unwrap();
            table.style.as_ref().map(|s| s.name.clone())
        })
    };
    // The second style shown is not the table's; pressing it makes it so.
    let wanted = styles
        .iter()
        .find(|a| a.selected != Some(true))
        .unwrap()
        .label
        .to_string();
    assert_ne!(style(&wb, vcx).as_deref(), Some(wanted.as_str()));
    let previews = wb.read_with(vcx, |wb, _| wb.gallery_previews(TABLE_STYLES, 7));
    let pick = previews
        .into_iter()
        .find(|p| p.name == wanted)
        .unwrap()
        .pick;
    wb.update_in(vcx, |wb, window, cx| pick(wb, window, cx));
    vcx.run_until_parked();
    assert_eq!(style(&wb, vcx).as_deref(), Some(wanted.as_str()));
    assert_eq!(find(Role::ListBoxOption, &wanted).selected, Some(true));
    // More opens the whole gallery.
    assert_eq!(
        find(Role::Button, "Quick Styles").popup,
        Some(HasPopup::Dialog)
    );
}

#[gpui::test]
fn contextual_tabs_come_with_the_selection_and_leave_home_selected(cx: &mut TestAppContext) {
    use zcel_core::{CellRange, CellRef};
    let (wb, vcx) = open(cx, 2400.);
    let selected = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        all(Role::TabPanel)[0].label.to_string()
    };
    let go = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext, row: u32| {
        wb.update(vcx, |wb, cx| {
            wb.state.select(CellRef::new(row, 0), false);
            cx.notify();
        });
    };
    press(&wb, vcx, Item::Tab("data"), Half::Main);
    assert!(try_find(Role::Tab, "Table Design").is_none());
    // A table just made selects Table Design.
    wb.update(vcx, |wb, cx| {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        wb.state.insert_table(range, true).unwrap();
        cx.notify();
    });
    assert_eq!(selected(vcx), "Table Design");
    assert_eq!(find(Role::Tab, "Table Design").selected, Some(true));
    // Out of the table the tab goes, and Home is selected, as in Excel,
    // though Data was selected before.
    go(&wb, vcx, 10);
    assert_eq!(selected(vcx), "Home");
    assert!(try_find(Role::Tab, "Table Design").is_none());
    // Back in the table, the tab is only offered.
    go(&wb, vcx, 1);
    assert_eq!(selected(vcx), "Home");
    assert_eq!(find(Role::Tab, "Table Design").selected, Some(false));
}

/// The keys of the KeyTip badges drawn.
fn badges(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<&'static str> {
    wb.update_in(vcx, |wb, window, cx| {
        wb.key_tip_badges(window, cx)
            .into_iter()
            .map(|(keys, _, _)| keys)
            .collect()
    })
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn alt_shows_the_tabs_keytips_and_a_tabs_letter_those_of_its_commands(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    assert!(badges(&wb, vcx).is_empty());
    vcx.simulate_keystrokes("f10");
    // File, the tabs, and the Quick Access buttons where zcel draws the
    // title bar.
    let shown = badges(&wb, vcx);
    for keys in ["F", "H", "N", "P", "M", "A", "R", "W"] {
        assert!(shown.contains(&keys), "{keys} of {shown:?}");
    }
    assert!(!shown.contains(&"V"), "no command's badge yet");

    // H selects Home (it is selected already) and shows its commands'.
    vcx.simulate_keystrokes("n");
    assert_eq!(all(Role::TabPanel)[0].label, "Insert");
    // A command zcel lacks has its badge, dimmed.
    let badge = |keys: &'static str, vcx: &mut VisualTestContext| {
        wb.update_in(vcx, |wb, window, cx| {
            let badges = wb.key_tip_badges(window, cx).into_iter();
            badges.map(|(k, _, on)| (k, on)).find(|(k, _)| *k == keys)
        })
    };
    vcx.simulate_keystrokes("escape");
    for (tab, control) in lacking() {
        let typed = |keys: &str| {
            let keys = keys.to_lowercase();
            keys.chars().map(String::from).collect::<Vec<_>>().join(" ")
        };
        vcx.simulate_keystrokes(&typed(tab.keytip));
        // One in a folded group has none yet.
        if let Some(badge) = badge(control.keytip, vcx) {
            assert_eq!(badge, (control.keytip, false));
            // The keys of a disabled command do nothing.
            vcx.simulate_keystrokes(&typed(control.keytip));
            assert_eq!(root(&wb, vcx), RootFocus::Ribbon, "{}", control.id);
            assert_eq!(all(Role::TabPanel)[0].label, tab.label);
        }
        // Back to those of the tabs, some of which a command has too.
        let tabs = ["H", "N", "P", "M", "A", "R", "W"];
        while !tabs.iter().all(|t| badges(&wb, vcx).contains(t)) {
            vcx.simulate_keystrokes("escape");
        }
    }
    vcx.simulate_keystrokes("h");
    assert_eq!(all(Role::TabPanel)[0].label, "Home");
    let shown = badges(&wb, vcx);
    for keys in ["V", "X", "1", "FP", "FF", "FS", "FN", "ZR"] {
        assert!(shown.contains(&keys), "{keys} of {shown:?}");
    }
    assert!(!shown.contains(&"F"), "the tabs' badges are gone");
    assert_eq!(badge("FO", vcx), Some(("FO", true)));

    // F narrows to the KeyTips that begin with it; Escape brings the
    // rest back, then the tabs', then gives the grid the keyboard.
    vcx.simulate_keystrokes("f");
    let shown = badges(&wb, vcx);
    assert!(shown.iter().all(|keys| keys.starts_with('F')), "{shown:?}");
    assert!(shown.len() > 3);
    vcx.simulate_keystrokes("escape");
    assert!(badges(&wb, vcx).contains(&"V"));
    vcx.simulate_keystrokes("escape");
    assert!(badges(&wb, vcx).contains(&"F"));
    vcx.simulate_keystrokes("escape");
    assert!(badges(&wb, vcx).is_empty());
    assert_eq!(root(&wb, vcx), RootFocus::Grid);

    // Alt, H, 1 makes the cell bold and gives the grid the keyboard; a
    // key typed meanwhile never reaches the cell.
    vcx.simulate_keystrokes("f10 h q 1");
    assert!(bold(&wb, vcx));
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    assert!(badges(&wb, vcx).is_empty());
    assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_none()));
    // Alt and H together is Alt and then H.
    vcx.simulate_keystrokes("alt-h 1");
    assert!(!bold(&wb, vcx));
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn an_arrow_puts_the_keytips_away_and_moves_along_the_ribbon(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    // Ctrl with an arrow goes from group to group.
    vcx.simulate_keystrokes("f10 down ctrl-right");
    assert!(find(Role::ComboBox, "Font").current);
    vcx.simulate_keystrokes("ctrl-right ctrl-left ctrl-left");
    assert!(find(Role::Button, "Paste").current);
    assert_eq!(root(&wb, vcx), RootFocus::Ribbon);
    vcx.simulate_keystrokes("escape");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    vcx.simulate_keystrokes("f10 right");
    assert!(badges(&wb, vcx).is_empty());
    assert!(find(Role::Tab, "Insert").current);
    assert_eq!(root(&wb, vcx), RootFocus::Ribbon);
    // From the commands' badges too.
    vcx.simulate_keystrokes("escape alt-h down");
    assert!(badges(&wb, vcx).is_empty());
    assert!(find(Role::Button, "Paste").current);
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn a_keytip_opens_a_menu_with_its_access_keys_or_a_folded_group(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    // A split button's KeyTip opens its menu, and a letter chooses there.
    vcx.simulate_keystrokes("alt-h h");
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.font.fill_color")));
    assert!(badges(&wb, vcx).is_empty());
    // Escape closes the menu and shows the commands' badges again, the
    // keyboard on the button; then the tabs', then the grid.
    vcx.simulate_keystrokes("escape");
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    assert_eq!(root(&wb, vcx), RootFocus::Ribbon);
    assert!(badges(&wb, vcx).contains(&"FF"));
    vcx.simulate_keystrokes("escape");
    assert!(badges(&wb, vcx).contains(&"N"));
    vcx.simulate_keystrokes("escape");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    // Alt, F opens the backstage view with a badge on each item of
    // its navigation; an item's letter shows its page.
    use crate::workbook::backstage::Item as Nav;
    let file_tips = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.ribbon.file_tips)
    };
    let page = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.backstage.page)
    };
    vcx.simulate_keystrokes("f10 f");
    assert_eq!(page(&wb, vcx), Some(Nav::Home));
    assert!(file_tips(&wb, vcx));
    let places = wb.read_with(vcx, |wb, _| wb.backstage_nav_places(800.));
    assert_eq!(places.len(), Nav::NAV.len());
    assert!(places.windows(2).all(|w| w[0].1.1 < w[1].1.1));
    vcx.simulate_keystrokes("i");
    assert_eq!(page(&wb, vcx), Some(Nav::Info));
    assert!(!file_tips(&wb, vcx));
    // Alt shows them again; Escape puts them away, then closes the view.
    vcx.simulate_keystrokes("f10");
    assert!(file_tips(&wb, vcx));
    vcx.simulate_keystrokes("escape");
    assert!(!file_tips(&wb, vcx));
    assert_eq!(page(&wb, vcx), Some(Nav::Info));
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), None);
    assert_eq!(root(&wb, vcx), RootFocus::Grid);

    // A folded group's KeyTip opens it and shows its commands' KeyTips.
    vcx.simulate_resize(size(px(520.), px(800.)));
    vcx.run_until_parked();
    assert_eq!(stage(&wb, vcx, "home.clipboard"), Stage::Folded);
    vcx.simulate_keystrokes("alt-h");
    let shown = badges(&wb, vcx);
    assert!(shown.contains(&"ZL") && !shown.contains(&"X"), "{shown:?}");
    vcx.simulate_keystrokes("z l");
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(true));
    let shown = badges(&wb, vcx);
    assert!(shown.contains(&"X") && shown.contains(&"V"), "{shown:?}");
    assert!(!shown.contains(&"ZL"));
    // Escape closes the group and shows the tab's KeyTips again.
    vcx.simulate_keystrokes("escape");
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(false));
    assert!(badges(&wb, vcx).contains(&"ZL"));
    vcx.simulate_keystrokes("z l x");
    assert_eq!(root(&wb, vcx), RootFocus::Grid, "Cut ran");
    assert_eq!(find(Role::Button, "Clipboard").expanded, Some(false));
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn alt_and_a_digit_presses_a_quick_access_button(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    vcx.simulate_keystrokes("f10");
    if !badges(&wb, vcx).contains(&"2") {
        // The system draws this window's title bar: no buttons to number.
        return;
    }
    vcx.simulate_keystrokes("escape ctrl-b");
    assert!(bold(&wb, vcx));
    vcx.simulate_keystrokes("alt-2");
    assert!(!bold(&wb, vcx), "Undo");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    vcx.simulate_keystrokes("f10 3");
    assert!(bold(&wb, vcx), "Redo");
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn alt_e_s_still_opens_paste_special_as_excel_2003s_menus_did(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    vcx.simulate_keystrokes("alt-o");
    assert_eq!(root(&wb, vcx), RootFocus::Grid);
    vcx.simulate_keystrokes("e");
    assert!(wb.read_with(vcx, |wb, _| wb.format_cells.dialog.is_some()));
    vcx.simulate_keystrokes("escape");
    // A key no sequence has drops it, and is not typed into the cell.
    vcx.simulate_keystrokes("alt-o q");
    assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_none()));
    vcx.simulate_keystrokes("e");
    assert!(wb.read_with(vcx, |wb, _| wb.format_cells.dialog.is_none()));
}

/// The names of the actions `items` run, submenus included.
fn names(items: &[MenuItem], path: &str, out: &mut Vec<(String, String)>) {
    for item in items {
        match item {
            MenuItem::Action { name, action, .. } => {
                out.push((action.name().to_owned(), format!("{path} > {name}")));
            }
            MenuItem::Submenu(menu) => {
                names(&menu.items, &format!("{path} > {}", menu.name), out);
            }
            _ => {}
        }
    }
}

/// The commands of the old menu bar whose new place is not the ribbon,
/// one of its menus or a shortcut, with where each is
/// (`docs/design-ribbon.md`, "Where the menu bar's commands go").
const ELSEWHERE: &[(&str, &str)] = &[
    ("zcel::ReplyToComment", "the cell's context menu"),
    ("zcel::EditComment", "the cell's context menu"),
    ("zcel::ResolveComment", "the cell's context menu"),
    ("zcel::RemovePivot", "the PivotTable's context menu"),
    ("zcel::PivotValueSettings", "the PivotTable's context menu"),
];

#[test]
fn every_command_of_the_menu_bar_is_still_within_reach() {
    let selections = [
        Selection::Table,
        Selection::PivotTable,
        Selection::Chart,
        Selection::Picture,
        Selection::Sparkline,
    ];
    let full = Facts {
        contexts: selections.to_vec(),
        drawing: true,
        table: Some(Default::default()),
        sparkline: Some(SparklineFacts {
            kind: zcel_core::SparklineKind::Line,
            high: false,
            low: false,
            negative: false,
            first: false,
            last: false,
            markers: false,
        }),
        ..Facts::default()
    };
    let locked = Facts {
        sheet_protected: true,
        workbook_protected: true,
        split: true,
        frozen: true,
        ..full.clone()
    };
    let mut reach: Vec<(String, String)> = Vec::new();
    for facts in [Facts::default(), full, locked] {
        for tab in content::TABS {
            for group in tab.groups {
                for control in group.controls.iter().chain(&group.launcher) {
                    let place = format!("{} > {}", tab.label, control.label);
                    if let Run::Action(action) = control.run {
                        reach.push((action(&facts).name().to_owned(), place.clone()));
                    }
                    match control.kind {
                        Kind::Split { menu }
                        | Kind::Dropdown { menu }
                        | Kind::Combo { menu, .. } => names(&menu(&facts), &place, &mut reach),
                        _ => {}
                    }
                }
            }
        }
    }
    names(&file_menu(), "File", &mut reach);
    names(
        &options_menu(Mode::Always),
        "Ribbon Display Options",
        &mut reach,
    );
    for binding in key_bindings() {
        reach.push((binding.action().name().to_owned(), "a shortcut".into()));
    }
    let reach: BTreeSet<&str> = reach.iter().map(|(name, _)| name.as_str()).collect();

    let mut bar = Vec::new();
    for menu in crate::workbook::menus() {
        names(&menu.items, &menu.name, &mut bar);
    }
    assert!(bar.len() > 150, "the menu bar's commands were not read");
    let lost: Vec<String> = bar
        .iter()
        .filter(|(name, _)| !reach.contains(name.as_str()))
        .filter(|(name, _)| !ELSEWHERE.iter().any(|(e, _)| e == name))
        .map(|(name, path)| format!("{path} ({name})"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    assert!(
        lost.is_empty(),
        "on no ribbon tab, menu or shortcut:\n{}",
        lost.join("\n")
    );
    // Nothing is excused that has a place after all.
    for (name, why) in ELSEWHERE {
        assert!(!reach.contains(name), "{name} ({why}) is within reach");
    }
}

#[gpui::test]
fn the_search_box_is_given_the_ribbons_commands_by_tab_and_group(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let menus = wb.read_with(vcx, |wb, _| wb.ribbon_command_menus());
    let font = menus
        .iter()
        .find(|m| m.name == "Home \u{203a} Font")
        .expect("Home's Font group");
    let mut found = Vec::new();
    names(&font.items, "", &mut found);
    assert!(found.iter().any(|(_, path)| path == " > Bold"));
    assert!(
        found
            .iter()
            .any(|(_, path)| path.starts_with(" > Borders > "))
    );
    // What zcel lacks is not offered; File and the display options are.
    let mut all = Vec::new();
    for menu in &menus {
        names(&menu.items, &menu.name, &mut all);
    }
    let missing = gpui::NoAction.name();
    assert!(all.iter().all(|(name, _)| name != missing));
    assert!(all.iter().any(|(_, path)| path == "File > Exit"));
    assert!(all.len() > 200, "{}", all.len());
    // A contextual tab's commands come with the selection only.
    assert!(menus.iter().all(|m| !m.name.starts_with("Table Design")));
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn keytips_work_while_a_cell_is_edited_and_leave_the_entry_going(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 2400.);
    vcx.simulate_input("x");
    vcx.run_until_parked();
    let editing = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.state.editor().is_some())
    };
    assert!(editing(&wb, vcx));
    // As in Excel, the badges show; those of what an entry rules out
    // are dimmed.
    vcx.simulate_keystrokes("f10 h");
    let shown = wb.update_in(vcx, |wb, window, cx| wb.key_tip_badges(window, cx));
    let enabled = |keys: &str| shown.iter().find(|b| b.0 == keys).map(|b| b.2);
    assert_eq!(enabled("1"), Some(true));
    assert_eq!(enabled("FF"), Some(true));
    assert_eq!(enabled("W"), Some(false), "Wrap Text");
    // Alt, H, 1 makes what is typed next bold, and the entry goes on.
    vcx.simulate_keystrokes("1");
    assert!(badges(&wb, vcx).is_empty());
    assert!(editing(&wb, vcx));
    assert_eq!(find(Role::Button, "Bold").toggled, Some(Toggled::True));
    vcx.simulate_input("y");
    vcx.run_until_parked();
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb
            .state
            .editor()
            .map(|e| e.buffer.text().to_string())),
        Some("xy".to_string())
    );
    // A tab can be changed meanwhile.
    vcx.simulate_keystrokes("f10 n escape escape");
    assert_eq!(all(Role::TabPanel)[0].label, "Insert");
    assert!(editing(&wb, vcx));
}

/// The stack the window is drawn on in `the_window_draws_on_a_small_stack`:
/// half of the 1 MB Windows gave zcel's main thread before `build.rs` set
/// it to 8 MB. An unoptimised first frame used 860 KB of that 1 MB until
/// `Workbook::render` and the ribbon's `control_el` were split into
/// functions of their own (about 310 KB after); the test is there so
/// that such growth fails here, not at a user's start-up. Test threads
/// have 2 MB, which hid it before.
const SMALL_STACK: usize = 512 * 1024;

/// Draws every tab of the ribbon, the contextual ones too, a folded
/// group's popup, the KeyTips, the backstage view, a dialog and a task
/// pane, on a thread with `SMALL_STACK`. Overflowing it aborts the test
/// binary, which fails the run as surely as an assertion.
#[test]
fn the_window_draws_on_a_small_stack() {
    let drawn = std::thread::Builder::new()
        .name("small stack".into())
        .stack_size(SMALL_STACK)
        .spawn(|| {
            let mut cx = TestAppContext::single();
            draw_everything(&mut cx);
            cx.quit();
        })
        .unwrap()
        .join();
    assert!(drawn.is_ok(), "drawing on a small stack panicked");
}

fn draw_everything(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let tabs: Vec<(&'static str, &'static str)> =
        content::TABS.iter().map(|t| (t.id, t.label)).collect();
    wb.update(vcx, |wb, cx| {
        use crate::ribbon::model::Context as C;
        wb.ribbon.forced = vec![
            C::Table,
            C::PivotTable,
            C::PivotChart,
            C::Chart,
            C::Picture,
            C::Shape,
            C::Diagram,
            C::Sparkline,
            C::HeaderFooter,
            C::Slicer,
            C::Timeline,
            C::Equation,
        ];
        cx.notify();
    });
    vcx.run_until_parked();
    for (id, label) in tabs {
        wb.update(vcx, |wb, cx| {
            wb.ribbon.tabs.select(id);
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(find(Role::TabPanel, label).label, label, "{id} was drawn");
    }
    // The KeyTips of Home's commands.
    wb.update(vcx, |wb, cx| {
        wb.ribbon.tabs.select("home");
        wb.ribbon.keys = Some(Item::Tab("home"));
        wb.ribbon.tips = Some(KeyTips::at(Level::Commands));
        cx.notify();
    });
    vcx.run_until_parked();
    // A folded group's popup, in a narrow window.
    vcx.simulate_resize(size(px(640.), px(800.)));
    vcx.run_until_parked();
    wb.update(vcx, |wb, cx| {
        wb.ribbon.keys = None;
        wb.ribbon.tips = None;
        cx.notify();
    });
    let folded = wb.update_in(vcx, |wb, window, cx| {
        let frame = wb.ribbon_frame(window, cx);
        frame
            .tab
            .groups
            .iter()
            .zip(&frame.layout.groups)
            .find(|(_, l)| l.stage == Stage::Folded)
            .map(|(g, _)| g.id)
            .expect("a group folds at 640 px")
    });
    press(&wb, vcx, Item::Folded(folded), Half::Main);
    assert!(wb.read_with(vcx, |wb, _| wb.ribbon.folded == Some(folded)));
    vcx.simulate_resize(size(px(1900.), px(800.)));
    vcx.run_until_parked();
    // A task pane, the backstage view, then a dialog over the ribbon.
    wb.update_in(vcx, |wb, window, cx| {
        wb.open_task_pane(super::super::task_pane::PaneId::Comments, window, cx);
    });
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.backstage_open()));
    wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, window, cx| wb.open_format_cells(window, cx));
    vcx.run_until_parked();
    assert!(
        wb.read_with(vcx, |wb, _| wb.is_modal()),
        "Format Cells is open"
    );
    // Each page of it, with the lines between cells a range has, and the
    // dialogs that open over it.
    vcx.simulate_keystrokes("escape");
    let end = zcel_core::CellRef::new(2, 2);
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select(end, true)));
    for page in Tab::ALL {
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_format_cells_on(page, window, cx)
        });
        vcx.run_until_parked();
        assert_eq!(find(Role::Tab, page.label()).selected, Some(true));
    }
    for (keys, title) in [("alt-m", "Colors"), ("alt-i", "Fill Effects")] {
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_format_cells_on(Tab::Fill, window, cx)
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
        find(Role::Dialog, title);
        vcx.simulate_keystrokes("escape");
    }
    // The Cell Styles gallery, and Format Cells over the Style dialog.
    vcx.simulate_keystrokes("escape");
    vcx.dispatch_action(super::super::ribbon_actions::CellStyles);
    vcx.run_until_parked();
    find(Role::ListBox, "Themed Cell Styles");
    vcx.simulate_keystrokes("alt-n alt-o");
    vcx.run_until_parked();
    find(Role::Dialog, "Style");
    find(Role::Dialog, "Format Cells");
    vcx.simulate_keystrokes("escape escape");
    // The Colors dialog's other page, which a colour off the honeycomb
    // opens it on.
    wb.update_in(vcx, |wb, window, cx| {
        let odd = Some(zcel_core::Color::rgb(0x1F75FE));
        wb.open_more_colors(odd, |_, _, _, _| {}, window, cx);
    });
    vcx.run_until_parked();
    assert_eq!(find(Role::Tab, "Custom").selected, Some(true));
}

/// The fold of the selected tab, as fitted for the last frame.
fn fitted(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Rc<Layout> {
    wb.read_with(vcx, |wb, _| wb.ribbon.fitted.borrow().clone().unwrap().2)
}

#[gpui::test]
fn the_tab_is_fitted_once_until_the_tab_or_the_width_changes(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let first = fitted(&wb, vcx);
    // Another frame, the selection moved: the same fold.
    wb.update(vcx, |wb, cx| {
        wb.state.arrow(zcel_core::Direction::Down, false);
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(Rc::ptr_eq(&first, &fitted(&wb, vcx)));
    // The popups and the badges drew from the frame the ribbon drew.
    let drawn = wb.read_with(vcx, |wb, _| wb.ribbon.drawn.clone().unwrap());
    assert!(Rc::ptr_eq(&first, &drawn.layout));
    // A narrower window, or another tab, is fitted again.
    vcx.simulate_resize(size(px(900.), px(800.)));
    vcx.run_until_parked();
    let narrow = fitted(&wb, vcx);
    assert!(!Rc::ptr_eq(&first, &narrow));
    assert!(narrow.width < first.width);
    press(&wb, vcx, Item::Tab("insert"), Half::Main);
    assert!(!Rc::ptr_eq(&narrow, &fitted(&wb, vcx)));
}

#[gpui::test]
fn a_table_brought_back_by_undo_or_redo_is_offered_not_selected(cx: &mut TestAppContext) {
    use zcel_core::{CellRange, CellRef};
    let (wb, vcx) = open(cx, 2400.);
    let selected = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        all(Role::TabPanel)[0].label.to_string()
    };
    wb.update(vcx, |wb, cx| {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        wb.state.insert_table(range, true).unwrap();
        cx.notify();
    });
    assert_eq!(selected(vcx), "Table Design");
    press(&wb, vcx, Item::Tab("home"), Half::Main);
    // Undo takes the table away, Redo brings it back: Home stays, as
    // Excel stays where it was when Undo brings back a chart it cut.
    vcx.dispatch_action(super::super::Undo);
    assert_eq!(selected(vcx), "Home");
    vcx.dispatch_action(super::super::Redo);
    assert_eq!(selected(vcx), "Home");
    assert_eq!(find(Role::Tab, "Table Design").selected, Some(false));
}

#[gpui::test]
fn a_dialog_or_another_window_takes_the_keyboard_and_the_badges(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let held = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            wb.ribbon.keys.is_some() || wb.ribbon.tips.is_some()
        })
    };
    vcx.simulate_keystrokes("f10");
    assert!(held(&wb, vcx), "F10 shows the badges");
    // A dialog opens while they show, as a notice does: its keys are its own.
    wb.update_in(vcx, |wb, window, cx| wb.open_format_cells(window, cx));
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
    assert!(!held(&wb, vcx));
    assert!(badges(&wb, vcx).is_empty());
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn the_badges_go_when_the_window_loses_the_keyboard(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    vcx.simulate_keystrokes("f10 h");
    assert!(!badges(&wb, vcx).is_empty(), "Home's badges show");
    vcx.deactivate_window();
    vcx.run_until_parked();
    assert!(badges(&wb, vcx).is_empty());
    assert!(!wb.read_with(vcx, |wb, _| wb.ribbon_has_keyboard()));
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn a_menu_a_keytip_opens_takes_excels_letters(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    press(&wb, vcx, Item::Control("home.font.bold"), Half::Main);
    assert!(bold(&wb, vcx));
    // Alt, H, E opens Clear; A is Clear All there, as in Excel (the
    // menu's own choice gave A to Clear Comments and Notes).
    vcx.simulate_keystrokes("alt-h e");
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.editing.clear")));
    vcx.simulate_keystrokes("a");
    vcx.run_until_parked();
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    assert!(!bold(&wb, vcx), "Clear All took the bold away");
}

#[gpui::test]
fn alt_with_enter_or_down_keeps_its_own_meaning(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    let text = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            wb.state.editor().map(|e| e.buffer.text().to_string())
        })
    };
    vcx.simulate_input("a");
    vcx.run_until_parked();
    // Alt+Enter breaks the line of the entry; no badge shows.
    vcx.simulate_keystrokes("alt-enter");
    vcx.simulate_input("b");
    vcx.run_until_parked();
    assert_eq!(text(&wb, vcx), Some("a\nb".to_string()));
    assert!(badges(&wb, vcx).is_empty());
    assert!(!wb.read_with(vcx, |wb, _| wb.ribbon_has_keyboard()));
    vcx.simulate_keystrokes("enter");
    // Alt+Down and Alt+= leave the ribbon alone too.
    for keys in ["alt-down", "alt-="] {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
        assert!(badges(&wb, vcx).is_empty(), "{keys}");
        assert!(
            !wb.read_with(vcx, |wb, _| wb.ribbon_has_keyboard()),
            "{keys}"
        );
        vcx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn borders_runs_the_border_last_chosen_and_bottom_border_before(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 2400.);
    // Nothing chosen yet: the command half rules under the selection,
    // as Excel's does, and its arrow opens.
    let main = || {
        all(Role::Button)
            .into_iter()
            .find(|n| n.label == "Borders")
            .expect("the Borders button")
    };
    vcx.run_until_parked();
    assert!(!main().disabled);
    press(&wb, vcx, Item::Control("home.font.borders"), Half::Main);
    let lines = wb.read_with(vcx, |wb, _| {
        let borders = wb.state.style_at(wb.state.active()).borders;
        (borders.bottom.is_some(), borders.top.is_some())
    });
    assert_eq!(lines, (true, false), "Bottom Border ran");
    press(&wb, vcx, Item::Control("home.font.borders"), Half::Arrow);
    assert!(wb.read_with(vcx, |wb, _| wb.menu_from("home.font.borders")));
    wb.update_in(vcx, |wb, window, cx| {
        wb.close_menu(cx);
        wb.ribbon_chose(
            Some("home.font.borders"),
            &crate::workbook::styling::AllBorders,
        );
        window.refresh();
    });
    vcx.run_until_parked();
    assert!(!main().disabled);
    press(&wb, vcx, Item::Control("home.font.borders"), Half::Main);
    let top = wb.read_with(vcx, |wb, _| {
        wb.state.style_at(wb.state.active()).borders.top
    });
    assert!(top.is_some(), "All Borders ran");
}

/// Read from Excel 365: with A1 bold and A2 not, A1:A2 selected shows
/// Bold on with A1 active and off with A2 active; the font, size, number
/// format and alignment likewise follow the active cell, none blank.
#[gpui::test]
fn the_ribbon_follows_the_active_cell_the_selection_and_undo(cx: &mut TestAppContext) {
    use zcel_core::CellRef;
    let (wb, vcx) = open(cx, 2400.);
    let bold_shown = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        find(Role::Button, "Bold").toggled == Some(Toggled::True)
    };
    press(&wb, vcx, Item::Control("home.font.bold"), Half::Main);
    assert!(bold_shown(vcx));
    // A1:A2 with A1 active, then with A2 active.
    wb.update(vcx, |wb, cx| {
        wb.state.select(CellRef::new(1, 0), true);
        cx.notify();
    });
    assert!(bold_shown(vcx), "A1 active");
    wb.update(vcx, |wb, cx| {
        wb.state.select(CellRef::new(1, 0), false);
        wb.state.select(CellRef::new(0, 0), true);
        cx.notify();
    });
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.state.active()),
        CellRef::new(1, 0)
    );
    assert!(!bold_shown(vcx), "A2 active");
    // Undo takes the bold off A1, and the button follows.
    wb.update(vcx, |wb, cx| {
        wb.state.select(CellRef::new(0, 0), false);
        cx.notify();
    });
    assert!(bold_shown(vcx));
    vcx.dispatch_action(crate::workbook::Undo);
    assert!(!bold_shown(vcx), "after Undo");
}

/// The actions of `items` that can be chosen, submenus included.
fn menu_actions(items: Vec<gpui::MenuItem>, out: &mut Vec<Box<dyn gpui::Action>>) {
    for item in items {
        match item {
            gpui::MenuItem::Action {
                action, disabled, ..
            } if !disabled => out.push(action),
            gpui::MenuItem::Submenu(menu) if !menu.disabled => menu_actions(menu.items, out),
            _ => {}
        }
    }
}

/// Puts away whatever a command opened: menus, dialogs, panes. Whether
/// a dialog stayed.
fn put_away(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> bool {
    for _ in 0..4 {
        vcx.simulate_keystrokes("escape");
    }
    wb.update(vcx, |wb, cx| wb.close_menu(cx));
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| wb.is_modal())
}

/// Every enabled command of every tab, and every item of every menu the
/// ribbon opens, run on a sheet with data, a table, a chart and
/// sparklines, the contextual tabs shown: none panics. Found by walking
/// zcel over UI Automation, kept here so it stays so.
#[gpui::test]
fn every_command_of_every_tab_runs_without_a_panic(cx: &mut TestAppContext) {
    use zcel_core::chart::ChartType;
    use zcel_core::{CellRef, SparklineKind};
    let (wb, vcx) = open(cx, 2400.);
    wb.update(vcx, |wb, cx| {
        let s = &mut wb.state;
        for (r, row) in [
            ["Region", "Q1", "Q2"],
            ["North", "3", "4"],
            ["South", "5", "1"],
            ["East", "2", "6"],
        ]
        .iter()
        .enumerate()
        {
            for (c, v) in row.iter().enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), v).unwrap();
            }
        }
        s.select(CellRef::new(0, 0), false);
        s.select(CellRef::new(3, 2), true);
        s.insert_chart(ChartType::Column).unwrap();
        s.select(CellRef::new(1, 1), false);
        s.select(CellRef::new(3, 2), true);
        let _ = s.insert_sparklines(SparklineKind::Line);
        s.select(CellRef::new(1, 1), false);
        use crate::ribbon::model::Context as C;
        wb.ribbon.forced = vec![
            C::Table,
            C::PivotTable,
            C::PivotChart,
            C::Chart,
            C::Picture,
            C::Shape,
            C::Diagram,
            C::Sparkline,
        ];
        cx.notify();
    });
    vcx.run_until_parked();
    // Commands that leave the window or the app, or ask the system.
    let skipped = |name: &str| {
        [
            "Quit",
            "CloseWindow",
            "NewWindow",
            "Open",
            "SaveAs",
            "Save",
            "Print",
            "Share",
            "Export",
        ]
        .iter()
        .any(|s| name.ends_with(&format!("::{s}")))
    };
    let mut ran = 0;
    let mut stayed: Vec<String> = Vec::new();
    for tab in content::TABS {
        for group in tab.groups {
            for control in group.controls.iter().chain(group.launcher.as_ref()) {
                let facts = wb.read_with(vcx, |wb, _| wb.ribbon_facts());
                let state = control.state_in(&facts);
                wb.update(vcx, |wb, cx| {
                    wb.ribbon.tabs.select(tab.id);
                    cx.notify();
                });
                vcx.run_until_parked();
                if let Run::Action(action) = control.run
                    && state.enabled
                    && !skipped(action(&facts).name())
                {
                    let item = if group.launcher.as_ref().is_some_and(|l| l.id == control.id) {
                        Item::Launcher(group.id)
                    } else {
                        Item::Control(control.id)
                    };
                    press(&wb, vcx, item, Half::Main);
                    ran += 1;
                    if put_away(&wb, vcx) {
                        stayed.push(control.id.to_string());
                    }
                }
                let menu = match control.kind {
                    Kind::Split { menu } | Kind::Dropdown { menu } | Kind::Combo { menu, .. } => {
                        menu
                    }
                    _ => continue,
                };
                let mut actions = Vec::new();
                menu_actions(menu(&facts), &mut actions);
                for action in actions {
                    if skipped(action.name()) {
                        continue;
                    }
                    let name = action.name().to_string();
                    wb.update_in(vcx, |wb, window, cx| {
                        window.focus(&wb.focus, cx);
                        window.dispatch_action(action, cx);
                    });
                    vcx.run_until_parked();
                    ran += 1;
                    if put_away(&wb, vcx) {
                        stayed.push(name);
                    }
                }
            }
        }
    }
    assert!(ran > 250, "{ran} commands ran");
    assert!(
        stayed.is_empty(),
        "Escape left a dialog open after {stayed:?}"
    );
}

/// Find and Replace is a window of its own in Excel: Alt there shows its
/// access keys, never the ribbon's KeyTips. In zcel it floats over the
/// grid, and keeps Alt and Alt with a letter while it has the keyboard.
#[gpui::test]
fn alt_in_find_and_replace_stays_with_the_dialog(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, 1900.);
    wb.update_in(vcx, |wb, window, cx| wb.open_find(false, window, cx));
    vcx.run_until_parked();
    assert!(wb.update_in(vcx, |wb, window, _| wb.dialog_has_keyboard(window)));
    vcx.dispatch_action(FocusRibbon);
    vcx.run_until_parked();
    assert!(badges(&wb, vcx).is_empty());
    assert!(!wb.read_with(vcx, |wb, _| wb.ribbon_has_keyboard()));
    vcx.simulate_keystrokes("alt-h");
    assert!(badges(&wb, vcx).is_empty(), "Alt+H is the dialog's");
    assert!(wb.update_in(vcx, |wb, window, _| wb.dialog_has_keyboard(window)));
}
