use gpui::{Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
use gpui::{point, px};
use zcel_core::{Book, CellRange, CellRef};

use super::super::{CONTEXT, GRID, Workbook, key_bindings};
use crate::workbook::forms::Form;

/// Where a key is pressed.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// The grid has the keyboard.
    Grid,
    /// A cell is being edited.
    Entry,
    Both,
}
use At::{Both, Entry, Grid};

/// The keys of Microsoft's list "Keyboard shortcuts in Excel" for Windows
/// (support.microsoft.com, read on 2026-12-28), but for the KeyTips, which
/// `ribbon/keytips.rs` holds, and the keys inside dialogs, of Power Pivot
/// and of Copilot: what each is there for, and the command zcel runs. On a
/// key that a shifted character names both ways of reporting it are
/// tried.
const PUBLISHED: &[(&str, &str, At, &str)] = &[
    ("Close a workbook", "ctrl-w", Both, "CloseWindow"),
    ("Open a workbook", "ctrl-o", Both, "Open"),
    ("Save a workbook", "ctrl-s", Both, "Save"),
    ("Copy", "ctrl-c", Both, "Copy"),
    ("Paste", "ctrl-v", Both, "Paste"),
    ("Undo", "ctrl-z", Both, "Undo"),
    ("Remove cell contents", "delete", Both, "Delete"),
    ("Cut", "ctrl-x", Both, "Cut"),
    ("Bold", "ctrl-b", Both, "ToggleBold"),
    ("Context menu", "shift-f10", Both, "ContextMenu"),
    ("Context menu", "menu", Both, "ContextMenu"),
    ("Hide the selected rows", "ctrl-9", Both, "HideRows"),
    ("Hide the selected columns", "ctrl-0", Both, "HideColumns"),
    ("Move to the Search field", "alt-q", Both, "Search"),
    ("KeyTips", "f10", Both, "FocusRibbon"),
    ("KeyTips", "alt", Both, "FocusRibbon"),
    (
        "Expand or collapse the ribbon",
        "ctrl-f1",
        Both,
        "ToggleRibbon",
    ),
    ("Previous cell", "shift-tab", Both, "TabPrev"),
    ("Next cell", "tab", Both, "TabNext"),
    ("One cell up", "up", Both, "MoveUp"),
    ("One cell down", "down", Both, "MoveDown"),
    ("One cell left", "left", Both, "MoveLeft"),
    ("One cell right", "right", Both, "MoveRight"),
    ("Edge of the data region", "ctrl-up", Both, "JumpUp"),
    ("Edge of the data region", "ctrl-down", Both, "JumpDown"),
    ("Edge of the data region", "ctrl-left", Both, "JumpLeft"),
    ("Edge of the data region", "ctrl-right", Both, "JumpRight"),
    ("End mode", "end", Both, "End"),
    ("Last cell", "ctrl-end", Both, "GoToEnd"),
    (
        "Extend to the last cell",
        "ctrl-shift-end",
        Both,
        "SelectToEnd",
    ),
    ("Beginning of the row", "home", Both, "Home"),
    ("Beginning of the sheet", "ctrl-home", Both, "GoToStart"),
    ("One screen down", "pagedown", Both, "PageDown"),
    ("Next sheet", "ctrl-pagedown", Both, "NextSheet"),
    ("One screen right", "alt-pagedown", Both, "PageRight"),
    ("One screen up", "pageup", Both, "PageUp"),
    ("One screen left", "alt-pageup", Both, "PageLeft"),
    ("Previous sheet", "ctrl-pageup", Both, "PreviousSheet"),
    (
        "Choices of data validation",
        "alt-down",
        Both,
        "ShowListChoices",
    ),
    (
        "Cycle through shapes",
        "ctrl-alt-5",
        Both,
        "SelectFirstObject",
    ),
    ("Cancel", "escape", Both, "Cancel"),
    ("Zoom in", "ctrl-alt-=", Both, "ZoomIn"),
    ("Zoom out", "ctrl-alt--", Both, "ZoomOut"),
    ("Format Cells", "ctrl-1", Both, "FormatCells"),
    (
        "Fonts in Format Cells",
        "ctrl-shift-f",
        Both,
        "FormatCellsOn",
    ),
    ("Edit the active cell", "f2", Both, "EditCell"),
    ("Insert or edit a note", "shift-f2", Both, "EditNote"),
    (
        "Insert a threaded comment",
        "ctrl-shift-f2",
        Both,
        "NewComment",
    ),
    ("Insert dialog", "ctrl-shift-=", Both, "InsertCells"),
    ("Insert dialog", "ctrl-+", Both, "InsertCells"),
    ("Delete dialog", "ctrl--", Both, "DeleteCells"),
    ("Current time", "ctrl-shift-;", Both, "InsertTime"),
    ("Current time", "ctrl-:", Both, "InsertTime"),
    ("Current date", "ctrl-;", Both, "InsertDate"),
    ("Values or formulas", "ctrl-`", Both, "ToggleFormulas"),
    ("Formula from above", "ctrl-'", Both, "CopyFormulaFromAbove"),
    ("Paste Special", "ctrl-alt-v", Both, "PasteSpecialDialog"),
    ("Italic", "ctrl-i", Both, "ToggleItalic"),
    ("Italic", "ctrl-3", Both, "ToggleItalic"),
    ("Bold", "ctrl-2", Both, "ToggleBold"),
    ("Underline", "ctrl-u", Both, "ToggleUnderline"),
    ("Underline", "ctrl-4", Both, "ToggleUnderline"),
    ("Strikethrough", "ctrl-5", Both, "ToggleStrikethrough"),
    ("Hide or show objects", "ctrl-6", Both, "ShowObjects"),
    ("Outline border", "ctrl-shift-7", Both, "OutsideBorders"),
    ("Outline border", "ctrl-&", Both, "OutsideBorders"),
    ("Remove the borders", "ctrl-shift--", Both, "NoBorders"),
    ("Remove the borders", "ctrl-_", Both, "NoBorders"),
    ("Outline symbols", "ctrl-8", Grid, "ToggleOutlineSymbols"),
    ("Fill Down", "ctrl-d", Both, "FillDown"),
    ("Fill Right", "ctrl-r", Both, "FillRight"),
    ("General", "ctrl-shift-`", Both, "FormatGeneral"),
    ("General", "ctrl-~", Both, "FormatGeneral"),
    ("Currency", "ctrl-shift-4", Both, "TwoPlaceCurrencyFormat"),
    ("Currency", "ctrl-$", Both, "TwoPlaceCurrencyFormat"),
    ("Percentage", "ctrl-shift-5", Both, "FormatPercent"),
    ("Percentage", "ctrl-%", Both, "FormatPercent"),
    ("Scientific", "ctrl-shift-6", Both, "FormatScientific"),
    ("Scientific", "ctrl-^", Both, "FormatScientific"),
    ("Date", "ctrl-shift-3", Both, "DayMonthYearFormat"),
    ("Date", "ctrl-#", Both, "DayMonthYearFormat"),
    ("Time", "ctrl-shift-2", Both, "HourMinuteFormat"),
    ("Time", "ctrl-@", Both, "HourMinuteFormat"),
    ("Number", "ctrl-shift-1", Both, "FormatNumber"),
    ("Number", "ctrl-!", Both, "FormatNumber"),
    ("Hyperlink", "ctrl-k", Both, "InsertHyperlink"),
    ("Spelling", "f7", Both, "CheckSpelling"),
    ("Quick Analysis", "ctrl-q", Both, "QuickAnalysis"),
    ("Create Table", "ctrl-l", Both, "InsertTable"),
    ("Create Table", "ctrl-t", Both, "InsertTable"),
    (
        "Workbook Statistics",
        "ctrl-shift-g",
        Both,
        "WorkbookStatistics",
    ),
    ("Select the region, then all", "ctrl-a", Both, "SelectAll"),
    ("Function Arguments", "ctrl-a", Entry, "SelectAll"),
    (
        "Select the region, then all",
        "ctrl-shift-space",
        Grid,
        "SelectAll",
    ),
    (
        "This and the next sheet",
        "ctrl-shift-pagedown",
        Both,
        "GroupNextSheet",
    ),
    (
        "This and the previous sheet",
        "ctrl-shift-pageup",
        Both,
        "GroupPreviousSheet",
    ),
    ("Extend by a cell", "shift-up", Both, "SelectUp"),
    ("Extend by a cell", "shift-down", Both, "SelectDown"),
    ("Extend by a cell", "shift-left", Both, "SelectLeft"),
    ("Extend by a cell", "shift-right", Both, "SelectRight"),
    ("Extend to the edge", "ctrl-shift-up", Both, "JumpSelectUp"),
    (
        "Extend to the edge",
        "ctrl-shift-down",
        Both,
        "JumpSelectDown",
    ),
    (
        "Extend to the edge",
        "ctrl-shift-left",
        Both,
        "JumpSelectLeft",
    ),
    (
        "Extend to the edge",
        "ctrl-shift-right",
        Both,
        "JumpSelectRight",
    ),
    ("Extend mode", "f8", Both, "ExtendSelection"),
    ("Add to the selection", "shift-f8", Both, "AddToSelection"),
    ("New line in the cell", "alt-enter", Both, "NewLine"),
    (
        "Fill the range with the entry",
        "ctrl-enter",
        Both,
        "FillSelection",
    ),
    ("Complete an entry", "enter", Both, "Confirm"),
    (
        "Complete an entry, cell above",
        "shift-enter",
        Both,
        "ConfirmUp",
    ),
    ("Entire column", "ctrl-space", Both, "SelectColumn"),
    ("Entire row", "shift-space", Both, "SelectRow"),
    (
        "Extend to the beginning",
        "ctrl-shift-home",
        Both,
        "SelectToStart",
    ),
    ("Current region", "ctrl-shift-8", Grid, "SelectSpecial"),
    ("Current region", "ctrl-*", Grid, "SelectSpecial"),
    ("Repeat, or redo", "ctrl-y", Grid, "RepeatLast"),
    ("Redo", "ctrl-y", Entry, "Redo"),
    ("Repeat", "f4", Grid, "RepeatLast"),
    (
        "Expand the formula bar",
        "ctrl-shift-u",
        Both,
        "ExpandFormulaBar",
    ),
    ("Calculate", "f9", Both, "CalculateNow"),
    ("Calculate the sheet", "shift-f9", Both, "CalculateSheet"),
    ("Calculate everything", "ctrl-alt-f9", Both, "CalculateAll"),
    (
        "Check and calculate everything",
        "ctrl-alt-shift-f9",
        Both,
        "CalculateAll",
    ),
    ("Error Checking menu", "alt-shift-f10", Both, "ErrorMenu"),
    (
        "Argument names",
        "ctrl-shift-a",
        Entry,
        "InsertArgumentNames",
    ),
    ("Sum", "alt-=", Both, "AutoSum"),
    ("Flash Fill", "ctrl-e", Both, "FlashFill"),
    ("Absolute and relative", "f4", Entry, "ToggleAbsolute"),
    ("Insert Function", "shift-f3", Both, "InsertFunction"),
    (
        "Value from above",
        "ctrl-shift-'",
        Both,
        "CopyValueFromAbove",
    ),
    ("Value from above", "ctrl-\"", Both, "CopyValueFromAbove"),
    ("Embedded chart", "alt-f1", Both, "InsertChart"),
    ("Chart sheet", "f11", Both, "InsertChartSheet"),
    ("Paste Name", "f3", Both, "PasteName"),
    (
        "Refresh everything",
        "ctrl-alt-f5",
        Both,
        "RefreshAllPivots",
    ),
    ("New sheet", "alt-shift-f1", Both, "InsertSheet"),
    ("New sheet", "shift-f11", Both, "InsertSheet"),
    ("Full screen", "ctrl-shift-f1", Both, "RibbonFullScreen"),
    ("Edit in the formula bar", "ctrl-f2", Both, "EditCell"),
    ("Close the window", "ctrl-f4", Both, "CloseWindow"),
    ("Go To", "f5", Both, "GoTo"),
    ("Restore the window", "ctrl-f5", Both, "RestoreWindow"),
    ("Next pane", "f6", Both, "NextPane"),
    ("Previous pane", "shift-f6", Both, "PreviousPane"),
    ("Next window", "ctrl-f6", Both, "NextWindow"),
    ("Previous window", "ctrl-shift-f6", Both, "PreviousWindow"),
    ("Next window", "ctrl-tab", Both, "NextWindow"),
    ("Previous window", "ctrl-shift-tab", Both, "PreviousWindow"),
    ("Minimize", "ctrl-f9", Both, "MinimizeWindow"),
    ("Maximize or restore", "ctrl-f10", Both, "MaximizeWindow"),
    ("Save As", "f12", Both, "SaveAs"),
    (
        "Clear, or delete a character",
        "backspace",
        Both,
        "Backspace",
    ),
];

