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
| Objects in `.xls`; shapes, controls and PivotTables in `.ods` | charts, pictures, tables and the rest | of `.ods`, all but shapes, form controls, PivotTables, macros and links to other files; of `.xls`, all but PivotTables and ActiveX controls; `.xlsb` is read in full but for PivotTables, connections and custom views; already a "Data-loss risk" in `docs/limitations.md` | `zcel_io/src/lib.rs` | XL | 0.4-B |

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
| ~~SmartArt made and edited~~ Done 2026-12-27 but for the rest of this row | the layout gallery and text pane | five layouts of zcel's own, the text of any diagram, the SmartArt Design tab, and an engine for layout definitions (`zcel_core/src/diagram/`, `workbook/diagrams.rs`) | Excel's other layouts, the Format tab for a single shape | M | SmartArt shown | Insert > SmartArt | 0.4-K |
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
| ~~Chart elements and layout~~ Done 2026-12-23 but for the rest of this row | the Format pane | Add Chart Element, Quick Layout, the Chart Elements button, Switch Row/Column and Move Chart (`zcel/src/workbook/chart_design.rs`) | the Format pane | M | task panes (F2) | Chart Design, Chart Format | 0.4-H |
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
| Saving as `.xls`: ~~cells, formats, rules, notes and page setup~~ Done 2026-12-27; ~~pictures, shapes and charts~~ Done 2026-12-28; ~~form controls, macros and tables~~ Done 2026-12-28; PivotTables | Excel 97-2003 | written but for those (`zcel_io/src/binary/xls/write.rs`) | the PivotTable records | L | none | File > Save As | 0.4-K |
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

## The second survey, 2026-12-27

The 0.4 plan is nearly done, so this survey does not start from Excel's
list of features. It starts from 41 things people do with a spreadsheet
in a day, and asks of each where zcel stops, differs, is slow or needs
more steps than Excel. The 0.5 plan in `ROADMAP.md` orders what it
found; its items are named here by group and number (A1, B2). zcel was
`main` at c474ab93, Excel was Microsoft 365 for Windows with English
(United States) settings, and the screen was at 175%.

Work under way in other branches is left out: signature lines,
Screenshot, SmartArt, writing `.xls`, the rest of `.xlsb`, shapes in
`.ods`, date axes and the formats of chart parts, silent losses on save,
and exponential names.

### How it was found this time

- **Driving the window without a screen.** A scratch test typed, pasted,
  pressed keys and ran commands in the app's window under GPUI's test
  platform, then read back the cell, its format, the entry and the
  accessibility tree. "Run" below means this.
- **Asking Excel.** Five short probes through `own-excel.ps1`, hidden:
  text cells, tables, wrong formulas, a CSV file, the formats 30 formulas
  get, the text Excel shows in a file's cells, and times on 200,000 rows.
  What only Excel's window does (the Sort Warning, F4, Ctrl+G, a
  corrected formula) cannot be asked over COM. It is told here as
  Microsoft documents it and has to be watched when the item is built.
- **Pictures.** See "What zcel looks like".
- **LibreOffice.** One workbook (formats, conditional formats, chart,
  validation, note, table, merged and turned cells) saved again by
  LibreOffice as `.xlsx` and `.ods`. The cells listed (values, formulas,
  number formats) read the same from all three. Google Sheets was not
  tried: it needs an account.
- **Reading.** `docs/limitations.md`, the key bindings, and every dialog
  control drawn disabled for good. "Read" below means this alone.

The times are of an unoptimised build of the app over an optimised
engine, with other builds running, so they show the shape of a cost and
not what a user waits. They were taken once.

### The tasks

