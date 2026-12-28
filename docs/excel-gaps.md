# What Excel has and zcel lacks

This is the survey behind the 0.4 plan in `ROADMAP.md`. It lists every
feature of Excel 365 for Windows that zcel does not have, or keeps in a
file without showing or editing it, with what zcel already has towards
it, what it needs, a size and what it waits on. The plan orders these
rows; this page is for looking a gap up.

Surveyed on 2026-12-14 against Excel 16.0 build 20625 (Microsoft 365,
Windows 11) and zcel's `main` at 49ca70a. Sizes are the roadmap's:
**S** under a day, **M** a few days to a week, **L** several weeks,
**XL** more than two months of one engineer's work, to be split before
it starts. Paths are under `crates/` unless they start with `docs/` or
`tools/`.

## How it was found

- **The ribbon.** `docs/design-ribbon.md` maps Excel's 350 ribbon
  controls: 130 run a zcel command, 95 are shown disabled, 100 are left
  out with their groups and 25 are out of scope. The 74 controls built as
  `Run::Missing` in `zcel/src/ribbon/content/` were compared with the
  table by label, not reconciled control by control (contextual tabs
  share some groups' definitions). Each
  disabled or left-out control is named in a row below, under "Ribbon".
- **The limitations page.** Every entry of `docs/limitations.md` that
  describes a missing feature, rather than a difference in one zcel has,
  is a row below.
- **The functions.** 530 candidate names (zcel's 479 from
  `docs/functions.md`, the 502 of Microsoft's alphabetical function list
  cached for `tools/formula_names/microsoft.py`, and a few more) were
  typed into a hidden Excel of our own over COM as `=NAME()`: Excel
  refuses a known name called with too few arguments and takes an
  unknown one as `#NAME?`. The members of `Application.WorksheetFunction`
  were listed the same way. Excel knows 524 of the names, and 11 more
  (the Thai functions and `USDOLLAR`) found among those members; zcel
  has 479. The probe script was kept out of the repository, as the
  other probe scripts are.
- **A load and save.** Excel made two workbooks over COM: one with a
  feature on each sheet (row and column groups, Subtotal, a data table,
  scenarios, shapes, a text box, a connector, a group, SmartArt, a
  waterfall chart, a table with a slicer, a PivotTable with a timeline,
  form controls, cell checkboxes, cell styles, a custom view, a watch, a
  Page Layout view, a right-to-left sheet in Page Break Preview, an
  ignored error, Consolidate, an advanced filter, a changed theme), and
  one with cell formats and settings (a gradient fill, Center Across
  Selection, Fill alignment, an accounting underline, a superscript
  cell, right-to-left reading order, `[DBNum1]` and era formats, zeros
  and headings hidden, a sheet background, a chart sheet, precision as
  displayed, Automatic except for data tables). `cargo run -p zcel_io
  --example resave` loaded and saved each untouched, and the two
  packages were compared element by element and attribute by attribute.
  What zcel dropped is under "Lost on save". Everything else was kept.
- **The code.** `zcel_core`, `zcel_io` and the app were searched for
  each feature (its OOXML element, its Excel name, its likely type).

## Counts

| Area | S | M | L | XL | Rows |
| --- | --- | --- | --- | --- | --- |
| Lost on save | 5 | 3 | 0 | 1 | 9 |
| Functions | 4 | 5 | 1 | 0 | 10 |
| Calculation | 3 | 4 | 0 | 0 | 7 |
| Editing | 3 | 8 | 1 | 0 | 12 |
| Data tools and what-if | 3 | 6 | 3 | 1 | 13 |
| Views and windows | 3 | 3 | 3 | 0 | 9 |
| Formula auditing | 1 | 4 | 0 | 0 | 5 |
| Drawings | 4 | 8 | 5 | 1 | 18 |
| Charts | 1 | 8 | 2 | 0 | 11 |
| PivotTables and slicers | 2 | 7 | 1 | 0 | 10 |
| Formatting, styles and themes | 0 | 3 | 3 | 0 | 6 |
| Review and proofing | 1 | 4 | 1 | 0 | 6 |
| Files and options | 2 | 1 | 4 | 1 | 8 |
| **All** | **32** | **64** | **24** | **4** | **124** |

## Lost on save

What the load and save above dropped. All but the last are data-loss
risks that `docs/limitations.md` does not yet name. None needs the interface: the
model and the writer keep it first, and the feature that shows or edits
it comes later in the plan.

| Gap | What Excel wrote | What zcel wrote | Where | Size | Plan |
| --- | --- | --- | --- | --- | --- |
| Row and column groups | `outlineLevel` and `collapsed` on rows and `<col>`, `outlineLevelRow` and `outlineLevelCol` on `sheetFormatPr` | none of them: the groups are gone, the hidden rows stay hidden | `zcel_io/src/cells.rs` (`RowRecord` reads `hidden`, `s`, `ht` only), `zcel_io/src/layout.rs` | M | 0.4-B |
| Data tables | `<f t="dataTable" ref="B6:B8" dt2D="0" dtr="0" r1="A1"/>` | the values alone; the table no longer recalculates | `zcel_io/src/cells.rs`, `zcel_io/src/arrays.rs` | S | 0.4-B |
| "Automatic except for data tables" | `calcMode="autoNoTable"` | automatic | `zcel_io/src/names.rs`, `zcel_io/src/package.rs` (`CALC_ATTRIBUTES`) | S | 0.4-B |
| Each cell's named style | `xfId` on every `cellXfs/xf` (Good, Heading 1, a custom style) | `xfId="0"`: the cells keep their look as direct formatting and lose the style | `zcel_io/src/styles.rs`, `zcel_core/src/style.rs` | M | 0.4-B |
| Cell formats the model has no field for | `horizontal="centerContinuous"`, `horizontal="fill"`, `readingOrder="2"`, `u val="singleAccounting"` (and `doubleAccounting`), `vertAlign` on a cell's font, `<gradientFill>` | Center, General, nothing, single (double), nothing, no fill | `zcel_core/src/style.rs` (`HAlign`, `Underline`, `CellStyle`), `zcel_io/src/styles.rs` | M | 0.4-B |
| `[DBNum1]` to `[DBNum4]` number formats | `[DBNum1][$-411]General` | the format dropped; the cell is General | `zcel_core/src/format.rs` | S | 0.4-B |
| Cell checkboxes | an `xfpb:xfComplement` extension on the cell's `xf` (with the feature property bag part) | the extension dropped: the cells are plain TRUE and FALSE | `zcel_io/src/styles.rs` | S | 0.4-B |
| An advanced filter | `_xlnm._FilterDatabase` and `sheetPr filterMode="1"` | both dropped (the rows stay hidden, the `Criteria` name stays) | `zcel_io/src/package.rs` (`merge_sheet_pr`), `zcel_io/src/names.rs` | S | 0.4-B |
| Objects in `.xls`; shapes, controls and PivotTables in `.ods` | charts, pictures, tables and the rest | of `.ods`, all but shapes, form controls, PivotTables, macros and links to other files; of `.xls`, all but charts, pictures, shapes, tables, PivotTables and macros; `.xlsb` is read in full but for PivotTables, connections and custom views; already a "Data-loss risk" in `docs/limitations.md` | `zcel_io/src/lib.rs` | XL | 0.4-B |

Kept by the same load and save, and so not data loss: slicers, the
timeline, shapes, the text box, connector and group, SmartArt, the
waterfall chart, form controls, the custom view, scenarios, the watch,
the ignored error, Consolidate's settings, the right-to-left and Page
Layout and Page Break Preview views, hidden zeros and headings, the
sheet background, the chart sheet, precision as displayed and the
changed theme. zcel shows none of them; they are rows below.

## Functions

Excel knows 56 names zcel does not: 45 of the candidates, and the 11
found among `WorksheetFunction`'s members. Sixteen are out of scope, with
the reason under "Not planned": the seven CUBE functions, RTD, CALL,
REGISTER.ID, STOCKHISTORY, FIELDVALUE, TRANSLATE, DETECTLANGUAGE and PY.
The other 40 are below, with JIS, which Microsoft lists and this English
Excel does not take (it belongs to double-byte editing languages).
EUROCONVERT is listed and unknown here (an add-in's); COPILOT, ENTITY
and FORMATNUMBER are listed and not in this build. Every other function
on Microsoft's list is in zcel.

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Plan |
| --- | --- | --- | --- | --- | --- | --- |
| AMORDEGRC, AMORLINC | French depreciation by period, with Excel's rounding and coefficients | the other depreciation functions in `zcel_core/src/formula/eval/financial.rs` | two functions; Excel's results over the bases and periods as the oracle | S | none | 0.4-A |
| BESSELI, BESSELJ, BESSELK, BESSELY | modified and ordinary Bessel functions of integer order | the engineering set in `formula/eval/engineering.rs` | the series and recurrences; Excel's values to its 9 or so digits | S | none | 0.4-A |
| FACTDOUBLE, MULTINOMIAL, ISO.CEILING, ECMA.CEILING | double factorial, multinomial coefficient, ceiling to a multiple away from zero | FACT, COMBIN, CEILING.MATH in `formula/eval/math.rs` | four functions | S | none | 0.4-A |
| FORECAST.ETS, .CONFINT, .SEASONALITY, .STAT | additive triple exponential smoothing (AAA) with detected seasonality, aggregation of duplicate dates and filling of gaps | the four functions in `formula/eval/ets.rs`, with the season given or clear | the season Excel finds in every series; timelines without a constant step | M | none | 0.4-A |
| ~~GETPIVOTDATA~~ Done 2026-12-23 | a value from a PivotTable by field and item names, `#REF!` when the table does not show it | the refreshed tables, their items and subtotals in `zcel_core/src/book/pivots.rs` | the lookup over the table's laid-out lines; the dependency on the table's cells | M | none | 0.4-A |
| ASC, DBCS, JIS, PHONETIC, LENB, LEFTB, MIDB, RIGHTB, FINDB, SEARCHB, REPLACEB | full- and half-width conversion, phonetic text, and byte counts where the default language is double-byte | LEN and the rest in `formula/eval/text.rs`; phonetic runs kept in `zcel_core/src/rich.rs` | the width tables, the byte rule, phonetic guides read from runs | M | none | 0.4-A |
| BAHTTEXT, the ten Thai functions, USDOLLAR | Thai number words, Thai digits and calendar; USDOLLAR is DOLLAR's old name | DOLLAR, TEXT | the functions; Excel's values for the Thai ones | M | none | 0.4-A |
| ENCODEURL | percent-encodes text | text functions | one function | S | none | 0.4-A |
| FILTERXML | an XPath query over XML text, spilling its results | dynamic arrays, `formula/eval/dynamic.rs` | an XPath 1.0 subset on a small XML reader in `zcel_core` | M | none | 0.4-A |
| IMAGE, WEBSERVICE | a picture in a cell from a URL; the text a URL returns | none | fetching over the network (off until allowed), pictures in cells | M | pictures in cells | 0.4-K |

## Calculation

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Plan |
| --- | --- | --- | --- | --- | --- | --- |
| Computing data tables | `{=TABLE(row_input, col_input)}` fills a block by substituting each input and recalculating; skipped in "Automatic except for data tables" | the dependency graph and recalculation, `zcel_core/src/book/calc.rs`, `book/deps.rs` | a table formula kind, its evaluation by substitution, the calc mode | M | the data table kept (0.4-B) | 0.4-A |
| Goal Seek's search | changes one cell until a formula reaches a value, within 100 iterations and 0.001 | recalculation of one cell's dependents | the search Excel runs (its iteration results as the oracle) | S | none | 0.4-A |
| Direct precedents and dependents | the cells, names and other sheets a formula reads, and the formulas reading a cell | `book/deps.rs` | a query returning them by sheet, as the arrows need | S | none | 0.4-A |
| Error-checking rules | the background rules of Options (formulas resulting in errors, number stored as text, inconsistent formula, formula omitting adjacent cells, unlocked formulas, formulas referring to empty cells, two-digit years, invalid data, misleading number formats, inconsistent table formula) | `ignoredErrors` kept by `zcel_io/src/package.rs`; validation in `zcel_core/src/validation.rs` | the rules over a sheet, cheap enough for the visible cells | M | none | 0.4-A |
| Formula step evaluation | Evaluate Formula's steps: the next part to compute underlined, Step In to a precedent's formula | the evaluator, `zcel_core/src/formula/eval.rs` | an evaluator that reduces one node at a time and reports its text span | M | none | 0.4-A |
| Precision as displayed | stores each value as its format shows it | `fullPrecision` kept; formats in `format.rs` | rounding on entry and calculation when set | S | none | 0.4-A |
| R1C1 reference style | formulas shown, typed and copied as `R[-1]C` | R1C1 in INDIRECT and names (`formula/parse.rs`) | formula text written and read in R1C1, the option, column headers as numbers | M | none | 0.4-A |

## Editing

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| AutoSum | Alt+= sums the run of numbers above or to the left (or each column of a selection), with Average, Count, Max, Min | function entry, `zcel/src/state/formula_aids.rs` | Excel's range guess; the split button | S | none | Home > AutoSum, Formulas > AutoSum | 0.4-C |
| Format Painter | copies formats once, or until Esc after a double-click | Paste Formats, `zcel/src/state/clipboard.rs` | the painter mode and cursor | M | none | Home > Format Painter, mini toolbar | 0.4-C |
| ~~Several areas selected~~ Done 2026-12-23 but for charts, AutoSum and the selection in the file | Ctrl+click and Shift+F8 add ranges; formatting, clearing, charts and sparklines take them all | one range, `zcel/src/state.rs` | a selection of areas through every command that reads one | L | none | (sparkline grouping in steps, `docs/limitations.md`) | 0.4-C |
| Fill Up, Left, Across Worksheets, Series, Justify; custom lists | the Fill menu and the Series dialog (linear, growth, dates by unit, trend, stop value); lists edited in Options | Fill Down and Right, the handle's series, `zcel_core/src/fill.rs`, `zcel/src/state/fill.rs` | the commands, the dialog, a list editor | M | none | Home > Fill | 0.4-C |
| Go To Special and Find & Select | selects every area found, objects, precedents and dependents | the other kinds, one area selected of several, `zcel_core/src/book/special_cells.rs` | several areas; the precedents search; objects | S | several areas | Home > Find & Select | 0.4-C |
| ~~Copy as Picture~~ Done 2026-12-25, Linked Picture 2026-12-27 | Picture and Linked Picture of the Paste menu, Copy as Picture | `workbook/copy_picture.rs`, `zcel_io/src/range_picture.rs` | the Camera button, and changing the cells a linked picture shows | S | none | Home > Copy, Paste | 0.4-C |
| ~~Office Clipboard~~ Done 2026-12-24 | a pane of the last 24 copies to paste from | `workbook/office_clipboard.rs` | none | M | none | Home > Clipboard launcher | 0.4-C |
| ~~Sorting by columns, font colour, icon, custom list~~ Done 2026-12-23; the lists are in the Order box | Sort Options left to right, and Sort On Font Color and Cell Icon, Order by a custom list | rows by values or fill colour, `zcel_core/src/book/sort.rs` | the three keys and the orientation | M | none | Data > Sort | 0.4-C |
| ~~Define Name, Create from Selection, Use in Formula~~ Done 2026-12-23 | names from a dialog, from labels, and pasted into a formula | Name Manager, `zcel/src/workbook/names.rs` | the three commands | S | none | Formulas > Defined Names | 0.4-C |
| Commands over what zcel has | Top, Middle and Bottom Align, Orientation, indents, Accounting and Comma Style, the Bottom Border half, Double Underline, Clear Comments and Notes, Clear and Reapply filter, AutoFit, Default Width, Move or Copy, Lock Cell, Gridlines and Headings Print, Scale to Fit, Margins, Orientation and Size lists, Calculation Options items, Previous and Next Comment and Note, Show All Notes, one-step Bring Forward and Send Backward, Change Data Source | each feature in the model (alignment, indent, page setup, filters, notes, drawings) | an action and its ribbon control each | M | the ribbon (F1) | Home, Page Layout, Formulas, Data, Review | 0.4-C |
| ~~Insert and Delete Cells' formats; moves that overwrite~~ Done 2026-12-23 | inserted cells take the format beside them; a drag asks before overwriting; a cut pasted over cells makes formulas reading them `#REF!` | `zcel_core/src/book/insert_cells.rs`, `zcel/src/state/shift.rs` | the three rules | S | none | none (`docs/limitations.md`) | 0.4-C |

## Data tools and what-if

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Remove Duplicates | deletes rows whose chosen columns repeat an earlier row, and says how many went | duplicate rules in `zcel_core/src/conditional.rs`, tables in `book/tables.rs` | the operation and its dialog | S | none | Data, Table Design | 0.4-D |
| Text to Columns | splits a column by delimiters or fixed widths, each column typed (General, Text, Date order, Skip) | the delimited reader `zcel_core/src/delimited.rs` and the import dialog `zcel/src/workbook/text_import.rs` | the wizard over cells; per-column types, which CSV import lacks too | M | none | Data > Text to Columns | 0.4-D |
| ~~Flash Fill~~ Done 2026-12-23 but for filling as a column is typed | Ctrl+E fills a column from examples by inferring a program of substrings, case and concatenation | none | an inference engine in `zcel_core`, tried against Excel's `Range.FlashFill` on a corpus of examples | L | none | Data, Home > Fill | 0.4-D |
| Advanced Filter, Clear, Reapply | filters in place or copies out by a criteria range, unique records only | AutoFilter, `book/filter.rs`; criteria ranges for the database functions, `formula/eval/criteria.rs` | the filter, its names (`Criteria`, `Extract`, `_FilterDatabase`) | M | the filter's state kept (0.4-B) | Data > Sort & Filter | 0.4-D |
| Consolidate | sums (or another function) ranges by position or by labels into one, optionally linked to the sources | `dataConsolidate` kept | the operation and dialog; links make an outline | M | groups | Data > Consolidate | 0.4-D |
| Subtotal | inserts SUBTOTAL rows at each change in a column, a grand total and an outline; Remove All | SUBTOTAL, `formula/eval/aggregate.rs` | the operation and dialog | M | groups | Data > Outline | 0.4-D |
| Group and Outline | rows and columns grouped in up to eight levels, the outline bar with level and +/- buttons, Auto Outline, settings | nothing (lost on save) | the model, the bar beside the headers, the commands | L | groups kept (0.4-B) | Data > Outline | 0.4-D |
| Goal Seek | the dialog and its status box | none | the dialog | S | Goal Seek's search (0.4-A) | Data > What-If Analysis | 0.4-D |
| Data Table | the dialog that writes `TABLE`, and refusing edits inside a table | none | the dialog | S | computing data tables (0.4-A) | Data > What-If Analysis | 0.4-D |
| Scenario Manager | named sets of input values, shown, merged, and summarised in a report sheet or a PivotTable | `scenarios` kept; its protection flag in `book/protection.rs` | the model, the reader and writer, the dialogs, the reports | M | none | Data > What-If Analysis | 0.4-D |
| ~~Forecast Sheet~~ Done 2026-12-23 | a table and a chart of a series forecast by FORECAST.ETS with confidence bounds | line charts | the dialog and what it makes | M | FORECAST.ETS | Data > Forecast | 0.4-D |
| ~~Analysis ToolPak~~ Done 2026-12-24 | the Data Analysis dialog: descriptive statistics, histogram, regression, ANOVA, t, F and z tests, sampling, moving average and others, written as tables | the statistical functions | each tool's output as Excel lays it out | L | none | Data > Analyze (an add-in shipped with Excel, off by default) | 0.4-K |
| ~~Solver~~ Done 2026-12-24 but for the Limits report | optimises a cell by changing others under constraints (simplex LP, GRG nonlinear, evolutionary), with reports | none | three solvers and their reports | XL | none | Data > Analyze (an add-in shipped with Excel, off by default) | 0.4-K |

## Views and windows

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Page Break Preview | the sheet as pages, page numbers behind, breaks and the print area dragged | pagination `zcel_core/src/print/paginate.rs`, breaks `zcel/src/workbook/breaks.rs`; the view kept | the view, dragging, the `view` attribute written | L | none | View > Workbook Views, status bar | 0.4-E |
| Page Layout view | each page with margins, rulers and headers and footers edited in place | print layout `zcel_core/src/print/layout.rs`, `headers.rs`; the view kept | the view and in-place header editing | L | none | View > Workbook Views, status bar | 0.4-E |
| ~~Zeros, headings, formula bar and ruler shown or not~~ Done 2026-12-23 but for the ruler, which waits for Page Layout | Show zeros per sheet, Headings, Formula Bar, Ruler | `showZeros` and `showRowColHeaders` kept, not honoured | honouring and toggling them | S | none | View > Show, Page Layout > Sheet Options | 0.4-E |
| ~~Custom Views~~ Done 2026-12-23 | named sets of hidden rows and columns, filters, print settings and window; refused in a book with a table | `customSheetViews` and the `Z_..._.wvu` names kept | the dialog, showing a view, the writer | M | none | View > Custom Views | 0.4-E |
| Right-to-left sheets | column A at the right, the grid, keys and selection mirrored | `rightToLeft` kept; drawn left to right | the mirrored grid, print and PDF too | L | none | Page Layout > Sheet Right-to-Left (Arabic and Hebrew editing languages) | 0.4-E |
| ~~Window commands~~ Done 2026-12-23 on Windows | Arrange All, Hide and Unhide a window, View Side by Side, Synchronous Scrolling, Reset Window Position | several windows on a book, `zcel/src/workbook/windows.rs` | the commands per platform | M | none | View > Window | 0.4-E |
| ~~Zoom dialog, Zoom to Selection, 10%~~ Done 2026-12-23 | a dialog of sizes, zoom fitting the selection, 10% to 400% | zoom from 25% to 400%, `zcel/src/state/view.rs` | the dialog, the fit, the lower bound | S | none | View > Zoom | 0.4-E |
| ~~Navigation pane~~ Done 2026-12-23 | a pane listing sheets and their objects to go to | the name box | the pane | M | task panes (F2) | View > Show | 0.4-E |
| ~~Focus Cell~~ Done 2026-12-23 | shades the active cell's row and column | none | the drawing and its colour choice | S | none | View > Show | 0.4-E |

## Formula auditing

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Trace Precedents, Dependents and Error; Remove Arrows | blue arrows to precedents and dependents a level at a time, red to an error's source, a sheet icon for other sheets | coloured references while editing, `zcel/src/state/formula_aids.rs` | the arrows over the grid, double-click to follow | M | direct precedents (0.4-A) | Formulas > Formula Auditing | 0.4-F |
| Watch Window | a pane of cells with their sheet, name, value and formula, kept with the book | `cellWatches` kept | the pane, reader and writer | M | task panes (F2) | Formulas > Watch Window | 0.4-F |
| Evaluate Formula | a dialog stepping through a formula's evaluation | none | the dialog | M | step evaluation (0.4-A) | Formulas > Evaluate Formula | 0.4-F |
| Error checking | green triangles, the error's menu (Convert to Number, Ignore Error, Help, Edit), the Error Checking dialog, Options' rule switches | `ignoredErrors` kept | the marks, the menu, the dialog, `ignoredErrors` read and written | M | error-checking rules (0.4-A) | Formulas > Error Checking | 0.4-F |
| Show Formulas widens columns | columns double while formulas are shown | Show Formulas | the width rule | S | none | none (`docs/limitations.md`) | 0.4-F |

## Drawings

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Shapes, text boxes, connectors and groups drawn~~ Done 2026-12-23 but for the rest of this row | effects (shadows, glows, bevels), WordArt's bent text | drawn in grid, preview and PDF (`zcel_core/src/shape.rs`); effects and WordArt's transforms done 2026-12-25 | bevels and rotation in depth | M | none | none (they already show in files) | 0.4-G |
| Making and editing shapes and text boxes | the Shapes gallery, drawing by drag, text typed in a shape, Shape Format (fill, outline, effects, size), WordArt styles | pictures inserted and moved, `zcel/src/workbook/drawings.rs` | the tools, the Shape Format tab | L | shapes drawn | Insert > Shapes, Text Box, WordArt; Shape Format | 0.4-G |
| Arranging objects | Selection Pane, Align, Group, Rotate, one-step Bring Forward and Send Backward | Bring to Front, Send to Back | the pane and commands | M | task panes (F2) | Page Layout, Shape and Picture Format > Arrange | 0.4-G |
| ~~Form controls~~ Done 2026-12-23 but for the rest of this row | check box, option button, list and combo box, spin button, scroll bar, group box, label and button, linked to cells | drawn, worked and saved; Format Control has the Control and Properties tabs (`zcel_core/src/control.rs`, `zcel/src/workbook/form_controls.rs`) | making one, the other tabs of Format Control | M | none | Developer > Insert (Developer is off by default) | 0.4-G |
| ~~Cell checkboxes~~ Done 2026-12-23 but for the rest of this row | Insert > Checkbox makes cells show a box for TRUE and FALSE, toggled by Space or a click | drawn on the sheet and in print, made, toggled and deleted as in Excel | FALSE in every row of a whole column | S | none | Insert > Controls > Checkbox | 0.4-G |
| ~~Picture formatting~~ Done 2026-12-24 but for the rest of this row | crop, rotate, alt text, reset, compress, border and effects | done | Remove Background and what is done to the image itself are the next row; what else differs is in `docs/limitations.md` | M | none | Picture Format | 0.4-G |
| Picture adjustments | Remove Background, Corrections, Color, Artistic Effects, Transparency | Corrections, Color, Transparency and Blur, made as Excel makes them (`zcel_io/src/raster/adjust.rs`) | Remove Background and the other Artistic Effects | L | picture formatting | Picture Format > Adjust | 0.4-K |
| ~~EMF and WMF pictures~~ Done 2026-12-24 | drawn, including previews of embedded objects | drawn on the sheet and in print (`zcel_io/src/metafile.rs`) | the rarer GDI+ brushes | L | none | none (`docs/limitations.md`) | 0.4-G |
| ~~Pictures in cells~~ Done 2026-12-24 but for the rest of this row | Place in Cell, pictures held as rich values in cells, IMAGE | done | IMAGE is kept, not computed | M | none | Picture Format > Place in Cell, Insert > Pictures | 0.4-G |
| ~~Linked pictures and the sheet background~~ Done 2026-12-24 but for the rest of this row | linked pictures shown; a background picture tiled behind the cells | done | pictures cannot be put in as links | S | none | Page Layout > Background | 0.4-G |
| Copying charts and shapes | copied and pasted like pictures | pictures only (`docs/limitations.md`) | parts copied with the drawing | M | none | none | 0.4-G |
| ~~SmartArt shown~~ Done 2026-12-24 but for the rest of this row | the diagram drawn from its saved drawing | done | a diagram saved without its drawing shows as an outline | S | shapes drawn | none | 0.4-G |
| ~~SmartArt made and edited~~ Done 2026-12-27 but for the rest of this row | the layout gallery and text pane | five layouts of zcel's own, the text of any diagram, and an engine for layout definitions (`zcel_core/src/diagram/`, `workbook/diagrams.rs`) | the other layouts, SmartArt Design and Format | M | SmartArt shown | Insert > SmartArt | 0.4-K |
| ~~Symbol~~ Done 2026-12-24 | a dialog of characters by font and subset | the dialog, with recently used symbols and special characters (`workbook/symbol.rs`, `zcel_io/src/characters.rs`) | a font for the symbol in a text box | S | none | Insert > Symbols | 0.4-G |
| ~~Equations~~ Done 2026-12-25 | equations in text boxes, typed in linear form or built | drawn, and typed in linear form after Insert > Equation (`zcel_core/src/math/`, `workbook/equation.rs`) | the Equation tab and its galleries, build-up in place at each space | L | none | Insert > Symbols > Equation | 0.4-K |
| ~~Screenshot~~ Done 2026-12-27 but for the rest of this row | a picture of another window or a clipping | both (`workbook/screenshot.rs`, `workbook/screen.rs`) | capture tried by hand on each platform | S | none | Insert > Screenshot | 0.4-K |
| ~~Signature line~~ Done 2026-12-27 but for the rest of this row | a signature line shape, signed with a certificate | the shape and its setup (`workbook/signature_line.rs`) | signing with the platform's certificates; checking signatures | L | shapes drawn | Insert > Signature Line | 0.4-K |
| Pictures in headers, footers and SVG in print | drawn on the page | kept, not printed | drawing them in print and PDF | S | none | none (`docs/limitations.md`) | 0.4-G |

## Charts

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Doughnut, combo and stacked charts made~~ Done 2026-12-23 but for the rest of this row | bars, pies, doughnuts and scatter series in a combination | every form, and combinations of columns, lines and areas (`zcel_core/src/chart/forms.rs`) | those kinds in Change Chart Type's combo page | M | none | Insert > Charts | 0.4-H |
| ~~Radar, bubble, stock and surface~~ Done 2026-12-23 but for the rest of this row | 3-D bubbles | radars, bubbles, stock charts and contours (`zcel_core/src/chart/`) | their shading | S | none | Insert > Charts | 0.4-H |
| ~~Waterfall, funnel, histogram, Pareto, box and whisker~~ Done 2026-12-24 but for the rest of this row | their options set: bins, totals, quartiles | drawn, made and written, the options read and kept (`zcel_core/src/chart/extended.rs`, `zcel_io/src/chart_ex.rs`) | the Format pane | M | none | Insert > Statistic, Waterfall charts | 0.4-H |
| ~~Treemap and sunburst~~ Done 2026-12-24 | hierarchical charts from label columns | the same | none | M | none | Insert > Hierarchy | 0.4-H |
| ~~3-D charts~~ Done 2026-12-24 but for the rest of this row | their Chart Styles, Quick Layouts and data tables; turning by dragging | 3-D columns, bars, lines, pies, areas and surfaces drawn, made and turned (`zcel_core/src/chart/solid.rs`) | the galleries' styles from Excel; the Format pane | M | task panes (F2) | Insert > Charts | 0.4-H |
| ~~Chart sheets~~ Done 2026-12-23 but for the rest of this row | a zoom of its own; pictures and shapes on one | shown to fit, edited, made with F11 (`zcel_core/src/book/chart_sheets.rs`) | the zoom and the drawings | M | none | Chart Design > Move Chart | 0.4-H |
| ~~Chart elements and layout~~ Done 2026-12-23 but for the rest of this row | the Format pane; data callouts | Add Chart Element, Quick Layout, the Chart Elements button, Switch Row/Column and Move Chart (`zcel/src/workbook/chart_design.rs`) | the Format pane | M | task panes (F2) | Chart Design, Chart Format | 0.4-H |
| Style fills, fonts and label placement | gradients, patterns, pictures, shadows, dark backgrounds, fonts; labels kept apart and leader lines | all but picture fills, fills mixing where they overlap and turned axis labels (`zcel_core/src/chart/look.rs`, `zcel_io/src/chart_look.rs`) | pictures as fills; marks that are seen through; turned axis labels | S | none | none (`docs/limitations.md`) | 0.4-H |
| Recommended Charts | proposals from the selection's shape, and the All Charts page | Insert Chart | the rules and the page | M | the chart kinds | Insert > Recommended Charts | 0.4-H |
| ~~PivotCharts~~ Done 2026-12-24 | a chart of a PivotTable with field buttons, following it | made, drawn, filtered and written (`zcel_core/src/book/pivot_charts.rs`) | none | M | none | Insert > PivotChart, PivotTable Analyze | 0.4-I |
| ~~Ranges on other sheets and whole lines~~ Done 2026-12-23 | a series' range picked on any sheet, or as whole rows or columns | picked from Edit Chart (`zcel/src/workbook/charts.rs`) | none | S | none | none | 0.4-H |

## PivotTables and slicers

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Slicers~~ Done 2026-12-24 | buttons filtering tables and PivotTables, several selected, styled, connected to several tables | kept (the slicer parts and `x14:slicerList`) | drawing, filtering, the Slicer tab, the writer | L | none | Insert > Slicer, Table Design, PivotTable Analyze | 0.4-I |
| ~~Timelines~~ Done 2026-12-24 | a date filter over PivotTables by years, quarters, months or days | kept | drawing and filtering | M | slicers | Insert > Timeline, PivotTable Analyze | 0.4-I |
| ~~Drill-down, expand and collapse~~ Done 2026-12-23 | double-click a value for a sheet of its records; +/- buttons; Expand and Collapse Field; field headers shown or not | refresh and layouts, `zcel_core/src/book/pivots.rs` | the commands and the new sheet | M | none | PivotTable Analyze | 0.4-I |
| ~~Sorting and filtering in the table~~ Done 2026-12-23 | label, value and Top 10 filters and sorts from the table's buttons | report filters by item, from their own button | the dropdowns and filter kinds | M | none | none (the table's buttons) | 0.4-I |
| PivotTable styles and options | the style gallery and options, the name, the Options dialog (layout, totals, display, printing, data) | the gallery and its options, `book/pivot_styles.rs`; the Options dialog with half its settings | the other options (merged labels, texts for errors and empty cells, printing, alt text) | M | none | PivotTable Design, PivotTable Analyze | 0.4-I |
| ~~Move, Clear, Select, Change Data Source~~ Done 2026-12-23 | the Actions group and a new source range | none | the commands; a cache of its own for a table whose source changes | M | none | PivotTable Analyze | 0.4-I |
| ~~Recommended PivotTables~~ Done 2026-12-24 | proposals from the source's columns | the dialog with previews (`zcel_core/src/book/pivot_recommend.rs`) | the order after the first | M | none | Insert, PivotTable Analyze | 0.4-I |
| ~~Field and value settings~~ Done 2026-12-23 | subtotal functions, layout and print, a field's number format, the field name box, Group Field | Field Settings with subtotals on or off, layout, a name; a value field's name and number format | subtotal functions, page breaks, the name box, Group Field | S | none | PivotTable Analyze | 0.4-I |
| ~~Refresh on open and the classic layout~~ Done 2026-12-23 | a table refreshed when the file opens; the classic layout refreshed | refresh by command; classic tables shown and kept but not refreshed | the option; the classic layout's refresh | M | none | none (`docs/limitations.md`) | 0.4-I |
| ~~GETPIVOTDATA's generation~~ Done 2026-12-23 | clicking a value while typing a formula writes GETPIVOTDATA | references | the option and the text | S | GETPIVOTDATA | none | 0.4-I |

## Formatting, styles and themes

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Cell Styles~~ Done 2026-12-14 but for the Normal style | changing the Normal style, and with it the book's default font; the live preview | the gallery, New, Modify, Duplicate, Delete and Merge, `zcel_core/src/book/cell_styles.rs`, `zcel/src/workbook/cell_styles.rs` | the default font as a style | S | none | Home > Cell Styles | 0.4-J |
| Themes | the Themes, Colors, Fonts and Effects galleries, customising colours and fonts, saving a `.thmx` | the theme in the model, Excel's installed themes, colour sets, font pairs and effects applied from Page Layout, sets of a person's own, `.thmx` files read and written (`zcel_core/src/theme.rs`, `zcel_io/src/theme.rs`) | the online themes, the pictures of themes, shadows and bevels drawn | M | none | Page Layout > Themes | 0.4-J |
| ~~The rest of Format Cells~~ Done 2026-12-14 but for the rest of this row | Justify Distributed, dates' locale, pattern fills drawn as patterns, vertical Justify and Distributed, the reading order and rotated text drawn | those two controls shown disabled; patterns drawn as one blended colour | the controls, and drawing each in grid and print | S | none | Format Cells | 0.4-J |
| Number formats of other languages | `[DBNum1]` to `[DBNum4]` numerals, eras (`ggg`, `e`), calendars (`B1`, `B2`), the separators of a format's locale, the locale lists of Format Cells | 18 languages' month and day names, `[$-x-sysdate]`, `zcel_core/src/format.rs` | the numeral systems, calendars and separators | L | `[DBNum]` kept (0.4-B) | Format Cells > Number | 0.4-J |
| ~~New Formatting Rule and More Colors~~ Done 2026-12-23 | picking a value's cell on the sheet from the dialog; the icon gallery | the dialog for new rules and Edit Rule, More Colors in its colour lists (`zcel/src/workbook/conditional/rule_dialog.rs`) | a reference box | M | none | Home > Conditional Formatting | 0.4-J |
| Custom table and PivotTable styles | New Table Style and Modify | custom styles read and drawn, not edited (`book/table_styles.rs`) | the style editor | M | none | Home > Format as Table | 0.4-J |

## Review and proofing

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Spelling~~ Done 2026-12-24 | F7 checks cells, notes and charts' text against a dictionary and a custom one | all but the captions of form controls and several custom dictionaries | a dictionary of a licence `deny.toml` accepts and a checker (`spellbook`, MPL-2.0, reads Hunspell dictionaries) | L | none | Review > Proofing | 0.4-K |
| ~~AutoCorrect and AutoFormat as you type~~ Done 2026-12-24 | corrections while typing, (c) to the copyright sign, links made from addresses, tables and formats extended | AutoComplete | the replacement list and options | M | none | File > Options > Proofing | 0.4-K |
| ~~Workbook Statistics~~ Done 2026-12-23 | counts of sheets, cells, tables, formulas, charts and the rest | the model | the dialog | S | none | Review > Proofing | 0.4-K |
| ~~Check Accessibility~~ Done 2026-12-24 | missing alt text, merged cells, default sheet names, hard-to-read colours, with fixes | `zcel_core/src/book/accessibility.rs`, `workbook/access_pane.rs` | none | M | none | Review > Accessibility | 0.4-K |
| ~~Check Performance~~ Done 2026-12-24 | finds formatting past the used range and removes it | `zcel_core/src/book/excess.rs`, `workbook/performance_pane.rs` | none | M | none | Review > Performance | 0.4-K |
| ~~Notes shown and moved~~ Done 2026-12-23 | Show/Hide Note, Show All Notes, Convert to Comments, note boxes moved and resized | notes edited in the bar, boxes where the file put them (`zcel/src/workbook/notes.rs`) | the box on the sheet, the commands | M | none | Review > Notes | 0.4-K |

## Files and options

| Gap | What Excel does | zcel has | Needs | Size | Depends on | Ribbon | Plan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ~~Password to open~~ Done 2026-12-24 | opens and saves encrypted workbooks (Agile encryption: AES and SHA-512 in an OLE compound file) | refuses them with a message | the compound file and the cipher (RustCrypto crates, MIT or Apache) | L | none | File > Info > Protect Workbook | 0.4-B |
| ~~Workbook links~~ Done 2026-12-24 but for the rest of this row | cells of another open workbook pointed at while typing; an unsaved workbook linked to; links that follow a source saved under another name; `SUMIF` and its like on an open source | `zcel_core/src/book/external.rs`, `zcel_io/src/package/links.rs`, `zcel/src/state/book_links.rs`, `zcel/src/workbook/workbook_links.rs` | pointing across windows | M | none | Data > Workbook Links | 0.4-K |
| ~~Templates~~ Done 2026-12-23 | saving `.xltx` and `.xltm`, and a new book from a template file | none | the content types and New from a file | S | none | File > Save As, New | 0.4-K |
| ~~Document properties~~ Done 2026-12-23 | title, tags, author and the rest edited in File > Info; `app.xml` and the modified date updated on save | kept, not updated (`docs/limitations.md`) | the page fields and the update | S | the backstage (F2) | File > Info | 0.4-K |
| ~~Saving as `.xlsb`~~ Done 2026-12-24 | the binary workbook | read (`zcel_io/src/binary/xlsb.rs`) | a BIFF12 writer | L | none | File > Save As | 0.4-K |
| ~~Saving as `.ods`~~ Done 2026-12-24 | OpenDocument | read, not written | an ODF writer | L | none | File > Save As | 0.4-K |
| Saving as `.xls` | Excel 97-2003 | read (`zcel_io/src/binary/xls.rs`) | a BIFF8 writer in a compound file | XL | the compound file | File > Save As | 0.4-K |
| ~~Mark as Final, Inspect Document, Check Compatibility~~ Done 2026-12-24 | the book marked read-only; hidden content listed and removed; features older versions lack listed | none | the three pages | M | the backstage (F2) | File > Info | 0.4-K |

## Not planned

Out of scope by the project's direction (`ROADMAP.md`, principles 5 and
6, and the restatement of 2026-12-14). Each is a control of
`docs/design-ribbon.md` or a function above.

