# Changelog

All notable changes to zcel are recorded in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) as described in the
"Versioning" section below.

## Versioning

zcel is an application, not a library, so its version describes what users
and their files can rely on.

- **Before 1.0**, a minor release (0.x to 0.x+1) may change or remove
  behaviour, and says so under `### Changed` or `### Removed`. A patch
  release (0.x.y to 0.x.y+1) holds fixes only.
- **The public interface** is:
  - the file formats zcel reads and writes, and how faithfully it keeps
    them. A release must never newly corrupt or drop data that an earlier
    release preserved on save; such a regression is treated as breaking
    and blocks the release until it is fixed;
  - the command-line arguments (the files to open);
  - keyboard shortcuts and menu commands;
  - settings and environment overrides: the settings kept in
    `settings.txt` in the configuration directory, `formula-language`
    (a language tag or `auto`) and `office-theme` (`system`, `light` or
    `dark`: File > Office Theme's Use system setting, White and Black),
    `getpivotdata` (`on` or `off`), `formula-bar` (`on` or `off`),
    `paste-options-button`, `insert-options-button` and
    `quick-analysis-button` (`on` or `off`),
    `status-bar` (the statistics it shows, or `none`),
    `custom-lists` (the lists of the Custom Lists dialog),
    `user-name` (Options > General > User name),
    `autocorrect-off`, `autocorrect-added` and `autocorrect-removed` (the
    AutoCorrect dialog),
    `spelling-off` and `spelling-language` (Options > Proofing),
    `recent-functions` (Recently Used's functions) and `recent-symbols`
    (the symbols inserted last) among them;
    `ZCEL_APPEARANCE` (`system`, `light`, `dark`, or `contrast` for
    Windows' Night sky contrast palette), `ZCEL_REDUCE_MOTION` (`1` or
    `0`), `ZCEL_AUTOSAVE_SECS`, `ZCEL_CALC_THREADS`, `ZCEL_CONFIG_DIR`,
    `ZCEL_MENU_BAR` and `ZCEL_SINGLE_INSTANCE` in the app, `ZCEL_CODESIGN` and
    `ZCEL_CODESIGN_IDENTITY` for the macOS bundle script, `ZCEL_ISCC`
    for the Windows installer script, and `ZCEL_APPIMAGETOOL` for the
    Linux AppImage script. Variables meant for
    debugging and tests (`ZCEL_FRAME_STATS`, `ZCEL_PRINT_PREVIEW`,
    `ZCEL_EXPORT_PDF`, `ZCEL_PRINT_WHAT`, `ZCEL_PAGE_BREAKS`,
    `ZCEL_PAGE_SETUP`, `ZCEL_NEW_WINDOW`, `ZCEL_PERF_SLACK`, `ZCEL_RIBBON_TAB`,
    `ZCEL_RIBBON_KEYTIPS`, `ZCEL_RIBBON_CONTEXTS`,
    `ZCEL_PIVOT_FILE`) may change at any time.
- **Not covered:** the Rust crates (`zcel`, `zcel_core`, `zcel_io`) are
  `publish = false`, so their APIs are internal and change freely.
- **The minimum supported Rust version** (`rust-version` in `Cargo.toml`,
  currently 1.89) may rise in a minor release, and the changelog notes it
  when it does.
- **1.0** comes when the milestones in [ROADMAP.md](ROADMAP.md) are done.
- **Tags** are `vX.Y.Z` and match `[workspace.package] version` in
  `Cargo.toml`; pre-releases are tagged `vX.Y.Z-rc.N`.

## Releasing

1. Move the entries under `## [Unreleased]` to a new
   `## [X.Y.Z] - YYYY-MM-DD` heading below it, leave an empty
   `## [Unreleased]` above, and update the link references at the end.
2. Bump `version` under `[workspace.package]` in `Cargo.toml`, then run
   `cargo update -w` so `Cargo.lock` follows.
3. Commit, tag the commit `vX.Y.Z` and push the tag.
4. The `Release` workflow (`.forgejo/workflows/release.yml` on Forgejo,
   the primary repository) builds the macOS, Linux and Windows artefacts
   and publishes a Forgejo release whose notes are that version's section
   of this file.

The same workflow runs on pull requests as a dry run when they touch the
build configuration or the packaging; add the `release-build` label to a
pull request to build its artefacts regardless. It also runs every night
on `main` as a dry run when `main` has changed in the last day, so
ordinary code changes meet the optimised build before a tag.

## [Unreleased]

## [0.3.0] - 2026-12-29

### Added

- Move or Copy Sheet has "To book": the sheets selected go to another open
  workbook or a new one, moved or copied, with their formats, styles,
  names, tables, PivotTables, slicers, drawings, notes and rules. Formulas
  that read a sheet left behind become links, and those of the workbook a
  sheet left read it where it went. Where both workbooks have a name, zcel
  asks which to use, and it says what could not come along. Each of the
  two workbooks can undo it.
- A copied sheet keeps its PivotTables, slicers, timelines, ActiveX
  controls, printer settings, queries and the ranges Consolidate remembers,
  also when the sheet it was copied from is deleted later. Move or Copy and
  Duplicate Sheet take all sheets selected.
- Quick Analysis, by Ctrl+Q or the button at the corner of cells selected
  that hold data: conditional formats, recommended charts, totals under or
  beside the cells, a table or PivotTable, and sparklines, with the choices
  Excel gives for numbers, texts and dates. The sheet shows what a choice
  makes while it is pointed at or the keys are on it; picking it is one step
  for Undo. The button leaves the corner to Paste, AutoFill and Insert
  Options. Options > General leaves it off, kept as `quick-analysis-button`.
- A button comes up at cells just pasted, filled by the handle or inserted,
  as in Excel: Paste Options (Ctrl alone opens it), AutoFill Options and
  Insert Options, each with the other ways to do it. Alt+Shift+F10 opens
  whichever shows. Another choice takes the place of what was done, as one
  step for Undo. Options > Advanced leaves the buttons off, kept as
  `paste-options-button` and `insert-options-button`.
- Rows, columns and cells inserted between others go on with the borders
  both sides have, and rows and columns with the height or width set by hand
  of the one before, as in Excel.
- Find looking in values finds what a formula spills into other cells.
- The fill handle and the selection's edge can be dragged with the right
  button, which ends in Excel's menus: Fill Series, Weekdays, Months, Growth
  Trend and the rest, and Move Here, Copy Here as Values Only, Link Here,
  Shift Down and Copy and the rest.
- The selection dragged by its edge with Shift goes in between other cells,
  which make room, and with Ctrl too a copy of it does.
- The cells' menu has Filter (by the cell's value, colour, font colour or
  icon), Sort (also with the cell's colour, font colour or icon on top),
  Pick From Drop-down List and Define Name.
- Every box of a dialog that takes a reference takes cells picked on the
  sheet: data validation, conditional formats, names, print areas and
  titles, PivotTables, Goal Seek, data tables, scenarios, Solver, Function
  Arguments and the rest, as charts had it. The mouse, the arrows with
  Shift and Ctrl, row and column headers and F4 work as in Excel, F2 gives
  the arrows to the caret, and a button in the box folds the dialog away
  while you pick. Another sheet's cells come with its name. These boxes
  show and take R1C1 in a workbook that uses it.
- New Name and Edit Name take a comment for the name, and the Name Manager
  asks before it deletes one.
- The Name Manager shows each name's value, filters the list by scope,
  errors and tables, lists the tables' names, and changes what a name
  refers to in the box under the list.
- The Conditional Formatting Rules Manager lists the rules of the
  selection, of this sheet or of another, changes the cells a rule applies
  to in its row, and keeps every change until OK or Apply. Cancel leaves
  the workbook as it was.
- The messages of Data Validation take several lines, with Enter between
  them, and "Apply these changes to all other cells with the same
  settings" selects those cells and changes them with the one edited.
- Turned and stacked text is drawn turned in the sheet, at any angle, over
  the cells beside it as Excel draws it: wrapped, shrunk, in runs, merged
  and aligned both ways. The sides and the fill of a cell with borders lean
  with its text. Setting an angle or typing grows the row to the height
  Excel gives it, unless somebody set the row's height; opening a file
  changes no height.
- AutoFit Column Width and a double click on a column's edge measure each
  cell in its own font, size and weight, and turned text as it stands, and
  give Excel's widths. Cells in hidden rows count and those merged across
  columns do not, a filter button gets its room, and a column with nothing
  in it keeps its width, all as in Excel.
- The status bar shows the average, the least, the largest and the sum of
  the selection in the active cell's number format, as Excel does, and only
  the count when a cell of it holds an error. A right
  click anywhere on it, or Shift+F10 on its controls, chooses which are
  shown, and the choice is kept (`status-bar` in the settings).
- Long text whose column is scrolled out of sight, or that the freeze line
  cuts, shows where it runs on over the empty cells in view.
- On Windows zcel prints on a printer chosen on the Print page, with
  copies, a range of pages, one or both sides and collation, on the paper
  and the way round each sheet is set up for. The default printer comes
  first, and one that is offline, paused or out of paper says so. Printing
  shows how far it is and can be cancelled, which gives the workbook back
  at once; closing the window waits for it. A page set up for paper the
  printer has not is made smaller to fit. When printing fails, zcel says
  why. Where there is no printer the pages open as a
  PDF. Before, Print asked Windows for a program that prints PDF files,
  which Windows 11 has not.
- Print Active Sheets prints all the sheets whose tabs are selected.
- Workbooks are saved as `.xls` (Excel 97 to 2003), in File > Save As and
  in place: values, formulas with their results, formats and styles with
  their exact colors, widths, heights and outlines, names, links to other
  workbooks, hyperlinks, notes, validation, conditional formats, filters,
  page setup, protection and document properties. What the file will not
  hold is named before it is written: slicers and ActiveX controls
  among it, and what is past row 65,536 or column IV.
  `.xls` files no longer open read only.
- Pictures, shapes, text boxes, connectors, groups and WordArt of `.xls`
  files are read, shown and kept when the file is saved as `.xlsx` or in
  place, with their text, links and the cells they are tied to, and are
  written when any workbook is saved as `.xls`.
- PivotTables and PivotCharts of `.xls` files are read as such and not as
  plain cells and charts: they can be refreshed, filtered and laid out
  anew, stay when the file is saved in place or as `.xlsx`, and are
  written when any workbook is saved as `.xls`, those with one cache
  sharing it still. Ranks and other calculations newer than Excel 2007,
  repeated labels, and tables whose data comes from a connection are named
  before the file is written.
- Charts and chart sheets of `.xls` files are read, shown and kept when
  the file is saved as `.xlsx` or in place, and are written when any
  workbook is saved as `.xls`. What such a chart cannot have, like the
  kinds that came with Excel 2016, is named before the file is written.
- Form controls of `.xls` files (buttons, check boxes, option buttons,
  lists, scroll bars and the rest) are read, shown, worked and kept, with
  the cells they are linked to and the macro each runs, and are written
  when any workbook is saved as `.xls`. The macros that shapes, pictures
  and charts run are kept too.
- Tables of `.xls` files are read and kept, with their total rows,
  calculated columns, filters, sorts, looks and styles, also those of the
  workbook's own, and are written when any workbook is saved as `.xls`.
- The macros of an `.xls` file stay in it when it is saved, and go with a
  workbook from `.xls` to `.xlsm` or `.xlsb` and back, with their digital
  signature. zcel does not run them.
- A long calculation no longer freezes the window, and Esc stops it. After a
  moment the status bar says "Calculating: (8 threads) 35%", as Excel's
  does, and the calculation goes on beside the window, where cells can be
  selected and typed in while other commands wait. Typing makes it pause
  until the entry is done. After Esc the cells it did not come to keep their
  values, the status bar says "Calculate", and F9 or the next change goes
  on. This holds for F9, for typing, clearing, filling, pasting, inserting
  and deleting cells, for Undo, and for opening a file; a save waits for the
  values, and a text file saved after Esc says when some were not calculated.
- A save asks before it goes over a file another program has written since
  zcel read or saved it, with Excel's choices: save a copy, or overwrite
  the changes. zcel looks as the save begins and again just before the
  file is replaced, and for changes recovered after a crash it knows which
  state of the file they were made to. When the file has gone or cannot be
  read, what only it held comes from the recovery copy, and zcel asks
  before it saves without that.
- A workbook somebody else has open is opened read-only, once zcel has said
  who has it, as in Excel, and saved under another name. Notify tells when
  the file is free. On Windows zcel keeps the files it has open from being
  written by others and leaves Excel's owner file (`~$name`) beside them, so
  Excel and zcel see each other's, on a network drive too. The owner file
  holds the user name of Options > General, for whoever may read the
  folder, and goes when the workbook is closed or zcel ends, however it
  ends. A file whose attribute or rights keep it from being written opens
  read-only too.
- Options has Set precision as displayed and Use 1904 date system
  (Advanced) and R1C1 reference style (Formulas), each kept in the file.
  Precision as displayed asks first, since it takes digits from the
  numbers typed. In R1C1 formulas are shown, typed, pointed at and gone
  round with F4 in that style, the name box and Go To take it, and columns
  have numbers.
- On Windows a save keeps the file's own access rights, streams, attributes
  and the time it was made, as Excel's does. They were lost with each save.
  A save through a symbolic link replaces the file it leads to and not the
  link.
- Sort by Color in the AutoFilter list puts the cells of a fill, a font
  colour or an icon on top, or those with none, and Custom Sort after the
  colours opens the Sort dialog on the list. The cell menu has Sort, with
  Put Selected Cell Color, Font Color and Formatting Icon On Top, which ask
  before they part cells from the data beside them, as in Excel. In the
  Sort dialog No Cell Color, Automatic and No Cell Icon sort too, and the
  colours conditional formats paint count wherever a sort goes by colour.
  Excel reads the font colour a saved filter was sorted by, which it took
  for black.
- A formula typed into a cell gives it the format Excel gives it. Money
  times a number is money, two times subtracted are a time, a date and a
  time added are both, a percentage or a number with decimals shows those
  its value has; PMT, PV, NPV and the depreciation functions give currency,
  IRR and RATE a percentage, TIME `h:mm AM/PM`, and TODAY, DATE and NOW the
  short date, which was `yyyy-mm-dd`. EDATE, EOMONTH and WORKDAY give none.
  Only entering a formula does this, F2 and Enter over one that is there
  too: a paste, undo, a calculation and opening a file leave each cell the
  format it had. A cell that has a format already keeps it from money
  times a number and the like, and gives it up for `=TODAY()` or a cell
  read, where it is one of Excel's own for percentages, dates, times,
  fractions or money.
- Ctrl+Shift+3 formats as `d-mmm-yy` and Ctrl+; types the short date
  (`11/9/2026`), as in Excel; both had `yyyy-mm-dd`. The Number Format box
  has Short Date for `m/d/yyyy`.
- The AutoFilter list shows a column's dates as Excel does, by year, month,
  day, hour, minute and second, with groups that open and close (Left and
  Right on the keyboard) and tick all the dates in them.
- Excel's keys for Windows, on Windows and Linux. Among those that did
  nothing before: Ctrl+[ and Ctrl+] go to precedents and dependents,
  Ctrl+' and Ctrl+Shift+' copy the formula or the value from above,
  Ctrl+Shift+* selects the current region, Ctrl+Shift+& draws an outline
  and Ctrl+Shift+_ takes the borders off, Ctrl+2, 3 and 4 are bold,
  italic and underlined, Ctrl+6 hides the drawings, Ctrl+. goes round the
  corners of the selection, F3 lists the names to put in a formula, Alt+F1
  makes a chart, Ctrl+Tab goes to the next window, Alt+Page Up and Page
  Down go a screen to the side, and End followed by an arrow jumps.
  Ctrl+Shift and the wheel scroll sideways. `docs/shortcuts.md` has them
  all.
- F4 and Ctrl+Y repeat the last command on what is selected now, as in
  Excel: a format, borders, a cell style, an insertion or deletion, a
  size, hiding, a fill, clearing, merging, a new sheet, a paste. After an
  Undo they redo. In an entry F4 still turns the `$` of a reference.
  Rows deleted or inserted repeat as the column, or the cells, selected
  now. A paste repeats only while the clipboard holds what was pasted.
- Ctrl and a key of the digits go by the digit on keyboards that type
  something else there without Shift, such as the French one (on Windows).
- Go To and the Name Box take several areas and names, with commas between
  them (`A1,C3:D4,Totals`), and names that stand for several areas.
- Dragging the edge of one of several selected columns or rows sizes them
  all, in one undo step, and a double click fits them all; with the whole
  sheet selected, every one. A tip shows the width or height while
  dragging, in Excel's units and in pixels. Escape while dragging leaves
  the size as it was. Rows a filter hides keep their height and stay
  hidden when the rows round them are sized, here and in Row Height.
- Insert and Delete Cells work on every sheet of a group.
- A formula typed without its last brackets or closing quote is entered
  with them (`=SUM(A1:A9`), and for other slips (`==1+1`, `=SUM(1,2))`,
  `=A1=>2`, `=2(3)`, `=1,000+2`, `=$5+1`, `=IF(A1,"yes)`) zcel offers the
  formula it takes to be meant.
- Sorting one column of a list no longer tears its rows apart unasked.
  When data beside the selection would be left out, Sort A to Z, Z to A,
  the Sort dialog and Remove Duplicates ask first, as Excel does:
  expand the selection, or go on with it alone. In a table the whole
  table is sorted, and a selection partly in a table is refused. A list
  beside a table is sorted without it.
- A sort takes pictures and shapes in one row along with the row, and
  arrays in one row too. An array over several rows is no longer broken
  up: the sort is refused, and so is Remove Duplicates.
- A copied sheet has its tables, under new names, and its formulas read
  them. The copy had plain cells before.
- A formula changed in a calculated column of a table changes the whole
  column, and one typed or pasted beside a table fills the new column.
  A column is calculated when a formula was entered down all of it or
  the file says so: cells that only happen to hold the same formula are
  left alone. Rows and cells inserted in a table, and rows it gains when
  resized, get the formula where they are empty. Undo takes back the fill first, then the table's growth, then the
  entry. A column with a value typed over one of its cells keeps them
  all, and new rows still get its formula. A new column with no
  heading is Column1, or the next number free, as in Excel.
- A table's name alone is its data in formulas and defined names:
  `=ROWS(Sales)`, `=VLOOKUP(A1,Sales,2)`.
- The Sort dialog calls the orders of dates Oldest to Newest and Newest
  to Oldest, going by what most of the column's cells are.
- Insert > Signature Line puts in a line to sign on, and asks who is to
  sign, their title and e-mail address, what they are told, and whether
  they may add comments and the date shows. A double click, or Signature
  Setup in its menu, asks again. Lines in Excel's files are shown,
  printed and kept, and Excel reads back the setup of zcel's. Signing
  itself is not there yet.
- Insert > Screenshot puts in a picture of another window, chosen by its
  title, or of the part of the screen you drag over. On macOS and Linux
  the system's own picker asks which, and for the permission. Nothing is
  captured before you choose. The picture waits for an entry or a dialog
  you went on to, and is not put in another workbook opened meanwhile.
  A file the Linux desktop keeps of it in your Pictures is left there.
- A workbook that is digitally signed says so in a bar above the sheet
  and opens to be read. Edit Anyway, and saving it, ask first, since the
  file saved has no signatures. So does saving changes recovered for one,
  and it is given no password before Edit Anyway.
- Insert Picture and Format Picture work in the Header and Footer dialogs
  of Page Setup.
- Paste > Linked Picture: a picture of the copied cells that follows
  them, on its own sheet or another. Linked pictures of Excel's files,
  the Camera's too, follow their cells as well, and are saved as Excel
  saves them.
- Pictures in headers and footers show in Page Layout view and Print
  Preview and are printed and exported to PDF, where Excel prints them, at
  the size, with the crop and in the colours the file gives them. The
  Header & Footer tab's Picture puts one in from a file, and Format
  Picture changes its size, crop, colour, brightness and contrast.
- Home > Copy > Copy as Picture puts a picture of the selected cells, or
  of the selected drawings together, on the clipboard: as the screen shows
  them or as they print, clear between what is drawn or as a bitmap on
  white. Paste makes a picture of it as large as they are, and Paste >
  Picture makes one of the cells copied.
- Arrange > Group > Regroup groups again what was ungrouped, and Align has
  Snap to Grid, Snap to Shape and View Gridlines. With a snap on, or Alt
  held for the grid, a drawing dragged, sized or drawn goes to the lines
  between cells or to the edges of other drawings.
- Home > Find & Select > Select Objects: the pointer selects drawings, by
  a press or by a rectangle dragged round them, and not cells, until
  Escape.
- PivotTable Analyze > Options > Show Report Filter Pages makes a sheet
  for every item of a report filter, named after it, with a copy of the
  PivotTable that shows that item alone.
- Formulas > Define Name > Apply Names puts names in the place of the
  references they stand for, in the formulas selected or in the whole
  sheet's, with Excel's choices: ignore relative and absolute, use the
  names of a cell's row and column, and which of the two to leave out and
  to write first.
- The parts of a chart can be selected. Click a chart that is selected to
  pick the part under the pointer (the title, the legend, an axis, the
  gridlines, the plot area, a series), and click again for a single
  point, data label or legend entry. The arrow keys go from part to part,
  Esc steps back out, and Delete removes the part. The Chart Elements box
  on the Chart Format tab lists the parts by Excel's names and selects
  the one you choose. Screen readers hear each part by its name.
- Parts of a chart can be dragged. The title, the axis titles, the legend,
  the plot area and a single data label go where they are dropped, inside
  the chart, and the legend and the plot area are sized by their handles.
  Each drag is one undo step, saved as Excel saves it, and places set in
  Excel are drawn.
- The Format pane sets more of a chart's parts, each as one undo step and
  saved as Excel saves it: the markers of a line (their kind, size, fill
  and border), the angle of a pie's first slice and how far its slices or
  one of them are pulled out, the transparency of fills and lines, and
  gradient fills with their stops. Pies and doughnuts are now drawn with
  their slices pulled out, the markers X, star, plus, dot and dash are
  drawn as themselves, and a rectangular gradient is drawn as one.
- Data labels can say words of their own, or the text of cells (Value From
  Cells), and Add Chart Element has Data Callout, labels in boxes that
  point at what they are of.
- The text of titles, axes and data labels is turned in the Format pane
  (Alignment), and the labels of an axis Excel has turned are drawn so.
- A category axis can be one of dates or of words (Axis Type). Dates are
  drawn as far apart as they are, with room for the days between, as Excel
  draws them. The axis has the labels Excel gives it, by the day, week,
  month or year, turned where there is no room for them level; it follows
  the bounds, the units, the base unit and the number format a file sets,
  and a trendline over dates is fitted by the days.
- A chart's area, plot area, legend, series and points take a shadow and a
  glow from the Effects page of the Format pane.
- The selected part of a chart can be formatted. Shape Fill and Shape
  Outline on the Chart Format tab give it a colour, no fill or no outline,
  a line weight and dashes; Bold, Italic, Underline, the font, its size and
  Font Color on the Home tab format its text. Titles have a box to fill and
  outline, and single points, data labels and legend entries, trendlines,
  error bars and the data table are formatted on their own. A colour picked
  from the theme is saved by its name and follows a change of theme in
  Excel. Reset to Match Style puts the part back as the
  chart's style has it. Each is one undo step and is saved as Excel saves
  it.
- Format Selection on the Chart Format tab opens the Format pane on the
  selected part of a chart, called after it as in Excel: Format Data
  Series, Format Axis, Format Legend. Besides fill and line it sets the
  gap and overlap of bars and the axis a series is on; the bounds, units,
  display units, logarithmic scale, crossing, tick marks, label position
  and number format of an axis; where the legend is and whether the plot
  makes room for it; what data labels say, where and how; and trendlines,
  error bars and the data table. The pane follows the selection, each
  change is one undo step, and all of it is saved as Excel saves it. The
  launchers of Shape Styles and Size open the pane too, and so does the
  chart's own menu.
- Charts draw the minor tick marks, the minor units and the display units
  of an axis, with the label that says them, and a legend laid over the
  plot.
- Picture Format > Corrections has Sharpen/Soften, and Color has Color
  Saturation and Color Tone; Artistic Effects has Blur. They look as they
  do in Excel, are saved as Excel saves them with the original image kept,
  and can be changed or taken off again, also on pictures adjusted in
  Excel. The Format Picture pane sets all but Blur by numbers. Large pictures
  are worked on while you go on.
- An object that is not Locked can be selected, moved, sized, formatted and
  deleted on a protected sheet, and the text of a shape without Lock text
  can be typed there, as in Excel. Format Control has a Protection tab with
  both settings for form controls.
- Ctrl+Alt+5 selects the first object of the sheet, and Tab goes on from it.
- Screen readers are told the items of a list box and which are chosen, and
  the number of a spin button or scroll bar with its ends, and can change
  them. Charts, shapes, text boxes, groups and SmartArt say which they are,
  and what is in a group is told too.
- The Selection Pane hides and shows form controls and embedded objects, and
  the file says so where Excel looks for it.
- The Format Shape pane, called Format Picture, Format Slicer or Format
  Timeline after what is selected. It opens from the launchers of Shape
  Styles, WordArt Styles, Picture Styles and Size, and from Format Shape
  or Format Picture and Size and Properties in an object's menu. Shapes
  can be filled with gradients and patterns and made partly clear; lines
  can be double or triple, with their caps, joins and arrowheads chosen;
  shadows, reflections, glows and soft edges are set by numbers. Size,
  rotation and scale are typed, and an object can keep its proportions,
  stay where it is when cells change, or be left out of print. Text in a
  shape can be turned, centred, given margins or left unwrapped, and a
  shape can grow with its text. Each change is one undo step and is saved
  as Excel saves it.
- Insert > WordArt puts letters on the sheet in one of Excel's twenty
  styles, with the words selected so that typing takes their place. Shape
  Format > WordArt Styles gives any of them to the text of a shape, and
  Clear WordArt takes it off.
- Shape Format > Text Effects gives the letters of a shape a shadow, a
  reflection or a glow, and Transform bends them along an arch, a circle
  or a wave, or into any of Excel's forty forms. The Text Effects page of
  the Format Shape pane sets the effects by numbers. Each is one undo step
  and is saved as Excel saves it.
- Letters in shapes show on the sheet, in print and in PDF with their
  gradients, patterns, outlines, shadows, reflections, glows and
  transforms, in files made by Excel too. Bevels are kept and not shown.
- Shape Format > Text Outline draws a line around the letters of a shape.
  It is saved for Excel; zcel does not show it yet.
- The rest of PivotTable Options. Labels can be merged and centred, row
  labels of the compact form indented by any amount, report filters laid
  down or over in several columns, and a text shown for empty values and
  for errors. Items sort in the order of your custom lists, items the data
  no longer has are kept or dropped, and formatting is kept or cleared at a
  refresh. Row labels repeat on each printed page, the expand and collapse
  buttons print, and the table's headings can be the sheet's print titles.
  Showing details can be forbidden, the source data left out of the file,
  and a title and description given for screen readers. Each is one undo
  step and is saved as Excel saves it.
- The cell menu of a PivotTable's label collapses or expands the item to a
  field you name (Collapse to "Region", Expand to "City"). Show Details is
  greyed where the table's options forbid it.
- Sort and Filter in the cell menu of a PivotTable, with Keep Only Selected
  Items and Hide Selected Items.
- Equations in text boxes and shapes are drawn: fractions, scripts,
  radicals, sums and integrals with their limits, brackets that grow,
  matrices, accents and the rest of what Excel's equations hold, in the
  line of the text or alone in the middle, on the sheet and in print and
  PDF. They are set in Cambria Math when the computer has it, else in
  another math font it has. Insert > Equation puts one in a text box,
  typed in linear form (`a/b`, `x^2`, `\sqrt x`, `\sum_(i=1)^n i`,
  `\alpha`) and built up at each space, as Excel builds it, with the
  caret in what was built: the arrow keys go through numerator and
  denominator, scripts and limits, and Backspace at a fraction or a root
  selects it before it takes it out. It is saved as Excel saves its own.
  An equation Excel wrote is kept in the file as it was, and typing in
  it changes only what is typed: where its limits stand, which sides of
  a box are drawn and letters set upright by hand stay as they were.
  Copying text that holds an equation puts the equation on the clipboard
  in linear form. A screen reader is told a shape's text, an equation in
  it in linear form.
- The Equation tab, shown while the caret is in an equation: the
  Equation gallery of ready-made equations, Professional and Linear,
  Normal Text for the letters selected, the Symbols gallery with its
  eight sets (Basic Math, Greek Letters, Letter-Like Symbols, Operators,
  Arrows, Negated Relations, Scripts, Geometry) and the eleven
  Structures galleries (Fraction, Script, Radical, Integral, Large
  Operator, Bracket, Function, Accent, Limit and Log, Operator, Matrix),
  each with Excel's entries under Excel's names. An entry goes where the
  caret is, its empty places to be typed in, and what is selected goes
  into the first of them. Ink Equation, the LaTeX conversions and
  Equation Options are shown disabled.
- Workbooks can be saved as Excel Binary Workbooks (`.xlsb`) and as
  OpenDocument spreadsheets (`.ods`): both are types of Save As, and a
  workbook opened from one of them is saved back into it. When the format
  has no place for something in the workbook, zcel says what and asks
  before it writes the file. Checkboxes in cells and the view and page
  setup of chart sheets are now read from `.xlsb` files too.
- `.ods` files hold shapes, text boxes, connectors and groups, with their
  fills, lines, text, shadows, places, turns and flips, and how pictures are
  cropped, turned, outlined, lightened and shaded. zcel opens them from files
  of Excel and LibreOffice and saves them; before, both left them out. So do
  links on empty cells and pictures behind the cells of a sheet. Shapes,
  pictures and charts size with their cells, only move with them or stay where
  they are as they did, and are hidden, not printed or decorative again. The
  question before saving names what else shapes lose, and the message on
  opening what of a file's shapes zcel has no form for.
- Shape Format > Shape Effects gives the selected shapes, lines and
  groups a shadow, a reflection, a glow or soft edges, each shown on the
  shape before it is chosen, and WordArt Styles > Text Fill colours a
  shape's text.
- Chart Design > Chart Styles shows the styles on the chart itself.
- PivotTable Analyze and PivotChart Analyze > Filter Connections choose
  which slicers and timelines filter the PivotTable.
- Formulas > Error Checking > Circular References lists the cells on
  cycles and goes to the one chosen; Find & Select opens the Selection
  Pane; Insert > PivotChart has PivotChart & PivotTable.
- The Analysis ToolPak. Data > Data Analysis lists its 19 tools: the
  three Anovas, Correlation, Covariance, Descriptive Statistics,
  Exponential Smoothing, the F-Test, Fourier Analysis, Histogram, Moving
  Average, Random Number Generation, Rank and Percentile, Regression,
  Sampling, the three t-Tests and the z-Test. Each writes the table
  Excel writes, with its charts, to a range, a new sheet or a new
  workbook. It asks before it writes over anything, and one undo takes it
  back. The window stays responsive while a tool works, says how far it
  is and offers to stop it; results that would not fit the sheet, or
  would fill more than 4,194,304 cells, are refused at once.
- Solver (Data > Analyze > Solver) finds the values of some cells that
  make a formula largest, smallest or a given number while constraints
  hold, integer, binary and all-different ones among them. It has
  Excel's three methods (Simplex LP, GRG Nonlinear, Evolutionary) and
  their options, works while the window stays responsive and can be
  stopped. The solution is kept or the values put back, saved as a
  scenario, and told in an Answer report or, for a linear model, a
  Sensitivity report. It ends with Excel's message, also for text where a
  number is asked for and for variables without the bounds that the
  Evolutionary method needs. The model is kept in the file as Excel keeps it,
  so each opens the other's, and can be saved to cells and loaded.
- A name can stand for several areas (`=Sheet1!$A$1:$A$3,Sheet1!$C$1`),
  which `SUM` and others take and which follow inserted lines.
- SmartArt is shown and printed as Excel last drew it, and can be moved,
  sized, copied and deleted.
- Insert > SmartArt makes a diagram: a list, a process, a cycle or a
  hierarchy, chosen and typed in one dialog that shows what comes of it.
  Edit Text, F2 or a double click opens the lines of any diagram, Excel's
  too: lines can be retyped, added, removed, and set a level lower or
  higher, and the diagram is laid out again by its own rules. It stays
  SmartArt, which Excel opens and edits. The menu of a diagram has Change
  Layout, Change Colors, SmartArt Styles and Right to Left, and one that is
  sized, or whose columns or rows are, is laid out anew in its size.
- The SmartArt Design tab, while a diagram is selected: galleries of
  layouts and styles, Change Colors, Reset Graphic, Text Pane, and the
  commands for a single shape. A click on the selected diagram, or Enter,
  selects a shape; the arrows go to the next, Esc back to the whole, Delete
  takes the shape out, and Add Shape, Add Bullet, Promote, Demote and Move
  Before and After do to it what they do in Excel.
- A sheet's background is shown, repeated behind the cells and not printed,
  and Page Layout > Background sets or deletes it. Pictures that are linked
  to a file rather than kept in the workbook are shown when the file is on
  this computer, with Excel's box in their place when it is not. Nothing is
  fetched from a server or the web.
- Pictures in cells. Place in Cell on the Picture Format tab puts a picture
  in the cell under its corner, Insert > Pictures puts one from a file
  there, and Place Picture over Cells in the cell's menu takes it out
  again; each is one undo step. A picture in a cell is a value: it shows as
  large as its cell lets it, prints, is copied, filled, sorted and found by
  its alternative text, and a formula that reads the cell shows it too
  (`=A1`, IF, INDEX, XLOOKUP, SORT and others), as in Excel. Those of Excel
  files are shown and saved as Excel saves them; before, such a cell showed
  `#VALUE!`.
- Pictures are cropped, turned and given looks, on the Picture Format tab.
  Crop shows the whole image with black handles to pull; its menu crops to
  a shape, to eleven proportions, and with Fill and Fit to the picture's
  box. Excel's 28 picture styles, its borders, shadows, reflections, glows
  and soft edges, brightness and contrast, recolours, a transparent colour
  and transparency each show in a gallery on the picture itself. Change
  Picture shows another image in the look of the first, Reset Picture takes
  the look off (and with Size the crop and the turn), and Compress Pictures
  takes out what is cropped off and the pixels nobody sees. Pictures have
  the handle that turns shapes, and Rotate and Flip work on them. Each
  change is one undo step, and Excel reads it back as set.
- What Excel files do to pictures is drawn, in the window, in print and in
  a PDF: crops, crops to a shape, turns, borders, recolours, light,
  transparency, shadows, reflections, glows and soft edges. The effects of
  shapes are drawn too.
- Insert > Symbol: the characters of a font by subset, with each one's
  Unicode name and its code in Unicode or ASCII, the symbols used last,
  and the special characters (dashes, spaces, quotes, marks of
  direction). Insert puts the character at the caret of the cell or text
  box being edited, or starts editing the active cell, as in Excel, and
  the dialog stays open for more. The names are the Unicode Character
  Database's.
- Page Layout > Effects gives the workbook one of Excel's sets of effects:
  the fills and lines of shapes in a theme style. A theme chosen from the
  Themes gallery now brings its effects too, with its fonts for other
  scripts and the rest of what Excel writes for it.
- Browse for Themes takes the theme of an Office theme file (`.thmx`) or
  of another workbook, document or presentation, its pictures included,
  and Save Current Theme writes the workbook's as a `.thmx` file. Themes,
  colours and fonts a person made are kept beside zcel's settings and
  listed under Custom in every workbook, with Apply, Edit and Delete on
  their menu.
- Pointing at a theme, colours, fonts or effects in their gallery shows
  the sheet in them, until the pointer leaves or one is chosen.
- Spelling (Review > Spelling, F7) checks the text of cells, notes, text
  boxes and shapes, the titles of charts and their axes, and the header
  and footer, in Excel's dialog and Excel's order. Ignore Once, Ignore
  All, Add to Dictionary, Change, Change All, Delete for a word said
  twice, AutoCorrect, the dictionary language, Options and Undo Last are
  there, and each change is one step to undo. zcel comes with an English
  (United States) dictionary and uses the Hunspell dictionaries the
  system has. Options > Proofing says what is passed over and holds the
  custom dictionary.
- EMF and WMF pictures are drawn, on the sheet, in Print Preview and in
  print, sharp at every zoom, where a dashed outline stood for them; so
  are such pictures inside groups and as fills of shapes. An embedded
  object (a Word document, a file shown as an icon) and an ActiveX
  control show the picture their program left in the file. The files
  keep all of them as they were.
- Links to other workbooks. A formula can read a cell or a name of
  another workbook, by its file name when it is open
  (`=[Plan.xlsx]Sheet1!A1`) or by its path when it is not, and follows an
  open one as it changes. Data > Workbook Links lists the workbooks the
  formulas read, to refresh, open, find in the sheets, lead to another
  file or break; the last two are undone like any other change. A
  workbook with links asks on opening whether to update them, as its own
  setting says, and nothing is read from another file before you say so.
- Right-to-left sheets. A sheet saved from right to left opens that
  way, and Page Layout > Sheet Right-to-Left turns the current sheet
  (zcel shows the command always; Excel only when a right-to-left
  editing language is installed). Column A is at the right with the
  row headers and the outline bar past it, the vertical scroll bar is
  at the left, and the horizontal one runs from the right. The
  selection, the fill handle, frozen and split panes, merged cells,
  borders, notes' and errors' marks, filter and list buttons, table
  handles, drawings, charts, tracer arrows, Page Break Preview and
  Page Layout view with its rulers all follow. The left and right
  arrows go the way they point, Tab goes on along the columns, and Home
  goes to column A, as in Excel. Text that begins with a Hebrew or
  Arabic letter stands at the right of its cell under the General
  alignment, on any sheet, and so does text whose reading order is
  set to right-to-left. The direction is each sheet's own, read from
  and written to the file (`rightToLeft`); a new sheet runs from left
  to right.
- 3-D charts are drawn with their depth: columns, bars, lines, pies,
  areas and surfaces, turned, tipped and seen in perspective as their
  file says, with walls, floor, cylinders, cones and pyramids, and slices
  pulled out. They were drawn flat before. Insert > Charts, Insert Chart
  and Change Chart Type offer them, and Edit Chart has a 3-D Rotation
  section: X and Y Rotation, Perspective, Right Angle Axes, Autoscale,
  the depth, the height, the gap depth and the shape of the columns.
- Insert > Recommended Charts offers charts drawn from the selection, in
  the order Excel recommends them; every kind is on the All Charts page
  beside it.
- Charts draw logarithmic axes, axes that cross where the file says,
  axis labels along either side of the plot, tick marks on value axes,
  and blank cells as gaps, as zeros or passed over by the line. Edit
  Chart sets the log base, the crossing and the empty cells.
- Quick Layout for waterfall, funnel, histogram, Pareto, box and whisker,
  treemap and sunburst charts, with Excel's layouts for each.
- Shapes and text boxes are made: Insert > Shapes is a gallery of Excel's
  157 shapes, drawn by a drag (Shift for a square or a level line), by a
  click, or with Enter at the active cell. Text is typed in a shape as it
  will stay; the handles size it, turn it and change its form, turned with
  it; the Shape Format tab has the theme's styles, fill, outline with
  weights, dashes and arrows, Change Shape and the size in inches. The
  Font and Alignment groups work on a selected shape.
- Several objects are selected with Shift or Ctrl and a click, and moved,
  sized, lined up, spaced, grouped and ungrouped, turned, flipped and put
  a step forward or backward together. The Selection pane lists the
  objects of the sheet, front to back, to select, name, order, hide and
  show them.
- Charts, shapes and pictures are copied, cut and pasted, on their sheet,
  on another and in another workbook, with all that their file says of
  them; Ctrl+D and dragging with Ctrl held duplicate one. Each is one step
  to undo, and other applications are given an image of it.
- Tab and Shift+Tab go round the drawings of a sheet once one is selected,
  and screen readers are told the name and the alternative text of charts
  and pictures.
- Page Layout view (View > Page Layout, and the button in the status
  bar). The sheet is drawn as the sheets of paper it prints on, each
  with its margins, at the paper's size for the print scale, with empty
  pages after the last that say "Click to add data". Cells are selected,
  typed in and scrolled as in the normal view. A header or footer is
  typed in place: a click in one of its three sections opens it, as
  does Insert > Header & Footer (which used to open Page Setup), with
  the Header & Footer tab for the page number, the number of pages, the
  date, the time, the file's path and name and the sheet's name, the
  ready-made headers and footers, Go to Header and Go to Footer, and
  the options for a different first page, different odd and even pages,
  scaling with the document and aligning with the margins. Rulers
  across the top and down the left measure the page of the active cell
  in inches or centimetres, by the system's region, and a margin is
  dragged where it ends on a ruler; View > Ruler hides them. A click
  between two pages hides the white space round them, and another
  shows it again. Frozen panes are unfrozen on the way in, after
  asking, as in Excel. The view starts at 100%, keeps a zoom of its
  own and is saved in the file.
- Recommended PivotTables, on Insert and PivotTable Analyze: up to ten
  PivotTables that suit the data at the active cell, each drawn as it
  would be. OK puts the one chosen on a new sheet, Blank PivotTable one
  with no fields yet. The first is nearly always the one Excel offers
  first.
- PivotCharts. Insert > PivotChart and PivotChart on PivotTable Analyze
  chart the PivotTable at the active cell, as any chart command now does
  there; elsewhere Insert > PivotChart makes a PivotTable and its chart of
  a list together. The chart follows its table when that is refreshed,
  filtered, by a slicer or a timeline too, or rearranged, and colours stay with the
  items they were given to. Its field buttons sort and filter as the
  table's own do, + and - show and hide the fields of its axis, and Switch
  Row/Column turns the table. The PivotChart Analyze tab has Options,
  Insert Slicer, Insert Timeline, Refresh, Change Data Source, Clear, Move
  Chart, Calculated Field, Field List and Field Buttons. Excel's PivotCharts are read as such
  and stay PivotCharts when saved, and those made in zcel are PivotCharts
  in Excel.
- Timelines. Insert > Timeline and Insert Timeline on PivotTable Analyze
  put a line of dates on the sheet for a field of dates: a click on a
  year, quarter, month or day shows that period alone, a drag a run of
  them, and an end of the run can be pulled; the level is chosen on the
  timeline, and Clear Filter shows every date again. The Timeline tab has
  its caption, Report Connections (one timeline for several PivotTables),
  Excel's twelve styles, its size and which of its parts are shown. A
  copy filters with the first, and one cut and pasted on another sheet
  goes on filtering its PivotTables. Tab takes the keyboard into it as in
  Excel: the arrows, Home, End, Page Up and Page Down go from period to
  period, and Enter or Space chooses one.
  Timelines in Excel's files are drawn and work, and those made or changed
  in zcel are timelines in Excel.
- Slicers. Insert > Slicer, Insert Slicer on Table Design and on
  PivotTable Analyze put buttons on the sheet that filter a table by a
  column, or PivotTables by a field. A click chooses one item, Ctrl+click
  adds or takes one, Shift+click and a drag choose a run, and the header
  has Multi-Select (Alt+S) and Clear Filter (Alt+C); items the other
  filters leave no data for are dimmed and come last. A slicer is moved
  and sized as a picture is, and Tab takes the keyboard into it. A copy
  of one filters with the first, and one cut and pasted goes on filtering
  what it filtered. On a sheet from right to left it is mirrored. The
  Slicer tab has its caption, Slicer Settings (its name, the order of
  its items, those with no data), Report Connections (one slicer for
  several PivotTables), Excel's fourteen styles, the columns and size of
  its buttons, and its own size. Every choice is one step to undo.
  Slicers in Excel's files are drawn and work, and those made or changed
  in zcel are slicers in Excel.
- Workbooks encrypted with a password open once it is typed, and File >
  Info > Encrypt with Password sets, changes or removes a workbook's
  password. The files are encrypted as Excel 365 encrypts them, and
  autosaved copies of such a workbook are encrypted too.
- `.xlsb` workbooks are read in full, where only their cells, formulas,
  names and merges were: formats and styles, widths and heights, notes,
  hyperlinks, tables, conditional formats, validation, filters,
  protection, print settings, sparklines, charts, pictures and macros.
  Saving one as `.xlsx` keeps them. Connections are still
  left out, which the message on opening says.
- PivotTables of `.xlsb` workbooks are read, where only the values of
  their cells were, and are written when a workbook is saved as `.xlsb`,
  with their fields, items, filters, formulas, options, formats and the
  data they keep. PivotCharts stay with their tables. One on outside data
  or a Data Model still becomes plain values, which the question before
  the save says.
- Slicers and timelines of `.xlsb` workbooks, with styles of the
  workbook's own for them, are read, and written when a workbook is saved
  as `.xlsb`.
- Scenarios, and the sorting a table or sheet remembers, are read from
  `.xlsb` workbooks and written to them.
- Custom views and phonetic guides, those of notes too, are read from
  `.xlsb` workbooks and written to them, where both were left out.
- Data connections, query tables and the PivotTables of a database are
  read from `.xlsb` workbooks and written to them. zcel still does not
  refresh them.
- `.xls` workbooks (Excel 97 to 2003) are read with their formats and
  styles, widths and heights, notes, hyperlinks, conditional formats,
  validation, filters, protection, names, print settings and document
  properties, where only their cells, formulas, names and merges were.
  Those with a password to open, or a protected structure, open too.
  Tables, PivotTables and macros are still left out, which the message on
  opening says.
- `.xls` files older than Excel 97 are read the same way, where only
  their cells, formulas and names were: workbooks of Excel 5.0 and 95,
  and the single sheets of Excel 2 to 4.
- `.ods` workbooks (OpenDocument, as LibreOffice and Excel save them) are
  read with their formats and styles, widths and heights, notes,
  hyperlinks, conditional formats, validation, filters, protection, frozen
  panes, print settings, document properties, pictures and charts, where
  only their cells, formulas, names and merges were. Saving one as `.xlsx`
  keeps them. Shapes, form controls, PivotTables, macros and links to
  other files are still left out, which the message on opening says.
- Page Layout > Themes, Colors and Fonts are galleries: each theme as a
  picture in its colours and heading font, each colour set as a row of
  its swatches, each pair of fonts in the fonts themselves, with the
  workbook's own marked. Customize Colors and Customize Fonts make
  colours and fonts of the workbook's own (Create New Theme Colors,
  Create New Theme Fonts), kept in its theme and undone in one step.
- The Font box of the Home tab and the Font page of Format Cells list
  the theme's two fonts first ("Calibri Light (Headings)", "Calibri
  (Body)"): a cell given one follows the theme when its fonts change.
- Characters of a cell with a font of their own follow a new theme when
  they are in a theme font or a theme colour, and a workbook saved as a
  new file keeps which of them are.
- Shapes, text boxes, connectors and groups are drawn, on the sheet, in
  Print Preview, on paper and in PDFs: all of Excel's preset shapes and
  freeforms, with their solid, gradient, pattern and picture fills,
  dashed, compound and arrow-headed lines, turned and flipped, and their
  text with its fonts, alignment, bullets, columns and direction. A shape
  is picked up where it is drawn, and moved, sized, put in front or behind
  and deleted. One linked to a cell shows the cell and follows it.
- Form controls are drawn and work: check boxes, option buttons, list and
  combo boxes, spin buttons, scroll bars, group boxes, labels and buttons
  (which run no macro). A press changes the control and its linked cell,
  and the control follows the cell. Ctrl+click or a right press selects
  one, to move, size or delete it; its menu has Format Control, for its
  range, linked cell, limits, look, positioning and printing.
- Insert > Checkbox makes the selected cells checkboxes: TRUE and FALSE
  show as a ticked and an empty box, on the sheet and in print. Space
  ticks or unticks the selected ones, a click on a box that one, and
  Delete unticks them, then takes them away.
- Page Break Preview (View > Page Break Preview, and the button in the
  status bar). The sheet is drawn as the pages it prints on: what does
  not print is grey, each page has its number behind its cells, the
  print area has a solid blue line round it, a page break someone put
  in is a solid line and one the paper makes is dashed. Every line is
  dragged: a break to where the page should end, the scale coming down
  when the page would not fit otherwise, and a side of the print area
  to set the print area. The view has a zoom of its own, starting at
  60%, belongs to the window, is taken by every sheet of a group, and
  is saved in the file as Excel saves it; the zoom Excel kept for each
  view is read and kept too.
- Number formats of other languages show what Excel shows. `[DBNum1]`,
  `[DBNum2]` and `[DBNum3]` with a Japanese, Chinese or Korean language
  tag write numbers in East Asian numerals: General spells them out with
  their units (`[DBNum1][$-411]General` shows 2345 as 二千三百四十五),
  other codes write digit for digit, and dates spell the day, month and
  hour. The first byte of a language tag chooses the digits of another
  script (`[$-2000000]0` in Arabic-Indic digits; eighteen scripts as far
  as Mongolian, and Hangul). The second byte chooses a calendar: Japanese
  eras, Taiwan, Korean, Thai Buddhist, Hijri and Um al-Qura, with `e`,
  `g` to `ggg`, `b`, `bb` and the prefixes `B1` and `B2`. Month and day
  names and the morning and afternoon marks are Excel's for each of the
  430 language ids Windows knows, by number (`[$-407]`) or by name
  (`[$-de-DE]`), where 17 languages were known before. Every answer was
  measured from Excel's `TEXT()` and cells: about 64,000 of them are kept
  as cases in `zcel_core/src/format/oracle/` and compared in the tests.
- PivotTable Analyze has Clear (all, or the filters), Select (labels,
  values or the whole table) and Move PivotTable, to other cells or to a
  new sheet, and Change Data Source, which finds the fields again by
  their names and gives the table a cache of its own, leaving others of
  the same data as they were.
- PivotTable Design has PivotTable Styles, a gallery of Excel's 84
  built-in styles and the workbook's own, with New PivotTable Style and a
  style's menu as for tables, and Row Headers, Column Headers, Banded
  Rows and Banded Columns. A new PivotTable takes the workbook's default
  style.
- PivotTables in Excel's classic layout are refreshed and rearranged, and
  the row "Values" over several value fields stays through a refresh.
  PivotTable Options chooses both, the expand buttons, the field captions,
  several filters on one field, and refreshing when the file opens, which
  zcel now does for the tables of a file that ask for it.
- Templates. Save As has Excel Template (`.xltx`) and Excel
  Macro-Enabled Template (`.xltm`), and suggests the folder Excel keeps
  them in. New lists the templates there and takes one from any other
  folder; the workbook it starts has the template's content and a name
  of its own, and asks where to be saved. A template opened from the
  file manager starts a new workbook too.
- Document properties in File > Info: title, tags, categories and
  author, and with Show All Properties comments, status, subject,
  hyperlink base, company and manager, saved as Excel saves them. A save
  records its date and who made it, and brings the file's list of sheets
  and names up to date.
- AutoCorrect: common misspellings, two capitals at the start of a word,
  the first letter of a sentence and the names of days are put right as
  they are typed, and (c) becomes the copyright sign. File > Options >
  Proofing > AutoCorrect Options switches each off and holds the words
  replaced, to which you can add.
- A web address, network path or e-mail address typed into a cell becomes
  a link. Undo takes the link off and leaves the text.
- A value typed at the end of a list takes the list's format, and the
  formulas beside it are carried on in its row. Options > Advanced >
  Extend data range formats and formulas switches this off.
- Mark as Final in File > Info. A final workbook opens to be read, says so
  in a bar above the sheet, and can be changed after Edit Anyway. Files
  Excel marked as final now open this way too.
- Inspect Document in File > Info finds what a reader would not see
  (comments, names of people, hidden rows, columns and sheets, custom XML
  data and more) and removes what can be removed.
- Check Compatibility in File > Info lists what Excel 97 to 2019 would
  lose of the workbook, and goes to the first cell of each.
- Review > Workbook Statistics counts the cells, tables, formulas,
  charts and other things on the sheet and in the workbook, as Excel
  counts them.
- Notes can be shown all the time: Show/Hide Note for one, Show All
  Notes for the workbook. The box of a shown note is moved by dragging
  it and sized by its handles. Convert to Comments turns a sheet's notes
  into comment threads.
- Table styles of your own. The Table Style gallery has New Table
  Style, and a right-click on a style (Shift+F10 from the keyboard)
  gives Apply, Modify, Duplicate, Delete and Set As Default. The dialog
  names the style, gives each element of a table (whole table, stripes
  and their size, header and total rows, first and last columns and
  their corner cells) a font, border and fill through Format Cells,
  shows a preview, and can make the style the default for new tables.
  A deleted style's tables take the default style. Each is one undo
  step, and the styles, PivotTable styles included, and the workbook's
  default table and PivotTable style are saved as Excel saves them.
- FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.SEASONALITY and
  FORECAST.ETS.STAT: exponential smoothing with a trend and a season, with
  Excel's numbers. Where zcel is not sure of the season Excel would find
  by itself they give `#N/A`; giving the season's length gets the forecast.
  It is sure for more than half of the series like real ones tried.
  In a file Excel saved such a cell keeps the forecast Excel worked out,
  shown and saved again, and `A1#` reads the cells of a spilled one. The
  four functions have their names in the other formula languages.
- Data > Forecast Sheet makes a new sheet with a table of a series and its
  forecast, the bounds of a confidence interval and a line or column
  chart, by Excel's formulas. Its dialog asks for the end and start, the
  confidence level, the seasonality, the ranges, how missing and repeated
  dates count, and whether to add the statistics. The window stays
  responsive while the sheet is made, and that can be stopped.
- Flash Fill (Ctrl+E, Data > Flash Fill and Home > Fill) fills a column
  from an example or two typed in it: parts of the cells beside it,
  joined, reordered or in another case. Where the examples could mean
  more than one thing it fills nothing and says so.
- Clicking a PivotTable's value while typing a formula writes
  GETPIVOTDATA, as Excel writes it, which finds the value wherever a
  refresh puts it, rather than a reference; so do the arrow keys. Generate
  GetPivotData, under PivotTable Options in the ribbon, and Options >
  Formulas turn it off.
- PivotTable Field Settings: subtotals by one or several functions
  (Custom), new items let into a field filtered by hand, and a page break
  after each item. All three are read from and written to files, where a
  refresh used to put the plain subtotal back. The ribbon shows the
  PivotTable's and the active field's names, and has Group Field.
- PivotTables sort and filter from the buttons on their headings: up or
  down by labels or by a value field (its totals or one line's values),
  label, date, value and Top 10 filters, and items ticked from a list with
  a search box. A field keeps its sort and filters through a refresh, and
  both are read from and written to files as Excel writes them; a refresh
  used to undo Excel's. Data > Sort in a PivotTable sorts the field at the
  cell.
- PivotTables expand and collapse: + and - buttons beside the labels, a
  double-click on a label, Expand Field and Collapse Field, and
  Expand/Collapse in the cell menu. Double-clicking a value (or Show
  Details) lists the records behind it in a table on a new sheet. +/-
  Buttons and Field Headers show and hide the buttons and the headings.
  Collapsed items, and these two settings, are read from and written to
  files, where a refresh used to expand every item.
- Themes. Page Layout has Themes, Colors and Fonts, each a list of
  Excel's built-in ones by name: the 11 themes installed with Excel, its
  24 colour sets and its 26 font pairs. Choosing one recolours
  everything in the workbook that uses a theme colour (cells, cell and
  table styles, conditional formats, sparklines, sheet tabs) and changes
  the theme's fonts, as one undo step, and is saved in the file's theme
  as Excel saves it. A file's own theme is read, so its colours and
  fonts are what Colors and Fonts change.
- New Formatting Rule, Excel's dialog for conditional formats: a list
  of the six rule types over the description of the one chosen, where
  a colour scale, a data bar with its Negative Value and Axis Settings,
  an icon set, and the rules on a cell's value, text, date, blanks,
  errors, rank, average, duplicates or a formula are made and given a
  format. New Rule and More Rules of the Conditional Formatting menu
  open it, and so do New Rule and Edit Rule of the Rules Manager, whose
  Duplicate Rule now works. Its colour lists end in More Colors.
- Chart Design's Add Chart Element is Excel's menu: axes, axis titles, the
  chart title (above the plot or over it), data labels, a data table,
  error bars, major and minor gridlines, the legend, drop, high-low and
  series lines, trendlines and up/down bars are shown, hidden and drawn
  from it, those of the secondary axes too, and written as Excel writes
  them. Quick Layout arranges a chart in one of the layouts Excel has for
  its kind, and the + button beside the selected chart shows and hides
  its elements. Switch Row/Column turns the selected chart's rows
  into its series and back, and Move Chart puts it on a chart sheet of its
  own or on another worksheet.
- Charts are drawn in the fills of their style or file: gradients,
  patterns, shadows, glows and dark backgrounds, with the colour, size
  and weight of its text. Margins, legends and the steps of the axes are
  Excel's; an area chart runs from edge to edge. The labels of a pie's
  small slices stand clear of one another, with leader lines.
- Edit Chart's ranges are picked on any sheet, by its tab, and as whole
  rows or columns, by their headers.
- Radar, bubble, stock (high-low-close, with opening prices, with
  volume) and contour charts, drawn where a file has them and made from
  Insert > Charts and Insert Chart in the style Excel gives them. Edit
  Chart sets the sizes of a bubble chart's series.
- Waterfall, funnel, histogram, Pareto, box and whisker, treemap and
  sunburst charts: drawn where a file has them, made from Insert > Charts
  and Insert Chart, edited, printed and written as Excel writes them.
  They were a grey frame before.
- The titles of a chart's side axes are turned and stand beside the middle
  of the plot, as in Excel, and so are data labels a style or file turns.
  They were level before. Turned cell text is turned in the print preview.
- Charts: stacked and 100% stacked columns, bars, lines and areas, lines
  with markers, doughnuts, scatter charts with straight and smooth lines,
  and combinations of columns, lines and areas with a secondary axis,
  from the menus of Insert > Charts, Insert Chart and Change Chart Type,
  whose Combo page gives each series a type and an axis. Each has the
  Chart Styles gallery Excel gives it.
- Chart sheets: a sheet that is one chart is shown, as large as the
  window has room for, and its chart edited, restyled, printed and saved
  as an embedded one is. F11 makes one of the selection.
- Several areas selected at once: Ctrl+click and Ctrl+drag on cells and
  on row and column headers add an area, Ctrl+click or Ctrl+drag over
  selected cells takes them out, and Shift+F8 (Add or Remove Selection)
  does the adding from the keyboard. Enter and Tab go through every
  area in turn. Formatting, borders, cell styles, number formats,
  Clear, Delete, Ctrl+Enter, the fills, Fill > Series, Merge, Insert
  and Delete of cells, rows and columns, hiding, row height and column
  width, data validation, conditional formats, the print area, Define
  Name and the status bar's sums take every area; Copy takes areas
  that close up into one block and Paste fills each area selected.
  Cut, Sort, Filter, tables, Subtotal, Remove Duplicates, Text to
  Columns, Group, Auto Outline, Insert Sparklines, data tables, the
  Format Painter and links refuse several areas as Excel does ("This
  action won't work on multiple selections."). Go To Special selects
  every area it finds, and Print Selection prints each area on pages of its own.
- Ctrl+dragging the selection's edge copies the cells, as Alt does.
- Several areas selected, continued. Undo and Redo select every area
  a step was made from again. AutoSum gives each area its totals at
  once. Insert Chart charts areas that close up into one block
  (`A1:A5,C1:C5` draws column C over the labels in A). A copy of
  several areas is repeated over a larger selection as a copy of one
  block is. F8 turns Extend Selection on and off: the arrows and a
  click then extend the selection as with Shift held. The areas
  selected on each sheet are written to the file and read from it, as
  Excel writes them.
- Home's Top Align, Middle Align and Bottom Align, Decrease Indent and
  Increase Indent, Comma Style and Accounting Number Format, Underline >
  Double Underline, Clear > Clear Comments and Notes and Format > Lock
  Cell run; they were shown disabled.
- More of the ribbon runs that was shown disabled. Home: Orientation's
  five angles, the Borders button itself (Bottom Border until another
  border is chosen), and Format > AutoFit Row Height, AutoFit Column
  Width (fitted to the cells selected, as Excel fits them), Default
  Width and Move or Copy Sheet, with Excel's dialog. Page Layout: the
  Margins presets, Portrait and Landscape, the paper sizes, Scale to
  Fit's Width, Height and Scale, and Print under Gridlines and
  Headings. Formulas: Calculation Options' Automatic, Automatic Except
  for Data Tables and Manual. Review: Previous and Next Comment, and
  Notes > Previous Note and Next Note.
- Sheets can be grouped: Ctrl+click and Shift+click on the tabs,
  Ctrl+Shift+Page Down and Ctrl+Shift+Page Up, and Select All Sheets and
  Ungroup Sheets in a tab's menu. The title bar says "Group", and what
  is typed, cleared, pasted, filled, formatted, sized, hidden, inserted
  or deleted on the sheet shown is done to the same cells of every
  sheet of the group, as one step to undo. Home > Fill > Across
  Worksheets copies the selection to the other sheets of the group: all
  of it, its contents or its formats. The commands Excel greys in a
  group (sorting, filtering, tables, PivotTables, charts, conditional
  formatting, data validation, comments and the rest) are greyed and
  refused, and Hide, Delete and Tab Color act on every sheet of the
  group.
- Comma Style and Accounting Number Format give the cells the book's
  `Comma` and `Currency` cell styles, as Excel does, so a change to
  either style reaches them.
- Home > Fill > Justify: the text down the first column of the
  selection is joined and broken again into lines as wide as the
  selection, one line to a cell, as Excel's does. It asks before lines
  go below the selection, and refuses numbers and formulas.
- Formulas > Create from Selection (Ctrl+Shift+F3): names from the
  labels in the top row, left column, bottom row or right column of
  the selection, the names Excel makes of the same labels. Define Name
  opens New Name with the label beside the cell proposed, and Use in
  Formula puts a name into the formula being typed.
- Data > Sort sorts on Font Color and Conditional Formatting Icon as
  well as Cell Color, in the order of a custom list (each list, forwards
  and backwards, is in the Order box), and with Options > Sort left to
  right the columns by the values of a row.
- View > Headings and View > Formula Bar hide and show the row and column
  headings of a sheet and the formula bar, and Options > Advanced has
  both, with "Show a zero in cells that have zero value". A file's
  settings for headings and zeros are honoured. Each sheet has a zoom of
  its own, taken from the file and saved with it.
- View > Zoom, or the percentage in the status bar, opens Excel's Zoom
  dialog, and View > Zoom to Selection zooms so that the selected cells
  fill the window. The least zoom is 10%, from 25%.
- View > Focus Cell shades the active cell's row and column, in a colour
  of your choice, and while Find goes from match to match.
- View > Custom Views keeps how the workbook is looked at under a name,
  with the print settings and the hidden rows, columns and filters if
  wanted, and goes back to it. Views are read from and written to
  Excel's files. As in Excel, a workbook with a table has none.
- View > Navigation opens a pane listing the sheets with their tables,
  PivotTables, names, charts, pictures, shapes and blocks of cells, with
  a box to search them. A click or Enter goes to one.
- On Windows, View > Arrange All tiles, stacks or cascades the open
  windows, Hide and Unhide take one off the screen and bring it back, and
  View Side by Side puts two one above the other, scrolling together,
  as far apart as they were, while Synchronous Scrolling is on; Reset Window Position gives them the
  same room again. Switch Windows lists the open windows.
- Text to Columns: the Advanced settings (decimal and thousands
  separators, trailing minus), and the destination picked on the grid.
- Data > Advanced: a list filtered by a range of criteria (computed ones
  too), in place or copied to another place, unique records only if
  asked.
- Data > Clear and Reapply (Ctrl+Alt+L), for filters by the heading
  buttons, tables' filters and, for Clear, advanced filters.
- Data > What-If Analysis > Scenario Manager: named sets of values for
  up to 32 cells, added, edited, deleted, shown, merged from another
  sheet and compared with their results on a Scenario Summary sheet.
  Scenarios of Excel's files are listed and saved back, and Protect
  Sheet's Edit scenarios can be ticked.
- Data > Consolidate: ranges of any sheets worked into one with Sum or
  ten other functions, by position or by labels, with links to the
  source data if asked.
- Opening a CSV or text file: a type for each column (General, Text, a
  date order, or not imported), set over the preview.
- Trace arrows are followed: a double-click on an arrow selects the
  cells at its other end, and on a dashed arrow to another sheet opens
  Go To with the cells there to choose from.

- Error checking puts right the three rules it only named before: a
  formula that omits cells is updated to include them, an odd cell of
  a table's calculated column gets the column's formula back, and a
  misleading number format becomes that of the cell the formula reads.
  Each is in the menu beside the cell and in the Error Checking dialog,
  and is one step to undo.
- Ignoring a misleading number format is saved in the file as Excel
  saves it, and read from Excel's files.

- Formulas > Watch Window: a pane listing the watched cells of the
  workbook with their sheet, name, value and formula as they change,
  with Add Watch, Delete Watch and a double-click to go to a cell. The
  watches are kept with the file as Excel keeps them (`cellWatches`).
- Show Formulas draws every column twice as wide, as Excel does, and
  gives the widths back when it is switched off.

- Review > Check Accessibility: a pane of what makes the workbook hard
  to read for some people, by Excel's rules: text that is hard to tell
  from its background, negative numbers told by red alone, pictures and
  charts without alternative text, tables without a header, merged cells
  and default sheet names. Each is shown on its sheet with what puts it
  right.
- Alternative text can be read and changed for every picture, chart and
  shape, or the object marked as decorative: in a pane, from the object's
  menu and the Alt Text button of its Format tab.
- Review > Check Performance finds formatting on empty cells away from
  the data, sheet by sheet, and clears it from a sheet or from all. One
  undo brings it back.
- The Office Clipboard, from the corner button of Home > Clipboard: a
  pane of the last 24 things copied in zcel, to paste any of them again,
  or all, one under the other. They are kept in memory only.

### Changed

- The fill handle counts as Excel does in more cells: numbers at the start of
  texts (`5 boxes`), `1st` in English, `Q4` on to `Q1` and `1Q26`, a number
  beside a text, a date or an empty cell, times of day past midnight, `May`
  alone as the long name. Numbers, dates and words not evenly apart are no
  longer taken for a series they are not, and a series goes on over the empty
  cells in it.
- Escape while cells or the fill handle are dragged leaves everything as it
  was; it was dropped all the same when the button was let go.
- Rows and columns inserted take the look of the line before them without
  its borders, as in Excel; they were plain.
- Copy and Find no longer hold up the window on big sheets. A copy of a
  million cells takes 40 ms where it took 2.5 s: the text for other programs
  is made beside the window and is on the clipboard 0.2 s later, and pasting
  in zcel does not wait for it. Find Next stops at the first match, and
  "3 of 12" is counted beside the window once typing rests. Find All draws
  only the rows of its list in view.
- On Windows and Linux some keys do what they do in Excel instead of what
  they did: Ctrl+G opens Go To (Find Next is Shift+F4), Ctrl+Shift+G opens
  Workbook Statistics (Find Previous is Ctrl+Shift+F4), Ctrl+Shift+-
  removes borders (Zoom Out is Ctrl+Alt+-), and Ctrl+Q no longer quits: it
  is Excel's Quick Analysis. Ctrl+- and Ctrl+Shift+= with cells selected ask where the
  cells beside them go, where they took or added whole rows at once.
  Ctrl+A selects the block of data first and the whole sheet when pressed
  again. Ctrl+Shift+#, @ and $ give Excel's formats (`d-mmm-yy`,
  `h:mm AM/PM`, and currency with negative amounts red in parentheses).
  The keys on macOS are as they were.
- Undo and Redo work inside an entry, in the cell and in the formula bar,
  and in the text fields of the window: they take back a run of typing, a
  deletion, a paste, a correction or a reference pointed at. Ctrl+Z no
  longer throws the whole entry away; Escape does that.
- On a scaled screen columns are as wide as Excel's: at 175% a column
  nobody has resized is 7% wider than before, and amounts that fit in
  Excel no longer show as hashes. The widths in your files are not
  changed.
- A press on a locked object of a protected sheet does nothing and says
  nothing; the message comes only when a change is tried, as in Excel.
- Pictures inserted together, or dropped together on the window, are one
  step to undo. Text typed in a shape, left and gone on with later is two.
- PivotChart Analyze, Shape Format, Slicer and Timeline fold as Excel's
  tabs do when the window narrows, measured from Excel.
- A new chart has a title, as Excel gives it: the name of its only
  series, or Chart Title.
- Charts of very many points with markers, and pies, doughnuts,
  waterfalls, funnels and sunbursts of very many values, draw much
  faster.
- The ribbon folds by measurements of Excel taken again on
  2026-12-24, wider and narrower than before. In a wide window Home's
  Cell Styles gallery shows five and four columns and Data > Outline
  shows Show Detail and Hide Detail with their names. Formulas >
  Function Library keeps AutoSum large when its lists become small, as
  Excel does. The groups Excel never folds (Home's Styles, Page
  Layout's Page Setup, Formulas' Calculation and others) stay open in a
  narrow window, and the band scrolls under an arrow drawn as Excel's:
  a box with a line round it, as high as the band.
- PivotTable Analyze > Data shows Auto Refresh, which Excel added in
  December 2026, disabled: zcel refreshes a PivotTable when asked or
  when the workbook opens.
- A number typed into a cell formatted as a percentage gets its `%` as
  it is typed, as in Excel: `9` is 9%. It used to be 900%.
- In a workbook marked as final, Calculate Now, Calculate Sheet and Save
  are disabled, and the title bar says Read-Only.
- Rows nobody sized are as tall as Excel makes them in the workbook's
  font, for every font whose file is installed: Arial, Trebuchet MS,
  Verdana, Gill Sans MT, Franklin Gothic Book, Century Gothic, Segoe UI
  and others were a pixel to four short at some sizes. Rows a file
  gives a height keep it.
- A few month names follow Excel where zcel's own tables differed:
  `[$-407]mmm` of a day in March is `Mrz`, and `[$-419]mmmm` is `Март`.
  `e-m-d` is a year, a month and a day, not an exponent.
- An item new in the source is hidden in a PivotTable field whose items
  are ticked by hand, as in Excel, unless Field Settings lets it in; it
  used to be shown.
- A field put in a PivotTable made in zcel lists its items A to Z
  (numbers up, blanks last), as Excel does, rather than in the order of
  the data.
- Conditional formats: the menu's "New Rule with Formula" is New Rule,
  which opens the New Formatting Rule dialog, and a scale, a bar or an
  icon set is edited in that dialog (Edit Rule of the Rules Manager)
  and no longer in the bar under the ribbon, which now only makes the
  quick highlight rules.
- Two windows on one workbook each have their own gridlines, headings,
  zeros, Show Formulas and frozen panes. New Window opens at A1 and 100%,
  a step below the window it came from, and the titles are numbered
  `Budget.xlsx  -  2`, as in Excel. A save keeps the view of the first
  window.
- A cut pasted (or cells dragged) over other cells leaves the formulas
  and names that read the cells pasted over as Excel leaves them: `#REF!`
  where the whole reference was pasted over, a shorter range where its end
  was, and a range following the end rows or columns cut from it. Defined
  names now follow the cells cut, as formulas did.
- Insert Cells gives the new cells the format of the cell above them
  (Shift Cells Down) or to their left (Shift Cells Right), without its
  borders, as Excel does; they were left unformatted.
- Dragging cells onto cells that hold something asks "There's already
  data here. Do you want to replace it?" first, as Excel does.
- A copy pasted onto a selection one row high or one column wide is
  repeated along it when the other way fits (two rows copied and pasted
  onto `E1:G1` fill `E1:G2`), as in Excel; it was pasted once.
- The Underline button over a double underline gives a single one, as
  in Excel; it took the underline off.
- Increase Indent and Decrease Indent step each selected cell from its
  own indent, and do nothing when one of them is at the end already, as
  in Excel; every cell took the active cell's indent and a step.
- Top Align and Middle Align pressed again put the cell back at the
  bottom, as in Excel; they stayed.
- The line round each of several areas selected is grey, as in Excel;
  only the active cell's is green.
- A defined name may read as a row or column past the sheet's last
  (`R1048577`, `C0`), and may not start with a row or column the sheet
  has in R1C1's way (`R2X`, `C3PO`), as Excel has it.
- Text to Columns reads a day and month without a year (`1/2`) in the
  order chosen for the column, and leaves a date with a time to General,
  as Excel does.
- Opening a CSV file month first leaves dates written with points
  (`1.2.2024`) as text, as Excel does.

### Security

- A workbook of a few kilobytes could make zcel hang, use all the memory
  there is or end, by what its formulas say: defined names or LAMBDAs that
  each use the one before twice, arrays made inside arrays, text doubled
  over and over, columns of running totals tens of thousands long, spills
  over most of a sheet, iterative calculation asked to go round billions of
  times, data tables of slow formulas, and functions given enormous counts.
  A formula now has a limit to the time and memory it takes, as a whole
  calculation has. One that goes past it keeps the value it had, or the one
  the file has for it, and the status bar says how many formulas are not
  finished; F9 calculates them with far more time.
- A link to a workbook whose path names no drive (`/Reports/Sales.xlsx`)
  is taken to be on the drive zcel was started from, and asked about
  before it is read when that drive is another computer's.
- A crafted `.xlsb` file could end zcel when it was opened, with unsaved
  work, by nesting the records of a PivotTable without end, and hang it or
  use memory without bound by naming one list of records, one sheet or one
  formula's names over and over.
- Small crafted `.xls` and `.xlsb` files could make zcel hang or use
  memory without bound: with formulas nested thousands deep, arrays of
  billions of empty rows, thousands of sheets, notes or links to other
  workbooks that share one content, and fonts or number formats repeated
  for each use. Work and memory now go by the size of the file.
- An `.ods` file of a kilobyte that repeats one cell over millions of
  others took minutes to open, or was refused as of an unknown format. It
  is now read up to a limit, which the message on opening says.
- In every Excel format, an array formula over a whole sheet, or thousands
  of sheets that share one content, could use all the memory there is;
  the first is now kept as the file has it, the second refused. Workbooks
  of hundreds of sheets also open faster.
- A damaged `.xls` file from before Excel 97 could end zcel.
- A data table of a file whose results are out of all proportion to its
  sheet, or that has no place for its formulas, made zcel hang or crash
  when the file was opened. Its results are plain values now, and the
  message on opening says so. Files with thousands of sheets of one name
  open without a long wait.
- Setting a password replaces an autosaved copy from before it at once,
  which stayed readable until the next autosave. After a password is
  removed the copies stay encrypted until the file is saved without it.
- A crash log no longer quotes the text a crash was about.
- On Windows, printing a workbook could run a command written into the
  name of one of its sheets.
- The PDF that printing goes through is deleted later; it stayed in the
  temporary folder, readable, for encrypted workbooks too.
- Passwords are checked in constant time, and the ciphers' keys are wiped
  from memory after use.
- Updating a workbook's links, or opening a source, no longer connects to
  another computer without asking. The path is the workbook's author's to
  choose, and Windows signs you in to the computer it names. zcel now asks
  first, gives that computer's name, and leaves the path alone until you
  answer; so does the second place a link may give, which was tried
  without being shown. A link to a device or a pipe is refused, and a
  relative path cannot climb from one server to another. A drive letter
  that stands for another computer's folder is asked about in the same
  way, unless the workbook was opened from that drive, and a picture linked
  to a file on one is not read.
- Agreeing to update one workbook's links could update those of another
  opened in the same window before the answer.
- A linked source is read up to 1 GB, one source at a time, and reading can
  be stopped, from the pane or the bar over the sheet. Small files with
  many links, or formulas over whole sheets of a source, no longer hang
  zcel.
- A small EMF or WMF picture could make zcel use gigabytes of memory, or
  draw for minutes, with bitmaps, clips, paths and gradients made or drawn
  over and over. Their memory is now limited together, and all that
  drawing costs is counted. A picture that asks for too much shows what
  was drawn by then.
- A picture a workbook links to is not read where a symbolic link or a
  junction on the disk leads to another computer, nor from a device, nor
  when the workbook is only read as the source of a link; and all of a
  workbook's linked pictures together may hold 512 MB.
- An EMF or WMF picture, or a shape, with lines that go millions of pixels
  off the page could end zcel when it was shown. Such lines are cut to the
  page first.
- An SVG picture could end zcel when it was shown, with unsaved work: with
  shapes far off its page, or parts that repeat or name one another without
  end. One could also hang the window or use all the memory there is. SVG
  pictures are now drawn away from the window's own work, and one that asks
  for too much shows "The picture can't be displayed".
- An SVG picture could name a file on this computer or another, which zcel
  read when the picture was shown; Windows signs you in to the computer such
  a path names. Only what is inside the SVG file is drawn now.
- On Linux, zbus is updated to 5.19.1 (RUSTSEC-2026-0724): a message with a
  header field it did not know could cut zcel off from D-Bus.

### Fixed

- Renaming a name in the Name Manager renames it in everything that uses
  it, as in Excel, where the formulas were left with `#NAME?`: cells, arrays,
  data tables and table columns, other names and print areas, conditional
  formats, data validation, charts, sparklines, linked shapes and form
  controls, and the other workbooks open. A sheet's name and the
  workbook's of the same spelling are told apart; variables of `LET` and
  `LAMBDA` and text in quotes stay. One Undo takes all of it back.
- A workbook with `LET` or `LAMBDA` in a conditional format or a validation
  rule, or with an array constant before a later variable of `LET`
  (`=LET(x,{1,2},y,3,SUM(x)+y)`), was saved so that Excel refused to open
  it. `=LET(Tax,Tax+1,Tax)` gave `#NAME?` in Excel after saving.
- In Excel's files a defined name beside a variable of `LET` or `LAMBDA`
  spelt alike was taken for the variable, which gave another number. It is
  shown as `Sheet1!Tax` now. A `LAMBDA` a name holds can be called with a
  sheet before it, `=Sheet1!AddOne(3)`.
- A print area that is a name of up to three letters (`=Tax`) is read from a
  file as that name, not as the column of those letters.
- Renaming a table, or typing a new heading, is followed by formulas zcel
  keeps without calculating them and by charts, and a PivotTable made of a
  renamed table can be refreshed.
- A filter in an `.ods` file that asks for one of several values in one
  column and for something else in another keeps both when the file is
  opened and saved.
- A formula that gives a function by its name, such as
  `=GROUPBY(A1:A9,B1:B9,SUM)` or `=MAP(A1:A3,SQRT)`, works in Excel after
  saving as `.ods`. It was `#NAME?` or `#VALUE!`.
- A formula that says `=R2C2`, `=R*2` or `=C` in a workbook in A1 means
  the cells it names in the R1C1 style, as in Excel, in cells, in names
  and in Go To. It was `#NAME?`, and Excel refused to open the whole
  workbook zcel saved with it.
- In a workbook with dates from 1904, a cell holding January 1, 1904 is
  edited as `1/1/1904`. It was `1/0/1900`, which Enter made a text.
- In a filtered list, Delete, Clear, Ctrl+Enter, Ctrl+D, formats and
  deleting rows leave the rows alone that the filter hides, as in Excel.
  They took them along: deleting the rows of one customer from a list
  filtered by that customer deleted the others between them too, without
  a word. Cells in a filtered list no longer move past hidden rows; zcel
  says so, as Excel does. Thousands of rows apart from one another are
  deleted in a moment.
- Saving a large workbook takes about a tenth less time again: each
  sheet was written a second time to put in heights of rows, also when
  every row had the usual one.
- Texts sort as in Excel, as words do in a dictionary: `Äpfel` beside
  `Apfel` and before `Zaun`, where letters with accents came after `z`,
  and `co-op` beside `coop`. `<` and `>` in formulas, `COUNTIF` and the
  like, `MATCH`, `VLOOKUP` and `XLOOKUP` in sorted lists, `SORT`, filters
  and PivotTables go by the same order, and give Excel's results where
  they did not.
- Excel opens workbooks with a column filtered by years, months or days
  that zcel saved as `.xls` or `.xlsb`. It refused the whole file. Such
  filters are also read whole from the files Excel writes: their dates
  and the empty cells and texts beside them were left out of `.xlsb`
  ones, and their hours and minutes changed places in `.xls` ones.
- `=SUM(AddOne(A1:A5))`, with a `LAMBDA` that has a name or a macro's
  function, gives the same number in Excel after it was saved as `.xlsb`
  or `.xls`; Excel read it as `=SUM(@AddOne(A1:A5))`.
- A table with alternative text was not read, and lost on saving.
- A total that names its cells by their place (`SUBTOTAL(109,B2:B4)`), as
  those of an `.xls` do, is the Sum of its column where the file says so. One
  that was typed stays the formula it is, as in Excel.
- Such a total takes in a row added at the end of its table, as in Excel.
- Form controls of an `.xlsb` file, and those Excel 2007 wrote, are named
  before a save as `.xls` leaves them out.
- A link to a workbook that was never saved is still only a name after a
  save, where it had become a path into the folder of the file.
- In a workbook saved as `.xlsb`, a control that runs a macro of another
  workbook runs that one and not one of its own.
- Excel refused the `.xlsx` of an `.xlsb` workbook with a link to another
  workbook of which it kept no values.
- An `.xls` file whose record of table styles is damaged is read.
- Excel refused the `.xlsx` of an `.xls` workbook with a link to another
  workbook of which it kept no values.
- The fill handle goes on as Excel's does from a number beside texts (it
  counts), from a lone time (by the hour), from dates at month ends (at
  month ends), and from a lone number with Ctrl held (it counts).
- A conditional formatting rule that compares with a division such as
  `=3/4/2024` was shown without its `=` in Edit Rule, and OK made it a
  date.
- Relative references of a name are shown and typed in the Name Manager
  as from the active cell, as Excel has them: with C5 active, `=B5` is the
  cell to the left wherever the name is used. They were counted from A1. A
  reference typed without a sheet gets the sheet shown.
- A name keeps its comment when it is renamed or given another scope, and
  gets it back when its deletion is undone.
- The Name Manager and the Rules Manager scroll to the name or rule
  selected, and thousands of names no longer make the Name Manager slow.
- The messages of Data Validation take no more characters than Excel's:
  32 for a title, 255 for an input message and 225 for an error message.
- "Apply these changes to all other cells with the same settings" no
  longer takes minutes for a rule over thousands of separate ranges.
- The font and size lists of Format Cells open at the font and the size of
  the cell.
- A pivot table's conditional format stays the table's when it is edited in
  the Rules Manager.
- New Name no longer goes over a name that is there already without a
  word; it says so and leaves the name as it was, as Excel does.
- Format Cells opens the Custom list on the cell's own code, and the
  opening text of Insert Function is no longer cut off.
- F4 turns a reference of whole rows or columns, such as `$2:$2`, through
  its forms.
- Pictures in `.xls` and `.ods` files keep their images when the workbook
  is saved more than once: after a drawing was deleted, others showed its
  neighbours' pictures from the second save on, and shapes with a picture
  in them were lost.
- A copy of a sheet keeps its shapes when the original is deleted and the
  workbook saved twice, and a sheet deleted and brought back by Undo after
  a save has all it had. Only pictures and charts were left. A deleted
  chart brought back so has its looks again.
- In `.ods` files a sheet that was moved keeps its own shapes and notes at
  the next save, where it was given those of the sheet in its old place.
- Shapes with a link to a place in the workbook stay in `.xlsb` files,
  which lost the link, and at the next save the shape.
- A protected chart sheet stays protected when it is read from or saved as
  `.xls`.
- Saving as `.xls` says that a PivotChart becomes a plain chart with one
  level of names, and opening one says so too.
- Charts in `.xls` files zcel writes look in Excel as they should where
  they did not: axes of dates have their format and labels that do not
  lie on each other, labels with words of their
  own their size, back walls of 3-D charts their color, a second value axis
  its place, and a series without a name no longer gives its chart the
  title "Chart Title".
- An axis of dates whose units Excel chose by itself keeps them when its
  `.xls` file is opened and saved; months had become years.
- Workbooks made to be a trap, with thousands of frames that show one large
  chart or thousands of points that share a long look, no longer fill the
  memory when they are opened from or saved as `.xls`.
- A workbook with a copied sheet is saved when a shape of it has a link to
  a place in the workbook, which failed, and the copy keeps its shapes when
  every sheet that was in the file is deleted, where only its pictures and
  charts were left.
- Opening an `.xls` file now says that scenarios, consolidation settings,
  pictures in headers and behind sheets, embedded objects, drop-down
  lists, dialog sheets, macros of Excel 4, links to other programs,
  custom document properties, custom XML data, XML maps, toolbars, digital
  signatures and the history of changes are not read. They were left out
  without a word. The settings of a printer are read and kept.
- MMULT gives the error of a cell that is a whole argument, as in
  `=MMULT(A1:B2,H1:H1)` with `#N/A` in H1, before the `#VALUE!` for text in
  the other matrix, as Excel does.
- In the Format pane an axis could be made logarithmic with an end at zero
  or below, and Excel then refused the workbook. Such an end is automatic
  now, and is not taken.
- A workbook with precision as displayed gave other totals than Excel once
  it was calculated again. Its numbers that have more digits than they show
  keep them when they are moved, copied, filled or put back by Undo; only
  typing and another number format round, as in Excel.
- A save is on the disk before it takes the place of the file, so that a
  computer losing its power leaves the old file or the new one. A save that
  fails half way leaves the old one under its name, or says where it is, and
  a program that looks at the file for a moment (a virus scanner) no longer
  makes a save fail or lose the file's access rights.
- Save As with a name typed without its extension asks before it replaces
  the `.xlsx` of that name.
- A number, a date or a formula in a table's heading becomes the text it
  shows, as in Excel. It gave the column its name but stayed a number, so
  that the heading and the name could part when its format changed. Beside a
  table Undo first takes the new column back, which leaves the number typed,
  and then the entry.
- Save As to a second name of the workbook's own file (a hard link) writes
  that one.
- In a workbook that counts dates from 1904, a date in text used in a
  calculation, a criterion, a rule for entries or a conditional format was
  four years off, and a typed date copied after the system was changed
  became another day. EDATE and EOMONTH before 1904, negative dates and
  numbers below zero given to date functions are as in Excel.
- In R1C1, a formula with LAMBDA or LET names `r` and `c` became another
  formula when it was opened in the formula bar and entered again, and
  `+RC[-1]` typed without `=` was text or read another cell.
- A file that was only given another time, as programs that copy files to a
  server do, is not taken for one that was changed.
- The name in another person's owner file is shown without characters that
  hide or turn round the text beside it.
- Show Formulas shows formulas in the formula language, as the formula bar
  does.
- Saving no longer drops, without a word: a filter by groups of dates
  (2024, or March of it), which came back as a filter that hides nothing;
  the sort a filter remembers, and any sort by colour, icon or custom
  list; a filter heading's hidden button; cells that hold an empty text;
  and the mark that a text was typed after an apostrophe, without which
  `007` became a number when the cell was next edited in Excel.
- The apostrophe before a text belongs to the cell, as in Excel: a text
  has one when it was typed with one or its file says so, and takes it
  along when it is copied, filled, sorted or moved. `007` that a file or a
  CSV holds as text without one shows without one, and is saved so.
- Excel refused to open a file saved with a filter by stars, triangles or
  boxes, the icons of Excel 2010. Such a filter in Excel's own file was
  read as another one, which hid other rows. Both are right now, in
  .xlsx and .xlsb files, as is a sort by no icon.
- A filter on a sheet without any filled cell is no longer lost when the
  file is opened, and a filter zcel cannot read is named also in a column
  without a filter button.
- Custom views keep whether outline symbols show, and the printer's own
  settings.
- Formulas in older files show `@` only where Excel shows it: no longer in
  every INDEX with MATCH and every ROW() and COLUMN(). They are saved as
  the file had them; one `@` inside what another stands before was written
  so that Excel could not read it, and an array formula entered with
  Ctrl+Shift+Enter that calls a new function such as SEQUENCE became one
  that spills.
- A formula a file shows as a plain number stays one: DATE and TODAY in a
  cell of the General format were shown, and saved, as a date.
- A LAMBDA whose parameter has a function's name, such as `n`, is saved so
  that Excel reads it.
- The height of rows nobody set and the width of columns that only have a
  format are saved as the file had them, no longer rounded or replaced. The
  column with the + of a collapsed group no longer disappears in Excel.
- An array formula that reads a table stays entered over its cells on a
  copied sheet, when the table or a column of it is renamed, and when the
  table is converted to a range; and so does one that reads cells which
  are cut and pasted elsewhere or moved by inserted ones.
- Rows with wrapped text or larger letters keep the height the file gives
  them until something in the row changes. Looking at a sheet, or zooming
  it, gave them zcel's own, which was then saved.
- Merging cells and filling across sheets keep what is formatted within a
  text, and all digits of a number.
- Document properties cut off in the middle of a text are left as they are,
  as other damaged ones, instead of being made anew from the rest.
- Row heights fitted to their contents were saved as if set by hand, so
  Excel no longer fitted them, and heights and column widths were rounded
  to whole pixels. Both are saved as they are.
- A PivotTable made of several ranges of its own workbook follows the
  workbook's name on Save As.
- A PivotTable's conditional format for an item that is filtered out stays
  when rows or columns are inserted.
- A screen reader follows the keyboard through the AutoFilter list.
- An entry begun with `+` or `-`, or with `@` and a function, is a
  formula, as in Excel: `+A1*2` is `=+A1*2` and `@SUM(A1)` is `=SUM(A1)`.
  The arrow keys point at cells after such a sign.
- `=+A1` shows the text of A1, or TRUE, where it was `#VALUE!` and 1.
- `=` alone is text, as in Excel.
- An entry made in several sheets at once is read in each by the format of
  its cell: `007` stays text where that is Text, and is 7 elsewhere.
- AutoCorrect puts no `€` or `©` into formulas such as `=2*(e)`.
- `5%` typed into a cell that shows percentages is 5%, no longer the text
  `5%%`, and AutoComplete goes on suggesting after the first letter, also
  for text composed with an input method.
- Cells formatted as Text keep what is typed into them: `007`, `1-2`,
  `TRUE`, `=1+1` and long card numbers used to become numbers, dates and
  formulas and lose digits. The same holds for text pasted from another
  program, for one entry put in a whole selection with Ctrl+Enter, for
  Flash Fill and for the items of a drop-down list. A cell
  made Text afterwards becomes text when it is entered again.
- Replace gives a cell the format of a date or an amount it makes, as
  typing one does.
- A width given to all columns of a sheet, or to 256 or more next to each
  other, is still there when the file is opened again; zcel saved it and
  then read past it, and the next save took it out of the file.
- Columns whose width is in the file without the mark that someone set it
  (other programs write them so, and Excel for some of its own) have that
  width, as in Excel, and keep it when the workbook is saved.
- Columns with a style, a group or a collapsed group on a sheet with a
  Standard Width of its own keep that width in Excel; zcel wrote them at
  the usual one, or so that Excel hid the column beside a collapsed group.
- Drawings on a sheet whose Standard Width is not the usual stand where
  Excel has them, and stay there in Excel when they are moved in zcel.
- Sheets with a Standard Width of their own print, and go into a PDF file,
  with columns of that width.
- A column whose edge is dragged and put back keeps the width it had.
- Ctrl+1 with a chart, picture or shape selected opens its Format pane, and
  with a form control Format Control; it opened Format Cells, whose OK
  changed the cells behind the object.
- The fill handle is no longer drawn over a chart or shape that covers it.
- Text in the last frozen column runs on over empty cells beside it while
  the sheet is not scrolled.
- Column widths of Excel files saved on a scaled screen are written back as
  they were read; zcel rounded them to the pixels of a screen at 100%, and
  dropped the ones as wide as a default column there.
- The galleries of the Table Design, Sparkline and Equation tabs no longer
  draw their last pictures below the gallery at some scales.
- The boxes of Page Layout > Scale to Fit end at one edge, a title too
  long for a list in a dialog ends in an ellipsis, and the instructions
  in Signature Setup can be read in full.
- A fill, an outline, a shadow or a glow set on a series of a chart reaches
  its points that have a look of their own, as in Excel: an outline set on
  a pie of Excel's goes round every slice, where it changed nothing. What
  the data labels of a series are given reaches one with a look of its own.
- Taking the fill off a bar with an outline of its own keeps the outline
  and the rest of the chart's looks in the file, and Automatic takes the
  place of a gradient, of no fill and of a transparent one there too.
- Labels that say the text of cells typed without their sheet follow the
  cells in Excel as well. They are saved for the points the series has
  now, also when its range was changed in the same go.
- So do the title and the series of a chart whose cells are typed without
  their sheet in Select Data (`B2:B9`), or as a name: Excel showed the
  chart and no longer changed it with the cells.
- A data label with a look of its own keeps it when the labels are made
  callouts, as in Excel. It was drawn so, and had a box and grey words when
  the workbook was opened again.
- Charts with a look for each of thousands of points or labels are saved
  many times faster after a change to them, and those with a label read
  from a cell for each of very many points in two thirds of the time.
- Excel opens a workbook whose chart labels read cells that zcel had no
  text of yet; it refused the whole file.
- Parts of a chart changed twice keep what the first change set. A data
  label in a look of its own now says what the rest of its series is told
  to say, a number format picked for data labels is saved, and a trendline
  whose label gets another number format keeps the label's look and place.
  A trendline whose equation is turned off no longer leaves a label behind
  in the file, where Excel does not expect one.
- Gridlines, drop lines and the other lines of a chart given no line stay
  without one when the workbook is opened again.
- A chart title whose text says nothing of its look takes a format set on
  it whatever its paragraph says.
- A chart whose file holds a line, a place or an angle far beyond what
  Excel sets opens at once, and no longer stops zcel.
- Sorting, clearing or writing again a long list with thousands of lookups
  over it no longer takes tens of gigabytes of memory: 200,000 rows by 10
  beside 20,000 VLOOKUPs take some seconds and under 1 GB.
- A LAMBDA may call itself 5,000 deep, about as deep as in Excel, not 200.
- Defined names that use one another more than 32 deep give their value,
  up to 2,048 of them, and names that each use the one before twice no
  longer take twice as long with each.
- Text too long for a cell is what Excel makes it: `&` ends at 32,767
  characters, SUBSTITUTE and REPLACE give `#VALUE!`, CONCAT, TEXTJOIN and
  ARRAYTOTEXT `#CALC!`.
- BINOM.INV, BINOM.DIST.RANGE, NEGBINOM.DIST and HYPGEOM.DIST answer at
  once for millions of trials, FREQUENCY and MODE for a million values, and
  counts of 2,147,483,648 or more are `#NUM!` as in Excel.
- Long columns of formulas that read cells by INDIRECT or OFFSET, and long
  columns of running totals, calculate many times faster and in far less
  memory.
- Excel showed the form controls and embedded objects of a copied sheet
  twice when the sheet had notes and had been saved before.
- Copy, Cut and Duplicate with only form controls, embedded objects or
  signature lines selected took the cells under them, and a paste then
  moved those. They say now that these are not copied, and which were left
  out when other objects are selected too.
- Delete and Backspace with a part of a chart selected (its legend, title,
  an axis, a series) deleted the whole chart. They take that part alone, as
  Clear Contents did and as Excel does; with the plot area selected they do
  nothing. A point selected takes its series with it, and an entry of the
  legend can be deleted by itself. Entries deleted in Excel are no longer
  drawn, and stay deleted when the file is saved.
- Undo and redo of a command on a shape of a diagram select the shape
  that was selected then, so Delete after an undo no longer takes the
  whole diagram, nor does it when the shape has gone meanwhile.
- A diagram over columns that were hidden and shown again came back
  squeezed. It is laid out in the size it comes to, also after a column is
  widened for a number typed in it, and once for many columns at a time,
  which took seconds with many diagrams.
- Add Shape works on a line that is written in another's shape and puts the
  new one beside that shape, and Add Bullet adds after all lines there, as
  in Excel. Reset Graphic takes a picture out of a shape it was put in by
  hand, and leaves those in a layout's places for pictures.
- The text of a SmartArt pyramid is in the colour Excel shows it in; it was
  white, and unreadable where it is wider than the top. The samples of the
  SmartArt styles look like the styles, and the frame of a selected shape
  stands clear of it.
- Saving a digitally signed workbook left its signatures in the file,
  which the save had broken: Excel said they were not valid. They are
  taken out, wherever in the file they are.
- The SmartArt on a copied sheet is saved with its drawing, one deleted
  and brought back after a save is saved whole, and the text of a deleted
  one is no longer left in the file. Text in a turned shape of a diagram
  is where Excel has it.
- On a protected sheet a locked form control can no longer be hidden,
  shown or renamed in the Selection Pane, and Move Chart no longer puts a
  chart on a sheet whose objects are protected. The text of a locked shape
  whose text is not locked can be formatted where the shape grows with it.
- A shape made as high as its text keeps its size while the text has a
  transform, as in Excel, also when the text is typed anew.
- A shape with a transform and very many empty lines, and one whose list
  style paints very much text with a long gradient, no longer take minutes
  and gigabytes to open and draw. A spin button with the lowest step a file
  can say no longer ends zcel.
- Showing a custom view no longer takes away the pictures put in a sheet's
  headers since the view was made, or brings back the ones they replaced.
- Show Report Filter Pages for a filter of hundreds of items no longer
  takes gigabytes of memory and many seconds.
- A formula with thousands of references that have only a space between
  them is refused, as in Excel, where it ended the program, and one whose
  unions stand for more areas than there is memory for is #VALUE!.
- Printing, previewing or exporting a sheet with very many hidden rows
  under formatted cells no longer takes a minute to work out its pages.
- A header's picture is saved without reading every image of the workbook
  for each sheet.
- Undoing Regroup, or a paste of slicers with other objects, selects what
  was selected before it, and doing it again all that it made.
- Copying a sheet with a PivotChart whose labels a damaged file gives in
  uneven numbers no longer ends the program.
- Undoing a paste from another workbook takes away the cell styles it
  brought.
- In a whole workbook printed, previewed or exported, the header and
  footer for a different first page are on the first page of all and not
  on each sheet's, headers for odd and even pages take turns over all the
  pages, and a sheet after one that sets its first page number goes on
  from it, all as in the PDFs Excel exports.
- A new print area or new print titles keep the comment that the Name
  Manager shows for `Print_Area` or `Print_Titles`, as in Excel.
- While one window of a workbook has a dialog open, asks a question or
  runs a tool, the workbook's other windows wait, as Excel's do. A row
  inserted in one of them left the Analysis ToolPak, Solver and other
  dialogs with the addresses typed before it, and running the tool again
  could write over the wrong cells. A click in a window that waits brings
  the one it waits for to the front.
- Replacing or removing the subtotals of a long list no longer takes
  minutes: with 200,000 rows in 20,000 groups 7 and 2 seconds, not 150
  and 65.
- In `.xlsb` files zcel saved, Excel filtered a PivotTable by something
  else than its label filter said when that compares by order (greater
  than, less than, between and the like) and the table was refreshed, and
  showed `#VALUE!` in a data table until it was calculated again.
- What a sheet remembers of Data > Consolidate is kept in `.xlsb` files,
  where opening and saving one left it out without a word.
- A PivotChart whose table has an exclamation mark in its name stays one
  when the workbook is saved as `.xlsb`. A scenario that never had a
  comment is read from such a file.
- Scenarios and the settings of Data > Consolidate are read from every
  sheet: on one with cells they were passed over, and the next save left
  them out of the file.
- A colour of the theme in a conditional format is no longer black when
  Excel opens an `.xlsb` file zcel saved.
- A conditional format of a PivotTable that covers no cells just now is
  kept in `.xlsb` files.
- Files whose parts name thousands of relationships are read and saved
  faster: each is looked up in a table, not by going through them all.
- Data > Subtotal no longer puts its rows in a table when it is started
  other than from the ribbon, which greys it there; it says why instead.
- Formatting one series of a chart no longer writes the others anew: a
  bar's outline or a line turned off is changed where the file has it, and
  the rest of the chart keeps the look Excel gave it. What was set on a
  chart and undone after a save is gone from the file at the next one. A
  single data label deleted stays deleted in the saved file, a part added
  again does not take what was set on the one before, and titles, labels
  and a legend added to a dark chart are drawn in the colour they are
  saved in.
- Undo and redo keep the part of a chart that is selected selected.
- A shape of an intense style given a glow, soft edges or a reflection
  keeps the shadow the theme gives it, and No Glow takes off a glow that
  comes from the theme: the first change to a shape's effects writes the
  theme's into the shape, as Excel does.
- The gallery of Chart Styles opens at once for a chart of hundreds of
  series: its previews draw the first of them.
- Compress Pictures for all pictures no longer changes the locked pictures
  of protected sheets.
- Form controls: a check box linked to a cell holding 0.4 is off, and an
  error other than #N/A leaves it as it was; a list box that takes several
  leaves the number in its linked cell; a list has an item for every cell of
  its range, the empty ones after the data too; Format Control does not take
  a minimum above the maximum; an option button is in its group box when
  another program placed it by one cell and a size, or as large as the box.
- Backspace and Delete after a selection made and taken back with Shift and
  the arrow keys, in a cell or any other field, leave nothing selected; the
  next letter could end zcel.
- Opening a file with a damaged part (cut short, or with tags that do not
  match) says which part it is, whatever it holds; what comes before the
  damage in a sheet, the texts, the styles and the list of sheets is read,
  and a value the damage cuts in two is not taken for one. Saving leaves
  the damaged part as it was in the file where nothing in it was changed,
  where it failed, or dropped a PivotTable, a slicer or the sheets after
  the damage without a word. Where the part has to be written anew, zcel
  asks first and names what will be lost. The same is said of the parts
  of `.xlsb` and `.ods` files.
- A workbook opens though the lists of its parts (`[Content_Types].xml`,
  `_rels/.rels`, `xl/_rels/workbook.xml.rels`) are damaged or missing.
  zcel finds the sheets by the other parts, says which list was damaged
  and which sheets it could tell only by their order, and saving writes a
  file Excel opens without repair. A sheet whose part is gone is empty and
  named. Before, such a file was refused, or its save failed.
- A file with a part that does not unpack opens, and says which it is,
  also when it is a picture or the macros. A part packed in a way zcel
  cannot unpack is kept as it is when the workbook is saved.
- Files of other programs whose lists of parts begin with a byte order
  mark, are in UTF-16 or have backslashes in their paths open and are
  saved, as Excel does it. Some were refused, others could be opened but
  not saved.
- Saving over a file that was damaged since it was opened asks first, as
  the macros and whatever else zcel does not show are gone with it. So
  does saving a workbook whose file cannot be read then, as on a drive
  that is away: the macros were gone without a word.
- Recovery after a crash keeps macros, also those of a workbook made from
  a macro-enabled template, and what the workbook's file held if that is
  gone. Where the copy of a damaged file lacks something, the notice says
  what. A copy is not written over by one that holds less, as when the
  file is cut short or its drive is away.
- A workbook recovered from a copy made without its file no longer shows
  or saves the notes of one sheet on another.
- Changes given up by reading the file again are not offered for recovery
  at the next start.
- Setting a password for a recovered workbook closes its recovery copy at
  once; the copy of the launch before could be read by anybody until the
  next one was written.
- A PivotTable zcel cannot read stays in the file when it is saved.
- A file that does not say where its properties are, though it has them,
  can be saved.
- KURT, SKEW and SKEW.P of numbers near 1E+155 and larger are `#DIV/0!` or
  `#NUM!` as in Excel, where they were a number that meant nothing. VAR
  and STDEV are `#NUM!` as soon as the squares of the numbers are too
  large, and squares too small for a full number count as 0, both as in
  Excel.
- A PivotTable whose file says its report filters take more lines and
  columns than it has filters, or its headings more rows than a sheet has,
  is read with counts a table can have, where the places worked out from
  them ran off the sheet.
- Copy and Cut take every drawing selected, and Paste puts them all back
  as far apart as they were, in one step to undo, as in Excel.
- Undo and Redo leave the drawings they changed selected, as in Excel.
- Drawings are not dragged, inserted, pasted, renamed or hidden while
  sheets are grouped, when Excel greys all of it.
- OK in Format Control leaves the formula in a list's or a drop-down's
  linked cell when it shows the same item, as in Excel.
- Saving as `.xlsb` keeps the recommendation to open a workbook read-only
  and its password to modify, the workbook's own settings (such as how
  links are updated and whether a backup is made), and what a defined
  name says of itself: a function or a macro, its shortcut key and its
  descriptions. The question before the save now names custom views, the
  cells of very large array formulas, phonetic guides in cells and
  ActiveX controls. Pictures of cells are no longer left in the file.