| # | Task | How | What happened | Plan |
| --- | --- | --- | --- | --- |
| 1 | Type a budget with months, amounts and totals | run | Works; the status bar's average reads 701.333333333333 over cells in euros | C3 |
| 2 | Type `5%` into a cell already formatted as a percentage | run | Becomes the text `5%%` | A3 |
| 3 | Type article numbers `007`, `1-2` into cells formatted as Text | run | Become 7 and a date | A2 |
| 4 | Paste a column of codes into cells formatted as Text | run | The same | A2 |
| 5 | Enter a sum begun with `+` | run | `+A1*2` stays text | A4 |
| 6 | Repeat a name typed higher in the column | run | The suggestion goes at the second letter | A3 |
| 7 | Leave out the last bracket of a formula | run | Refused; Excel closes it | D5 |
| 8 | Edit a long formula and take back the last change | run | Ctrl+Z throws the whole edit away | A7 |
| 9 | Work out hours worked, `=A3-A2` over times | run | Shows 0.354166667 where Excel shows 8:30 | A11 |
| 10 | Put today's date in a letter or invoice | run | `=TODAY()` shows 2026-12-27, Excel 12/27/2026 | A11 |
| 11 | Loan payment with PMT | run | -85.60748179, Excel ($85.61) | A11 |
| 12 | Sort one column selected inside a list | run | Sorted alone, without a question: the rows no longer belong together | A5 |
| 13 | Sort by date in the Sort dialog | run | Works; the order is called "Smallest to Largest" | D8 |
| 14 | Open an export of 200,000 rows by 10 | run | 4 to 6 s; Excel 10.7 s | |
| 15 | Filter, sort and undo there | run | Sort 2.9 s, undo 2.6 s; Excel's sort 2.3 s | |
| 16 | Fill 20,000 VLOOKUPs over it, SUMIFS, UNIQUE | run | Under a second each but SUMPRODUCT, 1.6 s | |
| 17 | Sort or clear the list with those VLOOKUPs beside it | run | Memory grows until the program is stopped; one run was at 47 GB. Excel: sort 9.8 s, clear 9.2 s, 343 MB | A1 |
| 18 | Find a word there | run | Every letter typed searches the whole sheet, 1.6 s each | D9 |
| 19 | Copy the whole list | run | 5.9 s | D9 |
| 20 | Save it | run | 9.5 s; Excel 3.8 s | |
| 21 | Open a CSV file from a German system | run | `29/09/2025` stays text, as in Excel set to English; there is no setting to say otherwise | B1, B3 |
| 22 | Type `12,5` and `27.12.2026` on a German system | read | Text: the entry locale is always English (United States) | B1 |
| 23 | Send a CSV file with telephone numbers to another program | run | `+49 30 123` is written `'+49 30 123` | A9 |
| 24 | Turn a list into a table and add to it | run | Rows fill; a formula in a new column beside the table does not fill down | A8 |
| 25 | Change a table's calculated column | run | One cell changes; Excel changes the column | A8 |
| 26 | `=ROWS(Table1)` | run | `#NAME?` | A8 |
| 27 | Make a PivotTable report with a chart | read | Works; copying its sheet loses the PivotTable, slicers and timelines | E6 |
| 28 | Print it on paper | read | On a standard Windows 11 it should fail; not tried | A6 |
| 29 | Print two copies of pages 2 to 3 | read | The controls are disabled | A6 |
| 30 | Save a report as PDF | run | Hashes where the screen has them; turned headings cut off | C1, C2 |
| 31 | Open a budget made elsewhere at 175% | run | 23 amounts and one date shown as hashes that Excel shows | C1 |
| 32 | A template with lists and protection | read | Works; ranges cannot be picked on the sheet in most dialogs, messages have one line | E1, E4 |
| 33 | A schedule with conditional formats | run | Works; Rules Manager cannot change where a rule applies | E3 |
| 34 | Turned column headings in a schedule | run | Drawn level | C2 |
| 35 | Two people open the same file on a share | read | No warning; one can overwrite the other | A10 |
| 36 | Look up in another workbook, copy a sheet to it | read | Lookups work; the copy is not possible (since 0.5 it is) | E6 |
| 37 | Copy a table to Word, mail or a browser and back | read | Text only | D2 |
| 38 | Work without a mouse | run | 20 or so of Excel's keys do nothing, Ctrl+G and Ctrl+Q do something else, F4 does not repeat (since 0.5 they do) | D1, D3 |
| 39 | Touch, pen and pinch on a tablet | read | Pinch arrives from GPUI and is not used; no touch or pen events | F2, F3 |
| 40 | Work with a screen reader | read | Checked by program only; nobody has listened | F4 |
| 41 | Set zcel up: default font, folder, direction after Enter, own buttons | run | Options has five pages and none of these | D6, D7 |

### The three that matter most

**The recalculation keeps every edge (A1).** `recalculate_once`
(`zcel_core/src/book/calc.rs`) stores, for each changed cell, the list of
formulas that read it. A sort or a clear of 200,000 rows by 10 columns
beside 20,000 lookups over two of the columns makes 8,000 million
entries. Measured, clearing `A2:J200001`: with 200 lookups 4.9 s and
2.1 GB at most, with 800 12.3 s and 4.6 GB; with 20,000 it was stopped at
38 s and 3.8 GB, still growing, and the sort at 5 GB. 800 COUNTIFs behave
alike, so it is not VLOOKUP. The user loses the session.

**The window has its own way of typing (A3).** `type_into`
(`zcel/src/workbook/text_input.rs`) gives `GridState::type_text` only the
first letter of an entry and puts the others straight into the buffer.
What `type_text` does after a letter, completing from the column and
stepping over the `%` already there, therefore happens in its tests and
not in the window.

**Columns are narrower than Excel's at 175% (C1).** A default column is
112 device pixels where Excel's is 120, which `docs/design.md` records
and decision 12 left. In the budget file 24 of the 36 numbers and dates
in A2:C13 do not fit. `Range.Text` of Excel gives every one in full.