/// Keys of Excel's that Microsoft's list leaves out.
const UNLISTED: &[(&str, &str, At, &str)] = &[
    ("Go To", "ctrl-g", Both, "GoTo"),
    ("Find", "ctrl-f", Both, "Find"),
    ("Find", "shift-f5", Both, "Find"),
    ("Replace", "ctrl-h", Both, "Replace"),
    ("Find Next", "shift-f4", Both, "FindNext"),
    ("Find Previous", "ctrl-shift-f4", Both, "FindPrevious"),
    ("New workbook", "ctrl-n", Both, "NewWindow"),
    ("Print", "ctrl-p", Both, "PrintPreview"),
    ("Print", "ctrl-shift-f12", Both, "PrintPreview"),
    ("Open", "ctrl-f12", Both, "Open"),
    ("Save", "shift-f12", Both, "Save"),
    ("Filter", "ctrl-shift-l", Both, "ToggleFilter"),
    ("Reapply the filter", "ctrl-alt-l", Both, "ReapplyFilter"),
    (
        "Fonts in Format Cells",
        "ctrl-shift-p",
        Both,
        "FormatCellsOn",
    ),
    ("Name Manager", "ctrl-f3", Both, "NameManager"),
    ("Create Names", "ctrl-shift-f3", Both, "CreateFromSelection"),
    ("Array formula", "ctrl-shift-enter", Both, "ConfirmArray"),
    ("Show the hidden rows", "ctrl-shift-9", Both, "UnhideRows"),
    ("Paste Values", "ctrl-shift-v", Both, "PasteValues"),
    ("Refresh", "alt-f5", Both, "RefreshPivot"),
    ("Group", "alt-shift-right", Grid, "PivotGroup"),
    ("Ungroup", "alt-shift-left", Grid, "PivotUngroup"),
    (
        "Active cell alone",
        "shift-backspace",
        Grid,
        "SelectActiveCell",
    ),
    ("Delete a character", "shift-backspace", Entry, "Backspace"),
    ("Next corner", "ctrl-.", Grid, "NextCorner"),
    ("Array", "ctrl-/", Grid, "SelectSpecial"),
    ("Row differences", "ctrl-\\", Grid, "SelectSpecial"),
    ("Column differences", "ctrl-shift-\\", Grid, "SelectSpecial"),
    ("Column differences", "ctrl-|", Grid, "SelectSpecial"),
    ("Visible cells", "alt-;", Grid, "SelectSpecial"),
    ("Cells with notes", "ctrl-shift-o", Grid, "SelectSpecial"),
    ("Direct precedents", "ctrl-[", Grid, "SelectPrecedents"),
    ("Direct dependents", "ctrl-]", Grid, "SelectDependents"),
    (
        "All precedents",
        "ctrl-shift-[",
        Grid,
        "SelectAllPrecedents",
    ),
    ("All precedents", "ctrl-{", Grid, "SelectAllPrecedents"),
    (
        "All dependents",
        "ctrl-shift-]",
        Grid,
        "SelectAllDependents",
    ),
    ("All dependents", "ctrl-}", Grid, "SelectAllDependents"),
];