- Excel shows the pie and doughnut charts of the `.ods` files zcel saves.
  It left them out without a word.
- Pies and doughnuts in `.ods` files start at the same angle in Excel as in
  zcel: they were a quarter turn off, in the files zcel saved and in those of
  Excel's it opened. Those of other programs are read as OpenDocument has it.
- Charts in `.ods` files keep their looks: shadows, transparency,
  gradients, pictures, dashes, the kinds and sizes of marks, fonts and
  turned text, slices pulled out, looks and labels of single points, labels
  with words of their own, trendlines, error bars, up and down bars, how a
  3-D chart is turned, stock, surface, bubble and radar charts, date axes,
  where axes cross, and where titles, legend and plot were moved to. They
  were left out without a word, on saving and on opening. The question
  before the save now names what of a chart the format has no place for,
  and opening a file names what zcel passes over. Areas that hide each
  other are in Excel's order.
- Excel opens the `.xlsx` workbooks zcel makes of `.ods` files whose charts
  have columns and dots, a ring and dots, or slices and columns in one: it
  refused the whole workbook. The same goes for a logarithmic axis that is
  said to start at 0, for a surface among other series and for a radar that
  shares the second axes.
- Charts in `.ods` files that Excel showed otherwise, or not at all: slices
  beside other series were left out, a series on the second axes took the
  categories of the first, stock charts of three prices had two of them
  exchanged, a second value axis crossed at the other end, and a series of
  cells in several places showed the first of them only. The columns of
  names of several levels stay levels, blank cells in the values a chart
  keeps itself stay in their places, and a chart without series is no longer
  gone when the file is opened again. The question before the save now also
  names the ends of a date axis, which Excel reads wrongly.