| What | Why |
| --- | --- |
| Get & Transform Data, Queries & Connections, connection Properties, Existing Connections, Recent Sources, From Table/Range and From Text/CSV as Power Query sources, the Data Model, Relationships, OLAP Tools, External Table Data (Export, Refresh, Properties, Unlink), the CUBE functions | The withdrawn data platform: databases, external data connections, Power Query, Power Pivot and the data model. The legacy text import zcel has (`text_import.rs`) stays. |
| WEBSERVICE's and IMAGE's network fetch | Planned only behind a setting that is off, as fetching external data on recalculation is the data platform's kind of work; decided in 0.4-K, and may move here. |
| Co-authoring, Sheet View, Show Changes, Unshare Workbook, sharing, OneDrive, Copilot, Analyze Data, Translate (and TRANSLATE, DETECTLANGUAGE), Forms, Stock Images, Online Pictures, Icons, 3D Models, Maps charts, Data Types (and STOCKHISTORY, FIELDVALUE), Python in Excel (PY), Automate (Office Scripts), the Office Add-ins store, online templates and Microsoft's online help | Cloud and account features. |
| Macros: running VBA, recording, the Macros group, Developer's Visual Basic; RTD, CALL and REGISTER.ID | VBA execution and macro recording are out; the three functions run COM servers and DLLs. Keeping a file's VBA project through a save is done: `xl/vbaProject.bin` and its relationships pass through (`zcel_io/src/package.rs`, `docs/limitations.md`), and saving an `.xlsm` as `.xlsx` drops it as Excel does. Not probed again in this survey. |
| Inserting and editing embedded objects (Insert > Object) | Needs other programs' OLE servers. Their preview pictures are drawn with EMF (0.4-G), and the objects are kept. |
| Thesaurus | Needs a thesaurus under a licence the project accepts; Microsoft's is an asset. Revisit if one is found. |
| EUROCONVERT | Belongs to the Euro Currency Tools add-in, not loaded by default; this Excel does not know it. |
| Ink (the Draw tab, Hide Ink) | Pen input and ink annotation, which Excel's Windows build ties to the pen stack; listed as out of scope in `docs/design-ribbon.md`. |

## What this survey could not establish

- Whether Excel has worksheet functions that neither Microsoft's
  alphabetical list nor `Application.WorksheetFunction` names: the
  Insert Function dialog was not read through. COPILOT, ENTITY and
  FORMATNUMBER are on the list but not in build 20625, so nothing of
  them was seen.
- How the Thai functions and USDOLLAR compute: only that Excel takes
  their names. Whether IMAGE fetches through Microsoft's services
  (Excel asks for "connected experiences") was not checked.
- The order of the plan is by how often a spreadsheet user meets each
  gap, judged from the features themselves; no usage data was used.
- Sizes are estimates from the code survey, not from work begun.
- What happens to kept objects (shapes, slicers, form controls, custom
  views) when their sheet is edited before a save: only an untouched
  load and save was compared.
- Custom Views in a book with a table: Excel refused to add one
  (`CustomViews.Add` failed once a table was on any sheet, and worked
  before), which matches its disabling the command; the message it gives
  interactively was not seen.
- Developer-tab features (form controls inserted from the ribbon, XML
  maps, ActiveX controls) were not walked: the Developer tab is off by
  default and outside `docs/design-ribbon.md`. ActiveX controls are kept
  as parts; whether to draw them was not decided.
