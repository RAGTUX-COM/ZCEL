//! The keyboard's one owner, checked against random use: clicks on each
//! part of the window, a screen reader's SetFocus and Invoke on any
//! control (those that wait among them), the parts opened and closed,
//! Escape, F6, Alt and the sheet tabs. After every frame exactly one part
//! owns the keyboard, the one the window's state says, GPUI's focus is in
//! it, and the screen reader is told of one focus at most, in it.

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use zcel_core::{Book, CellRef};

use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;
use crate::workbook::task_pane::PaneId;

/// The seed of the run kept in the suite, and its length.
const SEED: u64 = 0x5EED_F2F2_2026_1214;
const STEPS: usize = 600;

/// A small generator of its own, so that a seed gives one run on every
/// machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(key_bindings());
        crate::workbook::draw_prompts(cx);
    });
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    wb.update_in(vcx, |wb, window, cx| {
        // A table to arrange a PivotTable from, and a thread on B6.
        let rows = [["Region", "Amount"], ["North", "10"], ["South", "5"]];
        let state = &mut wb.state;
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        state.select(CellRef::new(5, 1), false);
        state.start_thread("Is this right?").unwrap();
        state.add_sheet();
        state.switch_sheet(state.book.first_visible_sheet());
        state.select(CellRef::new(1, 0), false);
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

/// Checks the frame last drawn, after `what`.
fn check(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, what: &str) {
    let (owner, asked) = last_frame();
    let owner = owner.expect("a frame was drawn");
    wb.update_in(vcx, |wb, window, cx| {
        let modal = wb.modal_part(window);
        let menu = owner == Part::Menu;
        // The part the state says has the keyboard, worked out apart from
        // `keyboard_owner`.
        match modal {
            Some(Part::Question) => assert_eq!(owner, Part::Question, "{what}"),
            Some(Part::Dialog) if wb.charts.picking() => {}
            Some(Part::Dialog) => assert!(owner == Part::Dialog || menu, "{what}: {owner:?}"),
            Some(Part::Backstage) => assert!(
                matches!(owner, Part::Backstage | Part::Menu | Part::Search),
                "{what}: {owner:?} under the backstage view"
            ),
            Some(other) => panic!("{what}: {other:?} is modal"),
            None => assert!(
                !matches!(owner, Part::Question | Part::Backstage),
                "{what}: {owner:?} with nothing modal open"
            ),
        }
        // GPUI's focus is where the owner is.
        let root = wb.focus.is_focused(window) || window.focused(cx).is_none();
        match owner {
            Part::Grid | Part::Entry | Part::MenuBar | Part::Shell => {
                assert!(root, "{what}: {owner:?} without the window's focus")
            }
            Part::Backstage => assert!(wb.backstage.focus.is_focused(window), "{what}"),
            Part::TaskPane => assert!(wb.task_pane_has_keyboard(window), "{what}"),
            Part::Search => assert!(wb.search.focus.is_focused(window), "{what}"),
            _ => {}
        }
        if owner == Part::Dialog && !window.has_active_prompt() {
            assert!(!root, "{what}: a dialog owns the keyboard the grid has");
        }
    });
    // One claim granted at most, the owner's; none outside every part.
    let granted: Vec<_> = asked.iter().filter(|(_, g)| *g).collect();
    assert!(granted.len() <= 1, "{what}: {granted:?}");
    for (part, _) in &granted {
        assert_eq!(*part, Some(owner), "{what}");
    }
    assert!(
        asked.iter().all(|(part, _)| part.is_some()),
        "{what}: a claim made outside every part: {asked:?}"
    );
}

/// Where a click lands: each part of a 1280 by 800 window.
const SPOTS: [(&str, f32, f32); 12] = [
    ("title bar", 400., 12.),
    ("search box", 640., 16.),
    ("ribbon tab", 120., 52.),
    ("ribbon command", 60., 110.),
    ("name box", 40., 168.),
    ("formula bar", 400., 168.),
    ("grid", 300., 400.),
    ("grid far", 900., 600.),
    ("task pane", 1150., 300.),
    ("task pane rail", 1265., 236.),
    ("sheet tab", 120., 770.),
    ("status bar", 600., 792.),
];

/// Keys pressed.
const KEYS: [&str; 27] = [
    "escape",
    "escape",
    "f6",
    "shift-f6",
    "alt",
    "f10",
    "tab",
    "shift-tab",
    "enter",
    "space",
    "down",
    "right",
    "a",
    "f2",
    "ctrl-1",
    "ctrl-f",
    "ctrl-h",
    "f5",
    "f7",
    "ctrl-shift-l",
    "ctrl-pagedown",
    "ctrl-pageup",
    "shift-f10",
    "ctrl-o",
    "ctrl-s",
    "alt-f",
    "alt-down",
];

/// Controls a screen reader's Invoke is not sent to in the run: those
/// that end it (closing the window, quitting) or hand it to the system
/// (a file's dialog, printing, minimizing, which a test window lacks).
fn invoke_skipped(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    [
        "close", "exit", "quit", "browse", "print", "open", "export", "save", "new", "share",
        "account", "feedback", "help", "minimize", "maximize", "restore",
    ]
    .iter()
    .any(|w| label.contains(w))
}

fn click(vcx: &mut VisualTestContext, x: f32, y: f32, button: MouseButton) {
    let position = point(px(x), px(y));
    vcx.simulate_event(MouseDownEvent {
        position,
        button,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    vcx.simulate_event(MouseUpEvent {
        position,
        button,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
}

/// Opens one of the window's parts, as its command would.
fn open_part(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, which: usize) -> &'static str {
    match which {
        0 => {
            wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
            "File"
        }
        1 => {
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_task_pane(PaneId::Comments, window, cx)
            });
            "Comments pane"
        }
        2 => {
            wb.update_in(vcx, |wb, window, cx| {
                if !wb.is_modal() {
                    wb.state.select(CellRef::new(1, 0), false);
                    if wb.state.insert_pivot_table().is_ok() {
                        wb.show_field_list(cx);
                        // Half the time with the keyboard in it.
                        if wb.state.book.sheet_count() % 2 == 0 {
                            wb.task_panes.dock.show(PaneId::PivotFields);
                            wb.focus_task_pane(window, cx);
                        }
                    }
                }
            });
            "PivotTable Fields"
        }
        3 => {
            wb.update_in(vcx, |wb, window, cx| wb.open_search(window, cx));
            "the search box"
        }
        4 => {
            wb.update_in(vcx, |wb, window, cx| wb.toggle_menu_bar(window, cx));
            "the menu bar"
        }
        5 => {
            wb.update_in(vcx, |wb, window, cx| wb.focus_ribbon(window, cx));
            "the ribbon"
        }
        6 => {
            wb.update_in(vcx, |wb, window, cx| wb.open_page_setup(window, cx));
            "Page Setup"
        }
        7 => {
            wb.update_in(vcx, |wb, window, cx| wb.open_name_manager(window, cx));
            "Name Manager"
        }
        8 => {
            wb.update_in(vcx, |wb, window, cx| wb.open_options(window, cx));
            "Options"
        }
        9 => {
            wb.update_in(vcx, |wb, window, cx| wb.open_format_cells(window, cx));
            "Format Cells"
        }
        _ => {
            let _answer = wb.update_in(vcx, |_, window, cx| {
                window.prompt(
                    gpui::PromptLevel::Warning,
                    "A question",
                    None,
                    &["Yes", "No"],
                    cx,
                )
            });
            "a question"
        }
    }
}

/// One random step; says what it did.
fn step(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, rng: &mut Rng) -> String {
    match rng.below(10) {
        0 | 1 => {
            let (name, x, y) = SPOTS[rng.below(SPOTS.len())];
            let button = if rng.below(6) == 0 {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            click(vcx, x, y, button);
            format!("{button:?} click on the {name}")
        }
        2 | 3 => {
            let key = KEYS[rng.below(KEYS.len())];
            vcx.simulate_keystrokes(key);
            format!("key {key}")
        }
        4 => {
            // A screen reader's SetFocus on a control of any part, behind
            // a dialog or disabled as it may be.
            let pick = rng.next();
            wb.update_in(vcx, |wb, window, cx| {
                let ids = wb.stop_ids();
                if ids.is_empty() {
                    return "SetFocus on nothing".to_owned();
                }
                let id = ids[(pick % ids.len() as u64) as usize].clone();
                wb.focus_stop_by_id(&id, window, cx);
                cx.notify();
                format!("SetFocus on {id:?}")
            })
        }
        5 => {
            // A screen reader's Invoke on a control of any part.
            let presses: Vec<_> = seen::presses()
                .into_iter()
                .filter(|(label, _)| !invoke_skipped(label))
                .collect();
            if presses.is_empty() {
                return "Invoke on nothing".to_owned();
            }
            let (label, press) = presses[rng.below(presses.len())].clone();
            wb.update_in(vcx, |wb, window, cx| {
                press(wb, window, cx);
                cx.notify();
            });
            format!("Invoke on {label}")
        }
        6 => {
            // A screen reader's SetFocus on the window's own node, which
            // GPUI gives the window's focus.
            wb.update_in(vcx, |wb, window, cx| {
                let focus = wb.focus.clone();
                window.focus(&focus, cx);
                cx.notify();
            });
            "SetFocus on the workbook".to_owned()
        }
        7 => {
            // A sheet tab pressed, as its button does.
            let which = rng.below(2);
            wb.update_in(vcx, |wb, _, cx| {
                let sheets = wb.state.book.visible_sheet_ids();
                if let Some(&sheet) = sheets.get(which.min(sheets.len() - 1)) {
                    wb.apply(cx, |s| s.switch_sheet(sheet));
                }
            });
            format!("sheet tab {}", which + 1)
        }
        _ => open_part(wb, vcx, rng.below(11)).to_owned(),
    }
}

/// Runs `steps` random steps from `seed`, checking every frame.
fn run(cx: &mut TestAppContext, seed: u64, steps: usize) {
    let (wb, vcx) = open(cx);
    let mut rng = Rng(seed);
    let mut done: Vec<String> = Vec::new();
    for _ in 0..steps {
        let what = step(&wb, vcx, &mut rng);
        vcx.run_until_parked();
        // A frame drawn after every step.
        wb.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        done.push(what);
        let tail = done[done.len().saturating_sub(8)..].join(", then ");
        check(&wb, vcx, &tail);
    }
}

#[gpui::test]
fn one_part_owns_the_keyboard_whatever_is_done(cx: &mut TestAppContext) {
    run(cx, SEED, STEPS);
}

/// The long run, not in the suite: `ZCEL_MODEL_STEPS=100000 cargo test
/// -p zcel the_long_run -- --ignored` (and `ZCEL_MODEL_SEED` for another
/// seed).
#[gpui::test]
#[ignore]
fn the_long_run(cx: &mut TestAppContext) {
    let steps = std::env::var("ZCEL_MODEL_STEPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000);
    let seed = std::env::var("ZCEL_MODEL_SEED")
        .ok()
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(SEED);
    run(cx, seed, steps);
}

/// The sequence reported to crash while PivotTable Fields was a dialog in
/// the dock: the Comments pane open, then PivotTable Fields beside it, and
/// the Comments tab of the rail clicked, invoked and given the focus by a
/// screen reader. Both are ordinary panes now: the tab shows Comments, and
/// the grid is used while either shows.
#[gpui::test]
fn the_tabs_of_the_rail_with_pivottable_fields(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    open_part(&wb, vcx, 1);
    vcx.run_until_parked();
    // The grid, then the table's fields.
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    open_part(&wb, vcx, 2);
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.fields_pane_shown()));
    check(&wb, vcx, "PivotTable Fields beside Comments");
    // Nothing is held: the grid has the keyboard and takes a click.
    let held = wb.update_in(vcx, |wb, window, _| {
        (
            wb.is_modal(),
            wb.modal_part(window),
            wb.keyboard_owner(window),
        )
    });
    assert_eq!(held, (false, None, Part::Grid));
    let tab = seen::last_frame()
        .into_iter()
        .find(|a| a.label == "Comments" && a.role == gpui::accesskit::Role::Tab)
        .expect("the rail's Comments tab");
    assert!(!tab.disabled);
    click(vcx, 1265., 236., MouseButton::Left);
    vcx.run_until_parked();
    check(&wb, vcx, "a click on the rail");
    for tab in ["PivotTable Fields", "Comments", "PivotTable Fields"] {
        let presses: Vec<_> = seen::presses()
            .into_iter()
            .filter(|(label, _)| label == tab)
            .collect();
        assert!(!presses.is_empty(), "the rail's tab {tab}");
        for (_, press) in presses {
            wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
            vcx.run_until_parked();
            check(&wb, vcx, &format!("Invoke on the tab {tab}"));
        }
    }
    assert!(wb.read_with(vcx, |wb, _| wb.fields_pane_shown()));
    let ids = wb.read_with(vcx, |wb, _| wb.stop_ids());
    for id in ids {
        wb.update_in(vcx, |wb, window, cx| {
            wb.focus_stop_by_id(&id, window, cx);
            cx.notify();
        });
        vcx.run_until_parked();
        check(&wb, vcx, &format!("SetFocus on {id:?}"));
    }
    // The pane goes with the selection while it has the keyboard: the
    // grid has it then.
    wb.update_in(vcx, |wb, window, cx| {
        wb.task_panes.dock.show(PaneId::PivotFields);
        wb.focus_task_pane(window, cx);
    });
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, _, cx| {
        assert!(wb.state.active_pivot().is_some());
        wb.state.select(CellRef::new(30, 8), false);
        cx.notify();
    });
    vcx.run_until_parked();
    check(&wb, vcx, "the pane gone from under the keyboard");
    assert_eq!(
        wb.update_in(vcx, |wb, window, _| wb.keyboard_owner(window)),
        Part::Grid
    );
}