- Saving a chart with a label for each of very many points takes half the
  time, and a third of it once the workbook was opened again.
- Saving as `.ods` keeps the values of a chart series that reads a
  defined name, which was written empty. The question before the save now
  names links' screen tips, links on empty cells, a sheet only a macro
  can show, the company and the manager, the advice to open the workbook
  read-only and its password to modify, manual calculation and the
  summary direction of outlines.
- A formula of thousands of operators, brackets or signs no longer ends
  zcel. Brackets go 256 deep, as in Excel.
- Saving a workbook of macros keeps what its names say of themselves (that
  one is a macro or a function, its shortcut key, its descriptions).
- More files made to do harm no longer hold zcel up or end it: a chart,
  a diagram, a drawing part or a picture named by thousands of anchors is
  read and unpacked once, plain pictures have the same limit of 120
  million dots as others, a chart that claims a million points for every
  series, option buttons by the thousand, numbers at the end of their
  range in shapes, form controls, tables, PivotTables and sheet ids, and
  in `.ods` files styles, validations, database ranges and picture names
  repeated without end. An `.ods` file with very many validated cells no
  longer loses some of them.
- A workbook whose drawing part is not valid UTF-8 throughout opens with
  its shapes. Excel itself can write such a part (a half of a character
  pair in an equation); zcel took the part for missing, showed the sheet
  with no drawings, said nothing, and dropped them on the next save. The
  part is now read with the bad characters replaced, the status bar says
  which part it was, and a save that changes nothing in the part leaves
  its bytes as they were. The same holds for every other part read as
  text, and a part that cannot be read at all (it does not unpack, or a
  drawing part is not XML) is named in the warning where it was passed
  over in silence.
