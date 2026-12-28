# zcel's dialogs beside Excel's

What was compared, how, and what differs. `docs/design.md` (8.3) says
how a dialog is built; this page is the record of the comparison made
on 2026-12-24 with Excel 365 for Windows at 175%.

## How

Excel's side: `tools/excel_dialogs/read.ps1` starts an Excel of its own
with a small workbook and opens its dialogs one by one, through
`Application.Dialogs(n).Show` or `CommandBars.ExecuteMso`. A helper in
a process of its own (`helper.ps1`) finds each dialog's window, writes
down its controls as Microsoft Active Accessibility gives them (role,
name, access key, state, value, place and size) and closes it with
`WM_CLOSE`. No key is sent and no setting of Excel's is changed; the
Excel is closed by its process id at the end.

zcel's side: the ignored test `print_every_dialog`
(`crates/zcel/src/workbook/dialog.rs`) opens every dialog of
`every_dialog_draws_one_default_button_and_enter_presses_it` and prints
what a screen reader is given for each control (role, name, access
key, whether disabled, value) and the dialog's tab stops in order with
their access keys.

`tools/excel_dialogs/compare.py` sets the two beside each other: the
controls in order, the names zcel lacks, the access keys that differ.

    powershell -File tools\excel_dialogs\read.ps1 -Out <folder>
    cargo test -p zcel print_every_dialog -- --ignored --nocapture > zcel.txt
    python tools/excel_dialogs/compare.py <folder>\dialogs.txt zcel.txt

What Excel's older dialogs (window class `bosa_sdm_XL9`) do not tell
Active Accessibility is which button is the default; the newer ones
(`NUIDialog`) do. The tab order is Excel's order of controls in both
kinds.

## Boxes that take a reference

A box that takes a reference is made with `dialog_ref_field`
(`crates/zcel/src/workbook/range_pick.rs`) and a `BoxStyle`, which says
how the cells picked are written: `$C$4`, `=$C$4`, with the sheet's name,
without `$` signs. The styles were read from Excel's own dialogs. No
dialog handles a press on the sheet itself. Its boxes are added to the
list in `range_pick_tests.rs`, which tries each of them in A1 and R1C1.

## The test

`every_dialog_draws_one_default_button_and_enter_presses_it` walks 64
dialogs (37 before this comparison). For each: it is modal, one button
is drawn as the default, Enter presses it from the control that has the
keyboard and from every control that is not a button, and a click
outside the dialog leaves it open. Three open with their default
button disabled, so none is drawn as the default (Scenario Manager's
Show with no scenario, Merge Styles' OK with no other workbook, Insert
Hyperlink's OK with no address); Custom Lists' "List entries" keeps
Enter for the next line, as Excel's does.

## Faults found and corrected

- **Move or Copy.** Alt+B pressed OK: the label "Before sheet:" was
  made after the rows of its list, so its key went to the next control
  made. It reaches the list.
- **New Formatting Rule.** Alt+S did nothing, for the same reason; it
  reaches "Select a Rule Type".
- **Go To, Add Watch and Options.** A click outside closed them.
  Excel's are modal, and so are these now (Add Watch is not in the
  walk: it shares Go To's code).

## The table

"Same" under words means every control Excel names is in zcel under the
same name, in Excel's order; under keys, that every enabled control has
Excel's access key. Controls zcel shows disabled take no key until they
do something.

| Dialog | Excel's title | Words and order | Access keys | Differs |
|---|---|---|---|---|
| Advanced Filter | same | same | same | |
| Remove Duplicates | same | same | same | Excel's sentence above the list is not drawn. |
| Text to Columns | "Convert Text to Columns Wizard - Step 1 of 3", same | same | same | Step 1 only was read. |
| Consolidate | same | same | same | Browse is disabled; "All references" has no key while the list is empty. |
| Subtotal | same | same | same | |
| Group | same | same | same | |
| Settings (outline) | same | same | same | Automatic styles and Apply Styles are disabled. |
| Goal Seek | same | same | same | |
| Data Table | same | same | same | |
| Scenario Manager | same | same | same | "Scenarios" has no key while the list is empty. |
| Series | same | same | same | |
| Go To Special | same | same | same | Objects, Precedents and Dependents are disabled. |
| Go To | same | same | same | "Go to" has no key while the list is empty. |
| Zoom | same | same | same | |
| Custom Views | same | same | same | |
| Arrange Windows | same | same | same | |
| Move or Copy | same | same but "To book" | corrected | No "To book" list (`docs/limitations.md`). |
| Create Names from Selection | same | same | same | |
| Insert Function | same | same | same | |
| Style | same | same | same | |
| Create New Theme Colors | same | same | same | |
| Create New Theme Fonts | same | same | same | No sample. |
| New Formatting Rule | same | same | corrected | Alt+E, T, V do not reach the description's first, type and value controls. |
| Conditional Formatting Rules Manager | same | same | same | "Show formatting rules for", "Applies to" and Apply came on 2026-12-28, measured in Excel. |
| Custom Lists | same | not read | not read | Excel shows it as a page of a tab strip that told Active Accessibility nothing more. |
| Format Cells | same | Number page same | same | The other pages were compared on 2026-12-14. |
| Name Manager | same | same | same | The Value column, the Filter menu and the box under the list came on 2026-12-28, measured in Excel. |
| Row Height, Column Width | same | same | same | |
| Paste Special | same | same | same | Paste Link is disabled. |
| Page Setup | same | Page page same | same | Print quality is disabled; Excel's Print, Print Preview and Options are there. |
| Protect Sheet | same | same | same | The password is confirmed in a second field of the dialog, where Excel asks in a Confirm Password dialog. |
| Protect Structure and Windows | same | same | same | Structure is disabled (always on); the password is confirmed as above. |
| Create Table | same | same | same | The table's name is disabled. |
| Calculation Options | "Excel Options", Formulas page | the Calculation options section same | same | zcel shows that section alone as a dialog. |
| Insert Hyperlink | same | Text to display and Address same | same | Excel's "Link to" bar, Look in, ScreenTip and Bookmark are not there. |

Not read in Excel this time, because the dialog would not open without
keys or a pointer (`Dialogs.Show` refuses, or the command has no id
that `ExecuteMso` takes): Sort and Sort Options, Data Validation, New
Name, Paste Name, More Colors, Workbook Statistics, Compatibility
Checker, the Solver dialogs (an add-in's, which only show on the
desktop), Document Inspector (its window gave two controls), Create
Forecast Worksheet, Merge Styles, New Table Style, Insert Chart, Text
Import, Rename and Resize Table, Sparkline dialogs, and the PivotTable
dialogs. Sort, Data Validation, New Name and the PivotTable dialogs
were measured against Excel when they were built (ROADMAP, "The dialogs
rebuilt on the controls").

Left for a later pass, because their work was open elsewhere on the
day: the password dialog of encrypted files, the dialogs of the
drawings and of the slicers, Page Layout view's header and footer, the
Office Clipboard, and Insert Chart with the
chart dialogs (Insert Chart still closes on a click outside it).

## Looked at

In a debug build at 175%, in light and in dark, opened from the ribbon
by UI Automation and captured by window handle: Format Cells, Advanced
Filter, Remove Duplicates, Insert Function, Zoom, Custom Views and
Protect Sheet. Each draws whole in both, with its default button in the
brand colour and its disabled controls greyed. One fault was seen:
Insert Function's search box cut the end of its prompt ("...and then
click Go"). It is two lines high and wraps it now, as Excel's does. The others of the table were not looked at in a window on the day.
