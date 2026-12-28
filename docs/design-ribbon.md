# The ribbon

This is the specification of zcel's ribbon, written for the agents who
build it (F1 in `ROADMAP.md`). It records what zcel has, what Excel 365
for Windows shows, what zcel takes from OpenSheet, how the ribbon is
built, which icon each control gets, and the order the work goes in. The
sizes, colours and type of the ribbon are measured separately and live in
`docs/design.md`; this file names those measurements where it needs them
and does not repeat them.

Everything about Excel here was read from Excel itself on 2026-12-14
(Microsoft 365, Excel 16.0.20625.20206,
Windows 11 at 175% scaling), through UI Automation from PowerShell, with
a workbook holding a table, a PivotTable, a chart, a picture and a
sparkline group so that every contextual tab could be provoked. The
scripts are in `tools/excel_ribbon/` (see "How the measurements were
taken" at the end). Widths below are in logical pixels: the physical
pixels UI Automation reports, divided by 1.75.

## Decisions in brief

- **Write the ribbon; adapt three ideas from OpenSheet; port no code.**
  OpenSheet's ribbon is a builder of GPUI elements bound to its own
  command trait and to Excel for Mac's layout, with no accessibility
  tree; zcel's ribbon is data bound to GPUI actions and laid out by a
  pure function. What zcel takes is the shape of the folding algorithm
  (a tabulated order of steps, steps that gain nothing are skipped, the
  folded group's popup is the group itself) and the label-splitting rule
  for large buttons. Each is credited where it is used (see "OpenSheet:
  what is ported, adapted and written").
- **The content is data.** Every tab, group and control is a static
  record in `crates/zcel/src/ribbon/content.rs`: label, KeyTip, kind,
  icon, the action it dispatches and a function from `Facts` (read from
  `GridState`) to its enabled, toggled and value state. The same records
  drive drawing, folding, KeyTips, accessibility and the tests.
- **Excel's KeyTips, verbatim.** KeyTips are not computed; each control
  carries the KeyTip Excel gives it (Home is H, Bold is H 1, Format
  Painter is H F P), so muscle memory carries over.
- **Unavailable commands are shown disabled, as Excel shows them.** Excel
  never hides a built-in control because it cannot run now; it greys it
  out (Breaks, Unhide, Group are disabled in the measurements). zcel does
  the same for a command it lacks, inside a group where it has at least
  one command. A group in which zcel has no command at all is left out
  until one arrives, and so is a tab with no group left. A command that
  depends on a Microsoft online service or on something zcel will not
  have (Copilot, Forms, Office Scripts, Python in Excel, Data Types,
  Translate, Show Changes, Sheet View, ink, OLAP, the Office Store) is
  left out for good. The Draw, Automate and Help tabs are left out.
- **Folding follows Excel for Windows, measured.** The order in which
  groups give way on each tab was measured by narrowing Excel's window
  and is tabulated below; the widths are computed from the model and the
  measured metrics, never by building and measuring elements in a loop.
- **The ribbon replaces the toolbar everywhere and the in-window menu bar
  on Windows and Linux.** macOS keeps its native menu bar (`menus()`
  stays its source) and gets the ribbon too. KeyTips are offered on
  Windows and Linux, where Alt is free; on macOS the menu bar keeps the
  keyboard.
- **Icons are Fluent UI System Icons, embedded.** SVG files from
  `microsoft/fluentui-system-icons` (MIT) live in
  `assets/icons/fluent/`, are compiled into the binary through GPUI's
  `AssetSource`, and take the theme's colour because GPUI paints an SVG
  as an alpha mask in the element's text colour. Icons Fluent does not
  have are composed from Fluent icons or drawn by us, in
  `assets/icons/zcel/`. No Excel icon is used.
- **Counts.** Excel's ribbon as measured has 350 controls on the seven
  main tabs and the seven contextual tabs zcel will show. 130 map to an
  existing zcel command, 195 are missing, and 25 are out of scope. Of the
  130, 11 need a small new action that runs what a dialog already does
  (piece R2). Of the 195 missing, 95 are shown disabled and 100 are left
  out with their groups.

## What zcel has

zcel's commands are GPUI actions, declared with `actions!` (or, for the
few that carry data, `#[derive(Action)]`) in `crates/zcel/src/workbook.rs`
and `crates/zcel/src/workbook/*.rs`, handled on the `Workbook` view, and
offered today in four places: the menu bar (`menus()` in `workbook.rs`,
the system's on macOS and drawn by `workbook/menu.rs` elsewhere), the
toolbar (`workbook/toolbar.rs`), the context menus of cells, headers and
sheet tabs, and the key bindings (`key_bindings()`, documented in
`docs/shortcuts.md`). There are 300 actions. By module:

| Module | Actions |
| --- | --- |
| `workbook.rs` (moving and editing) | MoveUp, MoveDown, MoveLeft, MoveRight, SelectUp, SelectDown, SelectLeft, SelectRight, JumpUp, JumpDown, JumpLeft, JumpRight, JumpSelectUp, JumpSelectDown, JumpSelectLeft, JumpSelectRight, Confirm, ConfirmUp, ConfirmArray, TabNext, TabPrev, Cancel, EditCell, Backspace, Delete, PageUp, PageDown, Home, SelectHome, End, SelectEnd, GoToStart, GoToEnd, SelectToStart, SelectToEnd, SelectPageUp, SelectPageDown, SelectAll, SelectRow, SelectColumn, WordLeft, WordRight, SelectWordLeft, SelectWordRight, DeleteWordBack, NewLine, InsertDate, InsertTime, FillSelection, ContextMenu |
| `workbook.rs` (file and window) | NewWindow (New), Open, Save, SaveAs, CloseWindow, Quit |
| `workbook.rs` (sheets, rows, columns, cells) | InsertSheet, RenameSheet, DeleteSheet, NextSheet, PreviousSheet, InsertRows, InsertColumns, DeleteRows, DeleteColumns, InsertLines, DeleteLines, InsertCellsDown, InsertCellsRight, DeleteCellsUp, DeleteCellsLeft, HideRows, UnhideRows, HideColumns, UnhideColumns |
| `workbook.rs` (view) | FreezePanes, FreezeTopRow, FreezeFirstColumn, UnfreezePanes, ToggleGridlines, ToggleFormulas |
| `workbook.rs` (number formats) | FormatGeneral, FormatNumber, FormatCurrency, FormatPercent, FormatScientific, FormatDate, FormatShortDate, FormatTime, IncreaseDecimal, DecreaseDecimal |
| `workbook.rs` (data and editing) | SortAscending, SortDescending, ToggleFilter, Undo, Redo, Copy, Cut, Paste, Find, Replace, FindNext, FindPrevious, GoTo, FillDown, FillRight, ClearAll, ClearContents |
| `styling.rs` | ToggleBold, ToggleItalic, ToggleUnderline, ToggleStrikethrough, AlignLeft, AlignCenter, AlignRight, ToggleWrap, ClearFormatting, FontColorAutomatic, FontColorRed, FontColorGreen, FontColorBlue, FontColorPurple, FillNone, FillYellow, FillGreen, FillBlue, FillOrange, FillGray, AllBorders, OutsideBorders, NoBorders, FontDefault, FontArial, FontCalibri, FontCourierNew, FontGeorgia, FontHelvetica, FontTimesNewRoman, FontVerdana, FontSizeDefault, FontSize8 to FontSize36 (12 sizes), IncreaseFontSize, DecreaseFontSize |
| `merges.rs` | MergeCells, MergeAndCenter, MergeAcross, UnmergeCells |
| `format_cells.rs` | FormatCells |
| `sizes.rs` | RowHeightDialog, ColumnWidthDialog |
| `conditional.rs` | HighlightGreaterThan, HighlightLessThan, HighlightBetween, HighlightEqualTo, HighlightTextContains, HighlightDateOccurring, HighlightDuplicates, HighlightUnique, HighlightTopItems, HighlightTopPercent, HighlightBottomItems, HighlightBottomPercent, HighlightAboveAverage, HighlightBelowAverage, NewRule, MoreHighlightRules, MoreTopBottomRules, MoreDataBarRules, MoreColorScaleRules, MoreIconSetRules, ScaleGreenYellowRed, ScaleRedYellowGreen, ScaleGreenWhiteRed, ScaleRedWhiteGreen, ScaleBlueWhiteRed, ScaleWhiteRed, ScaleWhiteGreen, BarsBlue, BarsGreen, BarsRed, BarsOrange, IconsArrows, IconsTrafficLights, IconsSymbols, IconsFlags, IconsRatings, IconsQuarters, ClearRulesInSelection, ClearRulesOnSheet, ManageRules |
| `clipboard.rs` | PasteSpecialDialog, PasteValues, PasteFormats, PasteTranspose |
| `tables.rs` | InsertTable, ConvertToRange, ToggleHeaderRow, ToggleTotalRow, ToggleBandedRows, ToggleBandedColumns, ToggleFirstColumn, ToggleLastColumn, ToggleFilterButtons, TableStyles, ResizeTable, RenameTable, SetTotalsFunction (data) |
| `pivots.rs`, `pivot_dialogs.rs` | InsertPivotTable, RefreshPivot, RefreshAllPivots, PivotFields, PivotFieldSettings, RemovePivot, DesignPivot (data: layout, subtotals, grand totals, blank rows, repeated labels), PivotValueSettings, PivotGroup, PivotUngroup, PivotCalculatedField, PivotCalculatedItem |
| `charts.rs` | EditChart, InsertChartSheet |
| `insert_chart.rs` | InsertChartDialog, InsertChartOn, InsertChart |
| `background.rs` | SheetBackground |
| `cell_pictures.rs` | InsertPictureInCell, PlaceInCell, PlaceOverCells |
| `drawings.rs` | InsertPicture, BringToFront, SendToBack, DeleteDrawing, LineSparklines, ColumnSparklines, WinLossSparklines, ClearSparklines |
| `sparkline_edit.rs`, `sparkline_dialog.rs` | GroupSparklines, UngroupSparklines, ClearSparklineGroups, EditSparklineData, EditSingleSparklineData, SparklineStyles, SparklineOptions |
| `validation.rs` | ValidateData, ClearValidation, CircleInvalidData, ClearValidationCircles, ShowListChoices |
| `links.rs` | InsertHyperlink, OpenHyperlink, RemoveHyperlink |
| `notes.rs` | EditNote, DeleteNote, NewComment, ReplyToComment, EditComment, DeleteComment, ResolveComment |
| `names.rs` | NameManager |
| `sort.rs` | SortDialog |
| `calc.rs` | CalculateNow, CalculateSheet, CalculateAll, CalculationOptions |
| `print.rs`, `breaks.rs` | OpenPageSetup, PrintPreview, ExportPdf, SetPrintArea, AddToPrintArea, ClearPrintArea, InsertPageBreak, RemovePageBreak, ResetPageBreaks, TogglePageBreaks |
| `protection.rs`, `edit_ranges.rs` | ProtectSheet, UnprotectSheet, ProtectWorkbook, UnprotectWorkbook, AllowEditRanges |
| `tabs.rs` | DuplicateSheet, HideSheet, UnhideSheets, UnhideSheet (data), SetTabColor (data) |
| `split.rs` | SplitPanes, RemoveSplit |
| `status.rs` | ZoomIn, ZoomOut, ZoomActual, ToggleStat (data) |
| `windows.rs` | NewWindowOnBook |
| `recent.rs` | OpenRecent (data), ClearRecent |
| `settings.rs` | SetFormulaLanguage (data) |
| `formula_aids.rs` | ToggleAbsolute |
| `toolbar.rs`, `menu.rs` | ToggleToolbar, FocusMenuBar |

Most of these are keyboard commands with no place on a ribbon. The
mapping table at the end of this file says, for every control of
Excel's ribbon, which of them it runs.

### Where the menu bar's commands go

On Windows and Linux the in-window menu bar goes, so every command it
offers today needs another home. Excel's own places are used:

| Menu bar today | Its home with the ribbon |
| --- | --- |
| zcel > Quit zcel | File menu (interim, below): Exit |
| File > New, Open, Open Recent, Close, Save, Save As, Page Setup, Print, Export as PDF | The File tab. Until the backstage view (F2) exists, the File tab is a button that opens these as a menu, with Options (below) and Exit at its end. Save is also on the Quick Access Toolbar of the title bar (F1, title bar item) |
| Edit > Undo, Redo | Quick Access Toolbar; Ctrl+Z, Ctrl+Y |
| Edit > Cut, Copy, Paste, Paste Special and its three items | Home > Clipboard |
| Edit > Fill Down, Fill Right; Clear submenu | Home > Editing > Fill, Clear |
| Edit > Select All, Find Next, Find Previous | Keyboard (Ctrl+A; Find Next and Find Previous have their shortcuts) and the Find dialog, as in Excel |
| Edit > Find, Replace, Go To | Home > Editing > Find & Select |
| Edit > Hyperlink, Open Hyperlink, Remove Hyperlink | Insert > Links; Open and Remove are on the cell's context menu, as in Excel |
| Edit > the note and comment items | Review > Comments, Review > Notes, and the cell's context menu |
| Edit > Picture, Bring to Front, Send to Back, Delete | Insert > Illustrations > Pictures; the Arrange groups; Delete key |
| Edit > Chart items, Edit Chart | Insert > Charts; Chart Design |
| Edit > Name Manager | Formulas > Defined Names |
| View > Freeze, Split, Gridlines | View > Window, View > Show |
| View > Show Formulas | Formulas > Formula Auditing |
| View > Page Breaks (`TogglePageBreaks`) | Excel has it under File > Options > Advanced; until F2's Options exists it is in the File menu's Options submenu |
| View > Zoom In, Zoom Out, Actual Size | The status bar's zoom slider (F1); View > Zoom > 100%; Ctrl with the wheel |
| View > Toolbar | Goes; Ribbon Display Options replaces it |
| Formulas > Calculate Now, Calculate Sheet, Calculation Options | Formulas > Calculation |
| Formulas > Calculate All | Ctrl+Alt+F9, as in Excel |
| Formulas > Formula Language | File menu's Options submenu (Excel has it in File > Options > Language) |
| Sheet > Insert, Rename, Delete Sheet, Duplicate, Hide, Unhide, Tab Color | Home > Cells (Insert, Delete, Format) and the sheet tab's context menu |
| Sheet > Next Sheet, Previous Sheet | Ctrl+Page Down, Ctrl+Page Up |
| Sheet > rows, columns and cells | Home > Cells |
| Sheet > protection items | Review > Protect; Home > Cells > Format |
| Format > everything | Home (Font, Alignment, Number, Styles, Cells) |
| Data > Sort, Filter, Validation | Data > Sort & Filter, Data > Data Tools; Home > Editing |
| Table menu | Table Design; Insert > Tables; Home > Styles > Format as Table |
| PivotTable menu | PivotTable Analyze, PivotTable Design; Insert > Tables. Convert to Values (`RemovePivot`) has no Excel place; it stays on the PivotTable's context menu |
| Window > New Window, the window list | View > Window > New Window, Switch Windows |

The File menu's Options submenu is a stopgap: it holds Page Breaks,
Formula Language and anything else that Excel keeps in File > Options,
and it goes when F2's backstage brings the Options dialog.

Done 2026-12-14: the File tab opens the backstage view and File >
Options is a dialog (`docs/design.md`, 3.15 and 3.16). Exit is no
longer on File, as it is not on Excel's; the window's Close button and
Alt+F4 quit. The settings' commands (Office Theme, Formula Language,
Page Breaks) and Exit are still listed by the search box.

## Excel's ribbon

### The frame around the tabs

Top to bottom, Excel's window shows:

- The title bar: the Quick Access Toolbar at its left (AutoSave switch,
  KeyTip 1; Save, 2; Undo, a split button, 3; Redo, a split button, 4;
  Customize Quick Access Toolbar), the file name (KeyTip B), the search
  box (Q), the account (Z P) and the caption buttons. This is the title
  bar item of F1, not the ribbon; it is where Undo, Redo and Save go.
- The tab strip: the File tab (a button, KeyTip F, that opens the
  backstage view), then the tabs, each a selectable tab item with its
  KeyTip: Home H, Insert N, Draw J I, Page Layout P, Formulas M, Data A,
  Review R, View W, Automate U 2, Help Y, and after them the contextual
  tabs of the selection. At the right of the strip are a Comments toggle
  (Z C) and a Share menu (Z S); zcel leaves both out (Comments opens a
  pane that F2 brings; Share is a cloud service).
- The groups of the selected tab, each with its name under it and, for
  some, a dialog launcher at the bottom right. A group's own KeyTip (Z
  and a letter, such as Clipboard's Z L) opens it when it is folded.
- At the bottom right of the ribbon, Ribbon Display Options (Z R), a menu
  with Full-screen mode, Show tabs only, Always show Ribbon and Hide
  Quick Access Toolbar, and nothing else (`docs/design.md`, section
  3.4): Excel for Windows has no single-line ribbon, and zcel builds
  none.

The backstage view of File lists Home (F, H), New (F, N), Open (F, O),
Share (F, Z), Info (F, I), Save (F, S), Save As (F, A), Print (F, P),
Export (F, E), Close (F, C), Account (F, D) and Options (F, T). It is
F2's.

### Tabs and when they show

| Tab | KeyTip | Shown | zcel |
| --- | --- | --- | --- |
| File | F | always | a menu until F2's backstage |
| Home | H | always | shown |
| Insert | N | always | shown |
| Draw | J I | always (pen and touch) | left out: ink |
| Page Layout | P | always | shown |
| Formulas | M | always | shown |
| Data | A | always | shown |
| Review | R | always | shown |
| View | W | always | shown |
| Automate | U 2 | always | left out: Office Scripts |
| Help | Y | always | left out: online help |
| Table Design | J T | the active cell is in a table | shown |
| PivotTable Analyze | J T | the active cell is in a PivotTable | shown |
| PivotTable Design | J Y | the active cell is in a PivotTable | shown (UI Automation names it "Design") |
| Chart Design | J C | a chart is selected | shown |
| Format (chart) | J A | a chart is selected | shown, Arrange only |
| Picture Format | J P | a picture is selected | shown, Arrange only |
| SmartArt Design | J S | a SmartArt diagram is selected | shown |
| Format (SmartArt) | J O | a SmartArt diagram is selected | left out: zcel formats no single shape of one |
| Slicer | J O | a slicer is selected | shown |
| Sparkline | J D | the active cell holds a sparkline | shown |
| Header & Footer | J H | a header or footer is being typed in Page Layout view | shown; Excel selects it when the typing starts |

Contextual tabs follow the main ones, in the order above. When the
selection gains a contextual tab Excel does not switch to it; the
selected tab stays, and the contextual tab is offered beside it (a
newly inserted chart or table is the exception: Excel selects Chart
Design or Table Design right after the insertion). When the selection
loses the contextual tab that is shown, Excel goes back to the tab that
was selected before it, else Home.

Each control's kind, as UI Automation reports it, is one of: button
(Invoke), toggle (a button with Toggle), split button (a main half that
runs and an arrow half, More Options, that opens a menu), dropdown (a
menu item with ExpandCollapse: the whole control opens a menu), combo
box (an editable field with a list), spin box (a field with More and
Less), check box, text field, gallery (a list of previews in the ribbon,
with a More button that opens it full), and launcher (the small button
at a group's corner that opens its dialog). Size is large (a column of
its own, icon over a label of up to two lines) or small (a row of a
stack of three, icon and maybe label), as Excel shows it in a window
2,000 px wide, before anything folds.

## OpenSheet: what is ported, adapted and written

OpenSheet (`github.com/0xtlt/opensheet`, MIT OR Apache-2.0, read at
commit `8afdbbf9c99edfa2e36f00119eafd11c64add656` of 2026-12-04) is a
Rust and GPUI spreadsheet with a ribbon. It targets `gpui` 0.2.2 and
copies Excel for Mac; zcel is on `gpui-pre` 0.3.12, has an accessibility
tree to keep (0.2-E) and copies Excel for Windows. The files read:

| File | What it is | zcel |
| --- | --- | --- |
| `crates/app/src/ribbon.rs` (2,716 lines) | The tab strip and every tab, written as code: each group is a call to `group()` or `launcher_group()` with its controls built by helpers on the app (`cmd_large`, `cmd_labeled`, `cmd_icon`, `cmd_check`, `small`, `launcher`) from values of the `features::Command` trait (label, icon, enabled, checked, run). Contextual tabs come from `features::context_tabs(app)`. | **Write.** The tabs are Excel for Mac's (its groups, labels and order differ from Windows'), the controls are built on OpenSheet's app and command trait rather than on GPUI actions, nothing carries a KeyTip, a role, a name or a state for a screen reader, and the content is not data that a test or the KeyTips can read. One rule is **adapted**: `split_label`, which breaks a large button's label in two at the space nearest its middle when it is longer than 11 characters; zcel's large buttons break the same way and put the dropdown arrow on the second line, as Excel for Windows does. |
| `crates/app/src/ribbon_fold.rs` (874 lines) and its tests (629 lines) | Folding. Groups go through four stages (full, stacked, compact, folded) in an order tabulated per tab from Excel for Mac's `Excel.ribbonb`, then from the right. Widths are found by building the tab's elements inside a `canvas`, laying each group out as a root, and rebuilding with one more step until it fits (up to 6 builds per group plus 8 per frame). A step that does not narrow the tab is marked useless and skipped; each step remembers the width the tab needed before it, so it is undone when that much room comes back; when every step is taken the ribbon scrolls. The drop-down of a folded group is the group itself, built in full and painted over the window. State is kept in thread-locals keyed by window. | **Adapt the algorithm, write the code.** Kept: the tabulated order (measured from Excel for Windows instead, below), skipping a step that gains less than it should, undoing steps as room returns, scrolling as the last resort, and the folded group's popup being the same group record drawn in full. Not kept: measuring by building elements. zcel computes each group's width from the model, the metrics in `docs/design.md` and the width of each label from the text system, in a pure function that tests call with a fake text measure and no window; elements are built once per frame. Not kept either: the per-window thread-local state (zcel keeps it on the `Workbook`), and the four Mac stages (Excel for Windows has per-group templates, below). |
| `crates/app/src/icons.rs` (777 lines) | 191 monochrome icons drawn by hand as SVG path bodies on a 16 px grid, wrapped in an `<svg>` element at load time, and an `AssetSource` serving them under `icons/<name>.svg`. | **Write.** The icons are OpenSheet's own drawings, not Fluent, and zcel uses Fluent UI System Icons. The `AssetSource` pattern is the one GPUI documents and is eight lines; zcel writes its own over embedded files (see "Icons"). |
| `crates/app/src/shell.rs` (769 lines) | Modal dialogs, alerts and message boxes, and panes docked at the right of the grid. Nothing of the ribbon. | **Nothing for the ribbon.** F2's task panes may read `open_pane` and `PaneEntry` for ideas; that is F2's decision. |
| `crates/app/src/features/mod.rs` | The `Command` trait (label, label in context, icon, run, enabled, checked), `ContextTab` and the `Feature` trait through which each feature module adds commands, contextual tabs and drawing. | **Adapt the idea.** zcel's commands are already GPUI actions with handlers on the `Workbook`; what OpenSheet's trait adds (enabled, checked, a label that depends on the state) zcel puts in each control's record as a function of `Facts`. Contextual tabs are keyed by a `Context` value computed from the selection, as OpenSheet's `context_tabs` does. |

### How the attribution is recorded

No OpenSheet code is copied, so no copyright line has to travel. The
adapted ideas are credited where they are used: the module comment of
`crates/zcel/src/ribbon/fold.rs` says that the approach (tabulated
steps, skipping steps that gain nothing, undoing as room returns, the
folded group drawn in full in its popup) follows OpenSheet's
`ribbon_fold.rs`, with the repository, the commit above and its licence,
and the doc comment of the label-splitting function says the same of
`split_label`. If a later piece does copy code from OpenSheet (more than
a line or two of a function or a test), it keeps OpenSheet's notice,
`Copyright (c) 2026 The OpenSheet contributors`, in a comment above the
copied item with the licence named (MIT, which OpenSheet offers beside
Apache-2.0), and adds OpenSheet to a "Third-party code" section of
`README.md` with the same line. zcel's own licence (MIT OR Apache-2.0)
is unchanged by either.

## The design

### Where it lives

| Path | What | GPUI |
| --- | --- | --- |
| `crates/zcel/src/ribbon.rs` and `crates/zcel/src/ribbon/` | The ribbon's logic, testable without a window. A top-level module of the app crate beside `state` and `workbook`. | Types only (`Action`, `MenuItem`, `SharedString`); no window, no element |
| `ribbon/model.rs` | The types: `Tab`, `Group`, `Control`, `Kind`, `Form`, `Icon`, `Run`, `Context`, `ControlState` | |
| `ribbon/content.rs` and `ribbon/content/` | Every tab, group and control as static data, in Excel's order, from the mapping table at the end of this file; a file for each tab | |
| `ribbon/facts.rs` | `Facts`, read from `GridState` once per frame, and the state functions the content names | none: reads `GridState` only |
| `ribbon/steps.rs` | The order Excel folds each tab's groups in. Generated from the sweeps by `tools/excel_ribbon/steps.py` | none |
| `ribbon/fold.rs` | `Metrics`, the width of every control in every form, a group's layout, and `fit()` | none |
| `ribbon/fold/measured.rs` | Excel's group widths and the window width of each step, for the regression test. Generated by the same script | none |
| `ribbon/keytips.rs` | The KeyTip state machine | none |
| `ribbon/display.rs` | The display mode (always shown, tabs only) and the selected and remembered tabs | none |
| `crates/zcel/src/workbook/ribbon_actions.rs` | What the content takes from the workbook's modules, which are private to it: their actions re-exported, and the menus they build for the menu bar | `MenuItem` |
| `crates/zcel/src/workbook/ribbon_view.rs` | `impl Workbook`: drawing the tab strip, the groups and each kind of control, the popups of folded groups and galleries, KeyTip badges, and the accessibility of all of it | yes |
| `crates/zcel/src/icons.rs` | The `AssetSource` that serves the embedded SVG files | `AssetSource` |
| `assets/icons/fluent/` | The Fluent SVG files used, with `LICENSE` (Microsoft's MIT notice) and `SOURCE` (the repository and commit they come from) | |
| `assets/icons/zcel/` | The icons zcel composes or draws | |

`workbook/toolbar.rs` is deleted when the ribbon lands. `workbook/menu.rs`
keeps the popup menus (context menus, and now the ribbon's dropdowns) and
loses the in-window bar on Windows and Linux.

### The data model

```rust
/// A tab of the ribbon. `context` is `None` for a main tab.
pub struct Tab {
    pub id: &'static str,            // "home", "table_design"
    pub label: &'static str,         // "Home"
    pub keytip: &'static str,        // "H"; "JT" for two letters
    pub context: Option<Context>,
    pub groups: &'static [Group],
    /// The order Excel folds this tab's groups in (see "Folding").
    pub steps: &'static [Step],
}

/// One step of folding: groups that change together, each named by its
/// id with the template it moves to (`FOLDED` for one button).
pub struct Step(pub &'static [(&'static str, u8)]);

/// What makes a contextual tab appear.
pub enum Context { Table, PivotTable, Chart, Picture, Sparkline, HeaderFooter }

pub struct Group {
    pub id: &'static str,            // "home.clipboard"
    pub label: &'static str,         // "Clipboard"
    pub keytip: &'static str,        // "ZL", the KeyTip that opens it folded
    pub icon: Icon,                  // shown on the button it folds into
    pub controls: &'static [Control],
    pub launcher: Option<Control>,   // the dialog launcher at its corner
    /// Its layouts, widest first. Folded comes after the last.
    pub templates: &'static [Template],
}

/// One layout of a group: its parts, left to right. Controls are named
/// by the last word of their id ("bold" for "home.font.bold").
pub struct Template(pub &'static [Part]);

pub enum Part {
    Large(&'static str),                  // a column of its own; a gallery here is collapsed
    Stack(u8, &'static [Cell]),           // columns of 3 rows, or of 2 centred, filled downwards
    Rows(&'static [&'static [Cell]]),     // 2 or 3 rows of cells side by side
    Gallery(&'static str, u8),            // a gallery's band at its n-th column count
    Separator,                            // a vertical line between two parts
}

pub enum Cell {
    Labeled(&'static str),   // icon and label; a check box; a field with its label before it
    Icon(&'static str),      // icon alone
    Field(&'static str, u8), // a combo box at its n-th width; a spin box; a text field
    Text(&'static str),      // a caption that is not a control ("Table Name:")
    Gap,                     // a wider gap between two cells of a row
}

pub struct Control {
    pub id: &'static str,            // "home.font.bold"
    pub label: &'static str,         // Excel's name: "Bold", "Sort..."
    pub short: &'static str,         // what is drawn when it is not the label ("View" for "Gridlines View")
    pub keytip: &'static str,        // "1"; "FP" for Format Painter
    pub kind: Kind,
    pub icon: Icon,
    pub tip: &'static str,           // the tooltip's sentence
    pub run: Run,
    /// Enabled, toggled and value, from the facts of the frame.
    pub state: fn(&Facts) -> ControlState,
}

pub enum Kind {
    Button,
    Toggle,
    /// A main half that runs `run`, an arrow half that opens `menu`.
    Split { menu: fn(&Facts) -> Vec<gpui::MenuItem> },
    Dropdown { menu: fn(&Facts) -> Vec<gpui::MenuItem> },
    Combo { menu: fn(&Facts) -> Vec<gpui::MenuItem>, widths: &'static [f32] },
    CheckBox,
    Spin { width: f32 },
    TextField { width: f32 },
    /// `columns` are the counts of previews shown, widest first, each
    /// `item` px wide; `run` opens the whole gallery.
    Gallery { items: fn(&Facts) -> Vec<GalleryItem>, columns: &'static [u8], item: f32 },
}

/// How a control is drawn where a template puts it (what `fold::layout_group` reports).
pub enum Form {
    Large,          // a column of its own: 32 px icon over a one- or two-line label
    Labeled,        // a row: 16 px icon and label
    Icon,           // a row: 16 px icon alone (the tooltip keeps the name)
    Narrow(u8),     // a combo box at its n-th width, or a gallery at its n-th column count
    Collapsed,      // a gallery shown as a large button that opens it
}

pub enum Run {
    /// Given the facts, because a few controls run the way back while
    /// they are on (Protect Sheet runs UnprotectSheet on a protected sheet).
    Action(fn(&Facts) -> Box<dyn gpui::Action>),
    /// Pressing it opens its menu: a dropdown, a combo box.
    Menu,
    /// zcel has no such command: drawn disabled, with "Not available in
    /// zcel yet" as its accessible description. On a split button it is
    /// the main half that is missing; the arrow still opens the menu.
    Missing,
}

pub enum Icon {
    Fluent(&'static str),                         // "clipboard_paste": size and variant are chosen when drawn
    Accent { base: &'static str, accent: &'static str }, // a colour bar drawn in the current colour
    Zcel(&'static str),                           // composed or drawn by zcel
    None,
}

pub struct ControlState {
    pub enabled: bool,
    pub toggled: Option<bool>,
    pub value: Option<SharedString>,   // a combo box's text, a field's text
    pub label: Option<&'static str>,   // a label that depends on the state ("Unprotect Sheet")
}
```

Content is `static` data: `fn` pointers build the boxed action and the
menu items when needed, so nothing allocates until a control is drawn
or run. A dropdown's menu reuses the functions that build the menu
bar's submenus today (`styling::menu_items()`, `merges::menu_items()`,
`conditional::menu_items()`, `clipboard::menu_items()`, and the rest
named in the mapping table), so the menus keep one definition; they are
reached through `workbook/ribbon_actions.rs`, because the workbook's
modules are private to it. A command a menu lists and zcel lacks is a
disabled item. A control whose command zcel lacks has `Run::Missing`;
one zcel does not show at all is not in `content.rs` (the mapping table
lists both). A test reads the mapping table from this file and checks
the content against it: group, name, kind and KeyTip of every row
marked shown or disabled, in order.

A control's `label` is Excel's name for it, with the three dots of a
command that opens a dialog ("Sort..."); Excel draws the label without
them, and so does zcel (`Control::caption()`).

Contextual tabs are in `content.rs` like the others, with `context`
set. `Facts::contexts()` returns the set for the selection:

| Context | When (read from `GridState`) |
| --- | --- |
| `Table` | `active_table()` is `Some` and no drawing is selected |
| `PivotTable` | `active_pivot()` is `Some` and no drawing is selected |
| `Chart` | `selected_chart()` is `Some` |
| `Picture` | `selected_drawing()` is a picture |
| `Sparkline` | `selected_sparkline_group()` is `Some` |
| `HeaderFooter` | a header or footer is being typed in place (the workbook's, not `GridState`'s: `Workbook::header_facts`) |

The ribbon keeps the selected tab by id. When the selected tab is a
contextual one and its context goes, the selection returns to the tab
selected before it, else Home. When an action inserts a chart or a table
(`InsertTable`, `Insert…Chart`), the workbook selects Table Design or
Chart Design once, as Excel does; nothing else switches tabs by itself.

### Facts and state

`Facts` is a plain struct built from `GridState` at the start of each
frame by `Facts::read(&GridState)`. It holds what the state functions
need and nothing GPUI: the active cell's style as the toolbar reads it
now (font family, size, bold, italic, underline, strikethrough,
horizontal alignment, wrap, merged, number format label), the contexts,
the table's options (`table_option`), the PivotTable design
(`pivot_design_is`), frozen panes, split, gridlines and formulas shown,
sheet and workbook protection, whether the field list or another dialog
is open (`field_list_open` and `modal`, which the workbook's view sets
after `read`, since `GridState` does not know them), and whether a cell
is being edited. While text is being edited,
Excel greys out most of the ribbon (everything but the font controls
that apply to the characters, Clipboard, and a few others); `Facts`
carries `editing` and each state function decides, following Excel.

A control is enabled when its state function says so, its `Run` is an
action, and GPUI has a handler for that action from the workbook's focus
(`window.is_action_available`, as `menu.rs` checks menu items now). The
first two are pure and tested; the third is checked when drawing.

### Layout and widths

The ribbon is a fixed-height band (its heights and its type are in
`docs/design.md`). A group is a column: its controls on top, its label
at the bottom with the launcher at its right. Its controls are laid out
from its current template, part by part, left to right. The sizes below
were measured from Excel with `tools/excel_ribbon/rows.ps1`, which
records the position and size of every control at every width where
something changes; they are the defaults of `fold::Metrics`, in logical
pixels (the measurements were taken at 175% and divided).

- A group is 96 high with 8 of padding at its left and right; groups
  stand side by side with nothing between them. Two parts of a group,
  two cells of a row and two columns of a stack are 1.7 apart (3 px at
  175%); a `Separator` between two parts takes 12.6 in all.
- A `Large` control is a column of its own, 76.6 high, as wide as its
  label and 4.9, and at least 41.1. A label with a space or a slash is
  drawn on two lines, split at the one that makes the control
  narrowest; a dropdown's or split button's arrow (11.4) ends the second
  line, or goes under a one-line label. (Excel splits "Format as Table"
  after "as", not at its middle, and "Win/Loss" after the slash.)
- Small controls are 24 high, in three rows (tops at 1.7, 27.4 and 53.1)
  or two centred ones (9.7 and 41.7). A `Stack` fills columns top to
  bottom, each column as wide as its widest cell; `Rows` lays each row
  out by itself, with a `Gap` (4.6 in place of 1.7) where Excel sets
  cells apart (between Underline and Borders).
- A `Labeled` button is its label and 33.4; a dropdown, its label and
  45; a split button, its label and 57.5; a check box, its label and
  24.9; a field, its label with a colon, 28.6, and the field.
- An `Icon` button is 25.7 wide, a dropdown 40, a split button 40.6, or
  49.7 if some template of its group shows it with its label (Excel
  draws Copy, AutoSum and Merge & Center wider than Underline, Borders
  and Fill Color, which never show a label).
- A combo box, a spin box and a text field have the widths their record
  gives (Font is 120 then 100, Number Format 153.1 then 95.4).
- A gallery is a band 62.9 high, as wide as its previews and 31.4 for
  its scroll and More buttons; a template gives the number of previews.
  As a `Large` part it is the button that opens it.
- A folded group is a large button of the group's whole height: its
  label and 18.9, at least 54.9, the label split as a large control's
  with an arrow.
- A launcher is 16 square at the group's bottom right corner.

`fold::layout_group(group, stage, &Metrics, &dyn Measure)` places every
control of a group (its index, its `Form`, its rectangle), the captions,
the separators and the launcher; `fold::group_width` is its width.
`Measure` is a trait with one method, `text(&str) -> f32`: the app
implements it with GPUI's text system at the ribbon's font, and the
tests with Segoe UI's advance widths at 12 px. The view draws from these
rectangles, the KeyTip badges are placed from them, and the tests check
them (inside the group, none overlapping).

Against Excel, the widths so computed of the 44 groups zcel holds whole
are within 4 px, but for Sparkline's Style group, 16 px wider: Excel
draws Sparkline Color, a split button, 15 px narrower with its label
than its other labelled split buttons for the same text, and why was not
found. The differences left are kerning, which the test's measure lacks,
and the rounding of Excel's layout at 175%.

### Folding

Excel for Windows gives each group a list of templates, widest first,
and each tab an ordered list of steps; a step moves one group to its
next template (or folds it into a single button). At a given width the
ribbon takes the shortest prefix of the steps that makes the tab fit.
zcel does the same:

```text
fit(tab, available, metrics, measure):
    steps   = tab.steps; for a tab with none, every group from the
              right that has templates left: its next template, then
              Folded
    stage   = [0; groups]                      // template index per group
    width   = sum of group_width(g, stage[g]) + gaps
    taken   = 0
    while width > available and taken < steps.len():
        step = steps[taken]; taken += 1
        changes = the pairs (g, to) of step where g is shown in this tab
                  and to > stage[g]
        if changes is empty: continue
        before = width; saved = stage
        apply changes to stage
        width = recompute
        if width > before - MIN_GAIN(step):    // 0.5 px; 12 px if it folds
            stage = saved; width = before      // a step that gains nothing
    if width > available: overflow = width - available   // scroll arrows
    return Layout { stage, width, overflow, rects }
```

Because the steps are taken from the start every time, the result for a
width does not depend on the widths before it: widening the window
undoes steps in the reverse order without any remembered state (this is
what OpenSheet's remembered "need" achieves, without the memory).
`fit` is pure and runs in microseconds for a tab of a dozen groups; it
runs when the window's width, the tab, the facts that change a label
(a combo's value) or the display mode change, and its result is cached
on the `Workbook` by those inputs.

`fold::stages` is that loop over plain widths, and `fold::fit` applies
it to a tab and lays the groups out. A step is taken as soon as the
groups do not fit: Excel takes one when they come within 5 px of the
band's edge, and of its window's width keeps 130.9 px beside the groups
(a margin at the left, the Ribbon Display Options button at the right,
and that slack; `fold::EXCEL_FRAME`). Every step of every sweep agrees
on that number, so the width at which Excel takes a step can be worked
out from the widths of its groups alone. The view gives `fit` the width
it has for the groups, less the same slack.

When everything is folded and the tab still does not fit, the groups
scroll sideways under two arrow buttons at the ends of the band, as
Excel's ribbon does in a very narrow window (`Layout::overflow` says by
how much; Excel's arrows are in "Folding, as measured"). A group that
would gain less than 12 px by folding, such as one large button, is
left open.

A folded group is a large button with the group's icon, its label and
an arrow; its KeyTip is the group's (Z L and so on). Pressing it opens a
popup under it holding the group drawn at its first template, exactly
as it would be on a wide ribbon (same records, same state, same
KeyTips). The popup closes when a command in it runs, unless the command
opened a menu or a dialog, or on a press outside it or Escape.

The measured steps for each tab are in "Folding, as measured" below.
Groups zcel leaves out are skipped by `fit` (their steps have nothing to
act on), so the tables can be copied as they are.

### Display modes and Ctrl+F1

- **Always show Ribbon** (the default): the tab strip and the band.
- **Show tabs only**: the band is hidden; Ctrl+F1 or double-clicking a
  tab switches between this and the previous mode. Clicking a tab (or
  its KeyTip) shows the band over the grid, under the tab strip, without
  moving the grid; it hides when a command runs (unless it opened a menu
  or dialog), on a press outside it or on Escape.
- **Full-screen mode** (Excel's, hides the title bar and ribbon until the
  top edge is pointed at) is left for later.

The Ribbon Display Options button at the band's bottom right opens a
menu with Show tabs only, Always show Ribbon, and Show or Hide Quick
Access Toolbar (the title bar's, F1), as Excel's has. There is no
single-line ribbon: Excel for Windows has none (`docs/design.md`,
section 3.4), and the roadmap's item dropped it. The mode is a user setting saved with the others in `settings.rs`,
and applies to every window. Collapsing the ribbon does not change the
grid's scroll position.

### KeyTips

On Windows and Linux, pressing and releasing Alt, or F10, enters KeyTip
mode; on macOS the menu bar keeps the keyboard and there are no KeyTips
(Excel for Mac has none). The state machine is `ribbon::keytips::KeyTips`,
pure, with the same shape as `menu.rs`'s `Menus`: it takes a `NavKey`
and returns an `Outcome` (`Ignored`, `Handled`, `Closed`, `Run(action)`,
`Open(control)`).

1. **Tabs level.** Badges show on File, every tab shown, the Quick Access
   Toolbar's buttons (1, 2, 3, 4) and Ribbon Display Options (Z R).
   Typing a tab's KeyTip selects it (showing the band if it is hidden)
   and goes to the commands level. Alt and a letter together go straight
   there (Alt+H is the commands level of Home), as in Excel.
2. **Commands level.** Badges show on every control of the tab that has
   a KeyTip, and on each folded group (its Z key). A KeyTip of one
   character runs at once; one of two (F P, Z L, A N) dims the badges
   that do not start with the first character and runs on the second.
   Running a button or toggle dispatches its action and leaves KeyTip
   mode. A dropdown, a split button's KeyTip (which opens its menu, as
   Excel's does), a combo box or a gallery opens its menu, which then
   takes the keys as `menu.rs` menus do. A folded group's KeyTip opens
   its popup and shows the badges of its controls. A check box toggles
   and leaves. A disabled control's badge is drawn dimmed and its key
   does nothing.
3. **Back and out.** Escape goes back a level (from a menu to the
   commands, from the commands to the tabs, from the tabs out); Alt or
   F10 again, a click anywhere, or a shortcut with Ctrl leave at once.
   Keys typed in KeyTip mode never reach the grid.

Badges are small rectangles with the KeyTip in capitals, centred under a
large control, at the left of a small one, measured from Excel in
`docs/design.md`. Their positions come from `fold::layout`. Alt with a
key that has its own binding (Alt+Enter, Alt+=, Alt+arrows, Alt+Down on
a validation list) keeps its binding: only Alt pressed and released
alone, or Alt with a tab's KeyTip letter when no binding takes it,
enters KeyTip mode. The routing reuses `watch_menu_keys` in `menu.rs`,
which already sees every key ahead of the grid's bindings: where it
offers Alt to the menu bar today, it offers it to the ribbon when there
is no in-window menu bar.

### Accessibility

Every element of the ribbon carries an `Access` (`workbook/a11y_shell.rs`), so
UI Automation and AT-SPI see a tree shaped like Excel's:

| Element | Role | Name | States and properties |
| --- | --- | --- | --- |
| The ribbon | `Pane` | "Ribbon" | |
| The tab strip | `TabList` | "Ribbon Tabs" | |
| File | `Button` | "File Tab" | `popup(Menu)` and `expanded` until F2, then no popup |
| A tab | `Tab` | its label | `selected`, `place(i, n)`, access key "Alt, H" |
| The band | `TabPanel` | the selected tab's label | |
| A group | `Group` | its label | access key of its Z KeyTip |
| A button | `Button` | its label | `disabled`, `shortcut` (from the key bindings, as menus show), description = tooltip, access key |
| A toggle | `Button` | its label | `toggled` (UI Automation shows the Toggle pattern, as for Excel's) |
| A split button | `Group` | its label | two children: `Button` (its label; `toggled` if it toggles) and `Button` "More Options" with `popup(Menu)` and `expanded` |
| A dropdown | `Button` | its label | `popup(Menu)`, `expanded` |
| A combo box | `ComboBox` | its label | `value`, `popup(ListBox)`, `expanded` |
| A check box | `CheckBox` | its label | `toggled` |
| A spin box | `SpinButton` | its label | `value` |
| A text field | `TextInput` | its label | `value` |
| A gallery | `ListBox` | its label | items are `ListBoxOption` with `selected`; More is a `Button` with `popup` |
| A launcher | `Button` | Excel's name for it ("Format Cell Font") | description says which dialog it opens |
| A folded group | `Button` | the group's label | `popup(Dialog)`, `expanded`; its popup is a `Group` |
| Ribbon Display Options | `Button` | "Ribbon Display Options" | `popup(Menu)`, `expanded` |
| A KeyTip badge | none | | the access key is on the control's node |

Rules:

- Every control's node has its KeyTip as its access key
  (`Node::set_access_key("Alt, H, 1")`, Excel's own form). `Access` gains
  an `access_key` field for it. (accesskit 0.24's Windows adapter does
  not yet pass the access key or the keyboard shortcut to UI Automation;
  the node carries both for when it does, and for AT-SPI.)
- A control zcel lacks is `disabled` with the description "Not available
  in zcel yet".
- `place(i, n)` on tabs, and on the controls of a group in order.
- Every control's press goes through `on_press`, and every popup's
  opener through `on_expand`, so a screen reader's Invoke, Toggle,
  Expand and Collapse do what a click does.
- In KeyTip mode the ribbon keeps the keyboard and the current element
  (the selected tab, or a folded group's popup) claims the focus as the
  active descendant (`current`), as the menu bar's highlighted title
  does now; `RootFocus` gains a `Ribbon` case.
- Excel puts the keyboard on the ribbon with F6 and moves along it with
  the arrows and Tab after Alt. zcel's first version offers KeyTips;
  arrow-key navigation of the ribbon is part of piece R7.

### Replacing the toolbar and the in-window menu bar

When the ribbon is drawn, `render_toolbar` and `ToggleToolbar` go, and
`wants_menu_bar()` returns false on every platform unless `ZCEL_MENU_BAR`
is set (kept for comparing during the change). `menus()` stays: it is
the source of the macOS menu bar, and its submenus are reused by the
ribbon's dropdowns and the interim File menu. The heights the window
subtracts for the bars (`menu_bar_height()`, `toolbar_height()`, used by
the grid, `names.rs` and the popups' placement) become
`ribbon_height()`, which depends on the display mode. On macOS the
window shows the ribbon under its title bar and keeps the system menu
bar; Alt there stays Option.

### Testing without a window

- `content.rs`: every tab's KeyTip is unique among the tabs; every
  control's KeyTip is unique within its tab (a two-letter KeyTip does
  not begin with a one-letter one); every `Run::Action` builds an action
  whose name is one of zcel's (`gpui::Action::name`); every icon names a
  file that `icons::Assets` serves; every control of the mapping table
  marked shown or disabled is present, in order.
- `facts.rs`: a `GridState` with the active cell in a table yields
  `Context::Table`; in a PivotTable, `PivotTable`; with a chart selected,
  `Chart` and not `Table`; bold text gives Bold toggled; a protected
  sheet relabels Protect Sheet. Plain `GridState` tests, as the rest of
  `state/` has.
- `fold.rs`: with Segoe UI's advance widths as the `Measure`, at every
  pixel of width the tab never grows as the band narrows and no group
  goes back a stage (a single group may grow at a step, as Excel's
  Workbook Views does; the tab does not); every tab fits at every width
  down to its fully folded width; every control of a tab can be reached
  at every width (on the band or in a folded group's popup); no two
  controls of a group overlap; the groups change in the measured order;
  the groups zcel holds whole are as wide as Excel's; and, as a
  regression of the measurements, every one of the 152 measured steps
  is taken within 30 px of the window width at which Excel took it. That
  test folds each tab with every group Excel has, those zcel leaves out
  or holds in part given the widths measured for them, so that zcel's
  thresholds and Excel's can be compared.
- `keytips.rs`: Alt shows tab badges; H then 1 runs ToggleBold; N, S C
  runs nothing (Screenshot is missing) and stays; Z L opens the
  Clipboard popup when folded; Escape walks back; a disabled control's
  key is ignored. Like `menu.rs`'s tests.
- `ribbon_view.rs` (headless window, `TestAppContext`, as
  `workbook/a11y_shell.rs`'s tests): the frame's `Access` records include the
  tab list, the selected tab, each group and control with role, name and
  state; selecting a table cell adds Table Design; Ctrl+F1 hides the
  band and changes `ribbon_height()`.

## Folding, as measured

Measured again on 2026-12-24 with `rows.ps1` (Excel 365 for Windows at
175%): on each of the 14 tabs zcel shows, Excel's own window was
narrowed from 2,187 px, the width of the screen, to 200 px in steps of
13.3 px (10 points), and every group's width and every control's place,
size and enabled state were recorded wherever something changed. The
tables give, per tab, the window width at which each change was first
seen (so it happened between that width and 13.3 px above it), the
group, its width before and after, and what changed. `tables.py` writes
them, and `steps.py` reduces the same sweep to `ribbon/steps.rs` (the
`steps` of each `Tab`) and `ribbon/fold/measured.rs`, which the tests
of the fold engine read. The sweep of 2026-12-14 started at 2,000 px
and stopped at 440; this one agrees with it at every width they share,
and adds what is wider and narrower. PivotChart Analyze, Shape Format,
Slicer, Timeline and Equation were measured on 2026-12-25 the same way,
down to 307 px, with Excel's window off the screen's left edge, where it
covers nothing, and SmartArt Design on 2026-12-27 on a desktop of
Excel's own (`rows.ps1 -PrivateDesktop`). Of zcel's 20 tabs only
Header & Footer was not swept: its steps were read by hand, since only
editing a header in Page Layout view brings it. zcel has no Equation tab yet; `steps.py` lists it under
`NOT_YET`, to be moved up when the tab is there:

- Wider than 2,000 px Home's Cell Styles gallery shows five and four
  columns, Data's Outline shows Show Detail and Hide Detail with their
  labels, and Picture Format's gallery grows by four more previews.
- Narrower than 440 px nothing more folds. Some groups Excel never
  folds, however narrow the window: each table names them. When the
  folded and the open groups together do not fit, the band scrolls: a
  button named "Column right" appears at its right end, 24 px wide and
  as high as the band (99.4 px), over the last 24 px of the groups (and
  "Column left" at the other end once it has scrolled). zcel's arrows
  are 24 px too (`ribbon_view.rs`, `SCROLL_ARROW_W`). Below 307 px of
  window Excel takes the whole ribbon away, tabs included; zcel keeps
  it.
- Just before it scrolls, Excel squeezes the spare padding of a group
  that has some (a collapsed PivotTable Styles goes from 84 px to 62,
  Queries & Connections from 90 to 88). zcel does not imitate that.
- Beside its groups Excel keeps 130.9 px of its window's outer width
  (`fold::EXCEL_FRAME`) while it shows the Copilot card, as it did in
  every sweep. Started with no workbook (`EXCEL.EXE /x /e`) it shows no
  such card, its band is the window less 57.7 px, and Home's Clipboard
  drops its labels at 1,571 px in place of 1,640: 62.9 px beside the
  groups, of which 14 are the unseen borders of the window. zcel keeps
  49 px of its window's seen width (`ribbon_view.rs`: two margins of 8,
  28 for Ribbon Display Options, 5.1 of slack), so it folds where that
  Excel does, later only by the width of the groups it leaves out.
- Another display scale was not to be had: Excel ignores the
  `DPIUNAWARE` compatibility layer given in its process's environment
  (its window stays at 168 dpi), and the display's own scale is the
  user's setting.
- Between the two sweeps Excel's PivotTable Analyze tab gained Auto
  Refresh in its Data group (and PivotChart's KeyTip became C 2); no
  other control of the 14 tabs changed its name, KeyTip or place.

Some groups keep spare room as padding between two steps and give it
back before the next (Queries & Connections on Data, Accessibility on
the Format tabs, the collapsed PivotTable Styles); those are not steps,
and such a group is taken at its least width down to the tab's last
step. The templates of each group are the forms seen, widest first.
How each row of the tables becomes a template:

- "N large controls become small": the group's next template puts
  those controls in `Labeled` form, stacked three to a column (or two);
  the others keep theirs.
- "N small controls drop the label": the next template turns those
  `Labeled` controls into `Icon`.
- "a box narrows, or the rows are rearranged": a combo box goes to its
  next width (Home's Font box from 120 to 100 px, the Number Format box
  from 153 to 95 px), or the controls keep their forms and Excel
  spreads them differently over its rows (the Font group goes from two
  rows to three). The rows of every template are as `rows.ps1` recorded
  them.
- "gallery narrows": the gallery shows fewer previews; "gallery becomes
  a large dropdown": `Collapsed`.
- "folds into one button": the step to `Folded`.

Rows at the same window width are one `Step`: Excel changed those
groups together, and one of them may grow while the other shrinks more
(View's Workbook Views widens by 19 px at 1,587 px, as Window narrows by
162).

The window width matters only for the regression test; `fit` works on
the width available to the groups, and the difference is constant
(130.9 px, `fold::EXCEL_FRAME`). Groups that
zcel leaves out are in the tables because Excel had them; `fit` skips
their steps, so zcel folds later than Excel at the same width, by the
width of what it leaves out.

A tab with measured steps does nothing past them: the groups Excel
never folds stay open and the band scrolls, as Excel's does (until
2026-12-24 zcel went on folding from the right, which folded Home's
Styles and Formulas' Calculation where Excel does not). Only a tab with no steps
at all, one nobody has measured, uses the fallback order: from the
rightmost group leftwards, each group's next template, one stage at a
time across the tab, then folding from the right. That is what Excel's
measured order looks like when it is not tuned per tab, and it is
OpenSheet's fallback too.

### Home (folding)

At 2,187 px: Clipboard 170, Font 244, Alignment 310, Number 169, Styles 711, Cells 144, Editing 217, Add-ins 62.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 2147 | Styles | 711 → 605 | gallery narrows (560 to 454 px) |
| 2040 | Styles | 605 → 499 | gallery narrows (454 to 349 px) |
| 1947 | Styles | 499 → 394 | gallery narrows (349 to 243 px) |
| 1840 | Styles | 394 → 197 | gallery becomes a large dropdown |
| 1640 | Clipboard | 170 → 109 | 2 small controls drop the label |
| 1573 | Editing | 217 → 159 | 2 small controls drop the label |
| 1520 | Cells | 144 → 108 | 3 large controls become small |
| 1480 | Alignment | 310 → 214 | 1 small control drops the label |
| 1387 | Styles | 197 → 183 | 3 large controls become small |
| 1373 | Number | 169 → 111 | a box narrows, or the rows are rearranged |
| 1320 | Editing | 159 → 107 | 2 large controls become small |
| 1267 | Alignment | 214 → 148 | a box narrows, or the rows are rearranged |
| 1200 | Font | 244 → 169 | a box narrows, or the rows are rearranged |
| 1120 | Editing | 107 → 55 | folds into one button |
| 1067 | Cells | 108 → 55 | folds into one button |
| 1013 | Number | 111 → 62 | folds into one button |
| 973 | Alignment | 148 → 74 | folds into one button |
| 893 | Font | 169 → 55 | folds into one button |
| 773 | Clipboard | 109 → 70 | folds into one button |

Never folded: Styles, Add-ins.

### Insert (folding)

At 2,187 px: Tables 247, Illustrations 267, Controls 73, Charts 330, Sparklines 148, Filters 109, Links 57, Comments 73, Text 262, Symbols 113.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1800 | Text | 262 → 246 | 3 large controls become small |
| 1787 | Illustrations | 267 → 219 | 3 large controls become small |
| 1787 | Symbols | 113 → 121 | 2 large controls become small |
| 1747 | Text | 246 → 162 | 2 small controls drop the label |
| 1667 | Text | 162 → 55 | folds into one button |
| 1560 | Symbols | 121 → 62 | folds into one button |
| 1493 | Illustrations | 219 → 80 | folds into one button |
| 1360 | Filters | 109 → 94 | 2 large controls become small |
| 1347 | Sparklines | 148 → 98 | 3 large controls become small |
| 1293 | Filters | 94 → 55 | folds into one button |
| 1253 | Sparklines | 98 → 72 | folds into one button |
| 1227 | Tables | 247 → 55 | folds into one button |

Never folded: Controls, Charts, Links, Comments.

### Page Layout (folding)

At 2,187 px: Themes 145, Page Setup 372, Scale to Fit 159, Sheet Options 129, Arrange 327.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1253 | Arrange | 327 → 235 | 6 large controls become small |
| 1160 | Arrange | 235 → 195 | 3 small controls drop the label |
| 1120 | Arrange | 195 → 61 | folds into one button |
| 987 | Themes | 145 → 104 | 3 small controls drop the label |
| 947 | Page Setup | 372 → 269 | 6 large controls become small |
| 853 | Sheet Options | 129 → 72 | folds into one button |
| 787 | Themes | 104 → 60 | folds into one button |
| 747 | Scale to Fit | 159 → 61 | folds into one button |

Never folded: Page Setup.

### Formulas (folding)

At 2,187 px: Function Library 558, Python (Preview) 158, Defined Names 218, Formula Auditing 354, Calculation 197.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1613 | Calculation | 197 → 107 | 2 small controls drop the label |
| 1520 | Function Library | 558 → 539 | 8 large controls become small |
| 1507 | Formula Auditing | 354 → 269 | 2 small controls drop the label |
| 1413 | Defined Names | 218 → 67 | folds into one button |
| 1267 | Python (Preview) | 158 → 78 | folds into one button |
| 1187 | Formula Auditing | 269 → 75 | folds into one button |
| 987 | Function Library | 539 → 66 | folds into one button |

Never folded: Calculation.

### Data (folding)

At 2,187 px: Get & Transform Data 410, Queries & Connections 219, Data Types 277, Sort & Filter 226, Data Tools 413, Forecast 126, Outline 259.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 2053 | Outline | 259 → 189 | 2 small controls drop the label |
| 1987 | Get & Transform Data | 410 → 334 | 6 large controls become small |
| 1907 | Data Tools | 413 → 317 | 6 large controls become small |
| 1813 | Data Types | 277 → 201 | gallery narrows (261 to 185 px) |
| 1733 | Outline | 189 → 147 | 3 large controls become small |
| 1693 | Data Tools | 317 → 161 | 5 small controls drop the label |
| 1533 | Outline | 147 → 58 | folds into one button |
| 1453 | Get & Transform Data | 334 → 127 | 6 small controls drop the label |
| 1240 | Queries & Connections | 219 → 117 | 3 small controls drop the label |
| 1107 | Sort & Filter | 226 → 166 | 3 small controls drop the label |
| 1053 | Data Tools | 161 → 57 | folds into one button |
| 947 | Forecast | 126 → 63 | folds into one button |
| 880 | Sort & Filter | 166 → 56 | folds into one button |
| 773 | Data Types | 201 → 62 | gallery becomes a large dropdown |

Never folded: Get & Transform Data, Queries & Connections, Data Types.

The Analyze group is not in this table, for Excel shows it only when the
Analysis ToolPak add-in is on, which it was not when the tab was measured.
zcel has the tools built in and no add-ins to turn on, so it shows the
group always, at the end of the tab and never folded: it holds one button.
Its KeyTip is zcel's own; Excel gives an add-in's button the next free
number.

### Review (folding)

At 2,187 px: Proofing 184, Performance 88, Accessibility 97, Language 68, Changes 67, Comments 298, Notes 57, Protect 239, Ink 57.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1280 | Comments | 298 → 251 | 3 large controls become small |
| 1227 | Proofing | 184 → 153 | 3 large controls become small |
| 1200 | Comments | 251 → 143 | 3 small controls drop the label |
| 1093 | Protect | 239 → 57 | folds into one button |
| 907 | Comments | 143 → 76 | folds into one button |
| 840 | Proofing | 153 → 64 | folds into one button |

Never folded: Performance, Accessibility, Language, Changes, Notes, Ink.

### View (folding)

At 2,187 px: Sheet View 267, Workbook Views 216, Show 282, Zoom 155, Window 481, Macros 60.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1587 | Workbook Views | 216 → 235 | 2 large controls become small |
| 1587 | Window | 481 → 319 | 3 large controls become small |
| 1440 | Window | 319 → 273 | 3 small controls drop the label |
| 1400 | Sheet View | 267 → 124 | 4 small controls drop the label |
| 1253 | Show | 282 → 55 | folds into one button |
| 1027 | Workbook Views | 235 → 153 | 2 small controls drop the label |
| 947 | Sheet View | 124 → 55 | folds into one button |
| 880 | Workbook Views | 153 → 73 | folds into one button |
| 800 | Window | 273 → 62 | folds into one button |
| 587 | Zoom | 155 → 55 | folds into one button |

Never folded: Macros.

### Table Design (folding)

At 2,187 px: Properties 114, Tools 234, External Table Data 226, Table Style Options 320, Table Styles 527.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1547 | Table Styles | 527 → 459 | gallery narrows (511 to 443 px) |
| 1480 | Table Styles | 459 → 390 | gallery narrows (443 to 374 px) |
| 1413 | Table Styles | 390 → 322 | gallery narrows (374 to 306 px) |
| 1347 | Table Styles | 322 → 253 | gallery narrows (306 to 237 px) |
| 1267 | External Table Data | 226 → 131 | 3 small controls drop the label |
| 1173 | Table Styles | 253 → 62 | gallery becomes a large dropdown |
| 987 | Table Style Options | 320 → 74 | folds into one button |
| 747 | Properties | 114 → 72 | folds into one button |
| 693 | Tools | 234 → 55 | folds into one button |
| 520 | External Table Data | 131 → 92 | folds into one button |

Never folded: Table Styles.

### PivotTable Analyze (folding)

At 2,187 px: PivotTable 115, Active Field 271, Group 134, Filter 181, Data 183, Actions 161, Calculations 211, Tools 162, Show 155.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1693 | Active Field | 271 → 190 | 2 small controls drop the label |
| 1613 | Calculations | 211 → 167 | 3 large controls become small |
| 1573 | Actions | 161 → 137 | 3 large controls become small |
| 1547 | Show | 155 → 121 | 3 large controls become small |
| 1520 | Filter | 181 → 145 | 3 large controls become small |
| 1480 | PivotTable | 115 → 73 | folds into one button |
| 1440 | Actions | 137 → 58 | folds into one button |
| 1360 | Show | 121 → 55 | folds into one button |
| 1293 | Group | 134 → 55 | folds into one button |
| 1213 | Calculations | 167 → 83 | folds into one button |
| 1133 | Active Field | 190 → 55 | folds into one button |
| 987 | Tools | 162 → 55 | folds into one button |
| 880 | Filter | 145 → 55 | folds into one button |
| 800 | Data | 183 → 55 | folds into one button |

### PivotChart Analyze (folding)

At 2,187 px: PivotChart 98, Active Field 314, Filter 181, Data 137, Actions 100, Calculations 211, Show/Hide 116.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1280 | Active Field | 314 → 233 | 2 small controls drop the label |
| 1200 | Calculations | 211 → 167 | 3 large controls become small |
| 1160 | PivotChart | 98 → 74 | folds into one button |
| 1160 | Filter | 181 → 145 | 3 large controls become small |
| 1160 | Actions | 100 → 111 | 2 large controls become small |
| 1160 | Show/Hide | 116 → 142 | 2 large controls become small |
| 1133 | Actions | 111 → 58 | folds into one button |
| 1080 | Show/Hide | 142 → 55 | folds into one button |
| 987 | Calculations | 167 → 83 | folds into one button |
| 907 | Active Field | 233 → 55 | folds into one button |
| 733 | Filter | 145 → 55 | folds into one button |
| 640 | Data | 137 → 55 | folds into one button |

### PivotTable Design (folding)

At 2,187 px: Layout 229, PivotTable Style Options 246, PivotTable Styles 527.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1133 | PivotTable Styles | 527 → 459 | gallery narrows (511 to 443 px) |
| 1053 | PivotTable Styles | 459 → 390 | gallery narrows (443 to 374 px) |
| 987 | PivotTable Styles | 390 → 322 | gallery narrows (374 to 306 px) |
| 920 | PivotTable Style Options | 246 → 101 | folds into one button |
| 773 | Layout | 229 → 55 | folds into one button |
| 600 | PivotTable Styles | 322 → 84 | gallery becomes a large dropdown |

Never folded: PivotTable Styles.

### Chart Design (folding)

At 2,187 px: Chart Layouts 129, Chart Styles 803, Data 129, Type 78, Location 57.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1320 | Chart Styles | 803 → 715 | gallery narrows (735 to 647 px) |
| 1227 | Chart Styles | 715 → 627 | gallery narrows (647 to 559 px) |
| 1147 | Chart Styles | 627 → 539 | gallery narrows (559 to 471 px) |
| 1053 | Chart Styles | 539 → 451 | gallery narrows (471 to 383 px) |
| 973 | Chart Styles | 451 → 363 | gallery narrows (383 to 295 px) |
| 880 | Chart Styles | 363 → 275 | gallery narrows (295 to 207 px) |
| 787 | Chart Styles | 275 → 114 | gallery becomes a large dropdown |
| 627 | Chart Styles | 114 → 60 | folds into one button |
| 573 | Chart Layouts | 129 → 71 | folds into one button |
| 520 | Data | 129 → 55 | folds into one button |

Never folded: Type, Location.

### Chart Format (folding)

At 2,187 px: Current Selection 158, Insert Shapes 170, Shape Styles 559, WordArt Styles 323, Accessibility 63, Arrange 327, Size 153.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1867 | Arrange | 327 → 235 | 6 large controls become small |
| 1787 | Size | 153 → 112 | a box narrows, or the rows are rearranged |
| 1733 | WordArt Styles | 323 → 267 | gallery narrows (199 to 199 px) |
| 1680 | Shape Styles | 559 → 335 | gallery narrows (423 to 199 px) |
| 1453 | Arrange | 235 → 195 | 3 small controls drop the label |
| 1413 | WordArt Styles | 267 → 114 | gallery becomes a large dropdown |
| 1267 | Shape Styles | 335 → 267 | gallery narrows (199 to 199 px) |
| 1200 | Arrange | 195 → 61 | folds into one button |
| 1067 | WordArt Styles | 114 → 63 | folds into one button |
| 1013 | Current Selection | 158 → 78 | folds into one button |
| 933 | Shape Styles | 267 → 60 | folds into one button |
| 733 | Size | 112 → 55 | folds into one button |
| 667 | Insert Shapes | 170 → 68 | folds into one button |

Never folded: Accessibility.

### Picture Format (folding)

At 2,187 px: Adjust 521, Picture Styles 954, Accessibility 58, Arrange 327, Size 196.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 2173 | Picture Styles | 954 → 898 | gallery narrows (815 to 759 px) |
| 2120 | Picture Styles | 898 → 842 | gallery narrows (759 to 703 px) |
| 2067 | Picture Styles | 842 → 786 | gallery narrows (703 to 647 px) |
| 2013 | Picture Styles | 786 → 730 | gallery narrows (647 to 591 px) |
| 1960 | Picture Styles | 730 → 674 | gallery narrows (591 to 535 px) |
| 1893 | Picture Styles | 674 → 618 | gallery narrows (535 to 479 px) |
| 1840 | Picture Styles | 618 → 562 | gallery narrows (479 to 423 px) |
| 1787 | Arrange | 327 → 235 | 6 large controls become small |
| 1693 | Adjust | 521 → 470 | 3 large controls become small |
| 1640 | Size | 196 → 155 | a box narrows, or the rows are rearranged |
| 1600 | Arrange | 235 → 195 | 3 small controls drop the label |
| 1560 | Adjust | 470 → 389 | 2 small controls drop the label |
| 1480 | Picture Styles | 562 → 506 | gallery narrows (423 to 367 px) |
| 1427 | Picture Styles | 506 → 450 | gallery narrows (367 to 311 px) |
| 1373 | Picture Styles | 450 → 394 | gallery narrows (311 to 255 px) |
| 1320 | Picture Styles | 394 → 338 | gallery narrows (255 to 199 px) |
| 1253 | Picture Styles | 338 → 114 | gallery becomes a large dropdown |
| 1040 | Arrange | 195 → 61 | folds into one button |
| 907 | Size | 155 → 55 | folds into one button |
| 800 | Adjust | 389 → 55 | folds into one button |
| 467 | Picture Styles | 114 → 60 | folds into one button |

Never folded: Accessibility.

### Shape Format (folding)

At 2,187 px: Insert Shapes 294, Shape Styles 559, WordArt Styles 323, Accessibility 63, Arrange 327, Size 153.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1840 | Arrange | 327 → 235 | 6 large controls become small |
| 1747 | Size | 153 → 112 | a box narrows, or the rows are rearranged |
| 1707 | Shape Styles | 559 → 335 | gallery narrows (423 to 199 px) |
| 1480 | WordArt Styles | 323 → 267 | gallery narrows (199 to 199 px) |
| 1427 | Insert Shapes | 294 → 233 | 2 small controls drop the label |
| 1360 | Arrange | 235 → 195 | 3 small controls drop the label |
| 1320 | WordArt Styles | 267 → 114 | gallery becomes a large dropdown |
| 1173 | Size | 112 → 55 | folds into one button |
| 1120 | Insert Shapes | 233 → 101 | a box narrows, or the rows are rearranged |
| 987 | Shape Styles | 335 → 267 | gallery narrows (199 to 199 px) |
| 907 | Arrange | 195 → 61 | folds into one button |
| 773 | WordArt Styles | 114 → 63 | folds into one button |
| 733 | Insert Shapes | 101 → 68 | folds into one button |
| 693 | Shape Styles | 267 → 60 | folds into one button |

Never folded: Accessibility.

### SmartArt Design (folding)

At 2,187 px: Create Graphic 335, Layouts 407, SmartArt Styles 819, Reset 121.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1813 | SmartArt Styles | 819 → 747 | gallery narrows (751 to 679 px) |
| 1733 | SmartArt Styles | 747 → 675 | gallery narrows (679 to 607 px) |
| 1667 | SmartArt Styles | 675 → 603 | gallery narrows (607 to 535 px) |
| 1587 | SmartArt Styles | 603 → 531 | gallery narrows (535 to 463 px) |
| 1520 | SmartArt Styles | 531 → 459 | gallery narrows (463 to 391 px) |
| 1453 | Layouts | 407 → 263 | gallery narrows (391 to 247 px) |
| 1307 | SmartArt Styles | 459 → 315 | gallery narrows (391 to 247 px) |
| 1160 | Create Graphic | 335 → 274 | 3 small controls drop the label |
| 1093 | Layouts | 263 → 68 | gallery becomes a large dropdown |
| 907 | SmartArt Styles | 315 → 114 | gallery becomes a large dropdown |
| 707 | SmartArt Styles | 114 → 66 | folds into one button |
| 653 | Create Graphic | 274 → 71 | folds into one button |

Never folded: Layouts, Reset.

### Slicer (folding)

At 2,187 px: Slicer 207, Slicer Styles 436, Arrange 327, Buttons 153, Size 153.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1400 | Arrange | 327 → 195 | 6 large controls become small |
| 1267 | Slicer Styles | 436 → 387 | gallery narrows (420 to 371 px) |
| 1227 | Slicer Styles | 387 → 339 | gallery narrows (371 to 323 px) |
| 1173 | Slicer Styles | 339 → 290 | gallery narrows (323 to 274 px) |
| 1120 | Slicer Styles | 290 → 242 | gallery narrows (274 to 226 px) |
| 1080 | Slicer Styles | 242 → 193 | gallery narrows (226 to 177 px) |
| 1027 | Slicer Styles | 193 → 62 | gallery becomes a large dropdown |
| 893 | Arrange | 195 → 61 | folds into one button |
| 760 | Buttons | 153 → 59 | folds into one button |
| 667 | Slicer | 207 → 55 | folds into one button |
| 520 | Size | 153 → 55 | folds into one button |

Never folded: Slicer Styles.

### Timeline (folding)

At 2,187 px: Timeline 191, Timeline Styles 545, Arrange 327, Size 153, Show 203.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1547 | Arrange | 327 → 195 | 6 large controls become small |
| 1413 | Timeline Styles | 545 → 462 | gallery narrows (529 to 446 px) |
| 1333 | Timeline Styles | 462 → 379 | gallery narrows (446 to 363 px) |
| 1253 | Timeline Styles | 379 → 296 | gallery narrows (363 to 280 px) |
| 1160 | Timeline Styles | 296 → 76 | gallery becomes a large dropdown |
| 933 | Arrange | 195 → 61 | folds into one button |
| 800 | Timeline | 191 → 63 | folds into one button |
| 667 | Size | 153 → 55 | folds into one button |
| 573 | Show | 203 → 55 | folds into one button |

Never folded: Timeline Styles.

### Sparkline (folding)

At 2,187 px: Sparkline 58, Type 148, Show 203, Style 439, Group 143.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1120 | Style | 439 → 394 | gallery narrows (299 to 254 px) |
| 1067 | Style | 394 → 350 | gallery narrows (254 to 210 px) |
| 1027 | Style | 350 → 277 | gallery narrows (210 to 210 px) |
| 960 | Style | 277 → 233 | gallery narrows (210 to 165 px) |
| 907 | Style | 233 → 188 | gallery narrows (165 to 121 px) |
| 867 | Style | 188 → 143 | gallery narrows (121 to 76 px) |
| 827 | Type | 148 → 98 | 3 large controls become small |
| 773 | Group | 143 → 55 | folds into one button |
| 680 | Show | 203 → 55 | folds into one button |
| 533 | Style | 143 → 55 | folds into one button |
| 440 | Type | 98 → 55 | folds into one button |

Never folded: Sparkline.

### Equation (folding)

At 2,187 px: Tools 116, Conversions 212, Symbols 642, Structures 559.

| Window | Group | Width | What changes |
| --- | --- | --- | --- |
| 1653 | Symbols | 642 → 612 | gallery narrows (626 to 596 px) |
| 1627 | Symbols | 612 → 582 | gallery narrows (596 to 566 px) |
| 1600 | Symbols | 582 → 553 | gallery narrows (566 to 537 px) |
| 1560 | Symbols | 553 → 523 | gallery narrows (537 to 507 px) |
| 1533 | Symbols | 523 → 493 | gallery narrows (507 to 477 px) |
| 1507 | Symbols | 493 → 463 | gallery narrows (477 to 447 px) |
| 1480 | Symbols | 463 → 434 | gallery narrows (447 to 418 px) |
| 1440 | Symbols | 434 → 404 | gallery narrows (418 to 388 px) |
| 1413 | Symbols | 404 → 374 | gallery narrows (388 to 358 px) |
| 1387 | Symbols | 374 → 345 | gallery narrows (358 to 329 px) |
| 1360 | Structures | 559 → 476 | 6 large controls become small |
| 1267 | Symbols | 345 → 315 | gallery narrows (329 to 299 px) |
| 1240 | Symbols | 315 → 285 | gallery narrows (299 to 269 px) |
| 1213 | Symbols | 285 → 255 | gallery narrows (269 to 239 px) |
| 1187 | Symbols | 255 → 226 | gallery narrows (239 to 210 px) |
| 1160 | Conversions | 212 → 140 | 3 small controls drop the label |
| 1080 | Structures | 476 → 445 | 3 large controls become small |
| 1053 | Structures | 445 → 71 | folds into one button |
| 680 | Conversions | 140 → 83 | folds into one button |
| 627 | Tools | 116 → 55 | folds into one button |

Never folded: Symbols.

## Icons

### Source and licence

Icons come from Fluent UI System Icons,
`github.com/microsoft/fluentui-system-icons`, read at commit
`e4d15eae757a9b04c9b22186c0b1806f7a7134cc` (2026-12-10), under the MIT
licence (`Copyright (c) 2020 Microsoft Corporation`). It has 3,094 icon
bases, most in 16, 20, 24, 28, 32 and 48 px, each regular and filled.
The files are plain SVG, one or more filled paths on a square view box,
coloured `#212121`, about 1 KB each. Excel's own icons are not used, nor
any icon taken from Excel's files or screenshots.

The licence is recorded three ways:

- `assets/icons/fluent/LICENSE`: Fluent's `LICENSE` file, unchanged.
- `assets/icons/fluent/SOURCE`: one paragraph naming the repository, the
  commit, the date, and the rule that the files are copied unchanged
  from its `assets/<Name>/SVG/` folders.
- A "Third-party assets" section in `README.md`: "Icons from Fluent UI
  System Icons, Copyright (c) 2020 Microsoft Corporation, MIT licence;
  see `assets/icons/fluent/LICENSE`." The About box (F2) shows the same
  line when it comes.

MIT is already allowed by `deny.toml`; `cargo deny` does not see asset
files, which is why the README section exists. The files keep their
upstream names (`ic_fluent_text_bold_16_regular.svg`) so that updating them is a
copy from a newer commit. zcel's own icons live in `assets/icons/zcel/`,
under zcel's licence, named the same way (`zcel_fx_16_regular.svg`).

### Into the binary

`crates/zcel/src/icons.rs` holds a table built at compile time:

```rust
pub struct Assets;

static FILES: &[(&str, &[u8])] = &[
    ("icons/fluent/ic_fluent_text_bold_16_regular.svg",
     include_bytes!("../../../assets/icons/fluent/ic_fluent_text_bold_16_regular.svg")),
    // ... one line per file, sorted
];

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES.binary_search_by_key(&path, |(p, _)| p).ok()
            .map(|i| Cow::Borrowed(FILES[i].1)))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(FILES.iter().filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| (*p).into()).collect())
    }
}
```

`main.rs` registers it with `gpui_platform::application().with_assets(Assets)`.
The table is written by hand (or by a `just icons` recipe that lists
`assets/icons/`), not by a build script, so the build stays as it is; a
test checks that every file in `assets/icons/` is in the table and every
icon the ribbon names is served. No new dependency. The icons the
mapping table names, with the accent files and those the table of group
icons below names, come to 241 files in `assets/icons/fluent/`, 245 KB
as SVG text, added to the binary as they are. `tools/icons/fetch.sh` fetches them by name at
the pinned commit, and `tools/icons/table.sh` (`just icons`) rewrites
the table.

`icons::file(set, name, size, filled)` gives the path to draw an icon
from: the file of that size, else of the nearest size there is, in the
variant asked for where that size has it. `svg().path(...)` draws
nothing in a headless test: GPUI's test application has no asset
source, so a test that wants an icon's pixels renders the file with
`gpui::SvgRenderer` over `icons::Assets`, as `icons.rs`'s own test
does.

All 232 files fetched for this design (228 of them and four spares) were
parsed and drawn at 16 and 32 px with `usvg` and `resvg` 0.46, the
versions GPUI uses, and every one parsed and drew pixels. GPUI's SVG
element (`svg().path("icons/fluent/ic_fluent_text_bold_16_regular.svg")`) loads
through the asset source, renders the file as an alpha mask at the
element's size and the window's scale, and caches it per size.

### Colour

GPUI paints an SVG as a mask filled with the element's text colour
(`Window::paint_svg` takes the alpha of the rendered file and draws it in
`style.text.color`), so the `#212121` in the files is ignored and an icon
takes `.text_color(...)` from the theme: the control's foreground token,
its disabled token when disabled, and the accent token where
`docs/design.md` says so (a toggled control). Light and dark themes need
no second set of files. A file that relies on two colours does not
survive this; Fluent's do not, and zcel's own must be single-colour too.

Font Color, Fill Color, Shape Fill, Shape Outline, Text Fill, Sparkline
Color and Marker Color show a bar of the colour they apply. Fluent draws
those icons as a base (`text_color_16_regular`) and a separate accent
file holding only the bar (`text_color_accent_16_filled`,
`color_fill_accent_16_regular`, `color_line_accent_16_regular`). zcel
draws the base in the foreground colour and the accent, stacked on it,
in the colour the button applies now (the last one chosen).

### Sizes and variants

A large control draws a 32 px icon; a small control draws 16 px. Where Fluent has no
file at the size, the nearest larger one is drawn at the size (`24→32`
in the mapping table means the 24 px file drawn in a 32 px box; `20→16`,
the 20 px file in a 16 px box). The regular variant is the default; a
toggle draws its filled variant while it is on (Bold while the cell is
bold), as Fluent's guidance and Windows 11's ribbon-like toolbars do.
Fluent's 20 px files are drawn at 20 where `docs/design.md` gives a
control a 20 px icon (the tab strip's buttons, the title bar's Quick
Access Toolbar).

The icon of every control, with its sizes, is in the mapping table. The
icon of each group, drawn when it is folded into one button, is:

| Tab | Group | Icon |
| --- | --- | --- |
| Home | Clipboard, Font, Alignment, Number, Styles, Cells, Editing | `clipboard_paste` 32, `text_font` 24→32, `text_align_left` 24→32, `number_symbol` 32, `paint_brush` 32, `table_cell_add` 24→32 (ours if it reads badly), `search` 32 |
| Insert | Tables, Illustrations, Charts, Sparklines, Links, Comments, Text | `table` 32, `image` 32, `data_bar_vertical` 32, `data_line` 32, `link` 32, `comment_add` 32, `textbox` 32 |
| Page Layout | Page Setup, Scale to Fit, Sheet Options, Arrange | `document_margins` 24→32, `page_fit` 24→32, `grid` 28→32, `layer` 24→32 |
| Formulas | Function Library, Defined Names, Formula Auditing, Calculation | `math_formula` 32, `tag_multiple` 24→32, `math_formula` 32, `calculator` 24→32 |
| Data | Queries & Connections, Sort & Filter, Data Tools, Outline, Analyze | `arrow_sync` 24→32, `arrow_sort` 28→32, `table_settings` 28→32, `group` 24→32, `data_histogram` 32 |
| Review | Proofing, Comments, Notes, Protect | `data_bar_vertical` 32, `comment_multiple` 32, `note` 28→32, `lock_closed` 32 |
| View | Workbook Views, Show, Zoom, Window | `table` 32, `eye` 32, `zoom_in` 32, `window_multiple` 24→32 |
| Table Design | Properties, Tools, Table Style Options, Table Styles | `table_edit` 28→32, `table_settings` 28→32, `checkbox_checked` 24→32, `paint_brush` 32 |
| PivotTable Analyze | PivotTable, Active Field, Group, Filter, Data, Actions, Calculations, Tools, Show | `pivot_table` 32, `table_settings` 28→32, `group` 24→32, `filter` 32, `arrow_sync` 24→32, `arrow_move` 24→32, `calculator` 24→32, `data_bar_vertical` 32, `eye` 32 |
| PivotTable Design | Layout, PivotTable Style Options, PivotTable Styles | `table_simple` 32, `checkbox_checked` 24→32, `paint_brush` 32 |
| Chart Design | Chart Layouts, Chart Styles, Data, Type, Location | `data_bar_vertical` 32, `color` 32, `table` 32, `data_pie` 32, `arrow_move` 24→32 |
| Chart Format, Picture Format | Arrange | `layer` 24→32 |
| SmartArt Design | Create Graphic, Layouts, SmartArt Styles, Reset | `shapes` 32, `smartart` (ours) 32, `paint_brush` 32, `arrow_reset` 32 |
| Sparkline | Sparkline, Type, Show, Style, Group | `data_line` 32, `data_bar_vertical` 32, `eye` 32, `paint_brush` 32, `group` 24→32 |

A group that folds and is not listed (Excel's Python, Data Types and so
on) is left out by zcel.

### Controls Fluent has no icon for

Of the 350 controls in the mapping table, Fluent supplies the icon of
172, the 14 dialog launchers share one icon of zcel's, and 73 draw none
(combo boxes, spin boxes, text fields, check boxes and galleries, which
Excel draws without one, and the controls left out of scope). The other
91 are listed below, each with what to do, one of:

- **compose** (55): two Fluent icons in one file, the second scaled to
  the lower-right quarter over a cut-out of the first, the way Fluent
  itself builds `table_add` from `table` and `add`. Done by hand once,
  in Inkscape or as path data, saved in `assets/icons/zcel/` under a
  name of zcel's (`zcel_pivot_table_32_regular.svg`). Both inputs are MIT, so
  the result carries Fluent's notice beside zcel's: the `SOURCE` file of
  `assets/icons/zcel/` lists the composed ones and what each is made of.
- **draw our own** (29): a new single-colour icon on Fluent's grid (2 px
  strokes at 32, 1 px at 16, round joins, 1 px inset), in
  `assets/icons/zcel/`. These are spreadsheet ideas Fluent has nothing
  near: sparklines, Slicer, trace arrows, Outline's group and subtotal,
  What-If, Text to Columns, the PivotTable layout buttons, Quick
  Layout. They must not copy Excel's drawings: draw from the idea, not
  from a picture of Excel's button.
- **text** (6): a glyph drawn as an SVG path from zcel's own lettering
  (`fx` for Insert Function and Show Formulas, `100` for 100%), or no
  icon where Excel's control has none worth drawing (Recent Sources,
  Properties, Show Details). Excel shows these as
  text-only in a small row too.

The launcher at the corner of a group is zcel's own 16 px icon (a corner
and an arrow out of it), drawn once.

None of these are needed before the control they belong to does
something: a control drawn disabled can show its label alone until its
icon exists. Piece R1 brings the Fluent files and the icons of the
controls zcel can run; each later piece that makes a control work brings
its icon.

| Tab | Group | Control | What to do |
| --- | --- | --- | --- |
| Home | Styles | Conditional Formatting | compose: table + data_bar_horizontal |
| Insert | Tables | PivotTable | compose: table + arrow_rotate_clockwise |
| Insert | Illustrations | SmartArt... | draw our own |
| Insert | Charts | Recommended Charts | compose: data_bar_vertical + lightbulb |
| Insert | Charts | Insert Combo Chart | compose: data_bar_vertical + data_line |
| Insert | Sparklines | Line | draw our own |
| Insert | Sparklines | Column | draw our own |
| Insert | Sparklines | Win/Loss | draw our own |
| Insert | Filters | Slicer... | drawn: `zcel_slicer` |
| Insert | Filters | Timeline | compose: calendar + filter |
| Insert | Text | Object... | compose: document + add |
| Page Layout | Themes | Themes | compose: color + text_font |
| Page Layout | Page Setup | Print Area | compose: print + select_object |
| Page Layout | Page Setup | Print Titles | compose: print + table_freeze_row |
| Formulas | Function Library | Insert Function... | text: fx, drawn as our own SVG |
| Formulas | Function Library | Recently Used | compose: book + clock |
| Formulas | Function Library | Logical | compose: book + question |
| Formulas | Function Library | Text | compose: book + text_font |
| Formulas | Defined Names | Use in Formula | compose: tag + math_formula |
| Formulas | Defined Names | Create from Selection... | compose: tag + table |
| Formulas | Formula Auditing | Trace Precedents | draw our own |
| Formulas | Formula Auditing | Trace Dependents | draw our own |
| Formulas | Formula Auditing | Remove Arrows | draw our own |
| Formulas | Formula Auditing | Show Formulas | text: fx, our own SVG (shared with Insert Function) |
| Formulas | Formula Auditing | Error Checking... | compose: math_formula + warning |
| Formulas | Formula Auditing | Evaluate Formula | compose: math_formula + search |
| Formulas | Formula Auditing | Watch Window | compose: window + eye |
| Formulas | Calculation | Calculate Sheet | compose: calculator + document |
| Data | Get & Transform Data | Get Data | compose: database + arrow_download |
| Data | Get & Transform Data | Recent Sources | text only |
| Data | Queries & Connections | Properties | text only |
| Data | Sort & Filter | Advanced... | compose: filter + settings |
| Data | Data Tools | Text to Columns... | draw our own |
| Data | Data Tools | Remove Duplicates | compose: table + dismiss |
| Data | Data Tools | Data Validation... | compose: table + checkmark |
| Data | Data Tools | Consolidate... | compose: table_multiple + arrow_join |
| Data | Forecast | What-If Analysis | draw our own |
| Data | Outline | Group... | draw our own |
| Data | Outline | Ungroup... | draw our own |
| Data | Outline | Subtotal | draw our own |
| Review | Performance | Check Performance | compose: table + top_speed |
| Review | Protect | Protect Sheet... | compose: document + lock_closed |
| Review | Protect | Protect Workbook... | compose: book + lock_closed |
| Review | Protect | Allow Edit Ranges | compose: table + lock_open |
| View | Workbook Views | Normal | compose: table (toggled while no other view) |
| View | Workbook Views | Custom Views... | compose: table + eye |
| View | Show | Focus Cell | compose: table + target |
| View | Zoom | 100% | text: 100, our own SVG |
| View | Window | Arrange All | compose: window_multiple |
| View | Window | View Side by Side | compose: window_multiple + split_vertical |
| View | Window | Synchronous Scrolling | draw our own |
| View | Window | Reset Window Position | draw our own |
| View | Macros | Macros | compose: document + play |
| Table Design | Tools | Summarize with PivotTable | compose: table + arrow_rotate_clockwise (PivotTable's) |
| Table Design | Tools | Remove Duplicates | compose: table + dismiss (Data's) |
| Table Design | Tools | Insert Slicer... | drawn: `zcel_slicer` (Insert's Slicer) |
| Table Design | External Table Data | Properties | text only |
| PivotTable Analyze | Active Field | Field Settings | compose: table + settings |
| PivotTable Analyze | Active Field | Show Details | text only |
| PivotTable Analyze | Filter | Insert Slicer... | drawn: `zcel_slicer` (Insert's Slicer) |
| PivotTable Analyze | Filter | Insert Timeline... | compose: calendar + filter (Insert's Timeline) |
| PivotTable Analyze | Filter | Filter Connections... | `table_settings` (Report Connections') |
| PivotTable Analyze | Data | Change Data Source... | compose: database + arrow_swap |
| PivotTable Analyze | Calculations | Relationships | draw our own |
| PivotTable Analyze | Show | +/- Buttons | compose: add_square + subtract_square |
| PivotTable Analyze | Show | Field Headers | draw our own |
| PivotTable Design | Layout | Subtotals | draw our own |
| PivotTable Design | Layout | Grand Totals | draw our own |
| PivotTable Design | Layout | Report Layout | draw our own |
| PivotTable Design | Layout | Blank Rows | draw our own |
| Chart Design | Chart Layouts | Add Chart Element | compose: data_bar_vertical + add |
| Chart Design | Chart Layouts | Quick Layout | draw our own |
| Chart Design | Data | Select Data... | compose: table + select_object |
| Chart Design | Type | Change Chart Type... | compose: data_bar_vertical + arrow_swap |
| Chart Format | Current Selection | Format Selection | compose: select_object + paint_brush |
| Chart Format | Shape Styles | Shape Effects | compose: shapes + sparkle |
| Chart Format | WordArt Styles | Text Outline | draw our own |
| Picture Format | Adjust | Place in Cell | compose: image + table_cell_center |
| Picture Format | Adjust | Corrections | compose: image + brightness_high |
| Picture Format | Adjust | Transparency | compose: image + circle_half_fill |
| Picture Format | Picture Styles | Picture Layout | draw our own |
| Sparkline | Sparkline | Edit Data | compose: data_line + edit |
| Sparkline | Type | Win/Loss | draw our own |
| Sparkline | Group | Axis | draw our own |

#### Stand-ins until those are made (2026-12-14)

A control with no icon showed the first two letters of its name in a
small row ("Vi", "Sy", "Re"). Twenty-five of them now show one Fluent
icon each, near the idea, fetched at the same pinned commit with
`tools/icons/fetch.sh`; the table above still says what each should
become. None is drawn from Excel's.

| Control | Fluent icon now |
| --- | --- |
| View: View Side by Side | `layout_column_two` |
| View: Synchronous Scrolling | `arrow_sync` |
| View: Reset Window Position | `arrow_reset` |
| View: Arrange All | `window_multiple` |
| Data: Advanced | `filter_add` |
| Data: Consolidate | `table_cells_merge` |
| Data and Table Design: Properties | `document_settings` |
| Data and Table Design: Remove Duplicates | `table_dismiss` |
| Data: Text to Columns | `split_vertical` |
| Formulas: Error Checking | `error_circle` |
| Formulas: Evaluate Formula | `math_formula` |
| Formulas: Watch Window | `glasses` |
| Insert: Insert Combo Chart | `chart_multiple` |
| Insert: Object | `document_add` |
| Insert and PivotTable Analyze: PivotChart | `data_histogram` |
| Insert: Recommended Charts | `data_trending` |
| Insert and PivotTable Analyze: Recommended PivotTables | `table_lightning` |
| Insert: Signature Line | `signature` |
| PivotTable Analyze: +/- Buttons | `add_subtract_circle` |
| PivotTable Analyze: Change Data Source | `database_arrow_right` |
| PivotTable Analyze: Field Headers | `table_freeze_row` |
| PivotTable Analyze: Relationships | `flowchart` |
| PivotTable Analyze: Show Details | `list` |
| Insert and PivotTable Analyze: Timeline | `calendar_clock` |
| Slicer: Report Connections | `table_settings` |
| Chart Design: Quick Layout | `layout_row_two` |

## The mapping table

Every control of Excel's ribbon on the tabs zcel shows, in Excel's order,
group by group, as Excel draws them at 2,000 px. Columns:

- **Kind** and **Size**: as defined under "Excel's ribbon". "toggle
  (on)" is a toggle that was on in the measured workbook.
- **KeyTip**: the tab's KeyTip, then the control's; `content.rs` stores
  the control's part (H, 1 is stored as tab "H", control "1").
- **zcel**: the action the control dispatches (in `zcel::` unless a
  module is named: `styling::ToggleBold` is in `workbook/styling.rs`), or
  the menu it opens, or "missing", or "out of scope" with the reason.
  "(new, see piece R2)" marks an action that R2 adds over a dialog zcel
  already has.
- **Shown**: "yes", "disabled" (missing, drawn disabled because its group
  has a command zcel runs) or "left out" (out of scope, or missing in a
  group where zcel has nothing). When a missing command arrives in zcel,
  its row changes to "yes" and, if it was the first in its group, the
  group appears.
- **Icon**: the Fluent base name and the sizes drawn (32 for the large
  form, 16 for the small; `24→32` is a 24 px file drawn at 32), "filled"
  when a toggle draws the filled variant while on, "accent" for the
  colour bar, or what to do when Fluent has none (see "Icons").

Counts over the 480 controls: 415 run a zcel command, 37 are missing
(15 shown disabled, 22 left out with their groups), and 28 are out of
scope. (A test derives these from the table and the content,
`the_counts_over_the_mapping_table_are_derived_from_it`; the table had
130, 195 and 25 when it was drawn up on 2026-12-14.)

Groups, tabs and controls zcel leaves out entirely, and why: Draw (ink),
Automate (Office Scripts), Help (online help and Microsoft support);
Home > Add-ins (Office Store); Insert > Controls
(Forms is an online service); Insert > Pictures' Stock Images and Online Pictures, Icons, 3D Models,
Maps (online content); Formulas > Python (Preview) (Python in Excel runs in
Microsoft's cloud); Data > Data Types (online data sources); Data >
Analyze Data, From Web, From Picture (cloud services); Review > Translate,
Show Changes, Unshare Workbook (cloud, co-authoring or legacy sharing),
Hide Ink; View > Sheet View (co-authoring);
View > Data Type Icons; Table Design > Open in Browser (SharePoint); PivotTable Analyze > OLAP Tools (cube
connections). The out-of-scope rows of the tables give the reason for
each.

### Home

KeyTip H.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Clipboard | Paste | split | large | H, V | `Paste`; menu `clipboard::menu_items()` (Paste Special, Values, Formats, Transposed) and Picture (`PasteAsPicture`) and Linked Picture (`PasteAsLinkedPicture`), off without cells copied in this workbook and on a protected sheet | yes | `clipboard_paste` 32/16 |
| 2 |  | Cut | button | small | H, X | `Cut` | yes | `cut` 16 |
| 3 |  | Copy | split | small | H, C | `Copy`; menu: Copy, Copy as Picture (`CopyAsPicture`) | yes | `copy` 16 |
| 4 |  | Format Painter | toggle | small | H, F P | `FormatPainter`; pressed while formats are held | yes | `paint_brush` 16, filled |
| 5 |  | Office Clipboard... | launcher | small | H, F O | `office_clipboard::OfficeClipboard` | yes | `launcher` (ours, 16) |
| 6 | Font | Font | combo | small | H, F F | menu `Font` of `styling::menu_items()`; value: the font shown | yes | none (field) |
| 7 |  | Font Size | combo | small | H, F S | menu `Font Size` of `styling::menu_items()`; value: the size | yes | none (field) |
| 8 |  | Increase Font Size | button | small | H, F G | `styling::IncreaseFontSize` | yes | `font_increase` 20→16 |
| 9 |  | Decrease Font Size | button | small | H, F K | `styling::DecreaseFontSize` | yes | `font_decrease` 20→16 |
| 10 |  | Bold | toggle | small | H, 1 | `styling::ToggleBold` | yes | `text_bold` 16, filled |
| 11 |  | Italic | toggle | small | H, 2 | `styling::ToggleItalic` | yes | `text_italic` 16, filled |
| 12 |  | Underline | split | small | H, 3 | `styling::ToggleUnderline`; menu: Underline, Double Underline (`styling::ToggleDoubleUnderline`) | yes | `text_underline` 16 |
| 13 |  | Borders | split | small | H, B | menu `Borders` of `styling::menu_items()`; main half repeats the last border chosen (`styling::BorderBottom` until one is) | yes | `border_bottom` 20→16 |
| 14 |  | Fill Color | split | small | H, H | main half `styling::FillYellow` (the last fill chosen); menu `Fill Color` | yes | `color_fill` 16; accent: `color_fill_accent` in the colour |
| 15 |  | Font Color | split | small | H, F C | main half `styling::FontColorRed` (the last colour chosen); menu `Font Color` | yes | `text_color` 16; accent: `text_color_accent` in the colour |
| 16 |  | Format Cell Font | launcher | small | H, F N | `FormatCellsOn { page: Font }` (new, see piece R2) | yes | `launcher` (ours, 16) |
| 17 | Alignment | Top Align | toggle | small | H, A T | `styling::AlignTop` | yes | `align_top` 16, filled |
| 18 |  | Middle Align | toggle | small | H, A M | `styling::AlignMiddle` | yes | `align_center_vertical` 16, filled |
| 19 |  | Bottom Align | toggle (on) | small | H, A B | `styling::AlignBottom` | yes | `align_bottom` 16, filled |
| 20 |  | Orientation | dropdown | small | H, F Q | menu `commands::orientation_menu()`: Angle Counterclockwise, Angle Clockwise, Vertical Text, Rotate Text Up, Rotate Text Down (`commands::TurnText`), Format Cell Alignment (`FormatCellsOn { page: Alignment }`) | yes | `text_direction_rotate_315_right` 16 |
| 21 |  | Align Left | toggle | small | H, A L | `styling::AlignLeft` | yes | `text_align_left` 16, filled |
| 22 |  | Center | toggle | small | H, A C | `styling::AlignCenter` | yes | `text_align_center` 16, filled |
| 23 |  | Align Right | toggle | small | H, A R | `styling::AlignRight` | yes | `text_align_right` 16, filled |
| 24 |  | Decrease Indent | button | small | H, 5 | `styling::DecreaseIndent` | yes | `text_indent_decrease` 16 |
| 25 |  | Increase Indent | button | small | H, 6 | `styling::IncreaseIndent` | yes | `text_indent_increase` 16 |
| 26 |  | Wrap Text | toggle | small | H, W | `styling::ToggleWrap` | yes | `text_wrap` 16, filled |
| 27 |  | Merge & Center | split | small | H, M | `merges::MergeAndCenter`; menu `merges::menu_items()` | yes | `table_cells_merge` 16 |
| 28 |  | Format Cell Alignment | launcher | small | H, F A | `FormatCellsOn { page: Alignment }` | yes | `launcher` (ours, 16) |
| 29 | Number | Number Format | combo | small | H, N | `FormatGeneral` ... `FormatTime` (toolbar's list); More Number Formats: `FormatCells` | yes | none (field) |
| 30 |  | Accounting Number Format | split | small | H, A N | `FormatAccounting` (the `Currency` cell style); menu: $ English (United States), More Accounting Formats (`FormatCells`); Excel's other currencies missing | yes | `money` 16 |
| 31 |  | Percent Style | button | small | H, P | `FormatPercent` | yes | `text_percent` 16 |
| 32 |  | Comma Style | button | small | H, K | `FormatComma` (the `Comma` cell style) | yes | `comma` 20→16 |
| 33 |  | Increase Decimal | button | small | H, 0 | `IncreaseDecimal` | yes | `decimal_arrow_right` 20→16 |
| 34 |  | Decrease Decimal | button | small | H, 9 | `DecreaseDecimal` | yes | `decimal_arrow_left` 20→16 |
| 35 |  | Format Cell Number | launcher | small | H, F M | `format_cells::FormatCells` | yes | `launcher` (ours, 16) |
| 36 | Styles | Conditional Formatting | dropdown | large | H, L | menu `Conditional Formatting` of `conditional::menu_items()` | yes | compose: table + data_bar_horizontal |
| 37 |  | Format as Table | dropdown | large | H, T | `tables::InsertTable` (gallery of `tables.rs` table styles) | yes | `table` 32/16 |
| 38 |  | Cell Styles | gallery | inline | H, J | `cell_styles::CellStyles` | yes | `color` 32/16, when folded to a button |
| 39 | Cells | Insert | split | large | H, I | `InsertLines`; menu: Insert Cells (`InsertLines`), Insert Sheet Rows (`InsertRows`), Insert Sheet Columns (`InsertColumns`), Insert Sheet (`InsertSheet`) | yes | `table_cell_add` 24→32/16 |
| 40 |  | Delete | split | large | H, D | `DeleteLines`; menu: Delete Cells (`DeleteLines`), Delete Sheet Rows (`DeleteRows`), Delete Sheet Columns (`DeleteColumns`), Delete Sheet (`DeleteSheet`) | yes | `table_cell_cross` 24→32/16 |
| 41 |  | Format | dropdown | large | H, O | menu: Row Height (`sizes::RowHeightDialog`), Column Width (`sizes::ColumnWidthDialog`), Hide & Unhide (`HideRows`, `HideColumns`, `tabs::HideSheet`, `UnhideRows`, `UnhideColumns`, `tabs::UnhideSheets`), Rename Sheet (`RenameSheet`), Tab Color (`tabs::SetTabColor`), Protect Sheet (`protection::ProtectSheet`), Lock Cell (`styling::ToggleLocked`), Format Cells (`FormatCells`), AutoFit Row Height and Column Width (`commands::AutoFitRowHeight`, `AutoFitColumnWidth`), Default Width (`sizes::DefaultWidthDialog`), Move or Copy Sheet (`commands::MoveOrCopySheet`) | yes | `table_settings` 28→32/16 |
| 42 | Editing | AutoSum | split | small | H, U | `autosum::AutoSum`; menu: Sum, Average, Count Numbers, Max, Min (`autosum::menu_items()`); More Functions missing | yes | `autosum` 16 |
| 43 |  | Fill | dropdown | small | H, F I | menu: Down (`FillDown`), Right (`FillRight`), Up (`FillUp`), Left (`FillLeft`), Across Worksheets (`sheet_group::FillAcrossWorksheets`, greyed unless sheets are grouped), Series (`FillSeries`), Justify (`FillJustify`), Flash Fill (`series_dialog::FlashFill`) | yes | `arrow_down` 16 |
| 44 |  | Clear | dropdown | small | H, E | menu: Clear All (`ClearAll`), Clear Formats (`styling::ClearFormatting`), Clear Contents (`ClearContents`), Clear Comments and Notes (`ClearNotes`), Clear Hyperlinks (`links::RemoveHyperlink`) | yes | `eraser` 20→16 |
| 45 |  | Sort & Filter | dropdown | large | H, S | menu: Sort A to Z (`SortAscending`), Sort Z to A (`SortDescending`), Custom Sort (`sort::SortDialog`), Filter (`ToggleFilter`), Clear (`advanced_filter::ClearFilter`), Reapply (`ReapplyFilter`) | yes | `arrow_sort` 28→32/16 |
| 46 |  | Find & Select | dropdown | large | H, F D | menu: Find (`Find`), Replace (`Replace`), Go To (`GoTo`), Go To Special (`GoToSpecial`) and its kinds (`SelectSpecial`); Select Objects (`select_objects::SelectObjects`), Selection Pane (`ToggleSelectionPane`) | yes | `search` 32/16 |
| 47 | Add-ins | Add‑ins | toggle | large | H, A S | out of scope (Office Store) | left out | n/a |

### Insert

KeyTip N.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Tables | PivotTable | split | large | N, V | `pivots::InsertPivotTable`; menu: From Table/Range (`InsertPivotTable`); external and Data Model sources missing | yes | compose: table + arrow_rotate_clockwise |
| 2 |  | Recommended PivotTables | button | large | N, S P | `RecommendedPivotTables` | yes | `table_lightning` 32/16 |
| 3 |  | Table | button | large | N, T | `tables::InsertTable` | yes | `table` 32/16 |
| 4 |  | Forms | dropdown | large | N, F R | out of scope (Microsoft Forms) | left out | n/a |
| 5 | Illustrations | Pictures | dropdown | large | N, P | menu: Place in Cell > This Device (`cell_pictures::InsertPictureInCell`), Place over Cells > This Device (`drawings::InsertPicture`); Stock Images, Online Pictures out of scope | yes | `image` 32/16 |
| 6 |  | Shapes | dropdown | large | N, S H | `shape_tools::ShapesGallery`, a gallery over the window | yes | `shapes` 32/16 |
| 7 |  | Icons | button | large | N, N S | out of scope (online library) | left out | n/a |
| 8 |  | 3D Models | split | small | N, S 3 | out of scope (online library) | left out | n/a |
| 9 |  | SmartArt... | button | small | N, M 1 | `diagrams::InsertSmartArt`, a dialog of five layouts | yes | zcel `smartart` 32/16 |
| 10 |  | Screenshot | dropdown | small | N, S C | menu: Available Windows... (`screenshot::ScreenshotWindow`), Screen Clipping (`screenshot::ScreenClipping`) | yes | `zcel_screenshot` 32/16 |
| 11 | Controls | Checkbox | button | large | N, C B | `checkboxes::InsertCheckbox` | yes | `checkbox_checked` 24→32/16 |
| 12 | Charts | Recommended Charts | button | large | N, R | `insert_chart::InsertChartDialog` (the Insert Chart dialog; zcel has no Recommended Charts page) | yes | compose: data_bar_vertical + lightbulb |
| 13 |  | Insert Column or Bar Chart | dropdown | small | N, C 1 | menu: the column and bar subtypes (`insert_chart::InsertChart`), More Column Charts | yes | `data_bar_vertical` 16 |
| 14 |  | Insert Line or Area Chart | dropdown | small | N, N 1 | menu: the line and area subtypes (`insert_chart::InsertChart`), More Line Charts | yes | `data_line` 16 |
| 15 |  | Insert Pie or Doughnut Chart | dropdown | small | N, Q | menu: Pie, Doughnut (`insert_chart::InsertChart`), More Pie Charts | yes | `data_pie` 16 |
| 16 |  | Insert Hierarchy Chart | dropdown | small | N, H I | menu: Treemap, Sunburst (`insert_chart::InsertChart`), More Hierarchy Charts | yes | `data_treemap` 20→16 |
| 17 |  | Insert Statistic Chart | dropdown | small | N, S A | menu: Histogram, Pareto, Box and Whisker (`insert_chart::InsertChart`), More Statistical Charts | yes | `data_histogram` 16 |
| 18 |  | Insert Scatter (X, Y) or Bubble Chart | dropdown | small | N, D | menu: the scatter subtypes (`insert_chart::InsertChart`), Bubble, More Scatter Charts | yes | `data_scatter` 20→16 |
| 19 |  | Insert Waterfall, Funnel, Stock, Surface, or Radar Chart | dropdown | small | N, I 1 | menu: Waterfall, Funnel, the stock charts, 3-D surfaces, contours and radars (`insert_chart::InsertChart`), More Stock Charts | yes | `data_waterfall` 20→16 |
| 20 |  | Insert Combo Chart | dropdown | small | N, S D | menu: Excel's three combinations (`insert_chart::InsertChart`), Create Custom Combo Chart | yes | compose: data_bar_vertical + data_line |
| 21 |  | Maps | dropdown | large | N, M 2 | out of scope (Bing geocoding) | left out | n/a |
| 22 |  | PivotChart | split | large | N, S Z | `pivot_charts::InsertPivotChart`; menu: PivotChart, PivotChart & PivotTable (the same command, which makes both away from a PivotTable; off in one) | yes | `data_histogram` 32/16 |
| 23 |  | Recommended Charts | launcher | small | N, K | `charts::EditChart` is not it; missing (the All Charts page of Insert Chart) | yes | `launcher` (ours, 16) |
| 24 | Sparklines | Line | button | large | N, S L | `drawings::LineSparklines` | yes | draw our own |
| 25 |  | Column | button | large | N, S O | `drawings::ColumnSparklines` | yes | draw our own |
| 26 |  | Win/Loss | button | large | N, S W | `drawings::WinLossSparklines` | yes | draw our own |
| 27 | Filters | Slicer... | button | large | N, S F | `slicers::InsertSlicer` | yes | `slicer` (ours, 32/16) |
| 28 |  | Timeline | button | large | N, S T | `timelines::InsertTimeline` | yes | `calendar_clock` 32/16 |
| 29 | Links | Link | split | large | N, I 2 | `links::InsertHyperlink`; menu: recent items missing, Insert Link (`InsertHyperlink`) | yes | `link` 32/16 |
| 30 | Comments | Comment | button | large | N, C M | `notes::NewComment` | yes | `comment_add` 32/16 |
| 31 | Text | Text Box | toggle | large | N, X | `shape_tools::DrawTextBox`; toggled until the box is drawn | yes | `textbox` 32/16, filled |
| 32 |  | Header & Footer... | button | large | N, H 1 | `page_layout::InsertHeaderFooter`: Page Layout view, with the header of the active cell's page open to type in, as in Excel | yes | `document_header_footer` 32/16 |
| 33 |  | WordArt | dropdown | large | N, W | `picture_tools::InsertWordArt`, the 20 styles; the words are selected in the new shape | yes | `text_effects` 24→32/20→16 |
| 34 |  | Signature Line | split | large | N, G | `signature_line::InsertSignatureLine`; menu: Microsoft Office Signature Line (the same command), Add Signature Services (missing) | yes | `signature` 32/16 |
| 35 |  | Object... | button | large | N, J | missing | disabled | compose: document + add |
| 36 | Symbols | Equation | split | large | N, E | `InsertEquation`; menu: Insert New Equation (`InsertEquation`), Ink Equation (missing) | yes | `math_formula` 32/16 |
| 37 |  | Symbol... | button | large | N, U | `symbol::InsertSymbol`; in an entry too, as in Excel | yes | `math_symbols` 32/16 |

### Page Layout

KeyTip P.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Themes | Themes | dropdown | large | P, T H | gallery: Excel's installed themes and the person's own, Browse for Themes, Save Current Theme (`book_themes.rs`) | yes | `paint_brush` 32/16 |
| 2 |  | Colors | dropdown | small | P, T C | gallery: Excel's colour sets and the person's own, Customize Colors (`book_themes.rs`) | yes | `color` 16 |
| 3 |  | Fonts | dropdown | small | P, T F | gallery: Excel's font pairs and the person's own, Customize Fonts (`book_themes.rs`) | yes | `text_font` 16 |
| 4 |  | Effects | dropdown | small | P, T E | gallery: Excel's sets of effects but Grunge Texture (`book_themes.rs`) | yes | `shapes` 16 |
| 5 | Page Setup | Margins | dropdown | large | P, M | menu `commands::margins_menu()`: Normal, Wide, Narrow (`commands::SetMargins`), Custom Margins (`PageSetupOn { page: Margins }`); Last Custom Setting missing | yes | `document_margins` 24→32/20→16 |
| 6 |  | Orientation | dropdown | large | P, O | menu: Portrait, Landscape (`commands::SetPageOrientation`) | yes | `orientation` 24→32/20→16 |
| 7 |  | Size | dropdown | large | P, S Z | menu `commands::paper_menu()`: twelve common papers (`commands::SetPaper`), More Paper Sizes (`PageSetupOn { page: Page }`); Excel lists the printer's papers | yes | `document_one_page` 32/16 |
| 8 |  | Print Area | dropdown | large | P, R | menu: Set Print Area (`print::SetPrintArea`), Clear Print Area (`print::ClearPrintArea`), Add to Print Area (`print::AddToPrintArea`) | yes | compose: print + select_object |
| 9 |  | Breaks | dropdown | large | P, B | menu: Insert Page Break (`print::InsertPageBreak`), Remove Page Break (`print::RemovePageBreak`), Reset All Page Breaks (`print::ResetPageBreaks`) | yes | `document_page_break` 24→32/20→16 |
| 10 |  | Background... | button | large | P, G | `background::SheetBackground` | yes | `image` 32/16 |
| 11 |  | Print Titles | button | large | P, I | `PageSetupOn { page: Sheet }` | yes | compose: print + table_freeze_row |
| 12 |  | Page Setup | launcher | small | P, S P | `print::OpenPageSetup` | yes | `launcher` (ours, 16) |
| 13 | Scale to Fit | Width | combo | small | P, W | menu `commands::fit_menu()`: Automatic, 1 page to 9 pages (`commands::FitPages`), More Pages (`PageSetupOn { page: Page }`); value: the pages | yes | none (field) |
| 14 |  | Height | combo | small | P, H | as Width, down the page | yes | none (field) |
| 15 |  | Scale | spin | small | P, X | typed in: `commands::SetPrintScale`; greyed while fitted to pages; the two arrows missing | yes | none (field) |
| 16 |  | Page Setup | launcher | small | P, S P | `PageSetupOn { page: Page }` | yes | `launcher` (ours, 16) |
| 17 | Sheet Options | Sheet Right-to-Left | toggle | large | P, S R | `direction::ToggleRightToLeft`: the sheet from right to left, column A at the right. Excel shows it only when a right-to-left editing language is installed (as "Right-to-Left Document" in its command list); zcel shows it always. The KeyTip is zcel's: Excel's was not seen | yes | `arrow_swap` 28→32/16 |
| 18 |  | Gridlines View | checkbox (on) | small | P, Y, V G | `ToggleGridlines` (Gridlines, View) | yes | none (check box) |
| 19 |  | Gridlines Print | checkbox | small | P, Y, P G | `commands::TogglePrintGridlines` | yes | none (check box) |
| 20 |  | Headings View | checkbox (on) | small | P, Y, V H | `ToggleHeadings` | yes | none (check box) |
| 21 |  | Headings Print | checkbox | small | P, Y, P H | `commands::TogglePrintHeadings` | yes | none (check box) |
| 22 |  | Sheet Options | launcher | small | P, S O | `PageSetupOn { page: Sheet }` | yes | `launcher` (ours, 16) |
| 23 | Arrange | Bring Forward | split | large | P, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 24 |  | Send Backward | split | large | P, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 25 |  | Selection Pane... | toggle | large | P, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 26 |  | Align | dropdown | large | P, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 27 |  | Group | dropdown | large | P, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 28 |  | Rotate | dropdown | large | P, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal; for shapes and pictures | yes | `arrow_rotate_clockwise` 32/16 |

### Formulas

KeyTip M.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Function Library | Insert Function... | button | large | M, F | `function_dialogs::InsertFunction` | yes | text: fx, drawn as our own SVG |
| 2 |  | AutoSum | split | large | M, U | `autosum::AutoSum` | yes | `autosum` 24→32/16 |
| 3 |  | Recently Used | dropdown | large | M, R | menu of `InsertNamedFunction` | yes | `book` 32/16 |
| 4 |  | Financial | dropdown | large | M, I 1 | menu of `InsertNamedFunction` | yes | `money` 24→32/16 |
| 5 |  | Logical | dropdown | large | M, L | menu of `InsertNamedFunction` | yes | `book` 32/16 |
| 6 |  | Text | dropdown | large | M, T | menu of `InsertNamedFunction` | yes | `book` 32/16 |
| 7 |  | Date & Time | dropdown | large | M, E | menu of `InsertNamedFunction` | yes | `calendar_clock` 32/16 |
| 8 |  | Lookup & Reference | dropdown | large | M, O | menu of `InsertNamedFunction` | yes | `book_search` 24→32/20→16 |
| 9 |  | Math & Trig | dropdown | large | M, G | menu of `InsertNamedFunction` | yes | `math_symbols` 32/16 |
| 10 |  | More Functions | dropdown | large | M, Q | menu of `InsertNamedFunction` | yes | `book_open` 32/16 |
| 11 | Python (Preview) | Insert Python | button | large | M, I 2 | out of scope (cloud Python) | left out | n/a |
| 12 |  | Reset | split | small | M, Y R | out of scope (cloud Python) | left out | n/a |
| 13 |  | Editor | button | small | M, Y E | out of scope (cloud Python) | left out | n/a |
| 14 |  | Initialization | button | small | M, Y I | out of scope (cloud Python) | left out | n/a |
| 15 | Defined Names | Name Manager | button | large | M, N | `names::NameManager` | yes | `tag_multiple` 24→32/16 |
| 16 |  | Define Name | split | small | M, M | `names::DefineName`; menu: Define Name, Apply Names (`apply_names::ApplyNames`) | yes | `tag_add` 16 |
| 17 |  | Use in Formula | dropdown | small | M, S | `create_names::UseName` for each name; Paste Names missing | yes | `math_formula` 16, until tag + math_formula is composed |
| 18 |  | Create from Selection... | button | small | M, C | `create_names::CreateFromSelection` | yes | `table_lightning` 16, until tag + table is composed |
| 19 | Formula Auditing | Trace Precedents | button | small | M, P | `tracing::TracePrecedents` | yes | `trace_precedents` (ours, 16) |
| 20 |  | Trace Dependents | button | small | M, D | `tracing::TraceDependents` | yes | `trace_dependents` (ours, 16) |
| 21 |  | Remove Arrows | split | small | M, A | `tracing::RemoveArrows`; menu: Remove Arrows, Remove Precedent Arrows (`RemovePrecedentArrows`), Remove Dependent Arrows (`RemoveDependentArrows`) | yes | `remove_arrows` (ours, 16) |
| 22 |  | Show Formulas | toggle | small | M, H | `ToggleFormulas` | yes | text: fx, our own SVG (shared with Insert Function) |
| 23 |  | Error Checking... | split | small | M, K | `error_checking::ErrorChecking`; menu: Error Checking, Trace Error (`tracing::TraceError`), Circular References (the cells on cycles, `GoToCircular`) | yes | `error_circle` |
| 24 |  | Evaluate Formula | button | small | M, V | `evaluate::EvaluateFormula` | yes | `math_formula` |
| 25 |  | Watch Window | toggle | large | M, W | `watch_window::WatchWindow` | yes | compose: window + eye |
| 26 | Calculation | Calculation Options | dropdown | large | M, X | menu `commands::calculation_menu()`: Automatic, Automatic Except for Data Tables, Manual (`commands::SetCalculation`), the one that holds ticked; Calculation Options (`calc::CalculationOptions`) opens zcel's dialog | yes | `calculator` 24→32/16 |
| 27 |  | Calculate Now | button | small | M, B | `calc::CalculateNow` | yes | `calculator_arrow_clockwise` 20→16 |
| 28 |  | Calculate Sheet | button | small | M, J | `calc::CalculateSheet` | yes | compose: calculator + document |

### Data

KeyTip A.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Get & Transform Data | Get Data | dropdown | large | A, P N | missing | left out | compose: database + arrow_download |
| 2 |  | From Text/CSV | button | large | A, F T | missing | left out | `document_text` 32/16 |
| 3 |  | From Web | button | large | A, F W | out of scope (Power Query web source) | left out | n/a |
| 4 |  | From Table/Range | button | large | A, P T | missing | left out | `table` 32/16 |
| 5 |  | From Picture | dropdown | large | A, F 1 | out of scope (online recognition) | left out | n/a |
| 6 |  | Recent Sources | button | large | A, P R | missing | left out |  |
| 7 |  | Existing Connections | button | large | A, X | missing | left out | `database_link` 24→32/20→16 |
| 8 | Queries & Connections | Refresh All | split | large | A, R | `pivots::RefreshAllPivots`; menu: Refresh All, Refresh (`pivots::RefreshPivot`) | yes | `arrow_sync` 24→32/16 |
| 9 |  | Queries & Connections | toggle | small | A, O | missing | disabled | `panel_right` 16, filled |
| 10 |  | Properties | button | small | A, P 1 | missing | disabled |  |
| 11 |  | Workbook Links | toggle | small | A, K | `workbook_links::WorkbookLinks` | yes | `link_multiple` 16 |
| 12 | Data Types | Data Types | gallery | inline | A, D 1 | out of scope (online data types) | left out | none (gallery of previews) |
| 13 | Sort & Filter | Sort A to Z | button | small | A, S A | `SortAscending` | yes | `text_sort_ascending` 16 |
| 14 |  | Sort Z to A | button | small | A, S D | `SortDescending` | yes | `text_sort_descending` 16 |
| 15 |  | Sort... | button | large | A, S S | `sort::SortDialog` | yes | `arrow_sort` 28→32/16 |
| 16 |  | Filter | toggle | large | A, T | `ToggleFilter` | yes | `filter` 32/16, filled |
| 17 |  | Clear | button | small | A, C | `advanced_filter::ClearFilter` | yes | `filter_dismiss` 16 |
| 18 |  | Reapply | button | small | A, Y | `advanced_filter::ReapplyFilter` | yes | `filter_sync` 16 |
| 19 |  | Advanced... | button | small | A, Q | `advanced_filter::AdvancedFilterDialog` | yes | compose: filter + settings |
| 20 | Data Tools | Text to Columns... | button | large | A, E | `text_to_columns::TextToColumnsWizard` | yes | draw our own |
| 21 |  | Flash Fill | button | large | A, F F | `series_dialog::FlashFill` | yes | `flash` 32/16 |
| 22 |  | Remove Duplicates | button | large | A, M | `duplicates::RemoveDuplicatesDialog` | yes | compose: table + dismiss |
| 23 |  | Data Validation... | split | large | A, V | `validation::ValidateData`; menu: Data Validation (`ValidateData`), Circle Invalid Data (`CircleInvalidData`), Clear Validation Circles (`ClearValidationCircles`) | yes | compose: table + checkmark |
| 24 |  | Consolidate... | button | large | A, N | `consolidate::ConsolidateDialog` | yes | compose: table_multiple + arrow_join |
| 25 |  | Data Model | dropdown | large | A, D M | missing | disabled | `database` 32/16 |
| 26 |  | Analyze Data | button | large | A, F E | out of scope (online AI) | left out | n/a |
| 27 | Forecast | What-If Analysis | dropdown | large | A, W | menu: Scenario Manager (`scenarios::ScenarioManager`), Goal Seek (`what_if::GoalSeek`), Data Table (`what_if::DataTable`) | yes | `what_if` (ours, 32/16) |
| 28 |  | Forecast Sheet | button | large | A, F C | `forecast_sheet::ForecastSheetDialog` | yes | `data_trending` 32/16 |
| 29 | Outline | Group... | split | large | A, G | `outline::GroupLines`; menu: Group (`GroupLines`), Auto Outline (`AutoOutline`) | yes | `group` 24→32/20→16 |
| 30 |  | Ungroup... | split | large | A, U | `outline::UngroupLines`; menu: Ungroup (`UngroupLines`), Clear Outline (`ClearOutline`) | yes | `group_dismiss` 20→32/20→16 |
| 31 |  | Subtotal | button | large | A, B | `subtotal::SubtotalDialog` | yes | `autosum` 24→32/16 |
| 32 |  | Show Detail | button | small | A, J | `outline::ShowDetail` | yes | `add_square` 16 |
| 33 |  | Hide Detail | button | small | A, H | `outline::HideDetail` | yes | `subtract_square` 16 |
| 34 |  | Group and Outline Settings | launcher | small | A, L | `outline::OutlineSettings` | yes | `launcher` (ours, 16) |
| 35 | Analyze | Data Analysis | button | small | A, I | `toolpak::DataAnalysis` | yes | `data_histogram` 16 |
| 36 |  | Solver | button | small | A, S V | `solver::OpenSolver`. Excel has the group when its Solver add-in is loaded, which was not measured: the KeyTip is ours | yes | `calculator` 16 |

### Review

KeyTip R.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Proofing | Spelling... | button | large | R, S | `spelling::CheckSpelling` | yes | `text_grammar_checkmark` 24→32/20→16 |
| 2 |  | Thesaurus... | button | large | R, E | missing | left out | `book_open` 32/16 |
| 3 |  | Workbook Statistics | button | large | R, B | `statistics::WorkbookStatistics` | yes | `data_bar_vertical` 32/16 |
| 4 | Performance | Check Performance | toggle | large | R, K | `performance_pane::CheckPerformance` | yes | compose: table + top_speed |
| 5 | Accessibility | Check Accessibility | toggle | large | R, A | `access_pane::CheckAccessibility`; Excel's is a split button | yes | `accessibility_checkmark` 32/20→16 |
| 6 | Language | Translate | button | large | R, L | out of scope (online translator) | left out | n/a |
| 7 | Changes | Show Changes | toggle | large | R, G | out of scope (cloud co-authoring) | left out | n/a |
| 8 | Comments | New Comment | button | large | R, C | `notes::NewComment` | yes | `comment_add` 32/16 |
| 9 |  | Delete | button | large | R, D | `notes::DeleteComment` | yes | `comment_dismiss` 24→32/20→16 |
| 10 |  | Previous Comment | button | large | R, V | `commands::PreviousComment` | yes | `comment_arrow_left` 28→32/16 |
| 11 |  | Next Comment | button | large | R, N | `commands::NextComment` | yes | `comment_arrow_right` 28→32/16 |
| 12 |  | Show Comments | toggle | large | R, H 1 | `task_pane::ShowComments` | yes | `comment_multiple` 32/16, filled |
| 13 | Notes | Notes | dropdown | large | R, T | menu: New Note (`notes::EditNote`), Edit Note (`EditNote`), Delete Note (`notes::DeleteNote`), Previous Note, Next Note (`commands::PreviousNote`, `NextNote`), Show/Hide Note (`notes::ToggleNote`), Show All Notes (`notes::ShowAllNotes`, checked while all are shown), Convert to Comments (`notes::ConvertToComments`) | yes | `note` 28→32/16 |
| 14 | Protect | Protect Sheet... | button | large | R, P S | `protection::ProtectSheet`, or `UnprotectSheet` (labelled Unprotect Sheet) on a protected sheet | yes | compose: document + lock_closed |
| 15 |  | Protect Workbook... | toggle | large | R, P W | `protection::ProtectWorkbook`, or `UnprotectWorkbook`; toggled while the workbook is protected | yes | compose: book + lock_closed |
| 16 |  | Allow Edit Ranges | button | large | R, U 1 | `edit_ranges::AllowEditRanges` | yes | compose: table + lock_open |
| 17 |  | Unshare Workbook | button | large | R, U 2 | out of scope (legacy shared workbooks) | left out | n/a |
| 18 | Ink | Hide Ink | split | large | R, H 2 | out of scope (ink) | left out | n/a |

### View

KeyTip W.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Sheet View | Switch Sheet View | combo | small | W, V C | out of scope (needs cloud co-authoring) | left out | none (field) |
| 2 |  | Keep | button | small | W, V K | out of scope | left out | n/a |
| 3 |  | Exit | button | small | W, V E | out of scope | left out | n/a |
| 4 |  | New | button | small | W, V N | out of scope | left out | n/a |
| 5 |  | Options | button | small | W, V O | out of scope | left out | n/a |
| 6 | Workbook Views | Normal | toggle (on) | large | W, L | `break_preview::ViewNormal` | yes | compose: table (toggled while no other view) |
| 7 |  | Page Break Preview | toggle | large | W, I | `break_preview::ViewPageBreakPreview` | yes | `document_page_break` 24→32/20→16, filled |
| 8 |  | Page Layout | toggle | large | W, P | `page_layout::ViewPageLayout`; toggled in the view | yes | `document_one_page` 32/16, filled |
| 9 |  | Custom Views... | button | large | W, C | `OpenCustomViews` | yes | compose: table + eye |
| 10 | Show | Navigation | toggle | large | W, K | `ToggleNavigation` | yes | `panel_left` 32/16, filled |
| 11 |  | Ruler | checkbox (on) | small | W, R | `page_layout::ToggleRuler`; enabled in Page Layout view | yes | none (check box) |
| 12 |  | Gridlines | checkbox (on) | small | W, V G | `ToggleGridlines` | yes | none (check box) |
| 13 |  | Formula Bar | checkbox (on) | small | W, V F | `ToggleFormulaBar` | yes | none (check box) |
| 14 |  | Headings | checkbox (on) | small | W, V H | `ToggleHeadings` | yes | none (check box) |
| 15 |  | Data Type Icons | checkbox (on) | small | W, V I | out of scope (online data types) | left out | none (check box) |
| 16 |  | Focus Cell | split | small | W, E | `ToggleFocusCell` | yes | compose: table + target |
| 17 | Zoom | Zoom... | button | large | W, Q | `OpenZoom` | yes | `zoom_in` 32/16 |
| 18 |  | 100% | button | large | W, J | `status::ZoomActual` | yes | text: 100, our own SVG |
| 19 |  | Zoom to Selection | toggle | large | W, G | `ZoomToSelection` | yes | `zoom_fit` 24→32/16, filled |
| 20 | Window | New Window | button | large | W, N | `windows::NewWindowOnBook` | yes | `window_new` 32/16 |
| 21 |  | Arrange All | button | large | W, A | `arrange::ArrangeAll` | yes | compose: window_multiple |
| 22 |  | Freeze Panes | dropdown | large | W, F | menu: Freeze Panes or Unfreeze Panes (`FreezePanes`, `UnfreezePanes`), Freeze Top Row (`FreezeTopRow`), Freeze First Column (`FreezeFirstColumn`) | yes | `table_freeze_column_and_row` 28→32/16 |
| 23 |  | Split | toggle | small | W, S | `split::SplitPanes`, or `split::RemoveSplit` while split; toggled while split | yes | `split_horizontal` 16, filled |
| 24 |  | Hide | button | small | W, H | `arrange::HideWindow` | yes | `eye_off` 16 |
| 25 |  | Unhide... | button | small | W, U | `arrange::UnhideWindow` | yes | `eye` 16 |
| 26 |  | View Side by Side | toggle | small | W, B | `arrange::ViewSideBySide` | yes | compose: window_multiple + split_vertical |
| 27 |  | Synchronous Scrolling | toggle | small | W, V S | `arrange::SynchronousScrolling` | yes | draw our own |
| 28 |  | Reset Window Position | button | small | W, T | `arrange::ResetWindowPosition` | yes | draw our own |
| 29 |  | Switch Windows | dropdown | large | W, W | menu: the open windows (`arrange::switch_menu`) | yes | `window_multiple` 24→32/16 |
| 30 | Macros | Macros | split | large | W, M | missing | left out | compose: document + play |

### Table Design (contextual)

KeyTip J T. Shown while the selection is a cell of a table.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Properties | Table Name | textbox | small | J T, A | `tables::RenameTable` (a text field later; the dialog until then) | yes | none (field) |
| 2 |  | Resize Table | button | small | J T, I | `tables::ResizeTable` | yes | `table_resize_column` 16 |
| 3 | Tools | Summarize with PivotTable | button | small | J T, V | `pivots::InsertPivotTable` | yes | compose: table + arrow_rotate_clockwise (PivotTable's) |
| 4 |  | Remove Duplicates | button | small | J T, M | `duplicates::RemoveDuplicatesDialog` | yes | compose: table + dismiss (Data's) |
| 5 |  | Convert to Range | button | small | J T, G | `tables::ConvertToRange` | yes | `table_dismiss` 16 |
| 6 |  | Insert Slicer... | button | large | J T, E | `slicers::InsertSlicer` | yes | `slicer` (ours, 32/16) |
| 7 | External Table Data | Export | dropdown | large | J T, X | missing | left out | `arrow_export` 24→32/16 |
| 8 |  | Refresh | split | large | J T, F | missing | left out | `arrow_sync` 24→32/16 |
| 9 |  | Properties | button | small | J T, P | missing | left out |  |
| 10 |  | Open in Browser | button | small | J T, W | out of scope (SharePoint) | left out | n/a |
| 11 |  | Unlink | button | small | J T, K | missing | left out | `link_dismiss` 16 |
| 12 | Table Style Options | Header Row | checkbox (on) | small | J T, O | `tables::ToggleHeaderRow` | yes | none (check box) |
| 13 |  | Total Row | checkbox | small | J T, T | `tables::ToggleTotalRow` | yes | none (check box) |
| 14 |  | Banded Rows | checkbox (on) | small | J T, R | `tables::ToggleBandedRows` | yes | none (check box) |
| 15 |  | First Column | checkbox | small | J T, C | `tables::ToggleFirstColumn` | yes | none (check box) |
| 16 |  | Last Column | checkbox | small | J T, N | `tables::ToggleLastColumn` | yes | none (check box) |
| 17 |  | Banded Columns | checkbox | small | J T, U | `tables::ToggleBandedColumns` | yes | none (check box) |
| 18 |  | Filter Button | checkbox (on) | small | J T, B | `tables::ToggleFilterButtons` | yes | none (check box) |
| 19 | Table Styles | Quick Styles | gallery | inline | J T, S | `tables::TableStyles` (the gallery `tables.rs` draws, in the ribbon) | yes | none (gallery of previews) |

### PivotTable Analyze (contextual)

KeyTip J T. Shown while the selection is a cell of a PivotTable.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | PivotTable | PivotTable Name | textbox | small | J T, N | `pivots::PivotOptions` (the name is changed in PivotTable Options) | yes | none (field) |
| 2 |  | Options | split | small | J T, T | `pivots::PivotOptions`; menu: Options, Show Report Filter Pages (`pivot_pages::ShowReportFilterPages`), Generate GetPivotData | yes | `settings` 16 |
| 3 | Active Field | PivotField Name | textbox | small | J T, M | `pivot_dialogs::PivotValueSettings` on a value field, else `pivots::PivotFieldSettings` (the name is changed in the settings) | yes | none (field) |
| 4 |  | Field Settings | button | small | J T, G | `pivots::PivotFieldSettings` | yes | compose: table + settings |
| 5 |  | Show Details | button | large | J T, D | `pivot_manage::PivotShowDetails` | yes |  |
| 6 |  | Expand Field | button | small | J T, X | `pivot_manage::PivotExpandField` | yes | `add_square` 16 |
| 7 |  | Collapse Field | button | small | J T, P | `pivot_manage::PivotCollapseField` | yes | `subtract_square` 16 |
| 8 | Group | Group Selection | button | small | J T, K | `pivot_dialogs::PivotGroup` | yes | `group` 20→16 |
| 9 |  | Ungroup... | button | small | J T, U | `pivot_dialogs::PivotUngroup` | yes | `group_dismiss` 20→16 |
| 10 |  | Group Field | button | small | J T, R | `pivot_dialogs::PivotGroupField` | yes | `group_list` 20→16 |
| 11 | Filter | Insert Slicer... | button | large | J T, S F | `slicers::InsertSlicer` | yes | `slicer` (ours, 32/16) |
| 12 |  | Insert Timeline... | button | large | J T, S T | `timelines::InsertTimeline` | yes | `calendar_clock` 32/16 |
| 13 |  | Filter Connections... | button | large | J T, S C | `slicers::FilterConnections` | yes | `table_settings` 28→32/16 |
| 14 | Data | Auto Refresh | toggle | large | J T, C 1 | missing (Excel added it between 14 and 24 December 2026; zcel refreshes when asked, or on opening) | disabled | `arrow_sync` 24→32 |
| 15 |  | Refresh | split | large | J T, F | `pivots::RefreshPivot`; menu: Refresh, Refresh All (`RefreshAllPivots`) | yes | `arrow_sync` 24→32/16 |
| 16 |  | Change Data Source... | split | large | J T, I | `pivot_manage::ChangePivotSource` | yes | compose: database + arrow_swap |
| 17 | Actions | Clear | dropdown | large | J T, E | menu: Clear All (`pivot_manage::ClearPivot`), Clear Filters (`ClearPivotFilters`) | yes | `eraser` 24→32/20→16 |
| 18 |  | Select | dropdown | large | J T, W | menu: the four `pivot_manage::SelectPivot { part }` items | yes | `select_all_on` 24→32/16 |
| 19 |  | Move PivotTable | button | large | J T, V | `pivot_manage::MovePivot` | yes | `arrow_move` 24→32/20→16 |
| 20 | Calculations | Fields, Items, & Sets | dropdown | large | J T, J | menu: Calculated Field (`pivot_dialogs::PivotCalculatedField`), Calculated Item (`PivotCalculatedItem`) | yes | `calculator` 24→32/16 |
| 21 |  | OLAP Tools | dropdown | large | J T, O | out of scope (OLAP servers) | left out | n/a |
| 22 |  | Relationships | button | large | J T, A | missing | disabled | draw our own |
| 23 | Tools | PivotChart | button | large | J T, C 2 | `pivot_charts::InsertPivotChart` | yes | `data_histogram` 32/16 |
| 24 |  | Recommended PivotTables | button | large | J T, S P | `RecommendedPivotTables` | yes | `table_lightning` 32/16 |
| 25 | Show | Field List | toggle (on) | large | J T, L | `pivots::PivotFields`; toggled while the field list is open | yes | `panel_right` 32/16, filled |
| 26 |  | +/- Buttons | toggle (on) | large | J T, B | `pivot_manage::TogglePivotButtons` | yes | compose: add_square + subtract_square |
| 27 |  | Field Headers | toggle (on) | large | J T, H | `pivot_manage::TogglePivotHeaders` | yes | draw our own |

### PivotTable Design (contextual)

KeyTip J Y. Shown while the selection is a cell of a PivotTable.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Layout | Subtotals | dropdown | large | J Y, T | menu: the three `pivots::DesignPivot { Subtotals(..) }` items | yes | draw our own |
| 2 |  | Grand Totals | dropdown | large | J Y, G | menu: the four `DesignPivot { GrandTotals {..} }` items | yes | draw our own |
| 3 |  | Report Layout | dropdown | large | J Y, P | menu: the seven `DesignPivot { Layout / RepeatLabels }` items | yes | draw our own |
| 4 |  | Blank Rows | dropdown | large | J Y, B | menu: the two `DesignPivot { BlankRows(..) }` items | yes | draw our own |
| 5 | PivotTable Style Options | Row Headers | checkbox (on) | small | J Y, W | `pivot_styles::TogglePivotRowHeaders` | yes | none (check box) |
| 6 |  | Column Headers | checkbox (on) | small | J Y, H | `pivot_styles::TogglePivotColumnHeaders` | yes | none (check box) |
| 7 |  | Banded Rows | checkbox | small | J Y, R | `pivot_styles::TogglePivotBandedRows` | yes | none (check box) |
| 8 |  | Banded Columns | checkbox | small | J Y, U | `pivot_styles::TogglePivotBandedColumns` | yes | none (check box) |
| 9 | PivotTable Styles | Quick Styles | gallery | inline | J Y, S | `pivot_styles::PivotStyles` (the gallery in the ribbon and in a dialog) | yes | none (gallery of previews) |

### PivotChart Analyze (contextual)

KeyTip J T. Shown before Chart Design and Format while the selection is a
PivotChart. Read from Excel on 2026-12-24 over UI Automation with a chart
of a PivotTable selected; the order its groups fold in was not measured.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | PivotChart | Chart Name | textbox | small | J T, C | `selection_pane::ToggleSelectionPane` (the name is changed in the Selection pane) | yes | none (field) |
| 2 |  | Options | button | small | J T, T | `pivots::PivotOptions` | yes | `settings` 16 |
| 3 | Active Field | PivotField Name | textbox | small | J T, M | missing (Excel has it off with the chart selected) | left out | none (field) |
| 4 |  | Field Settings | button | small | J T, G | missing (the same) | left out |  |
| 5 |  | Drill Down | button | large | J T, S W | out of scope (the Data Model) | left out | n/a |
| 6 |  | Drill Up | split | large | J T, S U | out of scope (the Data Model) | left out | n/a |
| 7 |  | Expand Field | button | small | J T, X | `pivot_charts::ExpandChartAxis` | yes | `add_square` 16 |
| 8 |  | Collapse Field | button | small | J T, P | `pivot_charts::CollapseChartAxis` | yes | `subtract_square` 16 |
| 9 | Filter | Insert Slicer... | button | large | J T, S F | `slicers::InsertSlicer` | yes | `slicer` (ours, 32/16) |
| 10 |  | Insert Timeline... | button | large | J T, S T | `timelines::InsertTimeline` | yes | `calendar_clock` 32/16 |
| 11 |  | Filter Connections... | button | large | J T, S C | `slicers::FilterConnections` | yes | `table_settings` 28→32/16 |
| 12 | Data | Refresh | split | large | J T, F | `pivots::RefreshPivot`; menu: Refresh, Refresh All (`RefreshAllPivots`) | yes | `arrow_sync` 24→32/16 |
| 13 |  | Change Data Source... | split | large | J T, I | `pivot_manage::ChangePivotSource` | yes | `database_arrow_right` |
| 14 | Actions | Clear | dropdown | large | J T, E | menu: Clear All (`pivot_manage::ClearPivot`), Clear Filters (`ClearPivotFilters`) | yes | `eraser` 24→32/20→16 |
| 15 |  | Move Chart... | button | large | J T, V | `chart_design::MoveChart` | yes | `arrow_move` 24→32/20→16 |
| 16 | Calculations | Fields, Items, & Sets | dropdown | large | J T, J | menu: Calculated Field (`pivot_dialogs::PivotCalculatedField`); Calculated Item missing | yes | `calculator` 24→32/16 |
| 17 |  | OLAP Tools | dropdown | large | J T, O | out of scope (OLAP servers) | left out | n/a |
| 18 |  | Relationships | button | large | J T, A | missing | disabled | `flowchart` |
| 19 | Show/Hide | Field List | toggle (on) | large | J T, L | `pivots::PivotFields`; toggled while the field list is open | yes | `panel_right` 32/16, filled |
| 20 |  | Field Buttons | split | large | J T, D | `pivot_charts::ToggleAllFieldButtons`; menu: `ToggleFieldButtons` of each set, and Hide All | yes | `filter` 32/16 |

### Chart Design (contextual)

KeyTip J C. Shown while the selection is a chart.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Chart Layouts | Add Chart Element | dropdown | large | J C, A | `chart_design::PickChartElement` for each element | yes | compose: data_bar_vertical + add |
| 2 |  | Quick Layout | dropdown | large | J C, L | `chart_design::QuickLayout` for each layout of the kind | yes | draw our own |
| 3 | Chart Styles | Change Colors | dropdown | large | J C, H | `charts::EditChart` (its palette is Excel's Change Colors) | yes | `color` 32/16 |
| 4 |  | Quick Styles | gallery | inline | J C, S | `chart_styles::ChartStylesGallery` (the chart in each style, in the ribbon and in a dialog) | yes | none (gallery of previews) |
| 5 | Data | Switch Row/Column | button | large | J C, W | `chart_design::SwitchRowColumn` | yes | `arrow_swap` 28→32/16 |
| 6 |  | Select Data... | button | large | J C, E | `charts::EditChart` (series and ranges) | yes | compose: table + select_object |
| 7 | Type | Change Chart Type... | button | large | J C, C | `charts::EditChart` (kind) | yes | compose: data_bar_vertical + arrow_swap |
| 8 | Location | Move Chart... | button | large | J C, V | `chart_design::MoveChart` | yes | `arrow_move` 24→32/20→16 |

### Chart Format (contextual)

KeyTip J A. Shown while the selection is a chart.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Current Selection | Chart Elements | combo | small | J A, E | `chart_parts::SelectChartPart` for each part the chart has, by Excel's names; shows the part selected | yes | none (field) |
| 2 |  | Format Selection | button | small | J A, M | `format_pane::FormatObjectOn` with the options of the selected part (the chart area when none is) | yes | compose: select_object + paint_brush |
| 3 |  | Reset to Match Style | button | small | J A, V | `chart_parts::ResetChartPart`: the selected part as the chart's style has it | yes | `arrow_reset` 20→16 |
| 4 | Insert Shapes | Shapes | gallery | inline | J A, S H | missing | left out | none (gallery of previews) |
| 5 |  | Change Shape | dropdown | large | J A, I | missing | left out | `shapes` 32/16 |
| 6 | Shape Styles | Quick Styles | gallery | inline | J A, S S | missing | left out | none (gallery of previews) |
| 7 |  | Shape Fill | split | small | J A, S F | `shape_tools::ApplyShapeFill` on the selected part of the chart (the chart area when none is); menu: Fill Colors (`shape_tools::ShapeFillGallery`, with No Fill) | yes | `color_fill` 16; accent: `color_fill_accent` |
| 8 |  | Shape Outline | split | small | J A, S O | `shape_tools::ApplyShapeOutline` on the selected part; menu: Outline Colors, Weight, Dashes (`shape_tools::SetShapeLine`); Sketched disabled | yes | `color_line` 16; accent: `color_line_accent` |
| 9 |  | Shape Effects | dropdown | small | J A, S E | missing | left out | compose: shapes + sparkle |
| 10 |  | Format Object... | launcher | small | J A, O | `format_pane::FormatObjectOn` on Fill & Line, for the selected part | yes | `launcher` (ours, 16) |
| 11 | WordArt Styles | Quick Styles | gallery | inline | J A, Q | missing | left out | none (gallery of previews) |
| 12 |  | Text Fill | split | small | J A, T I | missing | left out | `text_color` 16; accent: `text_color_accent` |
| 13 |  | Text Outline | split | small | J A, T O | missing | left out | draw our own |
| 14 |  | Text Effects | dropdown | small | J A, T X | missing | left out | `text_effects` 20→16 |
| 15 |  | Format Text Effects... | launcher | small | J A, G | missing | left out | `launcher` (ours, 16) |
| 16 | Accessibility | Alt Text | toggle | large | J A, A T | `access_pane::AltText` | yes | `image_alt_text` 24→32/16, filled |
| 17 | Arrange | Bring Forward | split | large | J A, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 18 |  | Send Backward | split | large | J A, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 19 |  | Selection Pane... | toggle | large | J A, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 20 |  | Align | dropdown | large | J A, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 21 |  | Group | dropdown | large | J A, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 22 |  | Rotate | dropdown | large | J A, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal; for shapes and pictures | yes | `arrow_rotate_clockwise` 32/16 |
| 23 | Size | Shape Height | spin | small | J A, H | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 24 |  | Shape Width | spin | small | J A, W | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 25 |  | Size and Properties... | launcher | small | J A, S Z | `format_pane::FormatObjectOn` on Size & Properties, for the whole chart | yes | `launcher` (ours, 16) |

### Picture Format (contextual)

KeyTip J P. Shown while the selection is a picture.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Adjust | Place in Cell | button | large | J P, P | `cell_pictures::PlaceInCell` | yes | compose: image + table_cell_center |
| 2 |  | Remove Background | toggle | large | J P, E 1 | missing | disabled | `image_edit` 24→32/16, filled |
| 3 |  | Corrections | dropdown | large | J P, R | `picture_tools::PictureCorrections` (a gallery of Sharpen/Soften and Brightness/Contrast) | yes | compose: image + brightness_high |
| 4 |  | Color | dropdown | large | J P, I | `picture_tools::PictureColors` (a gallery of saturation, tone and recolours, Set Transparent Color) | yes | `color` 32/16 |
| 5 |  | Artistic Effects | dropdown | large | J P, X | `picture_tools::PictureArtisticEffects` (a gallery: None and Blur); the others missing | yes | `image_sparkle` 24→32/16 |
| 6 |  | Transparency | dropdown | large | J P, T | `picture_tools::PictureTransparency` (a gallery) | yes | compose: image + circle_half_fill |
| 7 |  | Compress Pictures... | button | small | J P, M | `picture_tools::CompressPictures` | yes | `resize_image` 20→16 |
| 8 |  | Change Picture | dropdown | small | J P, E 2 | menu: This Device (`picture_tools::ChangePictureFromFile`), From Clipboard (`ChangePictureFromClipboard`); From Stock Images, Online Sources and Icons missing | yes | `image_arrow_forward` 20→16 |
| 9 |  | Reset Picture | split | small | J P, Q | `picture_tools::ResetPicture`; menu: Reset Picture, Reset Picture & Size (`ResetPictureAndSize`) | yes | `image_arrow_counterclockwise` 20→16 |
| 10 | Picture Styles | Quick Styles | gallery | inline | J P, K | drawn as previews on the picture, `picture_tools::PictureStylesGallery` | yes | none (gallery of previews) |
| 11 |  | Picture Border | split | small | J P, S O | `shape_tools::ApplyShapeOutline`; menu: Outline Colors (`ShapeOutlineGallery`), Weight and Dashes (`SetShapeLine`); Sketched missing | yes | `image_border` 16 |
| 12 |  | Picture Effects | dropdown | small | J P, F | menu: Shadow, Reflection, Glow, Soft Edges (galleries of `picture_tools`); Preset, Bevel, 3-D Rotation missing | yes | `image_shadow` 20→16 |
| 13 |  | Picture Layout | dropdown | small | J P, C | missing | disabled | draw our own |
| 14 |  | Picture... | launcher | small | J P, O | `format_pane::FormatObjectOn`, the Format pane on Fill & Line | yes | `launcher` (ours, 16) |
| 15 | Accessibility | Alt Text | toggle | large | J P, A T | `access_pane::AltText` | yes | `image_alt_text` 24→32/16, filled |
| 16 | Arrange | Bring Forward | split | large | J P, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 17 |  | Send Backward | split | large | J P, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 18 |  | Selection Pane... | toggle | large | J P, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 19 |  | Align | dropdown | large | J P, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 20 |  | Group | dropdown | large | J P, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 21 |  | Rotate | dropdown | large | J P, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal | yes | `arrow_rotate_clockwise` 32/16 |
| 22 | Size | Crop | split | large | J P, V | `picture_tools::CropPicture`, on while a picture is cropped by hand; menu: Crop, Crop to Shape (`shape_tools::ChangeShapeGallery`), Aspect Ratio (`CropRatio`), Fill (`CropFill`), Fit (`CropFit`) | yes | `crop` 32/16 |
| 23 |  | Shape Height | spin | small | J P, H | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 24 |  | Shape Width | spin | small | J P, W | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 25 |  | Size and Properties... | launcher | small | J P, S Z | `format_pane::FormatObjectOn`, the Format pane on Size & Properties | yes | `launcher` (ours, 16) |

### Shape Format (contextual)

KeyTip J D. Shown while the selection is a shape, a text box, a line or a
group.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Insert Shapes | Shapes | gallery | inline | J D, S H | `shape_tools::ShapesGallery` | yes | `shapes` 32/16 |
| 2 |  | Edit Shape | dropdown | small | J D, E | menu: Change Shape (`shape_tools::ChangeShapeGallery`); Edit Points, Reroute Connectors missing | yes | `image_edit` 16 |
| 3 |  | Text Box | button | small | J D, X | `shape_tools::DrawTextBox` | yes | `textbox` 16 |
| 4 | Shape Styles | Quick Styles | gallery | inline | J D, S S | `shape_tools::ShapeStylesGallery`, the 42 looks of the theme; Presets and Other Theme Fills missing | yes | none (gallery of previews) |
| 5 |  | Shape Fill | split | small | J D, S F | `shape_tools::ApplyShapeFill` with the last colour; its arrow opens `ShapeFillGallery`; Picture, Gradient, Texture missing | yes | `color_fill` 16; accent: `color_fill_accent` |
| 6 |  | Shape Outline | split | small | J D, S O | `shape_tools::ApplyShapeOutline` with the last colour; menu: Outline Colors (`ShapeOutlineGallery`), Weight, Dashes, Arrows (`SetShapeLine`) | yes | `color_line` 16; accent: `color_line_accent` |
| 7 |  | Shape Effects | dropdown | small | J D, S E | menu: Shadow, Reflection, Glow, Soft Edges (the galleries of `picture_tools`); Preset, Bevel, 3-D Rotation missing | yes | `image_shadow` 20→16 |
| 8 |  | Format Object... | launcher | small | J D, O | `format_pane::FormatObjectOn`, the Format pane on Fill & Line | yes | `launcher` (ours, 16) |
| 9 | WordArt Styles | Quick Styles | gallery | inline | J D, Q | `picture_tools::WordArtStylesGallery`, the 20 styles and Clear WordArt; a button in the ribbon, as the shape styles are | yes | none (gallery of previews) |
| 10 |  | Text Fill | split | small | J D, T I | `shape_tools::ApplyShapeText` with the last colour; its arrow opens `ShapeTextGallery`; No Fill, Picture, Gradient, Texture missing | yes | `text_color` 16; accent: `text_color_accent` |
| 11 |  | Text Outline | split | small | J D, T O | `shape_tools::ApplyTextOutline` with the last colour; its arrow opens `TextOutlineGallery`; Weight, Dashes and Sketched missing (the first two are in the Format pane) | yes | `color_line` 16; accent: `color_line_accent` |
| 12 |  | Text Effects | dropdown | small | J D, T X | menu: Shadow, Reflection, Glow, Transform (galleries of `picture_tools`); Bevel, 3-D Rotation missing | yes | `text_effects` 20→16 |
| 13 |  | Format Text Effects... | launcher | small | J D, G | `format_pane::FormatObjectOn`, the Format pane on Text Fill & Outline | yes | `launcher` (ours, 16) |
| 14 | Accessibility | Alt Text | toggle | large | J D, A T | `access_pane::AltText` | yes | `image_alt_text` 24→32/16, filled |
| 15 | Arrange | Bring Forward | split | large | J D, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 16 |  | Send Backward | split | large | J D, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 17 |  | Selection Pane... | toggle | large | J D, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 18 |  | Align | dropdown | large | J D, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 19 |  | Group | dropdown | large | J D, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 20 |  | Rotate | dropdown | large | J D, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal; for shapes and pictures | yes | `arrow_rotate_clockwise` 32/16 |
| 21 | Size | Shape Height | spin | small | J D, H | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 22 |  | Shape Width | spin | small | J D, W | typed in the box, `GridState::size_drawings` | yes | none (field) |
| 23 |  | Size and Properties... | launcher | small | J D, S Z | `format_pane::FormatObjectOn`, the Format pane on Size & Properties | yes | `launcher` (ours, 16) |

### SmartArt Design (contextual)

KeyTip J S. Shown while a SmartArt diagram is selected; Excel selects it
when one is put in. Read from Excel's window with UI Automation on
2026-12-27, in a process of its own on a desktop of its own (names, kinds,
KeyTips, menus, and which controls are on for a diagram and for each of
its shapes). A click on the selected diagram selects the shape under it,
and Enter its first; the arrows go from shape to shape and Esc back to the
whole. Excel has Add Shape, the galleries, Text Pane, Right to Left and
Reset on for the whole diagram, and the rest for a shape alone: Add Bullet
in a layout that writes the lower levels in the shapes of the first,
Promote below the first level, Demote with a shape before it to go under,
Move Before and After with one on that side. A line written in another's
shape has no Add Shape. zcel's are on and off with them. The galleries
hold zcel's own five layouts and four styles, each drawn as a small
diagram; the bands are as wide as Excel's, which has more to show in them,
so that the tab folds where Excel's does. Excel shows a Format tab (J O)
beside this one, which zcel has not.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Create Graphic | Add Shape | split | small | J S, O | `smartart_design::AddSmartArtShape`; menu: Add Shape After, Before, Above, Below (`EditSmartArtShape { edit }`), the last two in a hierarchy alone; Add Assistant missing | yes | `add_square` 16 |
| 2 |  | Add Bullet | button | small | J S, B | `AddSmartArtBullet` | yes | `list` 16 |
| 3 |  | Text Pane | toggle | small | J S, X | `diagrams::EditSmartArt`, the dialog of Edit Text | yes | `panel_left` 16, filled |
| 4 |  | Promote | button | small | J S, P | `EditSmartArtShape { Promote }` | yes | `text_indent_decrease` 16 |
| 5 |  | Demote | button | small | J S, D | `EditSmartArtShape { Demote }` | yes | `text_indent_increase` 16 |
| 6 |  | Right to Left | toggle | small | J S, R | `diagrams::DesignSmartArt { RightToLeft }` | yes | `arrow_swap` 16 |
| 7 |  | Move Before | button | small | J S, M | `EditSmartArtShape { MoveUp }` | yes | `arrow_up` 16 |
| 8 |  | Move After | button | small | J S, A | `EditSmartArtShape { MoveDown }` | yes | `arrow_down` 16 |
| 9 |  | Layout | dropdown | small | J S, G | missing (Excel has it on for organisation charts alone) | disabled | `flowchart` 16 |
| 10 | Layouts | Change Layout | gallery | inline | J S, L | `smartart_design::SmartArtLayouts` (its gallery, in the ribbon) | yes | `smartart` (ours, 32/16), when folded to a button |
| 11 | SmartArt Styles | Change Colors | dropdown | large | J S, C | menu: zcel's 14 sets of the theme's colours (`DesignSmartArt { Colors }`); Recolor Pictures in SmartArt Graphic missing | yes | `color` 32/16 |
| 12 |  | Quick Styles | gallery | inline | J S, S | `smartart_design::SmartArtStyles` (its gallery, in the ribbon) | yes | `paint_brush` 32/16, when folded to a button |
| 13 | Reset | Reset Graphic | button | large | J S, E | `DesignSmartArt { Reset }` | yes | `arrow_reset` 32 |
| 14 |  | Convert to Shapes | button | large | J S, T | missing | disabled | `shapes` 32 |

### Slicer (contextual)

KeyTip J O. Shown while the selection is a slicer. Read with UI
Automation from Excel's tab, narrowed 20 points at a time.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Slicer | Slicer Caption | textbox | small | J O, T | the selected slicer's caption, typed in | yes | none (field) |
| 2 |  | Slicer Settings... | button | small | J O, E | `slicers::SlicerSettingsDialog` | yes | `slicer` (ours, 16) |
| 3 |  | Report Connections... | button | large | J O, I | `slicers::ReportConnections` | yes | `table_settings` 28→32/16 |
| 4 | Slicer Styles | Quick Styles | gallery | inline | J O, Q | `slicers::SlicerStyles` | yes | none (gallery of previews) |
| 5 | Arrange | Bring Forward | split | large | J O, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 6 |  | Send Backward | split | large | J O, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 7 |  | Selection Pane... | toggle | large | J O, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 8 |  | Align | dropdown | large | J O, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 9 |  | Group | dropdown | large | J O, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 10 |  | Rotate | dropdown | large | J O, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal; for shapes and pictures | yes | `arrow_rotate_clockwise` 32/16 |
| 11 | Buttons | Columns | spin | small | J O, C | typed in or stepped | yes | none (field) |
| 12 |  | Height | spin | small | J O, G | typed in or stepped | yes | none (field) |
| 13 |  | Width | spin | small | J O, D | typed in or stepped; widens the slicer | yes | none (field) |
| 14 | Size | Shape Height | spin | small | J O, H | typed in or stepped | yes | none (field) |
| 15 |  | Shape Width | spin | small | J O, W | typed in or stepped | yes | none (field) |
| 16 |  | Size and Properties... | launcher | small | J O, S Z | `format_pane::FormatObjectOn`, the Format pane on Size & Properties | yes | `launcher` (ours, 16) |

### Timeline (contextual)

KeyTip J L. Shown while the selection is a timeline. Read with UI
Automation from Excel's tab, narrowed 20 points at a time.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Timeline | Timeline Caption | textbox | small | J L, T | the selected timeline's caption, typed in | yes | none (field) |
| 2 |  | Report Connections... | button | large | J L, I | `slicers::ReportConnections` | yes | `table_settings` 28→32/16 |
| 3 | Timeline Styles | Quick Styles | gallery | inline | J L, Q | `timelines::TimelineStyles` | yes | none (gallery of previews) |
| 4 | Arrange | Bring Forward | split | large | J L, A F | `shape_tools::BringForward`; menu: Bring Forward, Bring to Front (`drawings::BringToFront`) | yes | `arrow_up` 32/16 |
| 5 |  | Send Backward | split | large | J L, A E | `shape_tools::SendBackward`; menu: Send Backward, Send to Back (`drawings::SendToBack`) | yes | `arrow_down` 32/16 |
| 6 |  | Selection Pane... | toggle | large | J L, A P | `selection_pane::ToggleSelectionPane`; toggled while the pane is open | yes | `panel_right` 32/16, filled |
| 7 |  | Align | dropdown | large | J L, A A | menu: Align Left, Center, Right, Top, Middle, Bottom, Distribute Horizontally and Vertically (`shape_tools::AlignDrawings`), Snap to Grid (`ToggleSnapToGrid`), Snap to Shape (`ToggleSnapToShape`), View Gridlines (`ToggleGridlines`) | yes | `align_left` 32/16 |
| 8 |  | Group | dropdown | large | J L, A G | menu: Group (`shape_tools::GroupDrawings`), Regroup (`RegroupDrawings`), Ungroup (`UngroupDrawings`) | yes | `group` 24→32/20→16 |
| 9 |  | Rotate | dropdown | large | J L, A Y | menu: Rotate Right 90°, Left 90° (`shape_tools::TurnShapes`), Flip Vertical, Flip Horizontal; for shapes only | yes | `arrow_rotate_clockwise` 32/16 |
| 10 | Size | Shape Height | spin | small | J L, H | typed in or stepped | yes | none (field) |
| 11 |  | Shape Width | spin | small | J L, W | typed in or stepped | yes | none (field) |
| 12 |  | Size and Properties... | launcher | small | J L, S Z | `format_pane::FormatObjectOn`, the Format pane on Size & Properties | yes | `launcher` (ours, 16) |
| 13 | Show | Header | checkbox | small | J L, S H | `timelines::ToggleTimelineHeader` | yes | none (check box) |
| 14 |  | Selection Label | checkbox | small | J L, S S | `timelines::ToggleTimelineLabel` | yes | none (check box) |
| 15 |  | Scrollbar | checkbox | small | J L, S B | `timelines::ToggleTimelineScrollbar` | yes | none (check box) |
| 16 |  | Time Level | checkbox | small | J L, S L | `timelines::ToggleTimelineLevel` | yes | none (check box) |

### Sparkline (contextual)

KeyTip J D. Shown while the selection is a cell with a sparkline.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Sparkline | Edit Data | split | large | J D, D | `sparkline_edit::EditSparklineData`; menu: Edit Group Location & Data (`EditSparklineData`), Edit Single Sparkline's Data (`EditSingleSparklineData`), Hidden & Empty Cells (`sparkline_dialog::SparklineOptions`) | yes | compose: data_line + edit |
| 2 | Type | Line | toggle | large | J D, L | `SetSparklineKind { Line }` (new, R2; the kind is on `SparklineOptions` today); toggled for the group's kind | yes | `data_line` 32/16, filled |
| 3 |  | Column | toggle | large | J D, O | `SetSparklineKind { Column }` (new, R2) | yes | `data_bar_vertical` 32/16, filled |
| 4 |  | Win/Loss | toggle | large | J D, W | `SetSparklineKind { WinLoss }` (new, R2) | yes | draw our own |
| 5 | Show | High Point | checkbox | small | J D, H | `ToggleSparklinePoint { High }` (new, R2; on `SparklineOptions` today) | yes | none (check box) |
| 6 |  | Low Point | checkbox | small | J D, P | `ToggleSparklinePoint { Low }` (new, R2) | yes | none (check box) |
| 7 |  | Negative Points | checkbox | small | J D, N | `ToggleSparklinePoint { Negative }` (new, R2) | yes | none (check box) |
| 8 |  | First Point | checkbox | small | J D, F | `ToggleSparklinePoint { First }` (new, R2) | yes | none (check box) |
| 9 |  | Last Point | checkbox | small | J D, S | `ToggleSparklinePoint { Last }` (new, R2) | yes | none (check box) |
| 10 |  | Markers | checkbox | small | J D, M | `ToggleSparklinePoint { Markers }` (new, R2) | yes | none (check box) |
| 11 | Style | Sparkline Style | gallery | inline | J D, E | `sparkline_edit::SparklineStyles` (its gallery, in the ribbon) | yes | none (gallery of previews) |
| 12 |  | Sparkline Color | split | small | J D, R | `sparkline_dialog::SparklineOptions` (colours are on it) | yes | `color_line` 16; accent: `color_line_accent` in the colour |
| 13 |  | Marker Color | dropdown | small | J D, T | `sparkline_dialog::SparklineOptions` | yes | `color_fill` 16; accent: `color_fill_accent` in the colour |
| 14 | Group | Axis | dropdown | large | J D, A | `sparkline_dialog::SparklineOptions` (value and date axis are on it) | yes | draw our own |
| 15 |  | Group | button | small | J D, G | `sparkline_edit::GroupSparklines` | yes | `group` 20→16 |
| 16 |  | Ungroup | button | small | J D, U | `sparkline_edit::UngroupSparklines` | yes | `group_dismiss` 20→16 |
| 17 |  | Clear | split | small | J D, C | `drawings::ClearSparklines`; menu: Clear Selected Sparklines, Clear Selected Sparkline Groups (`sparkline_edit::ClearSparklineGroups`) | yes | `eraser` 20→16 |

### Header & Footer (contextual)

KeyTip J H. Shown while a header or footer is typed in Page Layout view;
Excel selects it when the typing starts. Read from Excel's window with
UI Automation on 2026-12-24 (names, kinds and KeyTips).

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Header & Footer | Header | dropdown | large | J H, H | menu: the ready-made headers (`page_layout::SetHeaderPreset`), Excel's list without the ones that name the user | yes | `document_header_footer` 32/16 |
| 2 |  | Footer | dropdown | large | J H, O | menu: the ready-made footers (`SetHeaderPreset`) | yes | `document_header_footer` 32/16 |
| 3 | Header & Footer Elements | Page Number | button | large | J H, P | `InsertHeaderElement { Page }` | yes | `number_symbol` 32/16 |
| 4 |  | Number of Pages | button | large | J H, U | `InsertHeaderElement { Pages }` | yes | `document_page_break` 32/16 |
| 5 |  | Current Date | button | large | J H, D | `InsertHeaderElement { Date }` | yes | `calendar_clock` 32/16 |
| 6 |  | Current Time | button | large | J H, R | `InsertHeaderElement { Time }` | yes | `calendar_clock` 32/16 |
| 7 |  | File Path | button | large | J H, T | `InsertHeaderElement { Path }` | yes | `link` 32/16 |
| 8 |  | File Name | button | large | J H, N | `InsertHeaderElement { File }` | yes | `document_text` 32/16 |
| 9 |  | Sheet Name | button | large | J H, S | `InsertHeaderElement { Tab }` | yes | `table_simple` 32/16 |
| 10 |  | Picture | button | large | J H, I | `header_picture::InsertHeaderPicture` | yes | `image` 32/16 |
| 11 |  | Format Picture | button | large | J H, C | `header_picture::FormatHeaderPicture`; enabled when the section typed in shows a picture | yes | `image_edit` 32/16 |
| 12 | Navigation | Go to Header | button | large | J H, E | `GoToHeader`; enabled in a footer | yes | `arrow_up` 32/16 |
| 13 |  | Go to Footer | button | large | J H, G | `GoToFooter`; enabled in a header | yes | `arrow_down` 32/16 |
| 14 | Options | Different First Page | checkbox | small | J H, F | `ToggleHeaderOption { DifferentFirst }` | yes | none (check box) |
| 15 |  | Different Odd & Even Pages | checkbox | small | J H, V | `ToggleHeaderOption { DifferentOddEven }` | yes | none (check box) |
| 16 |  | Scale with Document | checkbox (on) | small | J H, A | `ToggleHeaderOption { ScaleWithDocument }` | yes | none (check box) |
| 17 |  | Align with Page Margins | checkbox (on) | small | J H, L | `ToggleHeaderOption { AlignWithMargins }` | yes | none (check box) |

### Equation (contextual)

KeyTip J E. Shown while the caret is in an equation of a shape's text;
Excel selects it when an equation is put in. Read from Excel's window
with UI Automation on 2026-12-25, in a process of its own on a desktop
of its own (names, kinds, KeyTips, and every entry of every gallery with
what it puts in: `tools/excel_equation/`). Folded, the groups' KeyTips
are Z T, Z 1 and Z U, read the same way. The galleries hold Excel's entries under Excel's names,
each drawn by zcel's own layout of the equation it puts in
(`zcel_core::math::gallery`); an entry is put in where the caret is, and
what is selected goes into its first empty place. How the tab folds is
the ribbon sweep's table of the Equation tab, and which controls are
large at which width was read at 24 widths: in Conversions the two of
LaTeX always, in Structures all, then the first five, then the first two.
Excel has every control of the tab enabled.

| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Tools | Equation | dropdown | small | J E, E | `equation::EquationGallery { BuiltIn }`: the nine built-in equations, each drawn by zcel | yes | `math_formula` 32/16 |
| 2 |  | Ink Equation | button | small | J E, K | missing (no ink) | disabled | `math_symbols` 32/16 |
| 3 | Conversions | LaTeX to Math | button | large | J E, J | missing | disabled | `arrow_swap` 32/16 |
| 4 |  | Math to LaTeX | button | large | J E, H | missing | disabled | `arrow_swap` 32/16 |
| 5 |  | Professional | button | small | J E, P | `equation::EquationProfessional`: builds the whole equation up | yes | drawn: `zcel_equation_professional` |
| 6 |  | Linear | button | small | J E, L | `equation::EquationLinear`: the whole equation on one line | yes | drawn: `zcel_equation_linear` |
| 7 |  | Normal Text | toggle | small | J E, N | `equation::EquationNormalText`: the selected letters; with nothing selected it is disabled, where Excel's sets what is typed next | yes | drawn: `zcel_equation_normal_text` |
| 8 |  | Equation Options... | launcher | small | J E, T | missing | disabled | `launcher` 16 |
| 9 | Symbols | Equation Symbols | gallery | inline | J E, Q | `equation::EquationGallery { Symbols }`; the first rows of the set chosen, in the ribbon; the sets are chosen in the gallery opened | yes | none (gallery of signs) |
| 10 | Structures | Fraction | dropdown | large | J E, F | `equation::EquationGallery { Structures(0) }` | yes | drawn: `zcel_equation_fraction` |
| 11 |  | Script | dropdown | large | J E, S | `equation::EquationGallery { Structures(1) }` | yes | drawn: `zcel_equation_script` |
| 12 |  | Radical | dropdown | large | J E, R | `equation::EquationGallery { Structures(2) }` | yes | drawn: `zcel_equation_radical` |
| 13 |  | Integral | dropdown | large | J E, I | `equation::EquationGallery { Structures(3) }` | yes | drawn: `zcel_equation_integral` |
| 14 |  | Large Operator | dropdown | large | J E, G | `equation::EquationGallery { Structures(4) }` | yes | drawn: `zcel_equation_large_operator` |
| 15 |  | Bracket | dropdown | large | J E, B | `equation::EquationGallery { Structures(5) }` | yes | drawn: `zcel_equation_bracket` |
| 16 |  | Function | dropdown | large | J E, U | `equation::EquationGallery { Structures(6) }` | yes | drawn: `zcel_equation_function` |
| 17 |  | Accent | dropdown | large | J E, A | `equation::EquationGallery { Structures(7) }` | yes | drawn: `zcel_equation_accent` |
| 18 |  | Limit and Log | dropdown | large | J E, M | `equation::EquationGallery { Structures(8) }` | yes | drawn: `zcel_equation_limit` |
| 19 |  | Operator | dropdown | large | J E, O | `equation::EquationGallery { Structures(9) }` | yes | drawn: `zcel_equation_operator` |
| 20 |  | Matrix | dropdown | large | J E, X | `equation::EquationGallery { Structures(10) }` | yes | drawn: `zcel_equation_matrix` |

## Build pieces

In order. Pieces on the same line of "After" can run at the same time:
their files do not overlap. Each ends with its exit test passing and the
gate green.

| Piece | Size | After | Files | What | Exit test |
| --- | --- | --- | --- | --- | --- |
| R1 Icons | S | none | `assets/icons/fluent/` (the 241 files, `LICENSE`, `SOURCE`), `assets/icons/zcel/` (the launcher and the 45 other files zcel composes or draws for commands it runs), `tools/icons/`, `crates/zcel/src/icons.rs`, `crates/zcel/src/main.rs`, `README.md` | The asset source, registered; the Fluent files named in the mapping table; the licence recorded three ways | A unit test loads every file through `Assets::load`, checks that it is an `<svg>` with a square view box whose only colour is `#212121` (so the theme colour applies), and that the table and `assets/icons/` list the same files; GPUI's renderer draws pixels from every file; a headless window lays out `svg().path(...)` of one icon (it paints none there: the test application has no asset source) |
| R2 Small actions | S | none | `workbook/format_cells.rs`, `workbook/print.rs`, `workbook/sparkline_edit.rs`, `workbook.rs` (registration only) | `FormatCellsOn { page }` (Number, Alignment, Font, Border, Fill, Protection) opening Format Cells at a page; `PageSetupOn { page }` (Page, Margins, Header/Footer, Sheet) likewise; `SetSparklineKind { kind }` (Line, Column, Win/Loss) and `ToggleSparklinePoint { point }` (High, Low, Negative, First, Last, Markers) on the selected sparkline group, undoable, as the Sparkline dialog does | `GridState` tests for the two sparkline actions (kind and points change, undo restores); headless tests that the two dialogs open at the asked page |
| R3 Model, content and facts | M | R1 | `crates/zcel/src/ribbon.rs`, `ribbon/model.rs`, `ribbon/content.rs`, `ribbon/content/`, `ribbon/facts.rs`, `ribbon/steps.rs`, `workbook/ribbon_actions.rs` | The types; all tabs, groups and controls of the mapping table that are shown or disabled, with KeyTips, icons, actions, menus and state functions; `Facts::read` | The content and facts tests under "Testing without a window" |
| R4 Folding | M | R3 | `ribbon/fold.rs`, `ribbon/fold/measured.rs` | `Metrics`, `Measure`, `group_width`, `layout_group`, `stages`, `fit`; the credit to OpenSheet in its module comment | The fold tests, including the regression against the measured tables |
| R5 Drawing, and the toolbar and menu bar replaced | L | R4 | `workbook/ribbon_view.rs` (new), `workbook.rs`, `workbook/toolbar.rs` (deleted), `workbook/menu.rs`, `workbook/names.rs`, `workbook/windows.rs`, `workbook/a11y_shell.rs` (`access_key`), `docs/shortcuts.md` (regenerated), `CHANGELOG.md` | The tab strip, File's interim menu, every control kind, folded groups and their popups, tooltips, the launcher, disabled controls; the toolbar and the in-window menu bar go on Windows and Linux; accessibility as in the table above | A headless test reads the `Access` frame: the tab list with Home selected, Home's groups in order, Bold as a toggle that turns on after `ToggleBold`, Format Painter disabled with its description; another narrows the window and finds Clipboard folded at 700 px (with Excel's frame zcel's Home, which has no Add-ins group, folds it at about 724 px of window; Excel at 773 to 787). Run by hand on Windows: Narrator reads Home, Bold, toggled |
| R6 Contextual tabs | M | R5 | `ribbon/tabs.rs` (new: selected tab, remembered tab, contexts), `workbook/ribbon_view.rs` | Contextual tabs shown and hidden from `Facts::contexts()`, Excel's return-to-previous rule, the switch after inserting a table or chart, the coloured label of a contextual tab | `ribbon/tabs.rs` unit tests of the rules; a headless test selects a table cell and finds Table Design, selects outside and finds it gone with the previous tab selected |
| R7 KeyTips | M | R5; can start with R6 | `ribbon/keytips.rs`, `workbook/menu.rs` (routing), `workbook/ribbon_view.rs` (badges) | The state machine, the routing of Alt, F10 and Escape, the badges | `keytips.rs` unit tests; a headless test sends Alt, H, 1 and finds the active cell bold |
| R8 Display modes | M | R5 | `ribbon/display.rs`, `workbook/ribbon_view.rs`, `workbook/settings.rs` | Always show, Show tabs only (with the band over the grid), Ctrl+F1, double-click on a tab, the Ribbon Display Options menu, the saved setting | `display.rs` unit tests of the mode switches; a headless test presses Ctrl+F1 and finds the grid's top moved up by the band's height and the tab list still present |
| R9 Keyboard and screen reader pass | M | R7, R8 | `workbook/ribbon_view.rs`, `workbook/a11y_shell.rs` | Arrow keys and Tab along the ribbon after Alt, F6 to the ribbon, the focus claims, checked with Narrator and Orca | Headless tests of the arrow-key moves; recorded in the roadmap: Narrator on Windows and Orca on Linux reach every control of Home and run Bold |

Icons zcel composes or draws come with the piece that makes their
control work, not before (a missing command is drawn disabled with its
label alone until then, `Icon::None` in the content). R1 made those of
the commands zcel runs now: `tools/icons/compose.py` composes two
Fluent icons into one, and the rest are drawn as strokes.

R1 to R4 are done (2026-12-14). What R5 starts from that this file does
not say elsewhere: `main.rs` allows dead code in `mod ribbon` and
`icons.rs` on a few items, and `state/sparklines.rs` on
`SparklinePoint`'s variants, until the view uses them, and R5 takes
those allowances away; `workbook/toolbar.rs` has a copy of the number
format list and label that `ribbon/facts.rs` and `ribbon_actions.rs`
now hold, and goes with the toolbar.

R5 and R8 are done (2026-12-14), R8 before R6 and R7. As built, where
it differs from or adds to the above:

- **Files.** `workbook/ribbon_view.rs` draws the strip, the band and
  the folded group's popup and holds the ribbon's keys;
  `ribbon/display.rs` holds the display modes, free of GPUI. The edit
  to the window's layout in `workbook.rs` is two lines
  (`render_ribbon`, `render_ribbon_popups`). The ribbon records where
  it is drawn, so what is drawn above it (the title bar) needs no
  change here.
- **One press path.** Every part is an `Item` (`File`, `Tab(id)`,
  `Control(id)`, `Launcher(group)`, `Folded(group)`, `Options`), and
  the mouse, the keyboard and a screen reader's action all go through
  `Workbook::ribbon_press(item, half)`. `ribbon_frame` gives a frame's
  facts, tabs, `fit` layout and tab positions; `find_control` gives a
  part's rectangle in the window. KeyTip badges (R7) can be placed from
  those.
- **Shared controls.** The parts are `workbook/controls.rs`'s button,
  split button, combo box, check mark and tooltip. Their sizes are the
  dialogs', which differ from the ribbon's measured ones in places: a
  split button's arrow half is 12 px (15 in the ribbon, 24 when it is
  alone in its column), a combo box's arrow part 16 (13), the check box
  14 (13). The tooltip is plain text: the name with its shortcut, then
  what the command does.
- **Keys until R7 and R9.** F10 and Alt alone, where there is no menu
  bar, run `FocusRibbon`; F6 and Shift+F6 reach the ribbon as a pane
  of `workbook/shell_keys.rs` (grid, status bar, title bar, ribbon); Alt with a tab's one-letter KeyTip
  goes to that tab (`ribbon_alt_letter`), Alt+F opens File. The stops
  are File, the tabs, the selected tab's controls in the order of the
  model (a split button is one stop: Enter runs it, Down opens its
  menu), launchers after their group's controls, and Ribbon Display
  Options. A shortcut with Ctrl takes the keyboard back to the grid and
  runs. `RootFocus::Ribbon` tells a screen reader the part with the
  keyboard. R7 replaces `ribbon_alt_letter` and the Alt binding with
  the KeyTip state machine; `Access::access_key` is already set on
  every part.
- **The menu bar.** `wants_menu_bar()` is true only with `ZCEL_MENU_BAR`
  (tests set `menu::shown_in_tests`). `menu.rs` keeps its dropdown code
  and keys. A test (`every_command_of_the_menu_bar_is_still_within_reach`)
  walks the menu bar's actions; five stay off the ribbon by its list
  `ELSEWHERE`: Reply to, Edit and Resolve a comment (the cell menu) and
  a PivotTable's Convert to Values and Value Field Settings (its cell
  menu). To pass it, Clear Validation, Open Link, Remove Link, the four
  shifts of Insert Cells and Delete Cells and Duplicate Sheet went into
  the menus of Data Validation, Link, Insert, Delete and Format.
- **Search and the system's title bar.** The title bar's search box
  lists the ribbon's commands (`ribbon_command_menus`: a menu a group,
  named "Tab > Group", then File and Ribbon Display Options; missing
  commands left out) unless the menu bar is drawn. With
  `ZCEL_SYSTEM_TITLE_BAR` the box goes at the right end of the tab
  strip (`ribbon_strip_room`).
- **Contrast themes.** The colours come from the theme; the card,
  which a shadow tells from the window elsewhere, has an outline.
- **Contextual tabs.** They are drawn when `content::tabs_for` yields
  them; the rules are under "Contextual tabs, as built".
- **Display modes.** The mode is each window's, saved under `ribbon` in
  the settings and adopted by the other open windows. Full-screen mode
  also makes the window full screen. With the band over the grid, a
  command run, Escape, a press on the selected tab or a press on the
  grid puts it away.
- **Tests.** The headless window's font is not Segoe UI, so the fold
  test checks that the window follows `fit` and that what is drawn fits
  the card, not the 700 px of the exit test above; the widths are
  `fold`'s tests'. In a real window at 175% Home folds Clipboard between
  641 and 645 px of window frame, that is between 595 and 599 px of
  room for the groups (the frame less the card's margins, the options
  button and the slack), where `fold`'s tests put it at about 593.
- **For pictures.** `ZCEL_RIBBON_TAB=<tab id>` starts on a tab
  (debugging only, like `ZCEL_PAGE_SETUP`).

R6, R7 and R9 are done (2026-12-14), with the leftovers of R5. As
built:

### Contextual tabs, as built

`ribbon/tabs.rs` holds the selected tab (`Tabs`), free of GPUI;
`RibbonUi::tabs` is the window's. Each frame `render_ribbon` gives it
the selection's contexts and `Facts::objects`, the counts of tables,
PivotTables, charts, pictures and the sheet's sparkline groups. The
rules were tried in Excel 365 for Windows on its own instance, with
`Range.Select` and `Shape.Select` through COM, with real clicks, and
with the Insert tab's buttons through UI Automation:

| What happens | Excel | zcel |
| --- | --- | --- |
| The selection enters a table, PivotTable, chart, picture or sparkline | Its tabs are offered; the selected tab stays (from Home and from Data) | The same |
| The selected contextual tab's context goes | Home is selected, also when Data or Insert was selected before the contextual tab. (Excel does this a moment after the selection changes.) | The same, in the same frame |
| The selection comes back | The tab is offered; Home stays | The same |
| Another context replaces it (Table Design selected, then a chart is selected) | Home | The same |
| The context stays while another comes or goes (Table Design selected, then a sparkline's cell inside the table; PivotTable Analyze or Design selected, then another PivotTable) | The contextual tab stays | The same |
| A main tab chosen while in the context | Stays through leaving and coming back | The same |
| Insert > Table, Recommended Charts, PivotTable, Sparklines > Line, each confirmed | Table Design, Chart Design, PivotTable Analyze, Sparkline selected | The first tab of the context is selected when a frame finds more of that kind than the frame before and the selection in its context. So it also happens when the thing is made another way (Ctrl+T, a paste, Undo of a deletion) |
| A SmartArt diagram inserted | SmartArt Design selected | The same, by that rule |
| A picture inserted | Not tried through Excel's file dialog | Picture Format, by the same rule |
| A double click on a chart or picture | Chart Design, Picture Format (and Excel's Format pane opens) | The same tab (`ribbon_opened_drawing`); a chart's dialog opens as before |
| A double click in a table, on a sparkline's cell, in a PivotTable | The cell is edited or the PivotTable's detail asked for; the tab stays | The same |
| Which tabs | Table: Table Design. PivotTable: PivotTable Analyze, Design. Chart: Chart Design, Format. Picture: Picture Format. SmartArt: SmartArt Design (and Format, which zcel has not). Sparkline: Sparkline. A sparkline's cell in a table: Table Design and Sparkline. A chart selected while the active cell is in a table: the chart's only | The same, from `Facts::contexts` |

The label of a contextual tab is in the brand colour. Excel puts the
tabs of a context under a group named "Table Tools", "Chart Tools" and
so on in UI Automation; zcel's are plain tabs of the tab list.
`ZCEL_RIBBON_CONTEXTS=table,pivot,chart,picture,sparkline` shows
contextual tabs without a selection, for pictures and the walk below.

### KeyTips, as built

`ribbon/keytips.rs` is the state machine, free of GPUI: `KeyTips` is a
level (`Tabs`, `Commands`, `Popup(group)`) and the keys typed of a
KeyTip of several; `key` takes a key and the list of tips shown and
answers `Handled`, `Press(target)`, `Back(level)`, `Closed` or
`Navigate`. `ribbon_view.rs` builds the list each time from the frame
(`key_tips`), draws the badges in a layer over the window
(`render_key_tips`) and carries out the answer (`key_tip_key`). Keys
arrive through `menu.rs`'s `intercept_keystrokes`, so no text field or
cell sees a key the badges take. KeyTips are not offered on macOS,
which has no Alt convention for them.

What was tried in Excel 365 (16.0.20625, light theme, at 175%) and what
zcel does:

| | Excel | zcel |
| --- | --- | --- |
| Alt alone, F10 | Badges on File, the tabs and the title bar's buttons (AutoSave 1, Save 2, Undo 3, Redo 4, the file name B, Search Q, the account, Comments, Share, Ribbon Display Options ZR) | Badges on File, the tabs and the Quick Access buttons zcel has: Save 1, Undo 2, Redo 3 |
| F6 to the ribbon | The keyboard on the selected tab, the same badges shown | The same |
| A tab's letter | The tab is selected, the first badges go and the commands' show (47 on Home) | The same; ZR is among the commands' badges, the button being in the band |
| A KeyTip of two keys | The first key narrows the badges to those that begin with it | The same |
| A dimmed badge's keys | Nothing | Nothing |
| Escape | Commands' badges, then the tabs' with the keyboard on the tab, then the grid | The same |
| An arrow key or Tab | The badges go and the key moves along the ribbon | The same |
| A menu's KeyTip (Alt, H, B) | The menu opens with its first item current and badges on its items; Escape closes it and shows the commands' badges again | The menu opens and its items' access letters are underlined and choose (`menu.rs`); Escape as in Excel (`tip_menu`). zcel's letters are the menus' own, not Excel's badges |
| A folded group's KeyTip | The group opens with its commands' badges | The same (`Level::Popup`) |
| Alt with a tab's letter held (Alt+W) | As Alt then the letter | The same |
| Alt+E, Alt+D, Alt+I, Alt+O, Alt+T, Alt+V | A box at the top, "Office access key: ALT, E," and a line asking for the rest of the old menu's keys; no badges; the keys then run the Excel 2003 command | The same box for E, D, I, O and T, and the sequences of `keytips::LEGACY`. Tried in Excel: E S, E A A, D S, D F F, I R, O E, T O (Options); V Z opens a Zoom dialog zcel lacks and is left out |
| Alt, F | The backstage view opens with a badge on each item of its navigation; the letter shows the page or runs the command | The same, with Excel's letters for the items zcel has (H, N, O, I, S, A, P, E, C, T; `RibbonUi::file_tips`, `backstage_nav_places`). Alt in the view shows them again; Escape puts them away. Where Excel draws them on an item was not measured: zcel's begin 24 px in, at the item's middle |
| While a cell is edited | Alt shows the badges; Alt, H, 1 turns Bold on and the entry goes on; a tab can be changed | The same |
| What an entry leaves enabled | Text: Cut, Copy, the font controls, Font Color, the Font launcher, Format, AutoSum, Clear, Find & Select; Insert's Symbol; Sheet Options' check boxes; Formulas' AutoSum and Use in Formula; a few of Review and View. A formula: no font controls but Font Color, and Formulas' function library | Cut, Copy, Paste and, for text, the font controls and the Font launcher. The rest is disabled until its command is known to be safe in an entry |

The badge is Excel's, measured from its own badge windows: a square box
of `#525252` without border, 19 px high, as wide as its keys and 4.5 px
each side but at least 15, keys in white 12 px Segoe UI, `#D4D4D4` on a
command that cannot be chosen. The colours are the theme's
(`key_tip_bg`, `key_tip_fg`, `key_tip_fg_disabled`: grey 32, white and
grey 84, `#D6D6D6`, the ramp's nearest; a contrast theme draws the
window's text colour under its background colour). Excel's badges do not stand on their
controls' rows but on three lines across the band: one centred on the
controls' upper edge, one on the band's middle, one centred 1.7 px
under their lower edge. Controls in three rows take the three lines and
those in two rows the first and last. A large control's badge is
centred under it on the last line; a small control's begins 12 px into
the control, a combo box's at the middle of the box; a launcher's hangs
centred under the launcher; a tab's is centred and begins 4 px above
the tab's lower edge; a title bar button's begins at the button's
middle (`badge_place`, `rows_span`). Looked at in a debug build at 175%
on each of the 14 tabs in light, and on Home and the tabs' level in
dark.

`ZCEL_RIBBON_KEYTIPS=tabs` or `commands` starts with the badges shown,
for pictures.

### Keyboard and screen readers, as built

Every tab of a debug build was walked over UI Automation by script
(`tools/excel_ribbon/walk_zcel.ps1`, one row an element: control type,
name, enabled, focusable, access key, accelerator, help text and
patterns) and compared with the same walk of Excel's ribbon at 2,000 px
(`tools/excel_ribbon/compare.py`), control by control under each
group's name. Of the controls zcel draws, 266 have Excel's kind and
name on the 14 tabs; the 172 only Excel has are the groups and controls
the mapping table leaves out. The differences, by control type:

| Control | Excel | zcel | Kept or changed |
| --- | --- | --- | --- |
| Tab list | Tab "Ribbon Tabs", tab items with SelectionItem | The same | Same |
| Contextual tab | A tab item under a group "Table Tools", "Chart Tools", ... | A tab item of the tab list | Kept: the group is the coloured band Excel no longer draws |
| File | Button "File Tab", Invoke | Button "File Tab", ExpandCollapse: collapsed, or expanded while the backstage view shows; no menu popup | Kept: the state says the view is open |
| Band | Pane "Lower Ribbon", then a group named after the tab | Pane named after the tab | Kept |
| Group | Group with the group's name | The same | Same |
| Button | Button, Invoke | The same | Same |
| Toggle button | Button, Toggle | The same. A toggle zcel lacks said nothing of its state and read as a plain button | Changed: it reads off |
| Split button | SplitButton, Invoke and ExpandCollapse, holding a button named for what it runs and a menu item "More Options" | Group with the control's name, holding the button and a button "More Options" with ExpandCollapse | Kept: accesskit has no split button role |
| Dropdown | MenuItem or Button, ExpandCollapse | Button, ExpandCollapse | Kept |
| Combo box | ComboBox with ExpandCollapse and Value, holding an Edit and a button "Open" | ComboBox with ExpandCollapse and Value; the value is the typed text while it is edited | Kept |
| Spin box (Page Layout's Scale) | Spinner | ComboBox, disabled | zcel lacks the command |
| Check box | CheckBox, Toggle. Sheet Options' four are "View" and "Print" under groups "Gridlines" and "Headings" | CheckBox, Toggle; the four are "Gridlines View", "Gridlines Print", "Headings View", "Headings Print" | Kept: the name says it without the group |
| Gallery | Group with the gallery's name, holding a data grid of list items (SelectionItem, Invoke) and a button with the name that opens it | List with the gallery's name, holding list items for the styles shown (SelectionItem, their place of how many) and the button | Changed: the button was "More" and has the gallery's name |
| Launcher | Button named for its dialog ("Office Clipboard...") | The same name without the dots | Kept |
| Ribbon Display Options | Menu item beside the band | Button with ExpandCollapse inside the band's pane | Kept |
| Disabled control | IsEnabled false | The same. Its description says "Not available in zcel yet." where zcel lacks the command | zcel's own |
| Access key | "Alt, H, 1" | Set on every part in zcel's tree and not passed on by accesskit 0.34 | accesskit's |
| Accelerator | "Ctrl+B" | The same limit | accesskit's |
| Keyboard focusable | True on each control | False: the window keeps one focus and names the part with the keys as the focused element | Kept |
| Help text | Empty | Empty (the description goes to UIA's FullDescription) | Same |

Where the two walks differ on a control's enabled state, zcel lacks
the command (Format Painter, the vertical alignments) or the walk had
no table, chart or sparkline selected behind the forced contextual
tabs.

By keyboard: File, the tabs, each control, each launcher, Ribbon
Display Options and the Quick Access buttons are stops or have a
KeyTip. A split button is one stop: Enter or Space runs its main half
and Down opens its menu. A combo box is one stop: Enter edits it and
Down opens its list. A gallery is one stop that
opens the whole gallery, where the arrows choose; the styles shown in
the band are pressed with the pointer or a screen reader's action. With
only the tabs shown, a tab's commands come over the grid and are walked
the same way; a folded group's popup keeps the keys among its controls
until Escape. After a command the grid has the keyboard again (tests:
`the_keyboard_reaches_every_part_of_the_ribbon` and the KeyTip tests).

### The leftovers of R5, as built

- **Typing in the boxes.** A press on the Font, Font Size or Number
  Format box edits its text (`ribbon_type`; the arrow part opens the
  list as before). The text is a `TextBuffer` drawn by `text_input.rs`
  as `TextTarget::Ribbon`, so the caret, selection, clipboard and the
  input method are the dialogs'. The Font box completes the first font
  name that begins with what was typed, the completion selected, as
  Excel does (`ribbon/typing.rs`); Enter applies and gives the grid the
  keyboard, Escape puts the old text back. A size is 1 to 409 in
  halves; anything else is refused and the box keeps the keyboard. The
  Number Format box takes a format's name from its list or a format
  code.
- **The last colour.** Font Color, Fill Color and Borders run what was
  last chosen from their menus (`RibbonUi::last`, per window, not
  saved), and the colour's bar under the icon shows it.
- **Scroll arrows.** When the folded groups are wider than the band,
  an arrow at each end that has more scrolls by most of a band, and
  moving with the keyboard brings the part with the keys into view
  (`Frame::scroll`, `reveal`).
- **Gallery previews.** Table Design's Quick Styles and Sparkline's
  Style show the row of styles that holds the one in use, drawn by the
  functions their dialogs draw with (`table_style_swatch`,
  `sparkline_style_bars`); a press applies one, and the arrow opens the
  whole gallery. Cell Styles shows two rows, as Excel's (`gallery_rows`),
  and a right-click on a style opens its menu. The chart styles stay a
  button: zcel has no gallery of those to draw from.
- **Sizes.** `controls.rs` has `split_button_sized`,
  `check_mark_sized` and `combo_box_sized` beside the functions the
  dialogs call; the ribbon passes Excel's 15 px arrow half (24 alone in
  its column), 13 px combo arrow and 13 px check box.
- **Icons.** Twenty-five controls that showed two letters show a
  Fluent stand-in ("Stand-ins until those are made" above).
- **File.** The File tab, its KeyTip and Alt+F call
  `toggle_backstage` and `backstage_open` (`workbook/backstage.rs`,
  F2's, merged the same day).
- **The stack.** `control_el`'s arms are closures called at once.
  Unoptimised, one function held room for the elements of every arm,
  255 KB a call, and with the rest of a frame's drawing above it the
  debug build overflowed the main thread's megabyte on Windows as it
  started (the tests, on threads of two, did not show it).

R1 and R2 are independent of each other and of everything else. R3 and
R2 do not share files. R6 and R7 share only `ribbon_view.rs`, in
different functions; if run together, R7 rebases on R6.

## How the measurements were taken

The scripts are in `tools/excel_ribbon/`. They need Windows, Excel and
PowerShell 5 (for the .NET UI Automation client), and Python 3 for the
reduction. Each PowerShell script starts its own Excel through COM
(`New-Object -ComObject Excel.Application`), works only on that window,
and closes it by its own process id when done, so it can run beside
other Excel windows. They read the ribbon through UI Automation and
never send keystrokes; KeyTips come from each element's `AccessKey`
property, which Excel fills without Alt being pressed. Nothing they
write contains Excel's pictures; the File tab's dump does contain the
names of recent files and the account, so their output (by default
under `%TEMP%\excel-ribbon`) stays out of the repository.

| Script | What it does |
| --- | --- |
| `walk.ps1` | Fills A1:C6, then dumps every tab at full width: each element under the ribbon with its control type, name, KeyTip, class, size, patterns, toggle state and help text. Then makes a table, a chart (`Shapes.AddChart2`) and a PivotTable and dumps their contextual tabs |
| `fold.ps1` | Adds a picture and dumps Picture Format; records the screen's scale; narrows the window from 1,500 to 330 points in 15-point steps on each main tab and logs every group's width and state |
| `backstage.ps1` | Opens the File tab and records the backstage's navigation, then selects a sparkline and dumps the Sparkline tab. Its output holds the names of recent files and the account |
| `fold2.ps1` | The same sweep in 20-point steps, on the main tabs and on Table Design, PivotTable Analyze, PivotTable Design, Chart Design and Sparkline, logging every control's size at each width where something changes |
| `rows.ps1` | The sweep again in 10-point steps, on every tab zcel shows (Chart Format and Picture Format too), logging each group's width and each control's position, size and enabled state at each width where something changes; `-From 1640 -To 150` gave the sweep of 2026-12-24, and the band's scroll buttons are logged too; `-Only` sweeps the tabs named, and `steps.py` keeps what it has for the others |
| `steps.py` | Reduces `rows.ps1`'s output to `ribbon/steps.rs` and `ribbon/fold/measured.rs` |
| `tables.py` | Writes the tables of "Folding, as measured" from `rows.ps1`'s output |
| `summarize.py` | Reduces a dump to rows of kind, size, label and KeyTip |
| `fold2sum.py`, `foldmd.py` | Reduce `fold2.ps1`'s sweeps to steps and tables (the tables of 2026-12-14; `tables.py` replaced them) |
| `mapping.py` | The hand-made part: for each control, the zcel action, the Fluent icon and a note |
| `walk_zcel.ps1` | Walks the ribbon of a running zcel, given its process id, over UI Automation: a row an element (start zcel with `ZCEL_RIBBON_TAB` and `ZCEL_RIBBON_CONTEXTS` for each tab) |
| `compare.py` | Compares that walk with one of Excel's ribbon, tab by tab: kinds that differ, controls only one has, enabled states that differ. Excel's walk is a file a tab of tab-separated rows under a header (depth, ControlType, LocalizedControlType, Name, AutomationId, ClassName, IsEnabled, IsKeyboardFocusable, AccessKey, AcceleratorKey, HelpText, Patterns, Group, X, Y, W, H) from the pane "Lower Ribbon" down. The script that wrote it for this comparison was a throwaway tied to its test workbook and is not here; `walk.ps1`'s dumps hold the same facts in another layout |
| `gen.py` | Joins the dumps, `mapping.py` and the list of Fluent file names into the tables of "The mapping table", the counts and the list of icon files |

To redo it after an Excel update: run `walk.ps1`, `fold.ps1`,
`backstage.ps1` and `fold2.ps1` with an output folder outside the repository, then
`gen.py <dump folder> <fluent-names.txt>` and
`foldmd.py <fold2 folder>/*.txt`, and compare with this file; then
`rows.ps1` and `steps.py <rows folder> crates/zcel/src/ribbon`, and run
the tests. The list of Fluent names comes from the
Fluent repository at the pinned commit: `git ls-tree -r --name-only HEAD
assets`, each `ic_fluent_<name>.svg` reduced to `<name>`.

The display was at 175%; widths here are UI Automation's physical
pixels divided by 1.75. Excel's ribbon scales its fixed sizes with the
display and lays its labels out in the scaled font, so the logical
widths are what zcel compares against at 100% too, within rounding.

## Not verified

- The Ribbon Display Options menu could not be opened through UI
  Automation on this build; its items are as `docs/design.md`, section
  3.4, records them.
- Widths at 100% scale were not measured: everything was read at 175%
  and divided. R4's tests compare zcel's widths, with Segoe UI's advance
  widths and no kerning, against those: groups within 4 px (one within
  16), steps within 30 px of the window width.
- Not matched: why Excel draws Sparkline Color 15 px narrower than its
  other labelled split buttons; where Excel breaks the two-line label of
  a folded group ("External Table Data" is wider in Excel than the
  narrowest split gives); the spare padding Excel lets Queries &
  Connections and Accessibility keep between two steps, which zcel does
  not imitate.
- The KeyTips of the four check boxes of Sheet Options read "P, Y, V G"
  and so on in UI Automation; the content stores "VG", "PG", "VH" and
  "PH", taking the Y for a container's key. Not tried in Excel.
- The launchers of Page Setup and Scale to Fit have the same KeyTip in
  Excel (S P). The content keeps both, and the keys run the first.
- Inserting a picture through Excel's file dialog was not tried, so
  that Excel then selects Picture Format is assumed.
- Excel's badges in its dark theme were not looked at (the Office
  theme of the machine was left alone); zcel draws the light theme's
  grey box in both.
- Of the old menus' sequences, only those the KeyTips section names
  were tried in Excel.
- The accesskit Windows adapter in use (0.34) does not pass a node's
  access key or keyboard shortcut to UI Automation; that it does not was
  read from its source, not tried.