- A range can go between references of every kind, as in Excel:
  `Sheet1!$A$1:INDEX(Sheet1!$A:$A,COUNTA(Sheet1!$A:$A))`, `A1:Total`,
  `(A1):(B2)`, `A1:B2:C3`, `Data!A1:Data!C3`, or `x:y` in a LET, in cells,
  names and print areas. zcel refused most of them, showed the value a file
  had for them and did not calculate it again. XLOOKUP, TAKE, DROP and
  REDUCE give cells where they found cells, for `ROW`, `ISREF` and ranges.
- A data validation or a conditional format no longer takes a formula with
  a union, an intersection, a range between calculated references or an
  array constant, which Excel does not take there; a name for it does.
- Ctrl+Enter and Ctrl+Shift+Enter enter a formula on the sheet where it was
  begun, in the cells selected there, when it has been pointing at cells
  of another sheet. They wrote it over the other sheet. Enter keeps the
  selection there too.
- Printing, a PDF and the print preview end with the last page that
  something is on, as in Excel: zcel printed the blank pages after it too.
  A whole column with a fill prints down to the last used row.
- Printing or exporting a sheet used far down makes its pages one at a
  time, shows how many are done and can be cancelled. A sheet with
  something in its last cell, which has some 40 million pages, took all
  the memory there was; more than 100,000 pages are now refused.
