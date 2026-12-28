# Excel as the oracle

zcel tests against Excel itself where it can. These scripts drive Excel for
Mac through JavaScript for Automation (JXA) and `osascript`; they need a Mac
with Excel installed and run outside CI. Scripts for Excel for Windows are
in `windows/`, and the open check among them runs in CI on the w11 runner;
see [Excel for Windows](#excel-for-windows).

```
tools/oracle/oracle open book.xlsx            # does Excel open it without repair?
tools/oracle/oracle dump book.xlsx out.json   # every cell's value, text and formula
tools/oracle/oracle resave book.xlsx [out]    # save through Excel, in place or as `out`
tools/oracle/oracle convert book.xlsx out.xls   # save as .xls or .xlsb (Excel has no .ods here)
tools/oracle/oracle pages book.xlsx [out.pdf]  # page setup and page breaks per sheet, and the book as a PDF
tools/oracle/oracle quit                      # quit Excel, saving nothing
```

`just oracle ...` runs the same. `ORACLE_TIMEOUT` (seconds, default 120)
bounds each run. `just resave in.xlsx out.xlsx [edits]` saves a file through
zcel, optionally renaming, adding or deleting sheets or setting cells on
the way, which is how a change to the writer is checked here: resave the
corpus, then `open` each result.

## What each command does

**open** launches Excel on the file and waits for either its workbook or a
dialog. A repair prompt ("We found a problem with some content") means Excel
would not take the file as written; the prompt is declined and reported with
`"repaired": true`. A macro warning on an `.xlsm` is answered with "Disable
Macros" and reported as a dialog that is not a repair. `"ok": true` means
the file opened with no dialog at all.

**dump** opens the file, forces a full recalculation, and writes JSON:

```json
{"file": "...", "excel": "16.114.4", "date1904": false,
 "sheets": [{"name": "Budget", "visible": "sheet visible",
   "cells": [{"a": "B2", "v": 1200.5, "t": "$1,200.50"},
             {"a": "B4", "v": 1545.75, "t": "$1,545.75", "f": "=SUM(B2:B3)"},
             {"a": "C9", "v": null, "t": "#DIV/0!", "f": "=1/0", "e": "#DIV/0!"},
             {"a": "A10", "v": 5, "t": "5", "f": "=SORT(A2:A7)", "array": "A10:A15"}]}]}
```

`v` is the raw value (dates as serials, in the workbook's date system), `t`
what the cell displays, `f` the formula for formula cells, `f2` its
dynamic-array form when that differs (with `@` where Excel applies
implicit intersection to a legacy formula), `e` the error for error cells
(whose `v` is null), and `array` the range of a CSE array formula.

**enter** opens the file, has Excel itself enter formulas and defined names
(`'Sheet1!A1=SUM(1,2)'` for a cell, `'Name=LAMBDA(x,x+1)'` for a name,
`'fmt:Sheet1!A1=0.00'` for a number format) and
saves as `OUT`, so the file holds what Excel stores for what is typed. That
is how the LAMBDA storage forms were found (`_xlop.y` for an optional
parameter, `_xleta.SQRT` for a function passed by name), and how
`corpus/lambda.xlsx` was made. Entries Excel rejects are reported under
`rejected`; a formula Excel silently refuses leaves its cell empty.
Defined names cannot be made this way on this Excel (the automation
interface answers "Parameter error"); openpyxl's `DefinedName` works.

**pages** opens the file and reports each sheet's page setup as Excel
reads it (print area, titles, zoom or fit, paper, orientation, margins in
points, gridlines, headings, page order) and the rows and columns that
start its pages, then with `out.pdf` saves the whole workbook as a PDF
(its pages numbered across the workbook). Only the first one or two
breaks of each kind are reliable: past them the automation interface
answers with consecutive rows that are not breaks, and a list of column
breaks ends with one past the last printed column. Excel for Mac lays
pages out with a 6-pixel digit at 72 pixels to the inch and 14-point
default rows (Calibri 11), not the 7-pixel digit at 96 the file format
defines, so compare with `cargo run -p zcel_io --example export_pdf --
book.xlsx out.pdf Sheet --mac`, which paginates with Excel for Mac's
measures. With no printer set up, Excel paginates for the sheet's paper
but writes the PDF on Letter.

**resave** opens the file (copied to `out` first when given), marks it
changed, and saves it, so the result is Excel's own package with Excel's
computed values cached in it. This is how `just fixtures` turns the seeds
from `crates/zcel_io/examples/make_fixtures.rs` into the corpus under
`crates/zcel_io/tests/fixtures/corpus/`.

## How it works, and what bit us

- Files are opened with `open -a "Microsoft Excel"`. Excel's own `open
  workbook` command shows a file dialog for paths outside its sandbox and
  the script hangs.
- Ranges are read through the JXA specifier form (`ws.usedRange.value2()`);
  calling the property first (`ws.usedRange().value2()`) fails with "object
  does not exist". `address` is null in JXA, so addresses come from
  `firstRowIndex` and `firstColumnIndex` plus the row and column counts.
- `value2` gives numbers, text and booleans, and dates as serials. For error
  cells it gives null or an empty string, and a range holding error cells
  can come back collapsed, so such ranges are read row by row and cell by
  cell; `stringValue` (what the cell displays) is how errors are read.
- Dialogs are found through System Events: a sheet attached to a window, or
  a window whose subrole is a dialog. They are dismissed by button name
  ("Disable Macros", "No", "Cancel") or Escape.
- There is no `timeout` on a stock Mac; the wrapper uses `perl -e 'alarm'`.
- A workbook already open under the same name would be mistaken for the one
  being opened, so it is closed first.

## Clean fixtures

Excel stamps the account's name, the folder a file was saved in and the
printer into every workbook it saves. None of it may be committed:

- run `python tools/oracle/windows/scrub.py`, which goes through every
  workbook in the repository (or the files it is given) and changes only
  those marks. It reads the names to look for from the account and from
  Office's settings, so no script holds one;
- a script that makes a workbook can also set the workbook's
  `RemovePersonalInformation` before saving, as `make-statistics.ps1`
  does, which leaves the names out but may leave the folder;
- `crates/zcel_io/tests/fixtures_are_clean.rs` fails, naming the file and
  the part, on a user's folder or on a name other than "Excel User",
  "zcel" and "openpyxl".

A workbook with a password to open it hides its marks from both: make it
from one that is clean already.

## Excel for Windows

`tools/oracle/windows/` drives a desktop Excel for Windows through COM from
PowerShell 7. It was first used to check pull request #6 against Excel 365
(build 20527).

```
pwsh tools/oracle/windows/resave-check.ps1             # the whole open check, as CI runs it
pwsh tools/oracle/windows/make-excel-files.ps1          # Excel makes the excel-oracle fixtures
pwsh tools/oracle/windows/open-check.ps1 a.xlsx b.xlsx  # CLEAN, REPAIRED, REFUSED, TIMEOUT or WINDOW
pwsh tools/oracle/windows/leftover-excel.ps1 [-Stop]    # the Excels scripts started and left running, and ends them
pwsh tools/oracle/windows/test-own-excel.ps1 [-Excel]   # tests what keeps the scripts from the person at the machine
pwsh tools/oracle/windows/dump-content.ps1 a.xlsx       # charts, threads, notes and pivot tables as Excel sees them
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/read-smartart.ps1 -Log a.log -ScriptArgs "a.xlsx"  # the SmartArt Excel reads: layout, looks, lines and places
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/repeat.ps1 -Log a.log  # what Excel's Repeat (F4) does after each command
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/cell-helpers.ps1 -Log a.log  # the menus of a right click and of drags with the right button, what each AutoFill option fills, the formats of inserted cells
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/fill-more.ps1 -Log b.log     # what each AutoFill option fills from quarters, ordinals, blanks among numbers, uneven dates and blocks: writes fill-more.txt
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/insert-looks.ps1 -Log c.log  # the borders, sizes, groups and rules of inserted rows and columns
pwsh tools/oracle/windows/dump-spills.ps1 -Book b.xlsx -Sheets F1,F2  # what each spill at A1 shows
pwsh tools/excel_equation/rundesk.ps1 -Script C:\full\path\owner-file.ps1 -Log C:\scratch\owner.log -ScriptArgs:"-Dir C:\scratch\owner -Hold C:\full\path\hold_file.exe"  # Excel and zcel see that the other has a workbook open
pwsh tools/oracle/windows/make-signature-lines.ps1 [-Check file]  # signature lines, or what Excel reads of those of a workbook
pwsh tools/oracle/windows/make-bonds.ps1                # Excel computes the odd-period bond cases
pwsh tools/oracle/windows/make-dates-1904.ps1           # Excel computes the date functions in a workbook that counts from 1904
pwsh tools/oracle/windows/measure-row-heights.ps1       # Excel's default row height under each theme's body font, into tools/themes/row-heights.tsv
pwsh tools/oracle/windows/make-function-cases.ps1 [-Family name]  # Excel computes the cases of function-cases/*.txt
pwsh tools/oracle/windows/make-format-cases.ps1 [-Family name]    # Excel shows the values of format-cases/*.txt under their number formats
pwsh tools/oracle/windows/make-solver.ps1 [-Only name] [-Cases file -Out file]  # Excel's Solver solves the models of solver-cases.txt
pwsh tools/oracle/windows/make-solver-file.ps1 [-Check file]  # a workbook with Solver models, or what the add-in reads of one
python tools/oracle/windows/make-entry-corpus.py        # writes the cell entries of entry-cases/*.txt
pwsh tools/oracle/windows/make-entry-cases.ps1 [-Family name]  # types each of them into Excel
pwsh tools/oracle/windows/make-general-cases.ps1        # numbers as Excel turns them into text
pwsh tools/oracle/windows/make-chart-draw.ps1 [-Images dir]  # charts with labels, trendlines, error bars; Excel's fits and images
pwsh tools/oracle/windows/make-secondary-axes.ps1 [-Read file]  # where secondary axes cross, run and are labelled; or what Excel says of them in a file
pwsh tools/oracle/windows/make-chart-style.ps1 [-Images dir]  # charts before and after Change Colors, point colours, axis titles from cells
pwsh tools/oracle/windows/make-chart-styles.ps1 [-Images dir] # every Chart Styles gallery, picked in a visible Excel
pwsh tools/oracle/windows/make-chart-kinds.ps1 [-Images dir] # the same for stacked, doughnut, radar, stock and the other kinds
pwsh tools/oracle/windows/make-chart-3d.ps1 [-Images dir] # each 3-D chart as Excel makes it, and some turned, shaped and walled otherwise
pwsh tools/oracle/windows/make-chart-ex.ps1 [-Images dir] # waterfalls, histograms, treemaps and the other kinds of 2016
pwsh tools/oracle/windows/make-ods-charts.ps1           # charts Excel saves as .ods and reads again, fixtures/excel-oracle/chart-ods*
pwsh tools/oracle/windows/make-ods-charts-more.ps1      # the same of combined charts, second axes, logarithms, dates, blanks, names, closed workbooks
pwsh tools/oracle/windows/make-chart-sheets.ps1         # a chart sheet made and an embedded chart moved to one
pwsh tools/oracle/windows/make-chart-elements.ps1       # charts given each of Add Chart Element's elements, and one switched
pwsh tools/excel_equation/rundesk.ps1 -Script C:\full\path\chart-part-names.ps1 -Log C:\scratch\parts.log -Seconds 600  # what Excel's Chart Elements box calls the parts of each
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/object-names.ps1 -Log log.txt  # what Excel tells a screen reader of shapes, groups, charts, pictures and SmartArt
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/protected-objects.ps1 -Log log.txt  # what a press and typing do to locked and free objects and form controls of a protected sheet
pwsh tools/oracle/windows/make-chart-part-formats.ps1   # charts before and after a part is formatted (fill, outline, text), fixtures/excel-oracle; -Check file reads the same of a file zcel wrote
pwsh tools/oracle/windows/make-chart-part-formats-more.ps1   # the same of more parts and formats: boxes of titles, single labels, trendlines, error bars, data tables, fonts, colours of the theme, parts added to a dark chart, fixtures/excel-oracle; -Check file too
pwsh tools/oracle/windows/make-chart-part-options.ps1   # charts before and after an option of a part is set (units, tick marks, display units, gap, secondary axis, what labels say), fixtures/excel-oracle; -Check file reads the same of a file zcel wrote
pwsh tools/oracle/windows/make-chart-part-looks.ps1   # charts before and after the later looks of a part are set (markers, pie angle and explosion, transparency, gradients, labels with their own text and from cells, turned text, the type of a category axis, effects, data callouts), fixtures/excel-oracle; -Check file reads the same of a file zcel wrote
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/chart-format-pane.ps1 -Log log.txt -Seconds 600   # the pages, sections and controls of Excel's Format pane for each part of a chart (Excel is shown, on a private desktop)
pwsh tools/oracle/windows/make-chart-dates.ps1   # charts over dates, the labels Excel gives their axis and where it puts their columns, fixtures/excel-oracle (chart-dates.xlsx and .txt)
pwsh tools/oracle/windows/make-chart-part-layouts.ps1   # charts before and after a title, the legend, the plot area or a label is moved or sized, and where Excel has each part, fixtures/excel-oracle; -Check file says where the parts of a file zcel wrote are
pwsh tools/oracle/windows/make-metafiles.ps1 [-Images dir] # .emf and .wmf files of our own scenes, and Excel's drawing of each as text, fixtures/metafiles
pwsh tools/oracle/windows/make-wordart.ps1 [-Out dir] [-Pdf dir]  # letters with every fill, outline, effect and transform, wordart.xlsx; measure-wordart.py dir turns the PDFs into wordart.measured.txt
pwsh tools/oracle/windows/read-wordart.ps1 file.xlsx ...  # the style, transform, paint and effects of the letters of every shape, as the object model tells them, to compare a file of zcel's with one of Excel's
pwsh tools/oracle/windows/make-chart-text.ps1 [-Out dir]  # charts whose texts are turned, struck through, raised and in several looks, saved as .xlsx and .xls, chart-text
pwsh tools/oracle/windows/make-xls-shapes.ps1 [-Out dir]  # pictures, shapes, a group, a connector, links and a note, saved as .xlsx and .xls, old-shapes
pwsh tools/oracle/windows/make-xls-controls.ps1 [-Out dir]  # form controls of every kind and objects that run macros, saved as .xls, and what Excel reads of it, for fixtures/twins
pwsh tools/oracle/windows/make-xls-tables.ps1 [-Out dir] [-Keep]  # tables with totals, filters, sorts, looks and styles, saved as .xls, and what Excel reads of it, for fixtures/twins
pwsh tools/oracle/windows/make-xls-pivots.ps1 [-Out dir] [-Only pattern]  # workbooks with PivotTables saved as .xls, and what Excel reads of each, for fixtures/xls-pivots
pwsh tools/oracle/windows/make-embedded.ps1              # Excel embeds a text file, embedded.xlsx; its icon gives way to our chart.emf
pwsh tools/oracle/windows/make-objects.ps1 [-Acts dir]   # that object, two ActiveX controls and a form control on one sheet, objects.xlsx
pwsh tools/oracle/windows/make-linked-objects.ps1 -Folder dir  # three objects linked to documents, two of them to one, saved by Excel, linked-objects.xlsx
pwsh tools/oracle/windows/make-digits.ps1 -Folder dir  # numbers of more digits than typing keeps, as .xlsx, .xlsb, .xls and .ods, and what Excel reads back
pwsh tools/oracle/windows/make-splits.ps1 -Folder dir  # sheets split into panes, another pane active on each, as .xlsx and .xls, and the cell Excel has active
pwsh tools/oracle/windows/make-new-book-theme.ps1        # a new book in the Office 2013 - 2022 theme
pwsh tools/oracle/windows/make-encrypted.ps1            # Excel makes the encrypted workbooks of fixtures/encrypted
pwsh tools/oracle/windows/make-other-formats.ps1 -Out dir  # the same workbooks saved as .xlsx, .xlsb, .xls and .ods, and what Excel reads of the last two, for fixtures/twins
pwsh tools/oracle/windows/make-xlsb-pivots.ps1 [-Out dir] [-Only pattern]  # workbooks with PivotTables, slicers and timelines saved as .xlsb, for fixtures/xlsb
pwsh tools/oracle/windows/make-xlsb-sorts.ps1 [-Out dir]  # remembered sorts and scenarios saved as .xlsx and .xlsb, for fixtures/xlsb
pwsh tools/oracle/windows/make-xlsb-sheets.ps1 [-Out dir]  # phonetic guides, custom views and consolidated sheets saved as .xlsx and .xlsb, for fixtures/xlsb
pwsh tools/oracle/windows/make-xlsb-connections.ps1 [-Out dir]  # data connections, query tables and a PivotTable of a connection (make-xlsb-connections.py writes them) saved as .xlsx and .xlsb, for fixtures/xlsb
pwsh tools/oracle/windows/make-ods-drawings.ps1 -Out dir  # shapes.xlsx and pictures.xlsx as Excel saves them as .ods, for fixtures/twins
pwsh tools/oracle/windows/make-protection.ps1           # Excel makes protection.xlsx
pwsh tools/oracle/windows/make-outline.ps1 [-Cases ...]  # grouped rows and columns, and each group command done by Excel
pwsh tools/oracle/windows/make-data-table.ps1 [-Cases ...]  # data tables, and edits around them done or refused by Excel
pwsh tools/oracle/windows/check-data-table.ps1 saved.xlsx  # are zcel's saved data tables still tables, and recalculated?
pwsh tools/oracle/windows/toolpak.ps1 [-Only pattern] [-Out file]  # the Analysis ToolPak's tools run on toolpak-cases.txt, for that session only: Excel's setting for the add-in stays as it is (the cases a tool refuses show its message for a moment)
pwsh tools/oracle/windows/make-advanced-filter.ps1 [-Check saved.xlsx]  # an advanced filter; can Excel clear it in zcel's save?
pwsh tools/oracle/windows/make-dialogs.ps1              # Excel makes dialogs.xlsx: colour, icon and custom filters, sizes, editable ranges
pwsh tools/oracle/windows/make-default-fonts.ps1        # Excel makes books in Arial 10, Aptos Narrow and Meiryo
pwsh tools/oracle/windows/make-insert-cells.ps1         # Excel's Insert and Delete Cells, insert-cells-*.xlsx
pwsh tools/oracle/windows/make-pivot-formats.ps1        # Excel formats pivot tables and moves their fields, formatted-pivot*.xlsx
pwsh tools/oracle/windows/make-sparklines.ps1           # Excel groups, ungroups and styles sparklines (visible)
pwsh tools/oracle/windows/make-pivot-fields.ps1 [-Parts filter,show,group,calc]  # pivot filters on several items, Show Values As, groups, calculated fields
pwsh tools/oracle/windows/make-pivot-drill.ps1 [-Like name]  # pivot items collapsed, buttons and headers hidden, and the records of Show Details
pwsh tools/oracle/windows/measure-recommended-pivots.ps1 [-Like h-*]  # what Insert > Recommended PivotTables offers for the lists of zcel_core's recommended-pivots.txt
pwsh tools/oracle/windows/make-pivot-charts.ps1  # PivotCharts of nine tables, the tables then changed, pivot-charts*.xlsx
pwsh tools/oracle/windows/make-pivot-filters.ps1 [-Like name]  # pivot fields sorted (AutoSort) and filtered (PivotFilters.Add2)
pwsh tools/oracle/windows/make-pivot-subtotals.ps1 [-Like name]  # subtotals by functions, new items in a manual filter, page breaks
pwsh tools/oracle/windows/make-pivot-hand-groups.ps1     # pivot items grouped by hand (Group Selection), state by state, pivot-hand-*.xlsx
pwsh tools/oracle/windows/make-pivot-options.ps1 [-Like name]  # each setting of PivotTable Options, pivot-options-*.xlsx
pwsh tools/oracle/windows/read-pivot-options.ps1 dir  # do the tables zcel saved (write_pivot_options_for_excel) have the settings and cells of Excel's?
pwsh tools/oracle/windows/make-rich-edit.ps1           # Excel formats, types into and replaces characters of cells
pwsh tools/oracle/windows/make-cell-formats.ps1        # Excel makes cell-formats.xlsx: named styles, rarer formats, gradients, [DBNum], checkboxes
pwsh tools/oracle/windows/make-cell-styles.ps1         # Excel makes cell-styles.xlsx: every built-in cell style; tools/cell_styles/generate.py reads them
pwsh tools/oracle/windows/make-cf-shown.ps1            # Excel makes cf-shown.xlsx: conditional formats of every kind and, on its Shown sheet, what each cell shows under them
pwsh tools/oracle/windows/make-date-filters.ps1       # Excel makes date-filters.xlsx: filters by groups of dates, headings without a button, sorts a sheet remembers; -Check file.xlsx applies them again and compares
pwsh tools/oracle/windows/make-icon-filters.ps1       # Excel makes icon-filters.xlsx and .xlsb: filters by icons of Excel 2007 and 2010 and by none, and the rows each shows
pwsh tools/oracle/windows/make-new-rules.ps1           # Excel's New Formatting Rule dialog makes new-rules.xlsx, OK pressed on four rule types; -Log lists its controls
pwsh tools/oracle/windows/make-themes.ps1               # measures every installed theme, colour set and font pair into tools/themes/themes.tsv (then `python tools/themes/generate.py`), and makes theme-src.xlsx, theme-facet.xlsx and theme-parts.xlsx with -Out
pwsh tools/oracle/windows/make-theme-effects.ps1 -Out dir  # the theme part Excel writes for each effect set, font set and theme (then `python tools/themes/parts.py dir`); -Check dir opens what zcel wrote
pwsh tools/oracle/windows/protection-keys.ps1           # what Excel's keys do on it (takes the keyboard)
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/entry-keys.ps1 -Log keys.log  # what Excel makes of entries typed by keys: text cells, signs, undo before Enter, and the mistakes of slips-cases.txt
pwsh tools/oracle/windows/formula-local.ps1 -Out de-DE.tsv  # how a localised Excel writes formulas
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-warning.ps1 -Log sort.log -Seconds 1500  # when the Data tab's sorts and Remove Duplicates ask their Sort Warning, and what they then sort
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-by-color.ps1 -Log colors.log -Seconds 560  # what Sort by Color of a filter's list and the cell menu's Put Selected ... On Top offer, and the rows after each
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-arrays.ps1 -Log arrays.log -Seconds 200  # which arrays go with the rows sorted, and which Excel refuses to tear
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/calculated-columns.ps1 -Log tables.log -Seconds 1500  # when a formula fills a table's column, what Undo takes back, and where a table's name can stand alone
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/table-headings.ps1 -Log headings.log -Seconds 1500  # what numbers, dates and formulas typed as a table's heading become, and what Undo takes back
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/formula-formats.ps1 -Log formats.log -Seconds 3500 "-ScriptArgs:-Family operators"  # the formats formulas typed give their cells, for the lists in formula-format-cases (operators, details, nested, passing, functions, entered-over, typed-over; up to an hour each)
pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/quick-analysis.ps1 -Log quick.log -Seconds 1800  # what Quick Analysis offers for the cells of quick-analysis-cases.txt, and what its totals write
pwsh tools/oracle/windows/apply-names.ps1             # what Apply Names makes of apply-names-cases.txt
pwsh tools/oracle/windows/autosum.ps1 [-Only 'filter*']  # what AutoSum proposes or writes for autosum-cases.txt (visible)
pwsh tools/oracle/windows/circular.ps1                    # which formulas of circular-cases.txt Excel calls circular, and what they show
pwsh tools/oracle/windows/circular-runs.ps1               # the same for runs of entries over two sheets, with iterative calculation too
pwsh tools/oracle/windows/series.ps1                      # what Fill > Series writes for series-cases.txt (Range.DataSeries)
powershell -File tools/oracle/windows/spelling.ps1       # what the Spelling dialog stops at in the texts of spelling-cases.txt (visible, a few minutes)
pwsh tools/oracle/windows/make-linked-pictures.ps1      # linked-pictures.xlsx: pictures of cells that follow them, as Paste > Linked Picture makes; -Check reads the formulas and sizes of those in a file zcel wrote
pwsh tools/oracle/windows/make-links.ps1 -Out C:\zcel-fixtures\links  # a workbook and its source, updated, changed and broken by Excel (fixtures/links)
pwsh tools/oracle/windows/check-links.ps1 -Dir dir        # opens links zcel made in Excel and has it update them
python tools/oracle/windows/scrub.py                    # before committing: takes names and paths out of every workbook
```

Every script starts an Excel of its own through `own-excel.ps1` and closes
that one only, by the process id, name and start time taken when it
started. A new one begins like this, and `tests/oracle_scripts.rs` of
`zcel_io` holds every script to it:

```powershell
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300    # hidden, alerts off, watched, in the ledger
try {
    # ...
} finally { Stop-OwnExcel $x }      # Stop-AllOwnExcel when there are several
```

Give `-Seconds` what the run needs and a little more (14,400 at most).
After a run that went wrong, `leftover-excel.ps1` says whether an Excel is
left. After a change to `own-excel.ps1` or the guard, run
`test-own-excel.ps1 -Excel`.

The scripts must reach nobody's printer, screen, keyboard or clipboard, so
`own-excel.ps1` also holds what keeps them from it:

- Beside each Excel runs a guard (`window-guard.ps1`), started by
  `Start-OwnExcel` before anything is asked of that Excel. It ends it
  within about a tenth of a second when it shows a window, after `-Seconds`
  (900 unless said), and a few seconds after its script has gone without
  stopping it. `Stop-OwnExcel` then warns with what the window said. Two
  windows that ask nothing are hidden instead: the wait for a printer, and
  the buttons beside an activated chart, which a hidden Excel puts in the
  corner of the screen.
- Each start and stop is a line of `ledger.txt`, in the folder
  `ZCEL_ORACLE_SCRATCH` names or in `%TEMP%\zcel-oracle`: process id, start
  time, script. `leftover-excel.ps1` lists the Excels of the ledger that
  still run; `-Stop` ends those whose script has gone, and `-Stop -AtWork`
  the others too. An Excel it does not list may be anybody's: leave it.
- What only an Excel that shows can tell (its ribbon) is read on a private
  desktop, one more desktop of the session that is never on the screen.
  Run the script through `tools/excel_equation/rundesk.ps1`, which makes
  the desktop, and start its Excel with `Start-OwnExcel -PrivateDesktop`,
  which refuses anywhere else; `Show-OwnExcel` then needs no leave. This is
  the guard's only allowance: windows on that one desktop are let be, and
  a window of the same Excel on the desktop people use ends it. No keys can
  be sent there: a script posts messages to its Excel's window or uses UI
  Automation. `rundesk.ps1` fails when the script did, whose words are in
  the log. Its `-ScriptArgs` may hold arguments only: a file name with a
  `;`, `|` or `&` in it stands in quotes, and what would run a second
  command is refused before anything starts
  (`tools/excel_equation/test-rundesk.ps1` tries that, without Excel).
- Alerts stay off. Only `Show-OwnExcel -Alerts` turns them on, for an
  Excel that is on the screen by leave.
- Excel stays hidden. A script that has to show it, or whose hidden Excel
  opens dialogs (which stand on the desktop all the same), stops with a
  message unless `ZCEL_ORACLE_ON_SCREEN` is 1. Set it for one run, when
  nobody is using the machine. Excel's window is put back where it was.
- Keys go to whatever window is in front, so a script that sends them
  checks before each that a window of its own Excel is there.
- A copy that goes through the clipboard is preceded by `Save-Clipboard`.
  Nothing and plain text are put back at the end, over what that Excel put
  there and never over what another program did; with anything else on the
  clipboard the script stops before it copies, and says so.
- Nothing calls `PrintOut` or `PrintPreview`. A page is had with
  `ExportAsFixedFormat`, which writes a PDF file.
- Excel's settings are read and not set. What a script has to set for its
  session (iterative calculation) it sets back.

**make-excel-files** writes `crates/zcel_io/tests/fixtures/excel-oracle/`:
`groupby.xlsx` (GROUPBY and PIVOTBY formulas, one per sheet, listed on the
`Formulas` sheet), `pivot-*.xlsx` (the corpus pivot table in 32
layouts, refreshed by Excel: the three forms with their subtotal,
blank-line and repeated-label settings, each field set on its own as
Field Settings does, several value fields down the rows or across the
top, three column fields, a filter set to an item, number formats, captions and item names, and a
filter on a column of numbers), `threads-src.xlsx` (threaded comments and
notes), `header-picture.xlsx` (a header picture beside a note),
`notes-src.xlsx` (notes over two lines in boxes moved, resized and shown,
and a thread over two lines with two replies),
`charts-src.xlsx` (two charts with Excel's style and colour parts),
`table-src.xlsx` with `table-unlisted.xlsx` (a table read by structured
references of every form, before and after Excel's Convert to Range), and
`phonetic.xlsx` (phonetic guides, which Excel cannot author through COM
without Japanese among its editing languages, so the script puts them
into Excel's file and has Excel save it again). **make-bonds** writes `bonds.xlsx` there: ODDFPRICE, ODDFYIELD,
ODDLPRICE and ODDLYIELD over a grid of dates on every frequency and
basis (the `Bonds` sheet) and the formulas in `bond-cases.txt` (the
`Edges` sheet), which `tests/excel_oracle.rs` compares with zcel.
**make-function-cases** has Excel compute each formula of
`function-cases/<family>.txt` (blocks of cells and formulas; the format
is at the top of the script) and writes the file again with Excel's
results into `crates/zcel_core/src/formula/eval/tests/oracle/`, where
the tests of `eval/tests/oracle.rs` compare zcel with them: numbers as
the doubles Excel holds, not as cells show them, and spilled results
cell by cell. A formula Excel refuses is recorded as refused, and zcel
must refuse it too.
**make-format-cases** has Excel show each value of
`format-cases/<family>.txt` under each of its number format codes and
writes the code Excel kept, the cell's text and `TEXT()`'s answer into
`crates/zcel_core/src/format/oracle/`, where `format/oracle_tests.rs`
compares zcel with them: East Asian numerals (`[DBNum1]` to `[DBNum3]`),
the digits of other scripts, eras and calendars, and the month and day
names of every language Windows knows. `make-format-corpus.py` writes
the case files from grids, and `tools/locale_names/generate.py` writes
`format/locale_names.rs` from the names Excel showed.
**make-entry-cases** types each entry of `entry-cases/<family>.txt` into
Excel and writes what it became into `crates/zcel_core/src/entry/oracle/`:
the value, the number format, the formula bar's text, what VALUE,
DATEVALUE, TIMEVALUE, NUMBERVALUE and `+0` make of the same text, and
what it is as a field of a CSV file. `entry/tests.rs` compares zcel with
them, and `cargo test -p zcel_core entry_corpus_report -- --ignored
--nocapture` prints the agreement by family and every difference.
**make-general-cases** writes `general.txt` there, numbers as text in
each place Excel writes them; the repository keeps every fourth of the
7,067 it makes.
**formula-local** needs an Excel whose UI language is the one to check
(and Windows' regional format of the same country, for the separators);
it writes every function zcel knows and the cases in
`formula-local-cases.txt` through `Formula2` and reads them back through
`Formula2Local`, and `ZCEL_FORMULA_LOCAL=de-DE.tsv cargo test -p
zcel_core --lib matches_a_localised_excel -- --ignored` compares zcel's
formula language with them. It stops on an English Excel unless given
`-AllowEnglish`. **make-encrypted** writes
`crates/zcel_io/tests/fixtures/encrypted`, workbooks under dummy
passwords, and with `-Check` a folder has Excel open the files in it with
the passwords beside them and with a wrong one (`cargo test -p zcel_io
write_ -- --ignored` with `ZCEL_ORACLE_DIR` makes zcel's).
**make-protection** writes `protection.xlsx` there: editable ranges under
passwords of their own and none, and a sheet on which only unlocked cells
may be selected. **make-dialogs** writes `dialogs.xlsx` there: sheets
filtered by cell colour, font colour and icon (conditional formats'
among them) and by two custom conditions, rows and columns sized, and
editable ranges added, each through Excel's automation as the dialogs
would, and prints the rows Excel hid. **make-default-fonts** writes `default-font-arial.xlsx`,
`-aptos` and `-meiryo` there, each with its Normal style in that font, a
bold, a Calibri 11 and a 14-point cell, and prints the row height and
column widths Excel gives the font on the screen it runs on.
**make-new-book-theme** writes `theme-office-2013.xlsx` there: a new book
given the Office 2013 - 2022 theme (the one zcel writes a new book in),
and prints the Normal font and first accent of Excel's own new book and
of that one. **make-chart-styles** drives a visible Excel's Chart Styles
gallery (Chart Design tab, UI Automation) and writes
`crates/zcel_io/src/package/chart_parts/chart-styles.xlsx`, a chart of
each kind zcel makes in each style of its gallery, which zcel builds in,
and `chart-styles-gallery-src.xlsx` and `chart-styles-gallery.xlsx` in
the fixtures: a chart with colours set by hand before and after Style 5.
**make-chart-kinds** writes `chart-kinds.xlsx` beside the first of these
in the same way: stacked, doughnut, lined scatter, radar, bubble, stock,
surface and combination charts in each style of their galleries.
**make-chart-3d** writes `chart-3d.xlsx` there too, each kind of chart in
three dimensions but bubbles in the one style Excel makes it in, and
`chart-3d-views.xlsx` in the fixtures: such charts turned, seen from
nearer, with cylinders and cones, coloured walls and slices pulled out.
**make-insert-cells** writes `insert-cells-*.xlsx`
there: a sheet whose cells B6:C7 are read by formulas, names, conditional
formats, validation and editable ranges, with merged cells and tables past
them, after each of Excel's Insert Cells (Shift Down, Right) and Delete
Cells (Shift Up, Left), and tables Excel deleted rows and a column from
and added columns to that way; the app's
`inserting_and_deleting_cells_moves_what_follows_them_as_excel_does`
compares zcel's edits with them.
**make-pivot-formats** writes `formatted-pivot*.xlsx` there: the corpus
pivot table formatted three ways (formats on items, values, totals and
the corner and conditional formats of each scope; two value fields,
sorted fields and a pivot chart; field headings, a subtotal's label and
captions of its own), each after Excel moved its fields in some way;
`tests/pivot_formats.rs` makes the same moves in zcel and compares.
**make-pivot-fields** writes `pivot-filter-multi*.xlsx`,
`pivot-show-*.xlsx` (each of Excel's twenty "Show Values As" cases),
`pivot-group-*.xlsx` (dates by months, quarters and years and by runs of
days, numbers in ranges, items grouped by hand, in tables Excel made over
the corpus data with a column of dates) and `pivot-calc-*.xlsx`
(calculated fields and a calculated item) there; `pivot_layouts_match_excel`
refreshes each again in zcel and compares every cell.
**make-pivot-drill** writes `pivot-drill-*.xlsx` and `pivot-details.txt`
there, and **make-pivot-filters** `pivot-sort-*.xlsx` and
`pivot-filter2-*.xlsx`: the corpus table collapsed, sorted and filtered in
each way its script lists, which `pivot_layouts_match_excel` refreshes
again in zcel. `field_settings_are_written_as_excel_writes_them` takes the sorts
and filters off, sets them again and compares what is saved.
**make-pivot-charts** writes `pivot-charts*.xlsx` there: PivotCharts of
several kinds, their tables then filtered, rearranged and collapsed.
`crates/zcel_io/tests/pivot_charts.rs` makes the same changes in zcel and
compares the charts.
**make-pivot-subtotals** writes `pivot-subtotal-*.xlsx`,
`pivot-newitems-*.xlsx` and `pivot-break.xlsx`, what Field Settings does,
which the same two tests read.
**make-pivot-options** writes `pivot-options-*.xlsx` there: the corpus
table with labels merged in each form, indents, one to four report
filters down and over, texts for errors and empty cells, items retained,
custom lists, print titles and alternative text. `tests/pivot_options.rs`
compares the merged labels and what is saved; `pivot_layouts_match_excel`
the cells.
**make-pivot-hand-groups** writes `pivot-hand-*.xlsx` there: one table of
sales by city taken through what Group Selection and Ungroup do to the
labels selected (`Range.Group` and `Range.Ungroup` on a union of label
cells), a copy saved at each state: one group, a second in the same
field, a name typed over a label, a third group, a group ungrouped, the
last one ungrouped, an item of a group grouped with one outside it,
groups grouped again in a field above, groups across the top and of an
inner field, and dates and numbers grouped from a start typed into the
Grouping dialog. `groups_made_by_hand_are_saved_as_excel_saves_them`
makes each state in zcel from the one before and compares what is saved.
A range handed back from a PowerShell function or an `if` used as a value
comes back cell by cell, and `Group` on each single cell is "Cannot group
that selection."; the script says where it guards against that.
**make-adjustments** writes `picture-adjustments.xlsx` there: one picture
of ours with each of Excel's corrections, saturations, tones and a few
artistic effects, whose images `tests/picture_adjust.rs` compares with
zcel's; **check-adjustments** has Excel read back what zcel wrote.
**make-sparklines** drives a visible Excel's Sparkline tab and writes
`sparkline-groups-src.xlsx`, `sparkline-grouped.xlsx`,
`sparkline-ungrouped.xlsx`, `sparkline-groups-cleared.xlsx` and
`sparkline-styles.xlsx` (a group in each of the gallery's 36 styles) there.
**make-rich-edit** writes `rich-edit.xlsx` there: cells in column A, and
in B the same after Excel formatted, typed into or replaced some of
their characters through `Characters(start, length)`, and prints each
B's runs as Excel reads them.
**make-book-settings** writes `settings.xlsx`, `.xlsb`, `.xls` and `.ods`
in `crates/zcel_io/tests/fixtures/settings`: a workbook with precision as
displayed, the R1C1 style and 1904 dates, for `tests/book_settings.rs`.
**protection-keys** opens it in a visible Excel and types
at it, reporting where each key moves the active cell and when Excel asks
for a range's password; `-File` and `-Shift 2` run it on zcel's
`protection-moved.xlsx`, whose ranges zcel moved two rows down. Excel stamps the account it runs under into these files (display
name, Microsoft account id in `xl/persons/person.xml`, the folder saved
in), so run `scrub.py` on them before committing; the committed ones say
"Excel User". `tests/excel_oracle.rs` compares zcel with the first two in every
test run. Its ignored test writes zcel's own files for Excel to open:

```
$env:ZCEL_ORACLE_DIR = "$env:TEMP\oracle"
cargo test -p zcel_io --test excel_oracle -- --ignored
pwsh tools/oracle/windows/open-check.ps1 (Get-ChildItem $env:TEMP\oracle\zcel\*.xlsx)
pwsh tools/oracle/windows/dump-content.ps1 (Get-ChildItem $env:TEMP\oracle\zcel\*.xlsx)
```

Beside each `pivot-*.xlsx` it writes `pivot-*.txt`, the grid zcel shows
(filters included), in the form dump-content prints the grid Excel shows
once it has refreshed the table on opening, so the two can be compared
line for line.

**open-check** exits 1 unless every file opened cleanly, and with
`-Failed dir` copies each file that did not there. `-Timeout` (seconds,
default 60) bounds each open; a file that takes longer is a `TIMEOUT`.
A file Excel opens only after a repair is `REPAIRED`, with the lines of
Excel's repair log under it, and one it does not open at all `REFUSED`,
with Excel's message where it gives one. Excel is hidden and its alerts
are off throughout; were it to show a window all the same, it is ended and
the file is a `WINDOW`, with what the window said.

**resave-check** is the open check end to end, and what
`.forgejo/workflows/excel-oracle.yml` runs on the w11 runner: nightly, by
hand, and on pull requests labelled `excel-oracle`. It resaves every file
in `corpus/` and `excel-oracle/` through zcel's `resave` example with no
edits, runs `write_files_for_excel`, and has `open-check` open the lot.
Into `-Out` (default `$env:TEMP\zcel-oracle`) it writes the files,
`summary.txt` with the verdict on each, and `failed/` with copies of the
files that did not open; the job keeps those two as its artefact. It also
cuts a resaved sheet in half and checks that Excel refuses that file: if
the canary ever opens, the check has stopped seeing repairs, and it fails.
The script exits 1 if any file zcel wrote fails or the canary opens.

The runner can drive Excel because it is not a service: the "Forgejo
Runner" scheduled task starts it at logon, as the logged-on user and in
that user's desktop session, so each job's Excel is an ordinary desktop
Excel. A job waits while nobody is logged on. Excel from a service or a
task that runs whether the user is logged on or not lands in session 0,
which Microsoft does not support for Office.

What bit us:

- **Repairs show as a failed open, not a dialog.** With alerts off,
  `Workbooks.Open` of a file Excel would repair fails with "Open method of
  Workbooks class failed" and shows nothing. Opened again with
  `CorruptLoad` 1 it is repaired, still without a window, and what went is
  in `error*.xml` in the temporary folder, which is where `open-check`
  reads it. With alerts on, a repair dialog can stand on the desktop for a
  moment. Excel tolerates some XML out of place (an unknown element in a
  chart, a legend inside the plot area), so a clean open is Excel's
  judgement, not a schema check.
- **A long `WriteResPassword` fails every open**, a clean file's too, and
  `[Type]::Missing` among the arguments fails now and then with "Missing
  parameter does not have a default value": `open-check` names its
  arguments (`InvokeMember`) and gives only those that matter.
- **PowerShell's COM binder fixes a property's type at its first
  assignment.** Setting `Value2` to text and then to a number from the same
  line fails with "Unable to cast System.Int32 to System.String"; the
  scripts set `Formula` to text instead and let Excel parse it.
- **Parameterised properties are methods.** `$pt.RowFields(1)`, not
  `$pt.RowFields.Item(1)`; `@($pt.RowFields)` wraps the collection rather
  than listing it. `Subtotals` is set through `InvokeMember`.
- **Excel is busy after opening a pivot table** with refresh on load, and
  rejects calls (`RPC_E_CALL_REJECTED`) for a moment; the scripts retry.
- **`r` is PowerShell's alias for `Invoke-History`**, so a helper named `R`
  is never called.
- **Threaded comments are stamped in UTC** (`dT` with no zone), and Excel
  orders a thread's replies by that stamp, not by their order in the file.
- Each script quits the Excel it started. Don't kill every `EXCEL.EXE`: one
  may be the user's.
- **An Excel stopped while it starts poisons the next one.** The next Excel
  starts with "Excel couldn't start last time ... start in safe mode?"
  (logged as Office event 2001, "Rejected Safe Mode action" once answered
  No), and its open then fails with a null workbook or hangs, so one
  stopped Excel turned into a run of failed and `TIMEOUT` files, all clean
  when tried again. `open-check` therefore tries a file that did not open
  cleanly twice more (`-Retries`, default 2) before it counts; a repair
  fails every time.