/// The published keys zcel has nothing for, and why. None of them may do
/// something else.
const ABSENT: &[(&str, &str)] = &[
    ("f1", "there is no help in zcel"),
    ("alt-f8", "there are no macros"),
    ("alt-f11", "there is no Visual Basic"),
    ("alt-f12", "there is no Power Query"),
    ("ctrl-f7", "Move is in the window's system menu, Alt+Space"),
    ("ctrl-f8", "Size is in the window's system menu, Alt+Space"),
    ("ctrl-shift-f10", "the ribbon has no key for its tooltips"),
    ("ctrl-alt-p", "the tips on formulas are always shown"),
    ("scrolllock", "GPUI does not report Scroll Lock"),
    ("ctrl-shift-m", "there is no Copilot"),
    ("ctrl-j", "there is no Copilot"),
    ("alt-c", "there is no Copilot"),
    ("alt-shift-h", "there is no Copilot"),
];

#[test]
fn every_published_key_runs_its_command() {
    if cfg!(target_os = "macos") {
        return;
    }
    let keymap = gpui::Keymap::new(key_bindings());
    let run = |keys: &'static str, on_grid: bool| {
        let context = if on_grid {
            format!("{CONTEXT} {GRID}")
        } else {
            CONTEXT.to_owned()
        };
        let context = gpui::KeyContext::parse(&context).unwrap();
        let keys = gpui::Keystroke::parse(keys).unwrap();
        let (found, _) = keymap.bindings_for_input(&[keys], &[context]);
        found
            .first()
            .map(|b| b.action().name().rsplit("::").next().unwrap().to_owned())
    };
    let mut wrong = Vec::new();
    for (what, keys, at, command) in PUBLISHED.iter().chain(UNLISTED) {
        for on_grid in [true, false] {
            if *at == if on_grid { Entry } else { Grid } {
                continue;
            }
            let found = run(keys, on_grid);
            if found.as_deref() != Some(command) {
                wrong.push(format!("{what}: {keys} runs {found:?}, not {command}"));
            }
        }
    }
    for (keys, why) in ABSENT {
        if let Some(found) = run(keys, true).or(run(keys, false)) {
            wrong.push(format!("{keys} runs {found}, though {why}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

pub(super) fn open<'a>(
    cells: &[(&str, &str)],
    cx: &'a mut TestAppContext,
) -> (Entity<Workbook>, &'a mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in cells {
        book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
    }
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.simulate_resize(gpui::size(px(1200.), px(800.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn press(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

/// The areas selected, and the active cell.
fn selected(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> (String, String) {
    wb.read_with(vcx, |wb, _| {
        let areas: Vec<_> = wb.state.areas().iter().map(CellRange::to_string).collect();
        (areas.join(","), wb.state.active().to_string())
    })
}

fn go(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, range: &str) {
    let (from, to) = range.split_once(':').unwrap();
    wb.update(vcx, |wb, cx| {
        wb.state.select(from.parse().unwrap(), false);
        wb.state.select(to.parse().unwrap(), true);
        cx.notify();
    });
    vcx.run_until_parked();
}

fn input(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> Option<String> {
    let at: CellRef = cell.parse().unwrap();
    wb.read_with(vcx, |wb, _| wb.state.input(at).map(|t| t.into_owned()))
}

fn entry(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
    wb.read_with(vcx, |wb, _| {
        wb.state.editor().map(|e| e.buffer.text().to_owned())
    })
}

fn notice(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
    wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()))
}

const BLOCK: &[(&str, &str)] = &[
    ("B2", "1"),
    ("C2", "2"),
    ("B3", "=B2+C2"),
    ("C3", "=B3*2"),
    ("F9", "far"),
];

#[gpui::test]
fn ctrl_q_without_data_says_so_and_quits_nothing(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "J20:J20");
    press(vcx, "ctrl-q");
    let said = notice(&wb, vcx).unwrap();
    assert!(said.contains("two or more cells with data"), "{said}");
    // Also while a cell is edited, which goes on.
    press(vcx, "f2 ctrl-q");
    assert!(entry(&wb, vcx).is_some());
    assert_eq!(vcx.windows().len(), 1);
}

#[gpui::test]
fn ctrl_a_takes_the_region_first_and_then_everything(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "C3:C3");
    press(vcx, "ctrl-a");
    assert_eq!(selected(&wb, vcx), ("B2:C3".into(), "C3".into()));
    press(vcx, "ctrl-a");
    assert!(wb.read_with(vcx, |wb, _| wb.state.whole_lines()) == (true, true));
    assert_eq!(selected(&wb, vcx).1, "C3");
    // A cell on its own has no region.
    go(&wb, vcx, "J20:J20");
    press(vcx, "ctrl-shift-space");
    assert!(wb.read_with(vcx, |wb, _| wb.state.whole_lines()) == (true, true));
    // In an entry it is the text that is selected.
    go(&wb, vcx, "F9:F9");
    press(vcx, "f2 ctrl-a");
    vcx.simulate_input("near");
    press(vcx, "enter");
    assert_eq!(input(&wb, vcx, "F9").as_deref(), Some("near"));
}

#[gpui::test]
fn end_mode_jumps_once(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    let mode =
        |vcx: &mut VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.mode_label().to_owned());
    go(&wb, vcx, "B2:B2");
    press(vcx, "end");
    assert_eq!(mode(vcx), "End Mode");
    press(vcx, "right");
    assert_eq!(selected(&wb, vcx).0, "C2");
    assert_ne!(mode(vcx), "End Mode");
    press(vcx, "right");
    assert_eq!(selected(&wb, vcx).0, "D2", "one cell again");
    // Pressed twice it is off, and Escape ends it.
    press(vcx, "end end");
    assert_ne!(mode(vcx), "End Mode");
    press(vcx, "end escape");
    assert_ne!(mode(vcx), "End Mode");
    go(&wb, vcx, "B2:B2");
    press(vcx, "end shift-down");
    assert_eq!(selected(&wb, vcx).0, "B2:B3");
    press(vcx, "end home");
    assert_eq!(selected(&wb, vcx).0, "F9", "the last cell");
    go(&wb, vcx, "A2:A2");
    press(vcx, "end enter");
    assert_eq!(selected(&wb, vcx).0, "C2", "the last of the row");
}

#[gpui::test]
fn the_cell_above_is_copied_as_formula_or_value(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "B4:B4");
    press(vcx, "ctrl-'");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("=B2+C2"), "as it stands");
    press(vcx, "enter");
    assert_eq!(input(&wb, vcx, "B4").as_deref(), Some("=B2+C2"));
    go(&wb, vcx, "C4:C4");
    press(vcx, "ctrl-\"");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("6"));
    press(vcx, "escape");
    assert_eq!(input(&wb, vcx, "C4"), None);
    // At the caret of an entry.
    vcx.simulate_input("=1+");
    press(vcx, "ctrl-shift-'");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("=1+6"));
}