- The Name Manager lists the print area and the print titles of every
  sheet (`Print_Area` and `Print_Titles`), as Excel does; it had only those
  that a formula gives. Editing one changes what prints, renaming or
  deleting it takes it away, and each can be undone. Go To and the name
  box know a sheet's `Print_Area` too, and Go To lists no names of other
  sheets.
- A screen reader can open and close the list of the Search box in the
  title bar. The box said that it expands, and expanding it did nothing.
- Files made to do harm through their drawings no longer hold zcel up or
  end it: a shadow whose blur is millions of pixels wide, a bitmap of a
  thousand bytes that says it is a gigabyte of dots, an embedded object
  whose parts name one another forty thousand deep, a drawing that names
  a relationship for each of thousands of pictures, a line of some
  hundred thousand points under an arrowhead, a legacy drawing of a
  million elements never closed, and lists of a hundred thousand items
  in every form control. In an `.ods` file the same holds for a sheet's
  name of a million characters, thousands of sheets or styles of one
  name, thousands of conditional formats for thousands of ranges each, a
  chart whose every series names all of its own data, and functions
  inside one another fifty thousand deep.
- Saving as `.ods` keeps a line break or a tab inside a formula's text,
  which became a space, and a control character in the title of a data
  validation message no longer makes a file that cannot be opened.
- The question before saving as `.ods` now also names embedded objects,
  checkboxes in cells, phonetic guides, custom views, remembered sorts,
  split panes, pictures in headers and footers, the ranges of a protected
  sheet that may be edited, names of tables in formulas, conditional
  formats after the first that holds, and pictures that are turned,
  recoloured, outlined or given effects, all of which were left out
  without a word.
- A workbook marked as final no longer takes text typed in a shape on the
  second try, and commands on shapes no longer report that they did
  something when the mark refused them.
- A spin button or scroll bar without a linked cell, held down or
  dragged, is one step to undo and no longer fills the undo history with
  one step for each value.
- Place in Cell and Place over Cells are refused on a protected sheet
  that does not let its objects be edited, as other changes to pictures
  are.
- A shape hidden in the Selection Pane no longer takes the presses meant
  for the cells under it.
- A screen reader is told the text in a shape, a text box and the shapes
  of a group, and that a drawing is marked as decorative.
- A PivotTable with grand totals for rows or for columns alone keeps the
  right ones: files name the two the other way round from Excel's dialog,
  and zcel took one for the other when it opened and saved them.
- LINEST, LOGEST, TREND and GROWTH fit data where one variable is a
  combination of the others: that variable gets a coefficient of 0, as in
  Excel, where the whole result was #DIV/0!. A fit through every point
  has standard errors of 0 rather than #NUM!. The far tails of T.DIST.RT,
  T.DIST.2T, TDIST, F.DIST.RT and FDIST keep their digits, where one
  below about 1E-16 was given as 0, and T.INV.2T and F.INV.RT are exact
  for such probabilities. PERCENTRANK of a single value is 1.
- Excel opens a workbook with a very large or very small number that zcel
  saved: 1E+300 was written out in all its 301 digits, in cells, results
  of formulas and charts, and Excel refused the file. Numbers are written
  as Excel writes them. The result of a formula is saved with all its
  digits, where it had fifteen.
- Excel opens a workbook that is to hold no personal information and has
  notes by several people: with their names taken out, the file listed
  "Author" once for each of them, which Excel refuses.
- The look or number format given to a whole column, a whole row or the
  whole sheet is saved for all of it, as Excel saves it, and cells filled
  in there later have it: it was saved cell by cell as far as the sheet
  was used, and lost below and beside. Number formats that a file gives
  to whole columns and rows are read, and those of empty cells are saved;
  both were left out. In an `.xls` file, columns formatted to the last
  one are formatted to the last of the newer, wider sheet, as in Excel.
- Rows hidden to the end of the sheet, which Excel says once for the
  sheet and not row by row, stay hidden: only the hidden rows with cells
  in them were, and saving showed the rest in Excel too. zcel writes them
  as Excel does, so that such a file no longer has an element for each of
  a million rows. Rows hidden to the end stay so when rows are deleted.
  Check Performance leaves them hidden.
- A chart, drawing, shape, note or theme in a file made to do harm, with
  elements nested hundreds of thousands deep, or parts that name each
  other in a chain without end, ended zcel. Past 128 levels, far more than
  Excel writes, the part is taken for one zcel cannot read; it stays in
  the file.
- A formula an .xlsx file shares between cells, whose references run past
  the last column or row when shifted, wraps around to the other side of
  the sheet as Excel has it.
- Saving a sheet with whole columns or rows merged no longer writes a
  blank cell for each place in them, which took over a gigabyte of memory
  for one column. The merged range alone is written, as Excel does.
- A sheet with many data tables is calculated much faster: they are
  worked out in one copy of the workbook instead of one for each.
- Text of an EMF or WMF picture in a font the computer does not have is set
  in Times New Roman or Courier New where the file says the font is of
  that kind, as Windows does, and not always in Arial.
- A cell that reads another program (a DDE or OLE link) shows the value the
  file has for it, and is saved as it was; it showed `#REF!`.
- A formula with a name that stands for one cell of another workbook is
  saved as typed; Excel showed it with an `@`.
- After a link is broken or led to another workbook, what a table's
  calculated columns, older form controls and linked objects read is saved
  with the right workbook.
- A table with a line break in a column's header is saved so that Excel
  opens the file, and its header is read as it is.
- A PivotTable of dates in January and February 1900 is saved with the
  days Excel has there, and one of dates out of range no longer stops
  zcel.
- Insert Chart, Text Box, Shapes and Protect Sheet are refused while
  sheets are grouped from wherever they are given; from a shortcut or a
  second place in the ribbon they ran on the sheet shown.
- With calculation set to Manual, formulas entered together (a paste, or
  an undo of deleted cells) are each computed after those of them they
  read; some showed 0.
- Deleting or inserting cells in a workbook marked as final, and showing
  a table's total row there or on a protected sheet, change nothing: the
  command was refused, but the table, the conditional formats under it
  and what charts read had changed already.
- Undoing a command given to grouped sheets (deleting cells, cutting and
  pasting) takes back that command only, not steps made before it.
- With calculation set to Manual, undoing deleted rows or columns brings
  every formula back with the value it showed; some came back as 0.
- On a protected sheet the theme, Define Name, Create from Selection and
  PivotTable are disabled, as in Excel.
- Removing document properties and personal information (Inspect
  Document) takes names out of the whole file, now and at every later
  save: the people of threaded comments and those they mention, who made
  a scenario and who refreshed a PivotTable were still in it. Custom
  document properties go too, and are counted.
- What is deleted leaves nothing of itself in the saved file. The parts
  of a deleted sheet, with its pictures, its drawings and the list of
  people whose comments were all deleted, stayed in the package where no
  program showed them.
- Removing headers and footers takes their pictures out of the file, and
  the headers custom views kept.
- Inspect Document no longer counts, or deletes, the empty rows hidden
  from below the data to the end of the sheet, which Excel leaves.
- Custom XML data removed before a crash stays removed when the workbook
  is recovered and saved.
- A recovered workbook keeps its recovery copy until its changes are
  saved or given up; it was deleted as soon as it was opened, and no new
  one was written before the next change. Changes made while a file is
  being saved reach the next recovery copy, and one still being written
  as the workbook is saved or closed no longer comes back at the next
  start.
- Options > General has Excel's User name: who new workbooks, notes and
  comments are by. It was always the name of the Windows account.
- With iterative calculation on, every calculation takes circular
  references through their iterations again, F9 among them, as in Excel;
  before, only a change to a cell they read did. Iterations end when
  numbers change by less than the maximum change, and at once for
  text, as Excel's do.
- An array that spills over cells its own formula reads by way of other
  cells is reported as a circular reference.
- Arrays each sized by what the one before spills are all worked out,
  however long the chain; from the ninth on they could show old values.
- Removing hidden rows and columns with Inspect Document while sheets are
  grouped takes from each sheet its own; it deleted the rows hidden on
  one sheet from the others of the group too.
- While sheets are grouped, merging cells, showing gridlines, headings,
  zeros and formulas, page breaks, the page setup, the fill handle, the
  Format Painter, the default column width and Replace All go to every
  sheet of the group; they went to the one shown. The page setup goes
  whole, but for each sheet's print area, titles and breaks. The commands Excel
  greys then and zcel did not (the Table Design and Sparkline tabs,
  Checkbox, Show Comments, Allow Edit Ranges, the outline's details,
  filter menus) are off, and no chart, picture or slicer can be selected, moved or deleted.
- A workbook marked as final keeps its gridlines, headings, zeros,
  outline symbols, Show Formulas, direction and view.
- The Office Clipboard counts all a copy holds towards its limit of
  memory; long texts counted for a third of what they take.
- An encrypted workbook that was damaged, or whose integrity check is
  missing, opens with a warning when it can still be read, as in Excel. It
  was refused.
- `.xlsx` and `.xlsb` files Excel encrypted with its own password open
  without asking, as `.xls` files did.
- `.xls` files encrypted with RC4 keys of 48 to 120 bits open.
- A record cut short in an `.xlsb` file, or a sparkline group whose date
  axis zcel cannot read, no longer costs the rest of its sheet.
- Opening an `.xls` or `.xlsb` file now says when connections to outside
  data or phonetic guides are not kept.
- Exporting an encrypted workbook as PDF says that the file opens without
  the password.
- Cells with Excel's own fraction formats, Up to one digit and Up to two
  digits, keep them: a workbook opened with them showed decimals and was
  saved without the format.
- Text shows inside its format's text section in cells and on paper, as
  in Excel: `abc` under `"ID "@` is ID abc, in the section's colour, and
  `;;;` hides it.
- More number formats show what Excel shows: `.00` (which lost its
  decimals), fractions with zeros, thousands separators or a percent
  sign (`0 0/0`, `#,##0 ?/?`, `# ?/?%`), minutes after seconds or a day,
  `[h]` alone for negative and very large numbers, times within half a
  second of the next hour, the day's name just before midnight,
  `[$-F800]` with no date after it, quoted text before an exponent, the
  sign of a negative number that shows only text, and conditions that
  take all numbers below one.
- Conditional formats follow Excel where they did not: ROW() and COLUMN()
  in a rule's formula are the cell's; duplicate values are those COUNTIF
  finds equal (1 and the text "1", any case, wildcards); rules for
  blanks take text of spaces and leave errors out; standard deviations
  include the limit; dates typed as text fall in their periods; a
  colour scale whose thresholds are out of order puts them in order;
  a rule's number format shows; and references of a rule run round the
  edge of the sheet.
- Inserting or deleting rows or columns inside the range of a rule or a
  data validation whose formula reads other rows gives each cell the
  formula Excel gives it, splitting the rule where it must.
- Text in the automatic colour is black on a dark fill too, as Excel
  shows it, and the colour of a number format's section (`[Red]`) goes
  before the cell's font colour, on screen and on paper, in merged cells
  and in text running over its neighbours as well.
- Cutting cells moves their conditional formats with them, which stayed
  behind reading the wrong cells, and filling carries them along. A copy
  beside the rule it came from joins it, so a colour scale filled down
  stays one scale.
- Conditional formats can be changed on a protected sheet that allows
  formatting cells, as in Excel, and those a file gives for whole
  columns written short (`A:C`) are read.
- Rows fitted to their text are no taller than Excel allows, 409.5
  points.
- Saving keeps all of a conditional format: number format, patterns and
  gradients, bold or a fill turned off were dropped.
- TRIM takes only spaces off, not tabs and non-breaking spaces.
- In Page Layout view a merged cell is drawn over its cells: it stood
  a margin above and before them. Whether a sheet shows its rulers and
  the white space round its pages there is kept in the file, as Excel
  keeps it, each sheet with its own.
- Text among the values of a waterfall, treemap, sunburst, histogram,
  Pareto, box and whisker or funnel chart counts as zero, as in Excel,
  rather than as a gap.
- The box that older programs show in place of such a chart is resized
  with the chart.
- A formula naming a chart sheet is refused with the reason, that a chart
  sheet has no cells to refer to.
- In Move or Copy, Alt+B reaches the "Before sheet" list (it pressed
  OK); in New Formatting Rule, Alt+S reaches "Select a Rule Type".
- Go To, Add Watch and Options stay open on a click outside them, as
  Excel's dialogs do.
- The list of a validated cell opens under the cell whatever is above the
  sheet; it stood too high by the height of the ribbon and the title bar.
- A file read again after another program changed it (or in place of an
  empty workbook) no longer shows charts, sparklines, page breaks and
  found cells worked out for the workbook before it.
- A drawing whose anchor was made one of another kind (to a cell and a
  size, or to a place on the sheet) is saved with that anchor; the file
  kept the old one.
- Circular references are those Excel reports. A formula is circular when
  working it out reads its own result, so `=IF(TRUE,1,A1)` in A1,
  `=SUMIFS(...)` down a column it also adds from, and the like now give
  their values.
- TEXT shows text inside the format's text section, as Excel does:
  `=TEXT("abc","""ID ""@")` is ID abc, and under `0;-0;0;"none"` every
  text is none. A number under a format that is a text section alone
  comes back as the number, without what the section adds, and a cell
  shows it so too.
- A PivotTable in the tabular form shows its style as Excel does: the
  labels of outer fields are set apart down their column, and a subtotal
  is filled from its own label.
- While sheets are grouped, no PivotTable command runs and the PivotTable
  tabs go away, as in Excel.
- On a protected sheet that lets PivotTables be used, one is arranged and
  styled but not refreshed or cleared, as in Excel; Refresh All leaves
  those of protected sheets as they are. A change that protection refuses
  no longer resizes columns.
- Redoing a PivotTable made on or moved to a new worksheet brings its
  cells back; the sheet came back empty.
- A workbook with a PivotTable opens in Excel again after its data gains
  a number, a blank or text in a column of another kind, or loses a value
  of a column of numbers, and one made in zcel with whole numbers or
  dates on its rows or columns opens: Excel refused such files or closed.
- A PivotTable field whose heading has a line break keeps its name in the
  file, and one Excel saved is matched with its column.
- Numbers grouped in ranges end as Excel's do where the end falls on a
  range's start: 2 to 12 by 5 is 2-6 and 7-12, not a third range.
- A PivotTable whose data had a heading renamed or gained a column is
  refreshed as in Excel: the field whose heading went comes off the
  table and the new column is a new field, where zcel refused. Headings
  used twice are numbered ("Amount2"), and the totals row of a table is
  no longer read as a record.
- A PivotTable's "Difference From" and the like go on comparing with the
  item chosen after the field is sorted or its items are moved, and
  become plain values when that item goes with other data, as in Excel.
- A PivotTable no longer grows or moves over the blank cells of a table.
- Any workbook can be saved as an Excel Macro-Enabled Workbook or
  Template (`.xlsm`, `.xltm`), as in Excel. One without macros was
  refused.
- A formula may ask for the row, column, size or formula of a reference
  that includes its own cell: `=ROW(1:3)` entered in C1:C3 gives 1, 2
  and 3, where it was called a circular reference and gave 0.
- Format on an element of a table style, closed with OK, no longer
  loses the lines on the element's edges, and with nothing changed
  leaves the element as the file had it, so a pattern or gradient fill
  that zcel keeps for the file is still saved. Format in New Formatting
  Rule and Edit Formatting Rule keeps a format's borders the same way.
- A `~` in a criterion, in what a lookup or SEARCH looks for and in Find is
  read as Excel reads it: a criterion without `*` or `?` takes it as it is
  (`a~b` finds "a~b"), and one at the end of a pattern is left out.
- Typing over a number that came with a format (`12%`, `$5`, a date)
  keeps the format, as in Excel, also after the cell was cleared, unless
  the new entry brings one of another kind. It used to go back to General.
- Undoing the deletion of a sheet, or redoing one that was added, brings
  its tables back too; only their cells came back before.
- Functions that take cells and nothing else, such as COUNTIF, SUMIF, ROW
  and the database functions, refuse an array or a number typed there, as
  Excel does. Files that have such a formula still open.
- A screen reader, or another program through UI Automation, could press
  the buttons of a dialog with another dialog open over it. Only the
  dialog on top answers now, as with the mouse.
- A screen reader can open a gallery of the ribbon in full: the button
  that does it refused UI Automation's Expand.
- A PivotTable's style is drawn as Excel draws it on the grand total row,
  which takes the stripes too, and on the headings of groups.
- A calculated field shows nothing on subtotals by a function chosen for
  them, as in Excel.
- GETPIVOTDATA takes months, quarters, days and hours of grouped dates by
  number, ranges by their start, and items and fields by the names the
  table shows them under, and is 0 for a value the table shows empty.
- A workbook whose PivotTable groups items by hand opens in Excel again
  after its data gained a value: zcel left the value out of the groups it
  wrote, and Excel refused the file.
- A colour or a font that only equals the theme's is no longer taken
  for the theme's. A cell filled by value in a colour the theme also
  has, or set by hand to the font the theme uses, keeps it when another
  theme is chosen and is saved as the file had it; two theme colours
  that show the same (black, and black made darker) are saved as the two
  they are. Before, a save named all of them by the theme, and a new
  theme moved the fonts by their names.
- The database functions (DSUM, DCOUNT, DGET and the others) read their
  criteria as Excel does: computed criteria are evaluated for each
  record, `5` kept as text no longer finds `50`, an error finds the cells
  with that error, and a blank or misspelt field gives `#VALUE!`.
- Computed criteria on another sheet than their list, in Data > Advanced
  and the database functions: a reference with an absolute row (`$H$1`)
  reads the sheet the criteria are on, as in Excel, and no longer the
  list's.
- A union of cells of two sheets, `SUM((Sheet1!A1,Sheet2!A1))`, is
  `#VALUE!` as in Excel.
- Consolidate with links: the rows and the column put in take the
  formats of those before them, and errors among the labels are listed
  as Excel lists them.
- GETPIVOTDATA is right at once after its PivotTable is refreshed,
  rearranged or undone; it could show `#REF!` or an old value until the
  next change.
- Conditional formats and data validation that read cells cut and pasted
  elsewhere go on reading them where they are now, on another sheet too,
  and say `#REF!` for cells pasted over. A cut leaves names with relative
  references as they are.
- With a hundred steps to undo, a command made of several steps (cells
  inserted with the names that move, a paste with its validation) is
  still taken back by one Undo.
- Trace Dependents draws no arrow from a cell an array spills into to a
  formula that reads the whole array (`=SUM(E1#)`), as in Excel.
- Precedents and dependents follow Excel where a formula reads a spill
  with its sheet or through a name (`Sheet1!E1#` counts as E1 alone),
  shares cells with a name or a spill, or joins a cell to a name by a
  colon (`E1:Total`).
- A formula with cell references typed in an empty table column
  (`=B2*2`) fills the column with each row's own references, and so do
  the rows added later. Every row used to read the cells of the first.
- The calculated column formula in a saved table follows rows inserted
  above the table.
- The data tools (Subtotal, Text to Columns, Advanced Filter,
  Consolidate) no longer write into a PivotTable or over part of a data
  table: they are refused.
- Remove Duplicates over rows of a PivotTable is refused.
- A formula that reads the criteria or the extract range of an advanced
  filter by name (`=DSUM(A1:B9,"Sales",Criteria)`) is read from Excel's
  files. It used to show `#NAME?`.
- At zooms where a row or a column is no whole number of the screen's
  pixels, the headings and some cells' contents drifted away from the
  gridlines down and across the sheet.
- Charts of numbers near the ends of what a cell holds, or with a unit
  far too small for their axis, are drawn instead of closing zcel, and
  numbers smaller than a trillionth have an axis. Lines and
  columns of a hundred thousand points are drawn with the marks their
  size can show, and treemaps, sunbursts, Paretos and box and whisker
  charts of many thousands of names no longer hold the window up.
- Charts draw words, `""` and errors among their values at zero and
  `TRUE` at one, as Excel does; only blank cells and `#N/A` are gaps.
- A formula, a name or a validation rule that refers to a chart sheet is
  refused, as in Excel. zcel took it for a sheet of blank cells and saved
  a workbook Excel could not open.
- A chart title typed over keeps the size, colour and font it had.
- A chart's secondary axes cross, run and have their labels where the file
  says, on the grid and when saved again; they were put back to the usual
  places. Columns on the secondary axes stand on their own horizontal axis,
  and with one of the two value axes deleted all series are on the scale
  of the other, as in Excel.
- The value axis of a 100% stacked chart starts, ends and steps as Excel's,
  and can be logarithmic.
- Stacked columns and bars of tens of thousands of pieces, in three
  dimensions above all, no longer hold the window up, nor does a chart with
  a look of its own for each of very many points.
- A chart in a file made to do harm no longer takes memory for points it
  only claims to have, and a chart of any size is laid out.
- A PivotChart whose table or file has a bracket in its name finds its
  table.
- Waterfalls, treemaps and the other kinds of 2016 keep the chart style
  Excel gave them when the workbook is saved, and an edit in zcel leaves
  what it did not touch as it was in the file.
- A chart moved with Move Chart keeps its name between worksheets, its
  alternative text and everything the file says of it that zcel does not
  show, and so does a copied chart sheet. A copied chart given other
  colours before the first save has them in the file.
- With a chart sheet among the grouped sheets, what is typed or
  formatted goes to the worksheets of the group, as in Excel; it was
  refused.
- Screen readers are told of the charts, pictures and shapes on a sheet:
  their names, what they are, and which one is selected.
- Quick Layout and Switch Row/Column are greyed for waterfalls, funnels
  and the other kinds of 2016. The first listed layouts that did nothing.
- An embedded object or an ActiveX control moved, sized or deleted in zcel
  is so in Excel too: Excel had it back where it was. A deleted one takes
  the document in it out of the file, and one brought back by undo after a
  save is written whole again, as are those of a copied sheet. ActiveX
  controls on a sheet that has form controls as well are no longer lost.
- The Check Performance pane no longer holds the window up after each
  change to a large workbook: it reads the workbook in the background and
  shows its last list until the next is ready. Clearing a hundred thousand
  cells formatted one by one takes a moment and not most of a minute.
- Under manual calculation, a formula that is pasted, filled, dragged or
  moved shows what its source showed until the next calculation, as in
  Excel. zcel worked it out at once.
- Number formats are saved as Excel saves them, so cells in Accounting
  Number Format and dollar amounts are Excel's own Accounting and Currency
  there. They were custom formats with another dollar sign.
- Numbers keep all their digits: a constant in a workbook is read to its
  last bit, as Excel reads it, and so is saved as it was. Those with more
  than fifteen digits, mostly results pasted as values, were cut to fifteen
  on opening. Copying such a number, filling with it and pasting the values
  of formulas keep them too. What is typed and what a text file holds are
  cut to fifteen, as in Excel.
- A screen reader, or another program through UI Automation, can set the
  text of a dialog's box, of the Name Box, of the Search box and of the
  ribbon's typed boxes, and begin an entry through the formula bar. It is
  as if typed there: Enter or OK takes it, Esc does not. Boxes that cannot
  be typed in say that they are read only.
- Under manual calculation, a formula copied and pasted later shows what
  its source shows when it is pasted, as in Excel, and not what it showed
  when it was copied.
