# zcel roadmap

zcel aims to be a spreadsheet that feels instant and that people can trust
with their existing Excel files. This document turns that aim into ordered
milestones. It was assembled on 2026-11-08 from a code survey of all three
crates (engine, file formats, app) plus the project infrastructure. It is a
living plan: edit it as work lands or priorities change.

On 2026-12-14 the aim was restated as the one the project started with:
zcel is a functional clone of Excel. It opens Excel's files, computes
what Excel computes, and looks and behaves like Excel 365 for Windows,
whose interface follows Microsoft's Fluent design. The data-platform
proposal of 2026-12-02 (datasets, DuckDB, a self-hosted lakehouse) is
withdrawn and nothing of it was built. The interface work is under "The
Fluent plan" below.

Sizes: **S** under a day, **M** a few days to a week, **L** several weeks,
**XL** more than two months, to be split before it starts (from the 0.4
plan on).
File references point at the code the item touches.

## Guiding principles

1. **Never lose what the user did not touch.** Opening a file and saving it
   must not drop formulas, VBA, charts, comments or anything else zcel does not
   yet understand. Fidelity before features.
2. **Excel is the oracle.** Where Excel's behaviour is observable, we test
   against Excel itself rather than against our reading of its documentation.
3. **Fast by default.** Nothing in the per-frame path may scale with the number
   of cells in the sheet. Nothing on the UI thread may scale with file size.
4. **One engine, many fronts.** `zcel_core` stays free of GPUI so it can be
   tested, benchmarked and reused. `GridState` stays free of GPUI for the same
   reason.
5. **Excel is the scope.** zcel does what Excel does, where Excel does it.
   A feature Excel does not have (a database behind the workbook, SQL
   beside formulas, a file format of zcel's own) is out of scope, however
   useful. This keeps the work finite and the promise simple: what you
   know from Excel works here.
6. **Look like Excel 365 for Windows.** The interface follows Fluent 2 as
   Excel for Windows applies it: the ribbon, the title bar, dialogs,
   menus, colours, type, spacing, corners and icons. Principle 2 applies
   to the interface too: measure Excel rather than work from memory. One
   look on every platform, with each platform's own window controls and,
   on macOS, its menu bar. No Microsoft asset is copied into the
   repository: icons come from the MIT-licensed Fluent UI System Icons,
   and fonts are the ones the system has.

## Where we are (November 2026)

Done: sparse sheet storage, incremental recalculation with a dependency graph,
187 worksheet functions including dynamic arrays and spilling, number formats
and date serials, cell styles with theme colours, merges, freeze panes, sort
and AutoFilter with every criterion kind, find and replace, fill handle,
defined names, conditional formatting (2007 and 2010 forms), data validation
(including the x14 cross-sheet list form), hyperlinks, notes, undo/redo, xlsx
read and write for all of the above with package pass-through for
everything else, read-only .xls, .xlsb and .ods, delimited text, native
macOS menus plus in-window menus, context menus and a toolbar everywhere,
a text editor with selection and input-method support, formula aids
(coloured references, function completion, F4), a rich clipboard with
Paste Special, drag and drop, Format Cells, Name Manager, Sort and filter
dialogs, dark mode, zoom, background load and save with autosave and
recovery, and CI on three platforms. Formulas: every reference form
(whole lines, 3D spans, unions, intersections, spill and external
references, structured references into tables), legacy implicit
intersection with `@`, fixed and dynamic arrays, Excel's 15-digit
semantics, circular references with iterative calculation and manual
calculation, relative names, LET and LAMBDA with named lambdas, and some
500 functions including the database, financial, engineering,
statistical distribution, regular expression, CELL and INFO sets;
number formats with fractions, conditions, colours, fill and localised
names. Speed: a workbook of a million cells with 50,000 formulas opens
in 0.4 s, recalculates one edit in 3.5 ms and everything in 25 ms,
scrolls at the refresh rate of a 144 Hz display in a window filling the
screen, and saves in 1.5 s; `just perf-check` holds those to a
budget and CI runs it. Beyond the grid: tables drawn in their styles
and edited, pictures, charts drawn live from their cells, sparklines,
pivot tables refreshed and rearranged, rich text runs, split panes and
several windows on a workbook, sheet and workbook protection, and
page setup, print preview, printing and PDF export of all of it.
752 tests pass. M3 landed on 2026-11-09 as seventeen merges, M4 the
same day as twelve, each batch checked against Excel 16.114, M5 the
same day as twelve more, and M6 the same day as fourteen.

On 2026-11-13 the rest of the list landed as six branches: GROUPBY and
PIVOTBY, the odd-period bond functions, locale-aware formula entry,
editing threaded comments, making and editing charts, and the outline
and tabular pivot layouts. All but locale-aware entry were then checked
against Excel 365 for Windows: GROUPBY and PIVOTBY results and pivot
layouts cell for cell, charts and threads as Excel reads them back, and
the bond functions over 1,928 cases. Locale-aware entry needs an Excel
with another display language, and has not been compared.

Not done: an accessibility tree, pinch to
zoom and file-type filters (all three waiting on GPUI), code signing,
and localised function names beyond six languages.

## Milestones

Each milestone has an exit criterion. Items within a milestone are roughly in
suggested order. The milestones themselves are ordered by how much they
protect users' data and how much later work depends on them.

### M0. Trust: fidelity floor and an Excel oracle

Exit: opening any of our fixture files and saving them yields a file Excel
opens without repair, with every formula, part and setting still present, and
the test suite compares zcel's results against values computed by Excel.

**Fix first** (bugs found during the survey; all fixed on 2026-11-08):

- Saving `.xlsm` dropped the VBA project and wrote an xlsx-typed package
  under the `.xlsm` name. The project and its code names are now carried
  over from the open file, and saving as `.xlsm` with none to carry is
  refused with a message to save as `.xlsx`.
- Saves were not atomic: a failed save truncated the original. Files are
  now written beside the target and renamed into place.
- `-0` compared unequal to `0`, which also affected SORT and lookups.
- `_xlfn._xlws.` prefixes in conditional formatting and validation
  formulas left `_xlws.` behind.
- Cached error values calamine does not know (`#SPILL!`, `#CALC!`) made a
  sheet, and so the whole file, fail to load. Such a sheet's cells are now
  read from the sheet part directly (`zcel_io/src/cells.rs`).
- Hidden and very-hidden sheets became visible. They now stay hidden in
  the model, the file and the tab bar.
- The filter dropdown ignored the find bar, rule bar and frozen rows.

**Stop losing formulas:**

- **M** ~~Keep formulas zcel cannot parse.~~ Done 2026-11-08. A formula the
  parser rejects (`A:A`, `Sheet1:Sheet3!A1`, `Table1[Col]`, `@`, union,
  intersection) is loaded as a kept formula (`KeptFormula`, reached through
  `Book::kept_formula`): the cell shows the file's cached value, other
  formulas read that value, the formula bar shows the text, the status bar
  says why, and editing the cell asks first. Saving writes the text back
  unchanged, as a fixed or dynamic array formula over its range when it was
  one; Excel opens the result without repair and recalculates it. Undo and
  redo restore kept cells exactly (`CellInput`). Known gaps: renaming a
  sheet, inserting or deleting rows and columns, and the fill handle do not
  rewrite references inside kept text, and copying a kept cell pastes its
  text as text.
- **M** ~~A load report.~~ Done 2026-11-08. `zcel_io::load` returns the
  book with a `LoadReport`: content the book does not model (charts,
  pictures, shapes, notes and comments, tables, pivot tables, hyperlinks,
  sparklines, external links, embedded objects, form controls, rich text,
  print settings, protection; `zcel_io/src/survey.rs`), what the readers
  left out (conditional formatting rules, validation rules, defined names,
  merges, filter conditions), kept formulas, renamed sheets and unreadable
  parts. The status bar shows its summary once per open. `just load-report
  file.xlsx` prints it.

**Excel as oracle** (see "Compatibility testing" below for tooling):

- **M** ~~`tools/oracle/`~~ Done 2026-11-08. `tools/oracle/oracle` drives
  Excel for Mac through JXA: `open` reports whether Excel opens a file
  without a repair prompt, `dump` recalculates and writes every cell's
  value, text, formula and error as JSON, `resave` saves a file through
  Excel, `quit`. `tools/oracle/README.md` records the JXA quirks (read
  ranges through the specifier form; `value2` for serials; error cells
  read back as text through `stringValue`; dialogs found through System
  Events).
- **M** ~~Cached-value comparison.~~ Done 2026-11-08. `zcel_io::compare_cached`
  loads a file and diffs every cell against the value saved in it
  (`zcel_io/src/compare.rs`); `just compare` prints the mismatches and the
  corpus test fails on any that is not on its known list (empty today, 577
  cells and 96 formulas compared). Found and fixed on the way: dates were
  loaded through text and lost fractions of a second and the 1900 leap
  day; HYPERLINK was unimplemented (its value is now, the link itself is
  M2). Learned: Excel saves `#SPILL!` and `#CALC!` as `#VALUE!` in the cell
  with the real kind in value metadata (`vm`), which is not read yet, so a
  kept formula with one of those shows `#VALUE!`.
- **M** ~~A fixture corpus~~ Done 2026-11-08, under
  `crates/zcel_io/tests/fixtures/corpus/`: 19 files seeded by
  `crates/zcel_io/examples/make_fixtures.rs` and saved by Excel for Mac
  16.114 through the oracle (`just fixtures` regenerates them): values and
  errors, formulas over 50 functions, styles with wrap, rotation, row
  heights and hidden lines, merges, CF (2007 and x14), validation, names,
  spills and CSE arrays, 1904 dates, hidden sheets, filters, a table,
  notes, hyperlinks, charts, images, print settings and protection, rich
  text, an `.xlsm`. `tests/corpus.rs` loads each, compares cached values
  and round-trips it. Still to add: Windows Excel, LibreOffice and Google
  Sheets exports as they become available.
- **S** ~~`just oracle` and `just fixtures` recipes.~~ Done, plus `just
  compare` and `just load-report`.

**Dates and errors:**

- **M** ~~The 1904 date system.~~ Done 2026-11-08. `DateSystem` is read
  from `workbookPr date1904`, carried on `Book`, used by display, typed
  input, every date function, TEXT, autofill and conditional time periods,
  and written back. Checked against Excel's values in
  `corpus/dates-1904.xlsx`.
- **S** ~~`#NULL!` and the newer error values~~ Done 2026-11-08: `#NULL!`,
  `#GETTING_DATA`, `#CONNECT!`, `#BLOCKED!`, `#UNKNOWN!` and `#FIELD!` are
  `CellError` variants, parsed in formulas and files, with ERROR.TYPE
  numbers. Nothing computes `#NULL!` yet: the intersection operator is M4.

### M1. Look right: rows, text and the grid

Exit: a typical report workbook saved by Excel renders in zcel with the same
row heights, wrapping, hidden rows and columns, fonts and overflow as in Excel.

- **L** ~~Row heights.~~ Done 2026-11-09. `Book` keeps per-row heights in
  points with a custom flag (`RowHeight`) and a per-sheet default; the
  reader takes `<row ht customHeight>` and `sheetFormatPr
  defaultRowHeight`, the writer puts them back (rust_xlsxwriter stores
  heights in whole pixels and marks every one custom, so a fitted height
  comes back custom). `GridState` works in pixels at 1.6 px/pt
  (`DEFAULT_ROW_H` for `DEFAULT_ROW_POINTS`): `row_height`, `row_offset`,
  `row_span`, `visible_rows`, `rows_on_screen(height)`; every overlay was
  moved onto them. Rows resize by dragging the header's bottom edge and
  autofit on double-click; row and column resizes (and autofit) are one
  undo step each. Still to do: a Row Height dialog (dragging a row shut
  hides it since 2026-11-09).
- **M** ~~Wrap text, indent, rotation and shrink-to-fit~~ Done 2026-11-09:
  all four in `CellStyle` and `StylePatch`, read from and written to
  `styles.xml`, Format > Wrap Text. Wrap, indent and shrink draw; rotation
  is only preserved (GPUI draws no rotated text yet). Rows whose text
  wraps are fitted to it on every change (`GridState::fit_wrapped_rows`,
  not an undo step and not a document change) unless their height is
  custom. Remaining: `justify` and `distributed` still read as left and
  centre, and the editor does not wrap while editing.

- **M** ~~Hidden columns, and Hide/Unhide commands for rows and columns with
  a visual marker in the headers.~~ Done 2026-11-09. `Book` keeps hidden
  rows and columns alike (`book/hidden.rs`: `is_line_hidden`,
  `set_line_hidden`, `step_visible` and the per-axis names); `<col hidden>`
  is read, including spans to the last column, and written with the
  column's width, which Excel keeps for when it is shown again (a width of
  zero in the file means none). The grid skips hidden columns in layout,
  navigation, jumps and scrolling; Format > Row / Column > Hide and
  Unhide (Cmd+9, Cmd+Shift+9, Cmd+0, Cmd+Shift+0) act on the lines the
  selection spans, each as one undo step, and hiding refuses to hide the
  last visible line of an axis. Headers beside hidden lines carry a grey
  bar. Dragging a row or column shut hides it, keeping its size. Checked
  against `corpus/styles.xlsx`, whose column E Excel hid.
- **M** ~~Font family and size in `CellStyle`, read and written, with menu
  entries.~~ Done 2026-11-09. `CellStyle` and `StylePatch` carry
  `font_family` (`FontFamily`, an interned name, so styles stay `Copy`)
  and `font_size` (`FontSize`, hundredths of a point); `None` is the
  book's default font. The reader takes `<name>` and `<sz>` of each font
  relative to the first (default) font, the writer sets them on the cell
  format. Cells draw and measure in their font (`font_px`, `line_px`),
  spill, shrink and `###` included, and rows without a custom height
  fit text in a larger font as they fit wrapped text. Format > Font
  (seven families and Default) and Format > Font Size (sizes, Default,
  Increase and Decrease on Cmd+Shift+> and <, which step through Excel's
  size list from the active cell's size). Checked against the Arial 14
  and Courier New 9 cells in `corpus/styles.xlsx`. Gap: the file's own
  default font (Normal style) is not kept, so a book whose default is
  not Calibri 11 saves with Calibri 11 and the cells that used it show
  in the window font; a Font dialog and a font name box are not there.
  Update 2026-11-15: the default font is kept and drawn (0.3-A).
- **S** ~~Text overflow for right- and centre-aligned cells (leftward and both
  ways).~~ Done 2026-11-09. `spill_span` in `zcel/src/workbook.rs` picks
  the run of free cells text runs over: right-aligned text runs left,
  centred text runs both ways by the same amount and stays centred on
  its cell, so a blocked side clips it there, as Excel does (checked on
  screen against Excel 16.114 with a fixture of blocked and free
  neighbours). The row draws the text where its own cell would put it,
  indent included, clipped to the cells it may cover; a cell already
  spilled over from the left is not free to text from its right. Shrunk
  text no longer spills.
- **M** ~~Scrollbars, horizontal and vertical, with proportional thumbs over
  the used range plus a margin.~~ Done 2026-11-09. `GridState::scroll_bar`
  (`state/scroll.rs`) gives each axis a `ScrollBar`: the lines from the
  first scrolling one to half a screen past the used range or the
  current view, whichever reaches further; `ScrollBar::thumb` and
  `line_at` are the pure, tested geometry. The grid draws translucent
  lanes over the far edges of the cell area (`Workbook::scrollbar`);
  the thumb drags (`Drag::Scroll`, with the bar's extent frozen for the
  drag so the thumb stays under the pointer) and the lane pages.
- **S** ~~Gridlines toggle and Show Formulas mode; read `showGridLines` from
  `sheetView`.~~ Done 2026-11-09. Both are per-sheet settings in `Book`
  (`show_gridlines`, `show_formulas`), read from the first `sheetView`'s
  `showGridLines` and `showFormulas` and written back (the writer has no
  Show Formulas setting, so `zcel_io` patches the attribute into the
  sheet part the way it patches `date1904`; Excel 16.114 opens the
  result without complaint). View > Gridlines and View > Show Formulas
  (Ctrl+`) toggle them, marking the document changed like freezing
  does. Without gridlines the cells' lines are transparent; with Show
  Formulas every cell shows what was typed, as left-aligned text with
  no number format, dates as serials. Excel also widens columns in
  that mode, which zcel does not.
- **S** ~~Remaining built-in number format ids (5-8, 41-44, 47 and the locale
  ids) and the `@` text format on read.~~ Done 2026-11-09. Every id up to
  81 was run through Excel 16.114 (US English) with the oracle and
  `builtin_format` in `zcel_io/src/layout.rs` now maps what it showed:
  the currency and accounting ids, `mm:ss.0` (the core formats
  fractions of a second now), the locale-dependent ids 27-36, 50-58 and
  59-81 as the plain dates, times and numbers English Excel shows for
  them, and 49 as `@`, which is kept on read. `NumberFormat::is_text`
  names the Text format; a number in such a cell shows as typed, on the
  left, like text. Gaps: fraction formats (12, 13, 69, 70) still show as
  General, and typing into a Text-format cell does not store text.
- **S** ~~Pattern fills (read as their foreground colour at least), diagonal
  borders, double underline, justify and distributed alignment.~~ Done
  2026-11-09. `CellStyle` keeps a fill's pattern and background colour
  (`FillPattern`, `fill_background`), the diagonal border with its
  directions (`Diagonal`), `Underline::Double`, and `HAlign::Justify`
  and `Distributed`; all read, written and undone like the rest. On
  screen a pattern is one colour, the fill blended into the background
  by the pattern's density (`CellStyle::shown_fill`); diagonals are
  stroked with a GPUI canvas; a double underline is one thick line (the
  text system draws no double ones); justified text wraps and draws
  from the left, distributed text from the middle, with lines not yet
  spread to both edges. No menu sets any of them yet.
- **M** ~~Column resize, freeze panes and sheet insertion undoable; sheet
  rename and delete should no longer wipe undo history; cap undo depth and
  stop cloning whole style layers per step.~~ Done 2026-11-09 (column
  resizes were already steps since the row-height work). Freezing is a
  `SizeStep::Frozen`; adding a sheet is a `SheetStep` whose undo takes
  the sheet out (`Book::take_sheet`) and whose redo puts the same sheet,
  id and cells back (`Book::restore_sheet`, which also restores the
  formulas that read it); renaming is a step too, so older steps' inputs
  name the sheet as it was by the time they are undone. Deleting a sheet
  stays irreversible, as in Excel, but now drops only the steps that
  touched it. Every step goes through `push_change`, which keeps the
  last 100. `Book::set_style` returns a `StyleEdit` (the layers it hid
  or dropped) that `undo_style` reverses, so a plain style change no
  longer copies every layer; number formats, merges and conditional
  formats still snapshot the sheet's layers.

### M2. Keep everything: package fidelity

Exit: load, save, load of any file in the corpus produces the same model, and
a part-level diff of the two packages shows only the parts zcel edited.

- **L** ~~Package pass-through.~~ Done 2026-11-09. `zcel_io/src/package.rs`
  takes the package rust_xlsxwriter still writes from scratch and merges it
  into the original: shared strings, styles and cell metadata are replaced;
  the workbook and each worksheet are merged element by element (the
  generated `sheetData`, `cols`, `sheetViews` pane and gridlines, filter,
  merges, conditional formats and validations, with the original's
  `sheetPr`, protection, hyperlinks, page setup, drawings, legacy drawings,
  table parts and other extensions kept in schema order); every other part
  and relationship is copied through byte for byte, including
  `vbaProject.bin`, charts, pictures, comments, tables, pivot caches,
  `docProps` and the workbook's `extLst`. `calcChain.xml` is dropped for
  Excel to rebuild. `Book` remembers each sheet's file `sheetId`, so a
  renamed sheet keeps its parts, a deleted sheet loses them and a new sheet
  gets a part, relationship and content type of its own. Differential
  formats that tables and pivots refer to are kept and renumbered ahead of
  the regenerated conditional-format ones; the original's table styles and
  indexed colours stay. Saving an .xlsm as .xlsx drops the project and
  retypes the workbook part. `tests/passthrough.rs` diffs the packages
  part by part over the corpus; Excel opens every resaved corpus file, the
  renamed, added and deleted sheet cases and a table with format references
  without repair. Gaps: kept content does not follow edits (a table,
  comment or chart anchor stays where it was when rows are inserted or a
  sheet is renamed in a formula); rich text runs still live in the
  regenerated shared strings and are lost; named cell styles
  (`cellStyleXfs`) and themed colours are still the generated defaults; a
  book not loaded from an xlsx file is written from scratch.
- **M** ~~Hyperlinks: model, read, write, click to open, Insert Hyperlink
  command, HYPERLINK function.~~ Done 2026-11-09. `Book` keeps a
  `Hyperlink` (a `LinkTarget::Url` outside the workbook or a
  `LinkTarget::Location` in it, plus a tooltip) per block of cells
  (`zcel_core/src/book/links.rs`); blocks never overlap, move with rows
  and columns, follow sheet renames and are undoable. `HYPERLINK(link,
  [friendly])` evaluates to its friendly name and `Book::link_target`
  reads the link off the formula. Files: `<hyperlinks>` and the sheet's
  external relationships are read and written for any cell (numbers,
  formulas, ranges), and the merge keeps a sheet's other relationships.
  In the window: Edit > Hyperlink… (Cmd+K) opens a link bar with address
  and text fields, Open Hyperlink and Remove Hyperlink; linked cells are
  drawn blue and underlined unless styled; Cmd+click (Ctrl elsewhere)
  follows a link, selecting cells in the workbook or opening an address
  outside it; the status bar shows the active cell's address and
  tooltip. Gaps: links do not copy, fill or sort with their cells; no
  hover tooltip; no Hyperlink cell style (visited colour).
- **M** ~~Cell notes (legacy comments with VML) and threaded comments read and
  written, shown on hover, editable from a context menu.~~ Done
  2026-11-09. `Book` keeps a `Note` per cell (`book/notes.rs`: author,
  text, replies, threaded flag); notes move with rows and columns and are
  undoable. Legacy comments are read with Excel's "Author:" prefix taken
  off and written through rust_xlsxwriter (comments part, VML and
  `legacyDrawing`), which the package merge now owns for a sheet, bringing
  the generated parts in under fresh names beside anything kept. Threaded
  comments are read with their replies from `threadedComments` and
  `persons` and shown, but their parts are carried through untouched and
  they cannot be edited. In the window: a red (purple for threaded) mark
  in the cell corner, the note shown while the pointer rests on the cell,
  Edit > Note… (Shift+F2) opening a one-line note bar, Delete Note. Gaps:
  no right-click menu yet (M3), no multi-line editing in the bar, notes
  do not copy or sort with cells, note boxes are placed by the writer
  rather than where the file had them.
  Threaded comments became editable on 2026-11-13. Notes on a sheet with
  threaded comments were not saved (the sheet's comment parts were kept
  as the file had them); now a sheet whose notes or threads changed has
  its comments, VML, `threadedComments` and the `persons` part written
  afresh, with Excel's placeholder note for each thread, while an
  untouched sheet keeps its parts byte for byte, and form controls in its
  VML are carried into the new one. Threads are started, replied to,
  edited, resolved, reopened and deleted from the Edit and cell menus
  through the note bar, shown beside their cell while being worked on,
  each one undo step; mentions and extensions are kept, a mention being
  dropped when its comment's text changes. New comments are signed with
  the account name as a person with no provider. Gaps: only your own
  last reply can be edited, threads are edited on a single line,
  mentions cannot be written. A header/footer VML on a sheet whose
  comments changed was dropped; fixed 2026-11-14 (0.2-A). The parts were
  checked in Excel 365 for Windows with PR #6 (`threads-*` in
  `tests/excel_oracle.rs`), not yet in Excel for Mac.
- **M** ~~Print settings as a preserved blob first (`pageSetup`, `pageMargins`,
  `headerFooter`, breaks, `printOptions`, print area and titles names)~~,
  then edited through a Page Setup dialog in M6. The blob half is done
  2026-11-09 by package pass-through: the worksheet elements are kept as
  written and the `_xlnm.Print_Area` and `_xlnm.Print_Titles` names are
  kept with their sheet index remapped. The dialog remains for M6.
- **S** ~~Sheet tab colours, selection and active cell, active tab, zoom,
  right-to-left flag, split (unfrozen) panes read and written.~~ Done
  2026-11-09. `Book` keeps each sheet's tab colour and `SheetView` (active
  cell, selection, top-left cell) and the active sheet (`book/views.rs`);
  all are read, written (the writer's active cell is moved by
  `package::with_views`) and the window opens a file where it was left,
  storing views back before a save. Tabs show their colour as a stripe.
  Zoom, right-to-left and draggable split panes are carried through
  package pass-through as written; a split pane is kept with its
  selections. Gaps: no zoom or tab-colour UI (M3).
- **S** ~~Sheet and workbook protection flags preserved; cell `locked` and
  `hidden` flags in `CellStyle`.~~ Done 2026-11-09. `sheetProtection`,
  `protectedRanges` and `workbookProtection` come through package
  pass-through as written; `CellStyle` has `unlocked` and `formula_hidden`
  (`<protection locked="0" hidden="1"/>`), read, written and patchable.
  Nothing enforces protection in the window yet (M6).
- **M** ~~x14 conditional formatting: negative data bars, axis and gradient
  options, custom icon sets, and rules referencing other sheets. Preserve
  unknown rule types.~~ Done 2026-11-09. `DataBar` carries the Excel 2010
  options (lengths, border, solid fill, negative and axis colours, axis
  position; `BarAxis`), `IconStyle` has the 2010 styles (triangles, stars,
  boxes) and `IconSet::custom` picks icons one by one. The reader works on
  a parsed sheet (the package module's XML tooling), matches `x14:cfRule`
  data bars to their 2007 rule by id and reads x14-only rules (icon sets,
  rules with `xm:f` formulas and inline `x14:dxf` formats, so rules that
  refer to other sheets load). The writer emits the x14 form through the
  writer's extension hooks. Rules of kinds zcel does not know are kept as
  `Rule::Foreign` (2007) or `Rule::ForeignX14` with their format and
  written back as they were; the load report no longer counts them.
  Negative bars take the negative colour; the axis itself is not drawn
  (bars still start at the cell's left edge). Excel opens a resaved
  corpus file with the x14 bar without repair.
- **M** ~~AutoFilter custom, top-10, dynamic date, colour and icon filters, and
  `sortState`.~~ Done 2026-11-09. `ColumnFilter` carries an optional
  `Criteria` (custom comparisons with wildcards, top or bottom N or
  percent, dynamic periods and averages, fill or font colour, icon),
  which `Book::filter_rows` judges against the cells, their styles and
  their conditional-format icons; `AutoFilter` keeps a `SortState` that
  sorting from a heading records. Every form is read, and written through
  `package::with_filters`, which replaces the writer's `<autoFilter>`,
  adds `<sortState>` and `filterMode`, and appends the formats colour
  filters refer to. The filter menu names a condition and offers to
  clear it. Gaps: no UI to set a condition (the menu edits lists only);
  colour filters look at the cell's own style, not a conditional fill.
- **S** ~~Defined names: keep `hidden` and `comment`, keep the `_xlnm` built-ins,
  keep external names as opaque strings.~~ Done 2026-11-09. `DefinedName`
  carries `hidden` and `comment`, read from the file and written back
  through `package::with_name_details`; a definition zcel cannot parse
  (another workbook, an unknown function) is kept by
  `Book::define_opaque_name` as text that stands for `#REF!` and is saved
  as it was; the `_xlnm` built-ins other than the filter range come
  through package pass-through with their sheet index remapped.
- **S** ~~Theme colours. Resolve to RGB for display but remember the theme
  index and tint so saving does not convert every themed colour to a literal.~~
  Done 2026-11-09. `Color` keeps the theme index and tint (in millionths)
  it was resolved from; the writer puts colours down as rgb and
  `package::with_theme_colors` names every rgb a themed colour resolved to
  by theme again, in the stylesheet and the worksheets. A literal equal to
  a themed colour becomes themed too; a save into the original keeps its
  theme, a save from scratch gets the writer's.
- **S** ~~Row and column default styles (`<col style>`, `<row s>`), and
  `cellStyleXfs` named styles preserved.~~ Done 2026-11-09. `Book` keeps a
  style per column and per row (`col_style`, `row_style`), which empty
  cells take (cell, then row, then column), moving with their lines and
  written back through the writer's column and row formats. The package
  merge carries the original's `cellStyleXfs` and `cellStyles` into the
  generated stylesheet with the fonts, fills, borders and number formats
  they refer to appended after the generated ones. Gap: a new book has
  only the Normal style, and no UI applies named styles.
- **S** ~~Workbook properties (`docProps/core.xml`, `app.xml`) and `calcPr`
  preserved.~~ Done 2026-11-09 by package pass-through: `docProps` is copied
  through and `calcPr` keeps its attributes (with `fullCalcOnLoad` set).
  Gap: `app.xml`'s `TitlesOfParts` and `core.xml`'s modified date are not
  updated.
- **M** ~~CSV: delimiter detection (comma, semicolon, tab), `.tsv` and `.txt`,
  UTF-16 and Windows-1252 detection,~~ an import prompt for locale decimals and
  day-first dates, ~~keep leading zeros as text,~~ write a UTF-8 BOM option, ~~and
  neutralise `=` `+` `-` `@` prefixes on export to prevent formula injection.~~
  Mostly done 2026-11-09: `detect_delimiter` picks comma, semicolon, tab
  or pipe from the first lines; `.tsv` and `.txt` load (and `.tsv` saves
  with tabs); `decode_text` handles UTF-8 and UTF-16 byte order marks and
  falls back to Windows-1252; fields like `007` stay text; text that
  could be taken for a formula is written with a quote in front. Left: the
  locale import prompt and the BOM option need UI (M3; done in 0.3-B).
- **S** ~~Read `.xls`, `.xlsb` and `.ods` through calamine (read-only, with a
  Save As to xlsx prompt).~~ Done 2026-11-09. `Format::Xls`, `Xlsb` and
  `Ods` load through calamine as cells, formulas, merges and names (the
  package readers do not apply); OpenDocument formulas are turned into
  Excel's form; formulas a binary file cannot decode leave their values.
  The load report says the format is read only, saving in it is refused
  (`Error::ReadOnlyFormat`) and Save in the window offers a `.xlsx` name.
  `tools/oracle/oracle convert` makes the `.xls` and `.xlsb` fixtures
  under `tests/fixtures/other/` (Excel for Mac cannot write `.ods`).

### M3. Feel native: editing and the app shell

Exit: a user who knows Excel can do a day's work in zcel without reaching for
the menu bar for anything they would normally do with the keyboard, mouse or
clipboard, on all three platforms.

**Reach every command everywhere:**

- **M** ~~In-window menu bar for Linux and Windows. GPUI stores `set_menus` but
  never draws them there, so number formats, colours, merges, CF, validation,
  freeze panes and sort are unreachable on those platforms. Add `ctrl-q`.~~
  Done 2026-11-09 (`zcel/src/workbook/menu.rs`). Off macOS (or with
  `ZCEL_MENU_BAR` set, to see it there) a bar above the formula bar draws
  the same `Menu` definitions the system bar uses; a click opens a popup,
  sliding along the bar switches menus, submenus open on hover, items show
  their shortcuts, and Escape or a click elsewhere closes. No keyboard
  navigation inside a menu yet (done in 0.3-B).
- **M** ~~Right-click context menus for cells, row and column headers and sheet
  tabs (cut, copy, paste, paste special, insert, delete, clear, hide, unhide,
  format cells, hyperlink, note).~~ Done 2026-11-09. Cells: clipboard, Paste
  Special, Insert/Delete Cells and lines, Clear, Number Format, Format,
  hyperlink and note; headers: clipboard, insert, delete, hide, unhide, clear;
  tabs: insert, rename, delete. Shift+F10 opens the cell menu from the
  keyboard. Format Cells… joins when its dialog lands.
- **M** ~~A compact toolbar: font, size, bold/italic/underline, alignment, wrap,
  merge, number format, fill and font colour, borders, decimal buttons.~~
  Done 2026-11-09 (`zcel/src/workbook/toolbar.rs`). Above the formula bar:
  font and size dropdowns, B/I/U/S, font and fill colour swatches,
  borders, alignment, wrap, Merge, a number format dropdown and the
  decimal buttons, each showing the active cell's state; dropdowns open
  the same popup menus as the menu bar. View > Toolbar hides it. The
  colour dropdowns offer the menu's few named colours until the Format
  Cells dialog brings a picker.
- **S** ~~Stop binding Ctrl on macOS where it clashes with the system (Ctrl+arrows
  are Mission Control); bind Cmd on macOS and Ctrl elsewhere.~~ Done
  2026-11-09. `workbook::PRIMARY` is `cmd` on macOS and `ctrl` elsewhere and
  every command is bound with it once; Replace and Strikethrough keep their
  platform-specific keys, and Ctrl+PageUp/PageDown and Ctrl+` stay on both
  platforms as Excel has them. Quit is Cmd+Q or Ctrl+Q.

**Clipboard and moving data:**

- **M** ~~Rich clipboard: write TSV, HTML and an internal format carrying inputs,
  styles, number formats, merges and validation; read HTML and the internal
  format from other zcel windows. The internal clipboard drops styles today.~~
  Done 2026-11-09 (`zcel/src/state/clipboard.rs`). A copy keeps inputs,
  computed values, styles, number formats, column widths, merges and
  validation; pasting lays styles and formats down a run of alike cells at
  a time. The copy is shared with the app's other windows through a GPUI
  global, and its id rides on the system clipboard as metadata, so a paste
  in another window gets the whole copy as long as the clipboard still
  holds its text. Gaps: GPUI's clipboard carries text and images only, so
  no HTML is written or read, and a second zcel process gets text only.
- **M** ~~Paste Special: values, formulas, formats, transpose, skip blanks,
  add/subtract/multiply/divide, column widths.~~ Done 2026-11-09. Edit >
  Paste Special… (Cmd+Ctrl+V) opens a dialog with All, Formulas, Values,
  Formats, Formulas and number formats, Values and number formats,
  Validation and Column widths; an operation (a formula there grows by
  it, as `=(A1)+5`); Skip blanks; Transpose. Paste Values (Cmd+Shift+V),
  Paste Formats and Paste Transposed are direct commands. Validation rules
  are not transposed.
- **M** ~~Cut should move references. Formulas elsewhere that pointed at the cut
  cells must follow them.~~ Done 2026-11-09.
  `zcel_core::formula::move_references` rewrites every formula in the book
  whose references lie wholly inside the cut range, across sheets with the
  right prefixes; a moved formula follows its moved neighbours and keeps
  naming its old sheet for cells that stayed. Formulas pointing at cells
  the paste overwrites are left as they are (Excel makes them `#REF!`).
- **M** ~~Drag and drop a selection to move or copy it.~~ Done 2026-11-09.
  The pointer turns to a hand on the selection's edge; dragging there
  shows the drop outline and moves the cells with everything a cut and
  paste carries (styles, merges, validation, following references); Alt
  copies instead. No prompt before overwriting what is at the drop.
- **S** ~~Double-click the fill handle to fill to the adjacent data; Ctrl+drag to
  toggle copy vs series; weekday and month-name series; custom lists.~~ Done
  2026-11-09. A double-click fills down as far as the data in the column
  beside the selection (left first, else right); Ctrl at press or release
  copies instead of continuing the series. `zcel_core::fill` steps words
  through lists (`Mon`, `January`, keeping the typed case, with the step
  between the first two), with the days and months built in and
  `GridState::set_custom_lists` for others; there is no UI to edit the
  lists yet.
- **S** ~~Ctrl+Enter to fill the selection; Ctrl+; and Ctrl+Shift+; for date and
  time; Shift+Space and Ctrl+Space; Ctrl+End, Ctrl+Shift+Home/End,
  Shift+PageUp/Down; Ctrl+Shift+1..6 number formats; Ctrl+1 Format Cells.~~
  Done 2026-11-09 (`zcel/src/state/shortcuts.rs`). Ctrl+Enter writes the
  entry to every selected cell, shifting relative references from the
  active cell, and keeps the selection; Ctrl+; types today's date as
  `yyyy-mm-dd` and Ctrl+Shift+; the time as `h:mm AM/PM`, at the caret;
  Shift+Space and Ctrl+Space grow the selection to whole rows or columns
  (Shift+Space types a space while editing, and in text fields); Ctrl+End
  goes to the corner of the used range; Ctrl+Shift+Home/End and
  Shift+PageUp/Down extend; Ctrl+Shift+~ and 1 to 6 apply General, Number,
  Time, Date, Currency, Percent and Scientific. Ctrl+1 waits for the
  Format Cells dialog below.
- **M** ~~Insert and delete cells with shift right or down.~~ Done 2026-11-09.
  Sheet > Insert Cells, Shift Down / Shift Right and Delete Cells, Shift
  Up / Shift Left move the rest of the selection's lanes as a cut and
  paste would (formatting and references included), as one undo step;
  whole rows or columns selected insert or delete lines instead.
  References to deleted cells point at what moved into their place rather
  than becoming `#REF!`.
- **S** ~~Clear All, Clear Contents, Clear Formats as separate commands.~~ Done
  2026-11-09. Edit > Clear > All / Contents / Formats. Clear All takes
  contents, styles, number formats, merges, conditional formats, notes and
  hyperlinks off the selection as one undoable step (threaded comments and
  data validation stay, as in Excel).

**The editor:**

- **M** ~~Text selection in the editor (Shift+arrows, word movement, mouse
  placement and drag, select all), Alt+Enter line breaks, a multi-line formula
  bar with accept and cancel buttons.~~ Done 2026-11-09. `TextBuffer` has a
  selection anchor, word and line moves and UTF-16 offsets; Shift+arrows,
  Shift+Home/End, Alt (Ctrl) +arrows by word, Cmd+arrows to the line ends on
  macOS, Cmd/Ctrl+A, Alt/Ctrl+Backspace, and Up/Down between the lines of a
  multi-line entry (past its edges they commit, as in Excel). Clicks place
  the caret, drags select, double-clicks select a word and triple-clicks
  everything, in the cell, the formula bar and every text field. Alt+Enter
  breaks the line and turns on Wrap Text on commit. The entry is drawn over
  the cell and grows right and down past it; the formula bar grows to five
  lines and shows × and ✓ while editing. All text fields (name box, tab
  rename, find, link, note, validation and rule bars) share one
  implementation in `zcel/src/workbook/text_input.rs`.
- **M** ~~IME and dead-key input through GPUI's `InputHandler`. CJK input is
  likely broken today.~~ Done 2026-11-09. `Workbook` implements
  `EntityInputHandler` and registers it from the grid and from the focused
  field, so every platform's text input, dead keys and input methods arrive
  through `replace_text_in_range`; composing text is underlined, and the
  candidate window is placed at the caret. Typing into the grid starts an
  entry through the same path (the per-field key-down handlers are gone).
- **M** ~~Colour-coded reference highlighting while editing a formula, and
  pointing at ranges on other sheets without committing the edit.~~ Done
  2026-11-09. `zcel_core::formula::reference_spans` finds the references
  of the text typed so far (cut at the first fault); each is coloured in
  the cell and formula bar and outlined on its sheet in the same colour.
  A formula entry stays open when the sheet changes (tab click or
  Ctrl+PageUp/Down): clicks, drags and arrows there insert
  `Sheet2!A1:B2`, and Enter, Tab or Escape go back to the cell. Other
  entries still commit on a sheet change, as in Excel.
- **M** ~~Function-name autocomplete and an argument tooltip.~~ Done
  2026-11-09. Typing a name where a function may go lists the functions it
  starts under the cell; Up/Down move, Tab or a click takes one as
  `NAME(`. Inside a call a hint shows its signature with the current
  argument bold (`signature` in `zcel_core/src/formula/editing.rs`, with
  hand-written names for the common functions and `value1, …` for the
  rest).
- **S** ~~F4 cycles absolute and relative references.~~ Done 2026-11-09:
  `A1`, `$A$1`, `A$1`, `$A1` on the reference at the caret, both ends of a
  range together. Pointing stops after F4 (the arrow keys then commit
  rather than move the reference).
- **S** ~~AutoComplete from values already in the column.~~ Done
  2026-11-09. When the text typed so far starts exactly one of the text
  values in the column's run of data, the rest is added selected, so
  typing on replaces it and Enter keeps it; numbers, formulas and
  edits in the middle of an entry are left alone.

**Dialogs:**

- **M** ~~Format Cells dialog with a custom number format code field and a
  preview, full colour picker, per-side border styles and colours, vertical
  alignment, protection flags.~~ Done 2026-11-09
  (`zcel/src/workbook/format_cells.rs`, Cmd/Ctrl+1, Format menu and the
  cell menu). Tabs: Number (categories, a code field and a live sample
  from the active cell), Alignment (horizontal, vertical, indent, wrap,
  shrink), Font (family, size, style, underline, colour), Border (sides,
  ten line styles, colour, None and Outline), Fill (solid colour) and
  Protection (locked, hidden). Colours come from a palette of fifty
  shades and ten standard colours, "automatic", or a hex field. OK applies
  only the attributes that changed, so untouched attributes keep varying
  across the selection, as one undo step. No diagonal borders or fill
  patterns in the dialog yet.
- **M** ~~Name Manager (list, edit, delete, scope) and a dropdown of names on the
  name box.~~ Done 2026-11-09 (`zcel/src/workbook/names.rs`). Edit > Name
  Manager… (Ctrl+F3) lists every visible name with what it refers to and
  its scope; New defines one for the selection, Edit changes name, scope
  (workbook or a sheet) or definition as one undo step, Delete removes it.
  The ▾ on the name box lists the names to go to. Undo steps now hold a
  list of name changes, so a rename and redefinition undo together. Since
  2026-12-28 what uses a renamed name follows it (`book/renames.rs`,
  `formula/rename_names.rs`), checked against a workbook Excel renamed
  the names of (`tests/fixtures/names`), and comments are edited.
- **M** ~~Multi-key sort dialog with header detection, case option and sort by
  colour; filter menu search box and number, text and date conditions.~~
  Filter menu done 2026-11-09: a search box narrows the value list (Select
  All works on what it shows); a Number, Text or Date Filters row (by what
  the column mostly holds) offers comparisons, Between, Top 10, Above and
  Below Average, Begins With, Ends With, Contains and the relative date
  periods, with a pane to type one or two conditions joined by And or Or;
  Alt+Down on a heading opens the menu. Sort dialog done 2026-11-09 (`zcel/src/workbook/sort.rs`, Data > Sort…):
  up to five levels, each a column by values or by one of the fill colours
  found in it, ascending or descending; "My data has headers" preset from
  the data's first row; case sensitive puts `a` before `A`. `SortKey` grew
  `case_sensitive` and `color`. Dialogs now apply their work through
  `Workbook::apply`, which the modal guard does not block (the Name
  Manager's Save and Delete were silently blocked before). The filter
  menu's search box and conditions are still to do.
- **M** ~~Edit an existing conditional formatting rule and pick a custom format.~~
  Done 2026-11-09. Manage Rules gains Edit per rule: the rule bar reopens
  with the rule's kind, values, period, format and Stop if true, and Save
  replaces it in place (`GridState::replace_conditional_rule`). Format…
  on the bar opens the Format Cells dialog in a rule mode (Font, Border
  and Fill tabs) whose OK becomes the rule's custom format; the swatch
  cycles the presets and the custom format. Colour scales, data bars and
  icon sets are not editable in the bar (delete and add one instead).

**App shell:**

- **M** ~~Load and save off the UI thread with a progress indicator; the window
  freezes on large files today.~~ Done 2026-11-09. Files load on the
  background executor; the window opens at once with "Opening …" in the
  status bar and the grid waits until the book arrives. Saves write a
  clone of the book in the background with "Saving …" shown; edits made
  meanwhile stay unsaved, and Close waits for the save. The indicator is
  the status-bar notice (no progress bar: the readers report no
  progress).
- **S** ~~Recent files, drag a file onto the window, Finder "Open With" through
  `on_open_urls`, native edited-state in the title bar and proxy icon, file
  type filters in the open dialog.~~ Done 2026-11-09 except the last two.
  File > Open Recent lists the ten last files (kept in the platform's
  configuration directory, and handed to macOS for its own lists); files
  dropped on the window open, in the window if it is untouched; files the
  platform asks to open ("Open With", the Dock) arrive through
  `on_open_urls`; macOS shows the edited dot via `set_window_edited`. GPUI
  exposes neither a proxy icon nor file-type filters for its open dialog,
  so those wait on GPUI.
- **M** ~~Autosave to a recovery location and restore after a crash.~~ Done
  2026-11-09 (`zcel/src/workbook/recovery.rs`). A window with unsaved
  changes writes them every minute (`ZCEL_AUTOSAVE_SECS` overrides) to an
  `.xlsx` copy under the configuration directory's `recovery` folder, with
  a sidecar naming the file; a save or a close removes the copy. Copies a
  crash left behind open at the next launch as unsaved changes to their
  files, with a notice saying so. Since 2026-12-27 the copies are `.xlsm`
  and keep macros.
- **M** ~~Reload prompt when the file changes on disk.~~ Done 2026-11-09. Each
  window checks its file's modification time every two seconds; a change
  made elsewhere asks to Reload or Keep This Version (warning when there
  are unsaved changes).
- **S** ~~Sheet tab bar scrolling, drag to reorder tabs, tab context menu, tab
  colours, duplicate and hide sheet.~~ Done 2026-11-09. Arrows scroll the
  tabs when they outgrow the bar, keeping the current one in view;
  dragging a tab drops the sheet where the mark shows; the tab menu and the
  Sheet menu offer Duplicate, Hide, Unhide (a list of hidden sheets) and a
  Tab Color submenu, each an undo step (`Book::duplicate_sheet` copies
  cells, formatting and settings).
- **S** ~~Status bar Average, Min, Max, Numerical Count with a picker.~~ Done
  2026-11-09 (`zcel/src/workbook/status.rs`). Average, Count and Sum show
  by default; a click on them opens a picker ticking any of Average,
  Count, Numerical Count, Min, Max and Sum (per window).
- **M** ~~Dark mode following `window_appearance`, with theme tokens instead of
  the hard-coded colours.~~ Done 2026-11-09. `zcel/src/workbook/theme.rs`
  holds a light and a dark `Theme` of named tokens; `colors::*` read the
  one set at the start of each frame from the window's appearance (or
  `ZCEL_APPEARANCE=light|dark`), and the window redraws when the system
  switches. The grid darkens too; cells keep the fills and font colours
  their file gives them, with automatic text picked dark or light to
  read on a fill.
- **M** ~~Zoom (Cmd+plus/minus, pinch, a zoom slider).~~ Done 2026-11-09.
  `GridState::set_zoom` scales rows, columns and (through an ambient
  factor in `styling`) cell fonts from 25% to 400%, leaving the stored
  sizes alone; Cmd/Ctrl+= and Cmd/Ctrl+- (the shift form, since Cmd+-
  deletes lines) step by 10%, as does Cmd/Ctrl+wheel; the status bar has
  a slider, − and + and a percentage that resets to 100%; View offers Zoom
  In, Zoom Out and Actual Size. GPUI 0.2 reports no pinch gesture, so
  pinching waits on GPUI.

### M4. Compute right: formula breadth and semantics

Exit: every formula in the fixture corpus parses and evaluates, and the
cached-value comparison from M0 shows zero mismatches outside a documented
list.

**Reference forms the parser rejects today** (these are why formulas get
lost; see M0):

- **M** ~~Whole columns and rows `A:A`, `1:1`, `A:C`.~~ Done 2026-11-09.
  `CellRange::columns`/`rows_span` carry them and display as `A:C` and
  `2:5`; every text rewriter (shift, insert/delete lines, cut and paste,
  F4, colouring) understands them through `RangeText` in `parse.rs`.
- **M** ~~3D references `Sheet1:Sheet3!A1` across a sheet span.~~ Done
  2026-11-09 as `Expr::SheetSpan`; the book expands the span in tab order
  for dependencies (`Book::sheets_between`) and evaluation; renaming a
  sheet rewrites the span, deleting an end sheet gives `#REF!`.
- **M** ~~Union `(A1,B1)` and intersection `A1:B5 B3:C9`; `Sheet1!Name` syntax;
  range operator with computed ends `A1:INDEX(...)`.~~ Done 2026-11-09.
  `Expr::Union`, `Intersect`, `RangeOf` and `SheetName`; unions reach SUM,
  COUNT, AND, CONCAT, TEXTJOIN, cash flows, INDEX `area_num` and the new
  AREAS, and are `#VALUE!` elsewhere as in Excel; an empty intersection
  is `#NULL!`. Checked against Excel 16.114 with a resaved workbook.
- **S** ~~`@` implicit intersection as an operator (SINGLE exists but is
  unreachable), and show CSE arrays as `{=...}` with fixed ranges. A plain
  (non-dynamic) formula calling an array function, such as `=SEQUENCE(3)`
  written without the dynamic marker, gives `#VALUE!` in Excel and spills
  in zcel today.~~ Done 2026-11-09. `@x` parses to SINGLE and round-trips
  as `_xlfn.SINGLE(x)`. A formula loaded without the dynamic marker is
  rewritten with `@` where Excel's own rules apply implicit intersection
  (`formula/legacy.rs`, checked case by case against Excel's `formula2`:
  ranges and range names in scalar places, legacy array functions such
  as ROW inside reducers, and the whole formula when it would spill;
  nothing inside SUMPRODUCT, LOOKUP or the dynamic-array functions), so
  `=SEQUENCE(3)` shows 1 as Excel does, not `#VALUE!` as this item
  guessed. Formulas entered with Ctrl+Shift+Enter keep their block
  (`CellInput::Array`, `Book::set_array_formula`): the result fills it
  exactly, `#N/A` where it runs out, the formula bar shows `{=...}`
  from every cell, and a part of the block cannot be edited or cleared
  on its own. Saving marks a formula dynamic when Excel would, so files
  round-trip without gaining `@`.
- **S** ~~Read value metadata (`vm`, `xl/metadata.xml`, `richData`) so a
  cached `#VALUE!` standing in for `#SPILL!`, `#CALC!` or a newer error
  shows as the error it is.~~ Done 2026-11-09 (`zcel_io/src/metadata.rs`):
  kept formulas and the cached-value comparison see the real error.
- **L** ~~External workbook references kept as opaque text with cached values.~~
  Done 2026-11-09, further than kept text: `[1]Sheet1!A1` and
  `'[Budget.xlsx]Sheet1'!A1:B2` parse (`Expr::External`), the
  `externalLink*.xml` caches are read into `Book::external_books`, and
  formulas read the cached cells (`#REF!` for a book or sheet the file
  could not refresh); files number the books and zcel shows their names.
  The link parts pass through a save; a reference to a book the file has
  no link part for is written as typed and cannot be made from zcel yet.
  `external.xlsx` (typed by Excel) checks it.
- **L** ~~Tables and structured references `Table1[Col]`, `[@Col]`, including
  the table model, header row, totals row, banding and the `table*.xml` parts.~~
  Done 2026-11-09 for the model and the references: `Book::tables` holds
  name, range, header and totals rows, columns (totals functions, calculated
  formulas) and style info read from the table parts; `Sales[Q1]`,
  `Sales[[#Headers],[Q1]]`, `Sales[[Q1]:[Q2]]`, `Sales[#All]`, `[@Q1]` and
  `Sales[[#This Row],[Q1]]` resolve to ranges when evaluated and when
  dependencies are linked, with Excel's `#VALUE!` for a row reference
  outside the table and `#REF!` for parts it lacks; row and column edits
  move tables; a formula naming an unknown table is refused on entry, as
  Excel refuses it. The parts pass through a save unchanged. Drawing
  tables (banding, filter buttons) and editing them stay in M6.
  `structured.xlsx` (29 formulas typed by Excel) checks the references.

**Semantics:**

- **S** ~~15-significant-digit equality and near-zero snapping so `0.1+0.2=0.3`
  is TRUE; truncate typed input to 15 digits; `DATE(1900,2,29)` should be 60.~~
  Done 2026-11-09. Comparisons (operators, criteria, lookups) are equal to
  15 significant digits (`nearly_equal`); a formula whose last operation
  is `+` or `-` snaps a result within rounding of zero to 0, and only
  then (`0.5-0.4-0.1` is 0, `1*(0.5-0.4-0.1)` is -2.8E-17, as in Excel);
  numbers in input and formula text are cut, not rounded, to 15 digits;
  DATE counts days on from the first of the month through the fake leap
  day, so `DATE(1900,2,29)` and `DATE(1900,1,60)` are both 60.
- **S** ~~Text-to-number coercion in arithmetic accepting `"10%"`, `"$1,000"`
  and dates as VALUE does.~~ Done 2026-11-09: text operands read as typed
  input (`"3:30 PM"+0`, `"1e3"+0`, `-"5"`); `"TRUE"+1` stays `#VALUE!`.
- **S** ~~COUNTIF numeric criteria matching numeric text; binary search in
  approximate MATCH, VLOOKUP, LOOKUP and XLOOKUP modes 2 and -2; array
  `if_not_found` in XLOOKUP.~~ Done 2026-11-09. Excel's rule turned out
  narrower than the item: numeric text equals a numeric criterion
  (`COUNTIF(r,5)` counts `"5"`) but is neither unequal to it (`"<>5"`
  skips it) nor ordered against it (`">4"` skips it). Approximate lookups
  run Excel's halving search (`binary_seek` in `eval/ranges.rs`), so
  unsorted data gives Excel's answers too; ties go right ascending and
  left descending. All checked by `semantics.xlsx`, 76 formulas saved by
  Excel with 0 mismatches.
- **M** ~~Circular references: compute downstream cells using 0 with a warning
  as Excel does, plus iterative calculation with max iterations and max
  change from `calcPr`. Rename `#CIRC!` to Excel's behaviour.~~ Done
  2026-11-09. Recalculation finds the cycles among the cells it could not
  order (strongly connected parts, `source_cycles` in `book/calc.rs`),
  shows them as 0 and lists them (`Book::circular_references`, the status
  bar's "Circular References: A1"), and computes what reads them from
  that; with iterative calculation on, each cycle is computed round and
  round in cell order until no value moves more than the allowed change.
  `calcPr` carries the options both ways. `#CIRC!` remains only for a
  name that refers to itself. Checked against Excel with an iterative
  workbook: the settled values agree to the allowed change, but Excel's
  saved values depend on how many recalculations ran before saving (a
  running total `=B4+A4` held 300 rounds' worth after one resave), so no
  such file sits in the corpus.
- **S** ~~Manual calculation mode, a public Recalculate All, and F9.~~ Done
  2026-11-09: `CalcSettings` on the book, Formulas menu (Calculate Now
  F9, Calculate Sheet Shift+F9, Calculate All Ctrl+Alt+F9, Calculation
  Options…), "Calculate" in the status bar while formulas wait. The
  options dialog offers fixed choices of iteration limits rather than
  typed values.
- **M** ~~Relative defined names and `Sheet1!Name`.~~ Done 2026-11-09.
  `Sheet1!Name` came with the reference forms. A definition with a
  reference part lacking `$` is stored relative to A1 and read relative
  to the cell using the name, round the sheet's edges (`Sheet1!A1048576`
  is the cell above), exactly as Excel does it (checked with a resaved
  workbook); dependencies follow the cell too. Since 2026-12-28 the
  Name Manager shows and takes the definition relative to the active
  cell, as Excel does.
- **S** ~~Excel limits: 8192 characters, 64 nesting levels, 255 arguments.~~
  Done 2026-11-09; the parser reports each as a formula error.

**Functions, by expected demand:**

- **S** ~~Trigonometry: SIN, COS, TAN, ASIN, ACOS, ATAN, ATAN2, SINH, COSH, TANH,
  DEGREES, RADIANS, SQRTPI.~~ Done 2026-11-09, with ASINH, ACOSH, ATANH,
  ACOT, COT, CSC, SEC, ACOTH, COTH, CSCH and SECH.
- **S** ~~TEXTBEFORE, TEXTAFTER, XMATCH, VALUETOTEXT, ARRAYTOTEXT, FORMULATEXT,
  SHEET, SHEETS, ISNONTEXT, DAYS360, NETWORKDAYS.INTL, WORKDAY.INTL, INDEX
  `area_num`.~~ Done 2026-11-09; `functions1.xlsx` (108 formulas saved by
  Excel) checks them with 0 mismatches.
- **M** ~~TEXTSPLIT, VSTACK, HSTACK, TAKE, DROP, CHOOSEROWS, CHOOSECOLS, EXPAND,
  TOCOL, TOROW, WRAPROWS, WRAPCOLS, TRIMRANGE.~~ Done 2026-11-09;
  `functions2.xlsx` (49 spilling formulas saved by Excel) checks all but
  TRIMRANGE, which Excel 16.114 does not have yet.
- **M** ~~LET (parser scope plus evaluation environment).~~ Done 2026-11-09:
  the evaluator keeps a stack of LET bindings (a name bound to a range
  stays a reference, so `LET(x, A1:A3, SUM(x))` works), and files get the
  `_xlpm.` prefix on parameter names that Excel requires.
- **L** ~~LAMBDA, MAP, REDUCE, SCAN, BYROW, BYCOL, MAKEARRAY, ISOMITTED and named
  LAMBDAs. Needs a function variant in `Value`.~~ Done 2026-11-09
  (`eval/lambda.rs`): functions are values (`Value::Lambda`, TYPE 128,
  `#CALC!` in a cell) closing over the LET and LAMBDA locals in scope;
  `LAMBDA(x,x+1)(2)` and `f(1)(2)` parse as `Expr::Apply`; a call of a
  name that is not a function calls the LAMBDA the defined name or local
  holds, recursion included (200 levels, then `#NUM!`); `[y]` optional
  parameters with ISOMITTED; a built-in passed by name (`MAP(A1:A3,
  SQRT)`). Files: `_xlpm.`/`_xlop.`/`_xleta.` prefixes both ways, and
  names are written through the same conversion. `lambda.xlsx` holds 57
  formulas Excel typed itself (0 mismatches). GROUPBY and PIVOTBY
  followed on 2026-11-13 (next item).
- **M** ~~GROUPBY and PIVOTBY.~~ Done 2026-11-13 (`eval/groupby.rs`):
  fields of several columns, automatic, hidden, generated and shown
  headers, grand totals and subtotals at the bottom or top, sorting by
  field or value columns (negative and array orders), filter_array, the
  table field relationship, PIVOTBY's relative_to, and built-in or
  LAMBDA aggregators, several at once in a row or column with optional
  labels; PERCENTOF added. Formulas are saved with `_xlfn.` before every
  newer function: before this, a formula that already held one prefix
  (REGEX*) left the rest bare, and TRIMRANGE was never prefixed. Checked
  against Excel 365 with `excel-oracle/groupby.xlsx` (41 formulas, 0
  mismatches), which fixed six differences: an empty field cell's group
  is labelled 0; the total reads "Grand Total" when subtotals show; shown
  PIVOTBY headers take three rows, the column field's name over the first
  value column; several value columns leave PIVOTBY's Total columns
  empty; a group's values reach built-in functions as an array (SUM skips
  a header's text); and a text result over an empty cell is `#VALUE!`
  for the whole formula. Gaps: headers with several column fields, and
  numeric functions over empty values, are unchecked; each group is
  gathered afresh, so large ranges are slow.
- **M** ~~SUBTOTAL and AGGREGATE (need hidden and filtered row information and
  nested-subtotal skipping).~~ Done 2026-11-09 (`eval/aggregate.rs`).
  Both forms skip hidden rows: a file cannot tell rows hidden by a filter
  from rows hidden by hand, and Excel treats every hidden row of a loaded
  file as filtered (checked: `SUBTOTAL(9)` over manually hidden rows gave
  the filtered total after a resave). Cells holding SUBTOTAL/AGGREGATE
  formulas are skipped; AGGREGATE's options and array form work.
- **S** ~~Descriptive statistics: GEOMEAN, HARMEAN, TRIMMEAN, AVEDEV, DEVSQ,
  KURT, SKEW, STDEVA, STDEVPA, VARA, VARPA, MODE.MULT, PERCENTRANK, FREQUENCY.~~
  Done 2026-11-09, with SKEW.P, PERCENTRANK.INC and PERCENTRANK.EXC.
- **M** ~~Regression: CORREL, PEARSON, RSQ, COVARIANCE.S/P, SLOPE, INTERCEPT,
  STEYX, FORECAST.LINEAR, TREND, GROWTH, LINEST, LOGEST.~~ Done 2026-11-09
  (`eval/matrix.rs`), LINEST/LOGEST with several x variables and the
  statistics rows; `functions3.xlsx` (97 formulas saved by Excel) checks
  this batch.
- **L** ~~Distributions: NORM.*, T.*, CHISQ.*, F.*, BINOM.*, POISSON, EXPON,
  GAMMA*, BETA*, LOGNORM, WEIBULL, HYPGEOM, CONFIDENCE.*, Z.TEST. Needs
  special-function numerics (erf, incomplete gamma and beta).~~ Done
  2026-11-09 (`eval/distributions.rs`): Lanczos ln Γ, series and
  continued fractions for the incomplete gamma and beta functions,
  AS241 for the inverse normal, bisection for the other inverses; the
  old names (NORMDIST, TDIST, CHIDIST, FDIST, BINOMDIST, CRITBINOM,
  GAMMADIST, BETADIST, LOGNORMDIST, WEIBULL, HYPGEOMDIST, CONFIDENCE,
  ZTEST, TTEST, …) alongside, plus T.TEST, CHISQ.TEST, F.TEST, PROB,
  PHI, GAUSS, STANDARDIZE, FISHER and FISHERINV. `functions5.xlsx` (120
  formulas saved by Excel) checks them.
- **M** ~~MMULT, MINVERSE, MDETERM, MUNIT; COMBIN, PERMUT, ROMAN, ARABIC, BASE,
  DECIMAL, SUMX2MY2 family, SERIESSUM.~~ Done 2026-11-09, with COMBINA,
  PERMUTATIONA and ROMAN's four concise forms.
- **M** ~~Database functions DSUM, DAVERAGE, DCOUNT, DCOUNTA, DGET, DMAX, DMIN,
  DPRODUCT, DSTDEV(P), DVAR(P).~~ Done 2026-11-09 (`eval/database.rs`):
  criteria rows OR together, cells AND, bare text matches the start of a
  value, as Excel does.
- **M** ~~Financial: EFFECT, NOMINAL, CUMIPMT, CUMPRINC, MIRR, SYD, VDB, ISPMT,
  PDURATION, RRI, FVSCHEDULE, DOLLARDE, DOLLARFR. Bonds and securities (PRICE,
  YIELD, DURATION, ACCRINT, COUP*, TBILL*) are **L** because of day-count
  conventions.~~ Done 2026-11-09 (`eval/securities.rs`), the securities
  included: PRICE, YIELD, DURATION, MDURATION, ACCRINT, ACCRINTM, the six
  COUP* functions, TBILLEQ/PRICE/YIELD, PRICEDISC, YIELDDISC, PRICEMAT,
  YIELDMAT, DISC, INTRATE and RECEIVED, on coupon schedules counted back
  from maturity and the five day-count bases. ODDFPRICE, ODDFYIELD,
  ODDLPRICE and ODDLYIELD followed on 2026-11-13 on quasi-coupon periods
  counted back from the first coupon or on from the last interest date,
  with Excel's separate short and long first-period formulas; ODDFYIELD
  is solved by Newton's method and ODDLYIELD in closed form. The same day
  they were checked against Excel 365 for Windows, which departs from its
  documentation in ways worked out by probing it (`securities.rs` lists
  them): quasi-coupon dates that drift through short months, ODDL*
  periods measured by their own days on every basis, a whole extra
  period before a month-end first coupon, and #NUM! for a first coupon
  off maturity's schedule. `excel-oracle/bonds.xlsx` holds 1,928 results
  Excel computed, and zcel matches all of them. Gap: ODDFYIELD for a
  negative yield returns the exact root where Excel's iteration does not.
- **M** ~~Engineering: DEC2BIN family, BIT*, DELTA, GESTEP, ERF, ERFC, CONVERT,
  COMPLEX and IM*.~~ Done 2026-11-09 (`eval/engineering.rs`): ERF to
  double precision after fdlibm, CONVERT with every unit group and the
  metric and binary prefixes, complex numbers written with 15
  significant digits as Excel writes them. `functions4.xlsx` (156
  formulas saved by Excel) checks this batch.
- **M** ~~REGEXTEST, REGEXEXTRACT, REGEXREPLACE.~~ Done 2026-11-09
  (`eval/regex.rs`, on the `regex` crate): Excel's return modes, `$n`
  replacements, nth and negative occurrences, Perl's rule for an empty
  match after a match; look-around and back-references are `#VALUE!`.
  Files get the `_xlfn.` prefix rust_xlsxwriter does not know yet.
- **M** ~~CELL and INFO.~~ Done 2026-11-09 (`eval/info.rs`): every CELL
  info type, with Excel's format codes as 16.114 reports them (currency
  formats come back as `,0`, fractions as `G`); INFO's numfile, recalc,
  origin, release, system, osversion and directory. Both are volatile,
  and formats, styles and widths trigger a recalculation of volatile
  formulas, as does the end of a load. `CELL("row")` without a reference
  is the formula's own cell, where Excel means the last changed one.
  `functions6.xlsx` (60 formulas) checks the batch.

**Number formats** (`zcel_core/src/format.rs`):

- **M** ~~Fractions `# ?/?`, `# ??/16`.~~ Done 2026-11-09: denominators
  by placeholder count (the last continued-fraction convergent that
  fits, as Excel picks: `7.0625` with `?/?` is `7`, not `7 1/9`) or fixed
  (`?/16`, `?/100`), improper fractions without an integer part, blanks
  as wide as the placeholders, rounding up into the whole.
- **S** ~~Conditional sections `[>100]`, colours `[Red]` reaching the renderer,
  text sections and `@`, `?` padding in the integer part, fractional seconds,
  engineering notation, literals inside digit runs.~~ Done 2026-11-09, with
  Excel's rules for which section a value takes and when it keeps its
  sign; `NumberFormat::render` returns the colour (`[Red]`, `[ColorN]`
  from the 56-colour palette), which the grid draws when the cell has no
  font colour of its own; engineering exponents are multiples of the
  integer placeholder count.
- **M** ~~Accounting alignment (`*` fill and `_x` padding, width-aware).~~
  Done 2026-11-09: `render` reports where the fill goes, and the grid
  draws the text in two parts with the fill character repeated between
  them. `_x` is still a plain space, not the width of `x`.
- **M** ~~Locale: LCIDs, localised month and day names, `[$-x-sysdate]`.~~
  Done 2026-11-09 for 18 languages (English, German, French, Italian,
  Spanish, Dutch, Portuguese, Swedish, Danish, Norwegian, Finnish, Polish,
  Russian, Czech, Hungarian, Japanese, Chinese, Korean); other LCIDs fall
  back to English, and `[$-x-sysdate]` and the `F800`/`F400` system tags
  use the format that follows them. Number separators stay en-US.
- **L** ~~Locale-aware formula entry (`;` separators, `,` decimals, localised
  function names) if non-English users become a target.~~ Done
  2026-11-13: formulas stay in the invariant en-US form in cells and
  files, and the editor and formula bar translate at the boundary for 19
  locales (`formula/locale.rs`). Decimal commas, `;` between arguments,
  array columns split by `.` (German, French) or `\` (elsewhere), and
  localised function names, TRUE/FALSE and error values for German,
  French, Spanish, Italian, Dutch and Portuguese (Portugal and Brazil),
  generated from LibreOffice's translations by
  `tools/formula_names/generate.py` with Excel's names put back where
  they differ (`formula/locale_names.rs`, MPL 2.0 like its source);
  strings, sheet names, defined names and table columns are left alone.
  Completion and argument hints show the localised names. Formulas >
  Formula Language chooses the language, which otherwise follows the
  system's (`settings.txt` in the config directory;
  `ZCEL_FORMULA_LOCALE` overrides at startup, until a menu pick). Gaps:
  function names in the other twelve languages stay English; dialogs (names, conditional formats,
  validation) take invariant formulas; plain numbers typed into cells
  keep a decimal point; error spellings and array separators outside
  the six languages are unverified, and no language has been checked
  against a localised Excel. The names in eight more languages and the
  dialogs came on 2026-11-15 (the formula localisation item in 0.2-C).

### M5. Stay fast: scale and performance

Exit: a 1,000,000-cell workbook with 50,000 formulas opens in under two
seconds, scrolls at the display refresh rate, and recalculates a single edit
in under 16 ms, with benchmarks in CI guarding against regression.

Met 2026-11-09, measured on the development Mac (Apple Silicon, 144 Hz
display) with `just perf-check`, `just bench` and `ZCEL_FRAME_STATS=1`:

| | before M5 | after |
| --- | --- | --- |
| open the workbook | 2.4 s | 0.40 s |
| recalculate one edit | 12.5 ms | 3.5 ms |
| recalculate everything | 146 ms | 25 ms |
| a frame while scrolling, window filling the screen | 23 ms | 6.95 ms |
| 10,000 exact lookups over 100,000 rows | about 100 s | 12 ms |
| insert a row | 1.06 s | 0.21 s |
| clone the book (each autosave) | 50 ms | 1 µs |
| save in place | 1.65 s | 1.45 s |

Saving was not worked on and is the slowest thing left: about half of
it is writing the package and a third merging it into the file already
there, and the writer makes up to seven passes over what it generated.
Also left for later: inserting a row re-parses the formulas it
rewrites, and formulas have a tree each rather than one per filled column.

- **S** ~~Criterion or divan benchmarks for load, save, full recalculation,
  single-edit recalculation, spill, lookup over 100k rows, and render-model
  construction; `just bench`; a regression check in CI.~~ Done 2026-11-09
  with divan: `crates/zcel_io/benches/engine.rs` (the engine and the file
  readers) and `grid.rs` (the app's `GridState`, compiled in by path since
  the app crate is a binary), both over the workbook the exit criterion
  names, built by `benches/workload.rs`. `just perf-check` runs
  `examples/perf_check.rs`, which fails when a budget is missed (open 2 s,
  one edit 16 ms, a screen of cells 2 ms, full recalculation 500 ms, save
  5 s); CI runs it with the budgets widened fourfold, since shared runners
  are slow and noisy. Baseline on the development Mac before any M5 work:
  open 2.4 s, save 1.1 s to a new file and 1.65 s over an existing one,
  full recalculation 146 ms, one edit 12.5 ms,
  200 exact lookups over 100k rows 1.9 s, inserting a row 1.06 s, the
  status bar's sums 3 to 4.5 ms per frame.
- **M** ~~Status bar aggregates computed incrementally or lazily rather than by
  scanning every occupied cell per frame.~~ Done 2026-11-09: the sums are
  worked out once per selection and state of the sheet
  (`zcel/src/state/stats.rs`) instead of on every frame; a selection of
  more than 20,000 cells (whole columns, a long drag) is summed once it has
  stayed the same for 120 ms, so dragging never adds up a column per mouse
  move.
- **M** ~~Style, format and merge lookup in O(log n) or O(1): compact layers
  into a per-cell style index on write, or keep an interval structure.~~
  Done 2026-11-09 with an interval structure: `book/spatial.rs` holds
  `Indexed<T>`, a list with an index built lazily from it (256-row tiles
  cut into bands and runs, built on first use; ranges taller than four
  tiles, such as whole columns, kept in one list rather than expanded).
  Any write through the list drops the index, so no mutation can leave
  it stale. Style layers, format layers, merges, hyperlinks, validation
  rules and conditional rules use it. A screen of 1,200 cells with
  100,000 style layers on the sheet went from 103 ms to 45 µs, with
  10,000 merges from 4 ms to 6 µs; the app's merge layer asks only for
  the merges on screen. Left linear: the overlap checks when a file with
  very many merges, links or rules loads, and `styled_cells`.
- **S** ~~Column offsets via a prefix-sum over custom widths instead of a scan
  per cell.~~ Done 2026-11-09 without the prefix sum: offsets are measured
  from the scroll origin, so `col_span` only needs the custom widths
  between the origin and the column, which `Book::col_widths_in` reads
  from the ordered map (as rows already did). With 200 custom widths a
  frame's offsets went from 746 µs to 76 µs.
- **S** ~~Do not bump the document revision (and rebuild the conditional
  formatting cache) on every mouse move during a column resize.~~ Done
  2026-11-09: the steps of a drag bump a separate resize counter that only
  the wrapped-row fit looks at; the finished drag is the one change.
  `ZCEL_FRAME_STATS=1` makes the app scroll a row per frame and print how
  long frames take (`zcel/src/workbook/frames.rs`).
- **S** ~~Fitting rows to wrapped text read every cell of the sheet and its
  style after every edit (found while measuring: 22 ms per edit on the
  million-cell workbook).~~ Done 2026-11-09: `Book::tall_style_ranges`
  lists the ranges whose style wraps text or sets a font size (layers,
  row and column styles, and the stored cell styles that do, kept as a
  list derived from the map and dropped on any write to it,
  `book/derived.rs`); the fit reads only those cells and measures a
  cell's text again only when its text, style or width changed.
- **M** ~~Wide-range dependents in an interval tree rather than a linear list;
  range reads larger than the stored-cell count should iterate the range's
  intersection with a row index rather than the whole sheet `HashMap`.~~
  Done 2026-11-09. Cells live in rows (`book/cells.rs`): each row a
  vector sorted by column, rows in pages of 64, pages and rows behind
  `Arc`, so a range read costs the rows it spans plus the cells it finds,
  the used range is O(1), and cloning a book (every autosave and
  background save does) copies a pointer per page: 50 ms to 1 µs for a
  million cells, with an edit copying only the row it touches. Every
  reference, small or wide, is in one index per sheet (`book/deps.rs`): a
  segment tree over columns with a centred interval tree over rows in
  each node, so finding a cell's readers and linking or unlinking a
  formula are logarithmic; the per-cell expansion of small ranges and
  the linear `wide` list are gone. Inserting a row moves rows whole and
  rewrites only the formulas whose text changes. On the million-cell
  workbook: one edit 12.5 ms to 5 ms, full recalculation 146 ms to 82 ms,
  inserting a row 1.06 s to 0.21 s, the status bar's sum of a small
  selection 3.2 ms to 0.2 µs and of a whole column 4.5 ms to 0.9 ms; the
  book's heap went from 303 MB to 170 MB. Left: inserting a row still
  re-parses the formulas it rewrites and recalculates every moved one;
  spill bookkeeping is still a hash map of covered cells.
- **M** ~~Lookup caching: sorted indexes or hash maps over lookup columns,
  invalidated by the dependency graph; avoid cloning and lower-casing strings
  per comparison.~~ Done 2026-11-09. Comparisons no longer allocate
  (`compare` works on references; a criterion compiles its pattern once).
  `formula/eval/index.rs` holds `LookupCache`, reached through
  `CellSource::lookup_cache`: a range searched a second time gets an
  index (sorted case-folded text hashes, sorted numbers confirmed with
  the 15-digit comparison, booleans), at most 64 ranges and four million
  positions, least recently used dropped first, behind a lock so
  threads can share it. Exact VLOOKUP, HLOOKUP, MATCH, XMATCH and
  XLOOKUP and the equality criteria of COUNTIF(S), SUMIF(S),
  AVERAGEIF(S), MINIFS and MAXIFS use it. The book drops an index when a
  cell inside its range changes what it shows: in `take` (typing,
  clearing, sort, undo), in `set_result` when a result changes, when a
  spill starts, moves or ends, when lines shift, and when a sheet goes;
  a result stored outside the range leaves it alone. 10,000 exact
  lookups over 100,000 rows went from about 10 ms each to 12 ms in all;
  one cold lookup takes 0.7 ms. Left scanning: nearest-match searches
  that are not binary, criteria other than equality, and the database
  functions.
- **M** Shared formula representation to cut per-cell `Expr` memory; share
  parsed defined names. Done 2026-11-09 as far as measuring pointed
  (`cargo run --release -p zcel_io --example heap_probe` prints what a
  cell of each kind costs), short of sharing one tree between formulas:
  - a number format's parsed form is shared between its clones and each
    code is parsed once (a date cell: 743 to 123 bytes);
  - rows, argument lists and dependency index nodes no longer allocate
    room for four entries to hold one, and an index node holding one
    reference holds it inline (a cell alone in its row: 472 to 120);
  - an `Expr` node is 32 bytes, not 64: a called function's name is a
    pointer to the one copy of that name (`FnName`), argument lists are
    boxed slices, and the rare wide variants are boxed.
  Together `=SUM(A1:D1)` went from 1,131 to 393 bytes and `=A1*B1-C1`
  from 1,578 to 652. Defined names were already parsed once and
  borrowed; only relative ones are re-read per formula. Not done: one
  tree shared by the formulas of a filled column, which differ only by
  row. The tree holds absolute cells and no record of which references
  had a `$`, so sharing needs references kept relative in the tree and
  an evaluator that offsets them, a change to every place that reads a
  reference. What a formula still costs is its own tree, its entry in
  the dependency index for each reference, and its text.
- **M** ~~Streaming xlsx read: parse the zip once (it is opened six times
  today), stream sheet XML rather than reading it into a `String`, and avoid
  calamine's dense bounding-box range for sparse sheets, which can allocate
  billions of slots.~~ Done 2026-11-09. `zcel_io/src/archive.rs` reads
  the file once and inflates each part at most once; every reader takes
  that archive instead of a path. `cells.rs` is zcel's own streaming
  reader for .xlsx and .xlsm, following calamine's rules case by case
  (shared formulas, cells without `r`, inline and rich strings, dates by
  style) and going straight from XML events to the book through
  `Book::load_value`, which stores a constant without parsing it again;
  the same pass collects styles, row attributes, array ranges and error
  metadata, so a sheet's XML is parsed once rather than about nine
  times. A sheet with A1 and XFD1048576 loads without a grid between
  them. Opening the million-cell workbook went from 2.4 s to 0.48 s.
  calamine still reads .xls, .xlsb and .ods (and builds its dense grid
  for .xls and .ods). Changed on purpose: a malformed cell no longer
  fails its whole sheet, and a bad merge reference no longer drops every
  merge. Left: each formula is parsed three times on load (checked,
  marked for implicit intersection, then stored), and saving rewrites
  the generated package in up to seven passes (1.5 s for a million
  cells).
- **S** ~~Zip limits: maximum uncompressed size, entry count and ratio, with a
  clear error.~~ Done 2026-11-09: 100,000 entries, 4 GiB inflated in
  total, and no entry over 32 MiB inflating to more than 400 times its
  packed size, checked against the declared sizes on opening and against
  the real bytes while inflating; `Error::PackageTooLarge` says which
  limit and which part.
- **M** ~~Multi-threaded recalculation of independent dependency-graph levels,
  once the engine moves from `Rc`/`RefCell` to `Arc` or an arena.~~ Done
  2026-11-09. The book is `Sync` (the `Rc`s left are inside one
  evaluation), so the formulas that become ready together, which read
  nothing of each other, are evaluated on up to eight threads against
  the book as it stands when there are 2,048 or more of them, and their
  results stored one by one in the batch's order, so the outcome does
  not depend on how the threads ran. A formula that turns out to read
  another of its batch (OFFSET, INDIRECT) runs again once that one is
  stored. `ZCEL_CALC_THREADS=1` turns the threads off. Full
  recalculation of the million-cell workbook went from 67 ms to 30 ms;
  what is left is building the order and the chains, which are serial.
- **M** ~~Render path: cache shaped text per cell and revision; consider a
  canvas-style paint for the grid body instead of one element per cell.~~
  Done 2026-11-09 with the canvas (`zcel/src/workbook/plain.rs`): a cell
  that is one line of text with nothing laid over it is painted straight
  onto a canvas under the rows, placed to the device pixel where its
  element drew it (screenshots of the two are identical), and a run of
  such cells in a row is one blank element that takes their clicks. The
  active cell, merged cells, wrapped or shrunk text, data bars, icons,
  links and fill characters keep elements of their own. Scrolling the
  million-cell workbook in a window filling a 1920 by 1080 screen (about
  830 cells) took 9.8 ms a frame with an element per cell, missing a
  144 Hz display's 6.9 ms, and holds 6.95 ms, every refresh, with the
  canvas. Shaped text is not cached by zcel: GPUI's line cache already
  carries it from frame to frame.

### M6. Beyond the grid: tables, charts, print

Exit: a workbook with tables, charts, images and print settings round-trips
unchanged, tables and charts render, and the user can print or export a PDF.

Met on 2026-11-09: `zcel_io/tests/m6_exit.rs` holds the round trip
(tables, charts, images, pivot tables and print settings come back
unchanged, their parts byte for byte) and the PDF export of every
sheet; tables and charts are drawn in the window and on the printed
page; every corpus file saved through zcel opens in Excel 16.114
without repair. Not tried: the Print button reaching a real printer.
The one item left open is the accessibility tree, which waits on GPUI.

- **L** ~~Tables (ListObjects) with banding, filter buttons, totals row and
  structured references (the parser half is in M4).~~ Done 2026-11-09.
  Drawing: the 60 built-in table styles (Light 1 to 21, Medium 1 to 28,
  Dark 1 to 11) are generated from ECMA-376's `presetTableStyles.xml`
  into `zcel_core/src/book/table_presets.rs` by
  `tools/table_styles/generate.py` and resolved against the file's
  theme; a file's own table styles are read from `styles.xml`.
  `book/table_styles.rs` gives each cell its style's elements in
  Excel's order of precedence (whole table, column and row stripes,
  first and last column, header and totals rows, corner cells), outer
  borders on each region's edges and inner ones between its cells;
  stripes count only the rows that show, as Excel's do under a filter;
  a cell's own fill, colours and borders win over its table's.
  Measured against the colours Excel displays for 12 styles: every
  fill, font and bold matches, tints within one step a channel.
  Filters: a `FilterScope` (the sheet's or a table's) runs through the
  filter API, so each table's header has its own buttons, value and
  condition menus, sort and undo. Editing (a Table menu, the cell
  menu's Table submenu, Cmd+T): Insert Table with or without headers,
  toggles for header row, totals row, banded rows and columns, first
  and last column and filter buttons, a style gallery, Resize, Rename
  (formulas follow) and Convert to Range (the look kept as cell
  formats, structured references turned into plain ones); a dropdown
  on a totals cell picks Average, Count, Count Numbers, Max, Min, Sum,
  StdDev, Var or None, written as `SUBTOTAL(1xx,[Col])`; typing under
  a table without a totals row adds a row (calculated columns fill
  in), typing beside it a column, and a formula typed into an empty
  column fills it; typing in a header cell renames the column and
  every formula that reads it; inserted and deleted columns join and
  leave the table; each command is one undo step. Files: table parts
  are written from the book (`zcel_io/src/package/tables.rs`): an
  unchanged table keeps its part byte for byte, a changed one keeps
  what zcel does not model in it (format ids, `xr:uid`s, query-table
  attributes, extensions), a removed one loses its part,
  relationships and content type, a new one gets a fresh part, and
  tables follow row and column edits into the file. Excel opens the
  resaved corpus tables and files with inserted rows, a converted
  table, a new table with totals and a `[@Count]` formula, and a table
  in a book first saved from CSV, all without repair. Gaps: showing a
  header or totals row is refused when the row it needs is occupied
  (Excel moves cells down); pasting under a table does not grow it and
  Tab from the last cell adds no row; what Convert to Range writes for
  structured references was not compared with Excel's; no resize
  handle on the table's corner, no pointing at a range with the mouse
  in Create Table, no editing of custom table styles; frame time on a
  very large styled table was not measured.
- **L** ~~Images in drawings: render anchored pictures, insert, move, resize.~~
  Done 2026-11-09. `Book` keeps each sheet's drawings back to front
  (`zcel_core/src/book/drawings.rs`): an anchor (two cells, one cell or
  absolute, in EMU, with what it does when cells move), a name,
  alternative text and a kind, which is a picture holding its image
  bytes or, for charts, shapes and the rest, just what the element is.
  Anchors follow inserted and deleted rows and columns, a copied sheet
  takes its pictures along, and every change is undoable. Files:
  `zcel_io/src/package/drawings.rs` reads each sheet's drawing part and
  the images it embeds (one image part is held once), and each drawing
  keeps the anchor element it was read from, so a save writes untouched
  ones back byte for byte, rewrites only the corners of one that moved
  (wrapped `mc:AlternateContent` anchors included), leaves out deleted
  ones, and adds an anchor, an image part, a relationship and a content
  type for a new picture; a sheet with no drawing part gets one, in a
  loaded file or a new book. In the window (`workbook/drawings.rs`):
  pictures are drawn over the cells at their anchors, scroll and zoom
  with the sheet and stay put in frozen panes; a click selects one, a
  drag moves it, eight handles resize it (a picture keeps its
  proportions from a corner unless Shift is held), arrows nudge it,
  Delete removes it, a right-click offers Bring to Front, Send to Back
  and Delete; Edit > Picture… and dropping an image file on the window
  insert one at the active cell. PNG, JPEG, GIF, BMP, TIFF, WebP and SVG
  are drawn; anything zcel keeps but cannot draw (EMF and WMF pictures until
  2026-12-24, shapes, and charts until the next item) shows as a dashed outline with
  its name and can still be moved or deleted. Excel opens files with
  moved, deleted and inserted pictures without repair and keeps them
  through its own save. A selected picture is copied and cut to the
  system clipboard as an image, and an image on the clipboard is pasted
  as a picture at the active cell. Gaps: a copied picture is pasted at
  its natural size, not the size it was shown at; charts and shapes
  cannot be copied; no cropping, rotation, effects or alternative-text editing; marker
  offsets are scaled to the cell, so a picture sized in pixels covers
  fewer cells than in Excel where zcel's columns are wider; a copied
  sheet leaves charts and shapes behind; linked (not embedded) pictures
  are reported, not shown.
- **L** ~~Charts: render the common chart types (column, bar, line, pie,
  scatter, area) from `chart*.xml`; editing after rendering is stable.~~
  Done 2026-11-09. A drawing whose frame holds a chart is read into a
  `Chart` (`zcel_core/src/chart.rs`, read by `zcel_io/src/charts.rs`):
  its plots and their series (name, categories, values, colours, line
  width, markers, single-point fills), title, legend position and the
  two axes (title, limits, major unit, gridlines, number format,
  direction), with the theme's accent colours. `Book::chart_data` reads
  the series from the cells as they are now (ranges, unions and defined
  names; hidden rows and columns left out when the chart says so) and
  falls back on the values the file cached where a formula names
  something zcel cannot read. `chart::layout` turns chart and data into
  plain marks (rectangles, lines, polygons, text) with no GPUI in it,
  so a printed page can draw the same thing: clustered, stacked and
  percent columns and bars, lines with markers and gaps, areas, pies
  and doughnuts, scatter plots, automatic axes on round numbers,
  Excel's series colours in rounds of the six accents, legends on any
  side. The window paints the marks over the cells and lays a chart out
  again only when the book or its size changes; a chart is selected,
  moved, resized, reordered and deleted as a picture is. The ranges a
  chart reads follow inserted and deleted rows and columns and renamed
  sheets, with undo, and a save writes the moved ranges into the chart
  part (every `c:f` in it, the ones zcel makes no use of included) and
  leaves an untouched part byte for byte. Checked against nine kinds of
  chart saved by Excel, and Excel opens the files with moved ranges
  without repair. Gaps: data labels, trendlines, error bars, secondary axes,
  3-D depth, radar, bubble, stock, surface and the newer `chartex` kinds
  (waterfall, treemap...) are not drawn, the last four kinds showing a
  frame that says so (making and editing charts followed on
  2026-11-13; see below); an axis title is set level, not turned on its
  side; text takes the window's font, not the chart's; a legend key is
  a square for every kind; chart sheets are kept but not shown; ranges
  do not follow cells that are moved by dragging or cut and paste, nor
  a deleted sheet; the caches in a chart part go stale until Excel
  refreshes them on open.
  Done 2026-11-13: making and editing charts. Edit > Chart and the
  toolbar's Chart dropdown make a clustered column, bar, line, pie,
  scatter or area chart of the selection, or of the data around the
  active cell, finding series as Excel does (headings name them, a first
  column of labels or dates holds the categories, a blank corner makes
  both labels, series run down the columns unless there are more columns
  than rows), placed two columns right of the data at 5 by 3 inches in
  the theme's accents. Edit Chart (Edit menu, context menu or a double
  click) changes the kind, title (text, a cell or none), legend and each
  series' name, categories and values; insert, edit and delete are each
  one undo step (`chart/edit.rs`, `workbook/charts.rs`). A new chart is
  written as a chart part with caches, a graphic frame, relationships and
  a content type in `dml-chart.xsd` order; a chart from the file is
  patched rather than rewritten, so an untouched part stays byte for byte
  (`package/chart_parts.rs`). Gaps: the written files were opened
  without repair by Excel 365 for Windows (PR #6, again 2026-11-14), not
  yet by Excel for Mac; changing the kind loses what the old plot area held beyond the
  model (data labels, trendlines, error bars, secondary axes), kept since
  2026-11-14 wherever the new kind can have them (0.2-A); no adding
  or removing series, no axis, colour or style editing, no pointing at
  ranges with the mouse. A new chart edited between two saves left its
  first part behind in the file; fixed 2026-11-14 (0.2-A).
- **M** ~~Sparklines (x14).~~ Done 2026-11-09. `Book` keeps each sheet's
  sparkline groups (`zcel_core/src/book/sparklines.rs`): kind (line,
  column, win/loss), the eight colours with their theme and tint, line
  weight, which points are picked out (markers, high, low, first, last,
  negative), the axis line, hidden cells, right to left, what an empty
  cell does, each end of the value axis (own, the group's, or set), the
  date range, and for each sparkline its cell and the range it reads,
  with a lookup by cell so that drawing a screen of them does not walk
  the sheet's. Cells and ranges follow inserted and deleted rows and
  columns and renamed sheets, with undo. Files: the
  `x14:sparklineGroups` extension is read and now written by the book
  (`zcel_io/src/package/sparklines.rs`), in a loaded file beside the
  extensions it keeps and in a new one. In the window each sparkline is
  painted in its cell (a merged cell whole) from the numbers as they
  are, laid out again only when the book changes; Edit > Sparklines
  puts a line, column or win/loss group beside the selected rows (or
  under a selected column) and Clear takes them off the selection, both
  undoable. Excel opens the files and keeps the groups through its own
  save. Gaps: no dialog for a group's options or colours (what a file
  sets is drawn and kept); points are evenly spaced even with a date
  axis; sparklines are not copied, filled or sorted with their cells;
  a copied sheet's sparklines still read the
  sheet they were copied from.
- **L** ~~Pivot tables: preserve first (M2), then render the cached result,
  then refresh, then edit.~~ Done 2026-11-09 for the compact layout.
  `Book` keeps each pivot table (`zcel_core/src/book/pivots.rs`): the
  cells it fills, where its records come from (a range, a defined name
  or a table), its fields with their items in the table's order and the
  hidden ones, which fields are rows, columns, filters and values (with
  the function of each: sum, count, average, max, min, product, count
  of numbers, standard deviations and variances), grand totals, style,
  and what each line and column of its body is. Tables and their
  sources follow inserted and deleted rows and columns and renamed
  sheets. Rendering: the cells are the file's; the look is the table's
  style, for which Excel's 84 built-in pivot styles are generated
  beside the table styles (`tools/table_styles/generate.py`; pivot
  presets number their formats from 0 where table presets count from
  1, settled against the colours Excel displays) and applied by region
  in `book/pivot_styles.rs`: header rows, the label column, lines that
  head a group, subtotals, stripes, grand total row and column; the
  fixture shows as Excel shows it, on screen and in print. Refresh
  (`Book::refresh_pivot`) works the table out again from its source as
  Excel's compact form lays it out: row fields down one column with
  each level indented under the one before and its subtotal on its own
  line, one or two column fields across the top with the outer one's
  totals, several value fields side by side, filters, hidden items,
  new items after the ones the table had, the table growing and
  shrinking and refusing to grow over cells that hold something. On
  `corpus/pivot.xlsx`, a table Excel itself refreshed and saved, a
  refresh in zcel gives Excel's cells exactly, and files zcel changed
  (data edited and refreshed, rows and columns exchanged, a new table)
  come back from Excel's own refresh with the cells zcel worked out.
  Files (`zcel_io/src/package/pivots.rs`): an untouched table keeps its
  parts byte for byte; one zcel refreshed or moved has its location
  and source rewritten in place and its cache marked `refreshOnLoad`,
  so Excel rebuilds its records rather than trust ones that are
  behind; one whose fields were rearranged, or that was made in zcel,
  is written as a definition with just the layout, which Excel fills
  in on opening; a removed table loses its parts and a cache nothing
  else reads; a book never saved before gets them too. Excel opens
  all of these without repair. Editing: a PivotTable menu with Insert
  PivotTable (from the selected data, on a new sheet), Fields… (a
  dialog placing each column of the data in rows, columns, values with
  a function, or filters, and the two grand totals), Refresh (Alt+F5),
  Refresh All and Convert to Values; every command is one undo step,
  and typing into a pivot table's cells is refused. Excel's scripting
  interface would not make a pivot cache, so the fixture began as a
  hand-written minimal definition that Excel rebuilt and saved. Gaps:
  values listed down the rows,
  several value fields under column fields, more than two column
  fields, calculated and grouped fields, values shown as a share or a
  difference, and sources outside the workbook are read, shown and
  kept but refused a refresh with the reason; a filter is set to an
  item only in the file (the dialog places filter fields, it does not
  pick their item); no sorting or filtering of items from the table,
  no drill-down, no slicers or pivot charts; a rearranged table's definition loses what
  zcel does not model in it (number formats per field, custom
  captions) until Excel rebuilds it; refreshing does not happen on its
  own when the data changes. Any step that writes into a pivot table's
  cells (typing, clearing, filling, pasting) is refused whole, at the
  place protection stops steps.
  On 2026-11-13 the outline and tabular layouts followed. Each field's
  form is read from its `compact` and `outline` flags, with
  `subtotalTop`, `insertBlankRow`, `defaultSubtotal` and the
  `fillDownLabels` extension, and a refresh lays each field out as it
  says: a column of its own for an outline or tabular field, subtotals
  at the top of the group or on a "Total" line under it, labels repeated
  down a group and a blank line after it, and the fields' names heading
  their columns in place of Row Labels and Column Labels. The PivotTable
  menu and a PivotTable submenu of the cell menu offer Excel's Report
  Layout, Subtotals and Grand Totals commands, each one undo step, and a
  table whose layout alone changed keeps its definition with just those
  attributes rewritten. The grids are compared in every test run with
  twelve layouts Excel for Windows arranged and refreshed
  (`pivot_layouts_match_excel`). Gaps: the classic layout is
  refused a refresh; no per-field layout dialog.
- **L** ~~Page setup dialog, print preview, print and PDF export with page
  breaks, headers and footers, print area and titles, scaling.~~ Done
  2026-11-09. `zcel_core::print` holds each sheet's `PageSetup`: paper,
  orientation, scale or fit to pages, margins, centring, gridlines,
  headings, page order, black and white, draft, how errors print,
  headers and footers (their `&L/&C/&R` strings with `&P &N &D &T &F &Z
  &A` and the bold, italic, underline, font, size and colour codes,
  first-page and even-page variants kept; since 2026-12-27 a new print
  area or titles keep the comment of their name, as `Name.Comment` was in
  Excel 365 after Set and Add to Print Area), print areas, title rows and
  columns and manual breaks; it follows inserted and deleted rows and
  columns and is copied with the sheet. `zcel_io/src/print.rs` reads
  and writes `printOptions`, `pageMargins`, `pageSetup`,
  `headerFooter`, the breaks, `fitToPage` and the `_xlnm.Print_Area`
  and `Print_Titles` names (which now follow sheet renames), keeping
  what the book does not model in them: the printer settings part,
  resolution, copies, `legacyDrawingHF`. Pagination
  (`print/paginate.rs`) and page layout (`print/layout.rs`) have no
  GPUI in them: pages of fills, lines and text in points, with fonts,
  alignment, wrap, shrink, text running over empty neighbours, merges,
  number formats as displayed, conditional formats, borders,
  gridlines, headings, headers and footers. `zcel_io/src/pdf.rs` is a
  PDF writer of our own that embeds TrueType subsets of the system's
  fonts with ToUnicode maps, so any script prints where an installed
  font covers it. In the window: File > Page Setup… (Page, Margins,
  Header/Footer and Sheet tabs), Print Area and Page Breaks submenus,
  Print… (Cmd/Ctrl+P) opening a preview drawn from the same layout and
  font files, and Export as PDF…; Print hands the PDF to Preview's
  print dialog on macOS, to `lp` on Linux and to the viewer's print
  command on Windows. Checked against Excel: `oracle pages` (new)
  reports Excel's breaks, and on eight test sheets (titles, scaled
  landscape, manual breaks, fit to pages, a print area with hidden
  lines) every break matched once zcel measured as Excel for Mac does;
  Excel opens the saved files without repair and reads every setting
  back. Settled with Excel on the way: with no print area printing
  starts at A1; manual breaks are ignored only along an axis fitted to
  a page count; `&N` is the total page count whatever the first page
  number. Pictures, charts and sparklines print too
  (`print/objects.rs`): each is placed by its cells in every part of a
  page it reaches, so one across a page break shows partly on each
  page, and the printed extent of a sheet takes them in; charts and
  sparklines go out as vector shapes and text, JPEG pictures as they
  are, PNG ones decoded with their transparency, and GIF, BMP, TIFF
  and WebP ones through the `image` crate's decoders. A second round
  the same day added: rotated and stacked text turned in the PDF (a
  page item of its own, written with a text matrix); data bars and
  icon sets; printing the selection or the whole workbook from a
  choice in the preview, the workbook's pages numbered straight on as
  Excel numbers them (since 2026-12-27 Different First Page and Different
  Odd & Even Pages count over the whole job too, and the pages after a
  sheet with its own first page number go on from it: seven books exported
  to PDF by Excel 365 are the cases of
  `first_and_even_pages_count_over_the_whole_job` in `print/job.rs`);
  View > Page Breaks, which draws automatic breaks
  dashed and manual ones solid in the cell area, paginating once per
  change; and the first-page and even-page headers and footers in Page
  Setup. Gaps: SVG pictures are left out of the page; rotated text is
  level in the preview (GPUI cannot turn glyphs) though turned in the
  PDF; rich text prints as one run; no complex-script shaping or
  right-to-left text; CFF-outline fonts are passed over for TrueType
  ones; ~~header pictures are kept, not drawn~~ (drawn since 2026-12-25);
  dates in headers print as
  `yyyy-mm-dd`; columns print at Windows Excel's widths, so Excel for
  Mac breaks pages somewhat differently; changing the page setup is
  not undoable; the Print button reaching a printer was not tried, nor
  the Linux and Windows print commands.
- **L** ~~Split panes with independent scrolling, and multiple windows on one
  workbook.~~ Done 2026-11-09. Splitting: View > Split cuts the view at
  the active cell (into quarters when that is the view's top left),
  View > Remove Split undoes it, and the bars are dragged to move them
  or off an edge to remove them. Panes side by side share rows and
  panes one above the other share columns; the pane last clicked is
  the active one, which the keyboard scrolls, and the wheel scrolls
  the pane under the pointer. Freeze Panes on a split view freezes at
  the bars. `zcel/src/state/split.rs` leaves the rest of the state as
  it was: entering a pane files away the scroll of the one left and
  takes up the new pane's origin and viewport, and the window
  (`workbook/split.rs`) draws each pane as a whole grid clipped to its
  place, so cells, the entry, outlines, drawings, sparklines and
  tables show in every pane scrolled to them. Files: the unfrozen
  `<pane>` is read into `Book::sheet_split` and written back (`xSplit`
  and `ySplit` in twentieths of a point, `topLeftCell`, `activePane`
  and a selection per pane); the bars land after the same rows and
  columns as in Excel, which opens the saved files without repair and
  reports the split where zcel put it. Windows: Window > New Window
  opens another window on the same book with its own sheet,
  selection, scroll, split and zoom; an edit, an undo or a save in one
  shows in the others at once; titles read `name:1`, `name:2`; closing
  one leaves the others, and the last asks about unsaved changes. Each
  window keeps its own `GridState` (the view) and the document (the
  book, the undo and redo history, the revision, the range marked for
  copying) is handed between them after every command, cheaply, the
  book being copy-on-write and history steps shared by `Rc`. Gaps:
  Freeze Panes on a split freezes from the sheet's first row and
  column, so rows scrolled out above the top pane are frozen too where
  Excel would hide them; no split boxes at the scrollbar ends;
  dragging a drawing past a split bar was not checked; with two
  windows open a reload after an outside change replaces the book in
  both. Settled with Excel: a split stays where it is when rows or
  columns are inserted, so zcel leaves it too, and undo has no panes
  to put back. Quit with several windows on an unsaved book was run on
  screen and fixed: it asks once, Cancel keeps every window, and Quit
  now runs deferred so the key window is not skipped. Since 2026-12-27
  the other windows wait while one has a dialog, a question or a running
  tool (`hold_siblings` in `workbook/windows.rs`): a dialog keeps
  addresses as typed, and a change made elsewhere moved the cells from
  under them. Measured in Excel 365 with two windows on a book: the Sort
  dialog disables every window; Goal Seek and Consolidate leave them
  enabled for pointing at cells, but a click and keys sent to the other
  window changed nothing. The ToolPak's and Solver's own dialogs could not
  be measured. Decided: only the same workbook's windows wait, not those
  of other workbooks. Held by the tests of `windows.rs`, one of which
  opens every dialog the ribbon has.
- **M** ~~Rich text runs in cells (read, render, write; editing later).~~
  Done 2026-11-09. `zcel_core::rich` has `RichText` (runs, with
  phonetic guides kept as raw XML) and `RunFont` (font name, size,
  bold, italic, single and double underline with the accounting kinds
  kept as written, strike, colour by theme and tint or by rgb,
  superscript and subscript; what zcel does not model in a run's
  properties is kept as written). Cells hold `Content::Rich`, undo
  uses `CellInput::Rich`, and `Book::rich_text` reads them. Shared and
  inline strings are read with their runs, and written by replacing a
  placeholder `<si>` with the runs in Excel's `rPr` order
  (`zcel_io/src/rich.rs`); Excel's runs come back byte for byte. The
  grid draws each run in its own font, size and colour on one
  baseline, raised and lowered runs smaller (`workbook/rich.rs`);
  wrapped cells are one paragraph of styled runs; print layout,
  preview and PDF draw a piece per run. Copy, paste, cut, fill, sort
  and row and column edits carry the runs; Paste Values and typing
  over the cell drop them, as Excel does. Gaps: in wrapped cells runs
  do not change size and super and subscripts are not raised; a run
  larger than the cell's font does not make the row taller unless the
  file stored the height; no editing of runs in the cell editor;
  indexed run colours are written back as rgb; phonetic guides
  survive a save but are not shown, and that survival was not checked
  in Excel for want of a fixture.
- **M** ~~Sheet and workbook protection enforced in the UI; encrypted files
  rejected with a clear message.~~ Done 2026-11-09. Model
  (`zcel_core/src/book/protection.rs`): `SheetProtection` with every
  allowed-action flag and a password, `ProtectedRange` for the ranges
  users may edit, `WorkbookProtection` for structure and windows, and
  `PasswordHash` for the legacy 16-bit hash and the salted, spun
  SHA-512/384/256 and MD5 ones (new passwords get SHA-512 with 100,000
  spins). `sheetProtection`, `protectedRanges` and `workbookProtection`
  are read and written by the book with hashes kept as written
  (`zcel_io/src/protection.rs`). Enforcement goes through one choke
  point, `GridState::push_change` (`state/protection.rs`): a step is
  put back at once and refused, with a message in the status bar,
  when on a protected sheet it writes a locked cell, formats, merges,
  changes conditional formats or validation, inserts or deletes
  lines, sorts locked cells, filters, changes tables or pivot tables,
  adds links, touches notes, drawings or sparklines, or resizes or
  hides lines, each as the sheet's flags allow; typing on a locked
  cell is refused before the editor opens; with the structure locked,
  adding, copying, deleting, renaming, moving, hiding, showing or
  recolouring a sheet is refused; hidden formulas are blank in the
  formula bar; the select-locked and select-unlocked flags apply to
  clicks and arrows. Commands in the Sheet menu: Protect Sheet…
  (password typed twice, the allowances as checkboxes), Unprotect
  Sheet…, Protect Workbook…, Unprotect Workbook…. Checked with Excel:
  zcel verifies Excel's SHA-512 hashes, Excel accepts the hash zcel
  writes (a wrong password leaves the sheet protected, the right one
  unprotects it), and the 16-bit hash matches openpyxl's. Encrypted
  files: an OLE file holding `EncryptedPackage` is refused as a
  password-protected workbook zcel cannot open yet, apart from an
  `.xls` under an `.xlsx` name and from a damaged file; the fixture
  was encrypted with msoffcrypto-tool and Excel asks for its password.
  Gaps: ranges with a password of their own cannot be unlocked (they
  stay locked); Format Cells can still flip the Locked flag where
  formatting is allowed; arrow keys stop at cells that may not be
  selected instead of skipping them; protected ranges do not follow
  row and column edits; live drags (a column's width, a drawing) snap
  back on release instead of being refused up front; protecting is
  not undoable and clears the undo history, as in Excel.
- **L** Accessibility tree once GPUI exposes one. Still waiting, checked
  2026-11-09: GPUI 0.2.2 has no accessibility API (no AccessKit, no
  role or label on elements), so there is nothing to hang a tree on.
  When it comes, the grid's cells are painted on a canvas rather than
  built as elements (M5), so the tree will have to be made from
  `GridState` (the cells on screen, the selection, the entry), not
  from the element tree.
  Update 2026-11-14: the API exists in `gpui-pre` 0.3.12, a crates.io
  snapshot of Zed (`zed@d2a4fb6`) that gpui-kit builds on
  (https://gpui-kit.com/docs/accessibility/). GPUI there sends a tree to
  the platform through AccessKit 0.24. An element with an id and
  `Element::a11y_role` writes its node in `write_a11y_info`, and
  `a11y_synthetic_children` adds nodes that are not elements through
  `A11ySubtreeBuilder` (`synthetic_node_id(key)`, `push_child(id,
  accesskit::Node)`), each a full node with its own bounds, which is what
  a canvas grid needs. Now scheduled as 0.2-E.

### M7. Ship it: packaging, releases, documentation

Exit: a user on macOS, Linux or Windows can download a signed build, double-
click an `.xlsx` to open it in zcel, and read what zcel does and does not
support.

- **M** ~~macOS `.app` bundle with Info.plist, icon, file type associations and
  `on_open_urls`;~~ Done 2026-11-10: `just bundle` (`tools/bundle/macos.sh`,
  stock macOS tools only) builds `target/release/bundle/zcel.app`, optionally
  a zip or dmg, signed ad-hoc unless `ZCEL_CODESIGN_IDENTITY` names an
  identity. Bundle id `org.zcel.zcel`; document types at rank Alternate,
  Editor for xlsx, xlsm, csv and tsv, Viewer for xls, xlsb and ods. Files a
  launch is asked to open now replace the empty Untitled window. The icon is
  a placeholder drawn by `tools/bundle/make_icon.py`. Gaps: Finder's Open
  With untested (`--universal` since added a universal binary).
  **L** including Developer ID signing and notarisation (needs a certificate).
- **M** ~~Linux: `.desktop` file, icon, MIME association, AppImage or Flatpak,
  and a Nix package derivation (the `shell.nix` is a dev shell only).~~ Done
  2026-11-13: `just appimage` (`tools/bundle/linux.sh`) builds
  `zcel-<version>-linux-x86_64.AppImage`; the release tarball gains an
  `install.sh` that puts zcel, its desktop entry, hicolor icons and
  AppStream metadata under `~/.local` or any `--prefix` (`--uninstall`
  removes them), listing zcel under "Open With" for every format it reads
  without becoming the default; `nix/package.nix` (through `default.nix`)
  installs the same files, laid out by `tools/bundle/linux_share.sh` for
  all three. Windows carry the app id `org.zcel.zcel` so Wayland and X11
  match them to the desktop entry. The release workflow builds the
  AppImage next to the tarball, and a path-filtered Nix workflow runs
  `nix-build`. Tested on a minimal Ubuntu 24.04, which needs
  `libxkbcommon-x11-0` at run time (now in the README). Gaps: no Flatpak,
  no aarch64 build, and the AppImage is unsigned.
- **M** ~~Windows: icon and resources, an installer (MSI or Inno).~~ Done
  2026-11-12: `crates/zcel/build.rs` embeds `assets/icon/zcel.ico` (made
  from the placeholder PNG by `tools/bundle/make_ico.py`) and version
  information in `zcel.exe` through `winresource`. `just installer`
  (`tools/bundle/windows.sh`, `tools/bundle/zcel.iss`) builds
  `zcel-<version>-windows-x86_64-setup.exe` with Inno Setup. It installs
  per-user by default (an all-users install is offered), adds a Start menu
  entry and an optional desktop icon, and registers a `zcel.Workbook`
  ProgID listed under each format's `OpenWithProgids`, so zcel appears in
  "Open with" without becoming the default, matching the macOS rank
  Alternate. Uninstalling removes all of it. The release workflow attaches
  the installer next to the zip. Tested by hand on Windows 11: silent
  install, open through the association, uninstall. Gaps: every file
  opens its own zcel process (no single-instance hand-off), no arm64
  build, and no MSI for managed deployment.
  **M** SmartScreen signing when a certificate exists.
- **M** ~~Release workflow: tag-driven builds for all three platforms with
  artefacts attached to a GitHub release, `cargo-dist` or a custom workflow,
  a CHANGELOG, a semver policy.~~ Done 2026-11-10: a custom workflow
  (`.github/workflows/release.yml`; cargo-dist would have duplicated the
  bundle script). A `vX.Y.Z` tag must match the workspace version; it
  builds a universal macOS `zcel.app` (zip and dmg, via the new
  `macos.sh --universal`, which joins both slices with lipo), a Linux
  x86_64 tarball on ubuntu-22.04 for an older glibc and a Windows x86_64
  zip (`tools/release/archive.sh`, `just archive`), then publishes a
  release with `SHA256SUMS` and the version's CHANGELOG.md section as notes
  (`tools/release/notes.sh`, `just notes`); `-rc.N` tags are marked
  pre-release, and a manual run is a dry run that publishes nothing.
  CHANGELOG.md holds the semver policy (what counts as public interface,
  data loss on save as a release blocker), the release steps and
  everything to date under Unreleased. Release builds on Windows no longer
  open a console window. On 2026-11-14 the workflow moved to Forgejo
  Actions (`.forgejo/workflows/release.yml`) with CI, building on the
  homelab, w11 and macmini runners and publishing a Forgejo release, and
  0.1.0 was released through it. Gaps: no Linux aarch64 or Windows arm64
  builds; artefacts are ad-hoc signed and unsigned until the signing
  items land.
- **S** ~~`[profile.release]` tuning (lto, codegen-units, strip, panic=abort),
  a pinned toolchain or an MSRV job, `cargo deny` for advisories and licences,
  `cargo doc -D warnings`, coverage.~~ Done 2026-11-10. The release profile
  uses thin LTO, one codegen unit, strip and panic=abort (the macOS binary
  went from 18.8 MB to 14.4 MB, and a clean release build takes about 3.5
  minutes); benches keep a quick-to-build profile. Since 2026-12-24 it
  unwinds again, so that a panic in resvg costs an SVG picture and not the
  program; the panic hook ends zcel on any other. CI gained `rustdoc` (-D
  warnings), `MSRV (1.88)`, `cargo deny` and a coverage job (cargo-llvm-cov,
  reported in the log and as an lcov artefact, not enforced). `deny.toml`
  allows MPL-2.0, CC0-1.0 and NCSA as well as the permissive licences, and
  fails on "unmaintained" notices only for direct dependencies; the ten
  unmaintained crates all arrive through gpui or image. One exception:
  ttf-parser (RUSTSEC-2026-0192), which usvg needs as well as our PDF fonts.
  The crates are marked `publish = false`. Recipes: `just doc-check`,
  `just deny`, `just msrv`. Gaps: no coverage threshold yet, and the
  new CI jobs have not run on GitHub yet.
- **S** Track gpui upstream to drop the `libc` pin; Dependabot ignores `libc`
  until then. Watch the future-incompatibility warnings for `block` and
  `proc-macro-error2` pulled in by gpui. Checked 2026-11-13: still
  needed. gpui 0.2.2 is the latest release, and through
  gpui_http_client it pulls zed-async-tar 0.5.0-zed with its default
  `xattr` feature, hence xattr 0.2.3, which uses `libc::ENOATTR` on
  Linux; libc 0.2.190 and 0.2.191 no longer define it there, and there
  is no newer xattr 0.2.x. Zed's main branch has moved to a git fork of
  async-tar, so the next gpui release should lift this.
  proc-macro-error2 2.0.1 (via stacksafe 0.1.4) still raises E0365
  (rust-lang/rust#127909); block 0.1.6 is macOS-only and unchecked
  here. Both are their latest versions and wait on gpui.
  Update 2026-11-15: lifted with the move to `gpui-pre` 0.3.12 (0.2-E,
  branch `03c/gpui-pre`), which drops zed-async-tar, xattr, stacksafe
  and proc-macro-error2; libc goes to 0.2.191 and Dependabot watches it
  again. block 0.1.6 stays (macOS). The Linux build that would prove it
  has not run yet.
- **S** ~~Release builds for PRs on macOS and Windows, not only after merge.~~
  Done 2026-11-13: the release workflow also runs on pull requests as a
  dry run (nothing is published; artefacts are kept for a week). To keep
  macOS minutes down on a private repository, a cheap Linux job builds
  only when a pull request touches the manifests, the toolchain pin,
  `build.rs`, `main.rs`, `assets/`, `tools/bundle/`, `tools/release/` or
  the workflow, or carries the `release-build` label. Gaps: an ordinary
  code change still meets the optimised build only after it is tagged
  unless someone adds the label.
- **M** ~~Documentation: a supported-functions list generated from the dispatch
  table, a keyboard shortcut reference, a known-limitations page, an
  architecture overview (storage, dependency graph, spill handling, layers),
  screenshots in the README, issue and PR templates.~~ Done 2026-11-13:
  `docs/functions.md` (from `function_names` and `signature`) and
  `docs/shortcuts.md` (from `key_bindings` and the menu labels) are
  generated by tests that fail when the pages drift (`just docs` rewrites
  them); `docs/limitations.md` and `docs/architecture.md` are written by
  hand. The README shows light and dark screenshots of a demo workbook
  (`tools/screenshots/demo.py`, captured by `capture.ps1` on Windows).
  The repository now has its own issue forms (the org's bug and feature
  forms plus one for files that open or save wrongly) and a pull request
  checklist. Writing the shortcut page found Ctrl+V bound to Paste Special
  on Windows and Linux; a test now fails when one binding shadows another.
  Gaps: the shortcut page is checked only on Windows and Linux, and its
  macOS section is written by hand; functions have no descriptions or
  categories (added 2026-11-15, 0.2-D); the limitations page needs
  updating by hand as gaps close;
  notes added on a sheet with threaded comments were not saved (found
  while writing the page; fixed 2026-11-13).

## After 0.1.0: the 0.2 plan

0.1.0 was released on 2026-11-14 with M0 to M7 done. What is left is one
open engine item, a few items waiting on others, and the gaps recorded on
items marked done. This section puts them in order for 0.2, using the same
principles: fidelity before features, Excel as the oracle. The entries
above keep the history; the items here say what to do next and point back
at the entry they come from. Drafted 2026-11-14.

Exit for 0.2: every part zcel writes has been opened by Excel without
repair, no edit or copy silently drops content, and the 0.2-A and 0.2-B
items are done. 0.2-C, 0.2-D and 0.2-E may slip to 0.3 without blocking the
release.

### 0.2-A. Trust what 0.1 writes

Exit: each writer added during 0.1 has been checked by `tools/oracle`
against Excel for Mac and Excel for Windows, and nothing zcel does loses
content that was in the file or on the sheet.

Status 2026-11-14: Excel 365 for Windows (build 20527) opens all 26
files `write_files_for_excel` writes (charts made and edited, threads
edited six ways, pivots in six layouts) without repair. That check came
with PR #6; the entries below that said otherwise were out of date.

- **S** ~~A new chart edited between two saves leaves its first part
  behind in the file (M6).~~ Done 2026-11-14. Saving in place, a new chart
  is matched to the part an earlier save wrote by its content, so once
  edited it got a part of its own and the earlier one stayed, related and
  listed but unused. A chart deleted from a file's sheet left its part
  the same way. `drawings::apply` now drops every chart relationship no
  anchor names, with the chart part, its relationships and what only they
  name (Excel's style and colours parts), keeping any part another
  relationship still names. Excel made `charts-src.xlsx` (two charts with
  their style and colours parts); a new chart saved in place, edited and
  saved twice more, and Excel's second chart deleted, both open cleanly
  in Excel 365 for Windows with the charts expected
  (`chart_parts_follow_the_charts_across_saves`, and two tests in
  `chart_editing.rs`). Excel for Mac (`tools/oracle/oracle open`) has not
  been tried on any written chart.
- **M** ~~Oracle pass over threaded comments (M2), and the header/footer
  VML part dropped on a sheet whose comments changed.~~ Done 2026-11-14.
  The pass was done with PR #6. The VML: `<legacyDrawingHF>` binds its
  drawing in by a relationship of the same type as the notes' drawing,
  and the writer dropped every relationship of that type on a sheet whose
  notes it owned; it now keeps the one `<legacyDrawingHF>` names
  (`package.rs`, `merge_sheet_rels`). Excel made `header-picture.xlsx`
  (a header picture beside a note); with the note changed or deleted,
  Excel opens zcel's save cleanly and still shows the picture.
  `header_pictures_outlive_the_notes_beside_them` and
  `header_pictures_survive_a_change_to_the_notes` keep it so.
- **M** ~~Check the pivot layout grids against Excel (M6).~~ Done before
  0.1.0: `pivot_layouts_match_excel` compares twelve layouts Excel
  arranged and refreshed, in every test run.
- **M** ~~Copies that leave things behind, on sheets: a copied sheet leaves
  charts and shapes behind, and its sparklines still read the sheet they
  were copied from (M6).~~ Done 2026-11-14.
  `Book::duplicate_sheet` keeps every drawing with the element it was
  read from, notes whose drawing part that was
  (`Book::drawings_file_sheet`), and renames the original sheet to the
  copy in its charts' and sparklines' ranges, leaving ranges on other
  sheets as they were, which is what Excel's own copy does. A save gives
  the copy a drawing part of its own holding the original's elements,
  with copies of their charts (styles and colours too) taken from the
  loaded file and their formulas patched; the image is shared, as in
  Excel (`package/drawings.rs`, `Sources`). A deleted sheet's drawing and
  charts now leave the file with it (`package::drawing_parts`). Excel
  made `sheet-copy.xlsx` (two charts, one also reading another sheet, a
  shape, a picture and sparklines); Excel opens zcel's copies (copied,
  copied twice, copied with the original deleted, saved twice) without
  repair and shows each copy's charts and shapes reading the copy.
  `a_copied_sheet_takes_its_charts_shapes_and_pictures_along` keeps it
  so. Still open: a copy saved, then saved again after its original was
  deleted, has its charts rebuilt and loses its shapes, since the second
  save cannot find the part they came from.
- **M** ~~Copies that leave things behind, in cells: sparklines are not
  copied, filled or sorted with their cells; notes do not copy or sort
  with cells (M2, M6).~~ Done 2026-11-14. Excel for Windows was asked
  what each does (COM, scripts kept out of the repo): Paste brings notes,
  threads and sparklines, the notes and sparklines already in the pasted
  area going (with Skip Blanks, notes nothing lands on stay); each copied
  group comes again as a new group, its ranges shifted as a formula's
  are, a range of the sheet copied from reading the sheet pasted on, and
  a copy whose range would leave the sheet left out. Paste Values,
  Formulas, Formats and Validation bring neither. A copied thread is a
  new thread with fresh ids. A cut moves them, and ranges anywhere
  reading cut cells follow; cut onto another sheet, Excel leaves the
  sparklines where they were, reading the moved cells, and so does zcel.
  Fills (Ctrl+D/R and the handle) add sparklines to the source's group
  and leave notes where they are. Sorting moves notes with their rows;
  sparklines stay put and read the same cells, as in Excel. Insert and
  Delete Cells and dragging follow from cut and paste. Each is one undo
  step (`clipboard.rs`, `fill.rs`, `book/sparklines.rs`, `book/notes.rs`,
  `book/sort.rs`); `a_paste_brings_notes_and_sparklines_and_undoes_with_them`,
  `a_cut_moves_notes_and_sparklines_and_their_ranges_follow`,
  `fills_carry_sparklines_into_their_group_and_leave_notes_as_excel_does`
  and `notes_move_with_their_rows_and_sparklines_stay_as_in_excel` keep it
  so, through a save and a load. Left: Excel refuses to paste sparklines
  transposed, where zcel pastes the cells and notes without them; a copy
  from another window brings notes but not sparklines.
- **S** ~~Changing a chart's kind drops data labels, trendlines, error bars
  and secondary axes from the plot area (M6).~~ Done 2026-11-14. The
  rewritten plot area now carries each series' `dLbls`, `trendline`,
  `errBars` and `extLst`, each plot's `dLbls` and the secondary value
  axis over from the part as written, wherever the new kind can have
  them. The rest follows what Excel 365 for Windows does when it changes
  the kind (`Chart.ChartType`) of the same chart: label positions the
  kind does not allow go, error bars along x go from all but scatter,
  `errDir` is named for all but bars, and a pie keeps only the labels.
  Excel moves a secondary series onto the primary axis; zcel keeps a
  second plot of the new kind on the secondary axes instead (Excel's own
  combination charts do the same), so nothing is lost but on a pie.
  Edit Chart warns before a kind drops something (`Chart::type_warning`),
  and trying a kind in the dialog no longer loses anything unless OK is
  pressed. Excel made `chart-extras.xlsx` (a column chart with labels, a
  linear trendline, error bars read from cells, and a line on a secondary
  axis); zcel's saves of it as each of the six kinds open cleanly in
  Excel 365 for Windows, which reports the labels, trendline, error bars
  and secondary axis on each (none of the last three on the pie)
  (`a_new_kind_keeps_labels_trendlines_error_bars_and_the_secondary_axis`,
  and two tests in `chart_parts.rs`). A kind change still rewrites the
  primary axes from what zcel models, losing their formatting and an
  axis title read from a cell, and drops point formatting (`dPt`).
- **S** ~~Compare what Convert to Range writes for structured references
  with Excel's (M6, tables).~~ Done 2026-11-14. Excel made
  `table-src.xlsx` (a table with calculated columns, a totals row, and
  references of every form in it, beside it, on another sheet and in
  three defined names) and converted it to `table-unlisted.xlsx`. Two
  differences, both fixed (`table_edit.rs`, `plan_unlist`): Excel names
  the table's sheet in every reference it writes, even on that sheet
  (`Data!$B2*Data!$C2`), and it rewrites defined names (`TotalQty` from
  `Sales[Qty]` to `Data!$B$2:$B$5`), which zcel left reading a table that
  was gone. Convert to Range now does both, and undoes them in one step.
  A legacy `INDEX` over a table column also read back with an `@` that
  Excel does not show (`formula/legacy.rs`). Excel refuses structured
  references in conditional formats and validation, so those read the
  table through a name, which is rewritten. Excel opens zcel's
  converted file cleanly, with the same formulas and names as its own.
  `converting_to_a_range_writes_what_excel_writes` compares every formula
  and name. A name reading this row of a table (`Sales[@Qty]`) is left
  as it is.
- **S** ~~Confirm with a fixture that phonetic guides survive a save in
  Excel (M6, rich text).~~ Done 2026-11-14. Excel for Windows writes no
  guides through COM unless Japanese is one of its editing languages
  (`Range.Phonetics` is null), so `make-excel-files.ps1` has Excel write
  the cells, puts guides into its shared strings the way Excel writes
  them, and has Excel open and save the result as `phonetic.xlsx`: Excel
  keeps them. zcel's save of it, with and without the source file, opens
  cleanly in Excel, and Excel's own save of zcel's file still has every
  guide, with its type and alignment. Fixed: the sheet's `<phoneticPr>`,
  carried over from the source, named a font that zcel's stylesheet does
  not have; it now names the first, as the strings' guides do
  (`package.rs`). `phonetic_guides_survive_a_save` keeps it so. Gaps: the
  guides' own font (Excel's 6-point one) becomes the workbook's first,
  and a cell's "show phonetic guides" flag (`ph="1"`) is dropped.
- **M** ~~Run the open check automatically.~~ Done 2026-11-14.
  `.forgejo/workflows/excel-oracle.yml` runs
  `tools/oracle/windows/resave-check.ps1` on the w11 runner nightly, by
  hand, and on pull requests labelled `excel-oracle`: it resaves the
  corpus and the excel-oracle files through zcel, runs
  `write_files_for_excel`, and opens all 75 results in Excel 365 for
  Windows, failing on a repair, an open error or a dialog and keeping the
  files that failed. The runner can drive Excel: the scheduled task starts
  it at logon in the user's desktop session, and a job run through it
  makes and quits an Excel. A file with half a sheet cut off is opened as
  a canary and must fail, so a check that stopped seeing repairs fails
  too. `open-check.ps1` now watches and stops only the Excel it started,
  tries a file that did not open cleanly twice more (a stopped Excel makes
  the next one start with a safe-mode prompt), and exits 1 on a failure.
  New writers get the check by adding their files to
  `write_files_for_excel`. Not yet seen on the runner itself: the first
  scheduled run will be the first.

### 0.2-B. Finish the editing that 0.1 started

Exit: features that can be shown but not fully edited can be edited for
the common cases, and the gaps left are listed in `docs/limitations.md`.

- **L** ~~Chart editing (M6): add and remove series, axis, colour and style
  editing, picking ranges with the mouse.~~ Mostly done 2026-11-15; the
  chart style is left. Edit Chart adds and removes series, sets a
  series' colour (automatic, the theme's accents or Excel's standard
  ten), a line's width and markers, the primary axes' titles, bounds,
  unit and number format and the value axis' gridlines, and each range
  field has a Pick button: the dialog steps aside to a line above the
  grid, a drag (Shift+click to extend, the wheel to scroll) writes the
  range as `=Sheet1!$B$2:$B$5`, Enter keeps it and Esc puts the field
  back (`chart/edit.rs`, `workbook/charts.rs`). A chart from a file is
  patched where these are (`package/chart_parts/edits.rs`): a deleted
  `ser` goes, a new one is written after the others, a colour replaces
  only the fill in the series' `spPr`, an axis gets only its `scaling`,
  `majorUnit`, `numFmt`, `title` (keeping its font) or gridlines changed,
  so nothing else in the part is rewritten. Excel 365 for Windows was
  asked what each does (COM): a deleted series leaves the others their
  `idx`, so their colours, and closes up `order`; a new one takes the
  lowest free `idx`, comes last and has its siblings' look in its own
  accent; a picked colour is a solid `srgbClr` (an accent a `schemeClr`);
  a line's colour and width go to its `ln`; bounds are `max`/`min` in
  `scaling`, the format a `numFmt` with `sourceLinked="0"`. zcel does
  the same. Excel made `chart-edited.xlsx` from `charts-src.xlsx` with
  the same edits; zcel's edits of `charts-src.xlsx` read back as Excel's
  do, with Excel's `idx`, `order` and colours in the parts. That save
  (`chart-edits-as-excel.xlsx`), and a chart of zcel's given the same
  kinds of edit written whole and patched into an earlier save, open
  cleanly in Excel 365 for Windows, which reports the series, colours,
  widths, markers, axis titles, bounds, unit and format zcel set
  (`chart_edits_match_excel`;
  `series_colours_and_axes_edited_in_place_and_saved_again_unchanged`;
  `series_are_added_and_removed_as_in_excel`,
  `colours_widths_and_markers_go_where_the_kind_draws_them`,
  `axes_take_titles_bounds_units_and_formats`; and five dialog tests in
  `workbook/charts.rs`, `a_range_picked_on_the_grid_goes_into_the_field`
  among them). Left: the chart style (Excel's numbered styles, which strip
  the formatting, and Change Colors' palettes) and per-point colours;
  the secondary value axis; axis titles read from cells, which show
  empty and become text when typed into; picking on another sheet or
  whole rows and columns; a new series' look comes from the one before
  it where Excel's comes from the chart style.
- **M** ~~Draw data labels, trendlines, error bars and secondary axes, in
  that order of frequency in the corpus (M6, the drawing half of the
  chart item).~~ Done 2026-11-15. A chart part's `dLbls`, `trendline`
  and `errBars` are read into `SeriesDetail` and its secondary value
  axis into `Chart::secondary_value_axis` (`charts.rs`), and
  `chart::layout`, which the window and the printed page share, draws
  them. Labels show the value, category, series name and a pie's share,
  in the cells' number format or their own, with Excel's separator (a
  comma; a new line on a pie), at the file's position where the kind
  allows it and else the kind's default (outside the end of clustered
  bars, centred when stacked, right of a line's points, best fit on a
  pie). Trendlines (linear, exponential, logarithmic, polynomial,
  power, moving average) are fitted by least squares as LINEST fits
  them, with forecasts and a set intercept, labelled with their
  equation and R² as Excel writes them (five significant figures, no
  more than four decimals), and named in the legend as Excel names
  them. Error bars reach a fixed amount, a percentage, standard
  deviations about the series' mean, the standard error (STDEV.S/√n)
  or values read from cells. The automatic axes take in the error bars
  and trendlines, as Excel's do, and plots on the secondary axes get a
  scale of their own, labelled on the far side. Excel made
  `chart-draw.xlsx` (`make-chart-draw.ps1`: ten charts, and LINEST over
  their data on a Fit sheet); zcel's fits match LINEST to six figures,
  its trendline labels read as Excel's own (`Trendline.DataLabel.Text`),
  and its drawing of each chart was set beside Excel's
  (`Chart.Export`): label places, error-bar reach and both axes' scales
  agree (`trendlines_fit_as_excels_linest_and_label_them_alike`,
  `error_bars_reach_as_far_as_excel_draws_them`, five layout tests in
  `chart.rs` and three in `tests/chart_drawing.rs`). Left: labels that
  overlap are not moved apart and a pie's best-fit labels stay inside
  their slices; leader lines, label fonts and fills, labels and
  trendline labels placed by hand, error bars on percent-stacked plots
  and a secondary category axis are not drawn. Excel steps an
  automatic axis by the chart's height (often by 5 where zcel steps by
  10), which is older than this item.
- **M** ~~Tables (M6): showing a header or totals row moves cells down, as
  in Excel, rather than being refused; pasting under a table grows it; Tab
  from the last cell adds a row; a resize handle on the corner.~~ Done
  2026-11-15. Excel 365 for Windows was asked first (COM, and the Tab key
  sent to it): showing the totals row inserts cells in the table's columns
  under it, even over an empty row, so what is below moves down a row and
  cells beside it stay; a table or merged cell within the columns moves
  too, one across their edges stops the move, and Excel then takes an
  empty row under the table or refuses. The header row takes a free row
  above, or else the table and what is under it move down a row. Tab from
  the last data cell adds a row the same way (above a totals row), fills
  the calculated columns and goes to the row's first cell; the typing
  before it is a step of its own. A paste within a table's columns that
  reaches past its last row grows it (not across a gap, wider than the
  table, under a totals row or over another table), and one beside it
  adds columns. `Book::plan_insert_cells` (`book/insert_cells.rs`) works
  out what follows the moving cells as Excel's Insert Cells does: ranges
  reaching into them grow, names and conditional formats move (a rule
  across the inserted cells is split around them, as Excel splits it),
  tables move or grow; the cells, their formulas, validation, notes and
  sparklines move by a cut and paste. The table's corner has a resize
  handle; with a totals row, the row moves to the new end, as Excel's
  Resize does. Each is one undo step (`state/tables.rs`). Excel made
  `table-rows-src.xlsx` and its four edits; zcel's edits of it give the
  same cells, formulas, values, tables, names, rules and validation
  (`table_rows_move_the_cells_below_as_excel_moves_them`, with
  `showing_the_totals_row_moves_the_cells_under_it_down_as_in_excel`,
  `showing_the_header_row_moves_the_table_down_when_the_row_above_is_taken`,
  `pasting_under_a_table_grows_it`, `tab_from_the_last_cell_adds_a_row`,
  `the_resize_handle_resizes_the_table_in_one_step` and the tests in
  `insert_cells.rs`), and Excel opens zcel's saves of the four edits and a
  resize cleanly (`write_table_files_for_excel`, now run by
  `resave-check.ps1`). Left: Excel's paste replaces the conditional
  formats where it lands, zcel's keeps them; Excel unmerges a merged cell
  across the columns when the header row moves the table (with alerts
  off), zcel refuses. (Charts, hyperlinks, split validation and Insert
  and Delete Cells from the menu followed in 0.3-A.)
- **M** ~~Notes and threaded comments (M2): multi-line editing in the bar,
  editing any of your own replies, writing mentions, keeping note boxes
  where the file placed them.~~ Done 2026-11-15. In the note bar Enter
  breaks the line and Ctrl+Enter (Cmd+Return) saves or posts, as
  Microsoft documents Excel's comment box (Ctrl+Enter posts); Alt+Enter
  breaks it too, the bar grows to six lines and Up and Down move between
  them. Edit Comment opens your last comment and Earlier and Later step
  through the others you wrote, the card marking the one being edited;
  Excel writes no mark of an edit (a reply edited through its object
  model keeps its `id` and `dT`, and `CT_ThreadedComment` has no such
  attribute), so zcel writes none either. Typing `@` in a comment offers
  the workbook's people by name or word; Tab or a click takes one, and the
  posted comment has a `<mention>` (UTF-16 `startIndex` and `length`) for
  each `@Name` picked, naming a `PeoplePicker` person as Excel does:
  Excel resaving zcel's file rewrote a mention of a local person to a
  new `PeoplePicker` one, and keeps zcel's now unchanged. Mentions are
  modelled (`CommentMeta::mentions`) and follow their names when a
  comment is edited, instead of being dropped. A note keeps its VML
  anchor and `x:Visible` (`NoteBox`): its box is drawn across the cells
  the anchor names, a visible note is shown all the time, and a save
  anchors the writer's shapes where the file had them. Excel places a box
  by the anchor alone (a file with only the `style` changed opens with
  the box where it was); rows inserted above move it, a cut takes it
  along, a copy's goes beside its new cell keeping its size, and editing
  the text keeps it, all as Excel does (checked through COM). Excel made
  `notes-src.xlsx`; `notes-lines.xlsx`, `notes-boxes.xlsx` and
  `notes-mentions.xlsx` from `write_files_for_excel` open cleanly in Excel
  365 for Windows, read back through COM with the line breaks, boxes and
  mentions expected (`notes_and_comments_keep_their_line_breaks`,
  `an_earlier_reply_edited_keeps_its_id_and_time`,
  `note_boxes_stay_where_the_file_placed_them`,
  `mentions_are_written_and_read_back`,
  `note_boxes_move_as_excel_moves_them`,
  `a_mention_is_offered_while_typed_and_written_when_posted`,
  `any_of_your_own_replies_can_be_edited`,
  `a_placed_note_box_is_drawn_where_the_file_put_it_and_kept`). Left:
  boxes cannot be moved or resized in zcel, and the VML `style` beside
  the anchor still gives the default place (Excel ignores it); only
  people already in the workbook can be mentioned; Excel's "Edited"
  label was not checked in its window, only what the file holds; Excel
  for Mac has not opened these files.
- **M** ~~Sheet protection (M6): unlocking ranges that have their own
  password, arrow keys skipping cells that may not be selected, protected
  ranges following row and column edits, refusing live drags up front.~~
  Done 2026-11-15. Ranges with a password: typing into one of their
  cells, F2, or a paste, delete or move that reaches one asks for the
  password in an Unlock Range dialog (`GridState::take_unlock_request`,
  `unlock_range`), and typing carries on once it is given. As Excel 365
  for Windows does, the password opens every range of the sheet under
  it, not other sheets', and they lock again when the sheet is
  protected anew (`Book::unlock_ranges`; `ProtectedRange::unlocked` is
  never saved); both the spun SHA-512 hash Excel writes and the legacy
  `password` are accepted. Selection: with only unlocked cells
  selectable, Excel moves Left, Right, Tab and Shift+Tab to the next or
  previous unlocked cell a row at a time, Up, Down, Enter and
  Shift+Enter a column at a time, both round the sheet's ends; Home and
  Ctrl+Home go to the first unlocked cell; Ctrl+arrows and Shift+arrows
  do nothing; and only the Locked format counts, an editable range not
  making its cells selectable (`Book::next_unlocked`,
  `GridState::select_limit`). Ranges follow inserted and deleted lines as
  Excel's sqref does, which is not how references move: inserting on the
  line just after a range grows it, and a range all deleted goes
  (`ProtectedRange::after`, undone with the lines). Drags: resizing rows
  or columns without formatRows or formatColumns, dragging or resizing a
  drawing without objects, and moving (not copying) a selection that
  holds locked cells are refused on mouse down (`may_resize`,
  `may_drag_drawing`, `may_move_selection`); Excel lets an unlocked
  selection be dragged and shows the fill handle on a protected sheet,
  so the fill handle is still checked on release. Excel made
  `protection.xlsx` (`make-protection.ps1`); `protection-keys.ps1` types
  at it in a visible Excel and its answers are the tests
  (`keys_skip_cells_that_may_not_be_selected_as_excels_do`,
  `typing_in_a_range_with_a_password_asks_for_it`,
  `protected_ranges_follow_inserted_and_deleted_lines`,
  `drags_protection_would_refuse_do_not_start`,
  `the_next_unlocked_cell_goes_as_excels_tab_and_enter_do`,
  `ranges_move_with_lines_as_excels_do`,
  `a_password_unlocks_every_range_it_opens_until_protected_again`,
  `excels_range_passwords_are_read_and_open_their_ranges`). The range
  moves were read from Excel through COM. zcel's
  `protection-moved.xlsx` (Excel's ranges moved two rows down, one
  rewritten under the legacy hash) opens cleanly in Excel 365, which
  asks for and takes both passwords where zcel moved the ranges. Left:
  no Allow Edit Ranges dialog; the mouse can drag a selection over
  locked cells where only unlocked ones may be selected; Page Up, Page
  Down and Ctrl+End do nothing there; Format Cells can still flip the
  Locked flag (see `docs/limitations.md`).
- **M** ~~Pivot tables (M6): refresh for values listed down the rows, several
  value fields under column fields, more than two column fields; a filter
  set to an item from the dialog; a per-field layout dialog.~~ Done
  2026-11-15. Several value fields are a level of the rows or the
  columns of their own (`PivotDim::Values`, Excel's "Σ Values", read
  from the `-2` field and `dataOnRows`), at any place among the fields
  there, and a refresh lays out any number of column fields: an outer
  field's subtotals go under its group, one for each value field where
  the values are below it ("North Sum of Amount"), the grand totals are
  one for each value field ("Total Sum of Units"), a field with only the
  values under it has none, and a filter's name and item ("(All)" when
  it has none) go above the table, which moves down to make room. The
  PivotTable Fields dialog sets a filter to one of its items and says
  where several values go (across the top or down the side, first or
  after a field), and Field Settings (both PivotTable menus) lays out
  the field at the active cell: subtotals off, at the top or at the
  bottom, compact, outline or tabular, repeated labels, a blank line
  after each item, and items with no data (`showAll`), each one undo
  step. Excel for Windows arranged and refreshed sixteen more layouts
  (`make-excel-files.ps1`: values down the rows in four places and
  forms and with no column fields, values across the top inner, outer,
  tabular and under two fields, three column fields compact and tabular,
  a filter set to an item, and four tables whose fields Field Settings
  set one by one), and `pivot_layouts_match_excel` refreshes all 28 and
  compares every cell, the filters above them, and what each line and
  column is. What zcel writes for each is what Excel wrote: the fields
  on each axis, `dataOnRows`, `dataPosition`, the `rowItems` and
  `colItems` with their `i` for the value field, each field's attributes
  (`showAll` among them) and the filter's `pageField item` with the
  items it names (`excels_layouts_are_written_as_excel_writes_them`,
  `each_fields_settings_are_written_as_excel_writes_them`). A filter's
  item is written into the file's own definition when it alone changed,
  and its value is added to the cache's shared items when the cache
  lacks it. Excel 365 for Windows opens without repair the eleven files
  of the new kinds zcel writes (values down the rows and across the top
  written afresh, three column fields, filters set and cleared in
  Excel's definition and in a table made in zcel, fields laid out from
  Field Settings), and once it has refreshed them on opening shows the
  grids zcel worked out, line for line (`dump-content.ps1` now prints
  pivot tables). Tests:
  `values_down_the_rows_are_a_level_with_totals_for_each`,
  `values_across_the_top_go_under_or_over_the_column_fields`,
  `three_column_fields_nest_with_a_total_for_each_group`,
  `filters_go_above_the_table_with_the_item_they_let_through`,
  `a_fields_layout_is_set_from_its_label_and_undoes`,
  `the_dialogs_places_become_the_tables_layout`. Left (in
  `docs/limitations.md`): a filter set to several items; "show items
  with no data" on a field above one that does not; Field Settings'
  choice of subtotal functions and its print settings; and a filter on a
  column of numbers no table in the file used as a field, which a save
  leaves letting everything through. Calculated and grouped fields and
  "show values as" are **L** and can wait for 0.3.
- **S** ~~Sparkline group options and colours in a dialog; evenly spaced
  points replaced by date-axis spacing where the group asks for it (M6).~~
  Done 2026-11-15. Insert > Sparklines > Options… (`sparkline_dialog.rs`)
  sets the kind, the high, low, first, last, negative and marker points,
  the eight colours, the line weight, each end of the value axis (each
  its own, same for all, or a typed value), show axis, right to left,
  the date range, empty cells and hidden data, for every group with a
  sparkline in the selection, as one undo step; a date range must be
  cells as many as each sparkline reads. With a date range, points sit
  a day's slot apart in date order and a value with no date is left out;
  without, each value has a slot of its own, a point in the middle of it
  (Excel's line never ran edge to edge), columns seven tenths of a slot.
  First and last stay the first and last values right to left, as in
  Excel, where zcel had swapped them. The date range now follows row,
  column, cut and sheet name edits. Excel made `sparkline-dates.xlsx`;
  its pictures of those cells (`Range.CopyPicture`) placed every column
  and line end within 1.5 pixels of zcel's layout
  (`sparklines_are_spaced_by_date_as_excel_spaces_them`,
  `a_date_axis_spaces_points_by_date_as_excel_does`). Excel opens zcel's
  `sparkline-options*.xlsx` cleanly and `dump-content.ps1` (now listing
  sparkline groups) reads back every option zcel set. That check found
  that Excel ignored every sparkline zcel had ever written: Excel matches
  the extension's `uri` letter for letter, and zcel wrote `4FD2` for
  Excel's `4fd2`. Left: a style gallery, Group and Ungroup, editing a
  group's ranges and cells, theme colours in the palette.
- **S** ~~AutoFilter conditions set from the menu, not only lists (M2).~~
  Done 2026-11-15. The Number, Text and Date Filters rows (from
  2026-11-09) already set comparisons, Between, Top 10, the averages,
  Begins With, Contains and the date periods; Date Filters now also has
  Equals, Before, After and Between (a typed date is kept as its serial,
  a typed number as the number, as Excel writes them), Next and Last
  Quarter, Next Year and Excel's All Dates in the Period (each quarter
  and month), in a list that scrolls. Excel made `filters.xlsx`, 26
  sheets each filtered by one condition through its automation; zcel
  filtering them again hid other rows than Excel on several, all fixed:
  a number condition no longer matches text (text "10" passes `<>10`,
  fails `>=1`), a text condition or wildcard no longer matches a number,
  `~` escapes a wildcard, "does not equal" nothing (Excel writes a
  space) shows the cells that are not empty, and Top N percent rounds
  down to one at least (Excel showed 3 of 7 for 50%). The writer leaves
  out `operator="equal"` and writes top 10's `filterVal`, the average's
  `val` and a period's `val` and `maxVal`, kept in a new
  `ColumnFilter::bounds` when rows are filtered and read back from
  files. Every sheet now hides Excel's rows and saves the
  `<filterColumn>` Excel wrote, byte for byte
  (`autofilter_conditions_hide_the_rows_excel_hides_and_are_written_as_excel_writes_them`,
  `numbers_meet_numbers_and_text_meets_text_as_in_excel`,
  `periods_run_as_excel_writes_them`); Excel opens zcel's
  `filters-new.xlsx` cleanly and `dump-content.ps1` (now listing filter
  conditions) reads back each operator and criterion zcel set. Left: a
  Custom Filter dialog, colour and icon filters from the menu, and the
  relative periods checked against the rows Excel hides (their dates
  move with today).
- **S** ~~Rich text (M6): runs in wrapped cells change size, super and
  subscripts are raised, a larger run makes the row taller.~~ Done
  2026-11-15. Wrapped rich text is broken into lines by zcel
  (`workbook/rich.rs`, `lay_out`) rather than by GPUI's paragraph, whose
  runs cannot change size: each run is measured in its own size, a word
  across runs (`H2O`) stays whole, and each line is as tall as its
  tallest run, a raised or lowered run 15% taller. Super- and subscripts
  are drawn at seven tenths, raised half the run's size and lowered 0.18
  of it, as measured on Excel's pictures of the cells. Rows fit to rich
  text by the same lines (`GridState::fit_rows`), also when it does not
  wrap but has a run of its own size or a script
  (`Book::tall_rich_cells`). Comparing with Excel showed every fitted
  row 3 points too tall, rich or not: a row was its lines plus 4 pixels
  of padding, where Excel's is its lines (four lines of Calibri 11 are
  60 points, one is the default 15), and wrapped plain text was drawn
  with GPUI's line spacing, wider than it was measured, so its first
  line was cut off. Both now follow Excel. Excel made `rich-runs.xlsx`
  and fitted its rows (`Rows.AutoFit`, read back as `RowHeight`): runs
  of 16, 18 and 20 points, scripts at 11 and 18, and wrapped runs. zcel
  showing it on the same screen, measured from a screenshot, fitted 27,
  17.5, 17.5, 24.5, 22, 60, 69.5, 72 and 32.5 points where Excel fitted
  26, 16.5, 16.5, 23.5, 21, 58, 67, 69.5 and 32
  (`one_line_rows_grow_with_their_runs_as_excels_do`,
  `a_larger_run_makes_its_line_taller_and_takes_more_room`,
  `scripts_are_smaller_and_their_line_a_little_taller`,
  `rich_text_with_larger_or_raised_runs_fits_its_row`). Left: zcel's
  lines run about 4% taller than Excel's, wrapped runs break where
  zcel's fonts end a line, and Excel's AutoFit sometimes counts a line
  more than it draws, which zcel does not copy.

### 0.2-C. Engine and performance

Exit: memory per formula in a filled column no longer grows with the size
of its tree, and no function rescans a large range per call where a cache
would do.

- **L** ~~One formula tree shared by a filled column (M5, the open part of
  the shared formula item).~~ Done 2026-11-15. A formula written beside one
  it is a copy of, its text being what copying the neighbour there writes
  (`shift_references`), keeps no tree, text or references of its own: it
  holds the neighbour's `SharedTree` (`formula/shared.rs`: the first
  formula's text and tree, and which row and column numbers of its
  references move, learnt by parsing a copy one row and column away) and its
  distance from that formula (`book/copies.rs`). Its tree, text and
  references are made from those when asked for, and since the text decides
  that it is a copy, they are what parsing its own text gives; the rest of
  the book does not know which formulas share. Copies in a line down a
  column or across a row are one dependency index entry per reference of the
  tree, not one per copy, and the readers of a changed cell are worked out
  exactly from how the reference moves along the run (`book/runs.rs`).
  Filling, loading (a file's shared formulas, expanded per cell, join up
  again), sorting, line edits (rewritten formulas share again), undo and
  sheet renames keep copies sharing; typing over one copy leaves the rest.
  Saving writes a run of copies down a column as Excel's `t="shared"`
  formula (`zcel_io/src/shared_formulas.rs`), except one naming a sheet:
  Excel 365 refuses to open a file whose shared formula reads another sheet
  or names its own (the open check caught it). Bytes per formula in a filled
  column of 100,000, counted by allocator (the target was at most 200):
  `=SUM(A1:D1)` 393 to 153, `=A1*B1+C1` 652 to 153,
  `=IF(A1>0,VLOOKUP(A1,$X$1:$Y$100,2,FALSE),"")` 878 to 153, a nested
  formula of seven references 1,923 to 157; a number is 120, and a formula
  sharing with nothing costs what it did. `heap_probe` shows the same at
  50,000. Over a 100,000-row column, building it took 1.1 to 4.3 s against
  1.0 to 6.3 s before and recalculating it 95 to 200 ms against 100 to 225
  ms; inserting a row above it is up to 20% slower (0.65 to 3.3 s against
  0.57 to 2.7 s), undoing that no slower. `perf_check` is unchanged (its
  column alternates five formulas, so nothing shares): open 1.23 to 1.24 s,
  recalculating after an edit 15.0 to 13.3 ms, a screen of cells 0.66 to
  0.65 ms, everything 84 to 79 ms, saving 3.54 to 3.28 s. Tests run every
  edit on two books, one sharing and one not, and compare inputs, values,
  the readers of each cell and a recalculation from scratch
  (`copies_match_their_twins_through_random_edits` and seven more in
  `copies.rs`); `filled_columns_are_written_and_read_as_shared_formulas`
  checks the file. Excel 365 for Windows opens `shared-formulas.xlsx`
  (filled columns with a row inserted and a copy retyped) and the re-saved
  corpus, whose `functions6.xlsx` holds Excel's shared formulas, without
  repair, and reads back the formulas written shared over whole columns and
  rows, mixed references, text and volatile functions as zcel wrote them.
  Known gaps: formulas using defined names, LET or LAMBDA, table references
  or runs of sheets do not share; a copy's tree is made afresh each time it
  is evaluated and its text each time it is asked for (Find in formulas,
  copying a range), which costs a little per copy; copies across a row, and
  copies naming a sheet, are saved written out in full.
- **M** ~~GROUPBY and PIVOTBY gather each group afresh, so large ranges are
  slow (M4). Cache the grouping per source range like the lookup index.
  Check headers with several column fields and numeric functions over
  empty values while there.~~ Done 2026-11-15. A `Grouping` (both axes'
  group trees, each group known by its first row, and the rows in every
  pair of groups) is kept in a `GroupCache` inside the `LookupCache`
  (`eval/groupby.rs`), found by the row and column field ranges and the
  data rows grouped, so other headers or another filter make another;
  values, functions, totals and sort orders are applied afresh each
  call. It goes with the lookup indexes: when a cell of either field
  range changes what it shows (typing, undo, sort, a changed result,
  spills, shifted lines, a sheet going). At most 32 groupings and four
  million numbers, least recently used dropped first; fewer than 64 rows
  and fields computed by the formula are grouped afresh. Grouping itself
  now hashes values (case-folded text) instead of building a text key
  per row and field. On 100,000 rows with eight GROUPBY and PIVOTBY
  formulas over three groupings (`just bench groupby`): calculating them
  from scratch went from 897 ms to 197 ms, and typing a value they all
  read from 889 ms to 90 ms. A random test checks the kept groupings
  against grouping afresh through edits of keys, values, filters, sort
  orders, sorting, undo and inserted and deleted rows. Excel 365 was
  asked 43 more formulas (`groupby.xlsx`, now 84, 0 mismatches): 21
  of numeric functions and LAMBDAs over values with empty cells, one
  group all empty, already matched; headers did not. Detected
  headers are never shown (zcel showed them for several fields); several
  column fields' names share one cell, joined by ", "; the names go over
  the first group's first value column, past totals put first; and made
  up names are "Column Field n", not "Col Field n". Left: each call
  still reads its value columns and copies each group's values for the
  function, about 12 ms per formula over 100,000 rows.
- **M** ~~Lookup caches for the cases still scanning (M5): nearest-match
  searches that are not binary, criteria other than equality, the
  database functions.~~ Done 2026-11-15. The lookup index
  (`formula/eval/index.rs`) already kept a range's numbers sorted; it now
  also puts its text in order ignoring case the first time a search
  wants it (4 bytes a text cell, within the same bounds), and answers by
  binary search: XLOOKUP's and XMATCH's next-smaller and next-larger
  linear modes (`nearest`); wildcard patterns starting with fixed text in
  exact VLOOKUP, HLOOKUP, MATCH and XLOOKUP and XMATCH mode 2
  (`find_pattern`), trying only the text with that prefix; and criteria
  comparing numbers, text or booleans (`>`, `>=`, `<`, `<=`), equal to a
  prefix pattern (`"ap*"`), or, counted alone, unequal (`<>`, counting
  what it fails). COUNTIF(S), SUMIF(S), AVERAGEIF(S), MAXIFS and MINIFS
  visit only the cells of the criterion passing fewest, or of two
  comparisons over one range together (`">=5"` with `"<10"`), put back
  in order (a bit set when dense) so sums round as before; a lone
  criterion counts without visiting. The database functions pick the
  same way per row of the criteria block, over the table's columns, and
  test the union. On 100,000 rows, a column of 1,000 formulas, release
  build: XLOOKUP next smaller 10.6 s to 22 ms, XMATCH next larger on text
  13.5 s to 85 ms, VLOOKUP with `"k12?*"` 9.7 s to 89 ms,
  `COUNTIF(B:B,">"&x)` 7.7 s to 25 ms, SUMIFS between two bounds 8.1 s to
  126 ms, COUNTIFS of a prefix and `">500"` 9.7 s to 98 ms, DSUM, DCOUNT
  and DGET each with its own criteria 21.6 s to 206 ms (new benches in
  `benches/engine.rs`); the exact-match benches are unchanged. Comparing
  805 formulas with Excel 365 for Windows (COM,
  `tests/lookups_excel.txt`, each formula entered three times so cached
  and uncached answers are both checked) found what the old searches got
  wrong too, now fixed in both: lookups compare numbers exactly where
  criteria compare to 15 digits (`MATCH(0.3,A:A,0)` does not find
  `=0.1+0.2`, COUNTIF counts it); a linear nearest match with nothing of
  its kind on the near side takes the closest of the next kind (numbers,
  text, booleans); LOOKUP, VLOOKUP, HLOOKUP and MATCH's approximate
  searches pass over empty cells, so `VLOOKUP(x,A:B,2,TRUE)` over a
  whole column no longer gives `#N/A`, and stop at an equal value met on
  the way; XLOOKUP's and XMATCH's binary search up takes an empty cell
  for the largest value, the first of equal values, and neighbours of
  any kind. Left scanning: patterns starting with a wildcard (`"*x"`),
  criteria that blanks pass (`""`, `"="`, `"<>"`) or errors match, `<>`
  beside other criteria or a sum range, arrays rather than ranges,
  ranges under 64 cells and a range's first two searches (the second
  builds the index). The database functions still skip criteria under
  headings the table lacks (computed criteria), and binary searches over
  unsorted data with empty cells were not compared with Excel.
- **M** Formula localisation (M4): function names in the remaining twelve
  languages, localised formulas in the names, conditional format and
  validation dialogs, and a check against a localised Excel for at least
  German and French. Done 2026-11-15 except the check:
  - function names (and TRUE/FALSE) for Swedish, Danish, Norwegian,
    Finnish, Polish, Russian, Czech and Hungarian, from LibreOffice's
    translations (`translations` at 9c82ddc) as before, with the headings
    of Microsoft's function reference in each language taken over
    LibreOffice's where they differ and fill its gaps
    (`tools/formula_names/microsoft.py` writes
    `tools/formula_names/microsoft/<lang>.tsv`; a heading that gives a
    name another function has is taken for a slip). LibreOffice has no
    Czech names, so Czech has Microsoft's alone (115 functions). Of
    Microsoft's articles, 271 Swedish, 229 Danish, 280 Norwegian, 115
    Finnish and 384 Czech were read before the site refused further
    requests; Polish, Russian and Hungarian were not read, and their
    names are LibreOffice's, unchecked. Where both give a localised name
    they mostly agree (Swedish 117 of 125, Danish 158 of 169, Norwegian
    171 of 195, Finnish 84 of 91), and Microsoft's is taken for the rest;
    a further 89 names in these four that Microsoft's headings leave in
    English keep LibreOffice's, unchecked. Microsoft's added, among
    others, Swedish SANT/FALSKT and XLETAUPP, where LibreOffice has
    TRUE/FALSE and LETAMATRIS; LibreOffice names Excel could not have
    (`SAMMANFOGA_EXCEL` for CONCAT) are dropped. Japanese,
    Chinese and Korean keep the English names, as Excel does there.
  - the Name Manager (its list, Refers to), the conditional format bar and
    rules list, and the validation dialog show formulas in the formula
    language and store what is typed in the invariant form.
  - `tools/oracle/windows/formula-local.ps1` has a localised Excel write
    every function and the cases in `formula-local-cases.txt` through
    `Formula2Local`, and the ignored test `matches_a_localised_excel`
    compares zcel with its output. Run here on the English Excel 365
    (build 20527) it passes; this machine has no German or French
    language pack (Office UI, help and editing languages are en-US only),
    so the German and French check is still to be run where one is
    installed.
  - Update 2026-12-14. Of the twelve languages that had English names
    when this item was written, Swedish, Danish, Norwegian, Finnish,
    Polish, Russian, Czech and Hungarian got names on 2026-11-15 and
    error values in 0.3-C, and Japanese, Chinese and Korean keep the
    English names as Excel does; all are in Formulas > Formula Language
    and the system-language detection. What was done now:
    - Turkish, the one language whose Excel localises function names
      that zcel lacked, is added (`FormulaLocale::TrTr`, `tr-TR`, menu
      and detection): 409 names from LibreOffice's translations and all
      472 of Microsoft's Turkish articles, Microsoft's taken where they
      differ (`KAÇINCI`, `FİLTRE`, `YADA` for OR, `S_SAYI_ÜRET`; Turkish
      names may have `_`, `BAĞ_DEĞ_SAY`); `DOĞRU`/`YANLIŞ`; error values
      from Microsoft's ERROR.TYPE and spill/calc articles (`#SAYI/0!`
      where LibreOffice has `#BÖLÜ/0!`); decimal comma, `;` between
      arguments, and array columns split by `;` and rows by `\`, as the
      examples in Microsoft's Turkish articles on array constants and
      FVSCHEDULE write them. Names are looked up as Turkish writes
      capitals (`fold` in `locale.rs`): `indis`, `ındıs` and `İNDİS` are
      all INDEX, in typing and in completion.
    - Czech: the 85 Microsoft articles not read before were read; 146
      functions have Czech names instead of 115.
    - German, French, Spanish, Italian, Dutch and both Portuguese:
      Microsoft's ERROR.TYPE and spill articles were read; the error
      values zcel had match them, and `#SPILL!` and `#GETTING_DATA` (and
      Dutch `#CALC!`) are now localised; Brazil has its own table
      (`#DESPEJAR!`, `#GETTING_DATA` in English).
    - `tools/formula_names/generate.py` writes
      `tools/formula_names/disagreements.tsv`: every function name and
      error value LibreOffice and Microsoft disagree on, with the one
      taken (Microsoft's, except a heading taken for a slip, such as
      Turkish IMSUB/IMSUM, whose headings are swapped), and how far each
      language was checked. A heading is now a slip only when another
      heading has its name, or LibreOffice gives that name to a function
      Microsoft names no other way, or the two are swapped.
      `microsoft.py` waits and asks again when refused, and records a
      translated heading that keeps the English name (Czech `Funkce
      XLOOKUP`, Turkish `LET`), which is taken over LibreOffice's.
    - `tools/oracle/windows/formula-local.ps1` read the function list
      from `editing.rs`, where it no longer is; it reads `catalog.rs`
      and logs Excel's array separators. Run on this machine's English
      Excel 365 (build 20625; 496 formulas) `matches_a_localised_excel`
      passes.
    Sources, language by language: Turkish, Czech, Polish, Russian and
    Hungarian names were checked against all of Microsoft's reference;
    Swedish (271 of 469 articles), Danish (229), Norwegian (280) and
    Finnish (115) only in part, as on 2026-11-15, the rest being
    LibreOffice's alone: the site refused requests again after about 40
    each time, and the lead stopped the fetch, so they are marked "not
    checked against Microsoft's reference" in `disagreements.tsv`; the
    names of the first seven languages are LibreOffice's (with
    `OVERRIDES`), not checked against Microsoft's reference, only their
    error values. No language other than English was compared with
    Excel itself: Excel's `FormulaLocal` gives only the installed
    language, and this Excel has English alone. Microsoft's articles on
    array constants were read in every language: their two-dimensional
    examples agree with zcel's separators for French, Spanish, Dutch,
    both Portuguese, Swedish, Danish, Finnish, Polish, Czech and
    Hungarian, show English ones in German, Japanese and Chinese, and
    differ for Italian and Norwegian (`.` between rows) and Russian (`;`
    between columns, `:` between rows), against those articles' own
    text; those three were left as they were. Tests:
    `turkish`, `no_two_functions_share_a_name_in_any_language`,
    `every_function_name_is_taken_in_lower_case`,
    `spill_and_getting_data_are_written_in_the_first_languages_as_microsoft_writes_them`,
    `the_other_european_languages` (Czech), and
    `turkish_names_complete_whichever_i_is_typed` in the app.
  Left: the check against a localised Excel (German and French first);
  the rest of Microsoft's Swedish, Danish, Norwegian and Finnish
  reference, and all of it for the function names of the first seven
  languages; the array separators of Italian, Norwegian and Russian,
  where Microsoft's examples and zcel disagree.

### 0.2-D. Platform and distribution

Exit: the same build behaves the same way on every platform zcel ships
for, and the release workflow builds every target without a hand step.

- **M** ~~Windows single-instance hand-off (M7): a second launch passes its
  files to the running zcel instead of starting a process of its own.~~
  Done 2026-11-15 (`crates/zcel/src/single_instance.rs`). The first zcel
  of a user's Windows session creates a named pipe as its only first
  instance, named after the user's SID, the session and whether it runs
  elevated, with a DACL that lets only that user open it; a later launch
  makes its arguments absolute against its own working directory, sends
  them down the pipe, lets the running zcel take the foreground and exits
  once it has an answer. The running zcel opens
  them as launch files: the first in an untouched Untitled window if it
  has one, the rest in new windows, the last brought to the front. Files
  sent while it is still starting count as its own launch files. A launch
  with no files brings forward an untouched window or opens a new one,
  like starting zcel. The pipe goes with its process, so a crashed zcel
  leaves nothing stale; a running zcel that does not answer within ten
  seconds leaves the launch to open its files itself.
  Before sending, a launch reads the user of the pipe's owning process
  from its token and sends nothing unless it is its own user, so a pipe
  another user took first under the name gets no paths and the launch
  runs a zcel of its own. Elevated and ordinary zcels keep apart.
  `ZCEL_SINGLE_INSTANCE=0` opts a process out. Gaps: the refusal of
  another user's pipe is not yet tried with a second account; another
  process of the same user (a sandboxed one included) could still take
  the name first and receive the paths; files still open one window
  each, as at launch.
- **M** arm64 builds: Linux aarch64 and Windows arm64 in the release
  workflow (M7). Needs a runner for each, or cross-compilation with a
  smoke test on hardware.
  Update 2026-11-15: the release workflow cross-compiles both, as matrix
  entries allowed to fail. Linux aarch64 builds on homelab in the Ubuntu
  22.04 image against arm64 packages from ports.ubuntu.com with
  gcc-aarch64-linux-gnu, and ships `zcel-<version>-linux-aarch64.tar.gz`
  only (no AppImage). Windows arm64 builds on w11 and ships the zip and
  `zcel-<version>-windows-aarch64-setup.exe` (`windows.sh --target`; the
  installer script takes `arm64`, and compiles for both architectures).
  Each checks its binary's machine type. Left: w11 lacks the MSVC ARM64
  build tools and clang (ring builds for aarch64-pc-windows-msvc with
  clang only), so `cargo build --target aarch64-pc-windows-msvc` stops in
  ring's build script there; the Linux job has never run; neither binary
  has been started on arm64 hardware; an aarch64 AppImage.
- **S** ~~A coverage threshold in CI (M7).~~ Done 2026-11-15. The
  coverage job runs the tests once (`cargo llvm-cov --no-report`), keeps
  the lcov file and the workspace summary as before, then fails when line
  coverage of `zcel_core` and `zcel_io` is under 93%; measured locally on
  Windows it was 93.73% of 61,069 lines (regions 92.50%, functions
  94.87%). The job moved from the homelab, which runs one job at a time,
  to the w11 runner, the platform the number was measured on. Raise the
  threshold as coverage grows. Gaps: the app crate `zcel` is left out,
  since on Windows its code does not appear in the report although its
  tests run (cause not found); the threshold counts lines only; the job
  has not run on the w11 runner yet.
- **S** ~~Optimised builds for ordinary code changes before a tag, for
  example a nightly release dry run on `main` (M7).~~ Done 2026-11-15:
  the release workflow has a nightly schedule (01:41 UTC, clear of the
  Excel oracle on w11) that runs the same dry run on `main` as a manual
  run, on all three runners, keeping the artefacts for a week. It builds
  only when the head of `main` was committed in the last 25 hours, so an
  unchanged `main` costs one small plan job; publishing still needs a
  tag, so a scheduled run never publishes. Gaps: a fast-forward of
  commits made more than a day earlier is not built until the next
  change (merge commits and rebases carry the merge time); a failed
  nightly is not retried for the same commit except by hand; Forgejo
  reads the schedule only from the default branch, so it starts once this
  is merged, and it has not run on the runners yet.
- **M** ~~Function descriptions and categories in `docs/functions.md` and the
  argument tooltip, generated from the dispatch table (M7).~~ Done
  2026-11-15. One table, `FUNCTIONS` in
  `zcel_core/src/formula/catalog.rs`, gives each of the 479 functions its
  Excel category (Excel's Insert Function groups, the older names under
  Compatibility), its arguments as Excel names them and a one-line
  description written for zcel; the completion list, the argument hint
  and `docs/functions.md` (now grouped by category, `just docs`) all read
  it, replacing the hand list and the hint's `match`. Tests fail when a
  name in the dispatch table (`arity`) is missing from it, when an entry
  has no arity, or when its arguments disagree with the argument count.
  The hint shows the description under the signature, also when function
  names are localised (it looks the function up by its English name).
  Writing the table found DELTA refusing its optional second argument
  (fixed) and IF's hint marking `value_if_true` optional although zcel
  requires it (the hint now shows it required). Gaps: descriptions are English in every formula language;
  the completion list does not show them; 23 functions (ROUND, TRIMMEAN,
  NORM.S.DIST, POISSON.DIST, CHISQ.TEST and kin) accept one argument more
  or fewer than Excel does, listed in the test rather than tightened, so
  the hint shows Excel's form; no Cube or Web functions exist to list.
- **S** Check the macOS section of the shortcut page on a Mac (M7).
- **S** Flatpak and MSI only if users ask for them (M7).

### 0.2-E. Accessibility through gpui-pre

Exit: a screen reader on macOS and Windows reads the active cell (its
address, value and formula), follows the selection and reads the menus
and dialogs; Linux through AT-SPI is checked where the adapter allows.

- **L** Move from `gpui` 0.2.2 to `gpui-pre` (M6). Measure first: build
  the app against it on a branch and count what breaks, since 0.2 to 0.3
  spans months of Zed's changes. Check whether it lifts the `libc` pin
  (M7) at the same time, and that the Linux, Windows and macOS release
  builds still work on all three runners.
  Update 2026-11-15 (branch `03c/gpui-pre`, 0.3-C): built on Windows
  against `gpui-pre` 0.3.12 (`zed@d2a4fb6`), renamed back to `gpui` in
  the workspace manifest so no import changed, with the platform from
  `gpui-pre-platform` (`gpui_platform::application()` in place of
  `Application::new()`). The switch raised 238 errors, all mechanical,
  and no change to the element or render traits: signatures that gained
  an argument, 125 (`Window::focus` takes the app, 118;
  `ShapedLine::paint` an alignment and `paint_image` the image's own
  bounds, 6; `keystroke_text_for` the app, 1); `KeyBinding::new` and
  `Keystroke::parse` wanting `&'static str`, 63 (the bindings are made
  once at start, so their keys are leaked; `primary` now returns
  `&'static str`); new fields on `Menu` and `MenuItem::Action`
  (`disabled`, `checked`), 43; new enum variants
  (`ClipboardEntry::ExternalPaths`, `ImageFormat::Ico` and `Pnm`), 2;
  and five one-offs (`Application::new`, `on_window_closed` passing the
  window id, `track_scroll` by reference, `text_style` no longer an
  `Option`, `AsyncApp::update` no longer a `Result`). The tests then
  needed three more (`Keystroke::parse` and `unparse`).
  `ScrollWheelEvent` and `on_scroll_wheel` are renamed `ScrollEvent`
  and `on_scroll`. The 1,124 tests and clippy pass, the debug and
  release builds link (the release with `winresource`'s manifest and
  icon beside gpui's own), and the app draws `charts.xlsx` the same as
  0.2.2 did. The `libc` pin is lifted: `zed-async-tar`, `xattr`,
  `stacksafe` and `proc-macro-error2` have left the tree, and `libc`
  moves to 0.2.191 (Dependabot no longer ignores it). On Linux the
  renderer is now wgpu (Vulkan) in place of blade, still needing
  `libvulkan1`; the windowing crates (`xkbcommon`, `wayland-sys`, x11rb)
  and fonts (`freetype-sys`, `yeslogic-fontconfig-sys`) are as before
  and AccessKit's AT-SPI adapter talks D-Bus through zbus, so no new
  system package is expected, and `libclang` is no longer needed
  (bindgen left). macOS still uses Metal with `font-kit`. Left: the
  Linux and macOS builds have not been tried (only Windows is here),
  nor the release workflow on the three runners or the 1.88 MSRV
  (`gpui-pre` states no `rust-version`; built with 1.100). The menus'
  own "greyed" items could move to `MenuItem::Action { disabled }`.
  Update 2026-11-16: CI on 960be2c passed with `gpui-pre`: the tests on
  the ubuntu, windows and macos runners, the 1.88 MSRV build, and the
  release builds for Linux x86_64, macOS universal, Windows x86_64 and
  Windows arm64. So the Linux and macOS builds and the release workflow
  are verified on all three runners. Linux aarch64 failed, for want of
  a cross g++ for `freetype-sys`'s bundled FreeType (0.3-C, branch
  `03c/linux-arm64`), not for anything `gpui-pre` brought.
- **L** The grid's tree: the canvas element takes a Table role and pushes
  synthetic row and cell nodes for the cells on screen, built from
  `GridState` (address, shown text, formula as the description,
  selected state, bounds), keyed by cell address so ids stay stable as
  it scrolls. Focus follows the active cell. Then roles and labels on
  the toolbar, formula bar, sheet tabs, menus and dialogs.
  Update 2026-11-15, first step (branch `03c/gpui-pre`,
  `workbook/a11y.rs`): each pane's grid area takes the Grid role
  (interactive, which AccessKit maps to a UIA DataGrid; Table is for
  static tables), labelled with the sheet's name, and pushes a GridCell
  node per cell on screen: the address as its name, the shown text as
  its value, the formula as its description unless the sheet hides it,
  selected state, row and column index, bounds. Ids come from the
  address through `synthetic_node_id`. The workbook root, which holds
  the keyboard focus, is a Group node; the active pane's grid claims
  the focus with `aria_active_descendant()` and passes it to the active
  cell through AccessKit's `active_descendant`. Nodes are built only
  while `window.is_a11y_active()`. Checked through UI Automation on
  Windows: a DataGrid of 432 DataItems, and the focused element follows
  the arrows (A1, A2, A3, B3) with value and selected state. Missing:
  Row nodes (`A11ySubtreeBuilder::push_child` pushes leaves of the
  element only, so the cells hang off the grid; nesting needs the API
  to grow or a row element per row), the formula is the typed input
  rather than localised, merged cells and headers have no nodes,
  nothing answers a reader's actions (Focus, Click), and AccessKit's
  Windows adapter implements no UIA Grid, Table or GridItem pattern, so
  Narrator gets the name and value but not row and column. Then roles
  and labels on the rest of the window, as above.
  Update 2026-11-16, second step (branch `03c/a11y-grid`,
  `workbook/a11y.rs`): the grid holds a Row of ColumnHeaders (named by
  letter, with their column index), then a Row per sheet row on screen
  holding its RowHeader (named by number, with its row index) and its
  GridCells. GPUI's builder still pushes synthetic nodes only as leaves
  (`A11ySubtreeBuilder::push_child`, `gpui-pre`
  `src/window/a11y.rs:346`), but a leaf may carry children and
  `parent_node()` hands out the element's own node: every node is pushed
  as a leaf, each Row is given its cells, and the grid's children are
  then set to the Rows, so each node keeps one parent and gpui is not
  patched. A merged cell is one node, keyed by its anchor, with its row
  and column span and the bounds of its cells on screen, in the first of
  its rows on screen; the cells it covers have none. The formula reads as
  the formula bar shows it, in the formula language (a fixed array's in
  braces from each of its cells), through `FormulaLocale::localize_input`
  (0.2-C). Each cell supports Focus and Click: an empty canvas in the
  grid registers `Window::on_a11y_action` for the cells' ids as it
  paints, and either makes the cell the active one (in its pane).
  Opening a file no longer drops the window's formula language (the
  loaded state was a new `GridState` in the default language, so the
  formula bar showed English formulas too). Checked through UI
  Automation on Windows with `merges.xlsx` (probe kept out of the repo):
  a DataGrid of 28 rows (localised type "row"), one of 16 column headers
  and 27 with a row header each, 416 items; A1:D1 is one item as wide as
  four columns and A3:B5 one as tall as three rows and wide as two; the
  focused element follows the arrows (A1, A2, A3, C3, E3, E2) and
  steps over merged cells; `SetFocus` on E5 and
  `SelectionItemPattern.Select` (AccessKit sends Click) on C3 move the
  active cell there; with `ZCEL_FORMULA_LOCALE=de-DE` A11's
  FullDescription is `=SUMME(1;2;3)`. Tests:
  `the_grid_holds_a_header_row_then_a_row_per_sheet_row_with_its_header_and_cells`,
  `a_row_spans_from_its_header_to_its_last_cell`,
  `a_merged_cell_is_one_node_spanning_its_rows_and_columns`,
  `a_merged_cell_scrolled_partly_off_screen_stands_in_its_first_row_on_screen`,
  `the_active_cell_is_the_active_descendant_and_follows_the_selection`,
  `a_reader_may_focus_or_click_each_cell` and
  `the_formula_reads_in_the_formula_language_as_the_formula_bar_shows_it`
  build the tree from a `GridState` (GPUI's test platform never turns
  accessibility on, so the window's own tree cannot be read headless).
  Left: AccessKit 0.24 has no relation from a cell to its headers (no
  `column_headers` property), so readers find them by position; its
  Windows adapter implements no UIA Grid, GridItem, Table or TableItem
  pattern (`accesskit_windows` 0.34 `src/node.rs`, "TODO: tables (#29)"),
  so row and column index and the spans reach no UIA client, and an
  item's Invoke pattern is withheld because a cell has a selected state
  (`accesskit_consumer` 0.38 `src/node.rs:667`), leaving SelectionItem
  as the way to click. The probe's arrows are read from UIA's focus, not
  from a reader's speech; Narrator and VoiceOver remain by hand. What
  floats over the cells (drawings, notes) still has no nodes.
- **L** Roles, names and states on the rest of the window: the formula
  bar, the menus, the dialogs, the toolbar and the sheet tabs.
  Update 2026-11-16 (branch `03c/a11y-shell`, `workbook/a11y_shell.rs`):
  each widget says what it is with an `Access` (role, name, value,
  description, toggled, selected, expanded, disabled, modal, popup,
  shortcut, place in its set), written onto its element's node after
  GPUI makes it, since `div` has setters for some of these but not
  disabled, modal or has-popup. The name box and formula bar are text
  fields named "Name Box" and "Formula Bar", their values the reference
  (or what is typed) and the active cell's input (or the entry), the
  formula bar described by the active cell's address. The in-window menu
  bar is a MenuBar of titles that pop up menus and say whether theirs is
  open; each open menu is a Menu named after its title ("Context Menu"
  for a right-click), its items MenuItems (a checked one a checked
  MenuItemCheckBox) with their place, shortcut and disabled state.
  Disabled now also follows `MenuItem::Action { disabled }` and
  `Menu { disabled }`, and the status bar's statistics picker uses
  `checked` (drawn as a tick column) in place of a tick in the name. The
  shared dialog blocks name the panel a modal Dialog by its title and
  give buttons, choices (radio buttons) and checkboxes their labels and
  states; a shared `dialog::field` makes each dialog's text fields text
  inputs named by their row's label (password fields tell no value), and
  `dialog::list` and `dialog::option` the Name Manager's and Allow Edit
  Ranges' lists; the find, link, note and rule bars' fields, the filter
  dropdown, Print Preview and the validation list are labelled too. The
  toolbar is a Toolbar of buttons named as their commands (Bold, Align
  Left, Wrap Text...), the ones that turn something on telling whether
  it is on, and dropdowns (combo boxes showing the font, size and number
  format). The sheet tabs are a TabList whose tabs are named after their
  sheets, the current one selected, a tab being renamed a text field.
  Buttons, choices, checkboxes, menu items, tabs and toolbar buttons
  answer a reader's Click as a click does (UIA Invoke and Toggle), menu
  titles and dropdowns its Expand and Collapse. The focus: while the
  workbook has the keyboard one part claims it, the active cell, the
  formula bar while an entry is typed, or the menu bar's highlighted
  title after Alt or F10; a dialog's panel has it as the dialog opens,
  its current field claiming it; an open menu takes a focus handle of
  its own (GPUI puts a deferred element's node under the window, not
  under the workbook, so it cannot be the workbook's active descendant)
  and gives the focus back as it closes, its highlighted item claiming
  it, while the keys still reach the menus as before. Checked through UI
  Automation on Windows (a PowerShell probe kept out of the repo): the
  window reads as the MenuBar, Toolbar, the two Edits, the DataGrid and
  the Tab list; typing `=1+2` moves the focus to Formula Bar with that
  value, Enter gives it back to the cell; F5 focuses Name Box; F10
  focuses the zcel title, Right File, Down opens the File menu with New
  focused; every menu opens through Expand; Format Cells, Name Manager,
  Page Setup, Paste Special, Data Validation, Protect Sheet and
  Workbook, Calculation Options, Allow Edit Ranges and Create Table open
  through Invoke on their items as Windows (dialog) elements named by
  their titles, with the focus on their first field or on the dialog,
  their radio buttons, checkboxes, text fields and buttons labelled with
  their states, and Escape gives the focus back to the cell; the debug
  build, which panics on a duplicate node id or two claims on the focus,
  ran it all. GPUI builds the tree only while a reader listens, and a
  test window never activates it (the test platform leaves `a11y_init`
  empty), so the tests read the `Access` each element was drawn with:
  `an_access_writes_its_role_name_and_states_onto_the_node`,
  `a_rows_label_names_its_field_without_the_colon`,
  `the_name_box_and_formula_bar_read_as_text_fields_that_follow_the_entry`,
  `an_open_menu_has_the_focus_and_its_items_their_states`,
  `the_menu_bar_hands_the_focus_along_its_titles_and_into_a_menu`,
  `a_dialog_takes_the_focus_named_by_its_title_and_its_controls_by_their_labels`
  and `the_toolbar_tells_bold_on_or_off_and_the_tabs_which_sheet_is_current`,
  in headless GPUI windows (`gpui` with `test-support` as a
  dev-dependency). Left: AccessKit's Windows adapter does not give UIA
  the keyboard shortcut (no AcceleratorKey), and the text fields have no
  text runs, so a reader hears their value but not the caret or the
  selection move; radio buttons are not grouped in RadioGroups and the
  dialogs' tab strips (Format Cells, Page Setup) read as radio buttons;
  the colour and style swatches, the sort levels, the filter's value
  list, the rules panel and the status bar have no nodes; the toolbar's
  dropdowns do not say when their menu is open; widget ids come from
  where a widget is made and its label, so two alike under one parent
  would clash (the Data Validation dialog's two "Title" rows did, now
  named apart); macOS and Linux are not tried, and Narrator and
  VoiceOver are the next item.
- **M** Verify with VoiceOver and Narrator by hand; GPUI's headless tests
  check the tree it builds, not what the reader says.
  Update 2026-11-16, first pass on Windows (branch `03c/narrator`): a
  script read the live UI Automation tree of the debug build, as
  Narrator reads it, and logged UIA's focus and property events while
  keys were sent (the menu bar, a context menu, Format Cells, Find, the
  grid). Right: the window holds the menu bar, a "Formatting" toolbar,
  the Name Box and Formula Bar as edits with their values, a data grid
  named by its sheet with a header row and a row per sheet row, each
  cell an item named by its address with its shown value, and the sheet
  tabs; focus events follow the arrows, Ctrl+Home, F2 into the formula
  bar and Escape back, F10 and Shift+F10 into the menus, Down opening a
  menu (its ExpandCollapse changing), Ctrl+1 into Format Cells and
  Escape back to the cell; Shift+Down raises IsSelected on the cell
  added; Ctrl+B raises Bold's ToggleState. Found:
  - Format Cells: Tab and Shift+Tab swap the current field between the
    format code and the colour's hex, but each page draws at most one of
    them, so Tab on the Number page moves to the hidden hex field: the
    focus falls back to the dialog, typing goes into the hidden field
    and Enter applies it as a colour. No dialog lets Tab reach its
    buttons, radio buttons or checkboxes; Tab moves only between text
    fields, and the rest is reached with the mouse or a reader's own
    navigation (each answers Invoke or Select).
  - The toolbar's combo boxes and its dropdown buttons (Font Color, Fill
    Color, Borders, Merge, Insert Chart) report ExpandCollapse as
    LeafNode, so a reader does not hear that they open; the Name Box's
    Names button reports Collapsed as it should.
  - The Font box reads "Default" for the theme's font, not its name.
  - The window's root reads as a region, not a window (`gpui-pre`'s root
    node).
  - The save prompt on closing is GPUI's native task dialog, titled
    "Warning", whose Save, Don't Save and Cancel read as panes with no
    Invoke; and with it open, keys sent to the workbook's window still
    moved the selection (seen once, with the window brought forward by
    the script).
  - A formula is set as the cell's description, which AccessKit gives
    UIA as FullDescription; whether Narrator speaks it is to be heard.
  Update 2026-11-16, the first two fixed: in Format Cells each page owns
  the field it draws (`Tab::field`), Tab and Shift+Tab go into that
  field and never to one another page draws, turning the page makes the
  format code current again (so Enter stays OK until Tab or a click
  enters the hex), and a field the page does not draw takes no typing
  (before, typing on Font, Border or Fill went into the hidden format
  code). The toolbar's dropdowns read as collapsed, or expanded while the
  menu they opened is open (`OpenMenu::owner`), and a reader's Collapse
  closes it; checked over UIA on the debug build, and by
  `tab_on_the_number_page_keeps_the_format_code_and_what_is_typed_goes_there`,
  `a_palette_page_takes_no_typing_until_tab_enters_its_hex` and
  `a_toolbar_dropdown_reads_as_collapsed_or_expanded_while_its_menu_is_open`.
  Left: listening with Narrator itself (what it says for a cell, a
  formula and a toggled button, and scan mode in dialogs), Tab through
  every control of a dialog, the other findings above, then VoiceOver on
  a Mac.
  Update 2026-12-14 (branch `03c/dialog-keys`): everything a program can
  check is done; what is left needs ears.
  - Keyboard in dialogs. Tab and Shift+Tab visit every control of every
    dialog in the order it is drawn, a set of radio buttons or a list
    counting once (entered at its chosen button or selected row); the
    arrows move the choice round a set and the selection up and down a
    list; Space presses the focused button, ticks a checkbox, chooses a
    radio button; Enter presses a focused button and otherwise does what
    it did (the dialog's default button); Escape cancels. The control
    with the focus has a ring just inside its edge and claims the
    accessibility focus, so UI Automation's focused element follows. It
    is done once: the traversal is `workbook/dialog_keys.rs`, pure and
    tested without a window; `workbook/dialog.rs` holds the rest. A
    shared widget (`button`, `choice`, `checkbox`, `field`, `option`)
    lists itself as a stop as it is made, inside `dialog::scope`; the
    panel takes Tab, the arrows, Space and Enter before the dialog's own
    handlers. Nothing in it knows how a control is drawn, so the Fluent
    plan (F2) can redraw the widgets and keep it. Decisions: Tab order is
    the order the widgets are made in, so a dialog makes them in the
    order it draws them; radio buttons are one set only inside
    `dialog::group` (a RadioGroup to a reader) or `dialog::join`; a
    press of the mouse gives the focus back to the dialog's current text
    field rather than moving the ring; while a control that is not a
    field has the focus, typing and the field's editing keys do nothing;
    a button that opens a form to type in calls `Keys::enter_field`. The
    dialogs' own Tab handlers and field cycles are gone.
  - Checked over UI Automation on the debug build, keys posted to its
    own window: Tab walked round and came back to its start, every stop
    reporting HasKeyboardFocus on a named control, in Format Cells (all
    six pages), Row Height, Column Width, Paste Special, Calculation
    Options, Name Manager and its New form, Sort (one and two levels),
    Data Validation, Page Setup (four pages), Protect Sheet, Protect
    Workbook, Allow Edit Ranges and its New Range form, Edit Chart,
    Sparkline Options, Sparkline Style, Edit Sparklines, Edit Sparkline
    Data, Create Table, Table Style, Resize Table, Rename Table, Text
    Import, PivotTable Fields, Field Settings, Value Field Settings,
    Grouping, Insert Calculated Field and Insert Calculated Item.
    Shift+Tab, the arrows, Space, Enter and Escape were checked in
    Calculation Options and Row Height. The walk found, and this fixes:
    Edit Chart's Pick buttons and Value Field Settings' two "Count"
    choices were pairs of one id, which the debug build stops on with a
    reader attached (the second Count is now "Count Numbers", Excel's
    name); a submenu row answered no Expand; the focus ring covered a
    control with no fill.
  - The Font box shows and reads the workbook's font by name.
  - The save prompt: reproduced. GPUI's task dialog
    (`gpui-pre-windows-0.3.12/src/window.rs:723`) gives UIA its buttons
    as panes of class CCPushButton with no patterns, in the raw and
    control views; why was not found. Its owner is disabled while it is
    open, so the real keyboard cannot reach the workbook then, but keys
    posted to the workbook's window still do (typed text went into the
    cell), and the dialog is opened from another thread a moment after
    it is asked for. zcel now draws its questions itself on Windows and
    Linux (`workbook/prompt.rs`, through GPUI's `set_prompt_builder`):
    an alert dialog in the window that takes the keyboard at once, with
    real buttons (Invoke), Tab, Shift+Tab and the arrows between them,
    Space and Enter on the focused one, Escape for Cancel. This covers
    every `Window::prompt`: the save prompt, the reload and replace
    questions, deleting a sheet, the invalid-data alert. macOS keeps its
    own alert. Checked over UIA: focus on Save as it opens, text typed
    meanwhile does not reach the cell, Invoke on Cancel and Don't Save.
  - A formula does reach UIA as the cell's FullDescription (property
    30159, read through the COM client: `=1+2` on a cell showing 3,
    empty on a plain cell). Toggling Bold through UIA's Toggle changes
    its ToggleState and raises the property-changed event. Nothing to
    fix in either.
  - The window's root: zcel cannot set its role. GPUI makes the root
    node itself; see "Waiting on others".
  Tests: the ten in `dialog_keys.rs`;
  `tab_goes_round_every_control_of_a_dialog_and_shift_tab_back`,
  `arrows_choose_within_a_set_and_space_and_enter_press`,
  `a_field_gives_up_typing_while_a_button_has_the_focus`,
  `a_press_of_the_mouse_gives_the_focus_back_to_the_field`,
  `up_and_down_move_a_lists_selection` and
  `a_button_that_opens_a_form_gives_the_focus_to_its_first_field` in
  `dialog.rs`; the three in `prompt.rs`; Format Cells' three.
  Not done, and smaller than what is left: the colour and style
  swatches and the style galleries are still not controls; the tab
  strips still read as radio buttons; the Find, Link, Note and rule
  bars, the AutoFilter menu and the print preview are not dialogs and
  keep their own keys; a dialog opens with the focus on its first text
  field, or on the dialog when it has none, not on its first control;
  Cancel comes before OK where it is drawn first.
  Update 2026-12-14 (F2, branch `f2/controls`): OK now comes before
  Cancel in every dialog; Format Cells has a real tab strip (`Tab` in a
  `TabList`), its swatches are cells the arrows cross and Space chooses,
  and it opens with the focus on its tab strip. The other dialogs' page
  strips (Page Setup, Data Validation) and the colour swatches outside
  Format Cells are as they were.
  Review 2026-12-14 (branch `03c/dialog-keys-review`): Tab and Shift+Tab
  into a text field select its text (`Workbook::focus_stop`), and a
  control the keys reach in a body that scrolls is scrolled into view
  (`dialog::scrolled`, used by Edit Chart's body). Fixed: a menu open
  when an in-window question came took the keyboard back from it, and
  Alt with a letter opened a menu under it (`menu.rs` now leaves the
  keys to a question); the file watcher's reload question replaced a
  question on screen, the save question on closing among them, which
  then answered nothing and called the close off (it now waits); a
  button a press took away (Delete in the Name Manager) left the focus
  on nothing (it goes on to the next control, `Keys::successor`); a
  screen reader's SetFocus on one of controls made alike (each Sort
  level's Ascending) focused the first of them. Tests:
  `the_menus_wait_while_a_question_is_asked`,
  `a_file_changed_on_disk_waits_for_the_question_on_screen`,
  `a_button_its_press_takes_away_passes_the_focus_on`,
  `a_screen_reader_focuses_the_one_of_controls_made_alike_it_asks_for`,
  `tab_into_a_field_selects_its_text_so_typing_replaces_it` and
  `the_keys_scroll_the_body_to_the_control_they_reach`. The removed
  test of Page Setup's Tab order is covered: the Margins page makes its
  fields in the order it drew them, and a page not shown makes none.
  Review 2026-12-14 (F2, branch `f2/controls-review`, of `f2/controls`):
  Format Cells now writes the codes Excel 365's dialog writes, read back
  over COM from a cell Excel formatted: language-tagged symbols in
  Excel's stored form (`[$€-407]`, `[$£-809]`, `[$¥-804]`, `[$€-2] `,
  `[$€-1]`), with each symbol's negatives and accounting code, and
  Excel's 18 Date and 9 Time types with `[$-409]…;@`, `[$-F800]` and
  `[$-F400]`. `zcel_core::canonical_format` spells a code one way (tags
  by id, needless backslashes dropped) so a file's code or a dialog's
  `[$€-de-DE]` opens on its category; built-in date and time codes open
  on the type that shows alike. The formatter was compared with Excel's
  `Range.Text` for 140 codes at six values and 18 conditional and
  system codes at eight: what differed is fixed (the Phone Number
  format's zero and sign, the sign under a condition, a lone condition
  that does not hold, the system long date and time). Still different:
  a format's text section is not applied to text, and the system date
  and time are always English (United States). Not checked against
  Excel: which category Excel opens for quoted-literal codes
  (`"€"#,##0.00`, which zcel wrote before and now opens as Custom) and
  for the Scientific code with no decimals (zcel writes `0E+00`; one
  dump of Excel's showed `0.E+00`). Decisions someone might reverse: the
  Symbol list has ten of Excel's some 300 symbols; access keys stay
  underlined in dialogs (as with Windows' "Underline access keys" on)
  rather than only after Alt; the Font page is not virtualised: with
  `ZCEL_FRAME_STATS=1` and Format Cells open, building the dialog took
  0.09 ms on the Number page and 0.78 ms on the Font page (about 600
  fonts) in the optimised build, 0.25 ms and 2.0 ms in the debug build,
  and the frames were some 4 ms (optimised) and 5 to 8 ms (debug)
  further apart on the Font page; the AutoFilter list is already a
  `uniform_list`, the function list shows eight at a time, and the Name
  Manager draws every name. Dialogs are modal (`dialog::modal_backdrop`;
  lists and galleries still close on a click outside), the default
  button is `Kind::Default` made only by `default_button` (a test opens
  24 dialogs and sub-dialogs, those rebuilt in `f2/dialogs` included), Alt+Down and F4 open a combo box, the indent goes to 250,
  a dialog stays below the title bar and scrolls in a low window, a
  screen reader's press outside an open dialog or during a question
  waits (`a11y_shell::guarded`), Undo and Redo typed in a field no
  longer undo the sheet, and a submenu near the right edge opens on its
  menu's left. Left: the mini toolbar's order was not read from Excel;
  a menu item that can be ticked reads as a plain item while unticked
  (GPUI's menu items carry `checked` only); whether Tab to OK in a dialog scrolled in a low
  window scrolls it into view was not checked.
  Left: listening. Ten minutes with Narrator on Windows (Ctrl+Win+Enter
  starts it), then the same with VoiceOver on a Mac (Cmd+F5), noting any
  step that is silent or wrong:
  1. Start zcel. Press Right, then Down. Heard: "B1", then "B2", each
     with "selected" and no value.
  2. Type `=1+2`, Enter, Up. Heard: "B2", "3". Listen for whether the
     formula `=1+2` is spoken too (it is the cell's description; Narrator
     may need a higher verbosity, Caps Lock+V).
  3. Press Ctrl+B twice. Heard, if anything: "Bold on", then "off". The
     focus stays on the cell, so silence is possible; write down which.
  4. Press Alt, Right to Format, Down. Heard: "Format, menu item", then
     the first item with its shortcut. Escape twice.
  5. Press Ctrl+1. Heard: "Format Cells, dialog", "Format code, edit".
     Press Tab four times. Heard: "Cancel, button", "OK, button",
     "Number, radio button, selected", "General, radio button,
     selected". Shift+Tab once, Right once. Heard: "Alignment, selected".
     Tab to "Wrap text", Space. Heard: "checked". Escape. Heard: "B2".
  6. Open Format Cells again and turn scan mode on (Caps Lock+Space).
     Press Down repeatedly. Heard: each control by name, none skipped,
     none read twice. Escape.
  7. Formulas menu, Calculation Options. Tab, Right. Heard: "Automatic,
     radio button, selected", then "Manual, selected". Escape.
  8. With the change from step 2 unsaved, press Alt+F4. Heard: "Do you
     want to save the changes you made to Untitled", the line about
     losing changes, "Save, button". Tab. Heard: "Don't Save, button".
     Escape. Heard: "B2", and the window is still open.
  9. In scan mode move to the toolbar's Font box. Heard: "Font, combo
     box, Calibri, collapsed".
  On the Mac step 5 is Cmd+1, step 8 is Cmd+W and the question is
  macOS's own sheet; nothing there has been tried at all, by a program
  or a person.

## After 0.2: the 0.3 plan

Drafted 2026-11-15 from the gaps recorded on 0.2 items and in
`docs/limitations.md`. Same principles: data loss first, Excel as the
oracle. Each item says where its gap was recorded.

### 0.3-A. Stop the remaining data loss

Exit: no entry in `docs/limitations.md` is marked "Data-loss risk" for
something zcel does (as opposed to a format that cannot hold it).

- **M** ~~Hyperlinks move with their cells when sorted, and are copied,
  cut, filled and moved by Insert and Delete Cells with them (M2,
  limitations "sorting and copying", 0.2-B tables).~~ Done 2026-11-15.
  Excel for Windows was asked what each does (COM, probe scripts kept out
  of the repo). Paste brings the copied cells' links, each cut to them,
  and copies of one link that meet are one link; every link with a cell
  in the pasted area goes first, whole, even where it reaches beyond it
  (with Skip Blanks, only those a pasted link lands on). A transposed
  paste turns them; Paste Values, Formulas, Formats and Validation bring
  none and leave those there. A cut moves only the links wholly inside
  it, a link reaching out staying where it was, and takes off only the
  links wholly inside the pasted area. Fill Down and Right and the handle
  (series or copies) repeat the source's links as they repeat its cells,
  in place of those there, a link reaching into the source staying.
  Sorting moves a link with its row when it is in one row and in the
  sorted columns; one over several rows or reaching out stays. Insert
  and Delete Cells move, grow and shrink the links in the moving columns
  (or rows) as whole lines would, and leave those reaching out; table
  rows made room for follow the same way. No place a link goes to is
  rewritten by any of these, as in Excel. Clear Contents (Delete, and the
  handle dragged back) takes off every link it touches, whole, and on a
  protected sheet that does not allow inserting hyperlinks a paste or
  fill brings none but still takes them off, both as in Excel
  (`book/links.rs`, `book/sort.rs`, `state/clipboard.rs`,
  `state/fill.rs`). Excel made `links-src.xlsx` and, sorting, pasting,
  filling, cutting, inserting and deleting cells, clearing and filling a
  series over it, `links-edited.xlsx`;
  `links_follow_their_cells_through_what_excel_did_to_them` does the same
  in zcel and finds every link on the cells Excel put it on.
  `copies_bring_links_cut_to_the_cells_and_replace_those_they_land_on_whole`,
  `a_cut_moves_only_the_links_wholly_inside_it_as_excel_does`,
  `inserting_and_deleting_cells_moves_the_links_in_their_lanes`,
  `links_in_one_row_move_with_it_and_the_rest_stay_as_in_excel`,
  `a_paste_brings_hyperlinks_and_paste_special_leaves_them_as_excel_does`,
  `a_cut_drag_and_insert_or_delete_cells_move_hyperlinks_with_their_cells`,
  `fills_carry_hyperlinks_over_those_there_as_excel_does` and
  `delete_takes_links_and_a_protected_sheet_lets_links_go_but_pastes_none`
  keep it so, through a save and a load; Excel opens zcel's
  `links-moved.xlsx` without repair. Left: Excel lets links overlap,
  keeping a link that a cut, sort or Insert Cells leaves under one moved
  onto part of it; zcel's never overlap, so the moved link takes those
  cells. Pasting cells whose link reaches into where they are pasted
  loses the link in Excel (it goes before it is copied); zcel pastes it.
  Text pasted from another program leaves the cells' links, unchecked
  against Excel.
- **M** ~~Chart ranges follow cells moved by cut and paste, dragging and
  Insert or Delete Cells, and a deleted sheet's ranges become `#REF!` as
  in Excel (limitations "chart ranges", 0.2-B tables).~~ Done 2026-11-15.
  Excel 365 for Windows was asked what each does to a chart's `SERIES`
  formulas and its part (COM, `Range.Cut Destination`, `Range.Insert`
  and `Range.Delete` with a shift, `Worksheet.Delete`). A cut moves a
  range only when all of it is cut, onto another sheet too (the chart
  stays); a range wholly pasted over becomes `Data!#REF!`, one pasted
  over in part stays. Insert and Delete Cells grow, shrink and move a
  range wholly in the moving columns (or rows), as they do formulas, and
  a range all deleted is `Data!#REF!`; Excel keeps the sheet there, for
  deleted rows too, where zcel wrote `#REF!`. A deleted sheet's ranges
  are a bare `#REF!`. Beside a lost range Excel caches `#REF!` for a
  name or title and the single number 1 for values. zcel does each:
  `Book::move_chart_ranges` (`formula::move_series_references`) from a
  paste of cut cells, which a drag is; `Book::shift_cells_in_charts`
  (`formula::adjust_series_references`) from Insert and Delete Cells and
  a table's new rows, replacing what their cut and paste did to the
  charts; `Book::take_sheet` keeps the charts it changed for
  `restore_sheet`, so undo brings them back. Each is in its edit's undo
  step. A saved chart part now gets fresh caches beside each formula that
  changed (`charts::with_formulas_cached`). Excel made
  `chart-ranges-src.xlsx` (two charts on two sheets) and six edits of it
  (`tools/oracle/windows/make-chart-ranges.ps1`);
  `charts_follow_moved_and_lost_cells_as_in_excel` makes the same edits
  in zcel and finds the same formulas and caches in the parts, and Excel
  opens zcel's seven files (`write_files_for_excel`) without repair.
  `chart_ranges_follow_cut_cells_as_in_excel`,
  `chart_ranges_follow_inserted_and_deleted_cells_as_in_excel`,
  `a_deleted_sheets_chart_ranges_become_ref_errors_and_come_back_with_it`
  and `charts_follow_cells_cut_dragged_and_shifted_and_undo_with_them`
  keep the rest so. Left: Excel moves lost categories (and, when every
  range of a series is lost, its name) out of the series into a `c15`
  extension and numbers the points; zcel leaves them in the series. Excel
  leaves the caches of a chart on a sheet not shown stale when its cells
  are lost; zcel writes what Excel writes once it draws it. Caches of an
  unchanged range still go stale when its cells are edited. Cell formulas
  still drop the sheet from `Data!#REF!` when whole rows or columns are
  deleted (Delete Cells now keeps it), and do not become `#REF!` where a
  cut pastes over all the cells they read, which Excel does.
- **S** ~~Keep the workbook's default font (the Normal style) through a
  save, and draw cells that use it in it (M1, limitations "default
  font").~~ Done 2026-11-15. `Book::default_font` (`DefaultFont`: family,
  size, and the height rows take in it) is read from the first font of
  `styles.xml` and from a sheet's `defaultRowHeight` without
  `customHeight`; a new book is Calibri 11 and 15 points. The writer
  makes it the writer's default format (`set_default_format`), and every
  cell, row, column and merge format starts from it, so a bold cell in
  an Arial 10 book is Arial 10 bold rather than Calibri 11 bold; saved
  into the original, the first font is Excel's element as it was (the
  theme's `scheme="minor"`, Meiryo's `charset`). A sheet's default row
  height is now custom only when the file said so (`customHeight`), so
  it is left to the font: Excel ignores a `defaultRowHeight` that is not
  custom and works one out from the font (asked with defaults of 30 and
  12.75 in an Arial 10 book on the 120 dpi w11 screen: both opened at
  12.5). Widths needed nothing: a file's widths are in characters of its
  own default font and are kept as numbers. The grid and the print
  layout draw text without a family or size in the default font (a
  Calibri default still draws in the grid's font), the size steps and
  Format Cells count from its size, and print headings use it. Excel
  made `default-font-{arial,aptos,meiryo}.xlsx` (Normal style Arial 10,
  Aptos Narrow 11, Meiryo 11, via `Styles("Normal").Font`, with
  `make-default-fonts.ps1`); zcel's saves of each, into Excel's file and
  written afresh, open cleanly and Excel reads back the same Normal font,
  cell fonts (bold, Calibri 11 and 14-point cells, and a cell zcel made
  bold) and standard row height. Tests: `the_default_font_is_read_as_excel_wrote_it`,
  `the_default_font_survives_a_save`, `a_new_book_keeps_calibri_11`,
  `rows_nobody_resized_take_the_default_fonts_height`,
  `cells_print_in_the_books_default_font`,
  `cells_without_a_font_of_their_own_draw_in_the_books_default`,
  `font_sizes_step_from_the_books_default_font`. Left: the default font
  cannot be changed in zcel (no Style dialog); the app's column widths
  in pixels still assume Calibri's 7-pixel digit, so Meiryo's wider
  columns show narrower than in Excel; a font written afresh loses
  Meiryo's `charset` and the theme `scheme`; CSV, ODS, XLS and XLSB books
  are read as Calibri 11; copying cells between books with different
  defaults does not carry the font over; the default row height is
  written in whole pixels (12.5 as 12.75, which zcel then reads back);
  the grid was checked by unit tests of the font it picks, not by eye.
- **M** ~~Kept formulas: rewrite references inside kept text on sheet
  renames, inserted and deleted lines, cut and paste and the fill handle
  (M0, limitations "kept formulas").~~ Done 2026-11-15. What is still kept
  was found first: the corpus has no kept formulas now, and of the forms
  tried, zcel's parser still rejects range chains (`SUM(A2:B3:C4)`, `A2:B3
  B2:D2`), a range with a sheet prefix on both ends (Excel saves
  `Other!A2:'Other'!B3`), another workbook's whole columns
  (`[1]Sheet1!$A:$C`), tables and sheets the book lacks, and calls with an
  argument count zcel's table refuses; unknown functions (`FOO(A1)`) parse.
  Excel for Windows was asked what it does to those (COM, scripts kept out
  of the repo): typed in, then a row and a column inserted, a sheet
  renamed and deleted, the cells copied, filled and cut, and rows deleted.
  It treats each operand of a chain and each end of a doubly-prefixed
  range as a reference of its own (a cut of `A2:B3` makes `SUM(A2:B3:C4)`
  `SUM(E10:F11:C4)`; deleting row 4 makes it `SUM(A2:B3:#REF!)`), so the
  existing rewriters do the same
  work on kept text: they now read it token by token through
  `rewrite_tokens` in `parse.rs` (stepping over what does not tokenize,
  stopping at an unclosed string or bracket, and reading
  `Sheet1!A2:Sheet1!B3` as two references), leaving everything else as
  written. The book rewrites kept cells on renames, deleted sheets (put
  back on undo), inserted and deleted lines (the block of an array formula
  moving too) and the Insert and Delete Cells plan (`book/kept.rs`); the app's
  cut and paste, dragging and Insert and Delete Cells write kept formulas
  back as kept (`Book::rewritten_input`), and a paste or fill of a kept
  cell makes a kept copy with shifted references (`KeptFormula::copied`)
  showing `#N/A`, or the original's value when nothing shifted, until
  Excel recalculates it. `references_in_text_the_parser_rejects_are_rewritten_as_excel_rewrites_them`,
  `kept_formulas_follow_renamed_and_deleted_sheets_as_in_excel`,
  `kept_formulas_follow_inserted_and_deleted_lines_as_in_excel`,
  `a_copied_kept_formula_pastes_as_one_with_its_references_shifted`,
  `a_cut_moves_kept_formulas_and_the_references_in_them`,
  `filling_from_a_kept_formula_makes_kept_copies_with_shifted_references`
  and `kept_formulas_follow_inserted_rows_and_a_renamed_sheet_through_a_save`
  keep it so. Left: sorting moves a kept formula without shifting it; a
  reference to deleted rows or columns drops its sheet prefix (`#REF!` for
  Excel's `Data!#REF!`; Delete Cells keeps it), and one moved by a cut onto its own sheet drops a prefix
  naming that sheet, as for formulas zcel parses; 3-D references
  (`Sheet1:Sheet3!A1`) in kept text do not follow lines inserted in a
  sheet of the span; text after an unclosed string or bracket is left
  alone.
- **M** ~~Rearranged pivot tables keep per-field number formats, custom
  captions and full row and column items in the file (M6, limitations
  "rearranged pivot tables").~~ Done 2026-11-15. A value field keeps its
  number format (`dataField numFmtId`, read with its code from the
  file's stylesheet and given the id the saved stylesheet has for that
  code, added to it when missing), a field its caption apart from the
  heading it reads by (`pivotField name`, which used to replace the
  heading so a refresh lost the column), and an item its own name
  (`item n`); a refresh shows them as Excel does ("Second Total",
  "Area" over its labels, the filter's item) and puts each run of a
  value field's summaries in its format, undone with the table. A
  definition written afresh lists every axis field's items in the
  field's order, hidden ones marked, and writes every line and column
  (`rowItems`, `colItems`) from the items a refresh laid each one out
  over, kept as `PivotTable::line_keys`, so groups lacking items come
  out right too; over a file's own definition it keeps the root's other
  attributes, each field's other settings (sorting, collapsed items,
  extensions) and the table's extensions. A field the cache lists no
  values for (a column of numbers no table had used) is listed from its
  records when it goes on an axis or a filter, in the order the records
  have them, the records then naming each value by its place, as Excel
  does, and its items take Excel's ascending order; so a filter set to
  one of its values is saved set, which closes the other data-loss note.
  Excel for Windows gave the corpus table number formats, captions and
  item names, then moved its fields and laid it out tabular, filtered it
  on Units and put Units down the rows (`make-excel-files.ps1`:
  `pivot-captions`, `pivot-captions-moved`, `pivot-filter-number`,
  `pivot-units-rows`). zcel arranging the same tables writes what Excel
  wrote, part for part (fields, items, lines, columns, filters, value
  fields, layout attributes, the cache's fields and its records), and
  reopened shows Excel's grid, number formats included, without a
  refresh
  (`rearranged_tables_are_saved_with_their_formats_captions_and_items_as_excel_saves_them`);
  every one of the 32 tables Excel made, refreshed by zcel and saved into
  its own definition or written afresh, has the `rowItems` and
  `colItems` Excel wrote, and written afresh its fields and value fields
  too (`a_refreshed_tables_lines_and_fields_are_saved_as_excel_wrote_them`,
  `captions_item_names_and_value_formats_are_read`,
  `a_column_of_numbers_is_listed_from_its_records`). Excel 365 for
  Windows opens without repair all 20 pivot files `write_files_for_excel`
  writes, the new `pivot-captions-moved`, `pivot-filter-number` and
  `pivot-units-rows` among them, and shows in them, line for line and
  format for format, the grids zcel worked out (Excel refreshes them on
  opening, as the cache asks, so its grid before a refresh was not
  seen).
  Left (in `docs/limitations.md`): formatting Excel applied to parts of a
  rearranged table (`formats`, `conditionalFormats`, `chartFormats`) is
  still dropped; zcel shows the default grand total and label captions
  where the file has its own; a table made in zcel lists items in the
  data's order where Excel sorts them.
  Update 2026-11-15: the formatting and the captions done. Excel 365 for
  Windows was asked what becomes of each area reference as fields move
  (COM: `PivotSelect` and a format, `FormatConditions` on the selection
  with each `ScopeType`, a pivot chart's series coloured, then fields
  moved along and between the rows, columns and filters, taken off and
  put back, items hidden and sorted, the tabular form, value fields
  added, swapped and taken off, refreshes; probe scripts kept out of the
  repo). An area names a field's items by their place in its `items` and
  value fields by their place among the table's, and moving, hiding,
  sorting, a new form and a refresh leave every reference as it was; a
  field taken off takes every format, conditional format and chart
  format with an area referencing it, and putting it back brings none
  back; a value field taken off takes those referencing it and the rest
  follow their value fields' new places, as when they swap. A button's
  area (`field`, `axis`, `fieldPosition`) follows its field and loses its
  axis when the field goes; a subtotal label's `offset` turns (`A256` to
  `IV1`) when its field goes to the columns after another, and goes when
  it goes first or to the filters. Excel then puts each conditional
  format's rule (`pivot="1"`, the priority the table names it by) over
  the cells its areas select, none for a field in the filters or a
  hidden item (a `conditionalFormatting` without `sqref`). zcel does
  each: `PivotTable::formats` holds them (`book/pivot_formats.rs`) with
  their areas' items by name, `Book::arrange_pivot` keeps and drops them
  as Excel does, and a refresh lays each format's look on the cells
  `PivotTable::area_cells` finds its areas select (labels with their
  groups, values on the items named and not their subtotals, a field's
  level for one naming all its items, grand totals, field headings, the
  corner, a subtotal's label), clearing what formats taken off left and
  puts each conditional format's rule over its cells, all undone with the
  refresh. A save writes the file's own elements with their items and
  value fields renamed by where the written fields list them, buttons
  moved, priorities those the rules are written with, and marks the rules
  `pivot="1"`: zcel used to drop that mark, so a saved book whose table
  had conditional formats did not open in Excel, untouched or not.
  `grandTotalCaption`, `rowHeaderCaption` and `colHeaderCaption` are read
  (`PivotTable::grand_total_caption` and the others) and shown in place
  of "Grand Total", "Row Labels" and "Column Labels". `make-pivot-formats.ps1`
  had Excel format the corpus table three ways and make 18 moves of them
  (`formatted-pivot*.xlsx`);
  zcel making the same moves writes Excel's formats, conditional formats,
  rules (ranges included) and chart formats, part for part
  (`formats_stay_and_go_with_their_fields_as_excel_keeps_them`), and
  gives every cell of every table the bold, italic, font colour and fill
  Excel's cells have (`a_refresh_lays_each_format_on_the_cells_excel_formats`,
  with `a_tables_own_captions_are_shown_for_its_totals_and_headings`,
  `an_untouched_tables_conditional_formats_stay_its_own` and
  `undoing_a_refresh_puts_the_formats_back`). Excel 365 for Windows opens
  without repair the eight new `pivot-formats*` files
  `write_files_for_excel` writes. Left: zcel cannot add or change a
  pivot format; a refresh does not draw formats on a filter's cells or
  their number formats (Excel does when it refreshes); the grand total
  caption with several value fields was not checked against Excel.
- **M** ~~Insert and Delete Cells from the menu move names, conditional
  formats and tables as `Book::plan_insert_cells` does for tables, and a
  validation rule across the moving cells is split (0.2-B tables).~~ Done
  2026-11-15. Excel 365 for Windows was asked first, through COM
  (`Range.Insert` and `Range.Delete`, which its dialogs run, and the
  dialogs it raises with alerts on): references and names to cells in the
  moving lanes move, grow and shrink, those to deleted cells become
  `#REF!` keeping their sheet (`Data!#REF!`), and one across the lanes'
  edge is trimmed only when all of its cells in them go and one block is
  left (`B6:D6` less `B6:C7` is `D6:D6`). Insert Cells grows a conditional
  format or validation rule across the new cells (a table's new row
  splits it, as before), and both are split at the lanes' edge; each cell
  keeps the formulas it had, read from where it was, so a rule whose
  cells no longer read alike becomes two (`B8>B7` over B8:C9 less B6:C7
  is `B6>#REF!` and `B7>B6`), and alike validation rules join. Deleting
  all of a rule's cells in the lanes keeps it as it was when two parts
  would be left, the cells moving in taking its place; editable ranges are
  split instead. Merged cells in the lanes move, grow and shrink; one
  across their edge makes Excel offer to unmerge it, and zcel refuses. A
  deletion inside a table takes in its columns (Shift Up) or rows (Shift
  Left) and deletes table rows or columns, Shift Right inside one adds
  columns named `Column1` on, and a band across a table's end or taking
  its header refuses; so does a protected sheet, whatever it allows.
  `Book::plan_shift_cells` (`book/insert_cells.rs`) plans all of it from
  the book before the move; the cells move by a cut that leaves references
  alone (`state/shift.rs`), one undo step, and table rows use the same
  plan. Hyperlinks in the moving lanes, the ranges charts read and kept
  formulas follow the cells in the same step (`Book::shift_links_in_lanes`
  and `Book::shift_cells_in_charts` from the plan's `edit` and `lanes`,
  kept formulas through the plan's inputs and `Book::rewritten_input`;
  `inserting_and_deleting_cells_moves_shrinks_and_grows_links_in_their_lanes`,
  `chart_ranges_follow_inserted_and_deleted_cells_and_undo_with_them`,
  where a series all deleted is `Data!#REF!`, and
  `inserting_and_deleting_cells_rewrites_kept_formulas_and_undoes`);
  anything else can use `ShiftCells::moved_cell`, `moved_area` and
  `moved_formula`. `make-insert-cells.ps1` had Excel make
  `insert-cells-src.xlsx` and its four edits, and a table source and three
  edits; zcel's edits give the same cells, formulas, values, rules,
  validation, editable ranges, merged cells, tables and names
  (`inserting_and_deleting_cells_moves_what_follows_them_as_excel_does`,
  with `inserting_and_deleting_cells_undoes_and_redoes_as_one_step`,
  `cells_moving_part_of_a_table_or_merged_cell_or_on_a_protected_sheet_are_refused`
  and the tests in `insert_cells.rs`), and Excel opens zcel's saves of all
  seven cleanly (`write_insert_cells_files_for_excel`, run by
  `resave-check.ps1`). Validation over several ranges is now read and
  written relative to its cells' top-left corner, as Excel writes it.
  Left: unmerging on the way;
  formats for the inserted cells and past the last value; a table's
  totals row or all its data rows deleted this way; structured references
  to deleted table columns.
- **S** ~~Form controls in a notes' drawing that is not well-formed XML
  are kept when the sheet's notes change (limitations "form controls in a
  malformed VML").~~ Done 2026-11-15. A sheet has one `legacyDrawing`
  (`CT_Worksheet` allows at most one, and Excel 365 for Windows will not
  open a sheet with two, asked with the notes moved into a second VML
  part), so the notes must go into the original's drawing. Excel 365
  writes a control's line break as `<br />`; older Excel writes `<br>`,
  never closed, and Excel 365 opens that with every control. The
  original drawing is now read as loosely as Excel reads it
  (`vml::read`): an end tag closes whatever was opened since the element
  it names, and a stray end tag is passed over, so each shape is found
  and kept byte for byte, with zcel's notes written after them as
  before; the notes' boxes are read the same way. A drawing that cannot
  be read even so (a shape never closed, no root, not UTF-8) is no longer
  replaced: the save fails with a message naming the sheet and the file
  is left as it was. Excel 365 made a sheet with a note, a checkbox, a
  two-line button, a list box and a label; with its `<br />` turned to
  `<br>`, zcel's save with a note added opens in Excel without repair
  with all four controls and both notes. Tests:
  `form_controls_survive_notes_edits_in_vml_excel_writes_loosely`,
  `changed_notes_refuse_to_replace_a_drawing_that_cannot_be_read`,
  `a_drawing_excel_writes_loosely_keeps_its_shapes_as_written` and
  `a_drawing_whose_shapes_cannot_be_told_apart_is_unreadable`. Left: a
  drawing that cannot be read at all still stops a save of that sheet's
  changed notes, with no way to save them short of putting them back;
  the probe files are not kept in the corpus.

### 0.3-B. Edit what can only be shown

- **M** ~~Edit colour scales, data bars and icon sets in the rule bar; draw
  the data bar axis (M2, limitations "conditional formatting").~~ Done
  2026-11-15. Excel 365 for Windows was asked through COM
  (`FormatConditions.AddColorScale`, `AddDatabar`, `AddIconSetCondition`)
  what each option of Edit Formatting Rule writes, and where it draws
  bars (`Range.CopyPicture` into a chart, `Chart.Export`, measured on the
  pictures). `make-cond-formats.ps1` has it make `cf-options.xlsx` (every
  option of the three kinds) and `cf-bars.xlsx` (bars over negative and
  positive numbers with every axis, lengths, ends and direction). Excel
  2010's bars write `autoMin`/`autoMax` for Automatic and `min`/`max` for
  lowest and highest, which zcel had merged: `ThresholdKind` gains
  `AutoMin` and `AutoMax` (zero or the lowest/highest number), and
  `DataBar` its `direction` (`BarDirection`); lengths are written each
  where it is not 10 or 90, and left out of the 2007 part at 0 and 100, as
  Excel does. A bar from an Excel 2007 part has no axis, as Excel reads
  it, and the Data Bars menu adds Excel's own bar (`DataBar::excel`).
  Excel draws an automatic axis only when zero lies between the bar's
  ends: there each bar grows from the axis by half the shortest length
  plus its share of the rest, the axis sitting the shortest length plus
  the longest negative share in from the left (or at the left edge when
  nothing is below zero); in the middle each half is a whole bar scaled to
  the farther end; otherwise bars grow from the left from the shortest
  length to the longest. Negative bars take their colour with no axis too
  (zcel did not). `BarLook` now carries where a bar starts and ends, its
  border, gradient and axis, which the grid (a gradient fill, a dashed
  axis) and print (gradient bands, outline, dotted axis) draw. Manage
  Rules' Edit opens scales, bars and icon sets in the rule bar
  (`workbook/conditional/graded.rs`), growing to a row per point or icon:
  each threshold's kind cycles through what Excel offers there and its
  value is typed (formulas in the formula language), colours come from a
  palette under the bar, icon sets take a style, reverse order, icons
  only, `>=` or `>` per threshold and icons picked from every style's.
  `scale_bar_and_icon_options_are_read_and_written_as_excel_wrote_them`
  reads Excel's file and writes every scale, bar and icon set element
  back byte for byte, into Excel's file and a new one;
  `data_bars_and_their_axis_sit_where_excel_draws_them` puts all 84 bars
  and their axes within four pixels of Excel's;
  `a_bar_edited_as_in_excels_dialog_is_the_bar_excel_wrote` and
  `icons_and_scales_edited_as_in_excels_dialog_are_what_excel_wrote`
  make Excel's rules from the menu's in the bar's model;
  `negative_data_bars_print_left_of_a_dotted_axis_in_gradient_bands`
  prints them. Excel opens zcel's `cf-edited.xlsx`,
  `cf-edited-over.xlsx` and `cf-menu-bar.xlsx` without repair. Left:
  colours only from a palette; lengths not editable; "context" direction
  drawn left to right; percentile ends with an automatic axis, which
  Excel draws differently in a way not worked out; no New Rule dialog
  for these kinds; the grid's axis is dashed where Excel's is dotted.
- **M** ~~Edit rich text runs in the cell editor (M6, limitations "rich
  text").~~ Done 2026-11-15. Excel 365 for Windows was asked what it
  stores when characters of a cell are formatted, typed into and
  replaced (COM, `Characters(start, length).Font` and `.Insert`, read
  back per character and from the saved parts). Text put in takes the
  font of the character before it, or of the first it replaces (of the
  first character at the start); formatting every character formats the
  cell, leaving plain text; and on any rich edit the cell takes the font
  of its first character, whose run is written without an `rPr`, the
  others in fonts of their own. A number's characters format the whole
  cell. zcel does the same: `TextBuffer` carries runs (`TextBuffer::rich`,
  `restyle`, `typing_font`), every edit keeping those around it, and a
  font change with nothing selected sets what typing takes until the
  caret moves. While an entry of text (not a formula) is in progress,
  Bold, Italic, Underline, Strikethrough, the font, size and colour from
  the toolbar, the Format menu and Ctrl+B, I, U and 5 go to the
  selection (`GridState::restyle_entry`), and Format Cells opens on its
  Font tab alone, with Superscript and Subscript, for the characters;
  the toolbar shows the characters' font. Editing a rich cell starts
  from its runs (the `'` of text that reads as a number in its first
  run's font). Enter commits them as one undo step
  (`GridState::rich_commit`): the cell takes the first character's font,
  runs in that font lose their own, runs all in one font leave plain
  text, and a number keeps no runs. The cell editor draws each run in
  its font, raised and lowered as the grid draws them, on lines as tall
  as their tallest run, and places the caret by measuring run by run
  (`text_input.rs`, `rich::run_text`); the formula bar shows the text
  plain, as Excel's does. Checking zcel's saves in Excel showed that runs
  Excel names by the theme (`scheme="minor"`) turned to Calibri in a
  file written afresh, under zcel's theme; they are now written by their
  family there. Excel made `rich-edit.xlsx` (`make-rich-edit.ps1`): eleven
  cells before and after such edits.
  `characters_edited_in_the_cell_take_the_fonts_excel_gives_them` makes
  the same edits in the cell editor and finds every character in Excel's
  font and the cells plain where Excel's are, through a save and a load;
  Excel opens zcel's saves of them, written afresh and into Excel's file
  (`write_rich_edit_files_for_excel`), and `rich-made.xlsx`
  (`write_files_for_excel`) without repair, and reads every character of
  the eleven back in the font it gave its own. Tests also:
  `a_font_change_applies_to_the_selection_only`,
  `typing_takes_the_font_of_the_character_before_as_in_excel`,
  `a_font_change_with_nothing_selected_is_what_typing_takes_until_the_caret_moves`,
  `deleting_keeps_the_runs_around_it`,
  `bold_while_editing_applies_to_the_selected_characters_as_one_undo_step`,
  `editing_a_rich_cell_keeps_its_runs_around_the_edit`,
  `runs_all_in_one_font_leave_plain_text_in_that_cell_format`,
  `fonts_sizes_colours_and_scripts_go_to_the_selected_characters`,
  `a_number_keeps_no_runs_and_takes_its_first_characters_font`,
  `text_kept_as_text_by_an_apostrophe_keeps_its_runs`,
  `runs_named_by_the_theme_are_named_by_their_family_out_of_its_file`.
  Left: Excel's cell editor was not driven by hand, so how its toggles
  treat a selection of mixed fonts was not checked (zcel goes by the
  first character); a formula's entry formats the cell where Excel
  disables the font commands; the entry in the cell is drawn a line per
  line break, not wrapped; Ctrl+Enter fills a selection with the text
  plain; phonetic guides are dropped when the text is edited; the
  editor's drawing was checked by tests of its runs and measurements,
  not by eye.
- **M** ~~Chart style and colours: Excel's numbered styles, Change Colors,
  per-point colours, the secondary value axis, axis titles read from
  cells (0.2-B chart editing).~~ Done 2026-11-15. Update 2026-11-15: all
  but the numbered styles done. Excel 365 for Windows was asked what each writes and
  draws (COM, probe scripts kept out of the repo, `Chart.Export` and
  `ForeColor.RGB`). An axis title set by `AxisTitle.Formula` is a
  `strRef` in the title's `tx` with the cell's text cached; a point
  coloured is a `dPt` holding the series' shape properties in that fill
  (a pie has one for every slice); the secondary value axis takes
  bounds, a unit, a format and a title as the primary does. Change
  Colors (`ChartColor` 10 to 26) rewrites the colours part
  (`cs:colorStyle`, its `meth` and `id`), `c:style` and `c14:style`, and
  writes every series and slice without a colour of its own in the
  palette's colour, a scheme colour with its `lumMod`, `shade` or
  `tint`; a colour set by hand stays. The four colourful palettes and
  the grey one cycle through their colours by index, with Excel's nine
  variations after each round; the monochromatic ones spread shades and
  tints of one accent over the series there are, from a 30% shade to a
  30% tint (the shades rounded down, the tints up, measured over one to
  eight series), so a new series has them all written again while a
  deleted one leaves the rest their shades. Shades and tints mix in
  linear light: a 65% shade of `#156082` is `#0F4E6A`. zcel does each:
  `chart::palette` holds Excel's palettes and their parts,
  `Chart::palette` is read from the colours part, axis titles are
  sources (`AxisOptions::title`) drawn with the cells' text and
  following moved and lost cells like the chart's other formulas, and
  Edit Chart has a Colours row of the palettes, a Point (or Slice) row
  with swatches for a bar, column or slice, a secondary value axis
  section, and axis titles typed as `=` and a cell, kept as references
  unless retyped (`workbook/charts.rs`). A chart from a file is patched
  where these are (`package/chart_parts/edits.rs`): a `dPt` put in
  order or taken out, a title's `tx`, the secondary `valAx`, the series'
  and slices' fills, the chart's style; a save rewrites or adds the
  colours part (`drawings.rs`, `write_palette`). A new series takes the
  look of the one before it in the colour the palette gives it, as
  Excel's does, and a part written afresh writes a palette's colours as
  Excel does and keeps axis titles read from cells. A new axis title is
  written with the look of Excel's default style (no fill, its font):
  without it Excel reads `ChartStyle` and `ChartColor` as 2. Excel made
  `chart-style-src.xlsx` and `chart-style-edited.xlsx`
  (`make-chart-style.ps1`: an axis titled from a cell, a column and a
  slice coloured, the secondary axis set, Colorful Palette 2 on the pie,
  Monochromatic Palette 1 and a new series on columns);
  `chart_styles_colours_and_axes_match_excel` makes the same edits in
  zcel, which reads and draws them as Excel's (palettes, every series'
  and point's colour, the same as Excel's `ForeColor.RGB`, titles as
  typed and drawn, the secondary axis), with Excel's references, points,
  colours parts and styles in the parts, and a second save changing
  nothing. Excel 365 for Windows opens zcel's `chart-style-as-excel`,
  `chart-style-new`, `chart-style-saved` and `chart-style-kind`
  (`write_files_for_excel`) without repair and reads back the palettes,
  styles, point colours, titles (`AxisTitle.Formula`) and secondary
  scales zcel set. Also
  `a_new_palette_recolours_the_series_without_colours_of_their_own`,
  `a_monochromatic_palette_reshades_the_others_for_a_new_series_but_not_for_one_gone`,
  `bars_and_slices_take_colours_of_their_own_and_give_them_back`,
  `axis_titles_read_from_cells_show_the_cells_and_stay_references`,
  `the_secondary_value_axis_is_edited_as_the_primary_one`, three palette
  tests in `chart/palette.rs`,
  `a_palette_point_colours_and_axis_titles_from_cells_are_written_whole`,
  `a_secondary_axis_written_afresh_has_its_title_bounds_unit_and_format`
  and `the_dialog_sets_the_palette_point_colours_and_the_secondary_axis`.
  Update 2026-11-15, the numbered styles and a new book's theme: Excel
  365 for Windows was asked what each style of each kind's Chart Styles
  gallery writes, the gallery driven through UI Automation and
  `ChartStyle` read after each pick (probe scripts kept out of the
  repo). The galleries do not run on: columns 201 to 203, 205 to 213,
  215 and 340; bars 216 to 225, 339 and 341; lines 227, 228, 230 to 237,
  239, 332 and 342; pies 251 to 261 and 344; areas 276 to 284 and 346;
  scatter charts 240 to 246, 248 to 250 and 343. A new chart takes the
  first (stacked plots 297, lines with markers 332). A style formats the
  whole chart (fills, lines, effects, text, gridlines, data labels, the
  legend, which axes show, gaps, markers) and has a `cs:chartStyle` part
  beside it; Excel reads `ChartStyle` and `ChartColor` back only from a
  part formatted so with that part (zcel's charts had neither and read
  2; Excel's own scatter chart in style 246 reads 2 once saved). Picked
  from the gallery a style clears colours set by hand and keeps the
  palette (COM's `ChartStyle` keeps both); a change of kind keeps the
  style. Excel made a chart of each kind in each style of its gallery
  (`chart-styles.xlsx`, `make-chart-styles.ps1`), which zcel builds in:
  `chart_parts/styles.rs` puts a part in a style by taking each
  element's look from Excel's chart of the same kind and style, series
  and slices in the tones their palette gives them, and a style picked
  also shows what it shows. `Chart::style` is read from the style part
  and `zcel_core::chart::styles` holds the galleries; Edit Chart has a
  Style row (Style 1 and on, as Excel names them) giving the chart a
  style through `zcel_io::chart_in_style`; a new chart, and one given a
  new kind, is drawn as its style draws it (`chart_in_its_style`) and
  written in it with its style and colours parts (`write_styles`); a new
  kind keeps a style its gallery has and otherwise takes its first. A new
  scatter chart has gridlines both ways and a new area chart takes blank
  cells as zero, as Excel's do. A new book is now written in the Office
  2013 - 2022 theme zcel draws it in, as Excel 365 writes that theme for
  a book given it (`Workbook.ApplyTheme`, which leaves out
  `defaultThemeVersion`; `theme-office-2013.xlsx`,
  `make-new-book-theme.ps1`), rather than the writer's Office 2007
  theme; Excel 365's own new book is in the 2023 Office theme (Aptos
  Narrow, accent 1 `#156082`), but zcel keeps Calibri 11, as the default
  font work decided, and that is the 2013 theme's font. A file's own
  theme stays when the book is saved into it.
  `a_style_picked_formats_the_chart_as_excel_does` gives each of Excel's
  72 charts the next style of its gallery and finds Excel's chart part
  of that style; `a_new_chart_is_in_its_kinds_first_style_as_excels`
  finds Excel's new chart of each kind;
  `a_style_from_the_gallery_clears_colours_set_by_hand` matches Excel's
  gallery on a chart with colours set by hand
  (`chart-styles-gallery-src.xlsx`, `chart-styles-gallery.xlsx`); also
  `a_new_book_is_written_in_the_theme_it_is_drawn_in`, three tests in
  `chart/styles.rs`, two in `chart_parts/styles.rs` and
  `the_dialog_gives_the_chart_a_style_of_its_gallery`. Excel 365 for
  Windows opens zcel's `new-book-theme`, `chart-styles-new`,
  `chart-styles-fourth`, `chart-styles-picked`, `chart-styles-gallery`
  and `chart-styles-kind` (`write_files_for_excel`) without repair and
  reads back every chart's style and palette as zcel wrote them (but the
  scatter chart in 246, as for Excel's own), and the new book's accents
  and Calibri 11.
  Left: zcel draws what a style shows and how it draws lines and
  markers, but not its fills, gradients, patterns, shadows, dark
  backgrounds or fonts; kinds without a gallery in zcel (stacked plots,
  doughnuts, scatter charts with lines, combinations of plots) keep the
  style they have, and a chart without one (Excel 2007's) stays without
  through a change of kind; a series' width or markers set in Edit Chart,
  or a colour set by hand, on a chart in a style is written as set,
  which may leave Excel reading the style as 2; an axis title keeps its
  look rather than the style's (a new one takes the default style's);
  colours of single points of lines, areas and scatter series; the
  secondary axis' gridlines; a change of kind still drops the points'
  colours; a copied sheet's chart given another palette before its first
  save keeps the old colours in the file; `lumMod` and `lumOff` are drawn
  in RGB rather than Excel's HSL, close for the palettes' variations; a
  book read from a file and written afresh rather than into it takes the
  2013 theme; Excel's Chart Styles gallery was driven by UI Automation,
  its Change Colors and Quick Layout were not.
- **M** ~~Dialogs Excel has and zcel lacks: Allow Edit Ranges, a Custom
  Filter dialog, filter by colour and icon from the menu, Row Height and
  Column Width (0.2-B, M1, M2).~~ Done 2026-11-15. Format > Row >
  Height… and Format > Column > Width… (and the header menus) take
  points and characters as Excel's do: filled in when every selected
  line has the same size and blank otherwise, 0 to 409 and 0 to 255
  with Excel's messages, 0 hiding the lines with their size kept and
  any other size showing them again, all the sheet's rows setting its
  default height, one undo step (`state/sizes.rs`, a `SizeStep::Rows`
  and `Steps`); a width is rounded to whole pixels of a 7-pixel digit by
  ECMA-376's formula, so 12.3 typed is stored as 13 and shows as 12.29.
  Sheet > Allow Edit Ranges… lists each range's title, cells
  (`=$B$2:$C$4,$E$1`) and whether it has a password or was unlocked by
  it, adds, modifies (title, cells, password kept, changed or taken
  away) and deletes them with Excel's default `RangeN` title and the
  selection's cells, refuses all three on a protected sheet as Excel's
  automation does (and a title taken or empty), hashes passwords with
  the salted SHA-512 spun 100,000 times that Excel writes, and has
  Protect Sheet… (`state/edit_ranges.rs`). The filter menu's Filter by
  Color lists the column's cell colours, font colours and icons, then
  No Fill, Automatic and No Icon, in the order Excel's menu lists them
  (read from its window through UI Automation), and picks one; colour
  filters now see a conditional format's fill and font colour, as
  Excel's do, and the first rule that stops the rules after it stops
  its icons too. Custom Filter… ends each Number, Text and Date Filters
  row and opens a Custom Autofilter dialog of Excel's shape: the
  column's heading, two conditions from Excel's twelve operators (after
  and before for dates, a blank second), And or Or, Excel's two lines
  on `?` and `*`; the presets open it with their operator chosen and it
  opens on the column's conditions as Excel shows them (`ap*` as
  begins with `ap`, a date's serial as a date). Excel was asked through
  COM what each writes (`Range.RowHeight`, `ColumnWidth`,
  `AllowEditRanges.Add` and `ChangePassword`, `AutoFilter` with
  operators 8 to 14) and, driven by keys in a visible Excel, what its
  Row Height, Column Width and Custom Autofilter dialogs and Filter by
  Color menu show. That found zcel reading Excel's colour filters
  wrong: Excel writes the colour, a font's too, as a solid fill's
  foreground over white, and zcel took the white (and a font colour as
  none); it now reads and writes them as Excel does. Excel made
  `dialogs.xlsx` (`make-dialogs.ps1`): eight sheets filtered by colour
  or icon over own and conditional fills, fonts and icons, four by two
  custom conditions, rows and columns sized, and two editable ranges;
  `colour_icon_and_custom_filters_hide_excels_rows_and_are_written_as_excel_writes_them`
  filters each again, finds Excel's hidden rows and writes each
  `<filterColumn>` and its format as Excel did, and lists the colours
  and icons as Excel's menu. zcel's `dialogs-new.xlsx` (Excel's filters
  set again, sizes as the dialogs set them, a range renamed under a new
  password and one added over two areas) opens cleanly in Excel 365,
  which reads back every filter's operator and criteria and hides the
  same rows when reapplying them, the ranges' titles and cells, and
  takes each password and refuses a wrong one. Tests:
  `the_row_height_dialog_sizes_every_selected_row_as_one_undo_step`,
  `a_size_of_zero_hides_the_lines_and_another_shows_them_with_it`,
  `the_column_width_dialog_takes_characters_and_whole_columns`,
  `sizing_every_row_sets_the_sheets_default_height`,
  `typed_widths_round_to_pixels_as_excels_column_width_does`,
  `sizes_out_of_excels_range_are_refused_with_its_messages`,
  `a_protected_sheet_refuses_sizes_unless_it_allows_formatting_lines`,
  `ranges_are_added_changed_and_deleted_with_excels_hash`,
  `a_protected_sheet_lists_its_ranges_and_which_are_unlocked_but_refuses_changes`,
  `the_custom_autofilters_operators_write_what_excel_writes`,
  `every_conditions_row_ends_with_custom_filter`. Left (in
  `docs/limitations.md`): Excel rounds sizes to its screen's pixels, so
  on a scaled screen it read 18.8 points for zcel's 18.5 and 12.36
  characters for zcel's 12.29, and its own files hold other widths than
  zcel would write for the same characters; sizing every column does not
  set the default width; Allow Edit Ranges has no Permissions…, and
  whether Excel's changes keep undo was not checked (zcel's drop it, as
  protecting does); the Custom Autofilter's values are typed, not picked
  from the column's; Filter by Color shows swatches, not colour names,
  and a colour scale's colours were not checked against Excel. The
  dialogs were not tried by hand in a running zcel.
- **S** ~~Sparklines: Group and Ungroup, editing a group's ranges, a style
  gallery (0.2-B).~~ Done 2026-11-15. Insert > Sparklines now has
  Excel's Sparkline tab: Group, Ungroup, Clear Selected Sparklines and
  Clear Selected Sparkline Groups, Edit Group Location & Data… and Edit
  Single Sparkline's Data… (`sparkline_edit.rs`), and Style…, Excel's
  36 styles in a gallery (`book/sparkline_styles.rs`); the Options
  palette now offers the book's theme colours in Excel's shades, saved
  as theme and tint. Excel for Windows was asked by driving its own
  Sparkline tab (`CommandBars.ExecuteMso` for the commands, UI
  Automation for the gallery; COM's `SparklineGroups` methods do not
  always do what the ribbon does). Group puts every selected sparkline
  in the active cell's group, with that group's settings; the rest of
  the groups they left stay as they were, and with no sparkline in the
  active cell, or none of another group selected, Group does nothing.
  Ungroup gives each selected sparkline a group of its own with its
  group's settings, the others staying together. Clear Groups takes
  every group the selection touches, whole. A style sets seven colours
  (not the axis's) of every group touched, most of them theme colours
  with Excel's tints. Edit Data takes one row or column of cells and
  data with a row for each of them, or else a column for each (a single
  sparkline, one row or column of any length), as
  `SparklineGroups.Add` checks them; cells taken from another group
  leave it. `make-sparklines.ps1` has Excel make
  `sparkline-groups-src.xlsx`, `sparkline-grouped.xlsx`,
  `sparkline-ungrouped.xlsx`, `sparkline-groups-cleared.xlsx` and
  `sparkline-styles.xlsx`;
  `sparkline_groups_come_together_and_apart_as_in_excel` does the same
  in zcel and finds Excel's groups, and
  `sparkline_styles_are_the_colours_excel_writes` finds every colour
  and tint of the 36 (to the millionth zcel keeps). Excel opens zcel's
  `sparkline-groups.xlsx` and `sparkline-styles-new.xlsx` cleanly and
  `dump-content.ps1` reads back each group's cells, data and colours.
  Left: a selection of several areas (zcel has one range), so Group,
  Ungroup and Edit Data cannot reach cells Excel would with Ctrl; the
  order of groups in the file (Excel puts a new one first) and of
  sparklines in a merged group; the gallery's pictures are columns, not
  Excel's lines; Excel's own wording of the Edit Data refusals (its
  dialog could not be typed into through UI Automation); ~~a new book
  is written with the Office 2007 theme the writer carries, so theme
  colours zcel shows in the 2013 theme open in Excel in the older
  colours~~ (done 2026-11-15 with the chart styles: a new book is
  written in the Office 2013 - 2022 theme zcel draws).
- **S** ~~Keyboard navigation in the in-window menu bar; the CSV import
  prompt for locale decimals and day-first dates and a UTF-8 BOM option
  (M3, M2).~~ Done 2026-11-15. The menus (`workbook/menu.rs`) take the
  keys as Windows menus do. Alt pressed and let go on its own, or F10,
  gives the bar the keyboard with its first title lit and the access
  letters underlined; Alt and a letter opens that menu with its first
  item lit. Left and Right move along the bar, wrapping round, and with
  a menu open open the next one; Down and Up move through a menu,
  wrapping and passing over separators and items whose command nothing
  in the window handles (drawn greyed, as the macOS bar greys them);
  Home and End go to its ends; Right or Enter opens a submenu and Left
  closes it; Enter or an item's letter runs it, and a letter several
  items share moves between them. Escape closes a submenu, then the menu
  (the bar keeping its title lit, as in Windows), then the bar, and the
  grid has the keyboard again; a shortcut with Ctrl closes the menus and
  runs. Context menus and the toolbar's dropdowns take the same keys,
  with nothing lit until Down or Up, as Windows' popups. While the menus
  have the keyboard a keystroke interceptor gives them each key ahead of
  the grid's bindings. The letters are those Excel 2003's menu bar and
  Windows' File and Edit menus use (File F, Edit E, View V, Format O,
  Data D, Window W; New N, Open O, Save As A, Cut T, Copy C, Paste P and
  so on), Formulas the ribbon's M; other names take the first free
  initial of one of their words, then any free letter.
  `alt_gives_the_bar_the_keyboard_with_the_first_menu_highlighted_and_again_lets_it_go`,
  `left_and_right_move_between_menus_and_wrap_round`,
  `down_and_up_pass_over_separators_and_disabled_items_and_wrap_round`,
  `right_opens_a_submenu_and_left_closes_it`,
  `enter_or_an_access_letter_runs_the_item_and_closes_the_menus`,
  `a_letter_several_items_share_moves_between_them`,
  `escape_closes_a_submenu_then_the_menu_then_the_bar`,
  `alt_and_a_letter_opens_the_menu_with_that_access_key` and
  `popups_from_the_toolbar_take_up_down_enter_and_escape` drive the
  menus' key handling over a bar like the app's;
  `the_menu_bar_takes_the_access_letters_excel_and_windows_use` and
  `every_item_of_every_menu_gets_a_letter_and_the_titles_one_each` read
  the app's own menus. Opening a `.csv`, `.tsv` or `.txt` file now asks
  first (`workbook/text_import.rs`), as Excel's Text Import Wizard does:
  the file origin (UTF-8, UTF-16 LE or BE, Windows-1252, found from a
  byte order mark or from the bytes being UTF-8), the delimiter (comma,
  semicolon, tab, pipe or space, found from the first lines), the decimal
  and thousands separators and the order of typed dates (MDY, DMY, YMD),
  over the first eight lines as the sheet will show them; reloading the
  file reads it the same way without asking. `zcel_io::delimited` reads
  with those choices. Excel 365 for Windows was asked through COM
  (`Workbooks.OpenText` with `Semicolon`, `DecimalSeparator`,
  `ThousandsSeparator` and `FieldInfo` date orders, `SaveAs` as
  `xlCSVUTF8` and `xlCSV`; probe scripts kept out of the repo). With a
  decimal comma `1,5` is 1.5 and `1.234` is 1234 shown `1,234`, and a
  number written with other separators (`1.5`, `1.23`, `1 234,5` unless
  space is the thousands separator) stays text. A date in the chosen
  order, split by `/`, `-` or `.`, becomes a date shown `m/d/yyyy`,
  Excel's short date on en-US Windows; two-digit years are 1930 to
  2029, and a four-digit year first is read year first in any order. A
  field that is no date in the order is read as typing it would be, so
  `3/15/2024` is still 15 March with DMY and `15/03/2024` stays text
  with MDY, both as in Excel, and a date with a time stays text with
  DMY, as in Excel. Excel shows `2024-03-15` from a plain `.csv` as
  `3/15/2024` too, so zcel now does (it kept `yyyy-mm-dd`). Save As to
  CSV asks whether to start the file with a UTF-8 byte order mark:
  Excel's "CSV UTF-8" writes EF BB BF and UTF-8, its plain "CSV" the
  system code page (E9 for é); zcel writes UTF-8 either way, and a file
  read with the mark is saved with it (`zcel_io::save_with`,
  `SaveOptions`). `crates/zcel_io/tests/fixtures/delimited/` holds the
  file Excel read (`dmy-semicolon.txt`) and a Windows-1252 one;
  `day_first_dates_and_decimal_commas_read_as_excel_reads_them`,
  `month_first_leaves_day_first_dates_and_decimal_commas_as_text`,
  `year_first_dates_read_in_that_order`,
  `space_and_apostrophe_thousands_group_digits`,
  `the_encoding_chosen_reads_the_bytes`,
  `a_csv_saved_with_a_byte_order_mark_starts_with_one_as_excel_csv_utf8_does`
  and `the_prompt_starts_from_what_the_file_looks_like_and_previews_each_change`
  keep it so. Left: the menus' keys are tested on their state, not by
  keys pressed in a window (the app does not build gpui's test
  harness), and Alt on its own was not tried on a real keyboard. The
  import takes one date order and one pair of separators for the whole
  file, where Excel sets each column (General, Text, a date order,
  Skip); a trailing minus (`5-`, -5 in Excel) stays text; leading zeros
  stay (`007`), where Excel's General drops them; a date with a time
  stays text in every order. Four encodings are offered where Excel
  lists every code page, and saving never writes the system code page.
- **L** ~~Pivot tables: calculated and grouped fields, "show values as",
  a filter set to several items (0.2-B pivots).~~ Done 2026-12-14, with
  grouping by hand (the last update below). Update 2026-11-15: done
  but for grouping by hand (see Left). A filter lets through every item
  it does not hide (`multipleItemSelectionAllowed`, items `h="1"`), shows
  "(Multiple Items)" above the table or the one item left, and is set
  from the PivotTable Fields dialog (Select multiple items, each item
  ticked). A value field is shown as any of Excel's fifteen calculations
  (`dataField showDataAs`, and `pivotShowAs` in Excel 2010's extension
  for the parent totals, the % running total and the ranks; `baseField`,
  `baseItem` with (previous) and (next)), worked out on refresh as Excel
  works them: a cell with no records counts as 0 where it is a share
  ("0.00%"), is `#NULL!` where it is compared with an item that has
  records and empty where that item has none or it is the item itself,
  and is left out of ranks; Value Field Settings (both PivotTable menus)
  sets the function, the calculation, the base field and the base item,
  a share taking Excel's `0.00%` (`numFmtId` 10). Grouped fields
  (`zcel_core/src/book/pivot_groups.rs`) are read from the cache's
  `fieldGroup` (`rangePr` by dates in seconds, minutes, hours, days or a
  run of them, months, quarters or years, or numbers from `startNum` to
  `endNum` by `groupInterval`; `discretePr` for items grouped by hand,
  "Group1"), each value put in its group by Excel's rules and named by
  the cache's `groupItems`; Group… (both PivotTable menus) makes them as
  Excel 365 does, a field for each unit ("Quarters (Date)", coarsest
  outermost in the date's place, the date given `par`), numbers in place,
  items in a new field outside theirs ("Product2"), and Ungroup takes
  them away. Calculated fields (`cacheField formula`, `databaseField="0"`)
  are worked out from the sums of the fields they name, not record by
  record (`Amount/Units` is the total amount over the total units, 0 over
  0 `#DIV/0!` where a cell has no records), by zcel's own evaluator, so
  any function Excel allows works, and one naming another is worked out
  from the same sums, as Excel works it (`Profit/Amount`); Insert
  Calculated Field adds one and its "Sum of" value field, and changes or
  deletes one there is (`change_calculated_field`,
  `remove_calculated_field`, later fields moving down). Calculated items
  (`calculatedItems`, `zcel_core/src/book/pivot_items.rs`) are worked
  out as Excel works them: at the finest cells, one item of every row and
  column field, each item the formula names being that item's summary
  there (0 where it has no records, hidden or not, so `Figs+10` shows 10
  there), and every total over the field the value field's function over
  those cells, the calculated items' among them (added up for Sum and
  Count, the largest for Max, multiplied for Product), so a `#DIV/0!` in
  one cell runs into its totals; a field with them off the rows and
  columns leaves them out, and as Excel will not average (nor take a
  deviation or variance) with them, neither will zcel. Insert Calculated
  Item (both PivotTable menus) adds one to the field at the active cell,
  its formula written as Excel writes it (`=Apples+Pears` is
  `Product[Apples]+Product[Pears]`), and changes or deletes one there is.
  A date field left ungrouped shows its items in its column's date format
  after a refresh, as Excel does with the cache's `numFmtId` (and a
  cache's `<d>` dates are read as serials, so a refresh names them by
  their place). All of these are written as Excel writes
  them, in the file's own cache (by name, its `fieldGroup` rewritten only
  where zcel's grouping differs) and in one zcel writes whole (listing
  the dates others group, which Excel will not open without); the
  pivotField attributes now go in the schema's order. A refresh keeps
  every digit of what it writes (it used to round to General's 15). Excel
  for Windows made 44 tables of these kinds
  (`tools/oracle/windows/make-pivot-fields.ps1`: two filters on several
  items, twenty "Show Values As", five groupings, two dates left
  ungrouped, three with calculated fields, one naming another, and twelve
  tables with calculated items: under subtotals, outside another field,
  naming another item, dividing by nothing, hiding the items named, on
  the columns, counted, the largest, over cells with no records, under a
  filter and off the table), and `pivot_layouts_match_excel` refreshes
  all 76 tables and compares every cell, line and column; zcel making the
  same changes saves what Excel saved, part for part, the cache's
  grouped and calculated fields and its calculated items too, in the
  file's cache and in one written whole
  (`filters_shown_values_groups_and_calculated_fields_are_saved_as_excel_saves_them`).
  Excel 365 for Windows opens cleanly all 33 pivot files
  `write_files_for_excel` writes, the 13 new ones among them (filters,
  four calculations, a calculated field, numbers regrouped and
  ungrouped, dates regrouped by months and by runs of 90 days, items
  regrouped, and tables made in zcel with grouped dates and items and
  with a calculated field shown as a share), and once it has refreshed
  them shows zcel's grids, line for line (one column too narrow for its
  shares shows `###`). It opens cleanly all 51 that
  `write_files_for_excel` now writes, ten more among them (calculated
  items added, under subtotals, on the columns, with the items they name
  hidden, Excel's changed and deleted, and in a table zcel made; a
  calculated field naming another, and Excel's changed and deleted), and
  shows zcel's grids for those ten once refreshed. Tests:
  `a_filter_on_several_items_lets_through_those_it_does_not_hide`,
  `values_are_shown_as_shares_differences_running_totals_and_ranks`,
  `dates_numbers_and_items_are_grouped_and_ungrouped_as_excel_groups_them`,
  `a_calculated_field_works_on_the_sums_of_the_fields_it_names`,
  `a_calculated_field_can_name_another_and_be_changed_or_taken_away`,
  `a_calculated_item_is_worked_out_cell_by_cell_and_totalled_as_excel_does`,
  `an_item_formula_is_written_with_each_item_named_by_its_field`,
  `an_item_formula_is_worked_out_from_the_items_it_names`,
  `a_date_field_left_ungrouped_shows_its_items_as_dates`,
  `calculated_items_are_added_changed_and_taken_away_a_step_each`,
  `calculated_fields_and_items_changed_or_taken_away_are_saved_so`,
  `the_calculated_dialogs_change_the_one_named_and_add_others`,
  `values_shown_otherwise_groups_and_calculated_fields_are_one_step_each`,
  `the_dialogs_places_and_filters_become_the_tables_layout`,
  `the_grouping_dialog_reads_its_fields_as_the_core_takes_them`. Left (in
  `docs/limitations.md`): group
  labels are Excel's English ones; Insert Calculated Item takes only the
  field's own items (a file's naming another field's, `Region[North]`,
  are worked out where that field is on the rows or columns), and an item
  named by place (`Product[+1]`) is `#NAME?`; "Show Values As" over
  calculated items was not checked against Excel. The dialogs were
  checked through their state and
  tests, not driven in a window. Update 2026-12-14: grouping by hand is
  done from the labels selected (`zcel_core/src/book/pivot_hand.rs`), as
  Excel 365 for Windows did it through `Range.Group` and `Range.Ungroup`
  on the label cells (`tools/oracle/windows/make-pivot-hand-groups.ps1`,
  twelve tables saved state by state, `pivot-hand-*.xlsx`). Two or more
  labels of a field nothing groups go into "Group1" of a new field above
  it ("City2", `databaseField="0"`, `fieldGroup base` with `discretePr`
  and `groupItems`; the field itself gets `fieldGroup par`), every other
  item under its own name; labels of a field so grouped make "Group2" in
  the same field, a group one of them was in coming apart first; labels
  of the topmost field, groups among them, make a group in a field above
  it ("City3", its `base` still the first field, the field under it
  given `par`), named with the first number free among the names of the
  field under it ("Group3"). The cache lists the names as Excel does:
  the items left, the items of groups that came apart, then the new
  group (they used to be written A to Z); the table lists each group
  where its first item was. Ungroup takes a group apart, its items going
  to the end of the names, and the field goes with its last group; on an
  item that is in a group it takes every group of the field, on one in no
  group (or on a value, or the heading of a field not grouped) it does
  nothing, saying nothing and taking no undo step, as Excel; on a field
  grouped by dates or in
  ranges it ungroups the field as before. A name typed over an item's
  label is the item's own name (`item n`), the cache's name staying, so
  a third group after "Group1" was renamed is "Group3". One label of a
  field of dates or numbers opens the Grouping dialog as in Excel, and
  several of them are grouped by hand ("Units2"), as Excel does. Group
  and Ungroup are Alt+Shift+Right and Alt+Shift+Left, which go on
  selecting by word where text is typed (the workbook's key context
  says `grid` while the grid or a menu over it has the keyboard with no
  entry open and no dialog, and the two pairs are bound on either side
  of it, so they never compete: `alt_shift_arrows_group_on_the_grid_alone`,
  and pressed in a headless window
  `alt_shift_arrows_group_on_the_grid_and_select_by_word_where_text_is_typed`).
  Each is one undo step. Decisions: zcel selects one
  range at a time, so Group on one label of a field of items opens the
  Grouping dialog listing the field's items to tick, where Excel says
  "Cannot group that selection." (review 2026-12-14: kept, since without
  Ctrl+click the dialog is the only way to group items that are not next
  to each other, and it makes the group Excel's Group Selection would;
  to be dropped for Excel's message once zcel selects several ranges); a name another item has is refused
  where Excel moves that item to the cell. Excel opens cleanly the eleven files
  `write_files_for_excel` writes of these (`pivot-hand-*.xlsx`: one
  group, two, renamed and a third, a group taken apart by another, groups
  grouped again, ungrouped under and above, across the top, and a table
  zcel made whole) and, each refreshed by Excel, shows zcel's grid line
  for line. Tests:
  `items_go_into_groups_of_a_field_above_theirs_as_excel_puts_them`,
  `an_item_of_a_group_grouped_elsewhere_takes_its_group_apart`,
  `groups_are_grouped_again_in_a_field_above`,
  `a_group_ungrouped_gives_its_items_back_and_the_last_takes_the_field`,
  `a_label_says_which_item_it_is_and_takes_a_name_typed_over_it`,
  `groups_made_by_hand_are_saved_as_excel_saves_them`,
  `pivot_layouts_match_excel` (102 files now, every table of each),
  `labels_selected_are_grouped_ungrouped_and_typed_over_a_step_each`.
  Left: Group and Ungroup were checked through the state and its tests,
  and their keys in a headless window, not pressed in the app. Review
  2026-12-14: a new group is not named as an item it takes in ("Group2"
  over City2's Group1); a field with calculated items Excel groups, zcel
  refuses (`a_field_with_calculated_items_is_not_grouped`).
  Done 2026-12-14, the review's defects:
  - Shared caches. Two tables on one cache, a field grouped in one, then
    saved by Excel (`tools/oracle/windows/make-pivot-shared-cache.ps1`,
    `pivot-shared-*.xlsx`): Excel keeps one cache and puts a field added
    to it in every table that reads it, off the axes (a group made by
    hand, grouped dates, a calculated field, its items listed; a
    calculated item among the field's items); dates grouped go before
    the dates where the other table shows them, the dates staying
    (Years, Months, Date); numbers grouped in place are grouped in every
    table; a field taken away goes from every table, the field it
    grouped taking its place on an axis (Region, City2 becomes Region,
    City). zcel does the same in every change of a table's fields
    (`zcel_core/src/book/pivot_shared.rs`, from `arrange_pivot`), the
    other tables refreshed with it in the same undo step; one that
    cannot take the change leaves both as they were, with a message
    naming it. Before, the save wrote the cache from one table and the
    other listed fields the cache did not have, which Excel refuses to
    open (checked with `open-check.ps1`; zcel's saves of the nine cases
    open cleanly). Tests: `a_group_made_by_hand_is_every_table_of_the_cache_s`
    and five more in `pivot_shared.rs`,
    `a_group_reaches_every_table_of_the_cache_in_one_step`,
    `a_shared_cache_is_changed_for_every_table_that_reads_it`.
    Decision: Change Data Source on one table of a shared cache still
    changes the cache's source (Excel gives that table a cache of its
    own), and refreshing one table does not refresh the other; both
    left as they were.
  - Group on one label of a field grouping dates ("Jan") opened the
    dialog ticking that field's items; as in Excel it opens the Grouping
    dialog on the dates, showing their grouping, and grouping them again
    replaces it (`a_label_of_grouped_dates_is_grouped_as_the_dates_are`,
    `one_label_of_grouped_dates_opens_the_grouping_of_the_dates`,
    `group_on_a_month_opens_the_grouping_of_the_dates`).
  - Formats after a field taken away. A format names its field by
    index; ungrouping dates or taking a group field away dropped a
    format on a later field (in the model it was renumbered by none),
    and the writer kept the file's old `field` attribute, so a table
    with a format there saved naming a field past its end, which Excel
    refuses to open (a hand-made file of it checked). Formats now follow
    their fields and are written with the index they have
    (`a_format_names_its_field_where_fields_taken_away_moved_it`, core
    and against Excel's `pivot-format-shifted.xlsx`).
  - Three fields deep. The review's probes selected labels through a
    field's `DataRange`, which in the compact form is the whole column
    of labels: an item on its own shows its name at every level, so
    same-named labels of other fields went into the selection. Probed
    again over COM with a field's own labels only, some 70 selections
    under two and three fields (cities, labels of City2, of City3, and
    of two fields at once, on five arrangements of groups), Excel's rule
    is: the group goes into the field above the labels' (with labels of
    several fields, the highest of them), a group there holding a label
    picked coming apart, its other items back under their own names,
    and the fields higher up keep grouping each value as they did (so
    City3 may then group Kiel and not Oslo though City2 groups them
    together); labels of the topmost field make a field above it;
    labels each an item on its own (City2's Oslo over the city Oslo)
    stand for those items, a field lower; items that are a group already
    are left be. Excel says "Cannot group that selection." for labels of
    several fields where the highest is an item on its own, or a lower
    one's item at that level holds values not picked, or the items are a
    group already; it never refused a selection of one field. zcel does
    the same (`under_three_fields_items_are_grouped_in_the_field_above_theirs`,
    and `pivot-hand-levels*.xlsx` in
    `groups_made_by_hand_are_saved_as_excel_saves_them`; zcel's saves of
    two of them open in Excel cleanly). The fixture
    scripts now select a field's own labels; the twelve hand fixtures
    made again so are the same.

### 0.3-C. Engine, platform, accessibility

- **M** ~~Shared formula trees for formulas using defined names, LET,
  LAMBDA and table references; write copies across a row as shared
  formulas (0.2-C).~~ Done 2026-11-15. Copies of a formula using defined
  names (relative ones too), LET and LAMBDA names, table references or
  runs of sheets share one tree (`formula/shared.rs`): names and table
  references are the same in every copy, as copying the text leaves them,
  a LET-bound name is not a reference, and a run of sheets moves its
  cells. What such a formula reads depends on the book, and a `[@Q1]` on
  the copy's own row, so its copies keep the list of what they read and
  are linked by it one by one, not as a run; names and tables changing
  relink them as they do formulas with trees of their own
  (`Book::relink_formula`, `book/copies.rs`). Copies are now calculated
  from the shared tree: each of its reference nodes that copies move is
  known by its address, and is read where the copy's reference points
  (`Moved`, `evaluate_copy`); a LAMBDA written in a copy keeps the copy's
  body. A copy's own tree is made only when asked for, and its text is
  written from where the references are in the tree's text
  (`TextTemplate`), without tokenizing it again. Excel 365 for Windows was
  asked what it writes (COM, probe scripts kept out of the repo): filling
  a row right writes one shared formula over it (`D8:H8`), and filling a
  block right and then down one over the block (`D10:F14`, beside
  `C11:C14` down the first column, the cell filled from written plainly);
  it writes LET shared, and formulas naming a sheet, a run of sheets, a
  defined name or a table, and a LAMBDA called in place (an array
  formula), written out in full. Its own file with each column made one
  shared formula showed which it refuses (Open fails): another sheet, its
  own sheet by name, a quoted sheet name, a run of sheets, `Sales[@Q1]`
  and `Sales[Q2]`; it opens defined names, LET and a LAMBDA called in
  place, and reads them back right. zcel's saves now write copies across a
  row and over a block as one shared formula (the block of copies right
  and down from the first not yet written, or the column below it when
  that holds more; `zcel_io/src/shared_formulas.rs`), copies using defined
  names included, and `!` and `[` inside text in quotes no longer stop
  one. Bytes per formula in a filled column of 50,000 (`heap_probe`):
  `=A1*Rate` 422 to 318, `=LET(x,A1,x*2)` 522 to 318, `=LAMBDA(v,v*2)(A1)`
  654 to 318; plain copies 153 to 161, the slot for the list (the same
  48-byte block where allocations round to 16 bytes). Over 100,000 rows
  (`just bench filled_column`, `fill_a_column`, `evaluate_copies`, base
  and branch run one after the other, other builds running alongside):
  evaluating copies of a formula of seven references 277 ms making each
  tree to 143 ms from the shared one; recalculating a filled column of
  `=A1*B1+C1` 173 to 164 ms, of a name 323 to 200 ms, of LET 339 to 214 ms
  and of a LAMBDA 363 to 218 ms; filling the column with a name 1.30 to
  0.58 s, LET 2.04 to 0.68 s, a LAMBDA 2.05 to 0.62 s, plain 3.41 to 3.28
  s. `perf_check` (nothing in it shares), five runs each of base and
  branch, alternated: open 1.28 to 1.63 s against 1.30 to 1.59 s,
  recalculating after an edit 13.0 to 24.8 ms against 15.5 to 23.4 ms, a
  screen of cells 640 to 666 µs against 694 to 706 µs, everything 78 to
  176 ms against 79 to 257 ms, saving 3.54 to 4.34 s against 3.44 to 4.60
  s; `just bench`'s `recalculate_one_edit` and `read_a_screen_of_cells`,
  alternated twice, are the same both ways (24 to 26 ms, 698 to 724 µs).
  The twin test (`copies_match_their_twins_through_random_edits`) now
  fills names, a name relative to the row, LET, LAMBDA with an optional
  parameter, MAP, `[@Q1]`, `[[#This Row],[Q2]]`, a table's column and runs
  of sheets, redefines the name and changes what names, the table and runs
  of sheets read; it passes for 40 more seeds (`..._of_many_seeds`,
  ignored as slow). It found that undoing Insert or Delete took the copies
  on the edited sheet out of their runs wherever a formula on another
  sheet that read it stood at the same address, leaving them unlinked;
  fixed. `a_copy_evaluates_its_references_where_they_point`,
  `names_tables_and_runs_of_sheets_share_and_read_more`,
  `runs_go_across_rows_and_over_blocks_as_excel_writes_them`,
  `names_let_and_lambda_share_and_text_in_quotes_does_not_count` and
  `rows_blocks_names_and_let_are_written_and_read_as_shared_formulas` keep
  the rest. Excel 365 opens `shared-formulas-more.xlsx` (a row, a block, a
  name, text with `!` and `[`, LET, LAMBDA, a table's row and column and a
  run of sheets) and `shared-formulas.xlsx` without repair, and reads back
  each formula as zcel wrote it. Left: zcel writes LET and LAMBDA formulas
  as dynamic array formulas, where Excel writes LET plainly, so their
  copies are not saved shared; copies naming a sheet or a table are saved
  in full, as Excel refuses them shared; copies that read more than their
  references are linked one entry per reference each, not as runs.
- **S** ~~Error values in the eight languages added in 0.2-C, shown in
  cells and taken in formulas; validation lists and Find in the formula
  language; more of Microsoft's reference for Polish, Russian and
  Hungarian (0.2-C).~~ Done 2026-11-15.
  - Error values (`formula/locale.rs`) for Swedish, Danish, Norwegian,
    Finnish, Polish, Russian, Czech and Hungarian come from the table in
    Microsoft's ERROR.TYPE article in each language, which lists
    `#NULL!` to `#GETTING_DATA` (it gives the German and Dutch values
    zcel already had exactly as they are), and for `#SPILL!` and
    `#CALC!` from the headings of Microsoft's "How to correct a … error"
    articles, taken only when the article's text uses the same value
    (several headings are only part translated: Finnish "#CALC
    korjaaminen!", Swedish "#DIV/0-fel!"). Czech's ERROR.TYPE table
    leaves `#REF!`, `#NUM!` and `#N/A` in English where the articles on
    them give `#ODKAZ!`, `#ČÍSLO!` and `#NENÍ_K_DISPOZICI`; the
    articles' are taken. `tools/formula_names/microsoft.py` now reads
    both and writes them into `microsoft/<lang>.tsv` (`--errors` updates
    only those rows). LibreOffice's translations (`formula/messages.po`
    at 9c82ddc) differ from Microsoft's in many, and Microsoft's are
    taken: Swedish `#NULL!`/`#SKÄRNING!`, `#DIV/0!`/`#DIVISION/0!`,
    `#VÄRDE!`/`#VÄRDEFEL!`, `#REF!`/`#REFERENS!`, `#NUM!`/`#OGILTIGT!`,
    `#SAKNAS`/`#SAKNAS!`; Danish `#NULL!`/`#NUL!`,
    `#DIV/0!`/`#DIVISION/0!`, `#REF!`/`#REFERENCE!`, `#N/A`/`#I/T`;
    Norwegian `#IT`/`#I/T`, `#SØLE!`/`#OVERFLYT!`; Finnish
    `#NULL!`/`#TYHJÄ!`, `#NUM!`/`#LUKU!`, `#N/A`/`#PUUTTUU!`; Polish
    `#N/D`/`#N/D!`; Russian `#NULL!`/`#ПУСТО!`; Czech has no LibreOffice
    error values. They agree on the rest, all seven Hungarian among
    them, and on Danish `#OVERLØB!`, Finnish `#LEVITTYMINEN!`, Polish
    `#ROZLANIE!` and Russian `#ПЕРЕНОС!`. `#CALC!` has no LibreOffice
    translation. Microsoft gives `#SPILL!` and `#CALC!` in English for
    Swedish, and `#CALC!` for Finnish, Russian and Hungarian. Hungarian
    `#SPILL!` stays English: the heading's `#KITÖLTÉS` (LibreOffice's,
    with a `!`) lacks the `!` and the article's text says `#KIBONTÁS!`.
    Values neither source gives (`#CIRC!`, `#CONNECT!`, `#BLOCKED!`, …)
    stay English.
  - Cells show error values in the formula language, in all fourteen
    languages that have them (`#NV` for `#N/A` in German), as Excel's
    localised versions do (`GridState::value_text`, used where the grid
    draws a cell's text).
  - The data validation dialog shows a typed list's items split by the
    language's list separator (`Ja;Nej;Kanske` in Swedish) and takes
    them so, storing commas as files do
    (`FormulaLocale::localize_list`).
  - Find and Replace (`search.rs`, `SearchOptions::language`) read a
    cell's formula as the formula bar shows it, so `SUMME(` and `1,5`
    are found in German and `SUM(` is not; a replacement is made in that
    text and stored in the invariant form. Looking in values, error
    values are read in the formula language.
  - Microsoft's function reference was read in full for Polish, Russian
    and Hungarian (1,413 articles, three seconds apart, none refused;
    `microsoft/pl-pl.tsv`, `ru-ru.tsv`, `hu-hu.tsv`), and
    `locale_names.rs` written again. Where both give a localised name
    they mostly agree (Polish 349 of 366, Russian 338 of 371, Hungarian
    298 of 298), and Microsoft's is taken for the rest: Polish `ORAZ`
    for AND, `ILE.LICZB` for COUNT, `NR.KOLUMNY` for COLUMN, where
    LibreOffice has `I`, `LICZBA`, `KOLUMNA`; Russian `ЛЕВСИМВ`,
    `ПРАВСИМВ`, `СЧЁТЗ`, `БДСУММ`, `СТАНДОТКЛОН` and `ПРОМЕЖУТОЧНЫЕ.ИТОГИ`
    where it has `ЛЕВ`, `ПРАВ`, `СЧЁТА`, `ДСУММ`, `СТОТКЛ` and `ИТОГ`.
    Microsoft adds 11 Polish, 13 Russian and 101 Hungarian names
    LibreOffice leaves in English (the tables grow from 402, 429 and 324
    names to 413, 442 and 425). Russian's heading for T.DIST gives
    TDIST's `СТЬЮДРАСП`, taken for a slip. Both scripts read the
    function list from `formula/catalog.rs` now (they still looked in
    `editing.rs`); run again with the 0.2-C inputs they write
    `locale_names.rs` as it was. Of the other five languages only the
    error value articles were read.
  `error_values_are_written_in_the_eight_newer_languages_as_microsoft_writes_them`,
  `cells_show_error_values_in_the_formula_language`,
  `error_values_are_typed_and_shown_in_the_formula_language`,
  `list_items_are_split_by_the_formula_languages_list_separator`,
  `validation_lists_are_split_by_the_list_separator` and
  `find_and_replace_read_formulas_in_the_formula_language` keep it so.
  Left: the check against a localised Excel, German and French above
  all (no language pack here; `formula-local.ps1` is ready for it), which
  would settle the error values too; `#SPILL!`, `#CALC!` and
  `#GETTING_DATA` in the first six languages (still English);
  TRUE/FALSE in cells, and error values and booleans typed as constants
  (not formulas), copied as text or printed, which stay English; a `,` typed
  inside a list item in a `;` language still splits it, unchecked
  against Excel; Find reads constants as typed (`1.5`, not `1,5`).
- **M** Windows arm64: build tools on w11, and the first run of the
  Linux aarch64 job (0.2-D). Update 2026-11-15: w11 has the MSVC ARM64
  build tools (`Microsoft.VisualStudio.Component.VC.Tools.ARM64`, added
  to Build Tools 2022) and LLVM 23.1.5 in `C:\Program Files\LLVM`, where
  the release workflow's check looks for clang; `cargo build -p zcel
  --target aarch64-pc-windows-msvc` there now builds, ring included,
  and the binary's PE machine type is ARM64 (`0xAA64`). The w11 runner's
  jobs also got a `CARGO_HOME` and `RUSTUP_HOME` of their own
  (`run-runner.cmd`): sharing the user's, rust-cache's end-of-job
  cleanup deleted `rustup.exe` and broke every cargo proxy. Left: the
  release job itself on w11, the Linux aarch64 job's first run, and
  starting either binary on arm64 hardware.
  Update 2026-11-16 (branch `03c/linux-arm64`): the Windows arm64 job
  passes on w11 (960be2c). The Linux aarch64 job failed there and on
  the nightly (f6273cc), reproduced on w11 by running its steps in the
  job's own image (`ghcr.io/catthehacker/ubuntu:act-22.04`, pulled with
  skopeo and unpacked as a chroot in WSL, as WSL has no docker). The
  arm64 packages from ports install; the build stops in
  `freetype-sys` 0.20.1's build script with `error occurred in cc-rs:
  failed to find tool "aarch64-linux-gnu-g++"`. The crate links the
  system FreeType only from 2.13.1 (pkg-config's `24.3.18`), 22.04 has
  2.11.1, so it builds its bundled copy, as C++; the x86_64 job does
  the same with build-essential's g++, but the cross job installed gcc
  only. Not new with `gpui-pre`: the same `freetype-sys` was in the
  tree before, and this was the job's first run. The job now installs
  `g++-aarch64-linux-gnu` and sets `CXX_aarch64_unknown_linux_gnu`;
  the steps then build in the image (6 minutes, warm cache), and
  `archive.sh --target` packs `zcel-0.1.0-linux-aarch64.tar.gz` with
  an AArch64 binary that needs only libxcb, libxkbcommon(-x11) and
  glibc. The release workflow, run by hand on the branch (97e1acf),
  passes the Linux aarch64 job on homelab in 15 minutes. Left: starting
  either binary on arm64 hardware, and an aarch64 AppImage.
- **L** 0.2-E carried over: move to `gpui-pre`, then the grid's
  accessibility tree.
  Update 2026-11-15: both started on branch `03c/gpui-pre`; see the
  updates under 0.2-E. The move builds, tests and draws on Windows (238
  errors, all mechanical) and lifts the `libc` pin; the grid has a first
  tree (a Grid node, a cell node per cell on screen, focus on the active
  cell). Next: the Linux and macOS builds and the release workflow on
  the three runners, then Narrator and VoiceOver by hand.
  Update 2026-11-16: the builds and the release workflow pass on all
  three runners with `gpui-pre` (960be2c, see 0.2-E), and the grid's tree
  and the window's roles landed (`03c/a11y-grid`, `03c/a11y-shell`).
  Left: Narrator and VoiceOver by hand (0.2-E).

### Waiting on others

Not scheduled; check each again at the start of 0.3.

- **S** ~~Dropping the `libc` pin: waits on the next gpui release (M7).~~
  Done 2026-11-15: lifted by the move to `gpui-pre` (0.3-C); no
  `Cargo.toml` names `libc` any more.
- **L** macOS Developer ID signing and notarisation, **M** Windows
  SmartScreen signing, and a signed AppImage: wait on certificates (M7).
- HTML on the clipboard and pasting between two zcel processes: wait on
  GPUI's clipboard carrying more than text and images (M3).
- Rotated text in the print preview: waits on GPUI turning glyphs (M6).
- The window reads as a "region" to a screen reader on Windows. Its UI
  Automation control type is Window, but its localized type is "region".
  GPUI makes the root node itself with `Role::Window`
  (`gpui-pre-0.3.12/src/window/a11y.rs:481`, pushed from
  `src/window.rs:1740`) and an element can write only its own node, so
  zcel cannot set the root's role or its description. AccessKit's
  Windows adapter then gives UIA no localized type of its own
  (`accesskit_windows-0.34.0/src/node.rs:267` returns only a role
  description) and an ARIA role of "region" for `Role::Window`
  (`src/node.rs:349`), from which UIA takes the word. Waits on
  AccessKit mapping the role, or on GPUI letting an app describe the
  root. Found 2026-12-14.
- GPUI's native prompt on Windows, a task dialog, gives UI Automation
  its buttons as panes with nothing to invoke
  (`gpui-pre-windows-0.3.12/src/window.rs:723`). zcel draws its own
  questions instead (`workbook/prompt.rs`); if GPUI's becomes readable
  the system's box could come back. Found 2026-12-14.
- Motion that GPUI cannot run (F4). gpui-pre 0.3.12 animates an
  element only while it is drawn (`elements/animation.rs`,
  `AnimationExt::with_animation`): an element a view stops drawing goes
  at once, so a menu or dialog cannot leave on Fluent's
  `curve_accelerate_mid`, unless each view keeps a closing surface
  alive itself. Its `hover()` and `active()` styles are refinements
  applied or not on each frame (`styled.rs`, `elements/div.rs`) with no
  transition, so hover and pressed colours cannot change over
  `duration_faster`. Nor does gpui-pre read the system's reduced-motion,
  contrast or colour settings on any platform, and on Windows it
  passes on `WM_SETTINGCHANGE` only for `ImmersiveColorSet` when the
  light or dark mode flips (`gpui-pre-windows-0.3.12/src/events.rs`), so
  zcel reads the registry itself and asks again on activation. Found
  2026-12-14.

## The Fluent plan

Drafted 2026-12-14. Nothing below is started. Today the window has a
menu bar, one toolbar row (`crates/zcel/src/workbook/toolbar.rs`), a
formula bar, sheet tabs and a status bar, drawn from the colour set in
`workbook/theme.rs` with a blue accent. Excel 365 for Windows has a
ribbon, a title bar with search, a backstage view, task panes and a
green accent, all in Fluent 2. This plan closes that gap. It changes the
app crate only; `zcel_core` and `zcel_io` are not touched.

The reference is Excel 365 for Windows 11 at 100%, 150% and 200%
scaling, in its light, dark and contrast themes. Screenshots of Excel
are Microsoft's and stay out of the repository; what is committed is the
measurements taken from them (sizes, colours, spacing) and zcel's own
screenshots.

The plan runs beside 0.3. Anything marked "Data-loss risk" in
`docs/limitations.md` still comes first.

### F0. Measure and decide

Exit: every decision below is written into `docs/design.md`, with the
measurements behind it.

- **S** ~~The measurements: for each surface (title bar, ribbon tabs and
  groups, formula bar, headers, grid, sheet tabs, status bar, a context
  menu, a dialog, a task pane), its sizes, colours, type and spacing in
  the three themes.~~ Done 2026-12-14: Excel 16.0.20625.20206 measured
  at 175% in its White and Black themes through UI Automation and
  captures by window handle; every surface is in `docs/design.md`
  sections 1 and 3, with hover and pressed states of ribbon controls.
  Docs only, so no test holds it. Left: nothing was measured at 100%,
  150% or 200% (the display scale was not to be changed; section 9
  derives what it can), no contrast theme was turned on (section 7 is
  stated, not seen), and Excel for Windows has no single-line ribbon to
  measure (section 3.4). Section 11 lists every gap.
- **S** ~~Tokens. Replace the fields of `Theme` with Fluent 2's tokens:
  neutral and brand colour ramps (the brand ramp built on Excel's green,
  `#107C41`), the type ramp, the spacing scale, corner radii (4 px for
  controls, 8 px for surfaces), stroke widths and shadows. Every view
  reads tokens; no view holds a colour or size of its own.~~
  Done 2026-12-14. Specification: `docs/design.md` section 2 names each
  token with its light and dark value and says where Excel's measured
  value replaces Fluent's; section 4 gives the tokens of each surface
  and section 8 maps every field of the old `Theme` to its token. Code:
  `zcel/src/workbook/tokens.rs` holds the ramps, the type ramp, spacing,
  radii, strokes, shadows, motion and the interface font's stacks;
  `workbook/theme.rs` holds the colour tokens of section 2.3 in a light
  and a dark `Theme`, chosen as before; the old colour names are gone,
  and every view of `workbook/` reads the tokens surface by surface
  (section 8.1 of the document says what each surface got). Tests in
  the two modules hold both ramps, the type ramp, spacing, radii,
  shadows and motion to the document, read the table of section 2.3 out
  of `docs/design.md` and compare every token with it, check the
  contrast of text tokens on their backgrounds (4.5 to 1 for body text),
  and fail when a view makes an interface colour, a type size, a radius
  or a shadow of its own
  (`no_view_holds_a_colour_or_type_size_of_its_own`).
  Left: the layout of each surface is as it was, so the heights of the
  bars and of menu items, the widths of dialogs and of their label
  columns, and the grid's metrics are still constants of their views,
  not Excel's measured values; they change with the surfaces in F1 to
  F3. Borders are one logical pixel, not hairlines of one device pixel.
  Motion tokens exist and nothing uses them yet (F4). The dark danger
  red is 4.16 to 1 on the dark `bg1`, under 4.5 (`docs/design.md` 2.3).
- **S** ~~Fonts. Segoe UI Variable for the interface on Windows; decide
  the nearest system font on macOS and Linux. Aptos Narrow, the default
  cell font of new Excel files, is used when installed and never
  bundled; record the fallback and how far its widths differ.~~ Done
  2026-12-14 in `docs/design.md` section 5. Excel's interface text has
  the metrics of static Segoe UI, so that is zcel's font on Windows,
  not Segoe UI Variable; the system font on macOS; Selawik, Inter or
  Noto Sans on Linux. Aptos Narrow is not a system font on the machine
  measured (Office keeps it in its own cache). The fallback is Calibri,
  then Carlito, whose widest digit (0.5068 em) and line height equal
  Aptos Narrow's, so default columns and rows match; Arial-class fonts
  are one pixel per digit wider. Left: the macOS and Linux statements
  were not checked on those systems.
- **S** ~~Icons. Fluent UI System Icons (MIT) as SVG. List the commands
  that have no icon there, and decide whether icons are embedded in the
  binary. Excel's own icons are not used.~~ Done 2026-12-14: the icon of
  every ribbon control (Fluent base, sizes, filled variant for a toggle
  that is on, accent bars), the 91 controls Fluent has no icon for and
  whether each is composed (55), drawn by zcel (29) or text (7), and the
  mechanism are in `docs/design-ribbon.md`, "Icons". Icons are embedded:
  228 unmodified Fluent SVG files (233 KB) in `assets/icons/fluent/`
  served by a `gpui::AssetSource`, themed through the text colour since
  GPUI paints SVGs as masks; the licence goes in `LICENSE`, `SOURCE` and
  a README section. All files were parsed and drawn with the resvg 0.46
  GPUI uses. No file is added yet. Left: piece R1 of that file. Done
  2026-12-14: piece R1. 241 unmodified Fluent files (the 228 and those
  of the group icons) with `LICENSE` and `SOURCE`, 46 files zcel
  composes or draws for the commands it runs, the asset source
  (`crates/zcel/src/icons.rs`) and the README section are in. Left: the
  icons of commands zcel lacks, each with the piece that adds its
  command.
- **S** ~~Materials. Find out whether gpui-pre can give a window the Mica
  backdrop on Windows 11, and draw into the title bar while keeping the
  system's caption buttons and snap layouts. Record the solid colours to
  fall back on.~~ Done 2026-12-14 in `docs/design.md` section 6, from
  the gpui-pre 0.3.12 source. Mica is available
  (`WindowBackgroundAppearance::MicaBackdrop`) but turns subpixel text
  off for the window, so zcel stays opaque on `#F0F0F0` and `#0A0A0A`.
  A title bar drawn by zcel is available; the system does not draw the
  caption buttons then, zcel does, and snap layouts come from
  `WindowControlArea::Max` answering `HTMAXBUTTON`. Left: none of this
  was run in a window; it is read from the source.
- **S** ~~The ribbon: port or write. OpenSheet
  (`github.com/0xtlt/opensheet`, MIT or Apache-2.0, also Rust and GPUI)
  has a ribbon with contextual tabs and folding in `ribbon.rs` and
  `ribbon_fold.rs`. It follows Excel for Mac and targets an older GPUI
  without the accessibility tree. Read it and decide what to port, with
  attribution, and what to write.~~ Done 2026-12-14: decided file by
  file in `docs/design-ribbon.md`. No code is ported; the folding
  approach (tabulated steps, skipping steps that gain nothing, the
  folded group drawn in full in its popup) and the label split are
  adapted with a credit in the module comments, and the rest is written
  for zcel: the ribbon as data bound to GPUI actions, folding as a pure
  function tested without a window, Excel for Windows' KeyTips and fold
  order measured through UI Automation (`tools/excel_ribbon/`). The same
  file maps all 350 controls of Excel's ribbon to zcel's actions (130
  mapped, 195 missing and shown disabled or left out as Excel does, 25
  out of scope) and splits the F1 ribbon work into pieces R1 to R9 with
  exit tests. Left: those pieces.

### F1. The shell

Exit: beside Excel at the same window size, the title bar, ribbon,
formula bar, sheet tabs and status bar agree with the measurements to
within a pixel at 100%, in light and dark.

- **M** ~~The title bar: drawn by zcel, with the file name and saved
  state, the search box, and the system's caption buttons.~~ Done
  2026-12-14: zcel draws the 48 px title bar (`workbook/title_bar.rs`):
  its icon, Save, Undo and Redo bound to the menu's actions and greyed
  when there is nothing to undo or redo, the file name with "Saved to
  this PC", "Edited" or "Saving…", the search box, and its own Minimize,
  Maximize or Restore and Close at 48 x 48, which on Windows are the
  system's hit-test areas (`docs/design.md`, 6.2). The search box
  (Alt+Q, `workbook/command_search.rs`) lists the menus' commands that
  match what is typed, best first, with the menu each is in, and Enter
  or a click runs the one chosen; a command that cannot run now is
  listed greyed. F6 and Shift+F6 move the keyboard between the grid, the
  status bar, the title bar and the menu bar
  (`workbook/shell_keys.rs`); Tab and the arrows move among a bar's
  controls, Enter or Space presses one, Escape goes back to the grid.
  Checked in a window of the debug build on Windows 11, over UI
  Automation and by window messages: the hit test over every part of
  the bar and along the top edge, maximize and restore by the button
  and by a double click, minimize, a drag of the bar with the mouse,
  the system menu on a right click (`workbook/system_menu.rs`), and
  Close with unsaved changes asking. Tests: `title_bar` (the layout to
  the measurements, the search box moving aside, narrowing and going as
  the window narrows, the saved state, the desktop's button layout, the
  resize edges, the bar's names and states in a window),
  `command_search` (the commands and their paths, the ranking, every
  command of the real menus found by its name, Alt+Q then Enter making
  a cell bold in a window), `shell_keys` (the pane order, Tab past
  disabled controls, every key in a window). Left: the snap-layouts
  flyout was not seen (the hit test it needs is answered); macOS (the
  bar beside the traffic lights) and Linux (client-side decorations
  with the desktop's button layout, resize strips at the edges, the
  system's title bar when the compositor keeps it) are written from the
  GPUI source and were never run; the Undo and Redo history dropdowns,
  AutoSave and the account control are not built; the search box does
  not search the sheet or the help; the F6 order was not checked against
  Excel. Reviewed 2026-12-14 (branch `f1/shell-review`), after the
  ribbon and the controls were merged: a screen reader's press on
  Restore now restores on Windows, by `SC_RESTORE` posted to the
  window's own handle (`system_menu.rs`, which also posts the system
  menu to that handle rather than to the window in front; test
  `a_press_on_restore_restores_the_window`); Save is greyed while a cell
  is edited, as Excel's is (seen over UI Automation; test
  `save_waits_while_a_cell_is_edited_as_in_excel`); Ctrl+Z and Ctrl+Y in
  the search box and the name box no longer undo the sheet (tests
  `the_box_keeps_its_keys_from_the_grid`,
  `the_name_box_takes_a_reference_and_enter_goes_there`); under the
  system's title bar the search box no longer reaches through a dialog
  (test `under_the_systems_title_bar_the_search_box_stays_under_a_dialog`);
  the sheet tabs measure only the tabs on the bar (`tabs_shown`, tests
  in `tabs`). Checked again in the debug build at 175% by window
  messages and UI Automation: the hit test across the bar and its top
  edge, double-click to maximize and back, Maximize and Restore by
  click and by Invoke, Minimize, a maximized window's client area
  exactly the monitor's work area from (0, 0), Close with and without
  unsaved changes, a second window on the book and its Close, and the
  title bar inert under the question box and under Format Cells. zcel
  never kept a window's size and place between runs, so there was
  nothing to restore there; it has no full-screen or tablet posture of
  its own beyond the ribbon's Full-screen mode.
- **L** The ribbon: File, Home, Insert, Page Layout, Formulas, Data,
  Review and View, with groups, large and small buttons, split buttons,
  galleries and dropdowns, each bound to the action the menu has now. It
  replaces the toolbar, and on Windows and Linux the in-window menu bar.
  macOS keeps its menu bar as well. In part 2026-12-14: pieces R1 to R4
  of `docs/design-ribbon.md`, none of which draws anything yet. The
  icons and their asset source; the small actions over dialogs zcel had
  (Format Cells and Page Setup opened at a page, a sparkline's kind and
  points); the ribbon as data (`crates/zcel/src/ribbon/`): 14 tabs with
  every group and control of the mapping table bound to an action or a
  menu, Excel's KeyTips, tooltips, and what each control shows for the
  selection, read from `GridState`. In part 2026-12-14: R5, the ribbon
  drawn (`crates/zcel/src/workbook/ribbon_view.rs`) from the model and
  the fold with the shared controls, every control bound to its action
  or menu, the folded group's popup, tooltips, roles, names, states and
  access keys for screen readers; the toolbar is gone, and the
  in-window menu bar on Windows and Linux (`ZCEL_MENU_BAR` still draws
  it). A test walks the old menu bar and fails if a command is on no
  tab, menu or shortcut. Looked at in a debug build on Windows at 175%:
  each of the seven tabs at three widths in light, and at one in dark,
  a folded group opened and the options menu, captured by window
  handle. With the shell merged the same day: the ribbon is the
  pane F6 reaches after the title bar, the search box lists the
  ribbon's commands by tab and group, and with the system's title bar
  it sits at the right end of the tabs; looked at in the contrast
  theme (Night sky), where the card has an outline. In part
  2026-12-14, the leftovers: the Font, Font Size and Number Format
  boxes are typed in, the Font box completing a font's name as Excel
  does (`ribbon/typing.rs`); Font Color, Fill Color and Borders repeat
  what was last chosen from their menus; Table Design's and
  Sparkline's galleries show the row of styles in use, drawn as their
  dialogs draw them; the split button's arrow, the combo box's arrow
  and the check box have Excel's ribbon sizes through a size parameter
  on the shared controls; 25 controls that showed two letters show a
  Fluent icon. Tests in `ribbon_view/tests.rs` and
  `ribbon/typing.rs`. Left: previews for Cell Styles and the chart
  styles (zcel has no gallery of those to draw from), composed or
  drawn icons in place of the 25 stand-ins and for the commands zcel
  lacks, the last colours kept between runs, hover and pressed states
  compared with Excel by eye, 100% scale, macOS and Linux looked at,
  and the File tab, which is F2's backstage. Reviewed 2026-12-14
  (branch `f1/ribbon-review`): every enabled control of the seven tabs
  pressed over UI Automation and its effect read back, and every
  command and menu item of all 14 tabs run in a test
  (`every_command_of_every_tab_runs_without_a_panic`, 268 in all): no
  panic. Wrong and fixed: Borders' command half was enabled and did
  nothing (it now runs the border last chosen, and reads disabled
  before). The first frame drew within 160 KB of the end of the main
  thread's 1 MB stack in a debug build; `Workbook::render` and the
  ribbon's drawing were split into small functions (start 864 KB to
  312 KB) and `build.rs` reserves 8 MB on Windows, as macOS and Linux
  give; a test draws every tab, a dialog, the backstage, a task pane
  and a folded popup on a 512 KB thread. The tab is fitted once per
  tab and width and drawn from one frame (a debug frame at 2400 px from
  about 25 ms to 15 ms). During an entry Clear, Find & Select, Format
  and Switch Windows are enabled, as in Excel, with their menus
  narrowed to what Excel keeps. Recommended Charts, the Charts
  launcher and Change Chart Type open the Insert Chart dialog; Field
  Settings on a value cell opens Value Field Settings. Left: Excel's
  Bottom Border as Borders' first command; AutoSum, the Formulas
  function library and Arrange All, which Excel also leaves enabled
  during an entry; a Create Sparklines dialog for Sparklines with one
  cell selected (zcel says what to select in the status bar).
  In part 2026-12-24 (branch `f1/ribbon-folding`): Excel's ribbon was
  walked again by UI Automation on all 14 tabs and set beside the
  mapping table: the one control Excel has gained is Auto Refresh in
  PivotTable Analyze's Data group (added, disabled), with which
  PivotChart's KeyTip became J T, C 2 (in the Tools group, which
  zcel leaves out). Twelve rows of
  the table still said missing or disabled for commands that had landed
  (Recommended Charts, Watch Window, Normal, Page Break Preview,
  PivotTable Name, PivotField Name, Show Details, Expand Field, Collapse
  Field, Group Field, +/- Buttons, Field Headers) and say what they run;
  the content test now holds the table's "runs" column to the code as
  well as its names, kinds and KeyTips, and a second test derives the
  counts written over the table (351 controls: 236 run a command, 90
  are missing, of which 33 are shown disabled and 57 left out with
  their groups, 25 out of scope, with what `main` had on the day). No command exists on `main` for any
  control still missing, so none was there to show or enable. KeyTips
  of everything since R7 are held unique within a tab by
  `keytips_within_a_tab_do_not_clash`. Left: a look, control by
  control, at which of Excel's split buttons and galleries zcel draws
  as plain buttons (the table's kinds agree with Excel's control types
  as UI Automation names them, but what each draws was not gone
  through); the contextual tabs appearing and disappearing checked in a
  window against Excel for each kind of selection; and the tabs whose
  work was open elsewhere on the day and were left alone: Shape Format
  and the Shapes gallery, Header & Footer, Slicer, the chart tabs, the
  Office Clipboard and Spelling. Seen and not corrected: SmartArt and
  Screenshot, which are missing commands, draw without an icon in
  Insert's Illustrations.
- **M** ~~Folding: groups collapse in Excel's order as the window narrows,
  and the ribbon collapses to its tabs (Ctrl+F1).~~ Changed 2026-12-14:
  the single-line ribbon is dropped from this item. Excel for Windows
  has none to measure (its Ribbon Display Options offer Full-screen
  mode, Show tabs only and Always show Ribbon; `docs/design.md`, 3.4),
  and principle 5 leaves out what Excel does not have. In part
  2026-12-14: piece R4, the fold engine (`crates/zcel/src/ribbon/fold.rs`),
  a pure function from a tab and a width to each group's layout and
  every control's rectangle, following the order measured from Excel
  (`ribbon/steps.rs`). Tested against Excel's measurements: groups
  within 4 px of Excel's widths (Sparkline's Style within 16), each of
  152 steps within 30 px of the window width where Excel took it. Left:
  the view that draws from it (R5), the scroll arrows when even the
  folded groups do not fit, and collapsing to the tabs (R8). In part
  2026-12-14: the view folds from it, and R8: Ribbon Display Options
  with Always show Ribbon, Show tabs only (Ctrl+F1, a double-click on a
  tab; a tab then shows its commands over the grid) and Full-screen
  mode, kept in the settings (`crates/zcel/src/ribbon/display.rs`). In
  a real window at 175% Home's Clipboard folds between 641 and 645 px
  of window, within about 6 px of where the fold's tests put it. In
  part 2026-12-14: when even the folded groups do not fit, the band
  scrolls under an arrow at each end that has more, and the keyboard
  brings the part it is on into view
  (`a_band_too_narrow_for_its_folded_groups_scrolls_under_two_arrows`).
  Done 2026-12-24 (branch `f1/ribbon-folding`). Excel was measured
  again on all 14 tabs, from the screen's width (2,187 px at 175%) down
  to 200 px, with `tools/excel_ribbon/rows.ps1`; `steps.py` and the new
  `tables.py` reduce the sweep to `ribbon/steps.rs`,
  `ribbon/fold/measured.rs` and the tables of `docs/design-ribbon.md`,
  "Folding, as measured". Excel's ribbon had not changed where the two
  sweeps overlap, but for a new Auto Refresh in PivotTable Analyze's
  Data group (shown disabled). What the wider and narrower sweep and
  the groups added since the first one brought: Home's Cell Styles
  gallery shows five and four columns in a wide window; Data's Outline
  has Excel's three forms; Formulas' Function Library has Excel's
  separator and keeps AutoSum large with the last two lists on two
  rows; a tab with measured steps does nothing past them, so the groups
  Excel never folds (Home's Styles, Page Layout's Page Setup, Formulas'
  Calculation, Insert's Charts and the others each table names) stay
  open and the band scrolls, where zcel folded them before; the arrow
  that scrolls is Excel's box, 24 px wide with a line round it, as high
  as the band (measured: `docs/design-ribbon.md`); the band keeps 28 px
  for Ribbon Display Options, as Excel's does, which with the margins is
  the 49 px of the window Excel has beside its groups when it shows no
  Copilot card (measured in an Excel started with no workbook; the card
  and its gap take 67 px more, and zcel has no such card). Insert's Controls, Page
  Layout's Themes, the Function Library, Data's Forecast and Outline,
  View's Workbook Views, PivotTable Analyze's PivotTable and Actions and
  Chart Design's Location are now held to Excel's widths with the 46
  groups before them: 55 groups within 6 px (Sparkline's Style within
  16), each of 159 steps within 30 px of the window width where Excel
  took it (`ribbon/fold/tests.rs`, without a window). Looked at in a
  debug build at 175% beside Excel's captures: Home, Insert, Formulas
  and View at 1,900, 1,500, 1,200, 900 and 600 px in light (the other
  tabs were captured and not yet looked at), Home also at 700 and
  500 px and in Full-screen mode. Left: Excel's three dots at the top in
  Full-screen mode (a thin line stands for them; seeing Excel's means
  changing the user's Ribbon Display Options, which a probe may not);
  the squeeze of a group's spare padding just before Excel's band
  scrolls; Excel's "Column left" arrow, assumed the mirror of the right
  one; and that at the same window width zcel folds later than this
  machine's Excel by the 67 px of the Copilot card and by the width of
  the groups it leaves out (Add-ins, Filters, Symbols and so on).
  Carried on 2026-12-25 (`04c/ribbon-rest`): PivotChart Analyze, Shape
  Format, Slicer, Timeline and Equation swept as the others were, with
  Excel's window off the screen; the first four fold by it. Equation's
  measurements are in `docs/design-ribbon.md` for when zcel has the tab.
  Only Header & Footer is not measured.
- **M** ~~Contextual tabs: Table Design, PivotTable Analyze, Chart Design
  and the rest appear with the selection.~~ Done 2026-12-14: the rules
  are Excel's, tried in Excel with the mouse and through COM
  (`docs/design-ribbon.md`, "Contextual tabs, as built") and held in
  `crates/zcel/src/ribbon/tabs.rs`, free of the window. A tab that
  comes with the selection is offered and the selected tab stays; a
  table, chart, PivotTable, picture or sparkline just made selects the
  first tab of its context, and so does a double click on a chart or a
  picture; when the selected contextual tab goes, Home is selected
  (not the tab before it: Excel goes to Home from Data too), and
  coming back only offers the tab; it stays while its context stays. A
  contextual tab's name is in the brand colour. Tests: `ribbon::tabs`
  (eight) and
  `contextual_tabs_come_with_the_selection_and_leave_home_selected`.
  Left: inserting a picture through Excel's file dialog was not tried,
  so Picture Format after it is assumed; Excel's Shape Format tab
  (zcel has no shapes). Changed 2026-12-14: what Paste, Undo or Redo
  brings back (a chart pasted, a cut chart's Undo, a table pasted)
  no longer selects its tab, as Excel stays where it was; nor does
  another sheet with more charts or sparklines.
- **M** ~~KeyTips: Alt shows the access keys of tabs and then of commands,
  as `menu.rs` does for menus now.~~ Done 2026-12-14: Alt or F10 shows
  badges on File, the tabs and the title bar's Save, Undo and Redo (1,
  2, 3); a tab's letter shows its commands' badges; a KeyTip of two
  keys narrows on the first; Escape steps back a level; an arrow or
  Tab leaves for the keyboard's own moves; a folded group's keys open
  it with its commands' badges; a menu's keys open it with its access
  letters underlined, and Escape there shows the badges again; Alt+H
  held is Alt then H; Alt+E, D, I, O and T begin the Excel 2003 menus'
  sequences under Excel's "Office access key" box (Alt+E, S is Paste
  Special). Alt, F opens the backstage view with Excel's letters on
  its navigation. It works while a cell is edited and leaves the entry
  going. All of it was tried in Excel first, and the badge is Excel's,
  measured from its badge windows: a square grey box, its keys white,
  on three lines across the band (`docs/design-ribbon.md`, "KeyTips,
  as built"). The state machine is `crates/zcel/src/ribbon/keytips.rs`,
  free of the window. Looked at in a debug build at 175% on each of
  the 14 tabs in light and on Home in dark, and driven with real Alt
  presses (Alt, N; Alt+H, 1; Alt, H, F, F and a font's name).
  Tests: `ribbon::keytips` and seven in `ribbon_view/tests.rs`.
  Reviewed 2026-12-14: the badges go when another window takes the
  keyboard (Alt+Tab, a click elsewhere) and when a dialog opens over
  them, which before left them over it swallowing its letters; Alt
  stays with Find and Replace while it has the keyboard; Alt+Enter,
  Alt+Down and Alt+= keep their own meaning; the Home tab's menus
  opened by a KeyTip carry Excel's letters, read from Excel over UI
  Automation (`ribbon/letters.rs`; Alt, H, E, A is Clear All). Left:
  Excel's letters for the other tabs' menus;
  the title bar's other badges (the search box, the file name);
  Excel's dark-theme badge was not looked at; most of what Excel
  leaves enabled during an entry beyond the clipboard and the fonts;
  accesskit does not pass the access keys to UI Automation.
- **S** ~~The formula bar, name box, sheet tabs and status bar restyled
  from tokens; the zoom slider and the view buttons at the right of the
  status bar.~~ Done 2026-12-14: the formula bar is a 38 px band of
  three rounded boxes 23 high (`workbook/formula_bar.rs`): the name box
  (101 wide, with a grip after it that drags it wider), Cancel, Enter
  and Insert Function (the first two greyed outside an entry), and the
  formula field with a chevron that keeps the bar three lines tall
  (Ctrl+Shift+U); the band still grows with an entry of several lines.
  The sheet tab bar is 32 px (`workbook/tabs.rs`): two scroll buttons
  always there and greyed when there is nothing to scroll, the first tab
  at 105, the active tab white in both themes with semibold text over
  the brand underline, a line between inactive tabs, the New Sheet
  button. The status bar is 22 px (`workbook/status.rs`): Normal as the
  current view with Page Layout and Page Break Preview disabled, Zoom
  Out, the slider (100 wide, a 5 x 11 thumb, 100% at its middle tick),
  Zoom In and the percentage, which goes back to 100%. Every control
  has its role, name and state. Tests: `formula_bar` (the sizes, the
  lines shown, the grip's limits, the buttons' states and the chevron
  in a window), `status` (the sizes, the slider's two halves and their
  inverse, the views and the zoom as a screen reader has them),
  `shell_keys` (the status bar by keyboard). Left: the horizontal
  scroll bar in the tab bar (its place is the element `sheet-tabs-rest`
  in `render_tabs`; the grid draws it under the cells until then) and
  the grip that divides the two; the Page Layout and Page Break Preview
  views themselves; an Insert Function dialog; the status bar's
  Accessibility item and resize grip; a comparison beside Excel to the
  pixel (the sizes are the measured ones, the result was looked at, not
  laid over a capture).
- **M** ~~Accessibility of all of it through the tree 0.2-E built: roles,
  names and states for tabs, groups and each kind of button.~~ Done
  2026-12-14: every tab of a debug build was walked over UI Automation
  by script and compared with the same walk of Excel's ribbon
  (`tools/excel_ribbon/walk_zcel.ps1`, `compare.py`): 266 controls on
  the 14 tabs have Excel's kind and name, and each difference by
  control type is listed with its reason in `docs/design-ribbon.md`,
  "Keyboard and screen readers, as built". Changed from the walk: a
  toggle zcel lacks reads as a toggle, off; a gallery's opener has the
  gallery's name. Every part is reached by keyboard: tabs, controls,
  both halves of a split button, the typed boxes, launchers, the
  folded group's popup, the band over the grid when only the tabs
  show, Ribbon Display Options and File; the grid has the keyboard
  again after a command. Left: listening with Narrator, NVDA and Orca;
  the styles a gallery shows in the band are not keyboard stops (the
  whole gallery opens instead); the parts are not keyboard focusable
  in UI Automation, the window keeping one focus and naming the
  current part; Excel's groups around a split button and a gallery
  have no accesskit role.

### F2. Menus, dialogs and panes

Exit: every dialog and menu draws from the shared controls; none sets a
colour, radius or font size of its own.

- **M** ~~A set of controls drawn once from tokens: button, split button,
  checkbox, radio button, combo box, text field, spin box, slider, tab
  strip, list, tooltip, with hover, pressed, focused and disabled
  states.~~ Done 2026-12-14. `workbook/controls.rs` holds the looks, each
  drawn once from tokens with its states (button standard, brand and
  subtle, split button, check and radio marks, field box, combo box and
  its list, spin arrows, slider, tab, tab strip and page, list and row,
  swatch, gallery cell, tooltip, focus ring, the underlined access key);
  `workbook/widgets.rs` makes the dialog-level ones of them with a role,
  a name, a state and a stop of the keyboard (tab strip as `Tab` in a
  `TabList`, combo box with its list, colour combo with a palette, spin
  box, slider, list, swatch grid, gallery, picture radio and toggle).
  `dialog_keys.rs` gained the combo box, spin box, slider and grid cell
  as kinds of stop; every behaviour it had is kept. Left: the slider is
  drawn and tested but no dialog uses one yet; the old toolbar and the
  panes (find, notes, filter, conditional formats, print preview) still
  draw fields and buttons of their own, from tokens.
- **M** ~~Context menus and dropdowns as Fluent flyouts: rounded, with a
  shadow, icons and shortcut text; the mini toolbar above the cell menu.~~
  Done 2026-12-14 in `workbook/flyout.rs`, which `workbook/menu.rs` draws
  every dropdown and context menu through: items 30 high, the command's
  icon at 11 and its text at 38, separators from 34, the shortcut and
  the submenu chevron at the right, a check mark for a ticked item, and
  the focus ring on the item the keyboard is on (the pointer's highlight
  has none). A submenu opens at the measured edge of its parent. An item
  shows the icon `docs/design-ribbon.md` names for its command
  (`flyout::icon_of`, by action). A right-click on a cell shows the mini
  toolbar 15 px over the menu, bound to the formatting actions. Left:
  the mini toolbar's order of tools is from memory of Excel's, not read
  from it; Accounting, Comma Style and Format Painter are shown disabled;
  it closes with the menu after a tool is used; it does not appear on a
  selection made with the mouse, only with the cell menu.
- **L** The dialogs rebuilt on the controls: Format Cells first, then
  the rest in order of use. Part done 2026-12-14: the frame, Format
  Cells, and the dialogs listed below. Every dialog made with
  `dialog::panel` has the frame through that one function: a 30 px title
  row with the name and a close button, dragging by the title row inside
  the window, radius and shadow, a row of 78 px buttons 10 apart with
  the default button first and in the brand colour, and Alt with an
  underlined letter as access key. Format Cells is rebuilt page by page
  against Excel's dialog as read over UI Automation
  (`workbook/format_cells.rs`): 522 wide, a real tab strip, Excel's
  controls in Excel's order with its labels and access keys; what zcel
  has not is shown disabled. The others were rebuilt the same way, each
  against Excel 16.0.20625 read over UI Automation at 175 %, each with a
  test of its own in its file that reads the roles, names, access keys
  and disabled state of its controls and drives it by the keyboard:
  Sort (`sort.rs`: the toolbar of Add, Delete and Copy Level, Move Up
  and Down, Options and My data has headers over a list of levels whose
  Column, Sort On and Order are combo boxes; Sort Options over it),
  Data Validation (`validation.rs`: a tab strip of Settings, Input
  Message and Error Alert; Allow, Data and Style combo boxes; Clear All
  at the left), Page Setup (`print.rs`: a tab strip of four pages, spin
  boxes for the scale, the pages to fit and the margins round a picture
  of the page, combo boxes for the paper, the ready-made headers and
  footers and the cell errors; Custom Header and Custom Footer open
  Excel's Header and Footer dialogs), Paste Special (`clipboard.rs`:
  Excel's twelve choices and five operations in two columns), Name
  Manager, New Name and Edit Name (`names.rs`), Row Height and Column
  Width (`sizes.rs`), Calculation Options (`calc.rs`: Excel's
  Calculation options with the two limits as text fields), Protect
  Sheet, Protect Structure and Windows and Allow Users to Edit Ranges
  with New Range (`protection.rs`, `edit_ranges.rs`), Create Table and
  Resize Table with the table styles as galleries (`tables.rs`), Text
  Import (`text_import.rs`: combo boxes and the preview as a list), Edit
  Sparklines, Edit Sparkline Data, Sparkline Options and the sparkline
  styles (`sparkline_edit.rs`, `sparkline_dialog.rs`), Edit Chart
  (`charts.rs`: the type and the palettes as galleries, the legend and
  the style as combo boxes, the colours as the shared swatches), and
  the conditional formatting rules, which now have the frame as Excel's
  Conditional Formatting Rules Manager (`conditional.rs`). Decisions
  taken on the way, each reversible: the helpers the dialogs share that
  are not controls of their own (a text field, a tall box and a spin box
  on the dialog's text target, a disabled field and radio button, a
  heading with its rule, a framed group, a glyph button, the line for an
  error) are in `workbook/dialog_field.rs`, so that `controls.rs`,
  `widgets.rs` and `dialog.rs` were left as they were but for one
  addition: Alt with the letter in a radio button's own label chooses
  it, where it only gave it the focus (`dialog.rs`, `own_access`). A
  dialog over a dialog (Sort Options, Header) is drawn in a nested
  `dialog::scope` over a backdrop of its own while the one under it
  drops its key context. Where Excel opens a second dialog that zcel
  folds into the first (Confirm Password), the field stays in the first
  dialog under Excel's words. A control Excel has and zcel has not is
  drawn disabled and is no stop of the keyboard. Dialogs Excel has no
  one dialog for (Sparkline Options, Edit Chart, Rename Table, Table
  Style, Text Import as one page) keep zcel's arrangement on the shared
  controls with Excel's words for their parts. What differs from Excel
  in each is in `docs/limitations.md` under "Rebuilt dialogs". A second
  pass, 2026-12-14, looked at the rebuilt dialogs in the running app in
  both appearances and mended what it found (Calculation Options keeps
  its two limits enabled, Protect Sheet's allowances scroll to the box
  the keyboard reaches, Edit Chart's Monochromatic palettes stand in the
  rows the arrows move by, Sparkline Options scrolls in a short window;
  the labels of Data Validation's "equal to" rows were read from Excel
  and were right), and rebuilt: the AutoFilter menu as Excel's flyout
  through `workbook/flyout.rs` and the shared controls, with a keyboard
  of its own, and Custom AutoFilter and Top 10 AutoFilter as dialogs
  (`filter.rs`); Find and Replace as Excel's dialog of two tabs with
  Options and Find All (`find.rs`); Go To (`go_to.rs`); Insert Hyperlink
  (`links.rs`); the message box (`prompt.rs`); Value Field Settings
  (`pivot_dialogs.rs`); and a new Insert Chart dialog, Excel's All Charts
  page (`insert_chart.rs`). Decisions of that pass: a dialog that leaves
  the grid in reach (Find and Replace, the AutoFilter's) takes Alt and a
  letter as its access key before the ribbon's KeyTips do; F5 opens Go
  To and the name box takes Excel's Alt+F3; Go To refuses what is no
  reference and never defines a name; the AutoFilter flyout shows Sort
  by Color and Sheet View disabled and has no resize grip. The
  other PivotTable dialogs were done the same day (`pivot_settings.rs`,
  `pivot_dialogs.rs`, `pivot_filter.rs`): PivotTable from table or
  range, opened on one cell or away from any data too, Field Settings,
  PivotTable Options, Grouping, Insert Calculated Field and Item, and
  Value Field Settings' Custom Name and Number Format, each measured in
  Excel 365 and operated in the debug build, light and dark; a book made
  through them opens in Excel with the same table. Left:
  a ribbon control for Insert Chart (the Insert tab's Charts
  launcher and Recommended Charts, and Change Chart Type, which is the
  same dialog in Excel); the Recommended Charts tab and the subtypes
  zcel does not draw; Go To Special; print preview (`preview.rs`), whose
  controls are its own; and the grouping and unhide dialogs.
  In part 2026-12-24 (branch `f1/ribbon-folding`): 35 dialogs were set
  beside Excel's as Active Accessibility gives them, control by control
  (`docs/design-dialogs.md` has the method, the table and what could
  not be read; `tools/excel_dialogs/` the probe). Their words, order
  and access keys were Excel's already, with these faults, corrected:
  Alt+B in Move or Copy pressed OK and Alt+S in New Formatting Rule did
  nothing (a label made after the list it names), and Go To, Add Watch
  and Options closed on a click outside them. The walk
  `every_dialog_draws_one_default_button_and_enter_presses_it` has 64
  dialogs for 37, names every fault it finds in one run, and holds the
  two keys. Seven were looked at in a debug build at 175% in light and
  dark (Format Cells, Advanced Filter, Remove Duplicates, Insert
  Function, Zoom, Custom Views, Protect Sheet). Left: the rest looked
  at in a window; Insert Function's search box, which cuts the end of
  its prompt; the dialogs Excel would not open without keys
  (`docs/design-dialogs.md` lists them); every page of the tabbed
  dialogs and every step of the wizards; sizes and places compared (the
  probe writes Excel's down, nothing reads them yet); the dialogs whose
  work was open elsewhere on the day (encrypted files' password,
  drawings, slicers, header and footer, Office Clipboard, spelling,
  Insert Chart, which still closes on a click outside it).
- **M** ~~Task panes docked at the right for what Excel shows in one
  (Format Chart Area, PivotTable Fields, Comments).~~ Done 2026-12-14:
  `workbook/task_pane.rs` is the dock (the grid and the sheet-tab bar
  give it its width, a title row with Close, the edge resized by the
  pointer or the arrow keys, several panes behind a rail of tabs as
  Excel stacks them, the width kept for the run, F6 and Escape);
  PivotTable Fields is docked in it from `pivots.rs`, and Review > Show
  Comments opens `workbook/comments_pane.rs`, the sheet's threads in
  cards with a reply box, Resolve and Delete. Excel's measures are in
  `docs/design.md` 3.17, the decisions in its section 10 (38, 39).
  Tests: `workbook/task_pane/tests.rs` (the dock's state and widths
  without a window; docking, F6, the rail and a reply in a headless
  one), `workbook/comments_pane.rs`, `workbook/shell_keys.rs`. Left:
  Format Chart Area is the pane's frame only, opened by nothing but the
  debug switch `ZCEL_TASK_PANE=formatchartarea`: the options of Edit
  Chart move in when `charts.rs` is rebuilt (call
  `Workbook::open_task_pane(PaneId::FormatChart, ..)` and fill the
  body in `render_task_pane`). PivotTable Fields
  became Excel's live pane on the same day (`pivot_fields.rs`, 0.4-I).
  Comments has
  no Edit, no mentions in a reply, no filter and lists the sheet shown
  only. A pane cannot be undocked or moved to the left, and there is
  no Task Pane Options menu. Resizing by the pointer was not tried by
  hand.
- **M** ~~The backstage view: File opens Home, New, Open, Save As, Print
  and Options over the whole window.~~ Done 2026-12-14:
  `workbook/backstage.rs` (the view, its navigation and the commands
  the search box lists), `backstage/pages.rs` (Home, New, Open, Info,
  Export), `backstage/save_as.rs`, `workbook/preview.rs` (the Print
  page: the print preview view moved into it) and `workbook/options.rs`
  (the Options dialog: General, Formulas, Save, Advanced, holding every
  setting, AutoRecover among them as a new one). The File tab's interim
  menu and its Options submenu are gone. Excel's measures are in
  `docs/design.md` 3.15 and 3.16, the decisions in its section 10 (33
  to 37). Tests: `workbook/backstage/tests.rs`, `workbook/options.rs`,
  `workbook/preview.rs`, `workbook/settings.rs`. Left: templates, a
  search of the recent files, pinning, Favorites, the folder's files on
  Save As, Share and Account; on Print, copies, the printer, a range of
  pages, Show Margins and Zoom to Page; in Options, the settings zcel
  does not have. KeyTips on the navigation are the ribbon's work: each
  item has its letter (`backstage::Item::keytip`) and
  `Workbook::backstage_press` runs it.
  Review 2026-12-14 (branch `f2/backstage-review`), operated over UI
  Automation in the debug build: fixed the keyboard left in the grid
  behind the view by a title-bar button and behind PivotTable Fields by
  a click (debug builds panicked on the double active descendant), a
  pane's ring kept for a frame after it lost the keyboard, a screen
  reader's SetFocus into a pane leaving the keys in the grid, Back
  under Page Setup, a recent file opened twice, Save As dropping macros
  without asking and running while busy, `settings.txt` lost when not
  UTF-8, one more AutoRecover copy after turning it off, and F12. Left
  for others: the File tab still says `popup: Menu` (ribbon), and
  ~~Browse or Explorer opening a file a window has open still opens it
  twice (`document.rs`).~~ Done 2026-12-14: see below.
  Update 2026-12-14 (branch `f2/focus-invariant`): one authority on the
  keyboard (`workbook/keyboard.rs`), run once per frame before anything
  is drawn, decides which part owns the keyboard and grants the screen
  reader's focus to that part's first claim alone, so that two claims
  in a frame cannot happen; `sync_backstage`, the focus half of
  `sync_dock`, `settle_search` and `sync_menu_focus` are folded into it
  (`docs/design.md` 10, 40). A model-based test
  (`keyboard/tests.rs`, seed `0x5EED_F2F2_2026_1214`) drives random
  clicks, SetFocus, Invoke, keys and sheet tabs and checks the owner
  after each frame. A panic writes the unsaved changes to the recovery
  copies (`recovery.rs`, 43). Every open of a file goes through
  `document.rs` `open_file`, which brings forward the window that has
  it (41). Save As: `foo.` is `foo.xlsx`, a path over 255 characters is
  refused, and Ctrl+S in the view saves and closes it (42). Left: the
  claim on a focused node is still possible in GPUI's terms where a
  part's own focused element is current (not seen; a headless test
  cannot build GPUI's tree), and nobody has listened with Narrator.

### F3. The grid

Exit: a screenshot of a fixture workbook in zcel and one in Excel differ
only where fonts differ.

- **S** ~~Headers, gridlines, the selection border and fill handle, the
  copy outline and the freeze lines in Excel's colours and weights.~~
  Done 2026-12-14, with the sizes under them. The grid is sized from the
  book's default font as Excel sizes it, by rules read from Excel through
  COM and kept in `crates/zcel/src/state/metrics.rs` with the measured
  tables as tests: a column is counted in the font's widest digit at the
  font's own size (64 px for Calibri or Aptos Narrow 11, where it was
  68 to 73), a row is as tall as a line of the font (20 px, where it was
  24; `max(em, ascent) + descent + 1`, exact against Excel for Calibri,
  Cambria, Tahoma and Consolas from 6 to 72 points), points become
  pixels at 96 to the inch (11 pt is 14.67 px, where it was 14), and a
  height from a file is cut to whole pixels as Excel cuts it. Cells draw
  in the book's default font, or the first installed of the fallbacks of
  `docs/design.md` 5.2 (`workbook/styling.rs`, `Fonts`). The column
  headers are a default row high and the row headers as wide as the
  digits of the last row on screen (26 px, 33 from row 1000), both
  following the font and the zoom, where they were 24 and 52. Gridlines,
  header lines and the freeze line are one device pixel; the selection
  has a border of two device pixels on and outside the gridlines around
  the whole range (`workbook/panes.rs`, `outline_box`), the range's fill
  over every cell but the active one with a device pixel left inside the
  border (`workbook/plain.rs`, `shade_insets`), and a fill handle of
  seven device pixels on its corner that takes a press within nine
  logical pixels. Selected headers carry the selection's colour on their
  edge. All in the grid's tokens. Tests: `state::metrics`,
  `the_grid_is_sized_by_the_books_default_font`,
  `row_headers_widen_as_longer_row_numbers_scroll_into_view`,
  `the_corpus_keeps_the_widths_and_heights_of_its_files` (22 columns and
  2 rows of the corpus against the pixels Excel showed),
  `the_selections_border_lies_on_and_outside_the_bounding_gridlines`,
  `a_selected_range_is_shaded_but_for_its_active_cell`. Decisions made
  on the way, each reversible: new books stay Calibri 11 in the model
  (same digit and line as Aptos Narrow, and drawn in Aptos Narrow only
  when the file names it); zoom multiplies the 100% sizes and does not
  redo Excel's rounding at the zoomed size; the fill handle is seven
  device pixels with its white edge counted in; a dashed outline (copy,
  pointing, fill target) lies where the selection's border does, over a
  line of the sheet's colour so its gaps show. Left: Excel's widths at
  scales other than 100% (its digit is rounded in device pixels, so its
  default column is 68.6 logical px at 175%; zcel keeps 64, decision 12
  of the design); the pixel or two Excel's hinted fonts differ by (Arial
  above 32 pt, Aptos Narrow above 22 pt, Times New Roman, Segoe UI); the
  extra pixel Excel gives a row whose font is not the book's default;
  the copy outline does not move, and Excel's was not measured.
  Reviewed 2026-12-14 (branch `f3/grid-finish`): the 96 dpi tables of
  `state/metrics.rs` were read from Excel by giving fonts 4/7 of their
  size on the 168 dpi screen (the same pixels to the em), and all hold
  but Calibri 8, whose row Excel makes a pixel shorter (10.5 pt) than the
  rule (11.25), now recorded in the test; default columns at 96 dpi are
  a new test (`default_columns_at_100_percent_are_as_wide_as_excel_makes_them`).
  A sheet's own default column width is read and kept: `defaultColWidth`
  as a stored width, else `baseColWidth` digits padded and rounded up to
  eight pixels, as measured in Excel (`zcel_core::DefaultColWidth`,
  `GridState::default_col_width`; tests
  `a_sheets_default_column_width_is_the_one_its_file_gives`,
  `a_sheets_default_column_width_is_read_and_kept` in
  `crates/zcel_io/tests/fidelity.rs`). Fixed in review: the row headers
  were a digit short with hidden rows on screen and widened a row early
  under frozen rows (`fit_row_header`; test
  `row_headers_fit_the_last_row_drawn_past_hidden_and_frozen_rows`); a
  press just right of a header's edge both resized it and selected the
  next line, and header labels were no longer clipped (the handle is now
  half in each header; tests
  `the_line_drawn_before_skips_hidden_and_scrolled_off_lines`,
  `a_press_just_past_a_column_edge_resizes_and_selects_nothing`); a click
  in a pane right of a split landed columns to the right (`plain_run`,
  older than this item; test
  `a_click_in_a_pane_right_of_a_split_lands_on_the_cell_under_it`).
  Frame time, release builds on a 20000 by 40 sheet: the grid is built
  in the same 2.8 µs a visible cell as before (1.2 µs on a sparse
  sheet); it shows about 36 % more cells, so a frame takes about a third
  longer (1.9 ms against 1.45 ms).
- **S** ~~Scroll bars, the sheet-tab scroll buttons and the split handles.~~
  Scroll bars done 2026-12-14 as `docs/design.md` 3.9 has them: 17 px
  bars beside the cells (they lay over them, 11 px), a rounded track and
  an 8 px thumb, and an arrow button at each end that scrolls one line;
  named for screen readers (`Workbook::scroll_bar` in
  `crates/zcel/src/workbook.rs`; test
  `a_scroll_bars_lane_is_what_its_arrow_buttons_leave`). Done
  2026-12-14 (branch `f3/grid-finish`): the horizontal bar is in the
  sheet-tab bar, right of the tabs, which take 60 % of it (Excel's
  `TabRatio`) with a grip between them dragged to share it; panes side
  by side each have a bar there as wide as their share
  (`workbook/h_scroll.rs`; test
  `the_grip_follows_the_pointer_and_the_bar_keeps_room`). Arrow buttons
  repeat while held, after 500 ms and every 62 ms as Excel does, and a
  held lane pages until the thumb reaches the pointer (tests
  `a_held_arrow_scrolls_again_after_half_a_second_then_steadily`,
  `a_held_lane_pages_until_the_thumb_reaches_the_pointer`); the thumb's
  mapping holds at row 1,048,576 (`thumb_geometry`). Excel 2013 and
  later has no split boxes on its scroll bars, so there are no grid-side
  split handles to add; the sheet-tab scroll buttons are the shell's
  (`workbook/tabs.rs`, F1). Left: the tab ratio is not read from or
  written to the file (`workbookView tabRatio`); the repeat goes on
  while the pointer is held off the button, where Excel pauses it.
- **S** ~~Filter buttons, validation dropdowns, note and comment marks,
  spill borders and the reference colours of an edited formula.~~ Done
  2026-12-14 (branch `f3/grid-finish`), measured in Excel 365 at 175 %
  and kept in `docs/design.md` 3.7 and `workbook/sheet_look.rs`: the
  dropdown button of a filter heading or a validation list is a 29
  device pixel light square with a grey border and arrow (a funnel when
  filtered), against the cell's right gridline (a list's just past it),
  a device pixel above the bottom one, named as a button; a note's mark
  is a red corner triangle and a thread's a purple flag; a note's box
  stays yellow with black text in the dark theme; a spill range has a
  thin blue line with a soft shadow; an edited formula's references take
  Excel's seven colours, with a white inner line, a tenth's tint and
  corner squares. All on the white sheet in both themes, the window's
  colours in a contrast theme. Tests: `sheet_look::tests`,
  `the_selections_border_lies_on_and_outside_the_bounding_gridlines`.
  Left: the filtered funnel's shape and a resolved thread's grey were
  not measured; the spill shadow is drawn along the sides only (not
  round the corners); Excel's dropdown buttons change on hover and
  press, zcel's do not.

### F4. Themes

Exit: zcel follows the system's theme and contrast setting as Excel
does, and each theme passes the same comparisons.

- **M** ~~Dark, as Excel's dark theme draws it (dark chrome; cells keep
  their file's colours unless the dark-cells option is on).~~ Done
  2026-12-14: every dialog, menu, dropdown, bar, popup and the print
  preview was opened in the debug build with `ZCEL_APPEARANCE=dark`,
  captured by its window handle and looked at (`docs/design.md` 8.2).
  All read; the one token changed is the dark danger red, lightened from
  Fluent's `#DC626D` (4.16 to 1) to `#DE6D77` (4.54), decision 19. The
  sheet stays white, as in Excel's Black theme. `workbook/theme.rs`
  tests hold every text token to 4.5 to 1 on its backgrounds, the danger
  red included. Left: the dark-cells option is not built; a note's box
  is dark where Excel's stays yellow, a note's mark takes the chrome's
  red, and the sheet's filter buttons are dark in both themes, which
  need view changes (8.2).
- **M** ~~The contrast themes of Windows, read from the system's
  colours.~~ Done 2026-12-14: `workbook/system.rs` reads the contrast
  flag and the eight system colours from the registry through
  `windows-registry` (now a direct dependency on Windows), and
  `Theme::contrast` maps them onto every token as `docs/design.md`
  section 7 says (7.1 for what was decided on the way); no shadows are
  drawn. The system is asked again when a window is activated or the
  system's mode changes. `ZCEL_APPEARANCE=contrast` draws Windows' Night
  sky palette. Tests feed the reader fake registry values (Night sky's,
  a broken colour, the flag off), check the mapping, and hold the four
  contrast themes of Windows 11 to the same contrast checks as light and
  dark. Left: no contrast theme was turned on (seen only through the
  override); a hovered item is Highlight mixed into Window rather than
  Highlight with HighlightText, and buttons get no border of their own,
  which need the views to change; macOS's Increase Contrast and Linux's
  contrast setting are not read (`docs/limitations.md`).
- **S** ~~Office Theme under Options: Use system setting, Light, Dark.~~
  Done 2026-12-14 as File > Office Theme (the backstage's Options page
  does not exist yet), with Excel's names: Use system setting, White,
  Black. Kept as `office-theme` in `settings.txt` beside
  `formula-language`, applied at once to every window;
  `ZCEL_APPEARANCE` overrides it at startup and a pick overrides that.
  A contrast theme of the system wins over it, as in Excel. Tests in
  `workbook/settings.rs` (the file, the precedence, the menu) and
  `workbook/theme.rs` (`the_choice_and_the_system_decide_the_set`).
  Moved 2026-12-14 to File > Options > General (`workbook/options.rs`);
  the commands stay for the search box.
- **S** ~~Motion: Fluent's durations and curves for flyouts and panes,
  off when the system asks for reduced motion.~~ Done 2026-12-14:
  `workbook/motion.rs` fades and slides menus and dropdowns in over 150
  ms and dialogs, panes and the question box over 250 ms on
  `curve_decelerate_mid`, through gpui-pre's `with_animation`, which
  stops when `App::reduce_motion` is set. zcel sets that from Windows'
  Animation effects, read from bit 33 of `UserPreferencesMask` in the
  registry (`docs/design.md` 2.7), or from `ZCEL_REDUCE_MOTION`. Tests
  in `motion.rs` and `system.rs`. Left: leaving animations, hover and
  pressed transitions (waiting on GPUI, below), submenus inside an open
  menu, and reduced motion on macOS and Linux.

## After 0.3: the 0.4 plan

Drafted 2026-12-14 from the survey in `docs/excel-gaps.md`, which holds
for every gap what Excel does, what zcel has towards it, what it needs
and the evidence. Nothing below is started. 0.3 is done but for what
waits on others, and the Fluent plan is being built; this plan is the
rest of Excel 365 for Windows that is in scope, 124 gaps: 32 S, 64 M,
24 L and 4 XL.

Order. Within each group, items go by how often a spreadsheet user
meets the gap, not by ease. The groups go the same way, with two
exceptions made for the team: 0.4-A is engine work in `zcel_core` alone
and 0.4-B is file and model work in `zcel_io` and `zcel_core`, so both
start now beside the Fluent plan, which changes only the app crate; and
0.4-B is data loss, which principle 1 puts first anyway. From 0.4-C on,
items need the interface, and most of them a ribbon control that F1
already shows disabled; their dialogs are built on F2's controls.

The test, wherever Excel can be asked: Excel 365 for Windows makes the
case over COM (`tools/oracle/windows/`), zcel does the same, and the two
results agree cell for cell or part for part; and Excel opens what zcel
writes without repair (`resave-check.ps1` and `write_files_for_excel`).

Lanes. These can run at the same time, by separate engineers, without
editing the same files:

| Lane | Group | Files | Can start |
| --- | --- | --- | --- |
| Functions | 0.4-A | `zcel_core/src/formula/eval/*.rs`, `formula/catalog.rs` | now |
| Calculation | 0.4-A | `zcel_core/src/book/calc.rs`, `book/deps.rs`, `formula/eval.rs` | now |
| Cell formats kept | 0.4-B | `zcel_core/src/style.rs`, `zcel_io/src/styles.rs` | now |
| Sheet structure kept | 0.4-B | `zcel_io/src/cells.rs`, `layout.rs`, `package.rs`, `zcel_core/src/book/` (a new outline module) | now |
| Files | 0.4-B, 0.4-K | `zcel_io/src/archive.rs`, `lib.rs`, new reader and writer modules | now |
| Chart kinds | 0.4-H | `zcel_core/src/chart.rs`, `chart/`, `zcel_io/src/charts.rs` | now (the layouts; galleries after F1) |
| Number formats and Flash Fill | 0.4-J, 0.4-D | `zcel_core/src/format.rs`; a new `zcel_core/src/flash_fill.rs` | now (the engines; the commands after F1) |
| Interface | 0.4-C onwards | `zcel/src/state/`, `zcel/src/workbook/`, `zcel/src/ribbon/content/` | as F1 and F2 land, coordinated with their owners |

The two 0.4-A lanes share `catalog.rs` and `docs/functions.md` only
where a function is added, which merges easily. Interface items whose
logic lives in `GridState` (`zcel/src/state/`) can be built and tested
there before their dialog or ribbon control exists.

### 0.4-A. The engine: missing functions and calculation features

Exit: `docs/functions.md` lists every function on Microsoft's
alphabetical list that is in scope (`docs/excel-gaps.md`, "Functions"),
each checked against Excel; every calculation feature the later groups
need has its API in `zcel_core`, tested without a window.

- **S** ~~The range operator between references of every kind, as in
  `Sheet1!$A$1:INDEX(Sheet1!$A:$A,COUNTA(Sheet1!$A:$A))`.~~ Done
  2026-12-25: either side of `:` is a cell, whole lines, a name, a spill,
  brackets, or a call of one of the functions Excel lets give a reference
  (`may_be_reference`, the same list its arguments go by); anything else is
  refused as it is typed. `Parser::ranges` reads it, tighter than a space,
  a comma and `@`, and XLOOKUP, TAKE, DROP, REDUCE and `@` now give the
  cells they find and not only their values (`Eval::returned`). A
  parameter of LET or LAMBDA at the start of a range is no column
  (`Token::Param`). 203 cases Excel computed
  (`function-cases/range-operator.txt`) agree, and
  `crates/zcel_io/tests/range_operator.rs` compares what is saved with
  what Excel saved. Excel does not take such ranges, unions, intersections
  or array constants typed in the formula of a data validation or a
  conditional format, and so neither does zcel
  (`Book::check_rule_formula`); a file's are worked out.
- **M** ~~GETPIVOTDATA: the value a PivotTable shows for a data field and
  pairs of field and item, from the table's laid-out lines
  (`book/pivots.rs`), `#REF!` where the table does not show it, and
  recalculated when the table is refreshed or rearranged. Done when
  Excel's results for a corpus of tables (every layout, subtotals, grand
  totals, grouped and calculated items, dates) match.~~ Done 2026-12-14:
  both forms of the arguments (field and item pairs, and the older
  `GETPIVOTDATA(table, "East Apple")`), over 1,032 cases Excel computed
  on sixteen tables: compact, outline and tabular, subtotals and grand
  totals on and off, one and two value fields across and down, a filter
  set to one item and left open, numbers and dates as items. All agree.
  The function is volatile, which is how it follows a refresh without a
  dependency on the table; that is one recalculation of each such
  formula for every change, and a dependency in `deps.rs` would be
  better (decision of the functions lane, which leaves `deps.rs` to the
  calculation lane). `formula::pivot_data_formula` writes the formula
  for a value picked while typing, for 0.4-E; Excel's own text for it
  cannot be read over COM, so it is checked only by finding the value
  again. Left: tables with fields only across the top or with no field,
  which zcel does not refresh, so their cases (134) could not be run;
  grouped fields, calculated items, hidden items, values shown as a
  share and fields with a caption were not compared with Excel.
- **M** ~~Data tables computed: a `TABLE(row_input, col_input)` block of
  one or two variables is filled by putting each input into its cell and
  recalculating its dependents, without changing the sheet; "Automatic
  except for data tables" leaves them for F9. Needs the block kept by
  0.4-B. Done when tables of one and two variables Excel made (loan
  payments, nested lookups, a table reading another) compute to Excel's
  values, and editing an input recalculates them.~~
  Done 2026-12-14 in the engine: `book/data_table_calc.rs` computes
  the tables `book/data_tables.rs` keeps (0.4-B's model), by putting
  each value into the input cells of a scratch copy of the book and
  reading the formula back. Tables are recalculated in dependency
  order with everything else (`book/calc.rs`) and left for a request
  under `CalcSettings::tables_on_request`; a file's tables keep their
  saved values until something they read changes or a calculation is
  asked for. `Book::make_data_table`, `add_data_table`,
  `clear_data_table` and `undo_data_table` make and remove one as one
  undo step, refusing what Excel refuses (`MakeDataTableError`), and
  `data_table_formula` gives the `=TABLE(A1,B1)` a result cell shows.
  Held by `data_tables_match_excel` (`tests/excel_calc.rs`), which
  replays sixteen workbooks Excel built over COM
  (`tools/oracle/windows/make-data-tables.ps1`: one and two variables,
  loan payments, nested lookups, a table reading another, another
  sheet between, automatic except for data tables, what Excel refuses,
  lines inserted and deleted), and by the unit tests of
  `data_table_calc.rs`, which also hold what a second reading asked
  Excel about: a deleted input cell gives `#REF!` in every result, the
  corner of a table of one variable is no part of it, a formula that
  reads its own table's results is no circular reference, and a table
  follows values an array spills or another table computes. Left: the
  What-If dialog (0.4-F). Decided: what a change writes over a table's
  results stands until that change has been checked
  (`Book::recalculate_written`), so that the grid can refuse it or end
  the table; a table that reads another table is computed
  after it, where Excel computes tables in an order of its own and can
  show the earlier table's previous values until the next
  recalculation; zcel shows what Excel shows after F9.
  Since 2026-12-24 the tables of one calculation share one scratch
  copy, where each made its own
  (`many_tables_are_worked_out_in_reasonable_time`).
- **S** ~~Goal Seek's search: one cell changed until a formula reaches a
  target, as Excel's Goal Seek does (its iteration count, tolerance and
  starting steps), returning the value found or that none was. Done
  when the results of `Range.GoalSeek` over linear, nonlinear and
  unsolvable cases match Excel's to its displayed precision.~~
  Done 2026-12-14 in the engine: `book/goal_seek.rs` has the search
  as a pure function (`goal_seek(f, start, target, max_iterations,
  max_change)`) and `Book::goal_seek(set, target, changing)`, which
  runs it on a copy and returns the value to put in the changing cell
  with `Book::set_number` as one undo step, the cell keeping the
  format it shows (`5%`). The search was worked out
  from Excel's results: steps of a hundredth of the start, a capped
  secant, halving and doubling a step that does not come closer, at
  least 100 evaluations whatever the iteration limit, and success when
  the formula is within the maximum change of the target; when it
  fails the cell is left at the last value tried. Held by
  `goal_seek_matches_excel` (`tests/excel_calc.rs`) over 1,200 runs of
  `Range.GoalSeek` (60 formulas, starts and targets under 20 pairs of
  limits, `tools/oracle/windows/make-goal-seek.ps1`): 1,080 agree,
  what Excel refuses included (solutions to 13 digits, the value a
  failed search leaves to nine), and for the eight searches
  named in the test zcel takes another path to an answer within the
  maximum change (or to none, as Excel). Left: the dialog and its
  status box (0.4-F); those eight paths.
- **S** ~~Direct precedents and dependents of a cell: the cells, ranges,
  names and other sheets' cells a formula reads, and the formulas that
  read a cell, level by level, as the arrows of 0.4-F draw them. Done
  when they agree with Excel's `Range.DirectPrecedents` and
  `DirectDependents` over the corpus.~~
  Done 2026-12-14 in the engine: `book/trace.rs` has
  `Book::direct_precedents`, `direct_dependents`, `precedent_levels`
  and `dependent_levels`, queries that change nothing: cells and
  ranges on any sheet, runs of sheets, names (what the definition
  reads), structured references (the cells covered now), spilled
  arrays (`A1#`, and a cell an array spills into answers for the
  array's formula), intersections, and only the written references of
  OFFSET, INDEX and INDIRECT, as Excel. Held by
  `precedents_and_dependents_match_excel` (`tests/excel_calc.rs`): for
  each of 102 cells of a workbook of three sheets, Excel's
  `DirectPrecedents`, `Precedents`, `DirectDependents` and
  `Dependents`, with the other sheets' cells read from the arrows
  (`ShowPrecedents`, `NavigateArrow`), by
  `tools/oracle/windows/make-precedents.ps1`. As Excel has it, a
  spill reference to another sheet counts as its first cell alone.
  Left: the arrows and Go To Special (0.4-F).
- **M** ~~Error-checking rules: the background rules of Excel's Options
  (formulas resulting in errors, numbers stored as text, inconsistent
  formulas and the rest), each switchable, run over the cells drawn, with `ignoredErrors` honoured.
  Done when the cells flagged in files Excel made (and the rule of each,
  read through `Range.Errors`) are the cells zcel flags.~~
  Done 2026-12-14 in the engine: `book/error_check.rs` has the ten
  rules as `ErrorCheck`, each a query on one cell
  (`Book::error_check_applies`, `error_checks_at`), the options that
  switch them (`ErrorCheckOptions`, Excel's defaults), the sheet's
  ignored ranges (`IgnoredError`, `Book::ignored_errors`,
  `set_ignored_errors`, `ignore_error`, which follow inserted and
  deleted lines) and `Book::error_check`, the rule that marks a cell
  once options and ignored ranges are honoured. Held by
  `error_checks_match_excel` (`tests/excel_calc.rs`): the rules
  `Range.Errors` reports for each of 201 cells of a workbook built
  for the purpose (`tools/oracle/windows/make-error-checks.ps1`), and
  by the unit tests. The rules are Excel's as observed, narrower than
  their names: see the head of `error_check.rs`. Left: the survey's
  check found that `ignoredErrors` is kept by `zcel_io` as XML it
  passes through and never reaches the book, so the reader must parse
  it into `set_ignored_errors` (and write it back) with
  `ErrorCheck::from_file_attribute`; the green corners, the smart tag
  and the options page are 0.4-F. "Data entered in a table is
  invalid" marks nothing (it concerns SharePoint lists). A calculated
  column cell holding another formula was not marked by Excel when
  the formula was written over COM, so it is not marked here; a typed
  value is. Which rule Excel names first when several apply to a cell
  is unchecked: zcel takes them in Excel's numbering.
- **M** ~~Step evaluation: a formula evaluated one part at a time, each
  step giving the text span to underline and the value it became, with
  Step In to a referenced cell's formula and Step Out, as Evaluate
  Formula shows them. Done when the steps for a set of formulas (nested
  IFs, lookups, arrays, names, errors) match those Excel's dialog shows.~~
  Done 2026-12-14: `Book::formula_steps` gives a `FormulaSteps`
  (`book/evaluate.rs`) with the text of the box, the span underlined,
  Evaluate, Step In (a cell, or a name's definition), Step Out and
  Restart, and which of them can be pressed. Every text and button
  state of Excel's dialog for 86 formulas (342 states, read over MSAA
  by `tools/oracle/windows/make-evaluate.ps1`) is reproduced, but for
  the steps inside LET. Left: the dialog itself; LET's steps
  (`LET(x,$A$1,5*2)`); which arguments of the less common functions
  take cells whole is a list written from the formulas tried, so a
  function outside it may show one step more or fewer than Excel; the
  underline is not readable from the dialog and is taken to be what
  the next step replaces; an empty cell among text (`"abc"&A5`) reads
  0 as in Excel but an operator stepped later then works with 0, not
  with nothing.
- **S** ~~AMORDEGRC and AMORLINC. Done when Excel's values over every
  basis, period and the coefficient bands match.~~ Done 2026-12-14: both
  functions (`formula/eval/atp.rs`), matching all 5,671 cases Excel
  computed (`function-cases/amor.txt`,
  `amordegrc_and_amorlinc_agree_with_excel`): every basis, each period
  of lives from two to ten years and past them, salvage values on each
  side of every boundary, first periods of no days to several years, and
  every error. Microsoft documents neither function's arithmetic, and
  the published reimplementations (LibreOffice's, which says it differs)
  do not match Excel, so the rules were found from Excel's results and
  are written out in `amortization`: the coefficient goes by the life
  rounded up to whole years (1.5 up to four, 2 for five and six, 2.5
  beyond) and a life of two years or less is `#NUM!`; only the first
  period's amount is rounded before it comes off the value; the last
  two periods of the life take half each of what is left; an asset
  bought on the last day of its first period depreciates a whole period
  at once and its schedule ends a period sooner; salvage stops the
  schedule at the first period that starts below it. The first period
  is YEARFRAC's on the 30/360 bases; on bases 1 and 3 Excel counts 29
  February as the 28th and divides by the length of the year of
  purchase or by 365. Basis 2 is `#NUM!`. For a period between 0 and 1
  Excel's AMORDEGRC returns whatever its previous call left in memory
  (the last result, or a denormal number); zcel gives the first
  period's amount, and those cases are not in the file. Found on the
  way and fixed: YEARFRAC on basis 0 was a day short from the end of a
  February to a 31st (30/360 where Excel has 31/360); 1,100 YEARFRAC
  cases now agree (`function-cases/yearfrac.txt`).
- **S** ~~BESSELI, BESSELJ, BESSELK and BESSELY. Done when they match
  Excel's values across orders 0 to 20 and arguments to 100, to the
  digits Excel gets right.~~ Done 2026-12-14: the four functions
  (`formula/eval/bessel.rs`), agreeing with Excel to nine digits of the
  result itself in all 7,748 cases Excel computed
  (`function-cases/bessel.txt`, `bessel_functions_agree_with_excel`):
  orders 0 to 20 at arguments from 1E-300 to 1E+300, orders up to ten
  million, negative arguments, and every error and form of argument;
  504 more cases at zeros of the functions agree to nine decimal
  places (`bessel-zeros.txt`). Excel's own values are right to about
  eight digits only (BESSELJ(0, 0) is 1.00000000283141), because it
  uses the polynomial approximations of Abramowitz and Stegun with
  recurrence over the order, so zcel uses the same method and
  constants rather than a more accurate one: matching all of Excel's
  digits, wrong ones included, is what keeps a workbook's comparisons
  and rounded results the same. Three of Excel's coefficients differ
  from the published ones and were found by fitting its results (one
  repeated in BESSELJ of order 1 for arguments of 8 and more, which
  leaves it right to about five digits there; one digit pair swapped
  in BESSELJ of order 0; one digit in BESSELY of order 0). The limits
  are Excel's too: an order below 0 or past 10,000,000 is `#NUM!`, the
  order is cut to a whole number, BESSELJ and BESSELY are `#NUM!` from
  an argument of about 134,217,728 (where Excel's SIN stops), BESSELI
  from 710, a result that overflows on the way is `#NUM!` and one that
  underflows is 0. Logical values are `#VALUE!`, a range of several
  cells is `#VALUE!`, an array constant gives an array.
- **S** ~~FACTDOUBLE, MULTINOMIAL, ISO.CEILING, ECMA.CEILING and ENCODEURL.
  Done when each matches Excel on its edge cases (negative numbers,
  non-integers, empty and Unicode text).~~ Done 2026-12-14: the five
  functions (`formula/eval/atp.rs`, `math.rs`, `text.rs`), in the catalog
  under Math & Trig and a new Web category, with their names in the
  sixteen formula languages. Excel computed 309 cases
  (`tools/oracle/windows/make-function-cases.ps1` over
  `function-cases/math-small.txt`), and
  `small_math_and_text_agree_with_excel` compares zcel with them. What
  Excel does that its documentation does not say: FACTDOUBLE and
  MULTINOMIAL refuse logical values and FACTDOUBLE a range of several
  cells, as the Analysis ToolPak's functions do; FACTDOUBLE takes -1 as
  0; MULTINOMIAL stops at a sum of 170; ECMA.CEILING is CEILING and
  ISO.CEILING is CEILING.PRECISE; ENCODEURL encodes `~` and gives
  `#VALUE!` past 32,766 characters. Excel's MULTINOMIAL is off in the
  last digits (1259.999999999999 for 2, 3 and 4); zcel gives the whole
  number. One case differs: ENCODEURL of a very small number, because
  zcel turns a number into text as a cell shows it (`1.5E-10`) where
  Excel writes `0.00000000015`, which is the same for `&` and every
  text function and is outside this item.
- **L** FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.SEASONALITY and
  FORECAST.ETS.STAT: additive triple exponential smoothing with Excel's
  seasonality detection, aggregation of repeated dates and completion of
  missing points. Microsoft does not document the fitting; the eight
  statistics FORECAST.ETS.STAT returns (alpha, beta, gamma, the errors)
  are the oracle to reach it by. Done when forecasts, intervals,
  seasonality and statistics for a corpus of series match Excel's to
  nine digits.
  Done 2026-12-23 but for two things, so the item stays open. The four
  functions are in `formula/eval/ets.rs`, whose comments say how Excel
  was found to work: a fixed list of 25 parameter pairs (39 triples with
  a season) judged on one-step errors and on a forecast of the points
  held back, the start of the level, trend and season, the trend given
  up when it wanders, the interval, the eight statistics, missing points,
  repeated dates and steps counted by the calendar. With a season given
  or none they agree with Excel to nine digits on
  `tools/oracle/windows/function-cases/forecast-ets.txt` (some 1,580
  formulas). Left, and `#N/A` until then because a forecast that differs
  from Excel's is worse than none; `forecast-ets-open.txt` holds Excel's
  answers and the test that zcel never gives another. A file's value for
  a formula that meets either is kept, shown and saved
  (`Book::keep_declined`, `book/kept.rs`; `zcel_io/tests/forecast_ets.rs`
  over a book Excel made):
  - **The season Excel finds**, where it is not clear. It works like
    the published AUTOPERIOD: the residual of the least-squares line,
    its ends faded over a tenth of the length by a cosine, gives a
    periodogram; frequencies above its mean are hints; a hint of period
    p is looked at in the autocorrelation (each lag scaled by n/(n-lag))
    from round(np/(n+p)-1) to round(np/(n-p)+1), and kept when two lines
    fitted there rise and fall against the trend of the lags around and
    the peak is above 0.45. Worked out later on 2026-12-23, only from
    what Excel answers: the lags around are the three before the window
    and the last of it with the two next to it, from lag 2 on; the lines
    may rise and fall over twice the window instead; hints are taken
    strongest first and only some five different periods are looked at; a
    hint of two or three is never kept this way. When none is kept, the
    strongest frequency counts if it is more than 2-3/n times the second,
    or if its period is six or more and it is above the mean of all by
    more than 2.5 standard deviations. Of 12,000 new series (sales by
    month and quarter, counts by day, working day and hour, noise, random
    walks and mixtures) this answers 58%, where the first rule answered
    20%; five answers (0.07%) were not Excel's, four of them in mixtures
    and very short series, and the margins were drawn in again after.
    `ets-seasons.txt` holds a sample. Not known: why a hint of two or
    three before one of four or more at times leaves no season; which of
    a season and its multiple is kept when both are hills; what is done
    with hints of four and five whose first window is too narrow for two
    lines. Quarterly data suffer most: a third answered. Tried and not
    better: the highest likeness among the hills, the longest or the
    shortest season, the strongest hint alone, three times the window.
  - **Timelines without a constant step.** Excel takes the commonest
    step, or the shortest when none is that of more than half, and puts
    dates on it; how was not worked out.
- **S** ~~Precision as displayed: with `fullPrecision="0"`, values are
  stored as their formats show them on entry and calculation, and the
  setting is offered. Done when a book Excel made with it computes as
  Excel's does.~~
  Done 2026-12-14 in the engine: `Book::set_precision_as_displayed`
  (`book/precision.rs`) rounds the numbers already typed to their
  cells' formats, handing back what they were for undo, and from then
  on typed numbers and formula results (spilled arrays and data table
  results included) are stored as `NumberFormat::as_displayed`
  (`format.rs`) gives them: decimals, percent, scaling commas,
  scientific digits and fractions round, General keeps fifteen
  digits, dates and text are left alone, and sections are taken by
  position whatever their conditions, which is what Excel does. Held
  by `precision_as_displayed_matches_excel` (`tests/excel_calc.rs`):
  51 formats by 16 numbers, each typed before the setting, typed
  after it and computed, equal to Excel's stored value to the last
  bit, and a chain of formulas reading rounded cells
  (`tools/oracle/windows/make-precision.ps1`). Left: `fullPrecision`
  read from and written to the file (`zcel_io`, which should call
  `set_precision_as_displayed` after loading the cells; a file Excel
  saved already holds rounded values); the option and its warning
  (interface). Not done: changing a cell's format while the setting is
  on does not round the number already in it until it is typed or
  calculated again; Excel rounds it at once, and a wider format does
  not bring its digits back.
- **M** ~~R1C1 reference style: formulas written and read in R1C1 form
  (`R[-1]C`, `R2C3`, `C[1]`), the option, and the column headers drawn as
  numbers. The engine part (the text) comes first. Done when every
  formula of the corpus written in R1C1 is what Excel's `FormulaR1C1`
  gives, and reads back to the same formula.~~
  Done 2026-12-14 for the engine part (the text):
  `formula::to_r1c1` and `from_r1c1` (`formula/r1c1.rs`) rewrite the
  references of formula text between the styles for a formula in a
  given cell (cells, ranges, whole rows and columns, sheet prefixes
  and runs of sheets, spills; names, structured references and text
  untouched; offsets past the edge go round the sheet), and
  `Book::reference_style`, `set_reference_style`, `input_r1c1`,
  `set_input_r1c1`, `input_in_style` and `set_input_in_style`
  (`book/r1c1.rs`) show and take a cell's formula in the workbook's
  style. Held by `r1c1_matches_excel` (`tests/excel_calc.rs`): 82
  formulas in four cells each written as Excel's `Formula2R1C1`
  writes them and read back to Excel's `Formula2`, and 15 typed forms
  (`tools/oracle/windows/make-r1c1.ps1`). Left: the option and the
  column headers as numbers (interface); `refMode` read from and
  written to the file (`zcel_io`, which should call
  `set_reference_style`); names shown in R1C1 in the Name Manager
  (`to_r1c1` of the definition for the active cell).
- **M** ~~Double-byte text: ASC, DBCS, JIS, PHONETIC, LENB, LEFTB, MIDB,
  RIGHTB, FINDB, SEARCHB and REPLACEB, with the byte rule following the
  default editing language as Excel's does. Done when Excel's results in
  English match, and the double-byte results are checked on an Excel
  with a Japanese editing language or recorded as unchecked.~~ Done
  2026-12-14 for Excel in English: ten functions
  (`formula/eval/dbcs.rs`), agreeing with 857 of the 859 cases Excel
  computed (`function-cases/double-byte.txt`,
  `double_byte_text_functions_agree_with_excel`). What Excel in English
  does: ASC and DBCS return their text unchanged, full-width and
  half-width alike; PHONETIC is `#N/A` for every reference; JIS is not
  a function (`#NAME?`), so zcel has none; LEFTB and RIGHTB count whole
  characters, and LENB, MIDB, REPLACEB, FINDB and SEARCHB count UTF-16
  code units, so a character outside the Basic Multilingual Plane is
  two in them (LENB of an emoji is 2 where LEN is 1) and MIDB can cut
  one in half, which shows as U+FFFD. FINDB finds empty text just past
  the end and SEARCHB does not; a position or count of 2,147,483,648
  or more is `#VALUE!` in MIDB and REPLACEB. The two cases that differ:
  Excel refuses to enter PHONETIC with a constant instead of a
  reference, and zcel enters it and shows `#N/A`. Left: the
  double-byte behaviour (two bytes for a full-width character, width
  conversion in ASC, DBCS and JIS, furigana from PHONETIC) is not
  built and not checked: it needs an Excel whose default language is
  Japanese, Chinese or Korean, which this machine's is not, and zcel
  has no such setting yet.
- **M** ~~BAHTTEXT, the ten Thai functions (THAIDIGIT, THAIYEAR,
  ROUNDBAHTUP and the others) and USDOLLAR. Done when they match the
  values Excel gives.~~ Done 2026-12-14 (`formula/eval/thai.rs`,
  `text.rs`), agreeing with all 835 cases Excel computed
  (`function-cases/thai.txt`,
  `baht_text_and_us_dollar_agree_with_excel`). BAHTTEXT: 503 cases,
  every number to 130, each power of ten and the numbers around it up
  to 1E+300, random amounts, and the halves of a satang; Excel reads
  the number from its 15 significant digits, rounds halves of a satang
  up, says "million" once for every six digits, and writes the last
  1 of any number that has something before it as "et", across the
  millions too. USDOLLAR is DOLLAR. The ten Thai functions
  (THAIDAYOFWEEK, THAIDIGIT, THAIMONTHOFYEAR, THAINUMSOUND,
  THAINUMSTRING, THAISTRINGLENGTH, THAIYEAR, ISTHAIDIGIT, ROUNDBAHTDOWN,
  ROUNDBAHTUP) take one argument and are `#VALUE!` in Excel 365 for
  every argument tried (an error in the argument comes through, and
  ranges and arrays give one `#VALUE!` each); zcel does the same, on
  the ground that a workbook should show what Excel shows. Whether an
  Excel set up for Thai computes them was not checked: this machine's
  is not. Found on the way and fixed in DOLLAR and FIXED: digits past
  the fifteenth are zeros, as Excel writes them, where zcel wrote the
  binary value's (`DOLLAR(1E+22)`); a result past 255 characters is
  `#VALUE!`; DOLLAR with its second argument left empty has no
  decimals; and a negative amount that rounds to zero keeps its
  parentheses.
- **M** ~~FILTERXML: an XPath 1.0 subset (paths, predicates, attributes,
  text) over XML text, spilling its results. Done when the queries of
  Microsoft's examples and a set of others match Excel's results.~~ Done
  2026-12-14, and not as a subset: all of XPath 1.0 (every axis, node
  test, operator and the 27 functions of the core library) over an XML
  reader of zcel's own (`formula/eval/xml.rs`, `xpath.rs`; no crate
  was added). Excel computed 1,256 cases
  (`function-cases/filterxml.txt`, `filterxml-more.txt`,
  `filterxml_agrees_with_excel`): queries of every kind over five
  documents, 87 documents well formed and not, and the reading of some
  130 node texts; zcel agrees on all but 30, which are all one thing (below). What was
  learned of Excel, which uses MSXML: a node gives its own text, not
  its descendants', each piece with its ends trimmed, and `#VALUE!`
  where that is empty or the node is text, a comment or an
  instruction; the text is then read as if typed into a cell (numbers,
  dates, percentages, TRUE), except formulas and errors, which stay
  text; a result that is not a node-set, an empty one, text that is
  not XML and a document type declaration are `#VALUE!`; a name test
  compares the name as written, so `/b` finds `<b xmlns="u">`; white
  space between markup is no node but counts in string values;
  `number('- 5')` is -5; `6div3` is an error. Left: the 30 cases are
  texts Excel reads as a number, date or time and zcel's reading of
  typed text (`CellValue::parse_input_in`, outside this lane) does
  not: fractions (`3 1/2`), times past 24 hours or with one part
  (`25:00:00`, `3:`, `12 PM`), negatives in parentheses, `%5`, `- 5`,
  `1,0000`, the euro sign, dates with month names or year first with
  slashes, `2/29/1900`, the `T` form, and Arabic-Indic digits. They
  are listed in the test, which fails when one starts to agree.
- **L** ~~Cell entry: what a user types read as Excel reads it, its type,
  value, the format it implies and what the formula bar then shows, with
  the differences VALUE and its relatives, arithmetic, NUMBERVALUE and a
  CSV field have; and a number turned into text as Excel writes it in
  each place. Done when a corpus typed into Excel agrees.~~ Done
  2026-12-14 (`zcel_core/src/entry.rs`, `entry/`): 10,398 entries typed
  into Excel 365 for Windows, English (United States), each looked at in
  nine ways (`entries_are_read_as_excel_reads_them`,
  `entry/oracle/*.txt`), numbers compared to the last bit. 93,190 of
  93,582 comparisons agree; the 392 others are listed with their reasons
  in `entry/oracle/known.txt`, and one that starts to agree fails the
  test. Numbers as text were fitted to 7,067 numbers in eighteen places
  each and all agree; a quarter is kept in the repository.
  What Excel does that its documentation does not say: a typed two-digit
  year turns at 2049 (Windows' setting) and one in VALUE, arithmetic and
  criteria at 2029; a space before a date or a time makes it text in a
  cell and in arithmetic, and not in VALUE; an ISO date with a `T` is
  text when typed, and a date in a node of FILTERXML; digits past the
  fifteenth are dropped, not rounded; `1E308` and above and anything
  below `1E-309` is text; a month is any start of its name of three
  letters or more. Decisions: the reader takes an `EntryLocale`
  (separators, date order, names, currency, the words for morning and
  afternoon), and only `EN_US` exists, since no other was checked. A
  cell keeps what was typed beside its value, so an undo restores its
  format, and `Book::edit_text` writes what the formula bar shows from
  the value. TEXTSPLIT gives text, as Excel's does, where zcel gave
  numbers. Formulas entered with `+`, `-` or `@` in front are read by
  `Book::set_input` alone and not by `apply_inputs`, which also takes
  data nobody typed. A CSV file gets all fifteen digits of a General
  number, not the eleven characters Excel writes there, so that a save
  loses none (`csv_keeps_the_fifteen_digits_of_a_plain_number`).
  Left: the window commits an entry through `apply_inputs`, so `+A1`
  there is still text until it asks `Book::signed_formula`; it draws
  General numbers in a narrow cell by its own rule and not
  `entry::general_fitting`; CSV import keeps `007` as text, and reads
  two-digit years by 2029, in `zcel_io`; Excel's correction of formulas
  that do not parse; digits of other scripts; text in arithmetic in a
  book that counts from 1904, whose dates are read as 1900 serials.

### 0.4-B. Stop the data loss the survey found

Exit: Excel's two probe workbooks (`docs/excel-gaps.md`, "How it was
found") come back from zcel's save with nothing dropped, and
`docs/limitations.md` has no "Data-loss risk" for a format zcel reads.

- **M** ~~Row and column groups kept: `outlineLevel` and `collapsed` on
  rows and columns, the sheet's outline levels and `outlinePr`, held in
  the book per row and column, moving with inserted, deleted, sorted and
  hidden lines as Excel moves them, and written back. Done when Excel's
  grouped sheets (rows, columns, nested, collapsed, summary rows above)
  round-trip, and after inserting and deleting lines inside and beside
  a group zcel writes the levels Excel writes.~~
  Done 2026-12-14: the levels, collapsed marks and summary sides are in
  the book per sheet and axis (`zcel_core/src/book/outline.rs`), read by
  `zcel_io`'s `cells.rs` and `layout.rs` and written by its `outline.rs`
  (the levels through the writer, the marks, the deepest levels and
  `outlinePr` patched in; `package::merge_sheet_pr` keeps the file's
  other outline settings). They move with inserted and deleted lines
  (`outline::shift_lines`, undone with the layout), and a sort over
  grouped rows moves each outermost group with its summary row, keyed by
  that row, as Excel's does (`outline::sort_units`). One step past
  keeping: `Book::group_lines`, `ungroup_lines`, `show_detail`,
  `hide_detail`, `show_outline_levels`, `clear_outline`, `hide_lines`
  (hiding by hand, which collapses a group whose last line it hides) and
  `set_outline_summary_before`, each returning an `OutlineUndo` for
  `undo_outline`, and `outline_groups` listing the brackets for an
  outline bar. `groups_survive_a_load_and_save` and
  `groups_change_as_excel_changes_them` in `zcel_io/tests/structure.rs`
  hold it: the second runs the 189 cases Excel ran over COM
  (`tools/oracle/windows/make-outline.ps1`: `Range.Group`, `Ungroup`,
  `ShowDetail`, `Outline.ShowLevels`, `ClearOutline`, insert, delete,
  hide, sort, the summary sides), saves, and compares each row's and
  column's level, hidden state and mark with Excel's sheet, Excel's
  refusals with zcel's, and undoes every step. Seven cases are listed
  there as differing in marks only (`OTHER_MARKS`, and
  `docs/limitations.md`). Excel opens zcel's saves without repair
  (`write_files_for_excel` there, run by `resave-check.ps1`). Decided:
  `Book::set_lines_hidden` stays the plain setter the loader, the filter
  and undo use, and the marks are kept up by `hide_lines`.
  The window's commands over them came with 0.4-D's outline bar.
- **M** ~~Each cell's named style kept: `xfId` and the style records
  (`cellStyleXfs`, `cellStyles`) carried with each cell format, through
  copying, filling and Format Cells (which keeps the style and overrides
  it, as Excel does). Done when cells in Good, Heading 1 and a custom
  style come back in their styles, and Excel's Styles list shows them so.~~
  Done 2026-12-14: `CellStyle::named_style` is the style's name
  (`StyleName`, interned so the style stays `Copy`; `None` is Normal),
  so copying, filling, sorting and Format Cells carry it like any other
  field, and a patch that does not name a style keeps it. The reader
  (`zcel_io/src/styles.rs`) takes `cellStyleXfs`, `cellStyles` and each
  format's `xfId`. `rust_xlsxwriter` cannot write an `xfId`, so the
  writer marks a styled format's font with a charset and family that
  number the style, and `styles::Marks::apply`, run on the finished
  package after the merge with the original file, takes the marks out,
  sets `xfId`, derives the `apply*` flags by comparing the cell's look
  with its style's, and points the cell at the style's own font, fill,
  border and number format records where they are the same: Excel lets
  a cell follow a later change of its style only then (checked in Excel
  over COM: turning Good's font red reddens the cell saved by zcel, and
  not the one whose font was changed over the style, as in Excel's own
  file). Held by `cells_come_back_in_their_named_styles`,
  `formatting_a_styled_cell_keeps_its_style_and_overrides_it`,
  `a_book_written_from_scratch_keeps_the_looks_of_styled_cells` and
  `a_gradient_in_a_named_style_is_written_with_both` in
  `zcel_io/tests/cell_formats.rs` and the unit tests of `styles.rs`;
  `open-check.ps1` opens the saves cleanly. Left: a styled cell written
  without the file its style is in (pasted into another book, or a save
  from scratch) keeps its look in Normal; nothing lists or applies
  styles until 0.4-J; Excel's reading of the styles was checked through
  `Range.Style` over COM, not in the gallery by eye. Decision, to
  reverse in `package.rs` if its owner agrees: the merge of named
  styles keeps a style's `numFmtId` as the original numbered it, which
  can then name another format of the new file; `styles.rs` repairs it
  afterwards by the format's code (`with_style_formats`), where the
  merge itself should map the id.
- **M** ~~Cell formats the model lacks: Center Across Selection and Fill
  alignment, right-to-left and left-to-right reading order, single and
  double accounting underlines, superscript and subscript cells, and
  gradient fills, in `CellStyle` and through the reader and writer.
  Until 0.4-J draws them they draw as now (centred, general, plain).
  Done when a book of each, made by Excel, round-trips byte for byte in
  `styles.xml`'s cell formats.~~ Done 2026-12-14, with the drawing:
  `HAlign::CenterAcross` and `Fill`, `ReadingOrder`,
  `Underline::SingleAccounting` and `DoubleAccounting`, `Script` and
  `CellStyle::gradient` (`GradientFill`, an interned `Gradient`: linear
  at a degree or from a rectangle, with its stops) in
  `zcel_core/src/style.rs`, read and written in `zcel_io/src/styles.rs`
  (the gradient through a mark, as the named style is, the writer
  having no gradient). The grid draws them as Excel does, measured from
  Excel's own pictures of cells at 175%: text centred over the cell and
  the empty Center Across cells after it, running out of both sides
  when longer (`across_end`, `spill_span` in `workbook.rs`); Fill
  alignment repeating text and numbers as many whole times as fit and
  cutting longer text at the cell (`styling::fill_repeats`, `spills`);
  accounting underlines 0.27 of the font below the baseline, across the
  cell under text and under the digits of a number
  (`styling::accounting_lines`, painted in `plain.rs`); a superscript or
  subscript cell as one run of rich text (`rich.rs`, `shown_rich`); and
  gradients, in merged cells too, as Excel places their colours
  (`Gradient::position`: a linear one runs across the cell's unit
  square, one from a rectangle from its inner rectangle to the edges;
  `styling::paint_gradient`). Held by
  `the_formats_the_model_lacked_survive_a_load_and_save` in
  `zcel_io/tests/cell_formats.rs`, `gradient_tests` in `style.rs`, and
  the tests of `styling.rs`, `rich.rs` and `workbook.rs` named for each
  look. Left: the test compares each value after a load, save and load,
  and Excel's reading of the save over COM, not `styles.xml` byte for
  byte (zcel numbers its records anew); Format Cells does not offer
  them yet (0.4-J; `docs/limitations.md` lists what the drawing leaves
  out: reading order, the taller row of an accounting underline,
  wrapped and merged cases, printing); runs of rich text still read an
  accounting underline as a plain one (`zcel_io/src/cells.rs`).
- **S** ~~Data tables kept: the `t="dataTable"` formula and its inputs
  (`r1`, `r2`, `dt2D`, `dtr`) on the block, and `calcMode="autoNoTable"`,
  written back; the block shows its cached values until 0.4-A computes
  it. Done when Excel's data-table sheet round-trips and Excel recomputes
  the table after opening zcel's save.~~
  Done 2026-12-14: each sheet holds its data tables (the results' range
  and the row and column input cells, with Excel's deleted marks;
  `zcel_core/src/book/data_tables.rs`), read in `zcel_io`'s `cells.rs`
  and written onto the first result by its `data_tables.rs`; the results
  are cells holding the file's values. `CalcSettings::tables_on_request`
  is `autoNoTable`. A table is kept whole as Excel keeps it: rows and
  columns are not inserted into one or partly deleted
  (`LinesError::DataTable`), its results are not sorted
  (`SortError::DataTable`), written over or cleared in part, a cut or a
  shift of cells takes it whole with the row above and the column to the
  left or is refused, and input cells are followed or marked deleted;
  writing over all the results ends the table. The grid enforces the
  cell rules where every step passes (`GridState::push_change`,
  `state/data_tables.rs`), each change one undo step, and shows
  `{=TABLE(A1,B1)}` in the formula bar. Held by
  `data_tables_change_as_excel_changes_them` there (102 cases Excel ran
  over COM, `tools/oracle/windows/make-data-table.ps1`; one listed as
  differing, where Excel saved a table a row short),
  `data_tables_survive_a_load_and_save` and
  `automatic_except_for_data_tables_survives_a_load_and_save` in
  `zcel_io/tests/structure.rs`, and the unit tests of both modules.
  Excel opens zcel's saves without repair, shows the TABLE formulas and
  recalculates the results when a value beside a table changes
  (`tools/oracle/windows/check-data-table.ps1`). Decided: a table or an
  input cell is not cut to another sheet (refused; what Excel does there
  was not probed). Left: computing the tables (0.4-A), the Data Table
  dialog, and the Calculation Options item for "automatic except for
  data tables" (the setting is kept and written, nothing sets it).
- **S** ~~Cell checkboxes kept: the `xfComplement` extension of a cell
  format and the feature property bag it points into. Done when Excel's
  checkbox cells come back as checkboxes.~~ Done 2026-12-14:
  `CellStyle::checkbox`, read from any `xfComplement` of a cell format
  (Excel writes no other kind) and written by `rust_xlsxwriter`'s
  checkbox format; saved into a file that had no checkbox,
  `styles::Marks::apply` adds the feature property bag part with its
  relationship and content type. Held by
  `cell_checkboxes_survive_a_load_and_save` and
  `checkboxes_are_written_into_a_new_book_and_a_file_that_had_none`;
  Excel reads the cells of the saves as checkboxes
  (`Range.CellControl.Type`) and opens them cleanly. Left: the cell
  shows TRUE or FALSE, not a box, and nothing inserts one (both done in
  0.4-G).
- **S** ~~An advanced filter's state kept: `_xlnm._FilterDatabase` and the
  sheet's `filterMode` when the filter is not zcel's AutoFilter. Done
  when Excel can Clear the filter in zcel's save of its filtered sheet.~~
  Done 2026-12-14: a sheet without an AutoFilter keeps the list Excel
  named `_xlnm._FilterDatabase` and whether the sheet is in filter mode
  (`zcel_core/src/book/advanced_filter.rs`, `Book::advanced_filter`),
  the list moving with inserted and deleted rows and columns; both are
  written back (`package::with_advanced_filters`), also for a list that
  was filtered and cleared. `Book::clear_advanced_filter` shows the rows
  as Excel's Clear does, with undo. Held by
  `an_advanced_filter_survives_a_load_and_save` in
  `zcel_io/tests/structure.rs` over a file Excel made
  (`tools/oracle/windows/make-advanced-filter.ps1`), whose `-Check` has
  Excel open zcel's saves and clear the filter (`ShowAllData`), which it
  does. Left: no command runs Clear on an advanced filter yet (0.4-C's
  Clear), and the criteria and extract ranges (`_xlnm.Criteria`,
  `_xlnm.Extract`) are carried as the file's text only: they stay when
  saving into the file they came from but do not follow inserted rows.
- **S** ~~`[DBNum1]` to `[DBNum4]` and other bracketed codes kept in
  number formats, drawn as now until 0.4-J; it is `format.rs`, so it
  goes to the number-format lane. Done when every number format of
  Excel's built-in locale lists survives a save as written.~~ Done
  2026-12-14: the codes were parsed and written all along; what dropped
  them was `Book::format_at`, which took any format whose first section
  is General for no format, so `[DBNum1][$-411]General` and
  `[$-412]General` were never handed to the writer. It now asks
  `NumberFormat::is_plain_general` (the code `General` and nothing
  else). `tools/oracle/windows/make-cell-formats.ps1` has Excel make
  `cell-formats.xlsx` (sheet Numbers), and
  `dbnum_and_locale_general_number_formats_survive` in
  `zcel_io/tests/cell_formats.rs` holds the codes through a load and
  save. Left: Excel 365 keeps `[DBNum1]` to `[DBNum3]` and drops
  `[DBNum4]` when it is set through `NumberFormat`, so the fixture has
  no `[DBNum4]`; the fixture holds five formats, not every format of the
  locale lists; the numerals are drawn as Western digits until 0.4-J.
- **L** ~~Password to open: workbooks encrypted with Agile encryption (an
  OLE compound file holding the encrypted package, AES with SHA-512)
  open after asking for the password, and Save with a password writes
  them, through RustCrypto's crates (MIT or Apache; the report names the
  dependency). Standard (Office 2007) encryption is read too. Done when
  books Excel encrypted open in zcel, zcel's open in Excel with the same
  password, and a wrong password is refused with Excel's message.~~ Done
  2026-12-24: `zcel_io/src/encryption.rs` opens and writes the files
  (`load_with_password`, `SaveOptions::password`), with the `aes`, `cbc`,
  `hmac`, `sha1` and `sha2` crates for the ciphers and hashes and `cfb`
  for the compound file. It checks the HMAC before it unpacks anything,
  tells a wrong password from a damaged file, and writes the algorithms
  and spin count Excel 365 does. The app asks for the password when it
  opens such a file, and File > Info > Encrypt with Password sets,
  changes or (left empty) removes it (`workbook/encryption.rs`);
  recovery copies are encrypted under the same password. The password is
  wiped from memory when the last window lets go of it. Tests: books
  Excel encrypted with ASCII, Japanese, one-character and 255-character
  passwords and one of many segments
  (`tools/oracle/windows/make-encrypted.ps1`) in
  `zcel_io/tests/encryption.rs`; the same script with `-Check` had Excel
  365 open zcel's files with those passwords and refuse a wrong one;
  `encryption/tests.rs` in both crates. Left: certificates, rights
  management, the password to modify; an `.xls` file with a password
  opens (see the `.xls` item) but none is written. Reviewed 2026-12-24:
  Excel opens a file whose HMAC is wrong or missing, so zcel opens it
  too, with a warning, and one under Excel's own password without
  asking; passwords and hashes are compared in constant time and key
  material is wiped; a recovery copy is never less protected than the
  file, and the PDF that printing goes through is deleted.
- Everything Excel stores in `.xlsb`, `.xls` and `.ods`, read:
  formatting, widths and heights, merges, notes, hyperlinks,
  conditional formats, validation, names and print settings first;
  charts and pictures after. Done for each when a corpus Excel saved in
  that format loads into the same book as its `.xlsx` twin. Three items:
- **L** ~~`.xlsb` (BIFF12 records mirror the xlsx parts).~~ Done
  2026-12-24: `zcel_io/src/binary/` turns the workbook into the `.xlsx`
  package that says the same, which the package readers then read and a
  save as `.xlsx` saves into, so charts, pictures, shapes, themes and
  macros come along. Tests: `zcel_io/tests/twins.rs` loads four workbooks
  Excel saved both ways (`tools/oracle/windows/make-other-formats.ps1`:
  looks, rules and page settings, formulas, a chart and a picture) and
  finds the books alike in every part zcel writes, as they were for 92
  more, Excel's own resaves of the corpus, but for what is left;
  `binary/` holds unit tests of the tokens and one of damaged files.
  Done 2026-12-27: PivotTables and their caches, by `binary/xlsb/pivots.rs`.
  Slicers and timelines since the same day (`binary/xlsb/slicers.rs`),
  scenarios and remembered sorts too (`binary/xlsb/sorts.rs`).
  Phonetic guides, custom views and what Consolidate remembers as well
  (`binary/xlsb/views.rs`, `sorts.rs`).
  Left: connections, drawing form controls
  (they are only in the VML, which a save keeps),
  checkboxes in cells, the accounts of protected
  ranges.
- **L** ~~`.xls` (BIFF8 in a compound file; shares the compound-file reader
  with the item above).~~ Done 2026-12-24 but for drawings and tables:
  `binary/xls.rs` turns the records into the same `.xlsx` package,
  through the readers of `.xlsb` where the two formats say a thing alike,
  with the newer records Excel puts beside the old ones (theme colours,
  colour scales, icon sets, filters by colour, notes on styles).
  `encryption/legacy.rs` opens files with a password (RC4, by the `rc4`
  and `md-5` crates) and those Excel encrypts itself because their
  structure is protected; `binary/summary.rs` reads the document
  properties. Tests: `zcel_io/tests/twins.rs` compares four workbooks
  with the `.xlsx` Excel saved after it opened the `.xls`, since the older
  format holds less than the book it was saved from; the corpus' 92
  resaves were alike too, but for what is left. Unit tests cover the
  ciphers, the properties and damaged files. Left: charts, pictures,
  shapes and controls, tables (their cells stay), PivotTables, macros,
  connections, custom views, a remembered sort and phonetic guides, which
  the message on opening names when the file has them. (Files older than
  Excel 97 are read too since 2026-12-24, see below.)
  Reviewed 2026-12-24 with files made to do harm, both formats: what a
  record repeats or points at is read once, formula text and array
  formulas come out of a fixed room, and data tables no larger than
  their sheet are worked out. `binary.rs` holds tests that change bytes
  and rearrange whole records of the fixtures.
- **S** ~~A chart part nested without end overflows the stack.~~ Done
  2026-12-24: `charts::Node::parse` and the drawings' `Element::parse`
  read no part nested past `package::MAX_NESTING` (128), so what walks or
  drops their trees is bounded too; `.ods` parts and metafile regions had
  such a limit already. The text of notes is read without recursion, an
  anchor's wrappers and the chains of parts a copy follows have limits of
  their own. Tests beside each, with parts deeper than the stack: the
  chart one overflowed it before.
- **S** ~~`zeroHeight` (rows hidden by default) is written for `.xlsb` and
  read by nothing.~~ Done 2026-12-24: hidden rows and columns are held as
  runs (`book/line_set.rs`), so that a million of them cost one;
  `cells.rs` and `layout.rs` read the attribute, and `outline::hide_rest`
  writes it when all rows from one in the upper half on are hidden. An
  `.ods` file of Excel's gives those rows no height, which counts as
  hidden. `tests/lines.rs`, with workbooks Excel made in every format.
- **S** ~~A format on a whole column or row is saved only as far as the
  sheet is used.~~ Done 2026-12-24: `Book::saved_looks`
  (`book/line_looks.rs`) works out what a file says of the columns, of the
  rows and of the cells that differ, as measured in Excel 365: a block to
  the end of the sheet is its columns' look and the rows above it have
  their own, and where a row and a column cross the cell has both. Read
  back, a cell without a style in such a line is a plain one. Number
  formats of columns and rows are kept in the book beside their styles.
  Tests: random layers in `line_looks.rs`, `tests/lines.rs`, and
  `tests/twins.rs` for `.xlsb` and `.xls`. Left: a block of more than
  500,000 cells that is neither whole lines nor reaches the end of the
  sheet is still saved as far as the sheet is used.
- **S** ~~Damaged `.xls` files from before Excel 97 still end zcel: calamine
  panics on some (`xls.rs:1868` and `:2102` of 0.39.0), and the release
  build aborts on any panic, so it cannot be caught. Reading them with
  `binary/xls.rs` too would end that and calamine's part in `.xls`: the
  records are nearly the same, with text of one byte a character in the
  file's code page, no shared strings, and narrower references.~~ Done
  2026-12-24: `binary/older.rs` rewrites the records of BIFF2 to BIFF5 as
  BIFF8's, which `binary/xls.rs` reads as it did, and no `.xls` file is
  given to calamine any more. With zcel's `.ods` reader, nothing zcel
  itself does goes through it: it is a dev-dependency, the outside reader
  the tests compare saved values with (`tests/support/compare.rs`). Excel 365 still
  writes Excel 5.0/95 workbooks (file format 39) and none older:
  `make-other-formats.ps1` makes seven, and `tests/twins.rs` compares each
  with the `.xlsx` Excel saved after it opened it. The tests in
  `binary.rs` that change bytes and rearrange records go over them too.
  Left: sheets of Excel 2 to 4 are read by the published layout and
  tested with files made by hand, as Excel's File Block refuses to open
  any; workbooks of Excel 4.0 (`.xlw`) are refused, as are files with a
  password from before Excel 97 (obscured by XOR); and the colours Excel
  keeps for newer versions beside an old file's styles are not read.
- **L** ~~`.ods`.~~ Done 2026-12-24: `binary/ods.rs` and `binary/ods/`
  turn an OpenDocument spreadsheet into the `.xlsx` package that says the
  same, as the readers of the two formats above do: values, formulas and
  names out of OpenFormula, array formulas, merges, widths, heights and
  hidden rows, columns and sheets, styles and number formats, conditional
  formats, validation, filters and database ranges, notes, links,
  protection, views, page settings, properties, pictures and charts.
  Tests: `twins.rs` finds four workbooks Excel saved as `.ods` alike to
  what Excel makes of them when it opens them again; `ods.rs` reads
  LibreOffice's files of the same four, files made for one thing each and
  files made to do harm. Decided: where a file is LibreOffice's and Excel
  does less with it than Excel could, zcel does more (names of several
  areas, titles to print, functions Excel knows by another name, frozen
  panes and the active sheet from `settings.xml`). Excel calls a file that
  goes past its grid damaged; zcel clips it and says so. What is only
  repeated is kept as runs and written out up to about three million cells
  (`MAX_REPEATED`), where Excel fills all 32 million of a test file in
  six seconds; past that zcel says that cells were left out. Left: links
  to other files (the values stay), form controls,
  PivotTables, tracked changes, what-if tables
  (`MULTIPLE.OPERATIONS`; the values stay), macros, passwords of
  protection, files with a password to open.
  Shapes and text boxes: done 2026-12-27, see "Saving as `.ods`" below.
- **M** ~~Files whose lists of parts are damaged, and what recovery leaves
  out.~~ Done 2026-12-27: `zcel_io/src/package/mend.rs` works out
  `[Content_Types].xml`, `_rels/.rels` and `xl/_rels/workbook.xml.rels`
  from the parts there are, their names, their content types and the
  workbook's ids, for loading (`Archive::mend`) and saving (`Damage::of`)
  alike. Loading names the part, the sheets told by their order, those
  whose part is gone and the parts no sheet is left for. Parts that do not
  unpack, or whose entry in the zip is overwritten, no longer fail the load
  or the save. A save into a file that is no workbook any more says that
  what zcel does not show goes with it. Measured in Excel 365: without
  either of the first two it refuses the file, without the third it repairs
  it to empty sheets; it opens what zcel saves of them without repair. It
  also opens files with a byte order mark or UTF-16 in the lists, and with
  backslashes or another case in targets and names, and so does zcel,
  which takes none of these for damaged. Recovery copies are
  `.xlsm`, so they keep macros, those of a template too; those of versions
  before (`.xlsx`) are still found. What a copy lacks is noted beside it
  (`.lacks`; for an encrypted workbook without naming parts) and said when
  it is recovered, and where the workbook's file is gone, the copy stands
  in for it, as it does where that file cannot be read or is cut short. A
  copy made without the file has the sheet numbers of the file
  (`package::numbered`), by which later copies and saves find each sheet's
  parts. Tests: `zcel_io/tests/damaged_packages.rs` (also ids twice,
  targets outside the package or in a circle, and a thousand sheets with ten
  thousand relationships, with a limit on the time), `damaged_parts.rs`,
  `workbook/recovery.rs`. Left: a file whose `xl/workbook.xml` cannot be
  read at all is refused, as is an `.xlsb` file with a damaged
  `workbook.bin.rels`; a workbook part of a name other than
  `xl/workbook.xml` loads without what is beside the cells, and a save
  writes the file from scratch; a file whose sheets are named in another
  case than their parts opens and cannot be saved; copying a chart
  or shape zcel does not make out of a file with a damaged list does not
  read the mended one.

- **M** ~~Find what a save drops without a word, by machine, and stop it.~~
  Done 2026-12-27. `tests/nothing_lost.rs` loads the fixtures, saves each
  into its package as it is, after inserting and deleting lines, after
  copying every sheet, and after inserting, sorting, copying and renaming
  undone, and compares every kind of element and
  attribute, and what the cells hold and look like. What goes must be
  explained in its list `KNOWN`; the gate takes a part of the files
  and steps, `NOTHING_LOST=all` all of them. It found, and these are fixed: fitted
  row heights saved as set by hand, widths and heights rounded
  (`line_sizes.rs`), the apostrophe before a text (`quotePrefix`), tables
  missing from a copied sheet, a PivotTable's rule without cells dropped
  on inserting lines, and no question when the workbook's file is gone
  (`Prepared::without_source`). Fixed beside it: filters by groups of dates
  (`dateGroupItem`, checked against Excel with `make-date-filters.ps1`),
  the sorts filters, tables and sheets remember, hidden filter buttons,
  empty texts, and the own file's name in consolidation PivotTables.
  A review the same day: the apostrophe is now the cell's own and never
  made up, filters and sorts by icons of Excel 2010 are written so that
  Excel opens them (`make-icon-filters.ps1`), `@` is shown where Excel
  shows it (330 formulas asked of Excel, in `formula/legacy.rs`) and
  formulas go back as they were (`tests/formulas_kept.rs`), default heights
  and widths are the file's, and `nothing_lost.rs` also saves after a sort
  and a rename. `open-check.ps1` no longer takes a busy Excel for a
  repaired file.
  Left: `styles.xml` is only compared through what zcel reads of it: a
  field button's mark (`pivotButton`) and that a built-in style was changed
  (`customBuiltin`) go.
  Left: PivotTables, slicers and timelines are not copied with a sheet.
  Excel writes blanks ticked beside dates in a way it then calls damaged;
  zcel writes Excel 2007's form, which it opens.

### 0.4-C. Everyday editing

Exit: every command of Home's Clipboard, Font, Alignment, Number,
Cells and Editing groups and of Formulas' Function Library and Defined
Names groups runs; none is shown disabled.

- **S** ~~AutoSum (Alt+=): Sum, Average, Count Numbers, Max and Min over
  the run Excel guesses (above, else left, stopping at a gap or a
  subtotal; each column of a selection, with totals placed below or
  right), and More Functions opening Insert Function. Done when
  Excel's formulas for a set of selections, made through
  `CommandBars.ExecuteMso("AutoSum")`, are zcel's.~~ Done 2026-12-14:
  `zcel_core::autosum::auto_sum` gives, for a selection, the formula to
  propose in the active cell (with the part Excel selects), the
  formulas to write at once, or the table whose totals row to turn on;
  `GridState::auto_sum` (`state/autosum.rs`) opens the entry with the
  range pointed at, writes the totals as one undo step, or adds the
  totals row; Alt+= and Home > AutoSum with its list run it
  (`workbook/autosum.rs`). The rules are Excel's as it showed them for
  151 small sheets (`tools/oracle/windows/autosum.ps1`, which reads the
  proposal from the cell editor over UI Automation, since COM is
  refused while a cell is edited; cases in `autosum-cases.txt`, results
  in `crates/zcel_core/tests/oracle/autosum.txt`): the numbers right
  above, else right on the left, else the nearest above, else the
  nearest on the left, passing blanks and text on the way but not a
  date, a boolean or an error; a run that ends at a subtotal, or for
  Sum the subtotals themselves when the nearest number is one (a
  formula that is one call of SUM or SUBTOTAL); a selection's totals
  in its empty last row, last column or both, else in the first empty
  row under it, heading rows and columns left out; empty cells in a
  line each given the first one's formula copied along; SUBTOTAL(9,)
  in a filtered list and the totals row under a table. Held by
  `autosum_gives_excels_formulas` (every case), seven tests in
  `state/autosum.rs` and `alt_equals_proposes_a_sum_and_enter_takes_it`.
  More Functions opens Insert Function, and Formulas has the button
  too. Left: beside a table Excel writes a structured reference
  (`=SUM(Table1[@[N]:[M]])`) where zcel writes `=SUM(B2:C2)`; whole
  rows and columns selected were not compared (Excel then reads a
  million cells; zcel stops at the last one in use).
- **M** ~~Format Painter: one paste of the copied formats (styles,
  conditional formats, merges, validation as Excel carries them), or
  many after a double-click until Esc, with Excel's cursor. Done when
  painting over a set of ranges gives the cells Excel's painter gives.~~
  Done 2026-12-14: Home > Format Painter and the mini toolbar's pick up
  the selection's formats (a marquee marks them, the button shows
  pressed), and the next cells selected with the mouse are painted on
  release; a double-click of the button keeps painting until Escape.
  What is painted was read from Excel over COM
  (`PasteSpecial(xlPasteFormats)`): one cell takes a block of the
  source's size, more cells take the formats repeated and cut off at
  their edge, merged cells and conditional formats come along (rule
  formulas rewritten), plain formats unmerge, values stay, whole
  columns bring widths and whole rows heights. Engine in
  `zcel_core/src/paint.rs` (`Book::paint_formats`,
  `Book::copy_conditional_rules`), state in
  `zcel/src/state/format_painter.rs`, window in
  `zcel/src/workbook/format_painter.rs`; their tests hold it, and
  `ribbon/facts.rs` the pressed button.
  Left: the cursor is the system's crosshair, not Excel's brush (GPUI
  offers no custom cursors); cells selected with the keyboard are not
  painted (Excel paints on Shift+arrows then Enter); whether Excel's
  painter carries data validation was not established (zcel carries
  none).
- **M** ~~Commands over what zcel has: the 35 or so controls F1 shows
  disabled whose feature zcel already models, each given an action
  (Top, Middle and Bottom Align, Orientation, indents, Accounting
  and Comma Style, the Bottom Border half, Double Underline, Clear
  Comments and Notes, Clear and Reapply filter, AutoFit, Default Width,
  Move or Copy, Lock Cell, Gridlines and Headings Print, Scale to
  Fit, the Margins, Orientation and Size lists, the Calculation Options
  items, Previous and Next Comment and Note, Show All Notes, one-step
  Bring Forward and Send Backward, Change Data Source's place). For the
  ribbon's owner. Done when each runs and its row in
  `docs/design-ribbon.md` reads "yes".~~
  Done 2026-12-25 (`04c/ribbon-rest`): one-step Bring Forward and Send
  Backward and Change Data Source had landed with their lanes. Every
  row of the table that did not read "yes" was then held against the
  model, and those it already has were bound: Filter Connections on both
  pivot tabs (`GridState::filter_connections`, `connect_filters`), Chart
  Styles as a gallery drawn on the chart (`workbook/chart_styles.rs`),
  Shape Effects (`workbook/picture_tools.rs`, the galleries of Picture
  Effects on a shape) and Text Fill (`ApplyShapeText`), and the menu
  items Circular References, Selection Pane and PivotChart &
  PivotTable. When Excel enables each was read with `GetEnabledMso`
  (Text Fill is off for a line, Filter Connections until a slicer or
  timeline of the same cache exists, Circular References without a
  cycle). Tests: `filter_connections_is_the_same_from_the_table_s_side`,
  `the_text_and_the_effects_of_a_shape_are_chosen`,
  `a_shape_is_given_effects_and_loses_them`,
  `circular_references_are_listed_and_gone_to`, and the one in
  `chart_styles.rs`. Left: rows that need a feature zcel has not (they
  read "missing" in the table); Margins > Last Custom Setting, the Scale
  box's arrows and Accounting's other currencies; when Excel offers
  PivotChart & PivotTable, for which no control name was found.
  Since 2026-12-25 the first change to a shape's effects writes the ones
  its style takes from the theme into the shape, as Excel does (read from
  files it saved, over four themes;
  `a_change_of_effects_keeps_the_others_of_the_theme`), and the previews of
  Chart Styles, which are laid out on the window's thread, draw at most 24
  series of 60 points
  (`the_previews_of_a_large_chart_are_of_a_part_of_it`). Left: the theme's
  effects are not drawn while the shape has no list of its own.
  Begun 2026-12-23 with Home's: Top, Middle and Bottom Align
  (`GridState::align_vertical`), Decrease and Increase Indent
  (`change_indent`), Double Underline (`toggle_double_underline`), Comma
  Style and Accounting Number Format (the formats of Excel's `Comma`
  and `Currency` styles), Clear Comments and Notes
  (`GridState::clear_notes`, every area) and Format > Lock Cell
  (`toggle_locked`); their rows in `docs/design-ribbon.md` read "yes".
  What each button does to a cell was read from Excel through
  `CommandBars.ExecuteMso` (an alignment pressed again stays; a step of
  indent puts General, Center, Fill, Justify and Center Across at the
  left and leaves Right and Distributed; no more than 250 steps; Double
  Underline over a single one, and the plain button over a double one)
  and is held by `the_alignment_and_indent_buttons_do_what_excels_do`
  and `clear_comments_and_notes_takes_them_off_every_cell_selected`.
  Left: every control not struck above; a selection whose cells differ
  takes the active cell's indent and one more or fewer for all, where
  Excel steps each cell from its own; Comma Style and Accounting give
  the number format and not the cell style Excel also gives (`Comma`,
  `Currency`); Accounting's list has the dollar alone; what Lock Cell
  does to a selection of locked and unlocked cells, and Clear Comments
  and Notes, were not asked of Excel (no `ExecuteMso` name was found for
  them).
  Reviewed 2026-12-25 with two sheets grouped in Excel 365: Clear
  Comments and Notes, Clear Hyperlinks, AutoSum over a selection and
  Ctrl+8 are done to both, and Reset All Page Breaks is greyed; zcel does
  the same. Done 2026-12-25, read from Excel the same way: a formula
  entered as an array is on both, each reading its own cells, and refused
  on both where one has part of another array; Delete Comment takes the
  thread, replies and all, and on the other sheet the thread or the note
  of that cell.
  Carried on 2026-12-23 (`04c/commands`) with all the rest that zcel's
  model holds, each read from Excel through `ExecuteMso` or COM first:
  Orientation (`GridState::toggle_rotation`: an angle chosen again goes
  back to level, one replaces another), the Borders button's own half
  (`set_bottom_border`: a thin line under the selection's last row),
  AutoFit Row Height and Column Width (`fit_selected_rows`,
  `fit_selected_cols`: Excel fits a column to the cells selected, not
  to the column, and leaves one whose selected cells are empty),
  Default Width (`set_default_col_chars`, the Standard Width dialog:
  columns with a width of their own keep it), Move or Copy Sheet
  (`workbook/commands.rs`, Excel's dialog less its "To book" list),
  Page Layout's Margins presets, Portrait and Landscape, paper sizes,
  Width, Height and Scale and the two Print boxes (page setup, so no
  undo step, as in Excel), Calculation Options' three modes, Previous
  and Next Comment, Previous and Next Note (`state/notes.rs`: row by
  row, then the next sheet, round to the first; Show/Hide Note and
  Show All Notes were made here too and gave way, at the merge of
  2026-12-23, to the notes lane's `ToggleNote` and `ShowAllNotes`,
  which this branch's menu now runs). Corrected from the note above: Top Align and Middle Align
  pressed again do go back to Bottom in Excel; the earlier reading was
  of a hidden Excel's ribbon state, which is stale until the selection
  changes. The three differences are closed but for the currencies:
  indent steps each cell from its own (`Book::style_pieces` cuts the
  selection where its cells differ; nothing happens when a cell is at
  0 or 250 already; one undo step), and Comma Style and Accounting
  apply the book's `Comma` and `Currency` cell styles
  (`apply_number_style`).
  Left, each wanting something zcel lacks or another lane's work:
  one-step Bring Forward and Send Backward (the model has to-front and
  to-back only; the drawings lane's), Change Data Source (the pivots
  lane's),
  Margins > Last Custom Setting, the Scale box's arrows, Accounting's
  other currencies (their format codes could not be read through
  `ExecuteMso`, which does not run gallery items), and the grid drawing
  turned text (Orientation sets and saves the angle; the cell is still
  drawn level). The margin presets' inches were not read from a running
  Excel: `PageSetup` reads zeros on a machine without a printer.
  The default column at 175% (120 device pixels in Excel, 112 in zcel)
  was traced: Excel does the arithmetic of decision 13 in the pixels of
  the screen, with the default font's digit as GDI gives it at that
  size, where zcel does it at 100% and multiplies. For Calibri 11 the
  digit is 7, 9, 11, 13 and 15 pixels at 100%, 125%, 150%, 175% and
  200% (`GetCharWidth32` at 96 to 192 dpi), which makes a default
  column of 64, 80, 96, 120 and 136 device pixels (eight digits, the
  padding `2 x ceil(digit / 4) + 1`, up to a multiple of eight), and
  `Worksheet.StandardWidth` 8.54 at 175% ((120 - 9) / 13). zcel's 64
  logical pixels are 64, 80, 96, 112 and 128: the same up to 150% and
  one step of eight short above it. Only the 175% figure was measured
  in Excel (the screen here); the others follow from the rule. It is
  not changed: every stored width, not the default alone, is counted
  in the screen's digit in Excel (13 pixels for a character at 175%
  where zcel has 12.25), so matching it means the grid's sizes are
  worked out per screen scale, which decision 12 of
  `docs/design.md` set aside.
- **M** ~~Fill Up, Left, Across Worksheets, Series and Justify, and
  custom lists: the Series dialog (rows or columns, linear, growth, dates
  by day, weekday, month or year, trend, step and stop value), Justify
  joining and splitting text over a column's width, and the custom lists
  edited and kept in the settings. Done when Excel's fills of the same
  sources, from `Range.DataSeries` and `FillUp` and the rest, match.~~
  Done 2026-12-14, but for Across Worksheets and Justify: Fill Up and
  Fill Left; the Series dialog (`workbook/series_dialog.rs`) over
  `zcel_core::series`, whose values are Excel's for the cases of
  `tools/oracle/windows/series-cases.txt`
  (`crates/zcel_core/tests/series_oracle.rs`); and the Custom Lists
  dialog (Options > Advanced > Edit Custom Lists,
  `workbook/custom_lists.rs`), its lists kept as `custom-lists` in
  `settings.txt` and followed by the fill handle and AutoFill in every
  window. Import takes typed text only, a list to each column or row, and
  asks which when the cells are several of both, as Excel does.
  Justify done 2026-12-23: Fill > Justify joins the text down the
  selection's first column and breaks it into lines no wider than all
  the selection's columns, one to a cell (`zcel_core::justify`,
  `state/justify.rs`, the action in `workbook/series_dialog.rs`, which
  measures the lines in the first text's font). Read from
  `Range.Justify` on 18 small sheets: cells joined by one space, an
  empty cell keeping paragraphs apart, a word too wide left whole, the
  cells left over emptied, lines below the selection written over what
  is there after Excel's question ("Text will extend below selected
  range."), and a number, a logical value or a formula refused in
  Excel's words. Held by the tests of those three files; run in a
  window through its key tips (Alt+H, F, I, J).
  Sheet groups and Across Worksheets done 2026-12-23 (`04c/commands`).
  Several tabs are selected by Ctrl+click (in and out of the group),
  Shift+click (the sheets up to the tab), Ctrl+Shift+Page Down and Page
  Up, and the tab menu's Select All Sheets; Ungroup Sheets, or showing
  a sheet outside the group, ends it. The group is the window's
  (`state/group.rs`, a field of `GridState` beside the selection), its
  tabs are drawn and read as selected, and the title says
  "Book  -  Group" as Excel 365's does (its caption reads
  `Book1  -  Group - Excel`; "[Group]" was older versions' wording).
  Read from Excel through `Worksheet.Select(False)` and `ExecuteMso`
  over two sheets of four: showing a sheet of the group keeps it
  unless every sheet is in it, when it ungroups; the sheets share the
  selection; Bold is laid over what each sheet has and goes by the
  active cell of the sheet shown; typing, Clear Contents, Paste, a row
  inserted or deleted, a column width and Hide reach both sheets and
  one Undo takes each back from both, the group staying; AutoFit fits
  each sheet to its own cells. zcel does these by running the command
  once for each sheet as one step (`GridState::over_group`, as
  `over_areas` does for areas): entries (Enter, Ctrl+Enter), Delete and
  the Clear commands, Paste of a copy, Fill Down, Right, Up and Left,
  cell formats (font, fill, alignment, borders, number formats, cell
  styles, indent, Clear Formats), row heights and column widths typed
  or dragged, AutoFit, Hide and Unhide, and rows or columns inserted
  or deleted. Fill > Across Worksheets (`fill_across_sheets`, Excel's
  dialog of All, Contents and Formats in `workbook/sheet_group.rs`,
  greyed without a group as Excel's is) copies the selection to the
  same cells of the other sheets; from `Sheets.FillAcrossSheets`: a
  formula goes as it reads, All and Formats put the source's formats
  in place of the cells' own, and column widths, notes and cells
  outside the selection stay. Held by the tests of `state/group.rs`
  and `workbook/sheet_group.rs`; looked at in a window (two tabs
  grouped from the keys, typed and made bold, the Fill menu open).
  The commands Excel greys in a group are off in zcel too (same day):
  `GetEnabledMso` was read for some 230 of Excel's control names with
  one sheet selected and with two, and the 53 of zcel's ribbon
  controls that go off are listed with Excel's names in
  `ribbon/group_off.rs` (Conditional Formatting, Format as Table, Sort
  & Filter, PivotTable, Table, Pictures, Shapes, the charts, the
  sparklines, Link, Comment, Text Box, WordArt, Print Area,
  Background, the tracing arrows, Error Checking, Evaluate Formula,
  Refresh All, the sorts and filters, Text to Columns, Remove
  Duplicates, Data Validation, Consolidate, What-If Analysis, Group,
  Ungroup, Subtotal, New, Previous and Next Comment, Protect Sheet,
  Custom Views; and Fill > Justify inside its menu). `Control::state_in`
  shows them disabled while sheets are grouped, and the actions they
  run, their menus' included, are refused with a notice whatever asks
  (shortcut, context menu, command search): the kinds of action are
  taken from the ribbon's own content, less any a control Excel leaves
  on also runs (`refused_in_group`, `Workbook::group_refusals`). Held
  by the tests of `group_off.rs` and by
  `the_commands_excel_greys_in_a_group_are_refused`, which dispatches
  every one. Hide, Delete and Tab Color take the whole group, as
  `SheetHide` and `SheetDelete` did in Excel (the group's sheets go,
  the next is shown alone, and a group of every sheet is refused).
  Hide is one undo step for the group; Excel's Undo brought the sheets
  back one at a time.
  Left for groups: Move or Copy and Rename act on the sheet shown;
  the grid's context menu still lists the refused commands as
  available (they answer with the notice); the notice's words are
  zcel's, Excel shows none; a few of Excel's names did not answer
  (the Notes menu, Allow Edit Ranges, Gridlines and
  Headings Print) and those controls are left on; chart types other
  than column, line and pie are off by likeness, not read; merged
  cells, the Series dialog, the fill handle, Paste Special's
  other choices beyond what Paste does, and the Wrap Text a line break
  turns on reach the sheet shown only; where Ungroup Sheets stands in
  Excel's tab menu, a cut pasted over a group, the fill handle and
  Undo of Across Worksheets were not read from Excel; what Excel does
  with Ctrl+Shift+Page Down past a sheet already grouped was not read
  either (zcel adds the next tab and shows it).
  For Justify: how much of the
  width Excel leaves free was narrowed to two to four pixels with runs
  of digits, and zcel leaves three; text is measured in one font (the
  first text's) and by zcel's own shaping, so a line near the limit can
  break a word earlier or later than Excel's; Excel's limit of 255
  characters a cell is not kept; rich text loses its runs.
- **M** ~~Insert Function and Function Arguments: the dialog listing
  functions by category with search, and the arguments dialog showing
  each argument's value and the result as it is typed; the Function
  Library's category menus and Recently Used; the formula bar's fx opens
  it. Built on `catalog.rs`. Done when every function can be entered
  through it and the arguments dialog shows Excel's values for a set of
  formulas.~~ Done 2026-12-14: the two dialogs
  (`workbook/function_dialogs.rs`), opened by fx, Shift+F3, the Function
  Library's menus and AutoSum's More Functions. Excel's were read over UI
  Automation: which call a cell opens on (the last outside any other, or
  the one the caret is in), what the function replaces (a constant) or is
  added to (`=1+2` gives `=1+2+PI()`), the boxes and the kind of value
  each takes, and the values beside them. The call is taken apart and put
  together in `zcel_core/src/formula/arguments.rs`, the values come from
  `Book::argument_value`, and `state/functions.rs` keeps the entry in
  step; cells pressed or dragged over go into the current box. Left: each
  argument's description is one sentence by its kind, not one of its own
  (Excel's text is Microsoft's); a function of several forms (INDEX)
  shows one form and does not ask which (Select Arguments); the boxes
  have no button that folds the dialog away; the menus list English names
  whatever the formula language.
- **S** ~~Apply Names. Done when formulas become what Excel's
  `Range.ApplyNames` makes of them.~~ Done 2026-12-25. The rewriting is
  `zcel_core/src/formula/apply_names.rs`: a reference to exactly a name's
  cells becomes the name, a cell in one name's row and another's column
  the two with a space, and the ends of a range each by itself
  (`SUM((North Jan):(South Feb))`); a reference that names a sheet is
  left, as Excel leaves it. 552 formulas read from Excel over COM
  (`tools/oracle/windows/apply-names.ps1`) hold it in
  `zcel_core/tests/apply_names_oracle.rs`, but for one: where the sheet
  and the workbook have the same name, Excel puts the workbook's in and
  the formula then reads the sheet's, and zcel applies the sheet's. The
  dialog (`workbook/apply_names.rs`) begins with the name defined last,
  the one Excel applies when it is given none; Excel's dialog itself was
  not looked at. Names are ticked in a list, where Excel lights the rows.
- **S** ~~Define Name, Create from Selection (top row, left column, bottom
  row, right column) and Use in Formula. Done when the names made from
  labels are those Excel's `Range.CreateNames` makes.~~
  Done 2026-12-23. The engine reads the labels
  (`zcel_core/src/book/create_names.rs`): `name_from_label` makes of a
  label the name Excel makes (`Total Sales` → `Total_Sales`, `2024
  Sales` → `_2024_Sales`, `Q1` → `Q1_`, `R1C1` → `_R1C1`, `C3PO` →
  `_C3PO`; numbers, times, logical values and errors make none, dates
  make one of what they show), `names_from_labels` gives each label its
  column or row between the labels and a corner label all of them, and
  `guess_label_sides` ticks the sides `CreateNames` picks when told
  none. Read from Excel over COM by
  `tools/oracle/windows/create-names.ps1` (199 labels and 65 blocks in
  `crates/zcel_core/tests/oracle/create-names.txt`) and held by
  `tests/create_names_oracle.rs`; four labels are left out there
  because the cell typed is not the same cell in the two programs
  (`TYPED_OTHERWISE`). In the window (`workbook/create_names.rs`,
  `workbook/names.rs`): Create Names from Selection (Ctrl+Shift+F3) with
  its four sides, one undo step for the names; Define Name opens New
  Name by itself with the label beside the active cell proposed; Use
  in Formula lists the names and puts the one picked into the entry,
  starting a formula when none is typed.
  Left: Excel asks before it replaces a name that is there ("Replace
  existing definition of …?"), zcel replaces it; Paste Names (F3);
  ~~Apply Names~~ (done 2026-12-25, above); names with `\` or `?`,
  which zcel's names cannot hold, are counted and left out; what the dialog ticks was read from
  `CreateNames` without its arguments, not from the dialog; the name
  New Name proposes (the label in the cell, to its left or above it)
  was not checked against Excel; the two buttons' icons are stand-ins
  for the composed ones `docs/design-ribbon.md` names.
  2026-12-23: which names read as references is Excel's now
  (`formula::looks_like_reference`, from 56 names given to `Names.Add`):
  a row or column past the sheet's last is a name (`R1048577`, `C0`,
  `R0C1`), and anything starting with a row or column the sheet has in
  R1C1's way is none (`R2X`, `C1R1`, `R1C0`). `RC2X` and the like, `R`
  or `C` without a number followed by more, were not asked.
- **L** ~~Several areas selected: Ctrl+click and Ctrl+drag, Shift+F8, and
  every command that reads a selection taking all its areas or refusing
  as Excel does ("This action won't work on multiple selections").
  Touches every command; done in steps: formatting, clearing, filling
  and deleting first, then charts, sparklines and pivot grouping. Done
  when each command is checked against Excel on a two-area selection.~~
  Done 2026-12-23, but for what is under Left. The other
  areas are kept beside the grid's anchor and extent
  (`zcel/src/state/areas.rs`): Ctrl+click and Ctrl+drag on cells and
  headers add one, over selected cells take them out (Excel 365's
  deselect), Shift+F8 is "Add or Remove Selection" until Escape, Enter
  and Tab go through the areas in the order selected, and each area is
  drawn shaded with a thin line round it and no fill handle. What each
  command makes of several areas was read from Excel over COM
  (`tools/oracle/windows/multi-areas.ps1`, 126 cases of 29 commands in
  `crates/zcel_core/tests/oracle/multi-areas.txt`, which
  `commands_over_several_areas_do_what_excels_do` runs in zcel):
  every area for Clear Contents, Insert and Delete Cells (refused when
  areas share cells), rows and columns (refused when lines are selected
  twice), Merge and Merge Across, Fill Series, Ctrl+Enter, hiding and
  Paste (each area a whole number of copies, or refused in Excel's
  words); the fills together for the areas that span the same columns,
  from the first row of the topmost, as `Range.FillDown` does; Copy for
  areas that close up into a block; a refusal for Cut, Sort, Filter,
  tables, Remove Duplicates, Text to Columns, Subtotal and Group.
  Formats, borders (each area outlined by itself, as `BorderAround`
  did), cell styles, number formats, Clear All and Clear Formats, row
  heights and column widths, validation and conditional formats (one
  rule over the areas), the print area, Define Name (a union, as
  `Names.Add` wrote it), the status bar (a cell in two areas counted
  twice, as `WorksheetFunction.Sum` counts it) and a PivotTable's labels
  picked for Group Selection take every area too; the Format Painter,
  Insert Link (disabled in Excel), sparklines, data tables and Insert
  PivotTable refuse. A command run for each area is one undo step made
  of the areas' steps (`Change::parts`), taken back whole when one area
  refuses. Go To Special now selects every area found. Held by the
  tests of `state/areas.rs` and `workbook/areas_tests.rs`.
  Continued 2026-12-23 (second pass), each read from Excel first
  (`ExecuteMso`, `Worksheet.Paste`, `Shapes.AddChart2` and a saved
  file): undo and redo select every area the step was made from (the
  areas are part of the history's `View`); a paste is repeated along a
  selection one row high or one column wide when the other way fits,
  and a copy of several areas is repeated as a copy of one block is
  (`GridState::tiles`, 18 cases in
  `a_paste_tiles_over_the_selection_as_excels_does`); AutoSum gives
  each area what it gives it alone, a single cell's formula written and
  not proposed (`auto_sum_areas`, five cases); Insert Chart charts the
  block the areas close up into (`Book::chart_from_areas`, nine cases in
  `several_areas_chart_as_the_block_they_close_up_into`); F8 is Extend
  Selection until F8 or Escape (`toggle_extending`); the areas of each
  sheet are written to `sheetView`'s `selection` (`sqref` with every
  area, `activeCellId`) and read from it
  (`xlsx_round_trips_a_selection_of_several_areas`,
  `Book::selection_areas`). The drawing was looked at in a running zcel
  beside Excel (a file saved by Excel with three areas, both windows
  captured with PrintWindow): the line round an area is now Excel's
  grey, the gridline under the selection's fill, where it was green.
  Left: areas that make no block, and series reading cells that are
  apart, are not charted (Excel writes a reference of several areas into
  the series); a block of as many rows as columns is charted by
  columns where Excel charts it by rows, for one area too (the charts'
  owner's rule in `chart_from_areas`, found here, not changed); notes
  take the active cell's area, unchecked against Excel; the refusals of ribbon commands
  were read from `Range` methods, whose words differ from the ribbon's
  ("This can't be done on a multiple range selection"), so each says the
  sentence the item names; Ctrl+click while a formula is typed does not
  add `,` and a reference; whether Excel ends Extend Selection at other
  moments than F8 and Escape was not checked; Excel's white line inside
  each area's edge and its active cell's line drawn a pixel inside
  (`docs/limitations.md`).
- **M** ~~Go To Special and the Find & Select items: comments and notes,
  constants and formulas by kind, blanks, current region and array,
  objects, row and column differences, precedents and dependents,
  last cell, visible cells only, conditional formats and validation.
  Needs several areas. Done when `Range.SpecialCells` gives the same
  cells for each kind over the corpus.~~ Done 2026-12-14, but for what
  is under Left: Go To's Special button, Find & Select > Go To Special
  and its Formulas, Notes, Conditional Formatting, Constants and Data
  Validation (`workbook/special_dialog.rs`). `Book::special_cells`
  (`zcel_core/src/book/special_cells.rs`) gives every area found; its
  test holds the cells `Range.SpecialCells`, `RowDifferences`,
  `ColumnDifferences`, `CurrentArray` and `CurrentRegion` gave on one
  sheet, for one cell and for a block selected. Every area found is
  selected since 2026-12-23. Left: Objects; Precedents and Dependents,
  which wait for the calculation lane's search; ~~Select Objects~~
  (done 2026-12-25, `workbook/select_objects.rs`: a press selects a
  drawing, a drag those it holds whole, Shift or Ctrl adds, Escape leaves
  it; that Excel wants them held whole is from its use, not measured).
- **M** ~~Paste Special's rest: Paste Link, Comments and Notes, All Except
  Borders, All Using Source Theme, Picture and Linked Picture, and Copy
  as Picture. Done when Excel's pastes of the same copies, by
  `PasteSpecial`, give the same cells.~~ Done 2026-12-14 but for the
  pictures: every choice of the dialog works, and Paste Link. A paste
  puts its formats on as the Format Painter does
  (`Book::copied_formats` and `Book::paint_copied` in
  `zcel_core/src/paint.rs`), so Paste now brings conditional formats and
  the formats of blank cells. `state/clipboard.rs` holds what
  `Range.PasteSpecial` gave for each kind, each operation on each kind of
  cell, and the formulas of Paste Link; `transpose_references` what
  Transpose made of fifteen references. Copy as Picture and Paste >
  Picture done 2026-12-25: `zcel_io/src/range_picture.rs` draws what
  `print::layout_range` lays out, and `workbook/copy_picture.rs` has the
  dialog; the size, the gridlines and what a fill covers are as in the
  metafiles `Range.CopyPicture` made. Linked Picture done 2026-12-27: a picture
  keeps the formula of the cells it shows (`DrawingKind::pictured_cells`),
  which follows them as a formula does; `state/linked_pictures.rs` draws
  it again when the cells look different, which is no step to undo;
  `package/linked_pictures.rs` reads and writes the `a14:cameraTool`
  picture and its legacy VML shape, the Camera's too. Excel made the
  fixture (`tools/oracle/windows/make-linked-pictures.ps1`) and, with
  `-Check`, read each formula and size back from files zcel wrote, once
  a sheet was copied with its notes too. Tests:
  `zcel_io/tests/linked_pictures.rs`, `state::linked_pictures`,
  `workbook::copy_picture`. Decided: what a file has shows until
  something in the workbook changes, so that opening one changes nothing.
  Left: changing the formula of a linked picture in the formula bar, and
  the Camera button; links to another window's workbook; a cut leaves its
  formats and conditional formats behind.
- **M** ~~Sorting left to right, by font colour, by cell icon, and in a
  custom list's order, from the Sort dialog's Options and Order. Done
  when Excel's sorts with those keys give the same rows or columns.~~
  Done 2026-12-23: `SortKey` takes a font colour, an icon or a custom
  list (`book/sort.rs`), `Book::sorted_columns` orders columns and
  `GridState::sort_left_to_right` moves them as copies in one undo step
  (`state/data.rs`); the dialog's Sort On, Order and Options offer them
  (`workbook/sort.rs`). 24 `Sort.Apply` cases of
  `tools/oracle/windows/sort-keys.ps1` are held by
  `state/sort_keys.rs`, the moved formulas and fills by a test beside
  it, the dialog by four window tests. Left: Excel's Custom Lists dialog
  from the Order box (the lists are in the box instead), colours a
  conditional format paints as sort keys, left to right in tables, on
  protected sheets and over merged cells, hidden columns checked against
  Excel, and writing the sort's keys to the file's `sortState`.
- **S** ~~Insert and Delete Cells' formats and overwriting moves: inserted
  cells take the format of the cells above or to the left, a drag asks
  before overwriting, and a cut pasted over cells makes the formulas
  reading them `#REF!`, as in Excel (`docs/limitations.md`). Done when
  Excel's results for the same edits match.~~ Done 2026-12-23: Insert
  Cells formats what it makes from the cell above or to the left, borders
  left out (`state/shift.rs` `format_inserted`; 12 `Range.Insert` cases of
  `tools/oracle/windows/insert-formats.ps1` held by
  `inserted_cells_take_the_format_excel_gives_them`, with undo). A cut
  pasted over cells rewrites formulas and defined names by
  `formula::move_references_onto` (`#REF!`, clipped ranges, ranges
  following their cut ends, across sheets; 28 `Range.Cut` cases of
  `tools/oracle/windows/cut-over.ps1` held by `state/cut_over.rs`), and
  names now follow a cut at all. A drag onto cells holding something asks
  Excel's question first (`workbook/clipboard.rs` `drop_selection`,
  `a_drop_on_cells_that_hold_something_asks_first`); its wording is from
  Excel's box, which COM cannot raise, so it was not checked against a
  running Excel. Left: a range cut into from two sides, references of
  several areas, references in charts to cells pasted over, moving a cut
  cell's conditional formats with it, the Insert Options button, and the question's
  "don't show again".
- **M** ~~Office Clipboard: the pane of the last 24 items copied in zcel,
  pasted from it, Paste All, Clear All. After F2's task panes. Done when
  copying several ranges and pasting each from the pane gives the cells
  each copy gave.~~ Done 2026-12-24: `workbook/office_clipboard.rs`, held
  by its tests (`each_copy_is_pasted_again_as_it_was`,
  `all_are_pasted_one_under_the_other_in_one_step`). The items are in
  memory only. What differs is in `docs/limitations.md`.

### 0.4-D. Data tools and what-if

Exit: every command of the Data tab's Sort & Filter, Data Tools,
Forecast and Outline groups and its What-If Analysis menu runs.

- **S** ~~Remove Duplicates, from Data and Table Design: the columns to
  compare, with headers, Excel's comparison (case ignored, values as
  shown), and its message of how many were removed and remain. Done
  when `Range.RemoveDuplicates` over a set of ranges leaves the rows
  zcel leaves.~~ Done 2026-12-14: `zcel_core/src/book/duplicates.rs`,
  held by 36 cases run in Excel (`tests/fixtures/remove-duplicates.txt`),
  with tables, filters, links, notes and formats as looked up in Excel
  by hand. Excel's comparison is not of the values as shown alone: two
  numbers are alike when both the value and the text shown are. The
  dialog is `workbook/duplicates.rs`.
- **M** ~~Text to Columns: delimited (with consecutive delimiters as one
  and a text qualifier) or fixed widths, a type per column (General,
  Text, Date in an order, Skip), and a destination; the same per-column
  types are offered by CSV import, closing its limitation. Done when
  `Range.TextToColumns` with each option gives the same cells.~~ Done
  2026-12-23: `zcel_core/src/book/text_to_columns.rs`, held by 57 cases
  run in Excel (`tests/fixtures/text-to-columns.txt`), the wizard in
  `workbook/text_to_columns.rs` with its Advanced settings
  (`TextNumbers`), and the destination pointed at on the grid (what a
  dialog of `workbook/data_tools.rs` does with a press on the grid). The
  types per column of CSV import are in the import prompt's preview,
  held by 5 files opened through `Workbooks.OpenText`
  (`tests/fixtures/delimited/open-text.txt`, made by
  `tools/oracle/windows/open-text.ps1`).
- **L** ~~Group and Outline: rows and columns grouped to eight levels,
  the outline bar beside the headers with level buttons and +/-, Group
  and Ungroup (Alt+Shift+Right and Left), Show and Hide Detail, Auto
  Outline, Clear Outline, and the settings (summary rows below,
  columns right, automatic styles). Needs the groups kept by 0.4-B.
  Done when the outlines Excel makes with `Group`, `AutoOutline` and
  `ShowLevels` are what zcel makes and draws, and collapsing hides the
  rows Excel hides.~~ Done 2026-12-14: the groups' operations are 0.4-B's
  (`zcel_core/src/book/outline.rs`), with what Hide Detail and Show
  Detail do over a selection and the marks the bar draws
  (`Book::outline_marks`) beside them, and Auto Outline in
  `book/auto_outline.rs`, held by 79 cases run through
  `Range.AutoOutline` (`tests/fixtures/outline-auto.txt`). The grid's
  commands are in `state/outline.rs`, each one undo step, the bar in
  `workbook/outline_bar.rs` (measured, `docs/design.md`, 3.18), the Group
  and Settings dialogs and their tests in `workbook/outline.rs`. Hide and
  Unhide keep the marks up where lines are grouped. Left: the outline's
  automatic styles (`docs/limitations.md`).
- **M** ~~Subtotal: at each change in a column, a function over chosen
  columns as SUBTOTAL rows, a grand total, the outline, replacing
  current subtotals, page breaks between groups, summary below or
  above; Remove All. Done when `Range.Subtotal` and `RemoveSubtotal`
  give the same cells, formulas and outline.~~ Done 2026-12-14:
  `zcel_core/src/book/subtotal.rs` plans the edits, held by 80 cases run
  in Excel (`tests/fixtures/subtotal.txt`, recorded by
  `tools/oracle/windows/data-tools.ps1`), and `book/batch.rs` makes them
  as one step, all or none. The dialog is `workbook/subtotal.rs`, its
  step in the grid `state/data_tools.rs`. ~~Left: a long list with many
  groups is slow, since each row goes in by itself.~~ Since 2026-12-27
  the outline and the hidden rows move in one pass over a batch of rows
  (`outline::shift_runs`), held by `runs_move_groups_as_the_edits_do_in_turn`
  against the rows moved one at a time; times are in
  `docs/limitations.md`.
- **M** ~~Advanced Filter, with Clear and Reapply: a criteria range (the
  database functions' rules, `formula/eval/criteria.rs`, computed
  criteria included), in place or copied to another range, unique
  records only, and the names Excel defines. Done when
  `Range.AdvancedFilter` hides or copies the same rows for a set of
  criteria.~~ Done 2026-12-23: `zcel_core/src/book/advanced_filter.rs`
  plans the edits, held by 91 cases run in Excel
  (`tests/fixtures/advanced-filter.txt`), and `book/batch.rs` makes them
  as one step. The dialog is `workbook/advanced_filter.rs`, with its
  ranges pointed at on the grid; Clear and Reapply (Ctrl+Alt+L) are in
  `state/advanced_filter.rs`, on when they are in Excel. The names
  `Criteria` and `Extract` are the sheet's names in zcel and
  `_xlnm.Criteria` and `_xlnm.Extract` in files
  (`zcel_io/tests/structure.rs`). The dialog's texts are from memory, not
  read from Excel. The database functions (DSUM and the others) read
  their criteria with the same code since 2026-12-23
  (`formula/eval/list_criteria.rs`), held by 638 formulas run in Excel
  (`function-cases/database.txt`): computed criteria are evaluated for
  each record, bare text that reads as a number is that number, an error
  picks out the cells with that error, and a field must be a heading as it
  is written. In a computed criterion a reference whose row moves with the
  record sees the list's records only, and is `#REF!` past them.
- **S** ~~Goal Seek's dialog and its status (Set cell, To value, By
  changing cell; the result to keep or undo). Done when it runs 0.4-A's
  search as one undo step.~~ Done 2026-12-14: `workbook/what_if.rs` over
  `state/what_if.rs`. The dialogs' texts are from memory, not read from
  Excel.
- **S** ~~Data Table's dialog: row and column input cells over a
  selection, writing the block's `TABLE`, and edits inside a table
  refused with Excel's message. Done when Excel opens zcel's table and
  computes the same values.~~ Done 2026-12-23: the dialog
  (2026-12-14, `workbook/what_if.rs` over `state/what_if.rs`) makes
  tables, and made again over the same cells changes their input cells;
  edits inside one are refused in `state/data_tables.rs`. Excel opens
  tables of one row, one column and both as its own, with the same
  values, also after a full calculation.
- **L** ~~Flash Fill (Ctrl+E, and automatically as a column is typed): a
  program inferred from the examples above (substrings by position or
  delimiter, case, concatenation, numbers and dates by their text),
  filling the column and offering to undo. The engine lives in
  `zcel_core` and can be built now. Done when a corpus of a hundred
  example columns filled by Excel's `Range.FlashFill` is filled the
  same, and where zcel cannot it fills nothing rather than guessing.~~
  Done 2026-12-23 but for filling as a column is typed: the engine is
  `zcel_core/src/flash_fill.rs`, the command `state/flash_fill.rs`. Of 327
  columns filled by `Range.FlashFill` (`flash_fill/excel.txt`, made by
  `tools/oracle/windows/flash-fill.ps1`) 294 come out the same and 24 are
  left alone. Nine are filled as the example meant where Excel's own fill
  goes wrong; the tests name them. 69 of the columns were written after
  the engine's costs were settled: 65 the same, two left, two of the nine.
  Since 2026-12-25 a search gives up after a count of work (`Work`), not
  after three seconds, so that a slow computer fills what a fast one does.
- **M** ~~Scenario Manager: scenarios read and written (`scenarios` is
  kept now), Add, Edit, Delete, Show, Merge from another sheet, the
  Summary and PivotTable reports, and the protection flag honoured.
  Done when Excel's scenarios round-trip, showing one sets Excel's
  values, and the summary sheet has Excel's cells.~~ Done 2026-12-23
  but for the PivotTable report: `zcel_core/src/book/scenarios.rs`
  keeps them with the sheet and plans showing one; the shown cells and
  the summary sheet (values, number formats, fills and lines) are held
  to Excel's in `tests/fixtures/scenarios.txt`
  (`tools/oracle/windows/make-scenarios.ps1`). `zcel_io/src/scenarios.rs`
  reads and writes them, the dialogs are `workbook/scenarios.rs`, and
  Protect Sheet's "Edit scenarios" is live. The dialogs' texts
  are from memory, not read from Excel. Left: the Scenario
  PivotTable report (its choice is greyed), which needs a pivot cache of
  the type `scenario`; merging from another open workbook; and following
  a changing cell that is cut or shifted by Insert Cells, as Excel does.
- **M** ~~Consolidate: Sum and the other ten functions over references
  by position or by top-row and left-column labels, Create Links to
  Source Data (formulas in an outline), the references kept in
  `dataConsolidate`. Needs Group and Outline for the links. Done when
  `Range.Consolidate` with each option gives the same cells.~~ Done
  2026-12-23: `zcel_core/src/book/consolidate.rs` plans the edits, held
  by 125 cases run in Excel (`tests/fixtures/consolidate.txt`), and
  `book/batch.rs` makes them as one step. The dialog is
  `workbook/consolidate.rs` over `state/consolidate.rs`, its ranges
  pointed at on the grid. The choices are kept per sheet and written as
  `dataConsolidate` (`zcel_io/src/consolidate.rs`,
  `zcel_io/tests/structure.rs`). The dialog's texts are from memory, not
  read from Excel. The rows and column put in for links take the look of
  those before them, and an error is a label of its own each time it is
  met. Left: sources in other workbooks (Browse is disabled).
- **M** ~~Forecast Sheet: the dialog (end, confidence interval,
  seasonality, timeline and value ranges, missing points, aggregation)
  making a sheet with Excel's table of FORECAST.ETS formulas and a line
  chart with bounds. Needs FORECAST.ETS. Done when the sheet zcel makes
  for a series has Excel's formulas.~~ Done 2026-12-23:
  `Book::add_forecast_sheet` makes the sheet, and its cells, formats and
  tables are those of 20 sheets `Workbook.CreateForecastSheet` made
  (`book/forecast_sheet/excel.txt`); the values are Excel's where the
  season is known, and Excel opens a sheet zcel made and works out the
  same values. Left: error bars on the column chart, which the chart
  writer cannot add yet, and the dialog's preview. Since 2026-12-25 the
  sheet is made off the window's thread (`ForecastJob`, shown by
  `workbook/working.rs`), and the forecasts of one series find its fit by
  where the series is instead of each reading it again.

### 0.4-E. Views and windows

Exit: the View tab's Workbook Views, Show, Zoom and Window groups run
in full, and a sheet's view (normal, page layout, page break preview,
right to left, zeros and headings) shows as the file has it.

- **L** ~~Page Break Preview: the sheet drawn as its pages with page
  numbers behind and the rest greyed, automatic breaks dashed and
  manual ones solid, breaks and the print area's edges dragged, zoom
  of its own, the view read and written. Built on
  `zcel_core/src/print/paginate.rs` and `workbook/breaks.rs`. Done when
  the pages and breaks shown for the corpus are Excel's
  (`HPageBreaks`, `VPageBreaks`), and dragging a break writes Excel's.~~
  Done 2026-12-24: `zcel_core/src/print/preview.rs` has what the view
  shows (the print areas, each page's cells and number, each break and
  whether someone put it in) and what a drag does to the page setup;
  `state/break_preview.rs` has where the lines and numbers lie on
  screen, with frozen panes, and `workbook/break_preview.rs` draws and
  drags them. The colours, the lines and the size of the numbers were
  measured in Excel 365 at 175%. A sheet's view (`Book::view_mode`) is
  the window's, with the zoom each view keeps (60% the first time in
  the preview), and is read from and written to `sheetView` as Excel
  writes it (`crates/zcel_io/tests/views.rs`, over a book Excel made
  with `tools/oracle/windows/make-page-views.ps1`; Excel 365 opened
  the two books `write_page_views_for_excel` writes without repair and
  showed the views and zooms zcel had set). Sheets grouped change view
  and zoom together, as in Excel. A drag does what Excel
  365 did when its breaks were moved through `HPageBreak.Location` and
  `DragOff`: a break let go further back is a manual break there; let
  go further on than the paper holds, the scale comes down to the
  largest whole percent at which the page fits, and the breaks before
  it stay as manual ones; dragged past the end, the rest is one page; a
  manual break dragged off the start is removed. Decided: the view is
  on the View tab, the status bar and the View menu, and the cell menu
  has Excel's five page commands while in it; changing the view marks
  the workbook changed, as the other settings of a view do here. Left:
  the automatic breaks are those of zcel's pagination, which are
  Excel's where the printer's column widths are the screen's (on the
  machine measured Excel fitted nine default columns to a Letter page
  and zcel fits ten); what dragging a side of the print area and
  dragging in a sheet fitted to pages do was not watched in Excel (zcel
  sets the print area, and turns a fit into the percentage it came to
  before moving the break); the view a custom view keeps
  (`customSheetView view`); a line dragged to the edge of the cells
  scrolls the sheet a line at each move of the pointer, as dragging a
  selection does here, and not on while the pointer rests there; with
  frozen panes a page's number stands in the middle of what is not
  scrolled under them, which was not compared with Excel.
  Reviewed 2026-12-25: the view keeps the bands of rows and columns and
  makes only the pages on screen (`page_bands`,
  `BreakPreview::pages_among`), where a sheet used to its last cell had
  38 million. A sheet has at most 1,024 manual breaks each way, the most
  Excel 365 opens. Done 2026-12-25: a break marked `pt="1"` keeps its mark
  (`PageSetup::pivot_row_breaks`). Excel 365 treats a manual one as any
  other: Remove Page Break and Reset All take it, rows inserted move it,
  refreshing the PivotTable or turning off its breaks between items does
  not touch it, and it is written back with the mark. The breaks Excel's
  own PivotTables make are automatic and are not written to the file.
  Done 2026-12-25: printing and PDF export work from the bands too
  (`print::Pages`, which makes a page when it is asked for), one page at a
  time, with a dialog that says how far it is and has Cancel once it takes
  longer than 0.3 seconds, and no more than `zcel_io::MAX_PAGES` (100,000)
  pages. Which pages there are was counted from PDF files Excel 365 made
  of some 60 sheets: without a print area, those up to the last, in the
  order they print, that holds a cell, a fill, a border, a merged cell, a
  drawing or a printed title with something in it; blank pages before it
  print. Number formats, notes, conditional fills, filled rows and hidden
  cells do not count, whole filled columns do unless they reach the edge.
  Done 2026-12-25: a print area or titles made of a formula are an
  ordinary name of the sheet (`Print_Area`, `Print_Titles`), worked out
  when the sheet is to be printed (`Book::print_setup`); plain ranges stay
  in the `PageSetup`. `Book::change_print_setup` does with the names what
  Excel 365 was seen to do through `PageSetup`: new page breaks leave the
  formulas, a new area or titles replace their own, and any other setting
  puts the ranges the formulas give then in their place, or no name where
  they give none. The Name Manager lists plain ones as well, and what it
  does with either goes through `Book::redefine` and `Book::undefine`. A formula that gives cells of another sheet, a value, an
  error or no cells is no print area, and the whole sheet prints.
- **L** ~~Page Layout view: each page with its margins, rulers, and
  header and footer typed in place (with the Header & Footer tab's
  codes), "Click to add data" pages, editing cells within pages. Done
  when the pages of the corpus lay out as Excel's print preview does and
  a header typed in place is written as Excel writes it.~~
  Done 2026-12-24. The normal view's layout is not forked:
  `state/page_layout.rs` lays the pages of each axis out
  (`PageAxis`, from the same paper, margins, scale and breaks as
  `zcel_core`'s pagination) and gives `GridState::row_span`,
  `col_span`, `row_offset` and `col_offset` the space the pages put
  between lines, so that drawing, hit-testing, selection, scrolling,
  drags, drawings and the accessibility frames, which all go through
  those four, are in page coordinates with no change of their own. It
  is tested without a window. `workbook/page_layout.rs` draws the
  paper under the cells and the headers and footers over them, and has
  the box one is typed in; `workbook/rulers.rs` has the rulers and the
  margins dragged on them; `ribbon/content/header_footer.rs` is the
  Header & Footer tab, its controls, kinds and KeyTips read from
  Excel's window with UI Automation. Measured in Excel 365 at 175%:
  the paper is the size the print scale makes it while the cells stay
  at the zoom (a sheet printed at 50% has paper twice as large), the
  desk is `#F0F0F0` and the paper's line `#C6C6C6`, six pixels lie
  between two sheets and twelve before the first, the view scrolls by
  whole rows and columns, the print area is not marked, the rulers'
  sizes, colours and ticks (`workbook/rulers.rs`), and that the ruler
  is the page's of the active cell, numbered from its margins. A
  header typed in place is written with Excel's codes
  (`zcel_core::print::section_from_edit`: `&[Page]` is `&P`), which
  `crates/zcel_io/tests/views.rs` reads back; Excel 365 opened the
  book `write_page_views_for_excel` writes in the view with headers
  typed that way, without repair, and showed the view, its zoom, the
  three headers, the options and the margin zcel had set.
  Decided: the white space hidden and the rulers shown are the
  window's, not saved; the unit of the rulers follows the system's
  region; a margin dragged, like a header typed, is no step to undo,
  as Page Setup's changes are not; the ready-made headers leave out
  the ones that name the user; the Header & Footer tab is selected
  when a header is clicked into and goes when the typing ends; Insert
  > Header & Footer goes to the view and opens the header of the active
  cell's page, as Excel's does, where it used to open Page Setup; a
  page has a number, a header and a footer when something on it prints
  (`Book::print_extent`), and says "Click to add data" otherwise. Left:
  ~~Picture and Format Picture~~ (done 2026-12-25); print titles repeated on later pages;
  drawings and merged cells split where they cross two pages (they
  are drawn across the gap); formatting header text with the Home
  tab; the header and footer margins dragged (whether Excel's ruler
  takes them was not found out without a pointer); the ready-made
  headers read from Excel's own list; the pages are zcel's pagination's,
  with the difference from Excel's printer metrics noted under Page
  Break Preview. `docs/limitations.md` has these under "Page Layout
  view". Since, 2026-12-24: `showWhiteSpace` and `showRuler` are each
  sheet's, read and written (`Book::show_ruler`,
  `Book::show_white_space`; Excel 365 opened the book
  `write_page_views_for_excel` writes without them and reported no
  ruler and no white space), which replaces the decision that they are
  the window's; a merged cell is drawn over its cells in the view,
  where it stood a margin up and to the left of them; and a test has
  the header stay open when another ribbon tab is clicked.
  Reviewed 2026-12-25: a line wider than its page has paper as long as
  it takes; page 1 of an empty sheet has a header and footer; headers are
  held to 255 characters, the most Excel 365 opens; a PivotTable's page
  breaks count. Done 2026-12-25: a margin on the ruler is set by a screen
  reader too (`GridState::set_margin`), as a number in the ruler's unit or
  with `in` or `cm` after it, within what a drag can make of it.
- **S** ~~Zeros, headings, formula bar and ruler: `showZeros` and
  `showRowColHeaders` honoured and toggled per sheet, the Formula Bar
  and Ruler options. Done when Excel's sheets with each setting show as
  in Excel.~~ Done 2026-12-23: `Book::hides_zero` decides what a cell,
  a printed page and a CSV leave out (a format's own section for zeros
  still shows them; the cases and answers are Excel's, in
  `state/view.rs`), `workbook/views.rs` has the two commands and
  `formula-bar` is kept in the settings. Ruler is ticked and greyed, as
  in Excel's normal view, until there is a Page Layout view. The sheet's
  zoom is read from and written to the file as well, each sheet with its
  own. `crates/zcel_io/tests/views.rs` reads and keeps the settings of a
  book Excel made (`tools/oracle/windows/make-views.ps1`).
- **S** ~~The Zoom dialog, Zoom to Selection, and zoom down to 10%. Done
  when zoom to selection picks Excel's percentage for a set of ranges.~~
  Done 2026-12-23: `workbook/zoom_dialog.rs` and `state/zoom.rs`, whose
  test has Excel's percentage for thirteen ranges in two window sizes
  (within a fortieth: Excel's lines at a zoom are those of a font in
  whole pixels). The percentage in the status bar opens the dialog, as
  Excel's does, and Alt+V, Z too.
- **L** ~~Right-to-left sheets: column A at the right, headers, scroll
  bars, selection, the arrow keys and Tab mirrored, drawing and print
  too, Sheet Right-to-Left in Page Layout. Done when Excel's
  right-to-left sheets show mirrored with cells where Excel puts them,
  and print as Excel prints them.~~ Done 2026-12-24 on screen; print
  is left. The layout is not forked: `GridState` keeps its offsets
  counted the way the sheet runs, and `state/direction.rs` is the one
  place that turns them into places in the window and back
  (`mirrored`, `view_x`, `sheet_x`, `col_left`, `cols_left`,
  `pane_left`), tested without a window; what draws, hit-tests, drags
  and frames cells for a screen reader goes through it. In the window
  the grid is moved so that its cell area starts where it always does
  (`Workbook::direction_shift`), with the vertical scroll bar before
  it and the headers after. `Book::right_to_left` is each sheet's
  flag, read and written as `rightToLeft` of the sheet view (and read
  from `.xlsb`); `crates/zcel_io/tests/views.rs` reads and keeps the
  book Excel made (`tools/oracle/windows/make-direction.ps1`), and
  Excel 365 opened what `write_directions_for_excel` writes without
  repair and reported each sheet's direction
  (`dump-direction.ps1`). Measured in Excel 365 on a sheet of its own
  with `DisplayRightToLeft` (no setting of Excel's was changed):
  where the cells, headers, bars, outline, frozen and split panes
  lie; that a note's mark is at the cell's top left and an error's at
  its top right, a filter's button inside the cell at its left and a
  list's just past it, the fill handle at the bottom left; that a
  cell's left border is drawn at its right and diagonals are not
  turned; that a shape keeps its distance from the first column and is
  not flipped, a sparkline is not mirrored and a data bar without a
  direction of its own is; that Latin text stands at the left and
  Hebrew at the right under General, on sheets of either direction;
  the keys (Right from D5 goes to C5, Left to E5, Tab to E5, Home to
  A5, End then Right to the entry in C7); that Page Break Preview and
  Page Layout view are mirrored, with the ruler numbered from the
  right, the margins unturned (the right margin is the one before
  column A) and a header's left section still at the left; and that a
  sheet added beside a right-to-left one runs from left to right, as
  Excel's default direction says. Decided: the command is always
  shown, with a KeyTip of zcel's (S R); a new sheet runs from left to
  right, and there is no option for it; the arrows keep their meaning
  in a cell edited in place. Left: print and Print Preview (not
  measured in Excel either); the sheet tabs and the horizontal scroll
  bar swapped in the tab bar; the direction in `.xls`; icon sets, the
  indent and the entry box as `docs/limitations.md` has under
  "Right-to-left sheets".
  Reviewed 2026-12-25 by reading, without finding a fault to fix.
- **M** ~~Custom Views: Add, Show and Delete with print settings and
  hidden rows, columns and filters, read from and written to
  `customSheetViews` and its names, and refused in a book with a table
  as Excel refuses. Done when Excel's views round-trip and showing each
  sets what Excel sets.~~ Done 2026-12-23: `book/custom_views.rs` keeps
  each sheet's part of a view with the sheet, so that it moves with its
  rows and columns; `zcel_io/src/custom_views.rs` reads and writes them,
  and `workbook/custom_views.rs` has the dialogs. The tests show Excel's
  six views in the order Excel was told to and compare each with what
  Excel had then (`tools/oracle/windows/make-views.ps1`). Showing,
  adding and deleting are each a step to undo. Of a protected sheet the
  hidden rows, columns and filter stay, and of a protected workbook the
  sheets it shows, and zcel says so; that was not compared with Excel.
  Reviewed 2026-12-23: a view has every area selected, and chart sheets
  have the views of the workbook, landscape unless they say otherwise.
- **M** ~~Window commands: Arrange All (tiled, horizontal, vertical,
  cascade), Hide and Unhide a window, View Side by Side with
  Synchronous Scrolling, Reset Window Position, on each platform's
  windowing. Done when each arranges zcel's windows as Excel does its
  own.~~ Done 2026-12-23 on Windows: `workbook/arrange.rs` has the
  commands and where the windows go (`windows_go_where_excel_puts_them`
  has the places Excel 365 gave its own, for one to five windows), and
  `workbook/window_place.rs` moves and hides them. Switch Windows lists
  the windows. Two windows on one book now each have their own
  gridlines, headings, zeros, formulas and frozen panes
  (`Book::look_as`), and New Window starts at A1 and 100% with none of
  the first one's, a step below it, as Excel's does. Decided: hiding the
  last window opens an empty workbook, since zcel has no window without
  one; a file has the view of the first window. Reviewed 2026-12-23:
  rows and columns inserted, deleted or put back move the frozen panes
  of every window, and Synchronous Scrolling keeps two windows as far
  apart as they were, both as Excel does. Left: macOS and Linux,
  where GPUI cannot move or hide a window and the commands are disabled;
  a file with the views of several windows, or a hidden one.
- **M** ~~Navigation pane: a task pane listing sheets with their tables,
  charts, pictures and names, going to each. After F2's panes.~~ Done
  2026-12-23: `Book::sheet_contents` (`book/contents.rs`) decides what a
  sheet lists and in what order, held to the lists Excel 365 showed for
  three books; `state/navigation.rs` has the rows, the search and going
  to a thing, `workbook/navigation.rs` the pane. As in Excel a sheet
  also lists the blocks of cells that are in no table or name. Decided:
  a sheet draws at most 300 things and says how many more there are,
  which the search finds, so that a sheet of thousands of blocks does
  not slow the window. Reviewed 2026-12-23: a sheet of more than 20,000
  cells is read behind the pane, not between two frames. Left: Excel's
  menu on a row (Rename, Delete,
  Hide), names whose range a formula works out (`OFFSET`), which Excel
  lists. What a click, the menu and the search do in Excel's pane could
  not be tried: it is a web page that takes no input from another
  program.
- **S** ~~Focus Cell: the active cell's row and column shaded in a chosen
  colour, as Excel draws it (measured).~~ Done 2026-12-23:
  `workbook/focus_cell.rs`. The colour lies at 22% over the cells and
  their text, as measured, but not over the selection; it is every
  window's, off when zcel starts and in no file, as Excel's is. While
  Find goes from match to match it shows by itself (Show
  Auto-Highlight).

### 0.4-F. Formula auditing

Exit: the Formula Auditing group runs in full.

- **M** ~~Trace Precedents, Trace Dependents and Trace Error, and Remove
  Arrows: blue arrows a level per press, red to the source of an error,
  dashed with a sheet icon to other sheets and books, double-click to
  follow and a Go To list for off-sheet ones. Uses 0.4-A's precedents.
  Done when the arrows for a set of sheets join the cells Excel's
  `ShowPrecedents` and `ShowDependents` join.~~ The arrows and commands
  were done 2026-12-14 (`state/tracing.rs`, `workbook/tracing.rs`). Done
  2026-12-23: a double-click on an arrow selects the cells at its other
  end from the active cell (`GridState::follow_arrow`,
  `Workbook::arrow_mouse_down`), and on a dashed one opens Go To listing
  the cells on the other sheets (`arrow_elsewhere`,
  `open_go_to_list`). Checked with Excel 365 over COM: for 18 formulas
  and 11 cells on two sheets, `ShowPrecedents` and `ShowDependents`
  followed by `NavigateArrow` join the cells that
  `the_arrows_join_the_cells_excels_join` holds zcel to. One difference
  was found and put right: Excel draws no arrow from a cell an array
  spills into to a formula reading the whole array (`E1#`). Left: the
  book's name in the Go To list (`[Book1]Sheet2!$A$1`), and which end a
  double-click goes to from a cell at neither end was not watched in
  Excel (zcel goes to the tail).
- **M** ~~Error checking: green triangles on the cells 0.4-A's rules flag,
  the error's menu (its rule named, Convert to Number, Ignore Error,
  Edit in Formula Bar, Error Checking Options), the Error Checking
  dialog walking them, the rules switched in Options, `ignoredErrors`
  read and written. Done when ignoring an error in zcel writes what
  Excel writes and Excel's ignored errors stay ignored.~~ Done 2026-12-14: `state/error_checks.rs`,
  `workbook/error_checking.rs`, `zcel_io/src/ignored_errors.rs`. Checked
  with Excel 365: it ignores the errors zcel wrote as ignored, six rules,
  and zcel reads back those Excel added. Done 2026-12-23: the three
  fixes that were left, in the menu and the dialog: Update Formula to
  Include Cells (`Book::formula_including_cells`), Restore to
  Calculated Column Formula (`column_formula_at`) and Update Format
  (`format_read_by`), each one undo step (`state/error_checks.rs`
  tests); and an ignored misleading number format is read and written
  as Excel 365 writes it (`x16r3:misleadingFormat`, taken from a file
  Excel saved; Excel reports the one zcel wrote as ignored,
  `zcel_io/tests/ignored_errors.rs`). Not checked in Excel: the words
  of the three fixes and how far Excel grows an omitting range, as its
  menu is not reached over COM.
- **M** ~~Evaluate Formula: the dialog over 0.4-A's step evaluation, with
  Evaluate, Step In, Step Out and Restart. Done when its steps are those
  0.4-A's tests hold.~~ Done 2026-12-14: `workbook/evaluate.rs`.
- **M** ~~Watch Window: a pane of watched cells (book, sheet, name, cell,
  value, formula) updated as they change, `cellWatches` read and
  written. After F2's panes. Done when Excel's watches round-trip.~~
  Done 2026-12-23: the watched cells are the sheet's
  (`zcel_core/src/book/watches.rs`; they follow inserted and deleted
  lines), read and written by `zcel_io/src/watches.rs`, listed by
  `state/watches.rs` and shown in a pane of the dock
  (`workbook/watch_window.rs`) from Formulas > Watch Window, with Add
  Watch (Excel's box, the selection offered; drawn in `go_to.rs`),
  Delete Watch and a double-click or Enter to go to a row's cell.
  Adding and deleting are undo steps. Checked with Excel 365 over COM:
  a file it saved with three watches on two sheets is a fixture
  (`tests/fixtures/excel-oracle/watches.xlsx`) that zcel reads and
  keeps (`zcel_io/tests/watches.rs`); Excel counts the three watches
  of a file zcel wrote and saves them back in their order with one it
  added. Left: several rows chosen at once, columns sized or sorted by
  their heads, picking the cells on the sheet while Add Watch is open,
  and the watches of other open workbooks in one window.
- **S** ~~Show Formulas widens columns as Excel does. Done when column
  widths under Show Formulas are Excel's.~~ Done 2026-12-23: every
  column is drawn twice its width while its sheet shows formulas
  (`GridState::formula_widening` in `state/view.rs`, applied where
  widths become pixels in `state.rs`); the widths in the book and the
  file stay, and a column dragged meanwhile keeps half of what it was
  dragged to. Measured in Excel 365 over COM: with `DisplayFormulas`
  on, `Range.Width` was exactly twice what it was for 16 columns from
  0.5 to 255 characters and the default, and `ColumnWidth` unchanged.
  Held by `show_formulas_draws_every_column_twice_as_wide`. Not
  checked: printing, and a split's position read from a file saved
  with formulas shown.

### 0.4-G. Drawings: shapes, controls and pictures

Exit: every object Excel draws on a sheet, zcel draws; shapes, text
boxes and form controls can be made and edited; no drawing shows as a
dashed outline.

- **L** ~~Shapes, text boxes, connectors and groups drawn in grid and
  print: DrawingML's preset geometries (from ECMA-376's definitions),
  custom geometry, solid, gradient and picture fills, lines with dashes
  and arrowheads, text bodies with their runs, alignment, insets and
  autofit, groups with their transforms. Done when every shape of a
  corpus Excel made lies within a pixel or two of Excel's picture of it
  (`Shape.CopyPicture`), and prints so.~~ Done 2026-12-23: a shape is laid
  out as marks (`zcel_core/src/shape.rs`, `shape/*`; the 187 presets are
  ECMA-376's, put in `shape/presets.txt` by `tools/shapes/generate.py`)
  that the grid and Print Preview draw as images
  (`zcel_io/src/raster.rs`, `workbook/shapes.rs`) and the PDF as vectors
  (`pdf/shapes.rs`). They are pressed, moved and sized where they are
  drawn. The corpus is `shapes.xlsx` (`make-shapes.ps1`): the 182 AutoShapes
  Excel can add, its styles, fills, lines, arrowheads, text and groups.
  Its pictures were taken from Excel's PDFs, which leave the clipboard
  alone, and measured (`measure-shapes.py`); in `tests/shapes.rs`
  `every_preset_has_the_outline_excel_draws` finds every point measured
  within a pixel and a quarter of zcel's outline, and
  `text_is_set_where_excel_sets_it` every line of text within a pixel and
  a half. Left: ~~shadows, glows and the other effects, WordArt's bent text,
  gradients in text~~ (done 2026-12-25 but for bevels and rotation in
  depth), and charts inside a group (`docs/limitations.md`).
- **M** ~~Form controls drawn and working: check box, option button,
  list box, combo box, spin button, scroll bar, group box, label and
  button (which runs no macro), each linked to its cell and range as
  `ctrlProp` says, Format Control for each. Done when clicking each in
  zcel changes its linked cell as in Excel, and the saved controls open
  in Excel with the same state.~~ Done 2026-12-23: a control
  (`zcel_core/src/control.rs`) shows what its linked cell holds and a
  press puts what is chosen there (`book/controls.rs`), as one undo step
  (`state/form_controls.rs`, `workbook/form_controls.rs`); a right press
  offers Format Control, with Excel's Control and Properties tabs
  (`workbook/format_control.rs`). `zcel_io/src/package/controls.rs` reads
  and writes the `ctrlProp` parts with the sheet's and the VML's copies of
  them. Excel made `form-controls.xlsx` (`make-form-controls.ps1`) and
  answered the same presses (`click-form-controls.ps1`) that
  `each_control_pressed_changes_its_cell` makes in zcel;
  `zcel_io/tests/controls.rs` holds the saves, which Excel opens without
  repair and reads back in the same state. Left: Format Control's Size,
  Alt Text, Colors and Font tabs, and making a control (Developer >
  Insert). Added 2026-12-25, each measured on Excel over COM and UI
  Automation: Locked and Lock text (Format Control's Protection tab);
  a control hidden by the Selection Pane, which only the legacy drawing's
  style says; an item for every cell of a list's range; a linked cell
  counted down to a whole number, and only #N/A making a check box mixed;
  a list that takes several leaving its cell's number; a control placed by
  the sheet where its stand-in is not from one cell to another. A screen
  reader is told the options of a list and the number, ends and step of a
  spin button or scroll bar, and changes them. Decided: Excel exposes its
  controls as bare images, so zcel keeps the richer roles, and adds no key
  that works a selected control, as Excel has none: Ctrl+Alt+5 goes to the
  objects, and Tab from one to the next.
- **M** ~~Cell checkboxes: Insert > Checkbox makes the selection's cells
  show a box for TRUE and FALSE, Space and a click toggle it, Delete
  clears it, and other values show as Excel shows them. Needs 0.4-B.
  Done when checkbox cells made in zcel open in Excel as checkboxes.~~
  Done 2026-12-23: the box's size, place and colours are Excel's as
  measured on its PDF (`zcel_core/src/checkbox.rs`,
  `tools/oracle/windows/make-checkboxes.ps1`), on the sheet
  (`zcel/src/workbook/checkboxes.rs`) and in print. Space sets every
  selected box to the opposite of the active one, a click on a box
  ticks that cell, and Delete unticks the boxes and, when none is
  ticked, takes them away (`zcel/src/state/checkboxes.rs`; Excel's own
  answers are what `checkbox-keys.ps1` prints). Screen readers are told
  whether a box is ticked. Tests: `state::checkboxes`,
  `workbook::checkboxes`,
  `checkbox_cells_print_boxes_for_true_and_false_only`, and 0.4-B's two
  round trips in `cell_formats.rs`. Left: a whole column is filled with
  FALSE only as far as the sheet is used.
- **M** ~~Picture formatting: crop (with aspect ratios and to a shape),
  rotate and flip, Reset, Compress, border and the common effects. Done
  when Excel reads back zcel's crop and rotation as set. (Alt text for
  charts, pictures and shapes, and the Size boxes, came with shapes on
  2026-12-24.)~~ Done 2026-12-24: a picture is a shape filled with its
  image (`DrawingKind::Picture` holds an `Object`), so it is drawn, turned
  and edited by the code of shapes; what its colours are put through and
  its effects are `zcel_core/src/shape/effect.rs`, drawn by
  `zcel_io/src/raster/effects.rs` with the blurs measured on Excel's own
  PDFs. The looks of Excel's galleries are the elements it writes
  (`package/drawings/looks.txt`). The state is `state/pictures.rs`, the
  galleries, the crop handles and the dialog `workbook/picture_tools.rs`.
  `zcel_io/tests/pictures.rs` holds the elements to Excel's;
  `check-pictures.ps1` has Excel read back crops, turns, light, recolours
  and every picture style from a file zcel wrote. Corrections wrote
  `a:lum` until 2026-12-25; that and what is done to the image itself are
  under "Picture adjustments" in 0.4-K. Left: bevels and depth.
- **M** ~~Copying charts, shapes and pictures: copied, cut and pasted
  within and between books with their parts, charts reading the pasted
  sheet's cells where Excel's do. Done when Excel's copies of the same
  objects match zcel's parts.~~ Done 2026-12-24: a copy takes along what
  its element names in the file (`zcel_core`'s `Carried`; read and written
  by `zcel_io/src/package/drawings/copies.rs`): a chart's part with its
  style and colours, a shape's images, a picture's link. It lands where
  Excel puts it, 12 points from the one selected or at the active cell,
  and takes the next number of its name unless the name was given
  (`state/copy_drawings.rs`); a chart on another sheet goes on reading the
  sheet it came from, as Excel's does. Ctrl+D and Ctrl+drag duplicate, and
  the clipboard is given a PNG (`workbook/copy_drawings.rs`, whose
  `SharedDrawing` holds what was copied last). Tab goes round the
  drawings. `zcel_io/tests/copied_drawings.rs` copies every drawing of
  four fixtures beside itself, to another sheet and to another book, and
  Excel opens the eight files (`write_files_for_excel`) without repair,
  with every object, its kind and its series. Decided: in another book a
  chart holds its values, where Excel links it to the first book. Left:
  form controls, slicers and timelines, and Excel's own drawings off the
  clipboard, which come as images.
- **L** ~~The Format Shape and Format Picture pane: its tabs, pages and
  sections, size and properties, fill and line, effects, text options, the
  picture page, and the launchers and menu items that open it.~~ Done
  2026-12-25: what a page shows and what a control does is
  `state/format_object.rs` (tests in its `tests.rs`), drawn by
  `workbook/format_pane.rs`; the settings are written by
  `zcel_io/src/package/drawings/edits.rs`. `zcel_io/tests/format_pane.rs`
  reads each setting from a file Excel made
  (`make-format-pane.ps1`) and keeps each through a save; a hidden Excel
  read them back from zcel's file (`check-format-pane.ps1`), but for a
  line's cap and join, which its object model does not say. Text
  Outline of the ribbon runs too. Decided: what zcel lacks is shown and
  off; Undo keeps the drawing selected, so the pane goes on showing it
  (`docs/design.md`, 3.19). Left: a picture or texture put in as a fill
  and its tiling, Sketched style, Columns, stops dragged on their bar,
  ~~text effects, the line around letters drawn on the sheet~~ (done
  2026-12-25), 3-D format and
  rotation, ~~sharpness, saturation, tone~~ (done 2026-12-25 with 0.4-K's
  Picture adjustments) and recolour in the Picture page,
  Alt with a letter for the pane's controls, ~~unlocked objects on a
  protected sheet~~ (done 2026-12-25: `state/protection.rs` and
  `DrawingSnapshot::allows_locked` go by each object's Locked and Lock
  text, as measured), and the names in the menus of Direction, Compound type,
  Dash type, Preset gradients and Vertical alignment read from Excel.
- **L** ~~Making and editing shapes and text boxes: the Shapes gallery,
  drawing by drag (Shift for proportions), handles for size, rotation
  and adjustments, text typed in a shape, the Shape Format tab (styles,
  fill, outline, effects, WordArt styles, size), text boxes. Needs shapes
  drawn. Done when shapes made in zcel open in Excel as the same shapes.~~
  Done 2026-12-24: the gallery's 157 shapes are
  `zcel_core/src/shape/gallery.rs`; a new shape is the element Excel
  writes, and a change edits the element the file had, so what zcel does
  not know of a shape stays (`zcel_io/src/package/drawings/edits.rs`,
  `retype.rs`). The state is `state/shapes.rs`, the gallery, the handles
  and the palettes `workbook/shape_tools.rs`, typing
  `workbook/shape_text.rs`, the tab `ribbon/content/shape.rs`, folding as
  measured on Excel. `zcel_io/tests/made_shapes.rs` saves every shape of
  the gallery and the changes; Excel opened both files without repair and
  listed every shape with its name, kind and size
  (`write_files_for_excel`). Decided: typing is one step to undo, and the
  Font group changes all the text of a shape. Left: ~~effects~~ (done
  2026-12-25 but for presets, bevels and rotation in depth), ~~WordArt
  styles~~ (done 2026-12-25, below), ~~gradient~~ (done 2026-12-25) and picture fills, ~~the Format Shape
  pane~~ (done 2026-12-25), Edit Points,
  freehand lines, connectors that stay joined, and looks for some letters
  of a text only (`docs/limitations.md`). Reviewed 2026-12-25 with the
  rest of 0.4-G, by reading and with files made to do harm. Fixed, each
  with a test: a blur of any width (`raster/effects.rs`), a picture that
  says it has more than 120 million dots (`raster::unpacked`), parts of
  an embedded object naming one another without end
  (`package/objects.rs`), relationships looked up once for each of
  thousands of pictures (`Rels::by_id`, `key_before`), a legacy drawing
  never closed (`vml::read`), an arrowhead on very many points
  (`shape/line.rs`), a word of any length cut in a narrow shape
  (`shape/text.rs`), lists of form controls without end; typing in a
  shape of a workbook marked as final, Cut with several drawings
  selected, a spin button without a cell held down, Place in Cell and
  Place over Cells on a sheet whose objects are protected, a hidden shape
  that took presses; a shape's text and its decorative mark told to
  screen readers. Excel opened zcel's `.xlsx`, `.xlsb` and `.ods` of
  eleven fixtures of drawings without repair and counted the same shapes,
  and the same linked cells and values of the 25 controls, in the first
  two. Second pass, 2026-12-25, each with a test: a drawing part, chart
  or diagram is read once and shared (`PartsRead`), an object's parts and
  the VML are looked up once (`package/objects.rs`), pictures are unpacked
  once by content and all stay under the 120 million dots
  (`raster/decodes.rs`, `workbook/picture_images.rs`), option buttons are
  grouped once for each change (`DrawingList`), and numbers from a file
  neither panic nor wrap (`free_number`); a formula as long as Excel takes
  it is read, saved and worked out on stacks of 8 MB (`with_room`,
  `CALC_STACK`, `tests/deep_formulas.rs`). Copy, Cut and Paste take every
  drawing selected, Undo and Redo select what they changed, and grouped
  sheets take no change to drawings. Read from Excel: OK in Format Control
  does write a check box's, spin button's and scroll bar's value over a
  formula in the linked cell, as zcel did, and only lists leave it. Left:
  many large shapes drawn as images have no limit together; a picture with
  many tints is unpacked once for each; an image of several drawings
  copied is not given to other applications; ~~objects have no lock of
  their own on a protected sheet; list boxes, spin buttons and scroll
  bars cannot be worked by a screen reader~~ (done 2026-12-25), and the
  handles of a selected drawing are not told to one.
- **M** ~~WordArt and the text of shapes: letters drawn with their fill,
  outline, effects and transform, Insert > WordArt, the WordArt Styles
  gallery and Text Effects. Done when a file of each, made by Excel, is
  drawn as Excel's PDF has it and what zcel writes is what Excel writes.~~
  Done 2026-12-25: letters with more than a colour are drawn by their
  outlines (`zcel_core/src/shape/letters.rs`, `Measure::outline`), with
  the text itself clear beside them for the caret, a press and a search in
  the PDF; transforms are ECMA-376's own paths (`shape/warp.rs`,
  `warps.txt`, written by `tools/shapes/generate.py`). How Excel puts
  letters to them, and how far an effect reaches at each size of letter,
  was measured on its PDFs of `wordart.xlsx` (`make-wordart.ps1`,
  `measure-wordart.py`). `zcel_io/tests/wordart.rs` holds the looks to 5.5
  of 255 on average, the transforms to half a point on average and 1.8 at
  most with seven named exceptions, and the twenty styles inserted, the
  styles and effects given to a shape, the forty transforms and Clear
  WordArt to the XML Excel wrote (`tools/excel_equation/wordart.ps1`).
  Two files zcel wrote of them were opened in Excel without a repair, and
  its object model tells the letters changed in Excel's own file as it does
  those Excel changed (`read-wordart.ps1`).
  The commands are `state/shapes.rs` (`insert_wordart`), the galleries of
  `workbook/picture_tools.rs` and `state/format_object/effects.rs`.
  Decided: text bent by a transform is typed in flat, as in Excel; the
  galleries show a letter A and not the shape; a transform's adjustment is
  read along the ellipse, as Excel does, where ECMA-376 has the angle seen
  from the middle. Left: bevels and rotation in depth, a look for some
  letters of a text only, the yellow handle of a transform, and what
  `docs/limitations.md` says of WordArt.
- **M** ~~Arranging objects: the Selection Pane (names, order, visibility),
  Align and Distribute, Group and Ungroup, Rotate and Flip, one-step
  Bring Forward and Send Backward. Done when each gives the anchors and
  order Excel gives.~~ Done 2026-12-24: several drawings are selected at
  once (`GridState::selected_drawings`; `selected_drawing` is still the
  one commands on a single drawing are for), and the Arrange group of
  Page Layout and of each object's tab acts on them (`state/shapes.rs`).
  A group goes where its front member was and is anchored as Excel anchors
  one, which was measured. The pane is `workbook/selection_pane.rs`, in
  the dock. Tests: `state::shapes`, `workbook::shape_tools`,
  `workbook::selection_pane`, and grouping, names and visibility in
  `made_shapes.rs`. Regroup, Snap to Grid, Snap to Shape and View
  Gridlines followed on 2026-12-25 (`state/snapping.rs`,
  `regroup_drawings` in `state/shapes.rs`): Regroup groups what is left of
  each group a selected drawing was in, under a new name and where its
  front member is, as measured over COM; both snaps are off at the start
  and are greyed on a protected sheet and in a group of sheets, as
  Excel's are. Where Excel's snaps put an edge was not measured, since no
  object model drags. Left: charts and controls in groups, pictures turned and flipped (with picture formatting), and
  copying several at once.
- **L** ~~EMF and WMF pictures drawn, which also gives embedded objects
  their preview: a metafile renderer covering what Office writes. Done
  when the metafiles of a corpus draw within a few pixels of Excel's
  rendering.~~ Done 2026-12-24: `zcel_io/src/metafile.rs` and its folder
  play WMF, EMF and EMF+ into pixels at the size shown, without any
  Windows API: mapping modes and world transforms, pens with dashes, caps
  and joins, hatches and patterns, text with its given widths, alignment
  and turn, curves, paths, clips and regions, the sixteen drawing modes
  and 256 raster operations, bitmaps of every depth, `AlphaBlend` and
  gradient fills. A picture on the sheet, an embedded object and an ActiveX
  control (`DrawingKind::Embedded`) and a shape's fill go through the
  shapes' path, on the sheet, in Print Preview and in the PDF (300 dots to
  the inch). The corpus is fifteen files of our own making
  (`make-metafiles.ps1`; `fixtures/metafiles`), each with Excel's drawing
  of it, 1260 dots across, kept as text, the mean colour of every nine by
  nine dots: text and not a picture so that no image of Excel's is in the
  repository. In eleven of the fifteen every such mean of zcel's agrees
  within 24 of 255 with one no more than three dots away; in the worst,
  the one of text, 1.4 in a thousand do not. Files PowerPoint and Word
  wrote were compared with Excel by eye only, and are not kept. Decisions:
  of a file of both kinds the EMF+ records are played, as in Excel, if
  zcel knows all of them, and else the EMF ones; an EMF+-only file is
  played as far as it is known; shapes filled by `FillRgn` are drawn, as
  GDI does and Excel does not; inverting and blending over the bare page
  reckons with white, where Excel shows grey; axis-aligned fills end on
  whole pixels. Damaged files are held by tests that cut and change every
  file of the corpus and by crafted ones, and a picture is given up after
  a set number of pixels painted. `encoding_rs`, in the graph already, is
  now a dependency of `zcel_io`, for text in code pages. Tests:
  `zcel_io/tests/metafiles.rs`, `metafile::{dib,player}`. Left: EMF+
  hatch, texture and path gradient brushes, cardinal curves, image effects
  and custom line caps (arrow heads drawn that way fall back to the EMF
  records); square dash ends lie half a pen's width early; turned or
  flipped pictures (with picture formatting). Reviewed 2026-12-24 with a
  fuzzer (random and damaged records of all three kinds, 40 to 4000
  pixels wide). Fixed: lines millions of pixels off the page made
  tiny-skia write outside its image, which ends a shipped zcel, so every
  path from a file, a shape's too, goes through `raster::fillable`;
  bitmaps and clips kept by a file are limited together (`Canvas::hold`);
  paths, dashes, curves, regions and gradients are counted before they are
  made (`Canvas::spend`), and a page's work is a third of what it was; a
  missing font is replaced by its pitch and family, as `GetTextFace`
  answered here. Tests: `metafile::{canvas,player,text}`, `raster`. Left:
  an ActiveX control's picture from a real file is still not checked, as
  Excel would insert none over COM on the machine used ("Cannot insert
  object"); a missing font in a code page of its own (Japanese, Russian)
  gets the same three substitutes and not Windows' for that code page; SVG
  pictures are drawn by a library that uses tiny-skia too, and were not
  tried with such paths.
- ~~**M** Pictures in cells: Place in Cell and Place over Cells, pictures
  held as rich values (`metadata.xml`, `richData`) drawn in their cells
  and printed. Done when Excel's in-cell pictures round-trip and show.~~
  Done 2026-12-24: a picture is a value of its cell (`CellValue::Picture`),
  so formulas pass it on; 38 formulas reading one give what Excel gives.
  `package/cell_pictures.rs` writes the parts from the cells and
  `metadata.rs` reads them; `workbook/cell_pictures.rs` draws them and has
  the commands. Tests: `zcel_io/tests/pictures.rs`, `state::pictures` and
  `workbook::cell_pictures`. Left: the IMAGE function (it needs the
  network), Create Reference, and the preview Excel shows over a cell.
- ~~**S** Linked pictures shown, and the sheet background: drawn tiled
  behind the cells (not printed, as in Excel), set and deleted from Page
  Layout. Done when Excel's background round-trips and shows.~~ Done
  2026-12-24: the background is `Book::background`, written by
  `package/background.rs` and drawn by `workbook/background.rs` a dot of the
  image for a dot of the screen at any zoom, as measured. Linked files are
  read by `zcel_io/src/linked.rs`, which refuses servers and the web. Tests:
  `zcel_io/tests/pictures.rs`, `linked` and `workbook::background`. Left:
  Insert > Pictures' Link to File, and the link in Excel's Edit Links.
- ~~**S** SmartArt shown from the drawing Excel saves with it. Needs
  shapes drawn. Done when Excel's SmartArt shows as its cached drawing.~~
  Done 2026-12-24: `DrawingKind::Diagram`, read by `read_diagram` in
  `zcel_io/src/package/shapes.rs` and drawn, printed, moved, copied and
  saved with the parts it names. The fixture is six layouts Excel made
  (`tools/oracle/windows/make-smartart.ps1`); tests in
  `zcel_io/tests/pictures.rs`. Left: a diagram saved without its drawing
  shows as an outline, and one inside a group is not drawn.
- **S** ~~Pictures in headers and footers~~ and SVG pictures printed. Done
  when they print where Excel prints them. Done 2026-12-25 for headers
  and footers: read from and written to the sheet's own VML
  (`package/header_pictures.rs`), laid out at the places Excel's PDF has
  them (`zcel_io/tests/header_pictures.rs`), shown in Page Layout view,
  put in and formatted from the Header & Footer tab. The picture
  buttons of Page Setup's Header and Footer dialogs done 2026-12-27
  (`workbook/header_picture.rs`; test
  `headers_are_chosen_ready_made_or_written_in_the_header_dialog`): the
  picture is the setup's being made, so Cancel in either dialog leaves
  the sheet's as it was. Left: SVG pictures.
- **S** ~~Symbol: the dialog of a font's characters by subset, with
  recently used symbols and special characters. Done when a symbol it
  inserts is the character Excel inserts.~~ Done 2026-12-24: Insert >
  Symbol lists the characters of a font sixteen to a row, by Unicode
  block, with name and code, the symbols used last and Excel's 27
  special characters (`workbook/symbol.rs`, `symbol/chart.rs`; the fonts'
  characters and the names in `zcel_io/src/characters.rs`, from the
  Unicode Character Database 17.0). Measured in Excel 365: the dialog's
  lists, boxes and first recent symbols, and that Insert starts editing
  the cell with the symbol after what it holds and leaves the dialog
  open. Compared by inserting it in Excel: the euro sign alone. Left: a
  comparison of the special characters and of a font of symbols
  (Wingdings), which zcel inserts as the character of the font's own
  code in that font; a font for a symbol in a text box; Equation, beside
  it on the ribbon, is 0.4-K.

### 0.4-H. Charts

Exit: every chart kind of Insert > Charts is drawn and can be made,
and every chart element Excel can add can be added.

- **M** ~~Doughnut, stacked and combination charts made: the galleries'
  stacked and 100% forms, doughnut, and Change Chart Type's combo page
  with a secondary axis per series. Done when each opens in Excel as the
  kind made.~~ Done 2026-12-23: every form of columns, bars, lines and
  areas (stacked, 100% stacked, with markers), doughnuts, scatter charts
  with straight and smooth lines, and Excel's three combinations are made
  from Insert > Charts' menus and from Insert Chart, whose Combo page
  gives each series a form and an axis; the same dialog changes a chart
  that is there (`chart/forms.rs`, `workbook/insert_chart.rs`). Each is
  written in the style Excel makes it in and offers its gallery, after
  charts Excel made (`chart-kinds.xlsx`, `make-chart-kinds.ps1`):
  `a_new_chart_is_in_its_kinds_first_style_as_excels` and
  `a_style_picked_formats_the_other_kinds_as_excel_does` compare the
  parts, `every_kind_survives_a_save` reads each back. Excel 365 opens
  `chart-forms` and `chart-forms-changed` (`write_files_for_excel`)
  without repair and reports each chart's type, axes and style as made
  (style 2 for a scatter chart made a combination, which keeps bare
  vertical gridlines). Left: bars, pies and scatter series in a
  combination.
- **M** ~~Chart elements and layout: Add Chart Element's missing elements
  (data table, drop lines, high-low lines, up/down bars, the rest), Quick
  Layout's layouts, Switch Row/Column, Move Chart (to a chart sheet),
  the Chart Elements box and the Format pane. After F2's panes. Done
  when each writes what Excel writes.~~ Done 2026-12-23 but for the Format
  pane: Add Chart Element is Excel's menu, every element of it shown,
  hidden and drawn (`chart/elements.rs`, `chart/decor.rs`); a trendline
  of several series asks which. Quick Layout has each kind's layouts as
  Excel's `ApplyLayout` makes them (`chart/layouts.rs`), and the Chart
  Elements button beside the selected chart ticks its parts on and off;
  Switch Row/Column (`chart/switch.rs`; a combination keeps its kinds by
  place, as Excel's does) and Move Chart are one undo step each
  (`state/chart_design.rs`, `workbook/chart_design.rs`). A stock chart
  of the wrong number of series is refused, as Excel refuses it, rather
  than turned. `zcel_io/tests/chart_elements.rs` holds that each element
  and the layouts of columns, lines and pies are written as in Excel's
  own charts (`make-chart-elements.ps1`), and Excel 365 opens
  `chart-elements-changed` (`write_files_for_excel`) without repair.
  Left: the Format pane, and in some layouts the label of
  the last point and a hidden axis line (`docs/limitations.md`).
- **L** ~~Waterfall, funnel, histogram, Pareto, box and whisker: the
  `chartex` parts read and written, each kind laid out (bins, totals,
  quartiles, outliers) in `chart::layout`. The layouts can start now.
  Done when each kind of a corpus Excel made is drawn within a few
  pixels of Excel's picture and made charts open in Excel.~~ Done
  2026-12-24: the kinds are laid out in `chart/extended.rs` after 27
  charts Excel made (`chart-ex.xlsx`, `make-chart-ex.ps1`, which exports
  its pictures too) and read and written in `zcel_io/src/chart_ex.rs`.
  `zcel_io/tests/chart_ex.rs` holds where Excel drew their blocks to
  three pixels, that parts nobody changed keep every byte, and that a
  changed one keeps what zcel does not read. They are made from Insert >
  Charts' menus and Insert Chart, and any chart can be made one or one of
  them another kind. Decisions: a part zcel writes reads its cells by
  plain references, where Excel's reads them through hidden names
  (`_xlchart.v1.0`), and Excel opens both alike; a kind's options (bins,
  totals, quartiles) are read, drawn and kept, and not yet set in zcel,
  which waits for the Format pane. Excel opens no such chart without its
  style and colours parts, which come from `chart_parts/chart-ex.xlsx`.
- **M** ~~Style fills and text: gradients, patterns, pictures, shadows,
  dark backgrounds and the style's fonts drawn; data labels kept apart
  where they overlap and leader lines drawn. Done when the 0.3-B chart
  styles' corpus draws within a few pixels of Excel's pictures.~~ Done
  2026-12-23 but for picture fills: a chart keeps how its file or style
  paints each part (`chart/look.rs`, read by `zcel_io/src/chart_look.rs`),
  drawn in the marks there were, a gradient as bands and a pattern as
  lines. The margins, the legend and the steps of the value axes are
  Excel's, measured on the pictures it exports; the 206 charts of the two
  corpora were compared with those by eye and
  `zcel_io/tests/chart_looks.rs` holds some of the measurements. Since
  2026-12-24 the titles of the axes beside the plot, and the data labels
  a style turns, are turned as in Excel and the titles stand in the middle
  of the plot, measured on charts of columns, bars and points with and
  without a secondary axis. Left: pictures as fills, fills that mix where
  they overlap, and the labels of an axis turned.
- **M** ~~Chart sheets shown, with their tab, the chart filling the
  window, edited as embedded charts are. Done when Excel's chart sheets
  show and round-trip.~~ Done 2026-12-23: a chart sheet is a sheet whose
  one drawing is its chart (`book/chart_sheets.rs`), shown in place of
  the cells in the proportions of its page (`workbook/chart_sheets.rs`)
  and always selected, so Chart Design, Edit Chart and Change Chart Type
  work on it; it is copied, renamed, coloured, printed on a page of its
  own, and what is for cells is refused on it
  (`state/chart_sheets.rs`). F11 makes one of the selection.
  `zcel_io/tests/chart_sheets.rs` holds that Excel's
  (`make-chart-sheets.ps1`) keep every byte when nothing changed and take
  a chart, tab colour or page changed, and that a new one is written as
  Excel writes it; Excel 365 opens `chart-sheets-made` and
  `chart-sheets-changed` (`write_files_for_excel`) without repair. A
  dialog that comes up now and then as it opens one is "Please wait for
  printer connection", Excel asking Windows for the printer. Left:
  a zoom other than to fit, and pictures and shapes on a chart sheet.
- **M** ~~Radar, bubble, stock and surface (contour and wireframe) drawn
  and made. Done as for the kinds above.~~ Done 2026-12-23: radars
  (lines, markers, filled), bubbles, the four stock charts (those with
  volume keep the prices on the secondary axes) and the two contours are
  laid out in `chart/radar.rs`, `chart/surface.rs` and `chart.rs`, made
  from Insert > Charts and Insert Chart, and take their cells as Excel
  does: pairs of values and sizes for bubbles, a set number of series
  for a stock chart, two or more for a surface. A stock chart brought
  drop lines, high-low lines and up/down bars into the model
  (`Plot::lines`). The styles come from `chart-kinds.xlsx` as for the
  kinds above, and the same tests compare the parts with Excel's; Excel
  365 opens `chart-forms` and `chart-forms-changed` without repair and
  reports each kind as made. The 3-D surfaces followed with the 3-D
  charts below.
- **M** ~~Treemap and sunburst, after the `chartex` reader. Done when the
  rectangles and rings lie where Excel's do.~~ Done 2026-12-24 with the
  item above: a selection's leading columns of words are the levels, and
  the rectangles are cut as Excel cuts them in each of the corpus' charts.
  The names along a sunburst's rings brought text turned to any angle
  into charts (`Mark::Turned`), which the grid paints as a picture of the
  text, GPUI setting text level only; the print preview turns its turned
  text the same way now.
- **M** ~~Recommended Charts and Insert Chart's All Charts page. Done when
  the first recommendation for a set of selections is Excel's.~~ Done
  2026-12-24: Insert > Recommended Charts opens the dialog on a page of
  charts drawn from the selection, in the order Excel's lists them, each
  small in a list and the chosen one large; All Charts is the page beside
  it. `Book::recommended_charts` (`chart/recommend.rs`) follows what
  Excel 365's dialog answered for some 160 blocks: names, months, days,
  years or numbers down the side, one series to seven, two rows to a
  hundred, long names, shares of a whole, amounts below zero, amounts
  beside percentages, two levels of names.
  `what_excel_recommends_in_its_order` holds thirteen of them whole, and
  Excel opens `charts-recommended` (`write_files_for_excel`) without
  repair. Left: maps, the PivotCharts Excel makes of a list whose names
  repeat, and the page over a chart (Change Chart Type).
- **M** ~~What the charts still drew otherwise than Excel: the title of a
  new chart, text among the values of the kinds of 2016, their Quick
  Layouts, logarithmic axes, where axes cross and their labels stand,
  blank cells as zero or joined, and speed at 100,000 points.~~ Done
  2026-12-24, each after a probe of Excel 365. A new chart has its only
  series' name as its title, or Chart Title. `chart/axes_tests.rs` holds
  how axes run and blanks are drawn, compared by eye with 52 pictures
  Excel exported; Edit Chart sets a log base, a crossing and Empty cells,
  and `how_axes_run_and_blanks_are_drawn_is_kept` holds the file.
  `chart/thin.rs` leaves out what lies under other marks: 100,000 points
  are laid out in a quarter of a second or less (bubbles 0.7) in a
  release build, as at most 14,000 marks where there were up to 300,000;
  a box and whisker chart of as many names has 80,000. Left: charts
  already there take a new theme only when the file is opened again.
- **L** ~~3-D charts drawn: column, bar, line, pie, area and surface with
  rotation, perspective and depth. Done when they draw within a few
  pixels of Excel's pictures.~~ Done 2026-12-24: fourteen kinds, all
  but 3-D bubbles, are drawn, made from Insert > Charts and Insert Chart, and
  turned in Edit Chart. The box they stand in, its projection, the light
  and how many steps an axis has were worked out from over two hundred
  charts Excel exported, and are written down in `chart/solid.rs`; its
  tests hold the corners of the walls to within 2.5 pixels of where Excel
  has them in fifteen charts without axes (half are within 1.2), the height of the box
  for eighteen sizes of data, the shades of the faces and what is drawn
  over what. Compared with Excel's pictures of a hundred and fifty charts
  at different angles, perspectives, depths and sizes, 1.75 times as
  large, the share of pixels clearly of another colour, with none like
  them within two, is: pies up to 0.2%, and 2.5% at the widest
  perspective; areas up to 0.5%; cylinders, cones and pyramids up to
  0.3%; surfaces up to 1.2%; columns and bars seen in perspective up to
  1.8%; lines, and columns and bars with right angle axes, up to 2.8%.
  The comparison was made by hand and is not a test. How a
  chart is turned, its walls, the depth of its gaps and the shape of its
  columns are read and written as Excel writes them: a new chart's part
  is Excel's (`a_new_chart_in_three_dimensions_is_written_as_excels`), a
  setting changed is written in its place (`tests/chart_3d.rs`). Left:
  3-D bubbles; the Chart Styles galleries, Quick Layouts and data tables
  of these kinds; walls, slices pulled out and the axis of the series set
  in zcel; what shines on cones and surfaces, a wall's thickness; turning
  a chart by dragging it.
- **S** ~~A series' ranges picked on any sheet and as whole rows or
  columns. Done when the formulas written are Excel's.~~ Done 2026-12-23:
  while Edit Chart waits for a range, a tab shows its sheet and a header
  picks its row or column (`workbook/charts.rs`); the field reads
  `='My Data'!$B:$B` as Excel's does, and the dialog comes back on the
  chart's sheet. `a_range_is_picked_on_another_sheet_and_as_whole_lines`
  holds it.
- **L** ~~Parts of a chart selected and formatted as in Excel: a click on
  the selected chart picks the part under it, the Chart Elements box of
  the Format tab lists them, and Shape Fill, Shape Outline and Home's
  font commands format the one selected. Done when each format is
  written into that part of the chart's file as Excel writes it and
  Excel reads it back.~~ Done 2026-12-27, the first of it 2026-12-25: every part
  a chart is drawn with has an identity and Excel's name for it
  (`chart/parts.rs`: `Part`, `Parts`; the names were read from Excel's
  own Chart Elements box by `tools/oracle/windows/chart-part-names.ps1`),
  and `chart::parts::parts` says where each is and which is at a point,
  the smaller part over the larger. In the window a click on the selected
  chart selects the part there, a second one the point, the label or the
  legend entry (`state/chart_parts.rs`, `workbook/chart_parts.rs`), drawn
  with a box and round handles or with handles on its bars, points or
  lines; the arrow keys walk the parts, Esc steps out to the series, the
  plot area, the chart area and the chart, and Delete takes away a title,
  the legend, an axis, gridlines, a series, its labels, its trendline or
  error bars as one undo step. The Chart Elements box on Chart Format
  lists the parts and selects one, and each part is a node a screen
  reader hears by its name, the selected one marked. The same on a chart
  sheet. Decisions, all reversible: the arrow keys could not be watched
  in Excel without taking the keyboard from the desktop (keys posted to
  its window are ignored), so Up and Down go through the parts in the
  order of the Chart Elements box and Left and Right through the points
  of a series, the labels and the legend's entries, the group itself
  between the last and the first; Esc's order was watched once (point,
  series, plot area, chart area). With a chart selected the arrow keys
  now walk its parts, as Excel's do, and no longer nudge it. Formats:
  Shape Fill and Shape Outline on Chart Format (a colour, no fill, no
  outline, weight, dashes) and Home's Bold, font size and Font Color
  format the selected part, the chart's area when none is, and Reset to
  Match Style puts it back as the chart's style has it; each is one undo
  step (`chart/format.rs`: `Chart::format_part`, `Chart::formats`;
  `state/chart_parts.rs`). What was set is drawn at once and written
  into that part's own `c:spPr` and `c:txPr` and nowhere else
  (`zcel_io/src/package/chart_parts/formats.rs`).
  `zcel_io/tests/chart_part_formats.rs` holds 22 formats against charts
  Excel made and formatted through its object model
  (`chart-part-formats.xlsx`, `make-chart-part-formats.ps1`): the chart
  area, plot area, legend, axes, gridlines, series, a point and data
  labels are written as Excel writes them but for the extension in which
  Excel keeps the fill or line a part had before it was given none, the
  parts read back draw as Excel's, and Reset to Match Style gives the
  part Excel's chart had before. Excel 365, hidden, opened the file zcel
  wrote (`ZCEL_ORACLE_DIR`, then the script's `-Check`) without repair
  and read fill, line colour, weight, dashes, bold, size and text colour
  of all 22 as of its own. Decisions: the fill of a series and of a
  point and the colour and weight of a line stay the chart's own
  (`Series::fill`, `point_fills`, `line`, `line_width`), as Edit Chart
  sets them, and the rest is kept beside (`Chart::formats`) until it is
  saved; a style picked from the gallery clears what was set by hand, as
  Excel's does. Left: 3-D charts, surface charts and
  the kinds Excel 2016 brought have only their chart area, title, legend
  and labels as parts, and those kinds take no formats; tick marks, a
  radar chart's category labels, walls and floors are not parts; ~~a
  legend entry is selected and cannot be deleted~~ (done 2026-12-27:
  `Chart::legend_hidden`, whose places follow their series and trendlines
  as measured in Excel); a filled series of lines
  takes no fill for its markers; gradients, pictures and effects on a part.
  Moving and sizing, 2026-12-25: the title, an axis title, the legend, the
  plot area and a single label are dragged, and the legend and the plot
  area sized by their handles, one undo step each
  (`workbook/chart_part_drag.rs`, `chart/places.rs`: `Chart::places`), and
  written as `c:layout` (`chart_parts/places.rs`).
  `zcel_io/tests/chart_part_layouts.rs` holds ten parts Excel moved
  (`chart-part-layouts.xlsx`, `make-chart-part-layouts.ps1`): zcel draws
  them where Excel says they are and writes the same layouts, and Excel,
  opening zcel's file, gave every part of all ten the place it has in its
  own. Decisions: a plot area dragged is written as the place within its
  axes (`layoutTarget inner`), which does not move when the labels change
  width; a part stays inside the chart. The same review of the first
  engineer's work found and fixed: a line changed on one series wrote
  every series of its plot anew; what was undone after a save stayed in
  the file; a single label deleted came back; undo let go of the part.
  The rest of the formats, 2026-12-25: the box of a title and an axis
  title, the outline of a point, a legend entry, a single label,
  trendlines, error bars and the data table; italics, underline and the
  font's name; colours of the theme written as `schemeClr` with their
  tints; and the extension in which Excel keeps the fill or the line a
  part had before it was given none. `zcel_io/tests/chart_part_formats_more.rs`
  holds 18 more formats, and what Reset to Match Style gives those parts,
  against charts Excel formatted (`chart-part-formats-more.xlsx`,
  `make-chart-part-formats-more.ps1`), and Excel read all 18 of zcel's file
  as of its own. The theme's lights and darks are now the file's own in
  charts, not those of the Office theme of 2013. Measured and not as
  thought: Excel does not turn the text of a part light when it is added
  to a chart whose area was filled dark by hand; it adds it in the style's
  colours, and so does zcel. Decision: the points of a lined series take
  no formats of their own but a colour.
  Format Selection, 2026-12-25: the Format pane opens on the selected part,
  called as Excel calls it, its pages, sections and controls in the order
  `tools/oracle/windows/chart-format-pane.ps1` reads of Excel's own pane
  (`state/format_object/chart_part.rs`). New in the model for it: minor
  units and minor tick marks, display units with their label, a legend over
  the plot. `zcel_io/tests/chart_part_options.rs` holds fourteen settings
  against charts Excel set them on (`chart-part-options.xlsx`,
  `make-chart-part-options.ps1`): drawn alike, written alike (but for a
  series put on the secondary axis, whose plot area is written anew), and
  read alike by Excel from zcel's file. Found there and fixed: the
  separator of labels Excel made was not saved when changed; a series put
  on another axis lost the theme's name of its colour and its effects; a
  trendline or error bars changed were written without their look; custom
  error bars changed in direction were not saved. Decisions: the options
  open first, as from Excel's Format Selection; the Size launcher selects
  the chart area; overlay of a title is not in the pane, because it is not
  in Excel's (Add Chart Element has it); a bound's Auto button is a check
  box.
  What the pane had off, 2026-12-27: markers (kind, size, fill, border), the
  angle and explosion of a pie, transparency, gradients, labels with words
  of their own and from cells, turned text, the type of a category axis,
  shadows and glows, and Data Callout in Add Chart Element.
  `zcel_io/tests/chart_part_looks.rs` holds 40 looks against charts Excel
  set them on (`chart-part-looks.xlsx`, `make-chart-part-looks.ps1`): drawn
  alike, written alike and read back alike. Excel 365, hidden, opened the
  file zcel wrote (`ZCEL_ORACLE_DIR`, then `-Check`) and read all 40 as of
  its own.
  New in the model: `chart/dates.rs` (an axis of dates has a place for each
  day, month or year), `LabelPiece`, `Cast`, `Fade`, `MarkerEdit`. Before
  that the work on dragging, the remaining formats and the pane was
  reviewed; what was found is held by `zcel_io/tests/chart_part_kept.rs`
  (labels of their own following the others, a format changed twice between
  saves, numbers of a crafted file past any chart). Decisions, all
  reversible: the explosion set on a pie takes the place of those of its
  slices; the words of a label and the range of labels are typed in the
  pane, since zcel does not edit text on the chart; an axis left to the
  data is one of dates when its cells are; the places are months
  when no two dates are nearer than 28 days, and years from 365. Left: what
  `docs/limitations.md` says the pane leaves off, of which soft edges, inner shadows, pictures and
  patterns, and the units of an axis of dates matter most.
  Series and points set one after the other, 2026-12-28: Excel 365, hidden,
  opened the 31 files `zcel_io/tests/chart_series_points.rs` makes and read
  the fills, lines, glows and labels as set. It refused the two whose labels
  read cells with an empty cache, which is left out now. Saving labels from
  cells was linear (100,000 took 36 s in release, and a million would have
  taken six minutes): the part is written and read a time less, and such
  labels are made from one, 22 s. Of what remains most is that the part,
  some 940 bytes a label, is read again several times.
  Axes of dates were compared with 150 charts Excel 365 drew, 2026-12-27:
  `zcel_io/tests/chart_dates.rs` holds the labels and columns of 23 of them
  (`make-chart-dates.ps1`). How Excel picks labels was worked out from
  sweeps of lengths, widths, fonts and formats and is written down at
  `Dates::marked`. Left of it: dates under a data table and in 3-D, labels
  on more lines, and Axis position.
- **M** ~~What the second review of the charts found and left: claimed
  points, integer overflow, secondary axes, 100% stacked axes, very many
  pieces in piles.~~ Done 2026-12-25, each after a probe of Excel 365.
  `zcel_io/tests/secondary_axes.rs` holds that secondary axes are read
  from sixteen charts Excel made (`make-secondary-axes.ps1`), kept, patched
  and rewritten; Excel reports the same crossings, label sides and
  directions of zcel's file as of its own. Decisions: the pieces of a pile
  of more than 2,000 in all that are too small to be told apart are drawn as
  one (`chart/thin.rs`, `piles`), and round columns of so many have eight
  sides; a chart without a series made a Radar becomes one with markers,
  because Excel's does. Left: the secondary horizontal axis of a
  scatter chart is not drawn.

### 0.4-I. PivotTables and slicers

Exit: the PivotTable Analyze and Design tabs run in full but for what
"Not planned" leaves out, and slicers and timelines filter.

- **L** ~~Slicers for tables and PivotTables: drawn as Excel draws them,
  clicking and Ctrl+clicking items to filter, the clear button, items
  with no data, styles, the Slicer tab, Report Connections, read from
  and written to the slicer parts kept now. Done when Excel's slicers
  show and filter the same rows, and slicers made in zcel work in
  Excel.~~ Done 2026-12-24 (`zcel_core/src/book/slicers.rs` and
  `slicer_look.rs`, `zcel_io/src/package/slicers.rs`,
  `state/slicers.rs`, `workbook/slicers.rs`, `workbook/slicer_dialogs.rs`):
  a slicer is a drawing, and what it filters is a cache of the book,
  undone with it. Five files Excel made
  (`tools/oracle/windows/make-slicers.ps1`) are read with the items,
  the marks and the order Excel reports, and the files zcel writes of
  them, changed and new, were opened in Excel, which reported the same
  (`-Read`); `zcel_io/tests/slicers.rs` holds the reading and writing,
  the tests of `state/slicers.rs` what each click and key does.
  Decisions: PivotTables made in zcel can share a slicer when they are
  of the same data and have no groups or calculations, and are then
  saved with one cache; a slicer clicked while its table has no filter
  buttons turns them on. Left: the workbook's own slicer styles, which
  are kept and drawn as the first built-in one; New Slicer Style; the
  Format Slicer pane (position, layout, locking); slicers of a data
  model, kept and not drawn; copying a slicer with its sheet.
  Reviewed with timelines, by another engineer, the same day. What was
  asked of Excel (COM, and keys posted to its own window) and changed:
  slicers are copied, cut, pasted and duplicated, a copy being one more
  slicer of the same cache named "Region 1", names shared with timelines
  and with the slicers of a data model kept in the file; the name in the
  Selection pane is the slicer's own, and one taken is refused; Tab goes
  into a slicer, to its buttons, its first item and the next drawing, and
  Home, End and the page keys work there, while Enter, which went in, does
  nothing; Escape goes to the cells; a sheet from right to left mirrors
  it; deleting its sheet takes away the filter of a field in no area; a
  PivotTable no longer keeps the name of a cache that is gone; caches are
  named as Excel names them, for any header; look-ups no longer grow with
  the square of the items; and the first slicer or timeline of a
  PivotTable made in Excel numbers its cache in the extension Excel has
  there already, where a second one made a file Excel did not open. Excel
  opened every file `zcel_io/tests/slicers_kept_whole.rs` writes, and the
  374 fixtures with a table or PivotTable, each saved with a slicer of
  every one. Left: a new slicer whose
  PivotTables are all deleted before the first save is not saved, where
  Excel saves it; printing a sheet from right to left mirrors nothing;
  slicers grouped with other drawings are kept and not drawn.
- **M** ~~Drill-down, expand and collapse: double-click a value for a new
  sheet of its records (as a table), +/- buttons, Expand and Collapse
  Field, Field Headers. Done when Excel's `ShowDetail` sheets are
  zcel's.~~ Done 2026-12-23 (`book/pivot_details.rs`,
  `state/pivot_drill.rs`, `workbook/pivot_drill.rs`): the records and
  their order are Excel's for the 19 cells of `pivot-details.txt`, and 30
  tables Excel collapsed or took the buttons or headers off
  (`tools/oracle/windows/make-pivot-drill.ps1`) refresh to Excel's cells
  and are saved with Excel's lines and fields. Decision: Show Details
  reads the source as it is now, not the records of the last refresh,
  since zcel keeps no records of its own. The
  PivotTable option that forbids Show Details came 2026-12-25, and the
  cell menu greys the command then. So did Collapse to and Expand to a
  named field there (`Book::pivot_drilled_to`), which do what
  `PivotItem.DrillTo` did in Excel: up to a field around the item, or its
  own, that field's item is collapsed; down to one inside it, the item and
  those under it are expanded as far as that field, whose items found
  under it are collapsed, in every place they stand. Tests of
  `state/pivot_drill.rs` hold it; no file of Excel's does. Left: Excel's
  Show Detail dialog, which adds a field under an innermost item
  double-clicked (`Range.ShowDetail`, `DrillTo` and the macro function
  `SHOW.DETAIL` all refuse it, so it was not measured).
- **M** ~~Sorting and filtering in the table: the buttons on the table's
  headings with label, value and Top 10 filters, sorting by labels and
  values, more sort options. Done when Excel's filtered and sorted
  tables (`PivotFilters.Add2`, `AutoSort`) are zcel's.~~ Done 2026-12-23
  (`book/pivot_filters.rs`, `package/pivot_filters.rs`,
  `state/pivot_sort.rs`, `workbook/pivot_sort.rs`): 77 tables Excel
  sorted and filtered (`tools/oracle/windows/make-pivot-filters.ps1`)
  refresh to Excel's cells, and their sorts and filters taken off and set
  again in zcel are saved as Excel wrote them. Data > Sort in a table
  orders the field at the cell once, as Excel's does. Decisions: items
  with equal values keep their field's order (Excel's sort leaves them in
  no order that follows a rule); More Sort Options has Excel's More
  Options in the one dialog. Sorting by custom lists came 2026-12-25
  with PivotTable Options, and so did the cell menu's Sort and Filter
  submenus (`workbook/pivot_sort.rs`): on a label the sorts, More Sort
  Options, Clear Filter, Keep Only Selected Items, Hide Selected Items and
  the three filter dialogs, on a value its two sorts. Their words are
  Excel's as known, not read from its menu this time. Decision: the last
  item a field shows cannot be hidden. Left: filtering grouped dates by
  date, More Sort Options on a value (Excel's Sort By Value dialog), and
  dragging items by hand.
- **M** ~~PivotCharts: a chart of a PivotTable, its field buttons, kept in
  step with refreshes and rearrangement. Done when Excel's PivotCharts
  show and round-trip, and one made in zcel is a PivotChart in Excel.~~
  Done 2026-12-24 (`zcel_core/src/book/pivot_charts.rs`,
  `chart/pivot.rs`, `zcel_io/src/package/chart_parts/pivot.rs`,
  `state/pivot_charts.rs`, `workbook/pivot_charts.rs`): the charts of
  three workbooks Excel made (`tools/oracle/windows/make-pivot-charts.ps1`)
  are the same bytes after a refresh in zcel, and a table filtered and
  rearranged there gives the series Excel gave it
  (`zcel_io/tests/pivot_charts.rs`). Files with charts made and followed in
  zcel opened in Excel without repair, their charts PivotCharts with the
  right series. Insert > PivotChart, PivotChart on PivotTable Analyze,
  F11 and the chart commands in a table make one; on a list, Create
  PivotChart makes the table and the chart as one step. Field buttons, +
  and - run the table's own menus, and the PivotChart Analyze tab has what
  zcel can run. Decisions: a PivotChart draws from what its table worked
  out, never from the cells; the looks of its series stay with the items
  as the table's chart formats, those out of use kept as Excel keeps them.
  Left: writing the look of a single point coloured in zcel; combinations
  whose series a filter hides (not measured); copying a table with its
  chart; Field Settings and Calculated Item on the tab (Filter
  Connections and its order of folding done 2026-12-25); reaching the
  field buttons
  from the keyboard (a screen reader and the mouse do; the keys open the
  table's own); Excel's name "Design" for Chart Design.
- **M** ~~PivotTable styles and options: the style gallery with Excel's
  built-in styles, Row and Column Headers, Banded Rows and Columns, the
  table's name, and the PivotTable Options dialog. Done when each
  setting is written as Excel writes it.~~ Done 2026-12-25. The styles were done 2026-12-23
  (`workbook/pivot_styles.rs`, `Book::set_pivot_style`): the 84 built-in
  styles in the Design tab's gallery and a dialog, and the four options,
  each one undo step that does not refresh the table; the workbook's own
  styles, New PivotTable Style and a style's menu share 0.4-J's dialog
  (`workbook/table_styles.rs`). 8,880 cells of 148 looks have Excel's
  fill, font colour, weight and rules
  (`tools/oracle/windows/make-pivot-styles.ps1`): stripes run through the
  grand total, and a group's heading is set apart only with Row Headers
  on. The Options dialog is there (2026-12-14) with the name and the
  grand totals, and since 2026-12-23 with several filters on a field, the
  expand buttons, the captions, the classic layout, the row "Values" and
  refreshing on open. The rest came 2026-12-25
  (`book/pivot_options.rs`, `zcel_io/src/package/pivot_options.rs`,
  `workbook/pivot_settings.rs`): merged labels, the indent, the filters'
  places, texts for errors and empty cells, preserved formatting, custom
  lists, printing, saved source data, Show Details, retained items and
  the alternative text. 51 tables Excel set over COM
  (`tools/oracle/windows/make-pivot-options.ps1`) refresh to Excel's
  cells and merged labels, and their options, taken back to a new table's
  and set again, are saved with Excel's attributes
  (`zcel_io/tests/pivot_options.rs`); Excel opened the 51 files zcel saved
  so and reported the same settings, cells and merges
  (`read-pivot-options.ps1`). Measured there: `indent` is one less than
  the dialog's number, 127 for 0, and 1 when left out; filters stand three
  columns apart, their block ending one blank row above the table; text of
  digits for empty cells is a number; `% Of`, Difference From and
  `% Difference From` leave an empty cell empty whatever the text; tabular
  items merge down to their last inner line, totals, collapsed items and
  blank lines across, column items over what is under them, and compact
  and outline labels not at all; of the items the data lost, the first so
  many are kept; items in a custom list come first, in its order, then
  numbers, then text; print titles are the labels' columns and the
  headings' rows with the filters above, replace none of the user's and
  stay when the option is taken off. `rowGrandTotals` in a file is the
  total row at the bottom, the dialog's grand totals for columns: zcel had
  the two crossed. Decisions: an option changed works the table out again
  at once, retained items too, where Excel waits for the next refresh;
  labels are not merged over the user's merged cells; Subtotal filtered
  page items, items with no data on rows and columns, item labels without
  values, properties in tooltips and cell editing stay disabled, since
  Excel has them for OLAP sources alone. Not compared with Excel, whose
  printing was kept away from: repeated row labels and printed buttons,
  drawn from Excel's description; and the room between a label and its
  button at an indent other than 1. Left: tooltips on values, and
  refreshing as the source data changes (both kept in the file); a
  description of several lines typed as one.
- **M** ~~Move, Clear and Select PivotTable, and Change Data Source (a
  cache of its own where the cache is shared, as Excel does). Done when
  each gives Excel's result.~~ Done 2026-12-23
  (`zcel_core/src/book/pivot_manage.rs`): the Actions group, Change Data
  Source and their two dialogs; eight files Excel made of the same steps
  (`tools/oracle/windows/make-pivot-manage.ps1`) are equal in cells,
  fields, items, filters and source. Decisions: a move onto cells that
  hold something is refused, as a refresh is, where Excel asks to replace
  them; Select always takes the whole table's labels or values, not one
  item's; Refresh works out every table of the cache, as Excel does, and
  grouped dates and numbers that start or end by the data follow it.
  Left: Enable Selection, and pointing at cells from the dialogs.
- **S** ~~Show Report Filter Pages. Done when the sheets are those
  `PivotTable.ShowPages` makes.~~ Done 2026-12-25
  (`zcel_core/src/book/pivot_pages.rs`, `state/pivot_pages.rs`,
  `workbook/pivot_pages.rs`). Measured over COM: each item the filter
  lets through gets a sheet, before the table's and in the field's order;
  with the filter set to one item, every item but that one; the sheet
  holds the table alone, from A1, under a name of its own; it is named
  after the item, "North (2)" where that is taken and Sheet4 where no
  sheet can be called that, dates among them; the first page is shown;
  a slicer of the table is not connected to its pages. Refused in a
  workbook whose structure is protected; the ribbon greys it on a
  protected sheet and without a report filter. One undo step, where Excel
  cannot undo it. Left: Excel's dialog was not looked at; conditional
  formats of the table do not go to the pages; the pages have a
  cache each in the file where Excel's share the table's. (Reviewed
  2026-12-27: the step held every table again for each page, gigabytes
  with a thousand items; it holds them once.)
- **M** ~~The PivotTable Fields pane as Excel's: a field list with check
  boxes and a search box, four areas with a chip for each field, changes
  made at once.~~ Done 2026-12-14 (`workbook/pivot_fields.rs`): fields
  are ticked, dragged from the list, between the areas, within one and
  off the pane; each chip has Excel's menu; Values is a chip of its own
  with two or more value fields; Defer Layout Update holds changes until
  Update. Each change is one undo step, the grid stays usable, and the
  pane shows while the selection is in a table or on a report filter of
  it. An empty table has Excel's frame. Operated over UI Automation,
  light and dark; the tables of the same steps in Excel 365 are equal
  cell for cell (fields down the rows; a field and two value fields
  across). Decisions: a report filter's items are chosen from the button
  beside its cell, as in Excel, not in the pane; Create PivotTable makes
  an empty table. Left: the date field under its groups and collapsed
  groups, and Expand All, Collapse All and Group Related Tables.
- **S** ~~Field and value settings in full: subtotal functions, layout and
  print, number formats, the PivotField Name box, Group Field.~~ Done
  2026-12-23. Layout, a field's caption, a value field's name and its
  number format were done 2026-12-14; now Custom subtotals by any of the
  eleven functions, Include new items in manual filter, a page break
  after each item, and Group Field. Checked against 49 tables of Excel
  365 (`tools/oracle/windows/make-pivot-subtotals.ps1`), refreshed cell
  for cell and written as Excel writes them. Page breaks go where Excel's
  went in 18 tables: under each item's group but the last, none for the
  innermost field, for one across the top, or from the first collapsed
  item on (that last rule is read from four tables). A calculated field
  is empty on subtotals by a function chosen, as in three tables of
  Excel's (`pivot-calc-subtotals-*.xlsx`). Decisions: the PivotTable
  Name and Active Field boxes show the names and open the dialog a name is
  changed in, as Table Name does; Group Field is enabled on every field
  and says so where the field has no dates or numbers (Excel disables
  it), since telling them apart reads the whole source.
- **S** ~~GETPIVOTDATA written by clicking a value while typing a formula,
  with the option to turn it off. Needs 0.4-A's GETPIVOTDATA.~~ Done
  2026-12-23 (`Book::pivot_formula_at`, `GridState::click`): a click or
  an arrow key writes the formula, on another sheet with the sheet's
  name; a drag, a Shift+click and a label write a reference. Generate
  GetPivotData (PivotTable > Options) and Options > Formulas turn it off,
  for every window, kept as `getpivotdata` in `settings.txt`. GETPIVOTDATA is now worked out
  after a refresh or an undo has put the table's lines in place; it read
  the old ones until the next change. The text is Excel's for 71 cells of
  16 tables, picked by keys (`tools/oracle/windows/make-pivot-click.ps1`):
  the pairs in the order of the data's fields, dates by `DATE`, months
  and quarters by number, a range by its start, one value field by its
  column and several by their captions, an empty value by a formula that
  gives 0. Decision: a subtotal by functions of its own is a reference,
  since Excel writes a form it answers with `#REF!`. Not compared, for
  want of the keyboard: items and fields shown under names of their own,
  times, days, hours, blank and TRUE items and groups by hand (Excel
  accepts what zcel writes for the names, times and days).
- **M** ~~Timelines: drawn, filtering by years, quarters, months or days.
  After slicers. Done as for slicers.~~ Done 2026-12-24
  (`zcel_core/src/book/timelines.rs` and `timeline_look.rs`,
  `zcel_io/src/package/timelines.rs`, `state/timelines.rs`,
  `workbook/timelines.rs`, `workbook/timeline_dialogs.rs`): a timeline
  has no filter of its own, it shows and sets its field's date filter in
  every connected PivotTable, as Excel's does, so either side follows the
  other in one undo step. Two files Excel made
  (`tools/oracle/windows/make-slicers.ps1`) are read with the days Excel
  reports, and those zcel writes, changed and new, were opened in Excel,
  which reported the same days and the same PivotTables (`-Read`);
  `zcel_io/tests/timelines.rs` holds it. The layout and the colours were
  measured in Excel's window. Opening a file with a frame zcel keeps and
  does not draw (a slicer of a data model, a diagram) says so again.
  The keys were read later the same day from an Excel that was posted
  them: Tab goes to Clear Filter, the time level, the periods and the next
  drawing; on a period the arrows, Home, End, Page Up and Page Down only
  move and Enter or Space chooses it; elsewhere the arrows move the
  timeline; Escape goes to the cells. On a sheet from right to left
  everything in it is mirrored, and the Left key goes on. Decisions: Shift
  with an arrow grows the run and Enter on the time level opens its menu,
  zcel's own (no modifier reached that Excel, and Enter showed nothing
  there); slicers follow a timeline at once, where Excel dims their items
  at the next refresh, since a filter already in force is what they show;
  the grips at the ends of the run show under the pointer. Excel makes no
  timeline of dates after 9997 and opens no file with bounds past 9998, so
  such dates take the timeline away at a refresh and the bounds are cut
  off in the file. Copied, cut, pasted and duplicated within its
  workbook as in Excel, which was asked over COM: a copy is one more
  timeline of the same cache with the next number in its name, and one
  cut and pasted is connected and chosen in as before
  (`state/copy_drawings.rs`, `Book::paste_timeline`, and
  `Book::paste_slicer`). Excel makes
  timelines for PivotTables only. Left: the workbook's own timeline
  styles, drawn as the first built-in one; copying a timeline as itself
  into another workbook; saving where it is scrolled to; timelines of a
  data model.
- **M** ~~Recommended PivotTables. Done when the first recommendation for
  a set of sources is Excel's.~~ Done 2026-12-24
  (`zcel_core/src/book/pivot_recommend.rs`, `state/pivot_recommend.rs`,
  `workbook/pivot_recommend.rs`): of 360 lists put to Excel, whose dialog
  was read over UI Automation as it has no API
  (`tools/oracle/windows/measure-recommended-pivots.ps1`), the first
  recommendation is Excel's for 348. Of those 333 went to make the rule
  (321 right, 22 of them repeats or nearly) and 27, ordinary lists of
  sales, staff, marks and the like, were kept out: 25 were right at the
  first try, and 27 after two corrections those brought. The whole list in
  its order is Excel's for only 213 (9 of the 27). A test holds these
  counts. The 12 whose first differs are 11 made-up lists of 20 and 50
  rows and one with a date and a name. Origin: the scores and the order
  of steps began from a published Microsoft patent, US 8,793,567 B2,
  which Google Patents lists as expired for fees; that is not a legal
  finding, and the project's owner should decide whether it matters
  before a release. Decisions: the previews wear the table style new
  tables get; over 20,000 rows only the table looked at is worked out.
  Left: Excel's second row field ("(+)"), the order after the first where
  sums, counts and averages mix, lists of over 1,000 rows.
- **M** ~~Refresh on open, and refreshing the classic layout. Done when
  Excel's classic tables refresh to Excel's cells.~~ Done 2026-12-23: 29
  classic tables and 8 with the row "Values" shown or not
  (`tools/oracle/windows/make-pivot-classic.ps1`) refresh to Excel's
  cells, and PivotTable Options sets both, refreshing on open, the
  buttons, the captions and several filters on a field. Decisions: a
  refresh on open is no step to undo and leaves the book as saved, as in
  Excel. zcel marks every cache it saves for Excel to refresh, its
  records being behind, so an extension of zcel's own says in the cache
  when that is not the user's option. Choosing the classic layout for a
  compact table makes it tabular (not compared with Excel). Left:
  dragging fields in the grid.

### 0.4-J. Formatting, styles and themes

Exit: Format Cells has no disabled control, and the Cell Styles and
Themes galleries apply what Excel's do.

- **L** ~~Cell Styles: the gallery with Excel's built-in styles (their
  formats as measured), New Cell Style, Modify, Merge Styles, Delete,
  and the Style dialog, through which the Normal style (the book's
  default font, `docs/limitations.md`) changes. Needs 0.4-B's styles.
  Done when applying each built-in style writes what Excel writes, and
  modifying a style restyles the cells that use it as Excel does.~~ Done
  2026-12-14: the 46 built-in styles come from a workbook Excel wrote
  (`tools/oracle/windows/make-cell-styles.ps1`, then
  `tools/cell_styles/generate.py`), and a book of them all saved by zcel
  has Excel's style records and is read by Excel as in those styles.
  What applying, changing, deleting and merging do to the cells was
  measured over COM; the gallery and the dialogs' words were read from
  Excel's. Left: changing the Normal style, the preview while pointing,
  remembering in the file that a built-in style was deleted.
- **M** ~~The rest of Format Cells, drawn: Center Across Selection, Fill,
  Justify Distributed, text direction, accounting underlines, sub- and
  superscript cells, fill effects (gradients), pattern fills, diagonal
  and inner borders, a date's locale, deleting a custom format; justified
  and distributed text spread and a double underline drawn as two
  lines. Needs 0.4-B. Done when each is written as Excel writes it and
  drawn within a pixel of Excel's cell (`Range.CopyPicture`).~~ Done
  2026-12-14, on screen and on paper, compared by eye beside Excel's PDF
  of the same workbook, not to the pixel. Left: Justify Distributed, a
  date's locale, the reading order drawn, vertical Justify and
  Distributed, pattern fills drawn as patterns, rotated text in the
  grid; More Colors is in the dialogs and not yet under the ribbon's
  colour menus.
- **M** ~~New Formatting Rule: one dialog making every rule kind, as
  Excel's, and a colour picker by value (More Colors) for the rule bar
  and Format Cells. Done when each kind it makes is what Excel's dialog
  makes.~~ Done 2026-12-23: the dialog
  (`zcel/src/workbook/conditional/rule_dialog.rs` and its `view.rs`)
  opens from New Rule, from More Rules of each of the five lists, and
  from the Rules Manager's New Rule and Edit Rule (as Edit Formatting
  Rule); the manager's Duplicate Rule works. It replaces the rule bar's
  editing of scales, bars and icon sets, which is gone; the bar still
  makes the quick highlight rules. Its colour lists end in More Colors,
  which Format Cells already had. The dialog's words, lists, access
  keys and sizes were read from Excel's through UI Automation, and the
  rule OK makes on the dialog as it opens, for the four rule types that
  need nothing typed, is the rule Excel's dialog made
  (`tools/oracle/windows/make-new-rules.ps1`, `new-rules.xlsx`; tests
  in `rule_dialog/tests.rs` and
  `rules_of_excels_new_rule_dialog_are_read_and_written_as_excel_wrote_them`
  in `zcel_io/tests/excel_oracle.rs`). A file with a rule of every kind
  the dialog makes, with and without a format, opens in Excel with no
  repair and each rule read as meant (`cf-new-rules.xlsx` of
  `write_files_for_excel`). Left: Excel's drop-down lists and reference
  boxes took nothing through UI Automation or MSAA, so what its dialog
  starts a 3-colour scale, a data bar and an icon set with, and its
  messages for a value it refuses, are from memory and not checked
  (`docs/limitations.md`); picking a cell for a value on the sheet; the
  icon gallery; where Excel puts a duplicated rule.
- **L** ~~Number formats of other languages: `[DBNum1]` to `[DBNum4]`
  numerals, eras and calendars (`ggg`, `e`, `B1`, `B2`, the Thai
  Buddhist year), the separators of a format's locale, and the locale
  lists of Format Cells. The engine part can start now. Done when the
  text Excel shows (`Range.Text`) for those formats over a set of values
  is zcel's.~~ Done 2026-12-24, the engine: `zcel_core/src/format.rs`
  with `format/numerals.rs` (the digits of 31 kinds and the spelling of
  the East Asian ones), `format/calendar.rs` (Japanese eras, the Hijri
  rule and the Um al-Qura table, measured day by day) and
  `format/locale_names.rs` (written by `tools/locale_names/generate.py`
  from Excel's answers: 430 language ids, their names as tags, and the
  Hijri names of each). `tools/oracle/windows/make-format-cases.ps1` asks
  Excel for `Range.Text` and `TEXT()` over the grids of
  `make-format-corpus.py`; the six families in
  `zcel_core/src/format/oracle/` hold about 64,000 answers, which
  `format/oracle_tests.rs` compares. What was measured: `[DBNum1]` to
  `[DBNum3]` work only with a Japanese, Chinese or Korean language;
  Excel drops `[DBNum4]` beside a language tag; the first byte of the
  tag is a kind of digits and overrides `[DBNum]`; a tag changes no
  separator (so there is nothing to do for "the separators of a format's
  locale"); a format has one language, the first section's; `b` is the
  Buddhist year only without a language tag. Known differences are
  counted in the tests and listed in `docs/limitations.md`. Left: the
  Locale and Calendar type lists of Format Cells; the calendars zcel
  does not have (Hebrew, Gregorian with other names, lunar, Saka,
  Persian), which show Gregorian dates as before; ~~TEXT with a text value
  under a text section.~~ Done 2026-12-24: TEXT shows text that is no
  number, and TRUE and FALSE, inside the format's text section
  (`NumberFormat::format_text`): the fourth section whatever it holds
  (`0;-0;0;"none"` gives none, an empty one nothing), or of fewer the
  last when it has an `@`; a format without one gives the text as it
  is. A number, or text that is one, under a format that is a text
  section alone comes back as General without what the section adds
  (`TEXT(12,"""ID ""@")` is 12), as Excel gives it. Measured over 30
  formats and five values in Excel 365 (in the tests of
  `zcel_core/src/format.rs` and `formula/eval.rs`). A cell still shows
  text as it is, whatever its format's text section says.
- **L** ~~Themes: the theme in the model; the Themes, Colors and Fonts
  lists with Excel's built-in themes (their colours and font names as
  measured, no Microsoft file copied). Done when applying each theme
  gives the theme part and the cell colours Excel gives.~~ Done
  2026-12-23, in part (the rest is the next item): a book has a theme
  (`zcel_core/src/theme.rs`: name, twelve colours, heading and body
  font, the name of its effects), read from the theme part and written
  into it (`zcel_io/src/theme.rs`). The 11 themes, 24 colour sets and 26
  font pairs installed with Excel were measured over COM
  (`tools/oracle/windows/make-themes.ps1` into `tools/themes/themes.tsv`,
  then `tools/themes/generate.py`). Applying one
  (`Book::apply_theme`, `book/theme.rs`; Page Layout > Themes, Colors,
  Fonts, `workbook/book_themes.rs`) re-resolves every colour that names
  a theme colour (cells, columns and rows, named and table styles,
  conditional formats, sparklines, sheet tabs, the built-in table,
  PivotTable and cell styles, new charts' series) and moves the fonts,
  as one undo step. Checked against Excel: `theme-src.xlsx` given Facet
  by zcel has the colours, fonts and colour and font schemes of Excel's
  `theme-facet.xlsx`, and given the Blue colours and Arial fonts those
  of `theme-parts.xlsx`
  (`a_theme_applied_gives_the_colours_fonts_and_theme_part_excel_gives`
  in `zcel_io/tests/excel_oracle.rs`; also `theme.rs` tests in
  `zcel_core`, `zcel_io` and `state/`). What zcel saves opens in Excel
  with no repair and Excel reads the theme's colours and fonts from it
  (`theme-facet.xlsx`, `theme-new-facet.xlsx`, `theme-new-parts.xlsx` of
  `write_files_for_excel`). Only Facet, Blue and Arial were compared
  cell by cell; the other themes are the same code over measured values.
  Decisions: the lists are menus of names with the current one ticked,
  not galleries of pictures; a font is taken for a theme font when its
  name is the theme's heading or body font, files' `scheme` flag not
  being in the model (changed the same day: see the next item).
- **M** Themes, the rest: ~~the Effects gallery and the rest of the theme
  part (a theme applied by zcel keeps the file's effects, its fonts for
  other scripts and writes no `panose`; Excel replaces all of it, which
  cannot be done without Excel's theme files)~~; ~~Customize Colors and
  Customize Fonts~~; ~~saving and opening `.thmx`~~; the 19 themes Excel's
  gallery fetches online (Banded to Wood Type), which were not installed
  to measure; ~~the `scheme` flag on fonts, so that a cell set by hand to
  the font the theme happens to use stays~~; ~~the default row height, which
  Excel changes with the body font (Arial 14.15, Trebuchet MS 14.6) and
  zcel leaves; galleries with colour swatches and font samples.~~
  Done 2026-12-23, the references: a font remembers the theme font a
  file named it by (`FontFamily::themed`, `ThemeFont` in
  `zcel_core/src/style.rs`, as `Color::themed` does for colours), read
  from and written as the font's `scheme`, the default font's too, and
  a new theme moves those fonts and no font by its name
  (`Retheme::family`). A save gives the writer each colour as a value of
  its own (`zcel_io/src/color_marks.rs`) in place of the map keyed by
  rgb, so a theme colour, another that shows the same and the same
  colour by value each come back as they were; colour filters name
  their theme colour themselves. Checked against Excel
  (`tools/oracle/windows/make-theme-refs.ps1`): `theme-refs.xlsx` saved
  by zcel, into the file and as a new one, is read by Excel with the
  `ThemeColor`, `TintAndShade` and `ThemeFont` of every cell, rule and
  tab as it wrote them, with no repair, and given Facet by zcel is
  Excel's `theme-refs-facet.xlsx`
  (`what_names_the_theme_is_told_from_what_equals_it` in
  `zcel_io/tests/excel_oracle.rs`; `color_marks` tests; `book/theme.rs`
  tests). Left: ~~the font lists have no Theme Fonts section, so nothing
  but a file or a cell style gives a cell a theme font; the runs of
  rich text keep their `scheme` as text of the file and are not moved
  by a theme~~ (both done 2026-12-24, below); a colour written by a step after the writer that is not
  a colour filter's (none known) would be read as the theme colour
  standing at its value.
  Measured 2026-12-24, the default row height: Excel's height of a row
  nobody resized under the body font of each of its 11 themes and 26
  font pairs, and under eight fonts at nine sizes
  (`tools/oracle/windows/measure-row-heights.ps1` into
  `tools/themes/row-heights.tsv`, on a screen of 168 dots per inch,
  where Calibri 11 is 34 pixels, 14.6 points). The running app already
  sizes such rows by the default font as it is drawn, at every render
  (`State::set_font_metrics`, `metrics::row_px`), so a theme's body font
  changes them; what `Book::apply_theme` leaves is the height in the
  model until a window draws. The rule (the em or the ascent, the
  descent, one pixel) gives Excel's pixels for 12 of the 19 measured
  body fonts whose metrics Windows gave (Arial, Calibri, Cambria,
  Candara, Constantia, Corbel, Garamond, Georgia, Rockwell, Times New
  Roman, Tw Cen MT, Century Schoolbook) and is short for the other
  seven: one pixel for Trebuchet MS, Century Gothic, Goudy Old Style and
  Palatino Linotype, two for Verdana and Franklin Gothic Book, four for
  Gill Sans MT; and at other sizes for Times New Roman and Trebuchet MS.
  Excel takes the height GDI gives the font at that pixel size, which
  for these fonts is not the design ascent and descent scaled. Not
  fixed: it needs GDI's text metrics, which the app does not read.
  Done 2026-12-24, the rule: it was found from those rows and 690 more
  (23 fonts at 30 sizes, `tools/themes/row-heights-by-size.tsv`, made by
  `measure-row-heights.ps1 -BySize`), with what Excel saves as
  `x14ac:dyDescent` telling the top of a row from its bottom. With the
  em, the ascent, the descent and the external leading in whole pixels
  as GDI gives them, the top is the em plus the smaller half of the
  leading less a pixel, or the ascent plus the larger half, whichever
  is taller; the bottom is the descent and as much again as the top is
  over the em; and a pixel for the gridline (`metrics::row_px`). GDI's
  numbers come from the font's own tables with no call to GDI: the
  `VDMX` row for the size where the font has one for Windows' character
  set and square pixels (Tahoma's is for another set and is not used),
  else the `OS/2` Windows ascent and descent scaled and rounded half
  up, and for the leading the `hhea` line gap less what the Windows
  metrics hold over the `hhea` ascender and descender
  (`zcel_io::LineTables`, read with ttf-parser where fontdb finds the
  family; `FontMetrics::from_tables`). The rule gives Excel's pixels for
  all 790 measured rows of the 23 fonts whose files Windows has
  (`a_row_of_every_measured_font_is_as_tall_as_excel_makes_it`, over
  `tools/themes/font-lines.tsv`, the numbers of those tables at the
  measured sizes). Rows a file gives a height keep it: only rows nobody
  sized follow the font, as before. Left: the eight fonts Office
  downloads on demand (Aptos, Aptos Narrow and Aptos Light among them)
  are not files Windows lists, so their tables were not read and their
  rows stay on the metrics the text system gives, which for Aptos Narrow
  11 is Excel's height; a font fontdb does not find (and every font in a
  test) is measured as before; Excel on a Mac was not measured.
  Done 2026-12-24, the galleries and the theme fonts: Page Layout >
  Themes, Colors and Fonts open galleries (`workbook/book_themes.rs`),
  laid out from Excel's own by UI Automation (four themes to a row with
  the name under each; a row of eight swatches and the name for each
  colour set, dark 2 and light 2 then the six accents; "Aa", the name
  and the heading and body fonts in themselves for each font pair, said
  to a screen reader in Excel's words, "Office, Heading Font: Aptos
  Display, Body Font: Aptos Narrow"), the current one marked and the
  keyboard starting on it. Customize Colors and Customize Fonts open
  Create New Theme Colors (the twelve colours with Excel's labels and
  access keys, a sample on the dark and the light ground, Name, Reset,
  Save) and Create New Theme Fonts (Heading font, Body font, a sample,
  Name, Save); Save gives the book's theme the set under its name as
  one undo step (`GridState::apply_custom_colors`,
  `apply_custom_fonts`), and the gallery lists it under Custom while
  the book is in it. The Font box of the Home tab and the Font page of
  Format Cells start with the theme's two fonts, "Calibri Light
  (Headings)" and "Calibri (Body)" as Excel lists them, which give a
  cell the theme font by reference (`GridState::set_theme_font`). The
  runs of rich text hold their `scheme` in the model (the run's
  `FontFamily`, no longer text kept from the file), so a theme moves
  the runs that name its fonts or its colours (`Retheme::rich`,
  undone with the rest) and a save, a new file too, writes the scheme
  from the model. Checked against Excel: `theme-runs-new.xlsx` and
  `theme-runs-facet.xlsx` of `write_files_for_excel` open with no
  repair, Excel reads the runs' fonts and theme colour as zcel wrote
  them, and Excel's own Ion moves the two runs that name a theme font
  and leaves the third (`make-theme-refs.ps1 -Runs`). Decisions: a
  custom set lives in the book's theme and nowhere else (Excel keeps
  them as files in the user's templates and lists them in every book;
  Save in Excel's dialogs was not pressed, as it writes such a file),
  so there is one at a time and choosing a built-in set drops it; a
  colour of Create New Theme Colors is chosen from the palette of the
  other dialogs with More Colors, whose first item gives back the
  colour the dialog opened with; a theme's picture has a band of its
  dark 2 where Excel has a picture of the theme's own; the galleries
  are panels like Cell Styles, with a Close button, and the menus by
  name remain for the menu bar and the command search. Left: Browse
  for Themes and Save Current Theme (`.thmx`); the Format Cells Font
  box says a theme font by its plain name until one is chosen from the
  list; the Theme Fonts of the Home tab are the first two items of its
  menu, without Excel's headings "Theme Fonts" and "All Fonts".
  Done 2026-12-24, the effects, the theme files and the sets a person
  keeps: what Excel writes into the theme part for each of its 15 sets
  of effects, 26 font pairs and 11 installed themes was measured
  (`tools/oracle/windows/make-theme-effects.ps1`, then
  `tools/themes/parts.py` into `zcel_io/src/theme/parts.tsv`). A set of
  effects changes the `a:fmtScheme` alone, its name and its content; a
  font pair changes the `a:fontScheme` with the fonts of other scripts; a
  theme replaces the whole part, `panose`, `a:objectDefaults` and the
  theme family included; `a:extraClrSchemeLst` was empty in every one.
  zcel does the same: `a_theme_applied_writes_the_whole_part_excel_writes`
  (`zcel_io/tests/themes.rs`) finds the part of a workbook given Facet
  equal to Excel's, character for character. The model has a theme's
  effects (`ThemeEffects` in `zcel_core/src/theme.rs`), and shapes in a
  theme style are drawn in their fills and lines (`EffectLooks`). Page
  Layout > Effects is a gallery of 14 sets, each drawn in itself. Browse
  for Themes reads a `.thmx` file or any Office document with a theme,
  its pictures too (`zcel_io/src/package/themes.rs`), and Save Current
  Theme writes one. Excel keeps a custom colour set as an `a:clrScheme`
  and a font pair as an `a:fontScheme` in a file named as the set, in
  `Document Themes` of the user's templates; zcel writes the same files
  into its own configuration folder and lists them under Custom in every
  workbook, with Apply, Edit and Delete (`book_themes/kept.rs`). Pointing
  at a cell of a gallery shows the sheet in it
  (`GridState::preview_theme`), which no save, recovery copy or other
  window sees. Checked in Excel 365
  (`make-theme-effects.ps1 -Check` over `write_files_for_excel` of
  `themes.rs`): a workbook in each of the 11 themes and 14 sets of
  effects opens with no repair in the theme's colours and fonts, and
  Excel's `ApplyTheme`, `ThemeColorScheme.Load` and
  `ThemeFontScheme.Load` take zcel's `.thmx`, colour and font files.
  Decisions: the measured format schemes are data Excel writes into every
  file, kept as text, without the pictures of Integral, Ion, Ion
  Boardroom, Organic and Grunge Texture, which are Microsoft's: a plain
  fill stands in for each, and Grunge Texture is left out; zcel never
  writes into Office's folders. Left: the themes Excel fetches online;
  the pictures of a theme's fills, and its shadows, glows and bevels,
  drawn; charts restyled by a new theme; the Normal style, changed from
  Cell Styles; the eight fonts Office fetches on demand.
- **M** ~~Custom table and PivotTable styles: New Table Style, Modify,
  Duplicate and Set as default. Done when they are written as Excel
  writes them.~~ Done 2026-12-23, but the PivotTable gallery: the
  workbook's styles are a model that can be changed
  (`zcel_core/src/book/table_style_edit.rs`: add, change with a rename
  that its tables and PivotTables follow, delete, the default of each
  kind, all undone with `Book::swap_table_styles`), each style for
  tables, PivotTables or both, as a file says. The file's `tableStyles`
  is written from the model (`with_table_styles` in
  `zcel_io/src/tables.rs`) in place of the copy of the file's own that
  the save carried: sorted by name, elements in Excel's order, their
  formats appended to the `dxfs`, with `defaultTableStyle` and
  `defaultPivotStyle`. The Table Style gallery has New Table Style and a
  menu on each style (Apply, Modify, Duplicate, Delete, Set As Default;
  `zcel/src/workbook/table_styles.rs`, `state/table_styles.rs`); a new
  table is in the default style. Measured over COM
  (`tools/oracle/windows/make-table-styles.ps1`): what `TableStyles.Add`,
  `Duplicate` and `Delete` do, the names Excel refuses, what a deleted
  style's tables and a deleted default become. Checked against Excel:
  `table-styles.xlsx` saved by zcel has Excel's `tableStyles` element
  for element, and Excel reads the styles, their elements' formats, the
  defaults and the table's style from zcel's save of it, from a new
  file and from one whose styles zcel renamed, added and deleted, with
  no repair (`the_workbooks_own_table_styles_are_read_and_written_as_excel_writes_them`
  and `table_styles_made_in_zcel_are_written_and_deleted_ones_are_gone`
  in `zcel_io/tests/excel_oracle.rs`). An element's format is saved as
  the file's own text of it (`TableStyleKept`, `kept_format`) until that
  element is changed, and a style's other attributes (Excel's
  `xr9:uid`) with it, so nothing an earlier save carried is dropped:
  `table-style-formats.xlsx`
  (`tools/oracle/windows/make-table-style-formats.ps1`: pattern fills by
  value and by theme, a gradient, a struck-through font in a tinted
  theme colour, six kinds of line with both inner ones, stripes two to
  four wide, for a table and for a PivotTable) saved into the file and
  as a new one has each `tableStyle` and `dxf` to the letter, and Excel
  reports every property of it as from its own file, with no repair
  (`a_table_styles_formats_are_saved_as_the_file_had_them`); a stripe
  with a size and an empty format opens in Excel too. An element takes
  no number format in Excel's object model. The PivotTable gallery has New
  PivotTable Style and the menu too, and a new PivotTable takes
  `Book::default_pivot_style` (0.4-I, 2026-12-23). Left:
  the dialog's words and refusals, which are from memory; pattern and gradient fills of an element, which are
  kept and neither drawn nor made; setting
  the lines between an element's cells; the ribbon's strip of styles
  shows the built-in ones and has no menu, which the gallery under it
  (Table Design > Table Styles, with a cell of a table selected) has.
  Fixed 2026-12-24: Format Cells opened on an element and closed with OK
  handed back the format as its pages told it from an empty one, which
  was never the format it was given: a fill by colour came back with a
  pattern and a second colour named, a font that said it was not bold
  lost that, and every line on the element's edges was lost, changed or
  not. So an element looked at and not changed stopped being "the one
  read from the file" and its pattern or gradient was saved as a plain
  fill. Format Cells now hands a table style what was changed and
  nothing else (`open_format_for_element`, `StylePatch::changed_by`),
  and OK with no change leaves the element and the file's text of it
  (`format_cells_closed_with_ok_and_nothing_changed_leaves_the_element`,
  `a_change_in_format_cells_keeps_what_was_not_changed`). The rule
  dialog of conditional formats lost a format's lines the same way and
  keeps them now
  (`format_cells_closed_with_ok_keeps_the_lines_of_a_rules_format`).
  Still not done: the dialog has not been compared with Excel's in the
  running app.

### 0.4-K. Less often met

Exit: every row of `docs/excel-gaps.md` is done, struck through or moved
under "Not planned" with its reason.

- **L** ~~Spelling (F7): cells, notes, text boxes and chart text checked,
  with Ignore, Change, Add to the custom dictionary and the language.
  Decide the checker and dictionary first: `spellbook` (MPL-2.0, which
  `deny.toml` allows) reads Hunspell dictionaries; a dictionary under a
  permissive licence (SCOWL's en_US) is shipped, others are the
  system's. Done when the words Excel's `CheckSpelling` flags in a
  sample are flagged.~~ Done 2026-12-24: the checker is
  `zcel_core/src/spelling.rs` over `spellbook` and SCOWL's en_US
  (`assets/dictionaries`), a run over a sheet is
  `zcel/src/state/spelling.rs`, the dialog `workbook/spelling.rs` and the
  dictionaries of the system and the user's `workbook/dictionaries.rs`.
  What Excel's dialog stops at in 244 texts, read by
  `tools/oracle/windows/spelling.ps1`, is held by
  `stops_where_excel_does`; that a change is one step to undo by
  `a_change_is_one_step_to_undo` and
  `change_all_is_one_step_and_goes_by_capitals`; the dialog by the tests
  of `workbook/spelling.rs`. Left: captions of form controls, several
  custom dictionaries, and what Excel does with a word typed over the
  wrong one that is itself unknown, which was not measured.
- **L** ~~Workbook links: the Workbook Links pane (update from the source
  file, change source, open source, break link), the prompt to update on
  opening, and references typed to another open book, which zcel cannot
  make now (`docs/limitations.md`). Done when updating from Excel's
  linked pair gives Excel's values and links made in zcel work in Excel.~~
  Done 2026-12-24: a cell holds the whole path of the workbook it reads
  and a file numbers them (`zcel_core/src/book/external.rs`,
  `zcel_io/src/package/links.rs`); the window shows an open workbook by
  its file name and reads the sources (`zcel/src/state/book_links.rs`,
  `workbook/workbook_links.rs`). `crates/zcel_io/tests/links.rs` updates,
  changes and breaks the links of a pair Excel made
  (`make-links.ps1`) and compares every cell with what Excel made of it;
  `check-links.ps1` has Excel open and update what zcel wrote.
  Decided: Break Links and Change Source are one undo step each, so
  zcel does not ask before breaking, where Excel does because it cannot
  undo it; a file that says to update always waits for a press in a bar,
  since its author wrote that; the path of a link is looked up only once
  the person asks. Left: cells pointed at in another window while
  typing, links to a workbook not saved yet, links that follow a source
  saved under another name, and `SUMIF` and its like on an open source.
  Reviewed 2026-12-24, for what a hostile file could do first. Fixed: a
  path on another computer, a link's second place among them, is touched
  only after a question that names the computer, and an answer is about the
  workbook that asked (`workbook/link_sources.rs`); what a path leads to is
  told from its text (`package/links/reach.rs`), and devices, pipes,
  streams and links on the disk that lead away are refused; a source is
  read in the background, one at a time, up to 1 GB, and can be stopped;
  many links or formulas over whole sheets no longer take time by their
  product; numbers are kept right in tables' columns, controls and linked
  objects; a DDE or OLE link's value is kept. Excel opened what zcel saved
  with links kept, broken and changed, without repair, and gave the same
  formulas. Pictures a workbook links to had the same review
  (`linked.rs`). Left: conditional formats, validation lists and OLE and
  DDE links are held by tests on made parts only, as Excel would not make
  them over COM; symbolic links to another computer are tested on their
  text only, where the person may not make one; ~~a mapped network drive
  counts as this computer~~ (2026-12-25: it is asked about like a server,
  and pictures linked to it are not read, unless the workbook is on the
  same drive; Windows is asked what a letter stands for through `winsafe`;
  a path that names no drive is taken on the one zcel is in, `rooted`);
  and a copy of a linked picture in another
  workbook was not looked at: it may hold the picture itself.
- **M** ~~Notes on the sheet: Show/Hide Note, Show All Notes, boxes moved
  and resized, Convert to Comments. Done when moved boxes are written as
  Excel writes them.~~ Done 2026-12-23: the commands are in
  `zcel/src/state/notes.rs` and in Review > Notes, the cell menu and the
  Insert menu; a shown box is dragged and sized in `workbook/notes.rs`.
  A new box goes where Excel puts one, and Show All Notes is every
  sheet's, both measured over COM. Held by the tests of those modules and
  `a_box_moved_in_zcel_is_written_where_it_was_put`; Convert to Comments
  was not compared with Excel.
- **M** ~~AutoCorrect and AutoFormat as you type: Excel's replacement list
  and options, links made from addresses, formats and formulas extended
  down a list and a table. Done when typing Excel's cases gives Excel's
  cells.~~ Done 2026-12-24: the rules are in `zcel_core/src/autocorrect.rs`
  and `book/extend.rs`, measured by typing into Excel, and are applied in
  `zcel/src/state/autocorrect.rs`. Options > Proofing opens the dialog
  (`workbook/autocorrect.rs`), where the user adds words of their own.
  The tests of those modules type Excel's cases. Excel's list of
  replacements is Microsoft's and is not in the repository; zcel has a
  short one of its own. Left: the correction of a word typed with Caps
  Lock on, and the exceptions a user can edit.
- **S** ~~Templates: saving `.xltx` and `.xltm`, and a new book from a
  template file. Done when Excel opens them as templates.~~ Done
  2026-12-23: Save As has both types and goes to Custom Office Templates,
  New lists that folder and opens any other template file, and a template
  opened from outside starts a new workbook (`workbook/templates.rs`,
  `zcel_io`'s `Format::Xltx` and `Xltm`). Held by
  `zcel_io/tests/templates.rs` and the tests of the backstage and
  `document.rs`.
- **S** ~~Document properties edited in the backstage's Info, and
  `app.xml`'s sheet list and the modified date updated on save. After
  F2's backstage.~~ Done 2026-12-23: `zcel_core/src/properties.rs`,
  `zcel_io/src/package/properties.rs` and `backstage/info.rs`. The list
  of sheets and names is Excel's for each fixture Excel wrote
  (`zcel_io/tests/properties.rs`). An edit is an undo step, as every
  change to a workbook is here, though not in Excel. The mark of Mark as
  Final is read and written too, ready for the command below.
- **S** ~~Workbook Statistics. Done when its counts are Excel's for the
  corpus.~~ Done 2026-12-23: `zcel_core/src/book/statistics.rs` counts
  and `workbook/statistics.rs` shows. Held by
  `zcel_io/tests/workbook_statistics.rs`, against what Excel's dialog
  said of every visible sheet of the corpus and of the oracle's fixtures
  (`tools/oracle/windows/workbook-statistics.ps1`).
- **M** ~~Check Accessibility: Excel's rules, the pane with fixes, alt text
  edited for every object. After F2's panes.~~ Done 2026-12-24: the rules
  are in `zcel_core/src/book/accessibility.rs`, each as Excel's checker
  answered for a workbook of cases, which that module's tests hold. The
  pane and the Alt Text pane are in `workbook/access_pane.rs`; a fix is
  one undo step. `zcel_io/tests/checks.rs` holds the text and the mark of
  decorative objects through a save, in objects the file had and in new
  ones. Left: the Accessibility item of the status bar.
- **M** ~~Check Performance: the cells formatted past the used range found
  and cleared, as Excel's pane does.~~ Done 2026-12-24:
  `zcel_core/src/book/excess.rs` finds and clears what Excel's pane did in
  the cases measured, held by its tests and by
  `cleared_formatting_is_not_in_the_file`; the pane is
  `workbook/performance_pane.rs`. Clearing is one undo step here, though
  not in Excel. Since the same day it reads the workbook off the UI
  thread.
- Decided 2026-12-24, with those: circular references follow what a
  formula reads as it is worked out (`book/value_reads.rs`, against
  `tools/oracle/windows/circular.ps1`'s answers in
  `zcel_core/tests/circular_oracle.rs`); a number typed into a percentage
  gets its sign (`state/autocorrect.rs`); and a workbook marked as final
  has Calculate Now and Save disabled and says Read-Only in the title bar.
- Reviewed 2026-12-24 (branch `04k/backstage-review`), all of the
  backstage items above and the Office Clipboard. What was wrong is in the
  changelog. What was decided: removing personal information, and the
  parts of what was deleted, is done to the finished package
  (`zcel_io/src/package/privacy.rs`), so that every save goes through it;
  a command Excel runs on a group runs on every sheet of it
  (`over_group`), and one it greys is refused; a window restored from a
  recovery copy takes the copy over (`Workbook::keep_recovered`). Runs of
  entries over two sheets, with iterations, are held against Excel by
  `tools/oracle/windows/circular-runs.ps1`, and
  `nothing_on_the_ribbon_changes_a_final_workbook` tries every kind of
  command on a final workbook.
- **M** ~~Mark as Final, Inspect Document and Check Compatibility, in the
  backstage. After F2.~~ Done 2026-12-24: the mark is put on, enforced
  and taken off in `zcel/src/state/final_mark.rs`, with a bar above the
  sheet (`workbook/final_mark.rs`). `zcel_core/src/book/inspect.rs` finds
  what a reader does not see and `state/inspect.rs` removes what Excel
  removes; `zcel_core/src/book/compatibility.rs` lists what earlier
  versions lose, with the versions and counts Excel's checker gave of a
  workbook with one of each feature. Held by the tests of those modules
  and `what_the_inspector_removes_is_not_saved`. What differs is in
  `docs/limitations.md`.
- **L** ~~The Analysis ToolPak: Descriptive Statistics, Histogram,
  Regression, the ANOVAs, the t, F and z tests, Correlation, Covariance,
  Exponential Smoothing, Moving Average, Rank and Percentile, Sampling,
  Random Number Generation and Fourier Analysis, each writing Excel's
  table. An add-in shipped with Excel and off by default; offered the
  same way. Done when each tool's output matches Excel's for the same
  input (random numbers excepted).~~ Done 2026-12-24: Data > Analyze >
  Data Analysis lists the 19 tools, and each has a dialog that writes to
  a range (asking before it writes over something), a new sheet or a new
  workbook, as one undo step. The tools are `zcel_core/src/toolpak.rs`
  and the files under it, the writing `zcel/src/state/toolpak.rs`, the
  dialogs `zcel/src/workbook/toolpak.rs`. What Excel's own tools wrote
  for 236 inputs (`tools/oracle/windows/toolpak.ps1`) is replayed by
  `tools_write_what_excels_write`, random numbers with a seed among them;
  the tests of the other two files hold the rest. The button is always
  there, not off at first, for zcel has no add-ins to turn on. The
  dialogs' labels and access keys are those in the dialog tables of
  Excel's add-in file, read 2026-12-25 without a dialog shown; a review
  that day added 54 inputs at the edges to the 236. Later that day the
  tools were moved off the window's thread: they run on a copy of the
  book (`ToolJob`), `workbook/working.rs` shows how far they are with a
  Stop, and what they made is one undo step when it ends. A book changed
  meanwhile has the tool run again. The caps are `MOST_WRITTEN` and
  `MOST_READ` in `toolpak.rs`.
- **XL** ~~Solver: the model (objective, variables, constraints, integer
  and binary), Simplex LP, GRG Nonlinear and Evolutionary, the answer,
  sensitivity and limits reports, and the model kept in the sheet's
  hidden names as Excel keeps it. Split before starting: **L** the model
  and Simplex LP, **L** GRG Nonlinear, **M** Evolutionary and reports.
  Done when Excel's Solver models in the corpus solve to its answers.~~
  Done 2026-12-24 but for what is left below. The model is read from and
  written to the hidden names in `zcel_core/src/book/solver.rs`, the
  engines are in `zcel_core/src/solver/`, own code without a dependency,
  the reports in `book/solver/report.rs` and Save Model's cells in
  `book/solver/cells.rs`; the dialogs are in
  `zcel/src/workbook/solver.rs`. `tests/solver_oracle.rs` holds 44 models
  to what Excel's add-in answered (`tools/oracle/windows/make-solver.ps1`)
  and `zcel_io/tests/solver.rs` a file of Excel's to a round trip, whose
  result Excel's add-in read and solved. The last nine of the 44 were
  added when the engines were done and none was changed for them: all
  reach Excel's optimum and one ends with another message. Left: the
  Limits, Feasibility, Linearity and Population reports; Show Iteration
  Results; the question at a limit; the dialogs, their access keys and
  the Sensitivity report read from Excel, whose add-in shows them only on
  the desktop; names Excel leaves out of a file, of which only
  `solver_neg` was measured. Later, 2026-12-25: the messages were
  measured on 148 more models, now in the case file. Require Bounds
  asks for bounds in every Evolutionary model; a constraint compared with
  text or TRUE ends in message 19 and such a bound is no bound; without
  their names the integer tolerance is 0 and the derivatives forward,
  whatever the reports say; and with forward derivatives GRG has only
  converged where nothing holds the optimum.
- **L** ~~Saving as `.xlsb`. Done when Excel opens zcel's `.xlsb` of the
  corpus without repair.~~ Done 2026-12-24: `binary/xlsb/write.rs` and
  the files under it write BIFF12 from the `.xlsx` package a save makes,
  with formulas as Excel's own tokens. Excel 365 opened, without repair,
  the `.xlsb` of all 53 workbooks of the corpus and the twins and of 164
  other fixtures, and read the same values, formulas and formats; zcel
  reads the 53 back without a difference
  (`save_xlsb.rs`), and the tokens equal those Excel saved for the
  samples in `tests/fixtures/tokens`. A book of 500,000 cells is written
  in 4.4 s, against 2.9 s as `.xlsx`, and needs no more memory at its
  peak. Decided: zcel asks before it saves when the file leaves
  something out, which Excel, leaving nothing out, never does. Left, and
  said before saving: PivotTables, slicers and timelines, data
  connections, scenarios, custom views, remembered sorts, embedded
  objects, links to other programs, pictures and data types in cells,
  phonetic guides, sheets of macros and dialogs. Done 2026-12-27:
  PivotTables with their caches and records, formulas of fields and items
  and charts, read and written. zcel's reading of 403 files Excel saved in
  both formats is alike in both but for three, of which Excel itself kept
  other things in each; Excel opened zcel's `.xlsb` of the 403 without
  repair, and over COM read the fields, items, options and values of a
  sample of them as in the `.xlsx`, before and after a refresh
  (`tests/xlsb_pivots.rs`, `make-xlsb-pivots.ps1`). Decided: a table with
  anything the writer does not know is left out whole and named, since
  Excel repairs what it cannot follow. Slicers and timelines with their
  styles are read and written too, 9 workbooks alike in both directions,
  and over COM as in the `.xlsx`; those of a table that is left out go
  with it, out of the drawing too (`tests/xlsb_slicers.rs`). Scenarios
  and remembered sorts are written in the records Excel writes, byte for
  byte (`tests/xlsb_sorts.rs`, `make-xlsb-sorts.ps1`). Left: PivotTables
  of a cube or a Data Model, the Data Model's own connections but for those
  to cells, and the sort the AutoFilter of a sheet remembers, which zcel's
  `.xlsx` loses as well. Read a second time the same day, and
  fixed: records nested without end overflowed the stack; names a
  formula lists, records several caches share and caches and sheets the
  workbook names over and over are read once or come out of a room of the
  whole file; a scenario without a comment was lost; a PivotChart whose
  table has a `!` in its name became a plain one without a word. Of
  scenarios, Excel cuts values after 255 letters and refuses more than 32
  cells, in `.xlsx` too; it takes names and comments of any length.
  Phonetic guides of cells, notes and sheets, custom views of worksheets
  and chart sheets, and what a sheet remembers of Data > Consolidate,
  which was lost without a word, are read and written since the same day
  (`tests/xlsb_sheets.rs`, `make-xlsb-sheets.ps1`), alike from both
  formats Excel saved, and Excel says the same of what zcel wrote. Excel
  itself reads from the wrong bit whether a consolidation is linked; zcel
  sets both, so that Excel gets it right. Opening the `.xlsb` and the
  `.xlsx` of the same 987 workbooks in Excel and comparing the values it
  shows found two more faults, both fixed: the mark of a text that a filter
  compares by order was missing, so Excel filtered PivotTables wrongly
  when it refreshed them, and it took no value of a data table that was
  not written as a formula's result is. Data connections of databases,
  web pages and texts, query tables and the PivotTables of a connection
  are read and written since then too (`make-xlsb-connections.ps1`), alike
  from both formats, and as Excel saves them again. The numbers the format
  has for code pages of a text are in no specification; they were read
  from what Excel saves for each. Decided: a connection of which something
  is not known is left out whole and named, with the query tables and
  PivotTables that hang on it. Excel drops the guides of notes
  when it opens a file of either format.
- **L** ~~Saving as `.ods`. Done when Excel opens zcel's `.ods` of the
  corpus without repair.~~ Done 2026-12-24: `binary/ods/write.rs` and
  the files under it write the format from the same package, in the
  words Excel uses for it. Excel 365 opened the `.ods` of the corpus,
  the twins and the other fixtures without repair, but for those with a
  password, which the format refuses there as in Excel; `save_ods.rs`
  lists what does not come back. The 500,000 cells take 5.9 s and no
  more memory than an `.xlsx`. Decided: saving in place asks each time,
  in Excel's words; Save As asks only when something is left out, and
  says what. Left, and mostly beyond Excel's own `.ods` too:
  form controls, PivotTables, sparklines, links to other files, macros
  and the rest listed in `docs/limitations.md`; LibreOffice shows
  `#NAME?` for a name of another sheet used in a formula. Reviewed
  2026-12-25 with the `.ods` reader and the `.xlsb` writer. Fixed: line
  breaks and control characters in attributes (`model::attr`); the
  question now names what `docs/limitations.md` listed and the writer
  dropped unsaid (`unsaid` in `ods/write.rs`, held by
  `each_thing_left_out_has_its_words`); in the reader, names, styles, conditional formats, a
  chart's own data and nested functions that a file could multiply into
  hours or gigabytes (`tests/ods.rs`). Second pass, 2026-12-25: the
  reader's work and memory are bounded for the whole file, not for each
  refill; the `.xlsb` holds `fileSharing`, the workbook's flags and what a
  name is besides its formula, in the records Excel 365 writes
  (`tests/save_xlsb.rs`); a chart series reading a name is written in the
  `.ods` with its cells or its values; the questions name the rest.
  Phonetic guides in notes of an `.xlsb` are kept since 2026-12-27.
  Shapes and pictures: done 2026-12-27. `ods/write/shapes.rs` writes
  shapes, text boxes, connectors, groups and the looks of pictures;
  `ods/shapes.rs` and `ods/outline.rs` read them. Excel 365 was asked
  first what it keeps of its own `.ods`: all of these but the links of
  shapes, their glows and the like, vertical text and hidden shapes, and
  every preset but the rectangle comes back to it as a freeform. zcel says
  which preset a shape is, in LibreOffice's words (`ooxml-star5`), beside
  the path Excel draws, so that a file of zcel's has its presets again.
  The formulas of paths are worked out once, for the size the shape has.
  Excel opened zcel's files of 13 fixtures with shapes, WordArt, equations
  and pictures, and files made again of Excel's, without repair.
  Decided: a gradient's strength is read and written as its transparency,
  as Excel does and the standard does not; where a file is LibreOffice's,
  zcel reads what Excel passes over (gradients of several colours, blurred
  shadows, hatches, hidden shapes, sizes of arrowheads). Tests:
  `ods_shapes.rs` compares the shapes of `shapes.xlsx` and the
  pictures of `pictures.xlsx` with what comes back from zcel's `.ods` and
  from Excel's (`make-ods-drawings.ps1`), reads shapes written in
  LibreOffice's way by hand, and files made to ask for more than there is.
  Links on empty cells and pictures behind a sheet's cells are written
  and read too; Excel reads the first and writes the second, so each has
  its form. Decided: what Excel's own `.ods` does not hold stays out and
  named: screen tips, pictures in headers, the company and the manager,
  split panes, patterns and gradients of cells, links of shapes.
  LibreOffice itself was not at hand to open zcel's files. Left: shapes
  that LibreOffice has and Excel does not are freeforms; the text on a
  line.
  A second reading, 2026-12-27, held the reader to LibreOffice's published
  source, since the program was not at hand. Fixed: what LibreOffice says in
  words of its own (whole paths with arcs, paths shaded lighter or darker,
  boxes for parts of a path, hidden shapes) was passed over, as were the
  cells a drawing sizes with; ellipses that end at an angle ended a little
  off. The writer gives end cells, puts what does not move with the cells
  into `table:shapes`, and names what it leaves out. Excel does not read end
  cells; it does read `table:shapes`. Its reading of a path stops the
  sheet's drawings at a command it does not know, so zcel keeps shades and
  arcs out of `draw:enhanced-path`. Excel leaves out a pie without a second
  axis, which every pie of zcel's was.
  Charts: done 2026-12-27. `ods/write/chart.rs` and `ods/chart.rs`, with
  the files under them, write and read the looks, labels, points,
  trendlines, error bars, axes and places of charts and how those in three
  dimensions stand. `make-ods-charts.ps1` had Excel 365 save 43 charts as
  `.ods` and read them again; each is written in Excel's form where it has
  one, and else in LibreOffice's (its published source was read; the
  program was not at hand). `ods_charts.rs` compares the charts of 17
  workbooks before and after, and holds that each difference is named in
  the question and nothing else is; it also holds zcel's reading of Excel's
  file against Excel's own. Excel opened zcel's `.ods` of eleven workbooks of
  charts and gave back what it gives of its own. Decided: where Excel and
  the standard disagree zcel writes what Excel reads (bubbles, filled
  radars, angles of pies) and reads by the program the file names. The
  first slice: OpenDocument counts from the right against the clock, with 90
  at the top, and so does LibreOffice; Excel writes and reads the same
  attribute counted from the top. An angle with its unit (`90deg`) is the
  top for both, and is what zcel writes for a pie that starts there.
  Read a second time 2026-12-28, with 40 workbooks and 45 more charts of
  Excel's (`make-ods-charts-more.ps1`): an `.xlsx` made from an `.ods` with
  columns and dots, or a ring and dots, in one chart was one Excel refuses;
  slices beside other series went missing in Excel. A chart saved as `.ods`
  is held to stay as it is when it is saved again, as `.ods` or as `.xlsx`.
  No form of a pie's angle was found that Excel and LibreOffice both read
  right: LibreOffice reads the angle of the plot area alone, and so does
  Excel, whatever the chart or the series says. Left: callouts and
  labels from cells have forms in LibreOffice that Excel does not read.
- **XL** Saving as `.xls` (BIFF8 in a compound file), split 2026-12-27 as
  below. In each stage what the file does not hold yet is named in the
  question zcel asks before it saves, as for `.xlsb` and `.ods`, and the
  Compatibility Checker stays where a format's limits are listed first.
  - **L** ~~(a) The compound file, the workbook and its sheets: values, text
    with several fonts, fonts, number formats, fills, borders and
    alignment with the 56 colours and the exact ones beside them, named
    styles, widths, heights, outlines, merged cells, panes and views,
    names, links to other workbooks, formulas and arrays with their
    results. Done when Excel opens zcel's `.xls` of the corpus without
    repair and reads the same values, formulas and formats as from the
    `.xlsx`, zcel's own reader brings them back, and cells past row
    65,536 or column IV and formulas the format has no tokens for become
    what Excel makes of them, and are named.~~ Done 2026-12-27:
    `binary/xls/write.rs` and the files under it write BIFF8 from the
    `.xlsx` package a save makes. Excel 365 opened, without repair, the
    `.xls` of the 53 workbooks of the corpus and the twins and of all
    other fixtures (548 files), and saved the 53 as `.xlsx` with the same
    values, formulas and formats but for what `LOSSES` in `save_xls.rs`
    lists, which zcel's reader finds too. Decided: a password to open is
    refused, not left out; the exact colors are in the records Excel 2007
    added beside the 56; WRITEACCESS is blank. Left: the color of a theme
    in part of a cell's text is written as the color; a file written on
    a screen of another scale gets that Excel's own default row height.
  - **L** ~~(b) Hyperlinks, notes, validation, conditional formats, the
    AutoFilter, page setup, protection, ignored errors, watches and
    document properties. Done when Excel and zcel's reader find each as
    in the `.xlsx`, or the question names it. The format is offered in
    Save As with this stage.~~ Done 2026-12-27: `write/rules.rs`,
    `filter.rs`, `objects.rs`, `page.rs` and `about.rs`, held by
    `save_xls.rs`. Left, and named: rules that read other sheets, which
    Excel drops too, and the passwords of protection, whose newer hash
    the format has no room for. A filter by groups of dates is lost
    before this writer sees it, as in a save as `.xlsx`.
  - **L** ~~(c) Pictures and shapes, with their text. Done when Excel shows
    those of the corpus at the same place and size and with the same look,
    as far as a drawing of Excel 2003 can have it.~~ Done 2026-12-27, and
    read as well, which they were not: `binary/xls/drawings.rs` and
    `write/shapes.rs`, held by `tests/xls_drawings.rs`. A shape is written
    twice, as Excel does it: in the properties of Excel 2003 and, beside
    them, as the XML of the `.xlsx`, which Excel 2007 and later read.
    Excel 365 listed the same objects, places, forms, colors, texts, links
    and joints in the `.xls` as in the `.xlsx` of 183 forms, the corpus and
    our picture fixtures, with their effects. Left, and named: SmartArt,
    ink, pictures that are only a link to a file, the picture behind a
    sheet and those in headers and footers. Of an Excel 5.0 or 95 file
    pictures and shapes are not read. A form with no older name and no XML
    beside it is read as a drawn outline.
  - **L** (d) ~~Charts, on sheets and as sheets, by the chart records of
    Excel 2003. Done when Excel reads back the same kinds, series, axes
    and titles from the corpus's charts.~~ Done 2026-12-28, but for what
    is under "Left".
    - ~~Reading.~~ Done 2026-12-27: `binary/xls/charts.rs` makes the chart
      part of the `.xlsx` from the records, held by `tests/xls_charts.rs`
      against the `.xlsx` Excel wrote of the same charts. The looks are
      those of the XML Excel 2007 and later put beside the older records,
      if its checksum (`chart_sums.rs`) says that it is still theirs.
      Left, and named: pictures and patterns that fill parts of a chart,
      and shapes drawn inside one. Of an Excel 5.0 or 95 file charts are
      not read.
    - ~~Writing.~~ Done 2026-12-28: `binary/xls/write/charts.rs` makes the
      records from the chart's part, and puts the XML of looks and texts
      beside them as Excel 2007 and later do. Excel takes that XML only
      with the right checksum over the older records, texts included
      (`chart_sums.rs`, held to Excel's numbers). `xls_charts.rs` saves
      every chart fixture and reads it again; Excel 365 opened them all
      and read the same kinds, series, axes, titles, legends, labels and
      looks as from the `.xls` it saves itself.
      Left, and named: the kinds of Excel 2016 and later (Excel leaves
      them out too), pictures that fill parts, shapes drawn in a chart,
      rounded corners, labels read from cells, series that are filtered
      out, axes that cross at the least value, titles past 255 letters and
      points past the 32,000th. Since the second reading of 2026-12-28,
      which compared the pictures Excel exports of 161 such charts with
      those of the `.xlsx`, and where they differed with those of the
      `.xls` Excel saves itself, also: side walls that look other than the
      back one, and the page setup of a chart among cells. What charts take
      of a file is held to 128 MB. A PivotChart becomes a chart of its cells
      until PivotTables are written (e), its names on one level.
  - **L** (e) ~~Tables, form controls and macros.~~ Done 2026-12-28;
    PivotTables with their caches are left. Done when Excel lists each
    again.
    - ~~Macros.~~ Done 2026-12-28: the VBA project goes byte by byte
      between the storage in an `.xls` and `vbaProject.bin`, with its
      first kind of signature (`save_xls.rs`). It is never run, so that
      macros run after a save was not tried.
    - ~~Form controls.~~ Done 2026-12-28: `binary/xls/controls.rs` and
      `write/controls.rs`, held to Excel's `controls.xls` and its twin by
      `xls_controls.rs`. Excel lists every control the same as in the
      file it saved.
    - ~~Tables.~~ Done 2026-12-28: `binary/xls/tables.rs` and
      `write/tables.rs`, held to Excel's `tables.xls` and its twin by
      `xls_tables.rs`. Excel lists the tables, totals, filters and styles
      the same as in the file it saved. Left, and named: tables of
      SharePoint and XML maps, alternative texts, and sorts of a sheet.
    - PivotTables with their caches. The cells stay as plain ones and the
      question before the save names them; the four steps are only of use
      together, since what is read and not written is still lost in a save
      in place. What Excel 365's own files have (looked at on 2026-12-28,
      with no code written yet):
      - **M** (e1) The caches, there and back. Each is a stream
        `_SX_DB_CUR/0001` and on: `SXDB` (`00C6`), `SXDBEX` (`0122`), for
        each field `SXFDB` (`00C7`), `01BB` and its shared items (`00CD`
        for texts), then for each row the places of those in one `SXDBB`
        (`00C8`), a byte each, and the numbers that are not shared as
        `SXNUM` (`00C9`), and `EOF`. The workbook's own records name the
        stream (`00D5`), the kind of source (`00E3`) and the source
        (`DCONREF`, `0051`). Several PivotTables share one cache.
      - **L** (e2) The views, there and back: `SXVIEW` (`00B0`) with its
        cells, for each field `SXVD`, its `SXVI`s and `SXVDEX` (`00B1`,
        `00B2`, `0100`), the fields on rows and columns (`SXIVD`, `00B4`),
        `SXPI`, the values (`SXDI`, `00C5`), the lines (`SXLI`, `00B5`, in
        which a line says how many items it has of the one before), `SXEX`
        (`00F1`), formats (`00FB`, `00F0`, `00F2`) and `0802` and `0810`.
      - **M** (e3) What came after Excel 2003 is in `SXADDL` (`0864`), a
        class and a kind in the sixth and seventh byte, for the cache in
        the workbook's records and for the view after its own: the version,
        the names of the fields, the style, and filters.
      - **S** (e4) PivotCharts: `0858` at the start of the chart names the
        PivotTable by file, sheet and name, `[book.xls]Sheet!PivotTable1`,
        with the file's name of the time. Until then they are charts of
        their cells.
      The model of `xl/pivotTables` and `xl/pivotCache` from records is in
      `binary/xlsb/pivots.rs` and `binary/xlsb/write/pivots.rs` (3,200
      lines), which these can be held against.
- **L** ~~Picture adjustments: Remove Background, Corrections, Color,
  Artistic Effects and Transparency. Done when Excel reads back each
  setting as made.~~ Done 2026-12-25, but for what is under "Left".
  - As Excel 365 does: brightness and contrast, sharpen and soften,
    saturation, temperature and Blur are baked into a new image, with the
    image that was kept beside it and the list of what was done
    (`a14:imgProps`, relationship `hdphoto`). The model is
    `zcel_core/src/shape/adjust.rs` (`PictureEffect`, in
    `PictureFill::effects`), the image `zcel_io/src/raster/adjust.rs`, the
    file `zcel_io/src/package/drawings/adjust.rs` (`shapes::adjusting`,
    `restoring`), the state `begin_effects`, `begin_reset` and
    `end_pictures` in `state/pictures.rs`.
  - The curves were fitted to images Excel made; Excel's workbook
    `picture-adjustments.xlsx` holds them (`make-adjustments.ps1`).
    `zcel_io/tests/picture_adjust.rs` asks of every setting there that the
    lights be within 0.7 of 255 on the whole and all but one in a thousand
    within 5. `check-adjustments.ps1` has Excel read each setting back from
    a file zcel wrote.
  - Reset Picture brings the first image back, also one Excel kept as
    JPEG XR (read by the crate `jpeg-xr`; zcel writes none).
  - The crate `jpeg-xr` is pinned at 0.1.0, which was read in full on
    2026-12-25 before it was taken: 2750 lines of safe Rust with no
    dependency, no build script and no access to files or the network,
    the same as its repository at the tag. It reads both of Excel's images
    in the fixture exactly as Windows' own decoder does. An image may have
    50 million dots and 250 million samples (`JPEG_XR` in
    `raster/adjust.rs`), a gigabyte while it is read, and is read on a
    guarded thread (`raster/guard.rs`). `raster/adjust/hostile.rs` gives
    it Excel's images cut short at every length and with bytes changed,
    sizes no file holds, and noise. A later version is to be read again
    before the pin moves.
  - Decided: the image that was is kept as the PNG or JPEG it is, which
    Excel reads, since there is no encoder of JPEG XR to be had without
    unsafe code. There is no cache of images made: each is in its drawing,
    so that nothing is made again to draw, undo or save.
    The Format Picture pane sets the same effects by numbers.
    `ShapeEdit::Light` still writes `a:lum`, which is what Excel's own
    `PictureFormat.Brightness` writes; Corrections take it off.
  - Left: Remove Background (what Excel removed is kept; a way of our own to
    find the subject would have to be good first), the 21 other Artistic
    Effects (Cutout, Film Grain, Glow Diffused, Glow Edges, Marker, Paint
    Brush, Pencil Grayscale and Photocopy were compared with medians,
    Gaussians and functions of a dot's own light, and none came near; the
    others were not tried), and the presets in the Format Picture pane.
- **L** ~~Equations: OMML in text boxes drawn, and typed in linear form.
  Needs shapes drawn.~~ Done 2026-12-25, but for what is under "Left".
  - Kept: an equation in a text box or shape (`a14:m` in the paragraph,
    the shape in `mc:AlternateContent` with the linear text as fallback)
    is read into a tree (`zcel_core::math`) and stays in the file as it
    was when the text about it is edited
    (`zcel_io/src/package/drawings/retype.rs`).
  - Laid out: `math/layout.rs` sets fractions (bar, skewed, linear, no
    bar), scripts on either side, radicals, sums and integrals with
    limits beside or under and over, brackets that grow, matrices and
    equation arrays, accents, bars, boxes, limits, group characters and
    phantoms. It is pure and has its tests; the distances are shares of
    the em measured from Excel's PDF of the corpus, not read from a
    font's MATH table. Depth is at most 40 and an equation at most 20,000
    elements, in the reader, the layout and the builder.
  - Fonts: no font is in the repository. At run time the first of
    Cambria Math, STIX Two Math, Latin Modern Math and Noto Sans Math
    that the machine has is used, and without any the text's own font. Radicals, brackets that grow, bars
    and the like are drawn as paths, so they need no font; sums and
    integrals are the font's sign, larger.
  - Drawn: in the line of its paragraph and alone in the middle
    (`shape/text.rs`), on the grid and in the PDF and print output.
  - Typed: Insert > Equation (`workbook/equation.rs`) puts an empty
    equation where a shape is typed in, in the shape selected, or in a
    text box made for it. The linear form is built up
    (`math/linear/build.rs`) and written as OMML
    (`drawings/omml.rs`), with the fallback Excel writes. Decided: while
    the shape is typed in, the equation shows as typed, in linear form,
    and is built up when the typing ends, not at each space as Excel
    does; that needs a caret that moves in two dimensions. `\name` and a
    space is its sign at once. An equation is opened again as its linear
    form, so what that form cannot say is lost when the equation itself
    is edited (`LOST_IN_LINEAR` in the test lists them), not when the
    text about it is.
  - Oracle: `tools/oracle/windows/make-equations.ps1` has Excel build up
    the 241 lines of `equation-cases.txt` unseen;
    `zcel_io/tests/equations.rs` holds zcel's linear form and build-up to
    what Excel wrote, with the differences named (`KNOWN`,
    `BUILT_OTHERWISE`). The other way, `write_typed_equations_for_excel`
    (ignored, with `ZCEL_ORACLE_DIR`) writes a workbook with each line
    typed here: Excel opened it clean (`open-check.ps1`) and its own
    save of it held the same 241 equations. Two things learnt from it:
    Greek and Latin letters go in runs of their own, as Excel reads a
    run of both wrongly and then writes a lone surrogate; and Excel
    leaves out an equation with nothing in it.
  - Typed in place (second pass, 2026-12-25): while a shape is typed
    in, an equation is its tree written on one line
    (`zcel_core::math::edit`: a structure is a mark that opens it, what
    says which it is, its rows and a mark that closes it, all
    noncharacters of Unicode, which no text has), so the text field's caret, selection and keys
    work in it and nothing the tree says is lost. This replaces "shows
    as typed, built when the typing ends" and "opened again as its
    linear form" above. A space builds up what is before the caret in
    its row (`linear::build_typed`, which takes what is built already as
    it is); the layout says where every place of every row is
    (`Laid::rows`), so the caret is drawn in numerators, scripts and
    limits and a click lands in them; Left and Right go through the
    equation in the order it is read, Up and Down to the row above or
    below within it first; a key that would take out one mark of a
    structure selects the structure; a selection takes whole structures.
    The file is changed only where the tree changed
    (`retype.rs`), and `an_equation_edited_as_its_tree_keeps_what_linear_form_cannot_say`
    holds that. Not measured from Excel: which keys other than a space
    build up (a keystroke would have had to be sent to it).
  - Copy: the clipboard gets an equation in linear form without the
    marks (`edit::plain`). What Excel puts there was not measured:
    reading it means having Excel copy, which writes over the clipboard
    of whoever is at the computer, and a clipboard cannot be put back in
    full (formats rendered late, handles of other processes, the
    history). Excel's object model gives such a text box's text as the
    letters in the mathematical alphabets with a space where each
    structure begins and ends (` 𝑎 𝑏 ` for a over b).
  - A drawing part that is not UTF-8 (the lone surrogate above, which
    Excel itself writes) no longer loses the sheet its shapes: it is
    read with the bad bytes replaced, kept byte for byte when nothing in
    it is changed, and reported (`Warning::PartRepaired`); a part that
    cannot be read at all is reported too (`Warning::PartUnreadable`).
    Every other part whose XML does not parse is named too, and kept
    (`package/damage.rs`).
  - The Equation tab (`ribbon/content/equation.rs`,
    `workbook/equation.rs`): Tools, Conversions, Symbols, Structures as
    Excel has them, read from Excel with UI Automation on a desktop of
    its own (`tools/excel_equation/`): 9 built-in equations, 230
    structures in 11 galleries, 628 symbols in 8 sets, each with what
    Excel puts in (`math/gallery.txt`). A tile is the entry's equation
    laid out by zcel; no picture of Excel's is used. Icons of the tab
    are zcel's own (`tools/icons/equation.py`).
    Two things the galleries showed the reader had wrong, now right: a
    root whose degree is shown and not yet typed was read as a square
    root, and a matrix did not say whether its empty cells are places to
    type in (`m:plcHide`; `Element::Matrix::places`).
  - Reviewed by a second reader (2026-12-25): sizes of no sense, very
    long runs, matrices of millions of cells, brackets never closed and
    structures nested without end no longer stop zcel (`math/hostile.rs`);
    typing in an equation of a file changes only what is typed, the look
    of each run and sign and what zcel does not know staying
    (`drawings/mend.rs`); keys, the pointer, paste and an input method
    leave a whole tree; the 14 arrows with words over or under them stand
    on the line, as in Excel. Excel opened the 239 gallery entries, the
    241 typed lines and its own corpus with a letter typed in each clean
    and its save held the same (`write_gallery_entries_and_edits_for_excel`).
  - Accessibility: a shape's text is its value, an equation in it in
    linear form; while it is typed in, the same.
  - Left: Ink Equation, LaTeX to Math, Math to LaTeX and Equation
    Options (shown disabled); Normal Text with nothing selected (Excel
    sets what is typed next); "Change to Inline" and "Change to
    Display"; the tooltips of gallery entries (Excel's have none that UI
    Automation gives); where Excel leaves the caret after an entry is
    put in was not measured (zcel: after it); the galleries' tiles are
    in a dialog of zcel's, not a dropdown under the button, and the
    Symbols gallery in the ribbon shows the first rows of the set and
    does not scroll; build-up at keys other than a space; Enter in
    an equation (a new line of it); equations broken over lines (one
    wider than its shape runs over the edge); a size or colour for part
    of an equation (it has those of its first run); the text box Insert
    > Equation makes is a plain one in the middle of the view, not
    Excel's with "Type equation here."; glyph variants and the measures
    of a font's MATH table; a spoken form of an equation for a screen
    reader (it is given the linear form).
- **M** ~~Screenshot: a window or a clipping inserted as a picture, on
  each platform.~~ Done 2026-12-27, the capture tried only on windows
  of its own on a private Windows desktop (`workbook/screenshot.rs`, and
  `workbook/screen.rs` for what each system is asked).
  - The menu names no window: Available Windows... reads the titles once
    it is chosen, and a window's pixels only once that window is. A
    sheet that takes no picture (protected, a final workbook) captures
    nothing. macOS's file is deleted once read, and the portal's when it
    lies in `/tmp` or `/run/user/<n>`, where it is only handed over; GNOME
    keeps one in the person's Pictures, which is theirs.
  - A window Windows stretches (its program knows nothing of the screen's
    scale) paints itself smaller than it stands on the screen: it is
    measured and taken in its own pixels, or most of the picture is black
    (seen at 175%).
  - Looked at and not taken: GPUI's `screen-capture` feature (whole
    displays alone, none on Wayland, and `unsafe` to read a frame on
    macOS) and `xcap` (PipeWire's system library on Linux and another
    version of the `windows` crate). Windows has `win-screenshot` (MIT OR
    Apache-2.0, a few hundred lines over the `windows` crate already in
    the graph) for the pixels and `winsafe`, already used, for the list;
    macOS its `/usr/sbin/screencapture`; Linux the portal through
    `ashpd`, already in the graph.
  - Left: trying it on macOS and Linux under X11 and Wayland, and on
    Windows the whole screen (a private desktop gives no picture of it)
    and several screens of different scale;
    marking a part with the keyboard; pictures of the windows in the
    list.
- **M** ~~Signature line: the shape and its setup dialog; signing with the
  platform's certificates decided when it is started.~~ Done 2026-12-27
  but for signing: Insert > Signature Line asks who is to sign (the
  signer, their title and e-mail address, instructions, whether comments
  are allowed and the date shown) and puts the line at the active cell;
  a double click or the menu's Signature Setup asks again
  (`workbook/signature_line.rs`, `state/signature_lines.rs`), each one
  step. It is drawn and printed as Excel draws it
  (`zcel_core/src/signature.rs`).
  - In the file it is a shape of the sheet's legacy drawing and nowhere
    else (`package/signature_lines.rs`): one not changed stays as written,
    with Excel's picture; one set up again gets a picture of zcel's.
    Excel 365 (2026-12-27) opened a new `.xlsx`, a new `.xlsb` and a
    changed file of its own without a repair and gave the setups back
    over COM (`make-signature-lines.ps1 -Check`).
  - A workbook whose file is digitally signed used to keep its
    `_xmlsignatures` through a save, and so claimed signatures the save
    had broken. A save now takes them out (`package/signatures.rs`), and
    says so first: the workbook opens to be read, with a bar, and both
    Edit Anyway and a save ask. Excel asks at Edit Anyway, as Microsoft
    describes it; that was not measured, since it takes a certificate.
    Recovered changes ask too when the file they are for is still signed.
    zcel leaves the file alone until it is saved.
  - Left: signing, checking signatures and the Signatures pane. It would
    take: the person's certificates and a signature made with a key that
    may not leave its store or card, from each platform's own interface
    (CNG on Windows, the Security framework on macOS, PKCS #11 or NSS on
    Linux), none of which the crates zcel has reach without `unsafe`, so a
    crate for each has to be judged first; XML signatures over a package
    (ECMA-376 part 2: a manifest of every part's digest, the relationships
    transform, C14N) with the XAdES properties and the
    `SignatureInfoV1` Office adds, which names the line signed by its id
    and holds its pictures; checking them, with the certificate's chain,
    revocation and time stamp, which asks servers and so needs a yes
    first; and a save order in which the signature comes last. An L of its
    own, and only of use when Excel calls the result valid. Lines of other
    providers are shown and kept, not set up. Copy and Cut leave lines
    out, as form controls.
- SmartArt made and edited: the layout gallery, the text pane, layout by
  the diagram's rules. Split 2026-12-27 into the stages below, each
  resting on the one before; the last two are what the first four left.
  - **M** ~~The data of a diagram: the points and connections of
    `dgm:dataModel` read, changed and written without a window. Done when
    the outline of every diagram in the fixture reads as Excel's text pane
    has it, and a changed one reads back the same with what is not
    understood of its points kept.~~ Done 2026-12-27: the model and its
    outline in `zcel_core/src/diagram.rs`, read and changed in place in
    `zcel_io/src/package/drawings/diagrams/data.rs`. A diagram is held
    with its parts, so a copied sheet and one put back after a save have
    it whole, and the parts of a deleted one leave the file. Tests in
    `zcel_io/tests/smartart.rs`.
  - **L** ~~An engine for layout definitions (ECMA-376 Part 1, 21.4) in
    `zcel_core::diagram`. Done when the diagrams of the fixture, laid out
    by the definitions in the file, have their shapes where Excel's
    drawing part has them, and crafted definitions end in bounded time,
    memory and stack.~~ Done 2026-12-27: `zcel_core/src/diagram/`, for
    lines, rows, cycles, hierarchies, pyramids, composites and connectors.
    Of 49 diagrams Excel made for this, 46 have every shape within 2% of
    the diagram's size, in a theme font this computer lacks; of 35 of them
    made in Calibri, 34 do and the last is 2.4% off. Of the 176 layouts
    Excel offers, each with its empty shapes, 98 do. At most 1,000 points
    are laid out. Tests in `zcel_core/src/diagram/tests.rs` and
    `zcel_io/src/package/drawings/diagrams/tests.rs`, whose ignored one
    compares any file. No file but the fixture there was holds Excel's
    definitions; the rest was measured outside the repository.
  - **L** ~~The text of an existing diagram edited: lines added, removed,
    renamed, promoted and demoted, with the data and the drawing part both
    written again. Done when Excel opens the file without repair and shows
    the new text, and the change is one undo step.~~ Done 2026-12-27: F2,
    a double click or Edit Text on a diagram opens its lines
    (`workbook/diagrams.rs`, `state/diagrams.rs`,
    `zcel_io/src/package/drawings/diagrams.rs`). Decided: before a change
    the diagram is laid out as it is, and where that is not what the file
    has, retyped text goes in the shapes there are, without a new size;
    lines are added or moved by zcel's layout if it makes the same
    shapes, and refused if not (9 of Excel's 176 layouts). Excel opened
    every diagram of the four files so changed without a repair, and read
    the 35 of the one asked back as SmartArt with the new lines.
  - **L** ~~Insert > SmartArt: a gallery of layouts and the text pane. Done
    when each layout of the gallery can be inserted, typed in and saved,
    and Excel opens and edits it.~~ Done 2026-12-27 for Block List,
    Vertical List, Process, Cycle and Hierarchy: one dialog with the
    layouts, the text and a preview. Decided: the definitions, colours and
    style are zcel's own, written from the standard with ids of their own
    (`urn:zcel.org/diagram/...`), as Excel's are Microsoft's and stay out
    of the repository. Excel opens the five, edits them and lays them out
    as zcel does, to 0.05%. Two doubts: Excel shows them under zcel's
    names and not among its own layouts, and other programs were not
    tried. The text pane is a dialog, so what is typed is one undo step,
    and Tab goes to the next control and does not set a line in.
  - **M** More of SmartArt: pyramid, matrix, relationship and picture
    layouts of zcel's own, and Excel's layouts nearer than now. Done when
    the gallery has each of Excel's groups.
  - **M** SmartArt Design: ~~a diagram given other colours or another
    style, turned right to left, and laid out anew when it is sized. Done
    when Excel reads each change back.~~ Done 2026-12-27 in the menu of a
    diagram and wherever its size is set (`with_design` and `resized` in
    `zcel_io/src/package/drawings/diagrams.rs`), each one undo step:
    Excel gives the names of the colours and the style, and Reverse, for
    the six diagrams of the fixture, and has the five layouts of zcel's own
    the other way round. Decided: the 14 sets of colours and the four
    styles are zcel's own, so a diagram of Excel's that is given one no
    longer has Excel's definition of its colours or style in the file. A
    second reader went over all of SmartArt the same day; the tests are in
    `zcel_io/tests/smartart_kept.rs`. A diagram takes another layout
    since the same day, in its menu too (`Design::Layout`): its lines,
    their levels and looks, the fills of its boxes, its colours, style and
    size stay, and what was moved, sized or turned by hand and the way
    from right to left go, all as Excel does it. Excel opened the saves
    and read each back with what it had
    (`tools/oracle/windows/read-smartart.ps1`). The SmartArt Design tab is
    there since the same day, with Excel's groups, KeyTips and folding
    (docs/design-ribbon.md), and a shape of a diagram is selected with a
    click or Enter for its commands. Decided: the galleries are as wide as
    Excel's though zcel has fewer to show in them, so that the tab folds
    where Excel's does; Text Pane opens the dialog of Edit Text; Excel's
    Format tab for a diagram is left out, since zcel formats no single
    shape. Columns and rows that are sized, hidden or shown lay out anew
    the diagrams over them, in the same step, as measured in Excel. A
    second reader went over this the same day: Excel opens a save made
    after each of the commands on a shape without repair and reads the
    lines zcel has, in the six diagrams of the fixture and in zcel's five
    layouts (`write_shape_commands_for_excel`). Left:
    the same for a filter and for lines put in, which Excel does too, and
    for lines taken out and folded groups, not measured; Layout, Add
    Assistant and Convert to Shapes.
- **M** IMAGE and WEBSERVICE: decide first whether fetching a URL on
  recalculation belongs to the withdrawn data platform; if not, both
  behind a setting that is off, IMAGE drawing into a cell as pictures in
  cells do. Done, if kept, when their results for public URLs match
  Excel's.

## After 0.4: the 0.5 plan (draft)

Drafted 2026-12-27 from the second survey in `docs/excel-gaps.md`, which
holds the evidence for each item. Nothing below is started and the owner
has not agreed to it. It leaves out what other branches are building and
what principles 5 and 6 rule out.

Order: data loss and wrong results first, then what is met every day,
then the rare. Within a group items go by how often they are met. Each
item says what Excel does, what zcel has, what it needs, how it is
tested and which files it touches. "Excel, by its documentation" marks
behaviour that was not watched; watch it on the private desktop first.
Paths are under `crates/`.

Lanes that can run at once:

| Lane | Items | Files | Can start |
| --- | --- | --- | --- |
| Recalculation | A1, then A8's engine half | `zcel_core/src/book/calc.rs`, `book/deps.rs`, `formula/parse.rs`, `book/table_edit.rs` | now |
| Entry | A2, A3, A4, A7, D5 | `zcel/src/workbook/text_input.rs`, `state.rs` (commit, undo), `state/autocorrect.rs`, `zcel_core/src/editor.rs`, `value.rs` | now, one engineer |
| Locale and formats | A11, B1 to B3 | `zcel_core/src/entry/`, `format/`, `formula/eval/`, `zcel/src/workbook/settings.rs` | now; B1 after A2, which changes the same call |
| Files | A9, A10, A12 | `zcel_io/src/lib.rs`, `names.rs`, `zcel/src/workbook/document.rs` | now |
| Printing | A6, E7 | `zcel/src/workbook/print.rs`, `preview.rs` | now |
| Grid | C1 to C3 | `zcel/src/state/metrics.rs`, `sizes.rs`, `view.rs`, `stats.rs`, the grid's drawing | now |
| Commands | A5, D1 to D4, D6 to D9 | `zcel/src/workbook.rs` (bindings), `clipboard.rs`, `filter.rs`, `sort.rs`, `find.rs`, `options.rs` | now; one at a time in `workbook.rs` |
| Dialogs | E1 to E6 | the dialog of each item under `zcel/src/workbook/` | E1 first |
| Reach | F1 to F4 | `tools/`, `zcel/src/main.rs`, the grid's input | F1 first of all |

### 0.5-A. Data loss and wrong results

Exit: no everyday entry, sort, save or print gives something else than
Excel does without saying so.

- **M** ~~A1. Recalculation without a list of every edge.~~ Done
  2026-12-27. Many changed cells without a formula are taken together and
  each formula is asked once whether it reads any of them; edges are kept
  between formulas, and past 8 million of them a formula waits for one cell
  at a time. 200,000 rows by 10 beside 20,000 VLOOKUPs are cleared in 2 s
  and sorted in 4 s with 757 MB at most (`sorted_list` in
  `zcel_io/benches/workload.rs`, timed by `perf_check`; the example
  `heap_probe` fails at 1 GB). What a calculation may take is bounded
  (`book/budget.rs`), and a formula it does not finish keeps its value
  (`book/unfinished.rs`). ~~Left: a calculation cannot be stopped, and runs
  where the window is drawn;~~ Done 2026-12-27: one that lasts longer than
  a moment goes on beside the window and Esc ends it
  (`zcel_core/src/calc_run.rs`, `book/put_off.rs`,
  `zcel/src/workbook/calculating.rs`, whose tests hold it; the design is in
  `docs/architecture.md`, "Long calculations"). Left: sorting, filtering,
  formats, drags of cells to another place, defining names, Calculation
  Options, dialogs that write cells and pivot tables calculate where the
  window is drawn, as do Goal Seek and a data table being made, and none of
  these can be stopped; a formula that takes minutes is
  begun anew after each pause; the status bar does not say which formulas
  are not finished.
- **S** ~~A2. Cells formatted as Text keep what is typed and pasted. Excel
  keeps `007`, `1-2`, `1/2`, `TRUE`, `=1+1` and a 19-digit number as text
  in a cell with the format `@`. zcel makes them 7, a date and so on; a
  card number loses digits.~~ Done 2026-12-27: `Book::typed_into` and
  `placed_into` (`zcel_core/src/book/entered.rs`) say what an entry puts
  in its cell, and typing, Ctrl+Enter, plain text pasted, drop-down
  lists, Flash Fill and Insert Link ask them. Rules watched in Excel
  (`tools/oracle/windows/entry-keys.ps1`): the active cell decides for
  Ctrl+Enter; F2 and Enter in a cell made Text afterwards turns what it
  holds into text, a formula too; Replace and Text to Columns read their
  results even in a Text cell; a list of Text cells hands its format on.
  Pasting was not watched, the clipboard being the user's; Excel's
  documentation says it stays text. Tests by keys in a window:
  `zcel/src/workbook/entry_tests.rs`.
- **S** ~~A3. One way of typing. In the window `5%` in a percentage cell
  becomes the text `5%%`, and AutoComplete's suggestion goes at the
  second letter. Excel gives 5% and keeps suggesting.~~ Done 2026-12-27:
  `type_into` gives what is typed into a cell to `GridState::type_text`.
  What an input method is composing is neither corrected nor completed
  until it is done, and then is; a range the system replaces (an accent
  picked for a letter) goes to the buffer. Tests by keys, and by the
  calls an input method makes: `zcel/src/workbook/entry_tests.rs`. No
  real input method was tried.
- **S** ~~A4. Entries begun with `+`, `-` or `@` as formulas. In Excel's
  window `+A1*2` becomes `=+A1*2`. `Book::signed_formula` does that, but
  the window enters through `apply_inputs`, which does not ask it, and
  the text stays.~~ Done 2026-12-27: `GridState::entered_input` asks it,
  for typing, F2, Ctrl+Enter and Ctrl+Shift+Enter, in the language
  formulas are typed in; pasted text stays text. The arrows and clicks
  point after a sign or `@`, and F4 and the hints work there. `-abc` is
  `=-abc` and `#NAME?`, as Excel makes it, not text as this item said.
  What Excel refuses with a message (`@ann`, `+49 (0) 30 123`) and
  `+49 30 123`, which it makes the number 4930123, stay text in zcel.
  Tests by keys: `zcel/src/workbook/entry_tests.rs`. Reviewed the same
  day against 130 entries typed into Excel
  (`tools/oracle/windows/signs-cases.txt`): after an `@` only a function
  makes a formula, since Excel refuses `@bob5` and zcel made the cell BOB5
  of it, and words with a function's name among them (`- milk and eggs`)
  stay text.
- **S** ~~A5. Sort Warning. Excel, by its documentation, asks when the
  column sorted has data beside it: expand the selection, or go on. zcel
  sorts the selected cells alone and the rows come apart unnoticed.
  Needs: the question, expanding by default, for A to Z, Z to A and the
  Sort dialog, not when one cell or the whole block is selected; the same
  for Remove Duplicates. Test: `A1:A2` of a block of two columns, both
  answers, one undo step.~~ Done 2026-12-27. Excel's rule was watched in
  its window (`tools/oracle/windows/sort-warning.ps1`, 46 selections by
  the four commands, six by colour too): it asks when more than a cell
  is selected, all in one column or one row, and the block around the
  active cell goes on beside it. It does not ask for two columns of three, whose rows it
  tears apart, nor in a table, which it sorts whole. A sheet's filter
  asks like any list, and so does putting a cell's colour on top. zcel
  asks by the same rule (`zcel/src/state/sort_warning.rs`, the dialog in
  `workbook/sort_warning.rs`), and as Excel does leaves the headings
  selected with the data where they are, and names the columns by
  headings just over the selection. The tests are in both files, by keys
  and a click in a window. The commands that put a cell's colour on
  top came with D8.
- **L** ~~A6. Printing on Windows. Excel prints to a chosen printer with
  copies, a range of pages, collation and two sides. zcel writes a PDF
  and asks Windows for the verb Print, which the standard handler of
  Windows 11 (Edge) does not have; copies, pages and collation are
  disabled. Needs: the system's list of printers, a print job from the
  pages zcel already lays out (GDI, or the XPS or PDF print API; try the
  smallest first), the settings of the Print page, and an error that says
  what happened. Until then the button should open the PDF. Test: a
  printer behind a trait, the test one recording pages, copies and order;
  never a real printer in a test or probe.~~ Done 2026-12-28, by GDI:
  zcel paints each page at the printer's resolution
  (`zcel_io/src/raster/paper.rs`, held against the PDF by
  `zcel_io/tests/printed_page.rs`) and hands the driver bitmaps; the ways
  there are were compared in `docs/architecture.md`, "Printing on
  Windows". `workbook/printers.rs` has the traits, the order of pages, the
  driver's settings and the messages, tested with printers that write down
  what they are given; `printers/gdi.rs` is a new audited module of
  `unsafe` calls, and what starts a job in it is not compiled for tests.
  The page's settings are in `workbook/printing.rs`. A second reading the
  same day mended sides, copies of unlike pages, paper the driver has not,
  odd resolutions and Cancel with a driver that hangs. Left: no page has
  come out of a real printer yet, which the owner is to try; Printer
  Properties and Ignore Print Area are not there; and a printer that makes
  a PDF gets pictures of the letters.
- **M** ~~A7. Undo inside an entry. Excel takes back the last typing with
  Ctrl+Z and puts it again with Ctrl+Y. zcel's `undo` cancels the entry,
  so a long formula being edited is lost.~~ Done 2026-12-27: a history of
  200 steps in `TextBuffer` (`zcel_core/src/editor.rs`), used by cells,
  the formula bar, the Name Box, the search box and the fields of the
  dialogs and panes, but not passwords; a shape's text keeps the undo it
  had. What a step is was watched in Excel by keys posted to it
  (`entry-keys.ps1 -Only undo`, and its Go To dialog): typing and
  Backspace are one step in a cell and two in a dialog; each Delete, F4,
  reference pointed at, correction and suggestion is one; moving the
  caret ends one; under them all lies what the cell held. Tests by keys:
  `zcel/src/workbook/entry_tests.rs`.
- **M** ~~A8. Tables as Excel keeps them. In Excel a formula changed in a
  calculated column changes the column (seen), a formula in a new column
  beside the table fills down, and `=ROWS(Tab1)` works (seen). zcel
  changes one cell, fills nothing in the new column and gives `#NAME?`.
  Needs: `plan_calculated_column` for a changed formula where the column
  has one formula, and after `plan_growth`; a table's bare name as its
  data in the parser, printed back as typed. Undo takes the fill back
  first and the entry second. Test: the three cases, saved and read by
  Excel.~~ Done 2026-12-27, as Excel was watched to do it
  (`tools/oracle/windows/calculated-columns.ps1`). A formula entered or
  pasted fills its column when the column's other cells are all empty or
  all hold the formula the table remembers, hidden rows too; with a value
  or another formula among them nothing is filled, and rows added still
  get the column's formula, which the table moves with its cells. Writing
  all of a column in one go sets that formula or, with values, forgets
  it; cells that agree without it are not a calculated column. The entry,
  the table's growth and the fill are a step each
  (`Book::plan_calculated_columns`, `GridState::after_table_edit`). A
  table's name alone is its data in formulas and in names, is followed by
  Rename and Convert to Range, and is `Sales[]` in files as in Excel's;
  rules refuse it, as Excel's do, and take a name that stands for it.
  Tests: `state/tables.rs`, `book/table_edit.rs`, `zcel_io/tests/tables.rs`.
  `Tab1` of the example above is a cell and can be no table's name. Left:
  the AutoCorrect options turned off were not watched, since a probe may
  not change them. That a paste fills the column was seen once, and the
  script no longer repeats it, as it needs the user's clipboard.
- **S** A9. CSV without added apostrophes. Excel writes `+49 30 123`,
  `-abc`, `=x` and `@ann` as they are. zcel puts `'` before them against
  formula injection, so other programs get wrong data and nothing says
  so. **Owner's decision:** write as Excel does (recommended), or keep
  the guard as an option of Save As. Test: `write_delimited` against the
  file Excel wrote. Files: `zcel_io/src/lib.rs`.
- **M** ~~A10. A file open elsewhere. Excel leaves an owner file (`~$name`)
  beside a workbook, tells the next person who has it, and offers
  read-only. zcel does neither, looks for changes only every 2 seconds,
  and does not look before saving. Needs: compare the file's time and
  size just before `replace_file` and ask when they changed; write and
  read the owner file; open read-only, shown in the title, saving under
  another name. Check on a share that owner and access rights stay after
  a save, and use Windows' `ReplaceFile` if not. Test: two workbooks on
  one path, a change between the watcher's looks; Excel hidden opening a
  file zcel holds. Files: `zcel/src/workbook/document.rs`,
  `zcel_io/src/lib.rs`, a new `zcel_io/src/owner_file.rs`.~~
  Done 2026-12-27: a save compares the file's length and time with what was
  read or saved last, as it begins and just before the file is replaced,
  and asks Excel's question (`workbook/elsewhere.rs`, `on_disk.rs`);
  recovery copies note which state of the file they belong to, and what
  only a file that has gone held comes from them. Watched in Excel
  16.0.20625: it has the workbook open with others allowed to read, makes
  the owner file (165 bytes, hidden) for all but .xls and text files so
  that Windows removes it with the process, takes a held owner file for a
  workbook in use and passes over one that nobody holds.
  `owner_file.rs` does the same, and replaces a leftover. Excel's saves
  keep access rights, streams, attributes and creation time; zcel's lost
  them and now go through `ReplaceFile`. Tests: `on_disk.rs`,
  `owner_file.rs`, `elsewhere.rs` (by keys, in the window), and
  `tools/oracle/windows/owner-file.ps1` with Excel, on NTFS and through
  `\\localhost`. Left: Excel's own words for the questions, a server that
  is not Windows, and macOS and Linux, where the code was not run.
  Read again 2026-12-28: what was read or written is known by its SHA-256
  too, so that a file whose time alone changed is not asked about; the new
  file is flushed before it is put in place; each documented failure of
  `ReplaceFile` leaves a whole file, or says where the old one is; the
  watcher looks in the background, and takes the file again when a scanner
  had it after a save; an owner file is not read through a link, and the
  name in it is shown without what turns the writing round.
- **M** ~~A11. The formats formulas give their cells. 14 of 30 formulas
  differ from Excel, among them TODAY, DATE, times subtracted, PMT and
  IRR (the table is in the survey). Needs: a table of what each function
  gives or passes on, the subtraction of times, and dates in the
  locale's short date rather than `yyyy-mm-dd`. Ctrl+Shift+3 gives
  `yyyy-mm-dd` too, where Excel documents `d-mmm-yy`.~~ Done 2026-12-28
  (`zcel_core/src/book/formula_format.rs`): some 14,700 formulas were
  typed into Excel by `tools/oracle/windows/formula-formats.ps1`, over
  every function, the operators, nesting and cells with a format already,
  and are the corpus `zcel_core/tests/oracle/formula-formats/`, which
  tests in the engine and in the grid (`zcel/src/state/formula_formats.rs`)
  follow; 25 are known to differ. A formula gives a format only when it is
  entered; undo and moves carry the one it gave (`CellInput::Formatted`).
  The short date is built-in format 14 in a file, `d-mmm-yy` 15 and the
  date with a time 22 (`zcel_io/tests/number_formats.rs`). Ctrl+Shift+3
  gives `d-mmm-yy`, Ctrl+; types the short date, and the menus have Short
  Date. Left: the 25, other locales than English (United States), and
  what Excel's own commands give the formulas they write.
  Read again 2026-12-28: a thousand more entries over cells with a format
  (`typed-over.txt`) showed that what the operators give is for cells in
  General alone, and which built-in formats give way; F2 and Enter gives
  the format too; AutoSum, table columns and Subtotal were watched in
  Excel. Files of all three Excel kinds were opened in Excel and show the
  formats.
- **M** ~~A12. Workbook settings a file carries. Excel follows a file's
  Precision as displayed (`fullPrecision`), R1C1 references (`refMode`)
  and 1904 dates, and Options changes them. zcel calculates 1904 dates,
  has both others in the engine, and does not read them from `.xlsx`, so
  a file with precision as displayed gives other totals once
  recalculated. Needs: reading and writing them, and three boxes in
  Options, the precision one with Excel's warning. Test: files Excel
  saved with each, recalculated in both. Files:
  `zcel_io/src/names.rs` (the workbook part), `zcel_core/src/book/precision.rs`,
  `zcel/src/workbook/options.rs`.~~
  Done 2026-12-27: `names.rs` and `package.rs` read and write
  `fullPrecision` and `refMode` beside `date1904`; .xlsb, .xls and .ods
  gave the package these already and needed nothing (an .ods has no
  reference style). Options has the three boxes, the change is one step to
  undo (`state/book_settings.rs`), and the precision one warns first. A
  new number format rounds what is there, as Excel does. R1C1 goes through
  the formula bar, typing, pointing, F4, the coloured references, the name
  box and the headings. Tests: `zcel_io/tests/book_settings.rs` on four
  files of Excel's (`make-book-settings.ps1`), `book_settings.rs`,
  `precision.rs` and `r1c1.rs`, and `options.rs` by keys in the window;
  Excel opened zcel's .xlsx, .xlsb and .ods with the settings. Left: R1C1
  in the other dialogs, and Excel's Z and S for German.
  Read again 2026-12-28: Undo, moving, copying and filling no longer round
  (`Book::restore_inputs`, watched in Excel); LET and LAMBDA names `r` and
  `c`, and entries such as `+RC[-1]`, are read right in R1C1; and formulas
  in a workbook from 1904 were compared with Excel
  (`dates_from_1904_match_excel`, `make-dates-1904.ps1`).

### 0.5-B. Another country's settings

Exit: on a German Windows, zcel reads and shows numbers and dates as a
German Excel does. The language of the interface is not part of it.

- **L** B1. Entries by the system's settings. Excel reads `12,5` and
  `27.12.2026` by Windows' regional settings. `EntryLocale` is made for
  it, but every caller passes `EN_US` (`book.rs`, `entry.rs`,
  `value.rs`, `formula/eval/dates.rs`, `formula/eval/pivot.rs`). Needs:
  the book holds a locale given by the app, read from the system through
  the call `settings.rs` uses for the language; VALUE, DATEVALUE and
  arithmetic on text follow it; files, tests and formulas saved do not
  depend on it. Test: `make-entry-cases` on an Excel with German, French
  and Swiss settings. **Needs a machine or account with those settings:
  the owner's to provide**; until then from Microsoft's locale data.
  Files: `zcel_core/src/entry/`, the callers above,
  `zcel/src/workbook/settings.rs`.
- **M** B2. Shown by the same settings: decimal and thousands signs, the
  two system date formats (14 and 22) and the long date and time, in
  cells, the formula bar, the status bar, charts, TEXT and headers and
  footers, which print dates as `yyyy-mm-dd` now. Test: format corpus
  under the three locales; a file saved under each is the same file.
  After B1. Files: `zcel_core/src/format/`, `zcel/src/workbook/print.rs`.
- **S** B3. CSV by the same settings. Excel opens and saves CSV with the
  system's list separator, decimal sign and date order, and saves CSV
  UTF-8 and plain CSV apart. zcel's import starts with English order and
  it saves commas and UTF-8 only. Test: `;` files both ways. After B1.
  Files: `zcel_io/src/lib.rs`, `zcel/src/workbook/text_import.rs`.

### 0.5-C. What the sheet shows

Exit: a workbook opened beside Excel shows the same numbers in the same
places at every scale.

- **M** ~~C1. Column widths of the screen's scale. At 175% Excel's default
  column is 120 device pixels and zcel's 112, so amounts that fit in
  Excel are hashes in zcel. Needs: widths worked out from the digit
  of the default font at the screen's scale (7, 9, 11, 13, 15 pixels at
  100% to 200%, `docs/design.md`), which reopens decision 12; rows alike;
  PDF pages laid out apart from the screen. Test: `Range.Text` and
  `Range.Width` of Excel for a sheet of widths and amounts against
  zcel's fit at each scale. Only 175% can be measured here. Files:
  `zcel/src/state/metrics.rs`, `state/sizes.rs`, `state/view.rs`.~~ Done
  2026-12-27 for columns and the row headers' width: `GridState` counts
  them in the digit of the screen (`set_font_metrics` takes its scale)
  and gives them in logical pixels. Decision 12 of `docs/design.md` says
  what that costs. Widths read from a file are written back as they are
  (`with_widths` in `zcel_io/src/outline.rs`; the writer rounded them to
  sevenths of a digit). Pages,
  Page Layout view and pictures of cells do not follow the screen. Held
  by `columns_are_whole_pixels_of_the_screen_as_wide_as_excels` (widths
  read from Excel at 175%), `a_screen_changes_no_width_but_one_that_is_dragged`
  and `paper_and_pictures_are_laid_out_alike_on_every_screen`. Read a
  second time the same day: every `<col>` goes back as it was, also one
  of 256 columns and more and one without `customWidth`, which Excel
  counts all the same (`ColWidth::custom`, `zcel_io/tests/col_widths.rs`);
  offsets of drawings are pixels into their column and no share of 64; and
  pages take the sheet's standard width. Left: rows
  (35 pixels at 175% where Excel has 34; the default height is kept in
  the book in points, so rounding it by the screen must first be kept
  apart from what is saved); hashes at 100% to 150% where the text is a
  hair wider than its column, as zcel's digits are not whole pixels; and
  a measurement of Excel at any scale but 175%.
- **M** ~~C2. Turned and stacked text on the grid. Excel draws it turned,
  spills it over borders at an angle, and grows the row to fit. zcel draws
  it level, though its PDF pages turn it, and does not grow the row, so
  the PDF cuts it. Test: row heights against Excel's for 45, 90, -90 and
  stacked, and a picture through F1.~~ Done 2026-12-28:
  `zcel_core/src/turned.rs` places the lines of a turned cell for the
  sheet and the pages alike, and `workbook/turned.rs` draws them, a letter
  at a time from its outline, as GPUI sets text level only (chart axes and
  the print preview draw theirs the same way now). An edge between two
  cells leans as the one at its right does, or else as the one at its
  left, and the fills on both sides follow it, as measured in Excel. Row
  heights are held to 624 of Excel's (Calibri, Segoe UI and Courier New,
  13 settings of the angle; `tools/themes/turned-row-heights.tsv`):
  616 are the same and eight a pixel off. A file's heights stay until the
  row's turned contents change. Text runs on from cells out of sight too,
  on each side of the freeze line where that pane has them
  (`workbook/run_on.rs`), which was not in the plan. A window of 1700 by
  1080 at 175%, every cell in it turned and scrolling, takes 23 to 26 ms a
  frame, and the same sheet drawn level 25 (optimised, with debug
  assertions on); it took 29 to 32 before a text was laid out once and the
  letters were painted in one layer. Left: borders and fills that lean on
  printed pages. Columns are fitted to turned text
  and to each cell's own font too (`workbook/col_fit.rs`), held to 414
  columns Excel fitted (`tools/themes/fitted-col-widths.tsv`): 392 are the
  same and the others one to three pixels off, but for a row of Ws in
  Segoe UI Bold.
- **S** ~~C3. Status bar results in the active cell's number format, as
  Excel shows them ("Sum: 10,520.00 €"), and a menu on the status bar
  that chooses which are shown (Numerical Count, Minimum and Maximum
  too). Test: the bar's text for a currency, a date and a General
  selection.~~ Done 2026-12-28: `NumberFormat::summary` has what Excel's
  bar was seen to do with some thirty formats: times are `[h]:mm:ss` whatever the
  format, and a number the format cannot show, a sum of dates past the
  year 9999, is left out. The menu opens from anywhere on the bar and its
  choice is kept in the settings. Left: Excel's other status bar items
  (Caps Lock, Zoom and so on) and its copying of a result by a click.

### 0.5-D. Every day, by key and mouse

Exit: hands trained on Excel do not stop.

- **M** ~~D1. Excel's keys. Do nothing now: Ctrl+[ and ], Ctrl+' and
  Ctrl+Shift+', Ctrl+Shift+*, Ctrl+Shift+& and _, Ctrl+2, 3 and 4,
  Ctrl+6, Ctrl+., Ctrl+/ and \, Shift+F4 and F5, F3, Alt+F1, Ctrl+F2,
  Ctrl+F4, Ctrl+Tab, Ctrl+F9 and F10, Alt+PageUp and PageDown,
  Ctrl+Shift+O, End mode and Scroll Lock. Ctrl+G is Find Next where
  Excel opens Go To, and Ctrl+Q quits where Excel opens Quick Analysis.
  Most have their command already. Decide: Ctrl+G as Excel's on Windows
  and Linux, Cmd+G stays on macOS. Test: a table of keys and commands
  held against Microsoft's list. Files: `zcel/src/workbook.rs`
  (bindings), `state.rs` (End mode), `docs/shortcuts.md`.~~ Done
  2026-12-28: `workbook/excel_keys.rs` has the bindings and
  `state/keys.rs` what they do; the table of Microsoft's list is in
  `excel_keys/tests.rs` (`every_published_key_runs_its_command`), with the
  keys zcel has nothing for and why. Decided: Linux has the same keys as
  Windows, Ctrl+Q included; Ctrl+= stays Zoom In, which Excel has nothing
  on; Ctrl+- and Ctrl+Shift+= ask before they move cells, since deleting
  whole rows lost what stood beside them. Quick Analysis came with D11. Left:
  Scroll Lock (GPUI does not report it), and what `docs/limitations.md`
  lists under Keys.
- **M** D2. HTML on the clipboard. Excel puts a table with its formats on
  the clipboard and reads one from a browser, Word or mail. zcel has text
  and pictures only, and says it waits on GPUI. A crate that writes HTML
  beside the text (`arboard`, `clipboard-win`) may do without it; check
  licence, `unsafe` and that it does not fight GPUI for the clipboard.
  Needs a writer of the selection as HTML and a reader of tables with
  colours, fonts, merged cells and number formats. Test: fragments saved
  from Excel and a browser as fixtures; the test clipboard, never the
  user's. Files: `zcel/src/workbook/clipboard.rs`, a new
  `zcel_io/src/html.rs`.
- **M** ~~D3. F4 and Ctrl+Y repeat the last command (Excel, by its
  documentation): a format, an insertion, a deletion, a paste. zcel's F4
  only turns `$` in an entry. Needs: the last command kept as something
  that can run again at the selection. Test: bold, fill, insert row,
  each repeated elsewhere. Files: `zcel/src/state.rs`, `workbook.rs`.~~
  Done 2026-12-28: a command says in its first line that it can be
  repeated (`GridState::repeated`, `state/repeat.rs`), and is kept with
  what it was asked for: bold repeats as bold on, a decimal place as the
  format it gave, as Excel's Repeat did (`tools/oracle/windows/repeat.ps1`,
  run on 24 of its commands). What several commands of a dialog did repeats
  together, in one undo step. The tests of `workbook/repeat.rs` go through
  the kinds by F4 and Ctrl+Y. A filter is not repeated, as in Excel. Left:
  sorting, and what is done to a drawing. The repeated paste is after
  Excel's documentation, as measuring it takes the clipboard; decided on
  review that it does nothing once something else was copied, and that a
  command of which only a part can be repeated is not repeated at all.
- **M** ~~D4. The small helpers at the cell: the Paste Options, AutoFill
  Options and Insert Options buttons, the menu of a drag with the right
  button, Shift+drag to insert, and Sort, Filter, Pick From Drop-down
  List and Define Name in the context menu. The commands behind them
  exist. Test: each choice gives what its command gives. Files:
  `zcel/src/workbook/clipboard.rs`, the drag code, the context menu.~~
  Done 2026-12-28: `zcel/src/workbook/cell_helpers.rs` has the buttons and
  menus, `state/helpers.rs` what each choice does and how it takes the
  place of the last, `state/insert_dragged.rs` and `state/by_cell.rs` the
  rest, each with tests, those of the window by mouse and keys. The kinds
  of fill (`zcel_core/src/fill/kinds.rs`) are held to 315 fills of Excel's
  in `tests/oracle/fill-kinds.txt`. Left: the Paste Options menu is from
  memory, as reading it takes the clipboard, and so is when the buttons go
  away; see `docs/limitations.md`.
  Reviewed the same day: 3,240 more fills of Excel's (`fill-more.txt`) are
  held, and the look of what is inserted, read with
  `tools/oracle/windows/insert-looks.ps1`, has the borders and sizes it
  should; on a protected sheet that lets rows in, an insertion beside
  formatted cells was taken back. A copy another zcel had not finished was
  taken for the one made here before. Left: Shift+drag was not compared with
  Excel, which took no posted mouse messages for it.
- **S** ~~D5. Formulas corrected. Excel closes `=SUM(A2` by itself and
  offers a correction for others (`==1+1`, `=SUM(1,2))`). zcel stays in
  the entry with an error.~~ Done 2026-12-27:
  `zcel_core/src/formula/mend.rs` closes brackets and quotes when that
  alone makes the formula good, and for the known slips a question offers
  the correction; No goes back to the entry. The results are Excel's for
  44 of the slips in `tools/oracle/windows/slips-cases.txt`, tests in
  `mend.rs` and by keys in `zcel/src/workbook/entry_tests.rs`. Alerts are
  off where Excel was watched, so which corrections it asks about first is
  by its documentation. Left: the slips listed in `docs/limitations.md`.
  Reviewed the same day: brackets typed into a text left open
  (`=COUNTIF(A1:A3,">1)`) were taken into it without a word, and are now
  asked about, as is every other closing Excel does not make just so.
- **M** D6. Options people look for: the default font and size, sheets in
  a new book, default folder and format, direction after Enter, fixed
  decimals, separators. zcel's Options has General, Formulas, Proofing,
  Save and Advanced with none of them. Excel's own default is Aptos
  Narrow 11 now and zcel's Calibri 11: **owner's decision**, since
  neither font may be shipped. Test: each setting survives a restart and
  acts on a new book. Files: `zcel/src/workbook/options.rs`,
  `settings.rs`.
- **L** D7. The user's own ribbon and Quick Access Toolbar, and the lists
  of the last undo steps under Undo and Redo; pinned files and a search
  box on the Open page. zcel has none. Start with the toolbar (add from
  the context menu, order, reset). Test: settings saved, read, reset; an
  unknown command in the settings is skipped. Files:
  `zcel/src/ribbon/`, `settings.rs`, `workbook/backstage/`.
- **M** ~~D8. The AutoFilter list by year, month and day for dates, Sort by
  Color in it, and "Oldest to Newest" in the Sort dialog, which calls
  dates "Smallest to Largest". Excel has all three; zcel's date list is
  flat.~~ Done 2026-12-28: the dialog's words and the tree of dates
  (`workbook/filter_dates.rs`) came first, then Sort by Color in the
  filter's list with Custom Sort after the colours
  (`workbook/filter.rs`), and Sort in the cell menu with Put Selected
  Cell Color, Font Color and Formatting Icon On Top, which ask the Sort
  Warning where Excel does. No Fill, Automatic and No Icon sort too, in
  the Sort dialog as well, and colours of conditional formats count. The
  orders are those `tools/oracle/windows/sort-by-color.ps1` read in Excel,
  tests in `state/data.rs`, by keys in `workbook/filter.rs`. Left: Excel's
  names for colours and icons.
- **S** ~~D9. Find and Copy on big sheets. Typing in Find searches the
  whole sheet at every letter to show "3 of 12" (`match_count` in
  `find.rs`), 1.6 s a letter over 2 million cells. Excel searches when
  asked. Copy takes 5.9 s, as it writes the text at once.
  Needs: the count off the window's thread and after a pause; the text of
  a large copy made there too. Test: `zcel_io/benches/grid.rs`. Files:
  `zcel/src/workbook/find.rs`, `clipboard.rs`.~~ Done 2026-12-28. More than
  20,000 cells are counted beside the window once typing has rested for a
  quarter of a second, and no longer when the text, the book or the dialog
  goes; Find Next walks to the first match. The cells and the text of a
  copy of more than 20,000 fields are made when something asks for them,
  from the book as it was (`state/copied.rs`), and the text is put on the
  clipboard as soon as another thread has made it
  (`workbook/clipboard_text.rs`). A million cells, in `benches/grid.rs`
  before and after: Copy 2.45 s and 40 ms, its text 174 ms beside the
  window, Find Next 460 ms and less than 0.1 ms (520 and 89 ms when there is
  no match), the count 440 and 96 ms. Tests in those files, in
  `workbook/find.rs` and in `zcel_core/src/search.rs`. Left: Find Next goes
  through a whole sheet in the window's thread when nothing matches.
- **S** ~~D10. Go To and the Name Box take several areas (`A1,C3`) and
  names with them; both refuse now. Test: the selection of `A1,C3:D4`.
  Files: `zcel/src/state/navigation.rs`, `state/areas.rs`,
  the name box.~~ Done 2026-12-28: `Book::areas_meant_by` reads them and
  `state/names.rs` goes there; tests
  `several_areas_are_gone_to_with_names_among_them` and, by keys, the one
  in `workbook/go_to.rs`. Left: an intersection typed with a space.
- **S** ~~Dragging the edge of one of several selected columns or rows
  sizes them all, a double click fits them all, and a tip says the size.~~
  Done 2026-12-28: `GridState::end_col_resize` and `end_row_resize` in
  `state/sizes.rs`, the tip in `workbook/line_sizes.rs`, whose tests drag
  with the mouse: areas apart, the whole sheet, columns dragged shut, one
  undo step. The tip's words are Excel's as they are commonly seen; they
  were not read off a running Excel.
- **M** ~~D11. Quick Analysis (Ctrl+Q and the button at the corner of a
  selection): formats, charts, totals, tables and sparklines, all of
  which zcel has. After D1. Files: a new
  `zcel/src/workbook/quick_analysis.rs`.~~ Done 2026-12-28:
  `zcel_core/src/quick_analysis.rs` has what is offered and what the totals
  write, held against Excel 365 by `tests/quick_analysis_oracle.rs`
  (`tools/oracle/windows/quick-analysis.ps1`); `state/quick_analysis.rs`
  what a choice does, `state/preview.rs` the sheet shown with a choice and
  not changed, `workbook/quick_analysis.rs` the button and its callout.
  Decided: charts and tables are shown on the sheet, where Excel shows a
  picture of them over the callout; totals replace what is under or beside
  the cells without asking, as one step. Left: what `docs/limitations.md`
  lists under Quick Analysis.

### 0.5-E. Dialogs finished

Exit: no everyday dialog needs a reference typed by hand or a second
dialog to do what Excel does in one.

- **M** ~~E1. Ranges picked on the sheet from every box that takes a
  reference: validation, conditional formats, names, print areas and
  titles, PivotTable, Goal Seek, Subtotal, the functions' arguments.
  zcel has it for charts and a few more. Needs: the one of the charts
  made a part of `dialog_field`, folding the dialog away while picking.
  Test: one shared test run over every such box. Files:
  `zcel/src/workbook/dialog_field.rs`, then one line in each dialog.~~
  Done 2026-12-28: `Workbook::dialog_ref_field`
  (`zcel/src/workbook/range_pick.rs`) is the box, and what is written
  into it is in `zcel/src/state/range_pick.rs`: other sheets' names, R1C1
  and the formula language, F4, the arrows, Shift and Ctrl, whole rows and
  columns. The charts' own picker is gone. Every such box has it, those of
  Solver, scenarios, Consolidate, Advanced Filter, Text to Columns, the
  Analysis ToolPak, forecasts, sparklines, tables, watches, editable
  ranges, custom lists and form controls too. Subtotal has no reference
  box, in Excel either. Held by
  `every_box_that_takes_a_reference_takes_cells_from_the_sheet`
  (`range_pick_tests.rs`), which a new dialog's boxes are added to.
- **M** E2. Find by format, in notes and comments, and by columns; the
  format chosen from a cell. Test: Excel's `Find` with
  `SearchFormat`. Files: `zcel/src/workbook/find.rs`, the search in
  `zcel_core`.
- **S** ~~E3. Rules Manager: "Applies to" changed in place, the rules of
  the selection or another sheet, Apply. Test: a rule's range changed,
  saved, read by Excel. Files: `zcel/src/workbook/conditional.rs`.~~
  Done 2026-12-28: `zcel/src/workbook/conditional/manager.rs` over
  `zcel/src/state/rule_manager.rs`, where every change is made in a copy
  of the rules that OK and Apply put into the workbook as one step. The
  dialog opens on the rules of the selection, as Excel's does. A rule
  given other cells has its formulas rewritten as Excel rewrites them. A
  rule of plain division, `=3/4/2024`, keeps its `=` in Edit Rule, where
  OK turned it into a date. Held by the tests of both files and by
  `zcel_io/tests/conditional_ranges.rs`, whose files Excel read.
- **S** ~~E4. Validation messages of several lines, and "Apply these
  changes to all other cells with the same settings". Test: a message
  with a line break read by Excel. Files:
  `zcel/src/workbook/validation.rs`.~~
  Done 2026-12-28, as Excel was seen to do both: Enter breaks the line in
  either message, and the box ticked selects every cell of the sheet with
  exactly the same settings, which OK then changes in one step
  (`GridState::select_same_validation`). Held by the tests of
  `workbook/validation.rs` and by `zcel_io/tests/excel_validation.rs`;
  Excel read the line breaks from an .xlsx and an .xlsb.
- **S** ~~E5. Names and small faults: values and the filter in Name
  Manager, a question before Define Name overwrites a name, the cell's
  own code shown and selected in the Custom list, Insert Function's
  opening text cut off. Files: `zcel/src/workbook/names.rs`,
  `format_cells/number.rs`, `function_dialogs.rs`.~~
  Done 2026-12-28, each as Excel was seen to do it. The Name Manager has
  the Value column, the Filter menu, the tables' names and the box under
  the list in which a reference is changed (`zcel/src/state/name_manager.rs`
  and `workbook/names.rs`). New Name refuses a name that is there: Excel
  leaves that name as it was and comes back to the dialog, so there is no
  question to answer. Format Cells opens the Custom list on the cell's own
  code, and Insert Function's box wraps its text on two lines. Held by the
  tests of those files. Left: a name's comment is not edited.
- **L** ~~E6. Sheets moved or copied to another open workbook, and copies
  that keep PivotTables, slicers and timelines.~~ Done 2026-12-28. What a
  copy takes along and how its formulas change is
  `zcel_core/src/book/across.rs`, after Excel 365's `Sheet.Copy` and
  `Sheet.Move` on the same files. What zcel keeps and shows nowhere
  (printer settings, ActiveX controls, queries, PivotTable records) is
  copied in the file: before a save each copy gets the parts of its
  original under names of their own (`zcel_io/src/package/grafts.rs`), so
  the original may go afterwards. The dialog with "To book" is
  `zcel/src/workbook/move_copy.rs`, the steps `state/move_copy.rs`.
  Tests: `book/across_tests.rs`, `zcel_io/tests/sheets_copied.rs` (18
  workbooks in .xlsx, .xlsb, .xls and .ods, both workbooks saved three
  times, the original deleted between; Excel opened the copies made
  within a workbook and in another without a repair), and the dialog's own.
  Decided: taking sheets to another workbook is one step to undo in each
  of the two, though Excel cannot undo it; No to the question about a name
  brings it as `Name_2`, where Excel asks for one; a 3-D reference keeps
  reading the sheets it read, where Excel's copy has `#REF!`; an ActiveX
  control is copied as itself, where Excel's automated copy is a picture;
  a workbook without a file is linked to by the name in its title.
  Left: a tab dragged to another window; a sheet's own macros; tables
  mapped to XML; a slicer whose table stays behind, which Excel keeps
  though it filters nothing. Excel's question about names was not seen, as
  an automated Excel asks nothing.
- **M** E7. Printed pages: notes and comments (at the end or as shown), rich text in
  the PDF with its own runs, SVG pictures printed. Test: the text runs of
  the PDF. Files: `zcel/src/workbook/print.rs` and the PDF writer.
- **S** E8. Insert Hyperlink with a file chooser, a place in the
  workbook from a list, and a ScreenTip. Test: the tip read by Excel.
  Files: `zcel/src/workbook/links.rs`.

### 0.5-F. Reach

- **S** ~~F1. A tool that pictures zcel. Nobody on the team sees most
  dialogs drawn. The survey's scratch driver worked: a build with GPUI's
  `test-support`, `Window::render_to_image`, a script of actions, on the
  private desktop of `tools/excel_equation/rundesk.ps1`. Needs: a cargo
  feature of the app (never on in a release), `Cargo.lock` with what it
  pulls in, a small script and a page of the README; a fresh start for
  each picture, as Escape sent by the driver did not close a dialog. Work
  only in a private folder: pictures show paths and the user's name and
  are not committed. Test: the tool refuses any other desktop. Files:
  `Cargo.toml`, `zcel/src/main.rs`, `tools/zcel_shots/`. Do it first:
  every item with a dialog can then be looked at.~~ Done
  2026-12-27: `tools/zcel_shots/shots.ps1` with its page, over
  `zcel/src/workbook/shots.rs` and `shots/desk.rs` behind the cargo
  feature `shots`. A script of steps drives the window, with a zcel
  started afresh for each part, and chooses the book, the theme, the
  scale (100% to 400%, whatever the screen has) and the size. The build
  refuses every desktop but one of `rundesk.ps1`'s that is not on the
  screen, before it opens anything, and does not compile for a release.
  It can reach neither the clipboard, which private desktops share with
  the user's, nor another program, and Insert > Screenshot finds windows
  drawn for it there. Pictures are refused a folder in a repository. The
  release's dependencies are the same crates with the same features;
  `Cargo.lock` gained two optional edges between crates it had. Held by
  the tests of `workbook/shots.rs` and `shots/desk.rs`.
- **S** F2. Pinch to zoom. `docs/limitations.md` says it waits on GPUI,
  but `gpui-pre-windows` 0.3.12 sends pinches from a touchpad and `on_pinch`
  exists. Test: a pinch event in a window test, by hand once. Files: the
  grid's input in `zcel/src/`, `docs/limitations.md`.
- **L** F3. Touch and pen on Windows: scroll with a finger, tap, the
  round selection handles, larger spacing. GPUI has no `WM_POINTER`; this
  starts with a change there. Split before starting.
- **M** F4. A screen reader listened to. The tree is tested, but nobody
  has heard it. Needs a person with Narrator and NVDA to do ten of the
  survey's tasks and write down what is said, then access keys told, and
  what they find. Files: `zcel/src/workbook/a11y.rs`, `a11y_shell.rs`.
- **L** F5. Right-to-left and joined scripts in cells and PDF pages.
  Excel shapes Arabic and Hebrew; zcel's PDF does not. Test: glyph runs
  against a shaping library's. Files: the PDF writer, the grid's text.

### 0.5-G. The owner's to decide

None of these can start on an engineer's word.

- **M** G1. Network: IMAGE and WEBSERVICE, still open from 0.4-K.
  Recommended: IMAGE behind a setting that is off and a question for each
  workbook; WEBSERVICE not planned.
- **M** G2. Signing: a certificate for Windows (without one SmartScreen
  warns each new user) and notarisation on macOS. Costs money and needs a
  legal name.
- **M** G3. Publishing: the 0.4 release, an MSI, arm64 builds, package
  managers. After G2.

## Compatibility testing

This section records how we probe Excel and what is needed on a development
machine.

**What is already available on the primary development Mac (checked
2026-11-08):**

- Microsoft Excel 16.114.4. It is scriptable: `osascript` can launch it, make
  a workbook, set a formula, read the computed value and quit. This is the
  oracle. Excel's AppleScript dictionary is at
  `/Applications/Microsoft Excel.app/Contents/Resources/Excel.sdef`.
- `xmllint`, `unzip`, `zipinfo`, `jq`, `rg`, `hyperfine`, `uv`, `node`, `nix`.

**Worth adding (none are required to start M0):**

| Tool | Why | How |
| --- | --- | --- |
| LibreOffice (headless) | Second opinion on rendering and formula results, and a producer of non-Excel fixtures; `soffice --headless --convert-to` recalculates and converts in batch | `nix-shell -p libreoffice-bin` on macOS |
| openpyxl (Python) | Inspect and generate xlsx packages quickly in test scripts, independent of calamine and rust_xlsxwriter | `uv run --with openpyxl script.py`, no install step |
| ECMA-376 XSD schemas | Validate the XML zcel writes with `xmllint --schema` before Excel ever sees it | Download the transitional schemas from ECMA into `tools/schemas/` |
| cargo-nextest | Faster, better-isolated test runs | `cargo install cargo-nextest` or nix |
| cargo-fuzz | Fuzz the formula parser, the CSV reader and the xlsx readers with the corpus as seeds | `cargo install cargo-fuzz`; needs nightly |
| cargo-insta | Snapshot the XML zcel writes so unintended output changes are visible in review | `cargo install cargo-insta` |
| criterion or divan | Benchmarks for M5 | dev-dependency only |
| cargo-deny | Advisory and licence checks in CI | `cargo install cargo-deny` |
| Numbers | Third producer for fixtures | App Store, optional |
| Excel for Windows | Formats, fonts and some functions differ; CI already builds on Windows | A VM or a GitHub Actions `windows-latest` runner with Office is not available; use a colleague's machine or a licensed VM |

**Public test corpora** worth mining for fixtures (check each licence; some
contain user-submitted files of unclear provenance):

- rust_xlsxwriter and XlsxWriter `test/comparison/xlsx_files`: hundreds of
  Excel-authored reference files built for byte comparison of writer output.
  The most directly useful for our writer.
- calamine `tests/`: fixtures for the reader our tests compare with.
- openpyxl `tests/data`, ExcelJS `spec/integration/data`, ClosedXML
  `ClosedXML.Tests/Resource`: focused files for styles, CF, validation,
  tables, images (MIT).
- LibreOffice `sc/qa/unit/data`: hundreds of regression files including
  function test sheets that compute pass or fail in-sheet (MPL-2.0).
- Apache POI `test-data/spreadsheet`: large, varied, including formula
  evaluation data (Apache-2.0; individual files vary).
- SheetJS `test_files`: very broad multi-format corpus (mixed licences).
- IronCalc: a Rust engine with xlsx-driven formula tests (MIT or Apache).
- Enron and FUSE corpora: real-world spreadsheets for robustness and fuzz
  seeds (research licences; privacy concerns).

**The test pyramid we are building toward:**

1. Unit tests inside each crate (today: 752 across the workspace).
2. Snapshot tests of written XML (insta).
3. Round-trip tests: load, save, load, compare the model (today:
   `tests/corpus.rs` over every corpus file), plus the part-level diff of
   the two packages in `tests/passthrough.rs`.
4. Cached-value comparison: zcel's results versus the values Excel stored in
   every fixture (today: 577 cells, 96 formulas, no mismatches).
5. Oracle tests, run locally or on a self-hosted runner: Excel opens
   zcel's output without repair, and Excel's recalculated values match
   zcel's (today: Excel for Windows opens every file zcel resaves or
   writes for it, nightly and on labelled pull requests, in
   `excel-oracle.yml` on the w11 runner; Excel for Mac and the value
   comparison are still by hand, with `just oracle open` and
   `just oracle dump`).
6. Property tests for the parser, addressing and reference adjustment; fuzzing
   for every reader.
7. Benchmarks with regression thresholds (today: `just bench`, and
   `just perf-check` in CI).

## Sequencing summary

| Order | Milestone | Why here |
| --- | --- | --- |
| 1 | M0 Trust | Stops silent data loss and gives every later milestone an oracle. Mostly S and M items. |
| 2 | M1 Look right | Row heights and wrap text are the most visible defects, and every overlay depends on row geometry. |
| 3 | M2 Keep everything | Package pass-through is the biggest architectural change; do it before more features pile onto the from-scratch writer. |
| 4 | M3 Feel native | Daily-use ergonomics; largely independent of the engine so it can interleave with M4. |
| 5 | M4 Compute right | Breadth work that is easy to parallelise across contributors once the parser accepts every reference form. |
| 6 | M5 Stay fast | Needs the benchmark harness from M0 and the data structures settled by M1 and M2. |
| 7 | M6 Beyond the grid | Tables, charts, print. Large, self-contained features. |
| 8 | M7 Ship it | Packaging and releases can start any time; listed last only because the first public release should follow M1 and M2. |
| 9 | 0.2-A Trust what 0.1 writes | The charts, comments and pivot writers added for 0.1 have not been opened by Excel; fidelity before features again. |
| 10 | 0.2-B Finish the editing | Features that display but cannot be fully edited; the most visible gaps for daily use. |
| 11 | 0.2-C Engine | Shared formula trees are the last open engine item; can run alongside 0.2-B. |
| 12 | 0.2-D Platform | Independent of the rest; pick up between larger items. |
| 13 | 0.2-E Accessibility | Unblocked by gpui-pre; the GPUI move is the cost, so measure it before committing to 0.2. |
| 14 | 0.3-A to C | The data loss, editing and engine gaps recorded on 0.2 items; done but for what waits on others. |
| 15 | 0.4-A Engine | Missing functions and the calculation features later groups build on; `zcel_core` alone, so it starts now beside the Fluent plan. |
| 16 | 0.4-B Data loss | What a load and save of Excel's files still drops, and the formats read only in part; `zcel_io` and the model, so it starts now too. |
| 17 | 0.4-C Everyday editing | AutoSum, Format Painter, fills, Insert Function, several areas: the gaps met daily. Needs the ribbon and dialogs of F1 and F2. |
| 18 | 0.4-D Data tools | Remove Duplicates, Text to Columns, outlines, Subtotal, filters, what-if, Flash Fill. |
| 19 | 0.4-E Views | Page Break Preview and Page Layout, right-to-left sheets, custom views, windows. |
| 20 | 0.4-F Auditing | Arrows, error checking, Evaluate Formula, Watch Window, on 0.4-A's APIs. |
| 21 | 0.4-G Drawings | Shapes, text boxes, form controls and pictures that files already hold. |
| 22 | 0.4-H Charts | The remaining kinds and elements; the layouts can start now in `zcel_core`. |
| 23 | 0.4-I PivotTables | Slicers, drill-down, filters, PivotCharts, styles. |
| 24 | 0.4-J Formatting | Cell styles, the rest of Format Cells, number formats of other languages, themes. |
| 25 | 0.4-K Less often met | Spelling, links, add-ins shipped with Excel, file formats written, and the rest. |
| 26 | 0.5-F1 Pictures | Lets every later dialog be looked at; a day's work. |
| 27 | 0.5-A Data loss and wrong results | Entries, sorts, saves and prints that go wrong today. Starts with A1, which can end the session. |
| 28 | 0.5-C What the sheet shows | Hashes and level headings are seen on opening a file. |
| 29 | 0.5-B Another country's settings | Most of the world does not write numbers as the United States does; after 0.5-A2. |
| 30 | 0.5-D Every day | Keys, clipboard and helpers. |
| 31 | 0.5-E Dialogs | After E1, one dialog at a time. |
| 32 | 0.5-F Reach, 0.5-G | Touch, screen readers, right-to-left; what waits for the owner. |

Infrastructure items in M7 that are S (release profile, cargo deny, MSRV,
toolchain pin) should be done opportunistically rather than waiting.

The Fluent plan (F0 to F4) is a second track beside the 0.3 plan rather
than a row in this table, since it touches only the app crate. Within it
the order is fixed: F0's tokens and decisions come first, because every
later item draws from them; F1 is what a user sees first; F2 to F4 can
interleave.

The 0.4 plan runs in lanes rather than strictly in order: its section
lists which groups can be worked at once by separate engineers without
touching the same files. 0.4-A and 0.4-B, the chart layouts of 0.4-H
and the engines of Flash Fill and of other languages' number formats
need nothing from the Fluent plan and start now; the rest follows F1
and F2, since nearly every item needs a ribbon control or a dialog
built on F2's controls. `docs/excel-gaps.md` holds the survey behind
it and the features left out by the project's direction.