#[gpui::test]
fn corners_active_cell_and_precedents_are_selected(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "B2:C3");
    for corner in ["C2", "C3", "B3", "B2"] {
        press(vcx, "ctrl-.");
        assert_eq!(selected(&wb, vcx), ("B2:C3".into(), corner.into()));
    }
    press(vcx, "shift-backspace");
    assert_eq!(selected(&wb, vcx).0, "B2");
    press(vcx, "ctrl-]");
    assert_eq!(selected(&wb, vcx).0, "B3");
    press(vcx, "ctrl-[");
    assert_eq!(selected(&wb, vcx).0, "B2,C2");
    go(&wb, vcx, "C3:C3");
    press(vcx, "ctrl-{");
    let (areas, _) = selected(&wb, vcx);
    assert_eq!(areas, "B2,C2,B3");
    go(&wb, vcx, "B2:B2");
    press(vcx, "ctrl-}");
    assert_eq!(selected(&wb, vcx).0, "B3,C3");
    go(&wb, vcx, "F9:F9");
    press(vcx, "ctrl-[");
    assert_eq!(notice(&wb, vcx).as_deref(), Some("No cells were found."));
}

#[gpui::test]
fn deleting_and_inserting_cells_asks_first(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    let open_form = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| matches!(wb.forms.dialog, Some(Form::Cells(_))))
    };
    go(&wb, vcx, "B2:B2");
    press(vcx, "ctrl--");
    assert!(open_form(vcx));
    press(vcx, "escape");
    assert_eq!(input(&wb, vcx, "B2").as_deref(), Some("1"), "nothing yet");
    // Shift cells up is offered first; Alt and a letter pick another.
    press(vcx, "ctrl-- enter");
    assert_eq!(input(&wb, vcx, "F9").as_deref(), Some("far"));
    assert_eq!(input(&wb, vcx, "C2").as_deref(), Some("2"));
    press(vcx, "ctrl-z ctrl-+ alt-r enter");
    assert_eq!(input(&wb, vcx, "B3").as_deref(), Some("1"));
    assert_eq!(input(&wb, vcx, "F10").as_deref(), Some("far"));
    press(vcx, "ctrl-z");
    assert_eq!(input(&wb, vcx, "F9").as_deref(), Some("far"));
    // Whole rows go at once.
    press(vcx, "shift-space ctrl--");
    assert!(!open_form(vcx));
    assert_eq!(input(&wb, vcx, "F8").as_deref(), Some("far"));
}