- An embedded object or a control renamed in the Selection pane has its
  new name everywhere the file gives it, as Excel writes it.
- Formatting many separate cells or ranges in one go, such as those Go To
  Special selects, takes a moment. Everything formatted on the sheet was
  gone through again for each range, so thousands of them took minutes.
- Text in a workbook that reads like a number too large to type, such as
  1.79E308, is loaded as plain text and gives its cell no number format.
- A formula that reads a name of another workbook shows the value saved
  with it where the file does not say what the name stands for, as in
  Excel, and `#NAME?` once it is worked out again without the link being
  updated. It showed `#REF!` on opening.
- A sheet split into panes opens with the active cell of the pane that is
  active. Where that was A1 of the top left pane, another pane's cell was
  taken.
- Page Layout view is quick on a sheet whose rows are hidden to the end:
  it went through each of the million.
- An error in a cell that no formula gives, such as `#N/A` typed or pasted
  as a value or spilled by an array, is saved as an error and not as text
  that looks like one, and so are the results `#SPILL!`, `#CALC!` and the
  other newer errors. Excel's `ISERROR` and `IFERROR` see them again.
- A print area or titles made of a formula, such as a print area with
  OFFSET that grows with its data, are what prints, as the formula has them
  at the time. They follow inserted cells and a renamed sheet, are listed
  in the Name Manager, are copied with their sheet, and are written to
  every kind of file; Clear Print Area takes the print area away. As in
  Excel, changing the orientation, the margins or anything else of the page
  setup but its breaks puts the cells the formula gives in its place. zcel
  printed the whole sheet and dropped the formula when it saved.
- zcel does not make a header or footer longer than 255 characters, or
  more than 1,024 page breaks across the rows or the columns of a sheet:
  Excel does not open a file that has them.
- While sheets are grouped, AutoSum over a selection writes on every sheet
  of the group, and Clear Comments and Notes, Delete Note, Clear Hyperlinks, Ctrl+8,
  Ruler and the white space of Page Layout view are for all of them, as
  one step to undo where they can be undone. Reset All Page Breaks is
  greyed, as in Excel. An entry that would change part of an array on
  another sheet of the group is refused.
- Ctrl+Enter over part of an array entered with Ctrl+Shift+Enter is
  refused, as Enter is, and so is entering another array over part of
  one. It broke the array up.
- A formula entered with Ctrl+Shift+Enter while sheets are grouped goes to
  every sheet of the group, as one step to undo.
- Deleting a comment thread while sheets are grouped takes the thread or
  the note of the same cell on every sheet of the group.
- The mark a file gives a page break that a PivotTable made (`pt`) is kept
  when it is saved.
- Page Break Preview, View > Page Breaks and Page Layout view are quick on
  a sheet used down to its last cell, where they made each of its 38
  million pages.
- In Page Layout view a column wider than its page is not run over by the
  next one, an empty sheet has a header and footer to type in on its
  first page, the page breaks a PivotTable asks for are kept, a margin
  taken hold of and let go keeps its size, and a screen reader can press
  the space between pages and set the margins on the rulers.

## [0.2.0] - 2026-12-15

### Added

- Evaluate Formula's steps (engine): a formula worked out one part at
  a time in Excel's order, with the part underlined next, Step In to a
  referenced cell or a name, Step Out and Restart.
- Formulas > Evaluate Formula: the dialog that shows those steps.
- Error checking rules (engine): the ten rules of Excel's Options >
  Formulas (formulas resulting in an error, numbers stored as text,
  2-digit years, inconsistent formulas, omitted cells and the rest),
  each switchable, with the cells a sheet says to ignore.
- Error checking: a green corner on the cells the rules mark, Formulas >
  Error Checking to go through them (Convert to Number, Copy Formula from
  Above, Lock Cell, Ignore Error and others), and the rules under
  Options > Formulas. Ignored errors are read from and written to xlsx
  files.
- A number or date typed into a column too narrow for it widens the
  column, as in Excel, unless its width was set by hand. Files keep
  which widths were fitted (`bestFit`).
- A PivotTable's columns are fitted to it each time it is worked out,
  as in Excel, unless Autofit column widths on update is off in its
  options. The option is read from and written to xlsx files.
- The button beside a marked cell (Alt+Shift+F10), whose menu puts
  right or ignores every selected cell with the same error at once.
- Precision as displayed (engine): with the setting on, numbers are
  stored as their cells' number formats show them, on entry and on
  calculation, to the same value Excel stores. The option is not
  offered yet.
- R1C1 reference style (engine): formulas written and read as
  `R[-1]C`, `R2C3` and `C[1]`, as Excel's `FormulaR1C1` has them. The
  option that shows them is not offered yet.
- Precedents and dependents (engine): the cells a formula reads and
  the formulas that read a cell, directly or level by level, across
  sheets, names, tables and spilled arrays, as Excel's Trace
  Precedents and Trace Dependents find them.
- Formulas > Trace Precedents, Trace Dependents and Remove Arrows: blue
  arrows over the cells, a level more at each press, with a box round
  several cells read together and a small sheet for another sheet's.
- Goal Seek's search (engine): the value of one cell for which a
  formula reaches a target, found as Excel finds it, with the
  workbook's maximum iterations and maximum change. Checked against
  1,200 searches by Excel.
- Data > What-If Analysis: Goal Seek, with its status to keep the value
  found or put the old one back, and Data Table, which fills the
  selection from a row or a column input cell. Press a cell on the sheet
  to put it in the current box. Each is one undo step.
- Data tables are computed (engine): a `TABLE(row_input, column_input)`
  block of one or two variables is filled by trying each value in the
  input cells without changing the sheet, recalculates when its
  values, its formulas or anything they read change, can wait for a
  request ("Automatic except for data tables"), and refuses what Excel
  refuses: changing part of it, an input cell inside it, lines
  inserted through it. Checked against sixteen workbooks built by
  Excel.
- Insert Function (Shift+F3, the formula bar's fx, or Formulas > Insert
  Function): find a function by category or by words, then fill in its
  arguments in Function Arguments, which shows each argument's value and
  the result as you type. Press or drag over cells to put them in the
  current box. Formulas has the Function Library, with a menu for each
  category, Recently Used and AutoSum. The functions used last are kept
  in zcel's settings (`recent-functions`).
- Go To Special (Go To > Special, or Home > Find & Select): notes,
  constants and formulas by kind of value, blanks, the current region or
  array, row and column differences, the last cell, visible cells,
  conditional formats and data validation. Where the cells are several
  areas, one is selected and the status bar says how many there are.
- Paste Special: Comments and Notes, All using Source theme, All except
  borders, All merging conditional formats and Paste Link, which writes
  formulas reading the copied cells.
- Custom lists: Options > Advanced > Edit Custom Lists has Excel's dialog,
  with the built-in days and months, your own lists typed a line to an
  entry, and Import from cells. Fills step through them; they are kept in
  zcel's settings (`custom-lists`).
- Fill Up, Fill Left and Fill > Series. The Series dialog is Excel's:
  series in rows or columns; linear, growth, date (by day, weekday,
  month or year) or AutoFill; a step and a stop value; Trend, which
  fits a line or a growth curve to the numbers there. Each row or
  column is filled from its first cell with the numbers Excel writes.
- Format Painter. Home > Format Painter (and the mini toolbar's) picks
  up the selection's formats and paints them on the cells selected
  next with the mouse; a double-click keeps painting until Escape.
  Styles, number formats, merged cells and conditional formats are
  painted as Excel paints them, with column widths from whole columns
  and row heights from whole rows, as one undo step.
- AutoSum. Alt+= (Cmd+Shift+T on macOS) or Home > AutoSum proposes a
  sum of the numbers above the cell, or else to its left, with the
  range selected so that the arrows, the mouse or typing change it and
  Enter takes it; the button's list has Average, Count Numbers, Max and
  Min. With several cells selected the totals are written at once: in
  the selection's empty last row or column, or under it. Sum adds up
  the subtotals of a column when the nearest number is one, writes
  SUBTOTAL in a filtered list, and under a table turns on the table's
  totals row. The ranges are the ones Excel chooses.
- Format Cells has the controls it showed disabled: Fill and Center
  Across Selection, the text direction, the accounting underlines,
  Superscript and Subscript for a whole cell, the orientation dial,
  boxes to type a font and a size in, the Inside preset and inner
  borders of a selection of several cells (a line its cells do not agree
  on is shown grey and left alone), diagonal borders, gradients under
  Fill Effects, Excel's Colors dialog under More Colors, and Delete for
  a custom number format, which the Custom list now shows after Excel's
  own.
- Cell Styles on the Home tab: Excel's 47 built-in styles and the
  workbook's own, each drawn in its look. A style can be applied, made
  from the active cell, modified, duplicated and deleted, and the styles
  of another open workbook merged in; changing a style changes the cells
  in it. A styled cell keeps its style when it is pasted into another
  workbook or saved into a new file, where it was written as Normal.
- Dashed, dotted and double borders are drawn as such in the grid, a
  plain double underline as two lines, and justified and distributed
  text spread to both edges of its cell.
- Printing does what the grid does: text centred across a selection,
  Fill alignment, accounting underlines, superscript and subscript
  cells, gradient fills and justified text. Printed borders are as thick
  as Excel's.
- Data tables are kept. A What-If data table used to come back from a
  save as plain numbers; it is now read and written back, with its
  input cells following inserted and moved cells, and Excel
  recalculates it as before. As Excel does, zcel refuses changes to part of a table ("Can't change part of
  a data table."). The "automatic except for data tables" calculation
  mode is kept too.
- An advanced filter is kept. A list filtered in place by Excel's
  Advanced Filter came back with its rows hidden and no way to clear the
  filter in Excel; the filtered list and the sheet's filter mode are now
  written back.
- Row and column groups are kept. A workbook's groups (Data > Group in
  Excel) used to lose their levels and collapsed marks on a save; they
  are now read, moved with inserted, deleted and sorted rows and
  columns as Excel moves them, and written back, with summary rows
  above or below.
- Data > Text to Columns: Excel's three-step wizard, which splits a
  column by delimiters or at fixed widths, with each new column read as
  General, as text or as a date in a chosen order, or skipped. It asks
  before writing over cells, and is one step to undo.
- Remove Duplicates, on the Data and Table Design tabs: the rows that
  repeat an earlier one in the columns chosen go, with Excel's
  comparison, and a message says how many went and how many remain. A
  table or a filtered list ends sooner, and nothing else moves.
- Data > Subtotal. At each change in a column it totals the columns
  chosen, with Excel's eleven functions, a grand total, the outline
  beside it, page breaks between the groups and the totals below or
  above their rows; Remove All takes them out again. Each is one step to
  undo.
- The outline bar, and the Data tab's Outline group. A sheet with
  grouped rows or columns has Excel's bar beside its headers: numbered
  buttons that show the sheet down to a level, a bracket along each
  group, and a plus or minus that shows or hides it, through frozen
  panes, splits and zoom. Group and Ungroup (Alt+Shift+Right and Left;
  for a range of cells Excel's question, rows or columns), Auto Outline,
  Clear Outline, Show Detail, Hide Detail and the Settings dialog are
  each one undo step, and Ctrl+8 hides and shows the bar. Hiding or
  showing rows by hand keeps the groups' marks right.
- The grid draws five cell formats it showed plain: Center Across
  Selection (text centred over the cell and the empty cells after it
  that have the alignment), Fill alignment (the text repeated across
  the cell), single and double accounting underlines (lower than a
  plain underline, and across the whole cell under text), cells in
  superscript or subscript, and gradient fills, linear at any angle or
  from a rectangle. A right-to-left or left-to-right reading order is
  kept in the file, not drawn.
- The backstage view. File covers the window below the title bar with
  Excel's navigation at the left and a page beside it: Home (a blank
  workbook and the recent files), New, Open (the recent files, and
  Browse for the system's dialog), Info (whether the sheet and the
  workbook are protected, with the commands, and the file's size and
  date), Save, Save As (a name, a type and a folder of this PC, or
  Browse), Print, Export (PDF), Close and Options. Escape or the back
  arrow returns to the workbook. The arrows move over the navigation,
  Enter shows a page, and Tab goes into it.
- The Print page: Excel's settings in a column (what prints,
  orientation, paper, margins and scaling by name, Page Setup) beside
  the pages as they will print, with the page buttons under them.
  Ctrl+P opens it. It replaces the separate print preview.
- File > Options, a dialog with a list of categories holding every
  setting: how the ribbon is shown and the Office Theme (General),
  calculation and the formula language (Formulas), AutoRecover (Save)
  and the sheet's formulas, page breaks and gridlines (Advanced).
- AutoRecover can be turned off and its interval set, in minutes, in
  Options > Save (`autorecover` and `autorecover-minutes` in
  `settings.txt`). It stays every minute until changed.
- Task panes docked at the right of the grid, which narrows for them.
  A pane has a title row with Close and is resized by its edge, with
  the pointer or the arrow keys; several open panes share the dock
  behind a rail of tabs; F6 reaches the pane and Escape returns to the
  grid.
- PivotTable Fields is a pane beside the grid, as in Excel: tick a field
  to add it, or drag it to Filters, Columns, Rows or Values, between
  them, into another order or off the pane. A search box finds fields,
  each field in an area has a menu, and Defer Layout Update keeps
  changes until Update. Each change is made at once and is one step to
  undo. The pane shows while the selection is in a PivotTable.
- Insert > PivotTable asks for the table or range and where the
  PivotTable goes, and makes an empty one to fill from the pane. It
  opens wherever the selection is.
- A PivotTable's report filter has a button beside it that lists its
  items, with a search box and Select Multiple Items (Alt+Down).
- PivotTable Options (PivotTable Analyze > Options): the table's name
  and its grand totals.
- A PivotTable's fields and value fields can be renamed (Custom Name),
  and a value field given a number format, in their settings.
- Review > Show Comments: a pane listing the sheet's comment threads,
  each with its cell, its comments, a box to reply in, Resolve or
  Reopen and Delete.
- The ribbon. Under the title bar the window has Excel's tabs (File,
  Home, Insert, Page Layout, Formulas, Data, Review and View, and the
  tabs of a table, PivotTable, chart, picture or sparkline while one is
  selected) and under them the selected tab's groups: large and small
  buttons, split buttons, dropdowns, check boxes, the Font, Font Size
  and Number Format boxes and the dialog launchers, with Fluent icons,
  each running the command the menus ran and showing the selection's
  state (Bold on, the cell's font and number format, Gridlines ticked).
  Commands Excel has and zcel has not are there, disabled, and say so.
  A tooltip names the command, its shortcut and what it does.
- The ribbon's groups fold as the window narrows, in the order and at
  the widths measured from Excel: large buttons become small ones,
  labels go, and at last a group is one button that opens its controls
  in a popup.
- Ribbon Display Options (the arrow at the ribbon's right end), as in
  Excel for Windows: Always show Ribbon, Show tabs only and Full-screen
  mode. Ctrl+F1 or a double-click on a tab switches between the whole
  ribbon and its tabs; with only the tabs, a tab shows its commands
  over the grid until one is run. The choice is kept in the settings
  (`ribbon = always`, `tabs-only` or `full-screen`).
- The ribbon from the keyboard: F10 or Alt puts the keyboard on the
  selected tab, and F6 reaches it after the status bar and the title
  bar; Left and Right change tabs, Down goes into the
  commands, Tab, Shift+Tab and the arrows move along them, Home and End
  go to the ends, Enter or Space presses, Down opens a menu and Escape
  goes back to the grid. Alt with a tab's letter (Alt+H, Alt+N, Alt+P,
  Alt+M, Alt+A, Alt+R, Alt+W) goes to that tab and Alt+F opens File.
- KeyTips, as in Excel for Windows. Alt or F10 shows a badge on File,
  on each tab and on Save, Undo and Redo in the title bar (1, 2, 3); a
  tab's letter shows the badges of its commands, so Alt, H, 1 is Bold
  and Alt, H, F, S goes to the Font Size box. Escape steps back, an
  arrow key leaves the badges for the keyboard's own moves, a folded
  group's keys open it, and a menu opened this way takes its
  underlined letters. Alt, F opens the File view with a letter on
  each of its items (Alt, F, A is Save As). It works while a cell is
  being edited. Alt+E,
  Alt+D, Alt+I, Alt+O and Alt+T still begin the key sequences of
  Excel 2003's menus (Alt+E, S is Paste Special). Not on macOS.
- Contextual tabs follow Excel's rules: a table, chart, PivotTable,
  picture or sparkline just made, or a chart or picture
  double-clicked, selects its tab; selecting one only offers the tab;
  and when the selected contextual tab goes, Home is selected.
- The ribbon's Font, Font Size and Number Format boxes can be typed
  in; the Font box completes a font's name as it is typed.
- Font Color, Fill Color and Borders apply what was last chosen from
  their menus.
- Table Design and Sparkline show a row of styles in the ribbon; a
  press applies one.
- When the window is too narrow for the ribbon's folded groups, they
  scroll under an arrow at each end.
- Icons for 25 ribbon commands that showed two letters.
  Screen readers get every tab, group and control with its role, name,
  state, shortcut and access keys.
- Clear Validation is in Data > Data Validation's menu, Open Link and
  Remove Link in Insert > Link's, the four Insert Cells and Delete Cells
  shifts in Home > Insert's and Delete's, Duplicate Sheet in Home >
  Format's, and a PivotTable's cell menu has Convert to Values.

- zcel draws its own title bar, as Excel does: its icon, Save, Undo and
  Redo, the file name with whether it is saved, a search box, and the
  Minimize, Maximize and Close buttons. On Windows the window still
  drags by the bar, maximizes on a double click, shows the system menu
  on a right click and offers the snap layouts over Maximize. On macOS
  the traffic lights and the menu bar stay the system's; on Linux zcel
  draws the buttons where the desktop puts them, or keeps the system's
  title bar where the compositor insists on it. `ZCEL_SYSTEM_TITLE_BAR`
  in the environment gives the system's title bar back, with the search
  box at the right end of the ribbon's tabs.
- On Linux, where zcel draws the window's frame, the window has rounded
  corners (8 px) while it is not tiled, maximized or full screen.
- Search (Alt+Q, on macOS Cmd+Ctrl+U) finds a command by its name:
  type a few letters in the title bar's box, choose among the matches
  with the arrow keys, and Enter runs it. Each match shows the ribbon
  tab and group it is in.
- F6 and Shift+F6 move the keyboard between the grid, the status bar,
  the title bar and the ribbon. Tab and the arrow keys move among a
  bar's controls, Enter or Space presses one, Up and Down move the zoom
  slider, Escape returns to the grid.
- The status bar has Excel's three view buttons (Normal is the view
  zcel has; Page Layout and Page Break Preview are shown disabled), and
  the formula bar has an Insert Function button, which starts a formula,
  and a chevron (Ctrl+Shift+U) that keeps it three lines tall. The name
  box is dragged wider by the grip beside it.
- Dialogs have a frame: a title row with the dialog's name and a close
  button, by which the dialog is dragged about inside the window, and a
  row of evenly sized buttons with the default button, the one Enter
  presses, first and in green. OK now comes before Cancel, as in Excel.
- Alt with the underlined letter of a label goes to its control in a
  dialog, and presses it when it is a button or a box.
- Format Cells is laid out as Excel's: a tab strip over Number,
  Alignment, Font, Border, Fill and Protection, each page with Excel's
  controls in Excel's order. Number has the category list with each
  category's own boxes (decimal places, the 1000 separator, the currency
  symbol, negative numbers, the date, time, fraction and special types,
  and Custom with Excel's list of codes); Alignment has combo boxes, the
  indent and degrees as spin boxes, Merge cells and Vertical Text; Font
  lists the system's fonts, the styles and the sizes, with a preview and
  Normal font; Border has the line styles drawn, the presets, a button
  for each side and both diagonals; Fill has the palette, the pattern's
  colour and style, and a sample. What zcel does not have yet is shown
  disabled.
- Format Cells writes Excel's own codes: the Symbol box lists Excel's
  common currencies with their languages ($ English (United States),
  the pound, the Chinese and Japanese yen, the two Euro forms, the euro
  of France and Germany) and writes them as Excel does (`[$€-407]`),
  with each one's negative numbers and accounting format; the Date and
  Time lists are Excel's 18 and 9 types. A cell whose format came from
  a file opens on the category, symbol and type Excel shows. The indent
  goes up to 250, as in Excel.
- Alt+Down and F4 open a dialog's combo box, as in Windows.
- Menus are drawn as Fluent flyouts: each command with its icon, its
  shortcut at the right, a check mark when ticked, and a focus ring on
  the item the keyboard is on. A submenu opens at the edge of its menu
  however wide that is.
- A right-click on a cell shows the mini toolbar over the menu: font,
  size, grow and shrink, percent, bold, italic, center, fill and font
  colour, borders, decimals, and merge and center.

- File > Office Theme chooses the colours of the window as Excel's
  Office Theme does: Use system setting (the default, light or dark as
  the system is), White or Black. The choice applies at once to every
  open window and is kept in `settings.txt` as `office-theme`;
  `ZCEL_APPEARANCE` still overrides it at startup.
- zcel follows Windows' contrast themes: when one is on, every surface
  is drawn in the system's colours (window, text, highlight, link and
  disabled colours), without shadows, and the choice of Office Theme
  waits until the contrast theme is turned off, as in Excel. A change
  made while zcel runs shows when its window is next activated.
  `ZCEL_APPEARANCE=contrast` shows Windows' Night sky palette without
  turning a contrast theme on.
- Menus, dropdowns, dialogs, panes and the question box come in with
  Fluent's motion: a short fade and slide, decelerating. Nothing moves
  when Windows' Animation effects are off, or with
  `ZCEL_REDUCE_MOTION=1`.
- Pivot table items are grouped by hand from the labels selected, as
  Excel's Group Selection groups them: Group in the PivotTable menu and
  the cell menu, or Alt+Shift+Right, puts the items selected into
  "Group1" in a new field above theirs ("City2"), more groups into the
  same field ("Group2"), and groups into a field above that ("City3");
  three fields deep, the group goes where Excel puts it. On one label of
  a field of dates or numbers, or of one grouping them ("Jan"), it opens
  the Grouping dialog (starting at, ending at, by) showing how they are
  grouped. Ungroup, or Alt+Shift+Left, takes
  the groups selected apart, and the field goes with its last group. A
  name typed over an item's label is what the table shows for it from
  then on (a group "Group1" as "Coast"). Each is one undo step, and all
  of it is saved as Excel saves it; Excel opens the files without repair
  and shows the same tables.
- A screen reader can read the grid: the cells on screen are exposed as
  a grid of cells, each giving its address, what it shows, its formula
  and whether it is selected, and the focus follows the active cell.
  The cells are grouped in rows with their row and column headers, a
  merged cell is one cell spanning its rows and columns, the formula
  reads in the formula language as the formula bar shows it, and a
  screen reader can move the active cell by focusing or selecting a
  cell. Checked through UI Automation on Windows.
- A screen reader can read the rest of the window: the name box and
  formula bar are text fields whose values follow the selection and the
  entry; the in-window menu bar, its menus and context menus give their
  items with their shortcuts and whether they are disabled or checked,
  and the focus follows the highlighted title or item; a dialog has the
  focus as it opens, named by its title, with its fields, buttons, radio
  buttons, checkboxes and lists labelled; the toolbar's buttons are named
  and say whether bold, italic and the like are on; the sheet tabs are a
  tab list with the current sheet selected. Buttons, menu items and tabs
  can be pressed by the reader. Checked through UI Automation on
  Windows.
- The keyboard reaches every control of a dialog. Tab and Shift+Tab go
  through its fields, radio buttons, checkboxes, lists and buttons in
  the order they are drawn, a set of radio buttons or a list counting
  once; the arrow keys move the choice within a set and the selection
  in a list; Space presses the focused button, ticks a checkbox or
  chooses a radio button; Enter presses a focused button and otherwise
  the dialog's default; Escape cancels. Tab into a text field selects
  its text, as in Excel, so typing replaces it, and a control Tab
  reaches in a body that scrolls (Edit Chart's) is scrolled into view.
  The focused control shows a ring, and a screen reader is told it has
  the focus. Before, Tab moved only between text fields.
- Pivot tables: a filter can let several items through (Select multiple
  items in the PivotTable Fields dialog), shown as "(Multiple Items)".
  Value Field Settings shows a value field as any of Excel's fifteen "Show
  Values As" calculations (% of the grand, column, row or parent total,
  % of an item, difference and % difference from an item or the previous
  or next one, running totals, ranks and the index), worked out on
  refresh. Grouping puts dates into years, quarters, months, days (or
  runs of days), hours, minutes or seconds, numbers into ranges and
  items into groups of their own; Ungroup takes it away. Insert
  Calculated Field adds a field worked out from the sums of others (other
  calculated fields among them), as Excel works it. Insert Calculated
  Item adds an item worked out from a field's other items
  (`=Apples+Pears`), cell by cell as Excel works it, the subtotals and
  grand totals taking it in. Both dialogs change and delete the ones
  there are. Tables with any of these from Excel refresh too, and all of
  them are saved as Excel saves them.

- The in-window menu bar (Windows and Linux) works from the keyboard as
  Windows menus do: Alt or F10 focuses it, Alt and an underlined letter
  opens a menu (File F, Edit E, View V, Format O, Data D, Window W), the
  arrows move along the bar and through menus and submenus, Enter or an
  item's letter runs it and Escape closes a level at a time. Context
  menus and the toolbar's dropdowns take Up, Down, Enter and Escape.
  Items whose command is not available are greyed.
- Opening a CSV, TSV or text file asks how to read it, as Excel's Text
  Import Wizard does: the encoding and delimiter (detected), the decimal
  and thousands separators and the order of typed dates (MDY, DMY or
  YMD), with a preview of the first lines. Saving as CSV asks whether to
  write a UTF-8 byte order mark, as Excel's CSV UTF-8 type does, and a
  file opened with one keeps it.
- Colour scales, data bars and icon sets can be edited from Manage
  Rules, in the rule bar: a scale's two or three points (lowest, number,
  percent, formula or percentile, and colour); a bar's ends (automatic,
  lowest, highest and the rest), solid or gradient fill, border, negative
  bar fill and border, axis position and colour, direction and bar only;
  an icon set's style, reverse order, icons only, each threshold's `>=` or
  `>`, kind and value, and icons picked one by one. Each is saved as Excel
  saves it.
- Data bars draw their axis, with bars of negative numbers growing left
  from it, gradients, borders and right-to-left bars, on screen and in
  print, where Excel draws them.