### Formats a formula's cell gets

Typed into a new book in Excel and in zcel, with A1 and A6 dates, A2 and
A3 times, A4 a percentage and A5 dollars. 16 of 30 agreed and these 14 did
not, until item A11 was built on 2026-12-28:

| Formula | Excel | zcel |
| --- | --- | --- |
| `=EDATE(A1,1)`, `=EOMONTH(A1,0)`, `=WORKDAY(A1,5)` | General | `yyyy-mm-dd` |
| `=TODAY()`, `=DATE(2026,1,2)` | `m/d/yyyy` | `yyyy-mm-dd` |
| `=NOW()` | `m/d/yyyy h:mm` | `yyyy-mm-dd h:mm` |
| `=TIME(9,0,0)` | `h:mm AM/PM` | `h:mm` |
| `=A3-A2`, `=A2-A3` | `h:mm` | General |
| `=MAX(A1,A6)` | General | `m/d/yyyy` |
| `=ROUND(A5,1)` | A5's | General |
| `=PMT(0.05/12,12,1000)`, `=NPV(0.1,1,2)` | `$#,##0.00_);[Red]($#,##0.00)` | General |
| `=IRR({-5,3,4})` | `0%` | General |

### What zcel looks like

zcel can be pictured without the user's screen. A build with GPUI's
`test-support` feature gives `Window::render_to_image`, which reads the
window's own render target; run through
`tools/excel_equation/rundesk.ps1` (the brief's path under
`tools/oracle/windows/` does not exist), the window stands on a private
desktop and the picture is complete. The driver was scratch code; item F1
makes it a tool. No picture is kept, since they show folder names.

Seen, in the light theme at 175% in a window of 1366 by 768: the main
window, six ribbon tabs, a narrow window, the context menu, fifteen
dialogs (Format Cells, Sort, Find and Replace, Data Validation, New
Formatting Rule, Rules Manager, Insert Function, Page Setup, Name
Manager, PivotTable, Insert Chart, Options, Insert Hyperlink, Protect
Sheet, Go To Special), the AutoFilter menu, and Open, Save As and Print
in the backstage. Nothing overlaps or is drawn broken. Compared with
Excel from memory and `docs/design.md`, not side by side:

- Hashes and level headings, as above (C1, C2). In the print preview,
  turned headings are cut by a row that did not grow; Excel gives the row
  with stacked text 102.9 points on opening.
- Status bar results in General (C3).
- The Custom list of Format Cells neither shows nor selects the code of
  the cell, which stands in the Type box above it (E5).
- Insert Function's opening text is cut at "then click Go" (E5).
- Rules Manager says "This Worksheet" and cannot be changed (E3).
- The Print page has a disabled printer list that says "Chosen in the
  system's Print dialog", which no longer comes up on Windows (A6; since
  2026-12-28 zcel prints by itself there).
- The context menu of a cell has no Sort, Filter, Quick Analysis (which
  Ctrl+Q and the button at the selection open since D11), Pick
  From Drop-down List or Define Name (D4).
- The Open page has no search box and no pinned files (D7).

Not looked at: the dark theme, the other dialogs, the contextual tabs,
and any other scale.

Looked at since, with `tools/zcel_shots` (2026-12-27): the SmartArt
dialog and its colours menu, Screenshot's two dialogs, Signature Setup, a
signature line on the sheet, the Signed bar, all contextual tabs, and the
main tabs in the dark theme; the dialogs and four of the contextual tabs
at 150% too. Mended: the last style of the Table Styles and Sparkline
galleries, and symbols of the Equation tab, drawn under their gallery;
the three boxes of Scale to Fit ending at different edges; long titles in
lists of dialogs cut without an ellipsis; the instructions of Signature
Setup cut at the box's edge. Left:

- While the instructions are typed in, a long line does not wrap; it
  scrolls. The entry (`text_input.rs`) draws each line on one.
- The text of the top level of a SmartArt pyramid is wider than the
  triangle, and white on the white sheet outside it. Not compared with
  Excel.
- The header of a pivot table's first column runs under its filter
  button, and "Sum of Amount" over the edge of its column, at 100%.
- The pictures of the Sparkline styles stand on grey squares in the dark
  theme while the gallery is disabled.

Looked at in the second reading (the same day), at 100, 150 and 175%,
light and dark: a sheet with every cell style, a chart selected and its
Format pane, the form controls, and the questions asked on saving `.xls`
and `.ods`. Mended: Ctrl+1 with a chart or shape selected opened Format
Cells on the cells behind it; the fill handle was drawn over a chart
standing on it; a title in a frozen column was cut at the freeze line
though nothing was scrolled away. Left:

