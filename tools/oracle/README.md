# Excel as the oracle

zcel tests against Excel itself where it can. These scripts drive Excel for
Mac through JavaScript for Automation (JXA) and `osascript`; they need a Mac
with Excel installed and run outside CI.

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