- Insert > Sparklines has the rest of Excel's Sparkline tab: Group (the
  selected sparklines join the active cell's group and take its
  settings), Ungroup, Clear Selected Sparkline Groups, Edit Group
  Location & Data… and Edit Single Sparkline's Data…, which refuse data
  that does not fit as Excel does, and Style…, Excel's 36 sparkline
  styles in the book's theme colours. The Options palette offers the
  theme's colours and shades, kept as theme colours in the file.

- XLOOKUP and XMATCH's next-smaller and next-larger matches, wildcard
  lookups, criteria such as `">=5"`, `"<b"` and `"ap*"` in COUNTIF(S),
  SUMIF(S), AVERAGEIF(S), MAXIFS and MINIFS, and the database functions
  use the lookup indexes instead of reading every cell each time: a
  column of 1,000 such formulas over 100,000 rows recalculates in 20 to
  200 ms instead of 8 to 22 s.
- Function names and TRUE/FALSE in the formula language for Swedish,
  Danish, Norwegian, Finnish, Polish, Russian, Czech and Hungarian, from
  LibreOffice's translations checked against Microsoft's function
  reference in each language (Czech from Microsoft's alone). The Name
  Manager, the conditional format bar and rules list, and the data
  validation dialog now show and take formulas in the formula language
  too, storing them in the en-US form as cells do.
- Error values in the formula language for the same eight languages
  (`#SAKNAS!`, `#I/T`, `#PUUTTUU!`, `#N/D!`, `#Н/Д`, …), from
  Microsoft's ERROR.TYPE article and its articles on each error in each
  language, `#SPILL!`, `#CALC!` and `#GETTING_DATA` among them where
  those give them. Cells now show error values in the formula language
  in every language that has them (`#NV` in German), as Excel does.
- Formulas in Turkish: Formulas > Formula Language lists Turkish, and a
  Turkish system picks it. Function names (`EĞER`, `DÜŞEYARA`,
  `BAĞ_DEĞ_SAY`), `DOĞRU`/`YANLIŞ`, error values (`#DEĞER!`, `#YOK`,
  `#TAŞMA!`), decimal commas, `;` between arguments, and array constants
  with `;` between columns and `\` between rows, as Microsoft's Turkish
  reference writes them. Names typed with either Turkish i are taken:
  `indis` is `İNDİS`, in typing and in completion.
- `#SPILL!` and `#GETTING_DATA` are written in German, French, Spanish,
  Italian, Dutch and Portuguese as Microsoft's reference in each language
  gives them (`#ÜBERLAUF!`, `#PROPAGATION!`, `#DESBORDAMIENTO!`, …), and
  `#CALC!` in Dutch; Brazilian Portuguese has its own `#DESPEJAR!`.
- Czech function names come from all of Microsoft's Czech function
  reference, not only the part read before: 146 functions have a Czech
  name instead of 115 (`ZLEVA`, `NEBO`, `SOUČIN`, …).
- Charts draw their data labels, trendlines (with their equation and R²),
  error bars and secondary value axes, on screen and in print, as Excel
  places and computes them.
- Ranges on a protected sheet that have a password of their own can be
  unlocked: typing in one (or pasting, deleting or moving into it) asks
  for its password, as Excel's Unlock Range does, and the password opens
  every range of the sheet under it until the sheet is protected again.
- Tables grow as in Excel: showing a header or totals row moves the cells
  in its way down instead of being refused, Tab from a table's last cell
  adds a row, a paste under or beside a table grows it, and a handle on
  the table's corner resizes it. Formulas, names, conditional formats,
  validation and tables below follow the moving cells, and each is one
  undo step.
- Edit Chart adds and removes series, picks the cells a series reads by
  dragging over the grid (Pick), sets a series' colour and a line's width
  and markers, and gives the axes titles, bounds, a unit, a number format
  and gridlines. A chart from a file is patched where it has these, so
  its other formatting stays.
- Edit Chart changes a chart's colours as Excel's Change Colors does (the
  four colourful palettes and the thirteen monochromatic ones, each
  series and slice without a colour of its own taking the palette's),
  colours a single bar, column or pie slice, edits the secondary value
  axis' title, bounds, unit and format, and takes an axis title read
  from a cell (`=Sheet1!$C$1`). Axis titles read from cells show the
  cell's text, and stay references through edits and a change of kind;
  a new series takes the chart's palette colour.
- Edit Chart has Excel's Chart Styles gallery for the chart's kind
  (Style 1 and on, in Excel's order: 14 for columns, 12 for bars and
  pies, 13 for lines, 10 for areas, 11 for scatter charts). A style
  formats the whole chart as Excel's does, written as Excel writes it:
  fills, lines, effects, text, gridlines, data labels, the legend and
  which axes show; as from Excel's gallery, colours set by hand go and
  the palette stays. zcel draws what the style shows and its lines and
  markers, not its fills and effects.
- Pivot tables refresh with several value fields down the rows or across
  the top, at any place among the fields there, and with any number of
  column fields, as Excel lays them out. A filter can be set to an item in
  the PivotTable Fields dialog, which also says where several values go,
  and Field Settings (in the PivotTable menus) lays out one field: its
  subtotals and where they go, its form, repeated labels, a blank line
  after each item and items with no data.
- Notes and threaded comments can be written over several lines: in the
  note bar Enter breaks the line and Ctrl+Enter (Cmd+Return on a Mac)
  saves the note or posts the comment, as in Excel. Edit Comment can
  step to any comment of yours in a thread, not only the last. Typing `@`
  in a comment offers the workbook's people, and the comment mentions
  the ones picked as Excel does. A note's box stays where the file
  placed it, at its size, when it is shown and when it is saved, and a
  note the file shows all the time is shown so in zcel.
- The argument hint shown while a formula is typed says what the
  function does under its arguments, and `docs/functions.md` lists the
  functions by Excel's categories with the same descriptions. A few
  hints name their arguments as Excel does where they did not (COUNT,
  COUNTA and AVERAGEA take values, ERROR.TYPE an error value).
- On Windows, opening a file from Explorer while zcel is running opens it
  in the running zcel, in its untouched Untitled window if it has one,
  instead of starting another zcel. Starting zcel again with no file
  brings that window forward or opens a new one.
  `ZCEL_SINGLE_INSTANCE=0` starts a separate process.
- Characters of a text cell can be formatted while it is edited, as in
  Excel: with some selected, Bold, Italic, Underline, Strikethrough, the
  font, size and colour (toolbar, Format menu, Ctrl+B, Ctrl+I, Ctrl+U,
  Ctrl+5) and Format Cells (Ctrl+1, its Font tab, with Superscript and
  Subscript) apply to them only; with none selected, to what is typed
  next. Typing continues the run at the caret, editing a cell of rich
  text keeps its runs around the edit, and the cell draws each run in
  its own font while it is edited. On Enter the cell takes its first
  character's font and keeps runs only where they differ, so runs all
  in one font leave plain text in that font, as Excel stores it; the
  edit is one undo step. A number keeps no runs. A formula's entry still
  formats the whole cell.
- AMORDEGRC and AMORLINC, the French depreciation functions, computed
  as Excel computes them on every basis.
- BESSELJ, BESSELY, BESSELI and BESSELK, by the approximations Excel
  uses, so that they give Excel's digits (about eight of them are
  right in both).
- The double-byte text functions ASC, DBCS, PHONETIC, LENB, LEFTB,
  RIGHTB, MIDB, REPLACEB, FINDB and SEARCHB, as Excel computes them
  where no double-byte language is the default.
- BAHTTEXT, which writes an amount in Thai words, and USDOLLAR. The ten
  Thai functions (THAIDIGIT, THAIYEAR, ROUNDBAHTUP and the others) are
  known and give `#VALUE!`, as they do in Excel 365.
- GETPIVOTDATA, in both forms of its arguments: the value a PivotTable
  shows for a value field and items of its fields, `#REF!` where the
  table does not show it, following a refresh. The engine can also write
  the formula for a value of a PivotTable, for picking one while typing.
- FILTERXML, with all of XPath 1.0: the nodes an expression selects from
  XML text, spilled down a column, each read as Excel reads it.
- The functions FACTDOUBLE, MULTINOMIAL, ISO.CEILING, ECMA.CEILING and
  ENCODEURL, each checked against Excel's results. UNICHAR gives `#N/A`
  for the code points Unicode sets aside as noncharacters, as Excel
  does.

- Find and Replace is Excel's dialog. Ctrl+F and Ctrl+H open a dialog
  with the Find and Replace tabs in place of the bar under the formula
  bar, with Excel's labels and access keys, Options (Within, Search,
  Look in, Match case, Match entire cell contents) and a new Find All,
  which lists every match and goes to the one chosen. It stays open
  while the sheet is worked on.
- A Go To dialog on F5 and Ctrl+G, with the names that stand for cells
  and a Reference box. The name box is reached with Alt+F3, as in Excel.
- An Insert Chart dialog, Excel's All Charts page: the chart types zcel
  draws, the subtype of each, and a preview of the chart the selection
  would make. No ribbon control opens it yet.
- The AutoFilter menu is Excel's flyout: the sort items, Filter by Color
  and Text, Number or Date Filters as submenus, the search box, the
  checked list and OK and Cancel, worked from the keyboard (Tab, the
  arrows, Space, the access keys) and read by a screen reader. Custom
  AutoFilter and Top 10 AutoFilter are dialogs with Excel's labels.
- Insert Hyperlink (Ctrl+K) is a dialog with Text to display and
  Address, and Remove Link on a cell that has a link.
- Value Field Settings has Excel's two tabs, Summarize Values By and
  Show Values As, with lists and a combo box in place of rows of
  choices.
- The questions zcel asks in its window are drawn as Excel's message
  box on the dialogs' frame.
- The ribbon's Recommended Charts and the Charts group's launcher open
  the Insert Chart dialog, and Chart Design's Change Chart Type opens it
  as Change Chart Type, changing the selected chart. Field Settings on a
  PivotTable's value opens Value Field Settings.
- Field Settings, Value Field Settings, Grouping, Insert Calculated Field
  and Insert Calculated Item are laid out as Excel's, with its access
  keys.
- A PivotTable with no fields yet is framed and not shaded, and the
  labels of one in compact form are set left, numbers and dates too.
- The Home tab's menus opened by a KeyTip use Excel's letters (Alt, H,
  E, A is Clear All).
- During a cell entry, Clear, Find & Select, Format and Switch Windows
  stay enabled, as in Excel, with their menus narrowed to what Excel
  keeps (Find, Replace, Format Cells on its Font page).

### Changed

- The minimum supported Rust version is 1.89, up from 1.88, for
  calamine 0.39. That release fixes crafted .xls, .xlsb and .ods files
  that made calamine panic or allocate without bound when opened
  (RUSTSEC-2026-0628).
- With calamine 0.39, more formulas in .xls and .xlsb files come through
  as formulas, such as an intersection in an .xlsb file
  (`=SUM(A1:A2 C1:C2)`). A formula in an .xls file that calls a function
  the format cannot name (one newer than it, such as `SEQUENCE`, or an
  add-in's) still opens as the value the file saved for it, and the open
  report says some formulas could not be read, where computing it would
  show `#NAME?`.
- File opens the backstage view where it opened a menu. Office Theme,
  Formula Language and Page Breaks, which that menu's Options submenu
  held, are in File > Options; the search box still lists them, and
  Exit. On macOS the File menu ends with Options in place of Office
  Theme.
- Print Preview is the backstage's Print page, not a view of its own;
  its toolbar's choices are the page's settings.
- F6 stops at a task pane, when one is shown, between the grid and the
  status bar.
- The dialogs are laid out as Excel's, with its labels, its order and
  its access keys (Alt and the underlined letter), and are worked by the
  keyboard throughout: Sort (levels in a list, with Add, Delete and Copy
  Level, Move Up and Down, and Sort Options), Data Validation and Page
  Setup (tab strips; Page Setup has spin boxes, combo boxes and the
  Header and Footer dialogs), Paste Special (Excel's choices in two
  columns), Name Manager with New Name and Edit Name, Row Height and
  Column Width, Calculation Options (the limits are typed), Protect
  Sheet, Protect Structure and Windows, Allow Users to Edit Ranges,
  Create Table and Resize Table, Text Import, the sparkline dialogs and
  Edit Chart. What Excel offers and zcel does not is shown disabled, as
  Excel shows what is unavailable.
- The table styles, the sparkline styles, the chart types and the chart
  palettes are galleries the arrow keys move in and Space chooses from.
- The conditional formatting rules are managed in a dialog laid out as
  Excel's Conditional Formatting Rules Manager, in place of a panel at
  the right: a list of the rules with Edit Rule, Delete Rule, Move Up
  and Move Down for the selected one.
- Sorting on a cell colour is chosen in the Sort dialog (Sort On, Cell
  Color), and a level can be copied or moved.
- Page Setup's first page number shows Auto when none is set.
- The ribbon replaces the toolbar on every platform and the in-window
  menu bar on Windows and Linux; macOS keeps its menu bar. Every command
  of the menus is on a tab, in a control's menu, in the File menu, on a
  context menu or a shortcut. Alt with a letter no longer opens a menu
  of the menu bar. Setting `ZCEL_MENU_BAR` still draws the menu bar,
  with its keys, above the ribbon.
- The formula bar, the sheet tabs and the status bar are drawn to
  Excel's sizes: the formula bar as three rounded boxes (the name box,
  the Cancel, Enter and Insert Function buttons, the formula), the
  active sheet tab white over a green underline with the tab scroll
  buttons always at the left, and the zoom slider with 100% at its
  middle.
- In the dark theme, red text (errors, warnings in dialogs and the
  status bar) is a little lighter, `#DE6D77`, so that it reads at 4.5
  to 1 on the dark surfaces.
- The grid has Excel's sizes. A column is counted in the widest digit of
  the workbook's default font at its own size and a row is as tall as a
  line of that font, so a new sheet has cells of 64 by 20 pixels (they
  were about 70 by 24), a workbook in another default font has the rows
  and columns Excel gives it, and a width or height from a file shows
  at the pixels Excel shows it at. Text is drawn at its size in points
  (11 points are 14.67 pixels, not 14) two pixels from the cell's edge,
  in the workbook's default font, or in Calibri, Carlito or an Arial
  when that font is not installed. The column headers are a row high and
  the row headers as wide as the row numbers on screen need. The Row
  Height and Column Width dialogs count in the workbook's font.
- The selection is drawn as Excel draws it: a border around the whole
  selected range, on and just outside its gridlines, a grey fill over
  the selected cells but the active one, and the fill handle on the
  border's corner, easier to take hold of than it looks. The headers of
  selected rows and columns carry the selection's green on their edge.
  Gridlines, header lines and the line of frozen panes are one device
  pixel on any screen, and what was copied is outlined in dashes.
- Scroll bars are 17 pixels wide beside the cells, no longer over them,
  with a track, a rounded thumb and an arrow button at each end that
  scrolls one row or column, and again and again while held, as in
  Excel; holding the track pages until the thumb reaches the pointer.
  The horizontal bar is in the sheet-tab bar, right of the tabs, as in
  Excel, and the cells have its room back; a grip between the tabs and
  the bar drags to give either more room. Panes side by side each have
  their own bar there.
- Filter buttons and the dropdown of a validation list are drawn as
  Excel draws them, a light square with a grey arrow (a funnel when the
  column is filtered), in the dark theme too, and a screen reader names
  them as buttons. A note's mark is Excel's red corner triangle and a
  comment's its purple flag; a note stays yellow with black text in the
  dark theme. A spilled array has Excel's thin blue border with a soft
  shadow, and the ranges of a formula being edited take Excel's seven
  colours, tinted, with small squares on their corners.
- A sheet whose file sets its own default column width (Excel for Mac
  always does, Excel for Windows once Standard Width is set) shows its
  columns at that width, and keeps it on save.
- The window has a new look, drawn from the Fluent design tokens of
  `docs/design.md`. The accent is Excel's green in place of the blue:
  the selection's border and the fill handle are `#217346`, selected
  cells are shaded grey over their own fills instead of tinted blue, and
  ticked boxes are green. The bars, headers and sheet-tab bar take
  Fluent's neutral greys, the toolbar is a lighter surface above them,
  and menus, dropdowns and dialogs have Fluent's borders, corner radii
  and shadows. Interface text is Segoe UI at 12 px on Windows (the
  system's interface font on macOS; Selawik, Inter, Noto Sans, Cantarell
  or DejaVu Sans on Linux, whichever is installed first), with the
  status bar at 11 px and sheet tabs at 14 px. In the dark appearance
  the sheet and the active sheet tab stay white with black text, as in
  Excel's Black theme, where the cells used to darken with the window.
  The sizes of rows, columns, bars and cell text are as they were.
- On Windows and Linux zcel asks its questions (save before closing,
  reload a changed file, the alert for invalid data and the rest) in a
  box of its own inside the window instead of the system's. A screen
  reader finds its buttons as buttons, and it takes the keyboard as it
  appears: Tab, Shift+Tab and the arrows move between the buttons, Space
  and Enter press the focused one, Escape answers Cancel. macOS keeps
  its own alert.
- The status bar's statistics picker shows its ticks in a column of
  their own, as checked menu items.
- Find and Replace read and write formulas in the formula language, as
  the formula bar shows them (`SUMME(` and `1,5` in German), and find
  error values in what cells show in it. The items of a list typed into
  the data validation dialog are split by the language's list separator
  (`Ja;Nej` in Swedish), as Excel shows them there; files keep commas.
- Dates written year first (`2024-03-15`) in a CSV file are shown as
  `3/15/2024`, as Excel shows them, instead of as written.
- The Data Bars menu adds Excel's bar (automatic ends, the whole width,
  a bordered gradient, red negative bars and an axis) rather than Excel
  2007's. Bars from Excel 2007 files are drawn without an axis, as Excel
  draws them, and a bar's automatic ends and direction are kept through a
  save.
- A filled column's formulas share one parsed formula: each copy keeps
  only its place and its result, so a formula costs about 150 bytes
  however long it is (400 to 1,900 bytes before), and a column of them
  is one entry in the dependency index rather than one per reference per
  cell. Files zcel saves write such columns as shared formulas, as Excel
  does (unless the formula names a sheet, which Excel refuses there),
  and a file's shared formulas load as one.