- Text of a column scrolled out of sight does not run on into the empty
  cells beside it that are still in sight, as it does in Excel (S).
- Dragging the edge of one of several selected columns or rows sizes that
  one only, and no tip says the size (S).

### What breaks where the branches meet, 2026-12-28

Thirty jobs that each cross several of the branches merged on December 27
and 28 were done by script in the app's window: typed, clicked, saved in
four formats, undone to the start and redone. Excel read the 119 files and
calculated them. What was small is mended (see `CHANGELOG.md`). Left, the
most harmful first; "seen in Excel" means that Excel read the file or was
asked, the rest was seen in zcel alone:

1. **Copying in a filtered list takes the hidden rows.** Type `k`, `a`,
   `b`, `a` in A1:A4 and numbers beside them, filter A for `a`, select
   B2:B4, Ctrl+C, select E1, Ctrl+V: three cells come, with the hidden one
   between them. Microsoft documents that Excel copies the visible rows of a
   filtered list. Format Painter does the same as Copy here. Not asked in
   Excel, as that needs its clipboard (M).
2. **Replace in a selection changes the hidden rows of a filtered list.**
   The same list, select B2:B4, Ctrl+H, replace `2` by `9`, Replace All.
   Excel leaves the hidden row alone (seen in Excel) (S).
3. **The formulas of conditional formats and data validation refuse R1C1
   references in a workbook in A1.** `=C>5` or `=R1C1>5` there: Excel
   takes both as references. Before, zcel took them and Excel refused the
   whole file (seen in Excel) (S).
4. **Inserting rows in a filtered list counts the hidden ones.** Filter as
   above, select rows 2 to 4, of which row 3 is hidden, Ctrl+Shift+=:
   three rows are inserted; Excel inserts as many as are to be seen (seen
   in Excel) (S).
5. **Commands typed while a long calculation runs are dropped.** While the
   status bar says "Calculating", Ctrl+B or Ctrl+C does nothing and says
   nothing. Excel does not answer meanwhile and carries keys out
   afterwards. A key pressed right after an entry that calculates longer
   than 0.3 s is lost this way: enter a number many formulas read, then
   Ctrl+B at once, and the cell is not bold. `docs/architecture.md`, "Long
   calculations", has the design; a notice, or a queue of the commands,
   would do (M).
6. **Stock charts with volumes in `.xls`** open in Excel as lines or as
   mixed charts, and smooth scatter lines without marks as straight
   ones. Save `chart-ods.xlsx` and `chart-ods-more.xlsx` of the fixtures as
   `.xls` (seen in Excel) (M).
7. **Conditional formats in `.xls`.** Of the 13 rules of the fixture
   `cf-options.xlsx` 11 arrive, of the 12 in `cf-shown.xlsx` 11 (seen in
   Excel). Which are left out and whether Excel would keep them was not
   looked into (S).
8. **Notes in `.ods`** stand a row lower in Excel than they did, and a link
   over three cells becomes three links (seen in Excel) (S).

Where commands were given one after another without waiting, and every
calculation was made to go on beside the window, all jobs ended with the
same files but for the commands of item 5.

**Speed**, optimised builds, other builds running on the machine. A million
cells saved: 4.17 to 4.34 s before the merges of December 27, 4.83 to
5.18 s after them, 4.40 to 4.55 s now. The half second came with the row
heights and column widths kept as the file had them, which wrote and packed
every sheet twice; it now does so only for sheets that have some.

### Counts of the 0.5 plan

| Group | S | M | L | Items |
| --- | --- | --- | --- | --- |
| 0.5-A Data loss and wrong results | 5 | 6 | 1 | 12 |
| 0.5-B Another country's settings | 1 | 1 | 1 | 3 |
| 0.5-C What the sheet shows | 1 | 2 | 0 | 3 |
| 0.5-D Every day, by key and mouse | 3 | 7 | 1 | 11 |
| 0.5-E Dialogs finished | 4 | 3 | 1 | 8 |
| 0.5-F Reach | 2 | 1 | 2 | 5 |
| 0.5-G The owner's to decide | 0 | 3 | 0 | 3 |
| **All** | **16** | **23** | **6** | **45** |

### What this survey could not establish

- Whether Print fails as said in A6: nothing was sent to a printer. On the
  machine used, the registry gives the handler of `.pdf` (Edge) only the
  verbs open and runas, and zcel asks for the verb Print.
- Which edges of a file on a share are lost when `replace_file` renames
  over it (owner, access rights): read in the code, not tried on a share.
- How a German Excel shows and reads the same files: this Windows is set
  to English (United States), and settings are not changed for a probe.
- The hashes at 100%, 125% and 150%. `docs/design.md` says columns agree
  up to 150%.
- Real waiting times: no optimised build was made.
- How zcel feels by hand, by touch, or read aloud.