#[gpui::test]
fn a_function_name_takes_its_arguments(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "H1:H1");
    vcx.simulate_input("=IF(");
    press(vcx, "ctrl-shift-a");
    let typed = entry(&wb, vcx).unwrap();
    assert!(typed.starts_with("=IF(") && typed.ends_with(')'), "{typed}");
    assert_eq!(typed.matches(',').count(), 2, "{typed}");
    press(vcx, "escape");
    vcx.simulate_input("=IF");
    press(vcx, "ctrl-a");
    wb.read_with(vcx, |wb, _| {
        assert!(matches!(wb.forms.dialog, Some(Form::Arguments(_))));
    });
}

#[gpui::test]
fn f3_puts_a_name_into_the_entry(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    press(vcx, "f3");
    wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_none(), "no names"));
    wb.update(vcx, |wb, _| {
        wb.state.define_name("Rate", None, "0.5").unwrap();
        wb.state.define_name("Base", None, "10").unwrap();
    });
    go(&wb, vcx, "H1:H1");
    vcx.simulate_input("=2*");
    press(vcx, "f3 down enter");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("=2*Rate"));
}

#[gpui::test]
fn number_keys_give_excels_formats(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "B2:B2");
    let mut format = |keys: &str| {
        press(vcx, keys);
        wb.read_with(vcx, |wb, _| {
            let format = wb.state.format_at(wb.state.active());
            format.map_or("General", |f| f.code()).to_owned()
        })
    };
    assert_eq!(format("ctrl-#"), "d-mmm-yy");
    assert_eq!(format("ctrl-@"), "h:mm AM/PM");
    assert_eq!(format("ctrl-$"), "$#,##0.00_);[Red]($#,##0.00)");
    assert_eq!(format("ctrl-!"), "#,##0.00");
    assert_eq!(format("ctrl-%"), "0%");
    assert_eq!(format("ctrl-^"), "0.00E+00");
    assert_eq!(format("ctrl-~"), "General");
}