- Filled formulas that use defined names, LET, LAMBDA, table references
  (`[@Q1]` reading each copy's own row) or runs of sheets share one
  parsed formula too, at about 320 bytes a formula rather than 420 to
  650, and copies are calculated from the shared formula without making
  their own. Copies across a row and over a block are saved as shared
  formulas, as Excel writes a range filled right and down, and so are
  copies using defined names; those naming a sheet or a table are still
  written out in full, as Excel 365 refuses them as shared formulas.
- CI fails when line coverage of `zcel_core` and `zcel_io` falls below
  93% (93.73% when the threshold was set), and the coverage job moved to
  the Windows runner. The release workflow runs a nightly dry run on
  `main` when it has changed in the last day; it never publishes.

### Removed

- The toolbar and View > Toolbar. View > Collapse the Ribbon (Ctrl+F1)
  is in its place in the menu bar.

### Fixed

- A chart title that Excel shows as "Chart Title", before anything is
  typed in it, is shown so, and text typed in a title of a chart in a
  style keeps the title's look.
- A scatter chart's horizontal axis covers its x values. It was scaled
  as if they were 1, 2, 3 and so on unless the chart had a trendline or
  error bars, which put larger ones outside the plot.
- Subtotal on long lists: 20,000 rows in 2,000 groups took 19 seconds
  and now take less than a tenth of one. Undo, Replace current
  subtotals and Remove All are faster too.
- A menu opened by its KeyTip lit a first item that was greyed; it
  lights the first that can run.
- Running zcel's tests no longer fills the recent files of the person
  running them, or reads their settings and recovery copies.
- What you type into a cell is read as Excel reads it: fractions
  (`3 1/2`), times such as `12 PM` and `25:00:00`, amounts in parentheses
  (`(5)`, `($5)`), euro amounts, dates with a month's name
  (`15-Jan-2024`, `January 15, 2024`, `Jan 2024`) or without a year
  (`1/15`), and `2/29/1900`. Each gets the number format Excel gives it,
  so a date typed as `2024-01-15` now shows as `1/15/2024`. Numbers out of
  Excel's range (`1E308`, `1E-320`) stay text. VALUE, DATEVALUE,
  TIMEVALUE, NUMBERVALUE, FILTERXML, criteria and text used in arithmetic
  follow, each with Excel's own differences.
- The formula bar and F2 show a constant as Excel does: `5%`,
  `1/15/2024`, `3:00:00 PM`, and the plain number for `$5` or `007`.
- A number joined to text or taken by a text function is written in full
  as Excel writes it: `=1.5E-10&""` is `0.00000000015`. TEXT with
  `"General"` shows at most eleven characters, as Excel's does. A CSV file
  still gets all fifteen digits of a plain number, where Excel writes the
  eleven characters.
- TEXTSPLIT returns text, as in Excel, not numbers.
- Paste brings the conditional formats of the copied cells and the
  formats of blank ones, and Transpose turns each reference, rule and
  validation as Excel does (`=B9` in B2 read the wrong cell). An operation
  of Paste Special makes a formula where either side is one
  (`=9+(A1*2)`), counts a blank as 0 and leaves text alone. Text pasted
  from another application no longer clears the cells' formats.
- Sorting cells that hold a data table's results says why it cannot.
- A screen reader is told of one focus at a time: one part of the
  window (the question box, a dialog, the backstage view, a menu, a
  task pane, the search box, the Name Box, the ribbon, the title bar,
  the formula bar or the grid) owns the keyboard in each frame, and
  only it may claim the reader's focus. Debug builds no longer panic
  with two claims after a title-bar button under the backstage view, a
  click on the grid behind PivotTable Fields, a pane's ring after a
  click on a cell or a sheet tab, a SetFocus on a pane's control while
  the grid had the keys, a SetFocus on the window under a dialog, or a
  menu closing over the backstage view. A press of a control behind a
  dialog now waits, as one behind the backstage view did.
- A crash no longer loses unsaved work: each window's changes, as last
  drawn, are written to its recovery copy before the process ends
  (with AutoRecover on), and the next launch opens them.
- A file a window has open is not opened a second time through Browse,
  the Open dialog, the command line, Explorer or a drop, however its
  path is spelt (case, `.` and `..`, a mapped drive or its UNC path, a
  symbolic link): the window comes forward, and asks, as Excel does,
  before reading the file again over unsaved changes.
- Save As names a file `foo.xlsx` for `foo.`, where it wrote
  `foo..xlsx`, and refuses a path longer than Excel saves to (255
  characters) rather than writing it. Ctrl+S in the backstage view
  saves and closes the view, as Excel does.
- zcel no longer comes close to running out of stack while drawing its
  first frame on Windows (a debug build used 864 KB of 1 MB); the main
  thread now has 8 MB, as on macOS and Linux.
- The ribbon is laid out once per tab and width rather than four times a
  frame.
- Something pasted, or brought back by Undo or Redo, no longer selects
  its contextual tab; Excel stays on the tab it was on.
- The KeyTips go away when another window takes the keyboard or a dialog
  opens over them; before, they stayed and swallowed the dialog's keys.
  Alt in Find and Replace no longer shows them.
- Borders' button did nothing until a border was chosen from its menu,
  and then still nothing; it now applies the border last chosen and is
  disabled before.
- Calculation Options keeps Maximum Iterations and Maximum Change
  enabled while iteration is off, as Excel does.
- Protect Sheet's list of allowances scrolls to the checkbox the
  keyboard reaches.
- Edit Chart's Monochromatic palettes stand in the rows that Up and Down
  move by.
- Sparkline Options scrolls where the window is too short for it, so OK
  and Cancel stay in reach.
- `CELL("prefix")` gives `\` for Fill-aligned text only, `^` for text
  centred across a selection too, `'` for justified and distributed
  text, and nothing for text a formula made, as Excel does.
- DOLLAR and FIXED write zeros past a number's fifteenth digit, as
  Excel does, and give `#VALUE!` for a result longer than 255
  characters. `DOLLAR(n,)` has no decimals, and a negative amount that
  rounds to zero is still in parentheses.
- YEARFRAC on basis 0 counts from the end of a February to a 31st as
  Excel does (31 days from 28 February to 31 March, not 30).
- A `settings.txt` edited by hand keeps its settings: a byte that is no
  UTF-8 (a comment saved in the system's code page) made zcel read the
  file as empty, and the next setting chosen wrote it again with that
  one line; a byte order mark hid the first setting and made it twice.
- Turning AutoRecover off writes no further recovery copy; one more was
  written at the end of the interval already running.
- A file of the backstage's recent list that a window has open brings
  that window forward rather than opening a second copy of the file.
- Save As from a macro-enabled workbook to a type without macros asks
  before it leaves them behind, as Excel does. Save on the Save As page
  waits while the workbook is being read or saved, and its messages are
  read by a screen reader.
- F12 is Save As.
- The keyboard stays where the screen shows it: with the backstage view
  after a button of the title bar, with PivotTable Fields after a click
  on the grid behind it, and in a task pane a screen reader moves into.
  Back and Escape wait while Page Setup, opened from the Print page, is
  over the view. Debug builds stopped on some of these ("active
  descendant claimed by multiple nodes").
- A run of characters with an accounting underline keeps it as the
  run's own underline: it was read as a plain single or double one with
  the file's kind held aside, so taking the underline off, or changing
  it, did not last through a save.
- A named cell style with a number format of its own keeps that format
  when the workbook is saved into its file, whichever numbers the file
  and the save give their formats (found by the format's code where the
  styles are carried over, not repaired afterwards).
- A cell keeps its named style (Good, Heading 1, one of your own)
  through a load and save, with the formatting changed over it; it was
  saved in the Normal style with the look as direct formatting, so
  Excel's Cell Styles no longer showed or changed it.
- Center Across Selection, Fill alignment, reading order, accounting
  underlines, superscript and subscript on a whole cell and gradient
  fills are saved as they were; a save made them Center, General, no
  order, plain underlines, level text and no fill.
- A cell that is a checkbox in Excel (Insert > Checkbox) is still one
  after a save; it became a plain TRUE or FALSE.
- Number formats that are General with a prefix, such as
  `[DBNum1][$-411]General` (East Asian numerals) and `[$-412]General`,
  are saved; the cells became General.
- The cells' context menu's Format submenu started with a separator
  line.
- A click outside a dialog, on the grid or the title bar, closed it;
  dialogs are modal now, as Excel's are.
- Enter presses the button a dialog draws as its default in every
  dialog; in some it pressed none, or a different one.
- OK in Format Cells with nothing changed rewrote a euro accounting
  format without its trailing space; it now changes nothing and adds no
  undo step. The Sample of an empty cell is empty, as in Excel, and a
  merge the dialog cannot do is reported instead of dropped.
- Number formats show as Excel shows them: the Phone Number format of
  0 is `-`, a condition drops a number's sign only when it takes
  negative numbers alone (`[<=100]0` of -5 is `-5`), a lone condition
  that does not hold shows the number as General, the system's long
  date (`[$-F800]`) and time show in the system's pattern, and language
  tags written by name (`[$€-de-DE]`) are read.
- A dialog could be dragged, or open, over zcel's title bar; it stays
  below it now. In a low window a dialog scrolls, so its OK and Cancel
  can be reached.
- A screen reader's press on Save, Undo, Redo, a ribbon control or the
  status bar ran while a dialog or a question was open; it waits now,
  as a click does.
- Ctrl+Z and Ctrl+Y typed in the find, link and note bars or a tab
  being renamed undid or redid the sheet behind; they do nothing there
  now.
- A click in a pane right of a split selects the cell under the pointer;
  it selected one a few columns to the right.
- Pressing just right of a column header's edge (or just below a row
  header's) resizes the line before it without also selecting the next
  one, and a column too narrow for its letters no longer shows them
  spilling over its neighbours.
- The row headers widen in time for a four-digit row number that comes
  into view below hidden rows, and no longer widen a row early below
  frozen rows.
- The Comment bar's label reads "Comment" on one line.
- A screen reader's Restore on the title bar restores a maximized
  window on Windows; it did nothing.
- Save on the title bar is greyed while a cell is being edited, as in
  Excel; it saved the workbook without the entry being typed.
- Ctrl+Z and Ctrl+Y in the search box or the name box no longer undo
  or redo the last change to the sheet.
- With the system's title bar (`ZCEL_SYSTEM_TITLE_BAR`, or Linux where
  the compositor draws it), the search box can no longer be clicked
  through an open dialog.
- A workbook of hundreds of sheets no longer measures every sheet's tab
  each time the window is drawn.
- Two pivot tables reading the same data (one pivot cache) stay
  together: a group made, dates or numbers grouped or ungrouped, or a
  calculated field or item added in one is put in the other as well, as
  Excel does, in the same undo step. Saved, such a file opened in Excel
  only after repair, or not at all.
- A pivot table's format on a field (a bold group label) stays on it
  when fields before it are taken away, ungrouping dates for one; it
  was dropped, or saved naming the wrong field so that Excel would not
  open the file.
- A pick from Formulas > Formula Language is marked in the menu of the
  window it was made in at once; it was marked only in the other
  windows until something rebuilt the menus.
- The toolbar's Font box shows the workbook's font by name ("Calibri")
  for a cell with no font of its own, where it said "Default".
- A screen reader can open a submenu (Format > Row, Edit > Chart): the
  row said it could expand and then did not answer.
- PivotTable Value Field Settings lists "Count Numbers" under that name;
  it was a second "Count". With a screen reader attached, the two, and
  the Pick buttons of Edit Chart, were told apart by nothing.
- Opening a file keeps the formula language in force: the formula bar
  showed the file's formulas in English until the language was picked
  again.
- Changing the notes of a sheet whose notes' drawing is not well-formed
  XML, as Excel 2007 and 2010 write it with unclosed `<br>` tags, keeps
  the form controls and other shapes in it as they were, instead of
  dropping them without a word. A drawing that cannot be read at all
  makes the save fail with a message, leaving the file as it was.
- A pivot table's date field left ungrouped shows its dates after a
  refresh, in its column's date format as in Excel, instead of serial
  numbers.
- Rich text read from a file whose runs follow its theme's font keeps
  its font when saved as a new file, instead of turning to Calibri in
  Excel.
- Format > Row > Height… and Format > Column > Width… (and Row Height…
  and Column Width… on the header menus) set the selected lines' size in
  Excel's units, points and characters, as one undo step: blank when the
  lines differ, 0 hides them, Excel's limits (409 points, 255
  characters) and messages.
- Sheet > Allow Edit Ranges… lists the sheet's editable ranges, whether
  each has a password and which have been unlocked, and adds, changes
  and deletes them (not while the sheet is protected, as in Excel),
  with passwords kept under the spun SHA-512 hash Excel writes.
- The filter menu filters by cell colour, font colour and conditional
  format icon (Filter by Color), listing what the column shows in
  Excel's order, and Custom Filter… opens a Custom Autofilter dialog of
  Excel's shape: two conditions from Excel's twelve operators, And or
  Or, and its hint on wildcards.
- A colour filter sees a conditional format's fill and font colour, as
  Excel's does, and a filter by colour read from Excel's file names
  Excel's colour: zcel read the white behind it, and a font colour as
  none. Colour filters are written as Excel writes them.
- Chart colours shaded or tinted from the theme (Excel's monochromatic
  palettes) draw as Excel draws them, mixed in linear light; they came
  out too dark. An axis title added to a chart from a file is written in
  Excel's default style, so Excel no longer reads the chart as having
  no style or palette.
- A chart made in zcel, or given another kind, is written in its style
  (the first of its kind's gallery for a new one) with the style and
  colours parts Excel writes beside a chart, so Excel reports its style
  and palette rather than 2. A new scatter chart has gridlines both ways
  and a new area chart shows blank cells as zero, as Excel's do.
- A new book is written in the Office 2013 - 2022 theme zcel draws it
  in, rather than Office 2007's, so the theme colours of cells, tables,
  sparklines and charts open in Excel as zcel showed them. A file's own
  theme is kept.

- A workbook's default font (the Normal style's) is kept when it is
  saved: a book in Arial 10, Aptos Narrow or Meiryo no longer saves with
  Calibri 11, bold and other styled cells stay in its family and size,
  and the sheets' default row height is left to the font as Excel leaves
  it. Cells without a font of their own draw and print in it. New books
  are still Calibri 11.
- Charts follow the cells they read when the cells are cut and pasted,
  dragged, or moved by Insert and Delete Cells, as Excel's do, onto
  another sheet too; a range whose cells are all pasted over or deleted,
  or that is on a deleted sheet, becomes `#REF!` as in Excel, and comes
  back when the deletion is undone. The values a chart part caches
  beside a changed range are written afresh from the cells, so a file
  no longer shows the old ones until Excel redraws the chart.
- Insert Cells and Delete Cells (Sheet menu and the cell menu, all four
  directions) move what follows the cells as Excel does: formulas and
  defined names reading them move, grow or shrink, and those reading
  deleted cells become `#REF!` (`Data!#REF!` on another sheet) instead of
  reading the cells that moved in; conditional formats, validation and
  editable ranges move, grow, shrink or split, a rule whose cells no
  longer read alike becoming two; merged cells and tables in the moving
  cells move, tables grow or shrink, a deletion inside a table takes in
  its columns (or rows) and Shift Right inside one adds columns. A table
  or merged cell across the moving cells' edge refuses it, and so does a
  protected sheet. A table's new header, totals or data row now splits
  validation around the new cells as it did conditional formats.
- Validation over several ranges is read and written relative to the
  top-left corner of its cells, as Excel writes it, not to its first
  range's first cell.
- Lookups compare numbers exactly, as Excel does, so MATCH, VLOOKUP,
  XLOOKUP and their kin no longer find `0.1+0.2` when asked for `0.3`
  (COUNTIF and the other criteria still count them equal, as Excel
  does).
- `VLOOKUP(x, A:B, 2, TRUE)` and the other approximate lookups over
  ranges with empty cells, whole columns among them, pass over the empty
  cells as Excel does instead of giving `#N/A`, and XLOOKUP's and
  XMATCH's binary search treats them as Excel does.
- A nearest match in XLOOKUP or XMATCH that finds nothing of its kind on
  the near side takes the closest value of the next kind (numbers, text,
  booleans), as in Excel.
- GROUPBY and PIVOTBY over large ranges recalculate several times faster:
  the groups are kept between calculations and shared by formulas over
  the same fields, until a cell in those fields changes.
- GROUPBY and PIVOTBY headers match Excel's: headers found in the data
  are no longer shown unless asked for, several column fields' names
  share one cell ("Year, Category") over the first group, past totals
  shown first, and made-up names read "Column Field 1".
- Where a protected sheet lets only unlocked cells be selected, the arrow
  keys, Tab, Enter and Home go from one unlocked cell to the next as in
  Excel, instead of stopping at locked ones; Ctrl+arrows and Shift no
  longer move or extend the selection there.
- A protected sheet's editable ranges move, grow and shrink with inserted
  and deleted rows and columns as Excel's do, and go when all their cells
  are deleted.
- On a protected sheet, resizing rows or columns, dragging pictures and
  charts, and moving locked cells are refused when the drag starts,
  rather than snapping back when it ends.
- Insert > Sparklines > Options… sets a sparkline group's kind, points
  and their colours, line weight, value axis, date range, and empty and
  hidden cells. A group with a date range spaces its points by date, as
  Excel does.
- Date Filters offers Equals, Before, After and Between, Next and Last
  Quarter, Next Year, and every quarter and month of any year.
- Wrapped rich text draws each run in its own size and raises or lowers
  super- and subscripts, and a run larger than the cell's font, or
  raised or lowered, makes its row taller, as in Excel.
- AutoFilter conditions hide the rows Excel hides: numbers and text no
  longer match each other's conditions, `~` escapes a wildcard, "does not
  equal" nothing shows the cells that are not empty, and Top N percent
  rounds down. Conditions are saved as Excel writes them, with the
  cut-off, average or dates they came to.
- Rows fitted to wrapped text or a larger font are as tall as their
  lines, as in Excel, not 3 points taller, and the first line of wrapped
  text is no longer cut off.
- Excel now shows the sparklines zcel writes. It passed over every one
  before, because zcel spelt the extension's name in other capitals.
- Sparklines without a date range place each point in the middle of its
  slot, as Excel does, and right to left keeps the first and last points
  on the first and last values.

- Saving a sheet whose notes or threaded comments changed no longer drops
  the pictures in its header or footer.
- A copied sheet takes its charts and shapes along, not only its
  pictures, and its charts and sparklines read the copy where they read
  the original, as in Excel. Deleting a sheet no longer leaves its
  drawing and charts in the saved file.
- Notes and threaded comments are no longer left behind by copy, cut and
  paste or by sorting, nor sparklines by copy, cut and paste or fills:
  they come with their cells as in Excel, sparkline ranges shifting as a
  copied formula's references do, and each undoes in one step.
- Hyperlinks are no longer left behind by sorting, copy, cut and paste,
  fills or Insert and Delete Cells: they move with their cells as Excel
  moves them, and each undoes in one step. Delete (Clear Contents) now
  takes the links of the cells it clears, as in Excel, and a paste on a
  protected sheet that does not allow inserting hyperlinks brings the
  cells without their links instead of being refused.
- A chart made in zcel and edited between two saves no longer leaves its
  old chart part in the file, and a deleted chart takes its part, style
  and colours with it.
- The formulas of a copied sheet recalculate when the copy's own cells
  change; they were linked to the cells of the sheet they were copied
  from.
- `DELTA(5)` takes its second argument as 0, as Excel does, instead of
  being refused for having too few arguments.
- Formulas zcel cannot calculate and keeps from the file (range chains
  such as `SUM(A2:B3:C4)`, `Sheet1!A2:Sheet1!B3`, another workbook's whole
  columns, tables or sheets the book lacks) have their references
  rewritten as Excel rewrites them when a sheet is renamed or deleted,
  rows or columns are inserted or deleted, cells are inserted, deleted,
  cut and pasted or dragged. Copying, pasting or filling one makes a kept
  formula with its references shifted, showing `#N/A` until Excel
  recalculates it, where before it pasted as text; a cut and paste no
  longer turns kept formulas into text.
- A pivot table whose fields were rearranged in zcel keeps its value
  fields' number formats, its fields' and items' captions, its fields'
  other settings and every row and column item in the saved file, so
  zcel shows the whole table on reopening rather than a single line. A
  refresh shows the captions and number formats as Excel does, and a
  field caption no longer stops the table refreshing. A filter set to a
  value of a column of numbers no table had used is saved set, as Excel
  saves it, instead of letting every item through.
- Formatting Excel applied to parts of a pivot table (its formats,
  conditional formats and pivot chart formats) is kept when zcel
  rearranges and refreshes the table, and dropped only where Excel drops
  it, with the field or value field it is on; a refresh puts each format
  and each conditional format's rule on the cells it covers in the new
  layout, as Excel does, and undoes with the refresh. A saved book whose
  pivot table had conditional formats no longer needs repair in Excel
  (the rules lost their link to the table). A table's own captions for
  its grand totals and its "Row Labels" and "Column Labels" headings are
  shown in place of Excel's defaults.

### Security

- Crafted .xls, .xlsb and .ods files could make zcel panic, or
  allocate memory without bound, when opened: calamine, which reads
  those formats, is updated to 0.39 (RUSTSEC-2026-0628).

## [0.1.0] - 2026-11-14

### Added

- Linux packages. The release now carries an AppImage
  (`just appimage`), and the Linux tarball holds an `install.sh` that puts
  zcel, its desktop entry, icons and AppStream metadata under `~/.local`
  (or any `--prefix`), adding zcel to the application menu and to "Open
  With" for xlsx, xlsm, xls, xlsb, ods, csv and tsv without taking over
  any default. `--uninstall` removes them again. A Nix package
  (`nix-build`, `nix/package.nix`) installs the same files.
- On Linux, zcel's windows carry the app id `org.zcel.zcel`, so docks and
  task switchers show them under zcel's desktop entry and icon.
- Documentation in `docs/`: the supported functions and the keyboard
  shortcuts (both generated from the code), the known limitations,
  including what can be lost on save, and an architecture overview. The
  README shows a screenshot.
- An issue form for files that open or save wrongly.
- GROUPBY and PIVOTBY, which summarise data by groups in a formula, with
  totals, subtotals, sorting, filtering and any built-in or LAMBDA
  aggregator, and the PERCENTOF function they use for shares of a total.
- The odd-period bond functions ODDFPRICE, ODDFYIELD, ODDLPRICE and
  ODDLYIELD, on the five day-count bases, matching what Excel computes
  where it departs from its documentation (month-end schedules, bases 2
  and 3, first coupons off maturity's schedule).
- Locale-aware formula entry: formulas are shown and typed with the
  formula language's decimal comma, `;` argument separator, array
  separators and localised function names, TRUE/FALSE and error values
  (German, French, Spanish, Italian, Dutch, Portuguese), while cells and
  saved files keep the en-US form. Formulas > Formula Language chooses
  the language, which defaults to the system's; `ZCEL_FORMULA_LOCALE`
  overrides it.
- Threaded comments can be started, replied to, edited, resolved,
  reopened and deleted from the Edit and cell menus, each undoable, and
  are saved with Excel's placeholder notes and persons part. Clear All
  removes threads too.
- Charts can be made and edited. Edit > Chart and the toolbar's Chart
  dropdown make a column, bar, line, pie, scatter or area chart of the
  selection, and Edit Chart changes a chart's kind, title, legend and
  series ranges, with undo. New charts are saved into xlsx; an edited
  chart keeps the formatting zcel does not model, except in the plot area
  when its kind is changed.
- Pivot tables are refreshed in the outline and tabular forms as well as
  the compact one, with subtotals at the top or bottom of each group,
  repeated item labels, blank lines and field-name headers. Report
  Layout, Subtotals and Grand Totals commands in the PivotTable menu and
  the cell menu switch them, each undoable, and a save writes the new
  layout into the table's own definition.

### Fixed

- Notes added, changed or removed on a sheet with threaded comments were
  lost on save, and plain notes beside threads were not read.
- Saved formulas that mixed REGEX functions with other newer functions
  left the others without the `_xlfn.` prefix, so Excel showed `#NAME?`;
  TRIMRANGE was never prefixed. Every newer function is now prefixed.

- On Windows and Linux, Ctrl+V opened the Paste Special dialog instead of
  pasting. Paste Special is Ctrl+Alt+V there, and Cmd+Ctrl+V or
  Cmd+Alt+V on macOS.

## [0.1.0-rc.1] - 2026-11-12

The first release candidate: everything to date.

### Added

**Grid and editing**

- An editable grid with Excel's editing modes, a formula bar, point mode
  for picking references with the arrow keys or the mouse, and undo and
  redo of every edit (100 steps, including sheet, pane and style changes).
- A cell editor with text selection, word and line moves, mouse caret
  placement, Alt+Enter line breaks, a multi-line formula bar and
  input-method text in the cell and every field.
- Formula aids: coloured references, pointing at other sheets, function
  completion with an argument hint, F4 to cycle absolute and relative
  references, and column AutoComplete.
- Copy, cut and paste with references adjusted, a rich clipboard shared
  across windows, and Paste Special (values, formats, operations, column
  widths); cut moves the references to the cells it moves.
- Fill down and right, the fill handle (double-click to fill to the end of
  the data, Ctrl and list series), and drag and drop of selections to move
  or copy them.
- Insert and delete rows, columns and cells (with shift right or down),
  multiple sheets with cross-sheet formulas, and find and replace.
- Keyboard shortcuts that follow the platform (Cmd on macOS, Ctrl
  elsewhere), including Ctrl+Enter, Ctrl+;, Shift/Ctrl+Space, Ctrl+End,
  Ctrl+Shift+1 to 6 and the Clear commands.
- Column resizing, row heights (dragged, auto-fitted, undoable), hidden
  rows and columns with header markers, and per-sheet gridline and Show
  Formulas toggles.
- Text overflow into empty neighbours as Excel does it, for left, right
  and centred text.
- Merged cells (Merge & Center, Merge Across, Merge Cells, Unmerge) that
  selection, navigation, copy and paste treat as one cell.
- Hyperlinks inserted from a link bar and followed with Cmd+click, and cell
  notes shown on hover and editable.
- Freeze panes, split panes that scroll on their own, and several windows
  on one workbook, each with its own view, sharing the book and its undo
  history.
- Sheet tabs that scroll, reorder by dragging, take colours, and can be
  duplicated and hidden; zoom from 25% to 400% with keys, the wheel and a
  status-bar slider; status-bar statistics with a picker.

**Formulas and calculation**

- A formula engine with dependency-tracked, incremental recalculation;
  volatile functions (NOW, TODAY, RAND, OFFSET, INDIRECT), with the cells
  OFFSET and INDIRECT reach tracked as dependencies.
- Dynamic arrays: array constants and arithmetic, formulas that spill (with
  `#SPILL!` when blocked) and spill references such as `A1#`.
- Every reference form: whole columns and rows, 3D sheet spans, unions,
  intersections, sheet-qualified and relative defined names, computed range
  ends, the `@` operator, structured references into tables and external
  workbook references read from the file's caches.
- Legacy formulas keep their meaning with implicit intersection, and
  Ctrl+Shift+Enter array formulas keep their shape.
- Excel's calculation semantics: 15-digit equality and near-zero snapping,
  the 1900 leap day, the 1904 date system, text coerced to numbers, and
  Excel's criteria and binary-search lookup rules.
- Circular references show 0 with a status-bar warning or iterate to a
  settled value; manual calculation with F9.
- LET and LAMBDA, with named lambdas, optional parameters, MAP, REDUCE,
  SCAN, BYROW, BYCOL and MAKEARRAY.

**Functions**

- Some 500 worksheet functions, checked against values Excel computed:
  lookup and reference, logical, text, maths, date and time, information
  and statistics.
- Dynamic array and array-shaping functions: FILTER, SORT, SORTBY, UNIQUE,
  SEQUENCE, RANDARRAY, TRANSPOSE, TEXTSPLIT, VSTACK, HSTACK, TAKE, DROP,
  CHOOSEROWS, CHOOSECOLS, EXPAND, TOCOL, TOROW, WRAPROWS, WRAPCOLS and
  TRIMRANGE.
- SUBTOTAL and AGGREGATE over hidden rows, matrix functions, combinatorics,
  number bases and least-squares regression (LINEST, LOGEST, TREND, GROWTH
  and others).
- Database functions, financial functions including bonds and securities,
  engineering functions and the probability distributions.
- REGEXTEST, REGEXEXTRACT and REGEXREPLACE; CELL and INFO; HYPERLINK.

**Data tools**

- Sort with a multi-key dialog (header detection, case sensitivity, sort by
  colour); sorting moves styles, rich text and validation with their rows.
- AutoFilter with value lists, a search box, number, text and date
  conditions, top-N, dynamic, colour and icon filters.
- Data validation for whole numbers, decimals, lists (with a dropdown),
  dates, times, text lengths and custom formulas, with input messages and
  Stop, Warning and Information alerts.
- Conditional formatting: value, text, formula, top/bottom, average,
  duplicate, blank, error and date rules, colour scales, data bars and icon
  sets, with a rule manager that adds, edits and clears rules.
- Defined names (book-wide and per sheet), an editable name box with a
  dropdown, and a Name Manager dialog.

**Formatting**

- Cell styles: font family and size, bold, italic, single and double
  underline, strikethrough, font and fill colours, pattern fills, borders
  (including diagonal), alignment (including justified and distributed),
  wrap text, indent, rotation and shrink-to-fit.
- A tabbed Format Cells dialog with custom formats, a colour palette,
  per-side borders and protection flags, and a formatting toolbar above
  the formula bar.
- Number formats and date serials, with every built-in format id,
  fractions, conditional sections, colours, fill, interleaved literals,
  engineering notation and localised format names.
- Rich text runs inside a cell, drawn in the grid and in print and carried
  by copy, fill and sort (editing runs in the cell editor is not yet
  possible).
- Light and dark themes following the system appearance.

**Tables and pivot tables**

- Tables drawn in their 60 built-in or the file's own styles, with filter
  buttons and totals rows, created and edited from a Table menu (Cmd+T):
  header and totals toggles, banding, a style gallery, resize, rename,
  convert to range, and growth when typing beside or under a table.
- Pivot tables in the compact layout: drawn in Excel's 84 pivot styles,
  refreshed from their data as Excel lays them out, rearranged and created
  from a Fields dialog, and written so that Excel rebuilds them on opening.
  Other layouts and calculated or grouped fields are kept but cannot be
  refreshed.

**Charts, pictures and sparklines**

- Column, bar, line, area, pie, doughnut and scatter charts drawn from the
  cells they read, following edits to those cells and to rows, columns and
  sheet names. Charts cannot yet be created or edited in zcel.
- Pictures drawn at their anchors, selected, moved, resized, inserted (from
  the menu, by dropping an image file or from the clipboard) and deleted;
  PNG, JPEG, GIF, BMP, TIFF, WebP and SVG are drawn.
- Line, column and win/loss sparklines drawn in their cells, kept current
  with edits, and inserted and cleared from the Edit menu.

**Printing and PDF**

- A Page Setup dialog (page, margins, header and footer, sheet), print
  areas, title rows and columns, and manual page breaks.
- Pagination that matches Excel's breaks, a print preview, printing through
  the system, and PDF export with embedded font subsets; tables, pictures,
  charts, sparklines, data bars, icon sets and rotated text all print.
- Printing the selection, the sheet or the whole workbook, and View > Page
  Breaks to show where pages break.

**Protection**

- Sheet and workbook protection read, written and enforced for every
  change, with Protect and Unprotect commands whose passwords are hashed
  and checked as Excel does it.
- Encrypted (password-protected) workbooks are refused with a message
  saying so.

**Files**

- Open and save xlsx, xlsm (macros kept) and CSV; open .xls, .xlsb and .ods
  read-only; delimited text with detected delimiters and encodings, and
  export without formula injection.
- Saving writes into the package the file was loaded from, so charts,
  macros, comments and everything else zcel does not model stay as they
  were; formulas zcel cannot parse are kept with their cached values.
- A load report saying what zcel holds but does not show and what it did
  not understand, instead of losing it in silence.
- Round-tripping of theme colours, named cell styles, row and column
  default styles, sheet views (selection, scroll position, active sheet,
  tab colours), split panes, notes and threaded comments, defined name
  details, and calculation settings.
- Background load and save, recent files, drag and drop onto the window,
  Open With, the edited state in the title bar, a reload prompt when the
  file changes on disk, and periodic autosave with recovery at the next
  launch.
- In-window menu bar and context menus on Linux and Windows, alongside the
  native menus on macOS.

**Performance**

- A workbook of a million cells with 50,000 formulas opens in about 0.4 s,
  recalculates one edit in about 3.5 ms and everything in about 25 ms, and
  scrolls at the display's refresh rate in a window filling the screen
  (measured on an Apple Silicon Mac).
- Multi-threaded recalculation of independent formulas, a streaming xlsx
  reader with limits on package size, cached lookups, and cells painted on
  one canvas.
- Divan benchmarks (`just bench`) and a performance budget check
  (`just perf-check`) that CI runs.

**Packaging and builds**

- A macOS app bundle (`just bundle`) with an icon, document types for the
  formats zcel edits and views, and files opened at launch; signed ad-hoc
  unless a signing identity is given. The icon is a placeholder, and
  notarisation is not automated yet.
- A Windows installer (`just installer`, Inno Setup): per-user by default
  with no administrator rights needed, a Start menu entry, and zcel added
  to Explorer's "Open with" for xlsx, xlsm, xls, xlsb, ods, csv and tsv
  without taking over any default. `zcel.exe` carries the app icon and
  version information. The installer is unsigned for now, so SmartScreen
  warns on first run.
- A tuned release profile (thin LTO, one codegen unit, stripped,
  panic=abort).
- CI on macOS, Linux and Windows, with rustdoc, MSRV (1.88), `cargo deny`
  (advisories and licences) and coverage jobs.
- An Excel oracle (`tools/oracle/`) and a corpus of workbooks saved by
  Excel for Mac, against which every computed value and every resave is
  checked; a justfile of common tasks.

### Changed

- Column widths are kept in the file's unit (characters), so a column holds
  the same number of digits as in other spreadsheets.
- Saves are atomic: files are written beside the target and renamed into
  place, so a failed save no longer truncates the original.

### Fixed

- Saving an `.xlsm` file no longer drops its VBA project.
- `-0` compares equal to `0`, in sorting and lookups too.
- Hidden and very hidden sheets stay hidden.
- Files whose cached values include `#SPILL!` or `#CALC!` load.
- A resaved workbook with a table header reference opens in Excel without
  repair.

[Unreleased]: https://github.com/RAGTUX-COM/ZCEL/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/RAGTUX-COM/ZCEL/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/RAGTUX-COM/ZCEL/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/RAGTUX-COM/ZCEL/compare/v0.1.0-rc.1...v0.1.0
[0.1.0-rc.1]: https://github.com/RAGTUX-COM/ZCEL/releases/tag/v0.1.0-rc.1