#[gpui::test]
fn objects_hide_from_view_and_presses(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    go(&wb, vcx, "B2:C3");
    press(vcx, "alt-f1");
    let shown = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let all: Vec<_> = wb.state.drawings().collect();
            assert_eq!(all.len(), 1, "a chart was made");
            wb.state.drawing_shown(all[0])
        })
    };
    assert!(shown(vcx));
    press(vcx, "ctrl-6");
    assert!(!shown(vcx));
    press(vcx, "ctrl-6");
    assert!(shown(vcx));
}

#[gpui::test]
fn ctrl_tab_goes_round_the_windows(cx: &mut TestAppContext) {
    let (_, vcx) = open(BLOCK, cx);
    let here = vcx.update(|window, _| window.window_handle());
    let here = here.downcast::<Workbook>().unwrap();
    let app: &mut TestAppContext = vcx;
    let second = app.add_window(|_, cx| Workbook::new(Book::new(), None, None, cx));
    let third = app.add_window(|_, cx| Workbook::new(Book::new(), None, None, cx));
    app.update(|cx| {
        use crate::workbook::arrange::window_beside;
        assert_eq!(window_beside(cx, here, true), Some(second));
        assert_eq!(window_beside(cx, third, true), Some(here));
        assert_eq!(window_beside(cx, here, false), Some(third));
    });
}

#[gpui::test]
fn a_wheel_with_ctrl_and_shift_scrolls_across(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    vcx.simulate_event(ScrollEvent {
        position: point(px(500.), px(500.)),
        delta: ScrollDelta::Lines(point(0., -2.)),
        modifiers: Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        },
        ..ScrollEvent::default()
    });
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert!(wb.state.origin().col > 0);
        assert_eq!(wb.state.origin().row, 0);
        assert!((wb.state.zoom() - 1.).abs() < 0.001);
    });
}
