# Known limitations

This page lists what zcel does not do yet, or does differently from Excel.
It is meant to be read before you trust zcel with a workbook. Items marked
**Data-loss risk** can lose or misplace content when you save; the rest are
missing features or differences in how things look.

zcel is a pre-1.0 prototype. The list reflects the state recorded in
[ROADMAP.md](../ROADMAP.md) and [CHANGELOG.md](../CHANGELOG.md); for the
worksheet functions zcel computes, see [functions.md](functions.md).

## Files and formats

- **Editable formats.** zcel opens and saves `.xlsx`, `.xlsm`, `.xltx`,
  `.xltm`, `.csv`, `.tsv` and `.txt`. Saving one of the Excel formats
  writes into the package it was loaded from, so parts zcel does not
  model (VBA project, charts, pictures, threaded comments, pivot caches,
  printer settings and so on) are copied through unchanged.
- **Data-loss risk: a file that is gone while it is open.** What zcel does
  not model it reads from the workbook's file at each save. If that file
  was deleted or moved, or its drive is away, macros and the like cannot
  be saved; zcel asks first. Excel holds all of the workbook in memory.
- **Templates.** A template opened from Explorer or the command line
  starts a new workbook, and one opened with File > Open is the template
  itself, as in Excel. New lists the templates of the folder Custom
  Office Templates in Documents; a folder chosen in Excel's options is
  not read, and there are no online templates.
- **AutoCorrect.** The words replaced are a short list of zcel's own, not
  Excel's, and so are the abbreviations after which no sentence starts;
  the abbreviations cannot be edited. A word typed with Caps Lock on by
  accident is not corrected. The dialog has one page where Excel's has
  tabs. An address followed by other text (`a@example.com x`) does not
  become a link, where Excel links an e-mail address there.
- **Extended lists.** Only formulas that read single cells of their own
  sheet are carried on to the next row; what Excel does with others was
  measured only for a range from a fixed first cell, which it does not
  carry on either.
- **Find while sheets are grouped** looks on the sheet shown, or in the
  whole workbook; Excel looks on the sheets of the group. Replace All
  replaces on all of them.
- **Entries while sheets are grouped** are not given a list's format or
  formulas, and addresses in them do not become links; what Excel does
  there was not measured.
- **Percentages.** A number typed into a cell formatted as a percentage
  gets its `%` as in Excel; the option that turns this off (Advanced,
  "Enable automatic percent entry") is missing.
- **Circular references.** Excel works an array out an element at a time,
  so `=ROWS(A1:A3+0)` or `=INDEX(A1:A5+0,3)` typed in A1 is not circular
  there; zcel makes the whole array first and calls it circular, and the same
  goes for a cell among those a `FILTER` does not pick. On a
  circle Excel leaves the value a cell had, where zcel shows 0.
- **Digital signatures** are not checked and cannot be made. A signed
  workbook opens to be read, as one marked as final; Edit Anyway and Save
  ask before the signatures go, and the file stays signed until it is
  saved over. The signature of a VBA project is kept as it is.
- **Mark as Final.** The bar that says a workbook is marked as final is
  under the formula bar and not under the ribbon. Excel greys the commands
  that would change the workbook; zcel leaves most of them on and says
  why when one is chosen.
- **Check Accessibility.** Excel's pane also lists missing hyperlink text
  and programmatic access; nothing tried made Excel report either, so
  zcel leaves them out. Its wording is zcel's own. A workbook of more
  than 200,000 cells is checked again when asked, not after each change.
  There is no Accessibility item in the status bar, no recommended
  actions menu, and no suggested alternative text.
- **Check Performance.** The cells found are those Excel found in the
  workbooks tried, but the counts differ: zcel counts the cells of the
  ranges it lists, and a whole row as one. Excel cannot undo its
  clearing; zcel can. Rows hidden to the end of the sheet, which cost a
  file nothing, are left hidden and not listed; what Excel does with them
  there was not tried.
- **Inspect Document.** Excel Surveys are not looked for. More than 2,000
  separate groups of hidden rows or columns are not removed at once. Excel offers to save the workbook
  before it inspects; zcel does not, and most of its removals can be
  undone.
- **Check Compatibility.** The checker lists what a sheet uses of the
  features Excel's checker was seen to list, in zcel's own words. It does
  not run on saving, since zcel does not save the older format, and it
  does not see cell formats, newer PivotTable settings or fonts that the
  older format lacks.
- **Document properties.** Info edits Excel's properties, not custom
  ones (Advanced Properties), which are kept. Unlike in Excel, an edit is
  an undo step, and authors are one text, split by semicolons, rather
  than a list of people. Comments of several lines are shown on one, and
  become one line when they are edited.
- **Formats of very large blocks.** A format on whole columns or rows, or
  on a block that reaches the end of the sheet, is saved whole. One on
  another block of more than 500,000 cells is saved only as far as the
  sheet is used; Excel saves all of it.
- **Data-loss risk: saving as `.xls`.** The format is that of Excel 97 to
  2003, and zcel does not write all of it. Before the file is written zcel
  asks, and names those of these that the workbook has:
  - What the format holds and zcel does not write yet:
    ActiveX controls, embedded objects, connections, scenarios, how sheets were consolidated, custom views,
    the sort a sheet remembers, pictures in headers and footers and behind
    a sheet, phonetic guides, custom document properties, custom XML data,
    XML maps, the history of changes of a shared workbook, digital
    signatures, toolbars, and the macros of Excel 4 and dialog sheets.
  - What the format has no room for: cells past row 65,536 or column IV
    and references to them (`#REF!`), formulas with LET, LAMBDA and what
    else has no older form (`=#VALUE!`), errors such as `#SPILL!`
    (`#VALUE!`), results that spill (an array formula in the cells they
    fill now), fonts past 510, number formats past 206 and cell formats
    past 4,050 (as many as Excel reads), slicers, timelines, sparklines, checkboxes, threads of
    comments (a note with all their text), pictures and data types in
    cells, rules for input and conditional formats that read other sheets,
    what Excel 2010 added to data bars, a PivotTable whose cache has a text
    of more than 255 letters or whose values come from a connection or the
    data model (its cells stay, as plain values and formats), that a
    PivotTable repeats its item labels, its alternative text, calculations
    newer than Excel 2007 such as ranks (the values are shown until the
    next refresh), and the newer kind of password on
    protected sheets, ranges and the workbook (they stay protected,
    without it). Excel leaves most of these out
    too.
  - Of pictures and shapes: SmartArt, ink (it becomes a picture),
    pictures that are only a link to a file, linked pictures of cells (as
    pictures), and shapes in more than 32 groups one in another. In a
    workbook whose shapes need more than 128 MB for what newer versions
    keep of them, the later ones have the looks Excel 2003 knows. Excel 2007 and later show the
    others as they were. An older Excel shows them without the effects it
    does not know, pictures not cut to a form, and forms it has no name for
    as drawn outlines; zcel does not ask about that.
  - Of charts: the kinds that came with Excel 2016 (treemaps, funnels,
    histograms and their like, which Excel leaves out too), pictures that
    fill parts of a chart, shapes drawn inside one, rounded corners,
    labels read from cells, series that are filtered out, axes that cross
    at the least value (they cross where Excel chooses), the end of a
    title past 255 letters, points past the 32,000th, the look of side
    walls that is not that of the back one, and the headers and the page on
    its side that a chart among cells has for printing it alone (its paper,
    margins and centering are the usual ones too, which zcel does not ask
    about). A PivotChart shows all the buttons of its fields or none, and
    is a plain chart if its PivotTable is left out. Of charts that take more than 128 MB together, which a file has
    whose frames share one large chart, the later ones are left out, and
    of a chart so long the looks and labels of its later points. Excel 2007
    and later show the others with their looks and fonts; an older Excel shows the
    nearest of 56 colors and no effects, which zcel does not ask about.
  - Of form controls: the last lines of a list that has its own lines and
    not those of cells, past the some 8,000 bytes a record has for them
    (Excel writes them all, and then cannot open its own file), and links
    to cells the format cannot name. The macro of a group is not kept; an
    `.xlsx` has no place for it either. Controls that only the drawing with
    the notes' boxes has, which are those of an `.xlsb` and those Excel 2007
    wrote, are left out.
  - Of tables: those past the last row or column, their alternative texts,
    and sorts by icons newer than Excel 2007. A formula that names a
    table's column reads its cells, in Excel's `.xls` files too. Excel
    2003 and older show plain cells.
  - The theme's color in part of a cell's text is written as the color it
    is now, which zcel does not ask about.
  - A password to open is refused: zcel reads the old encryption and does
    not write it.
  - Of macros, which are kept: the signatures Office added in 2014 and
    2020 beside the first kind, which is written. Macros stay in the
    file byte by byte and are not run.
  Functions newer than Excel 2003 are written as Excel writes them, and
  work again in a newer Excel. The Compatibility Checker lists what older
  versions of Excel would not show.
- **Data-loss risk: saving as `.xlsb`.** The file holds what the `.xlsx`
  would, except for these, which Excel's own `.xlsb` files do hold:
  PivotTables of a cube or a Data Model (their cells stay, as plain
  values and formats) with their slicers and timelines, the connections
  through which a Data Model has its data, but for those to cells of the
  workbook, embedded objects, links to other programs, pictures and data
  types in cells and the errors newer than the format, such as `#SPILL!`
  (which become `#VALUE!`), ActiveX controls, the cells of an array
  formula past the two million a sheet's arrays are written out for
  (they keep their values), scenarios with more than 32 cells and what a
  value in one has past 255 letters (Excel refuses the first in an
  `.xlsx` too, and cuts the second), sheets of macros and dialogs, and
  the newer kind of password on a chart sheet. zcel says which of them a
  workbook has and asks before it saves, each time, also for what it
  left out when it opened the `.xlsb` it saves into; Excel, which loses
  nothing, does not ask.
- **Sources of Consolidate in an `.xlsb` file.** Excel notes beside each
  range that Data > Consolidate remembers the file it is in, also when that
  is the workbook itself. zcel does not compare that with the name of the
  file, so it takes the ranges for another workbook's: the dialog starts
  empty, and what Excel wrote stays in the file.
- **Refreshing PivotTables of an `.xlsb` file.** A PivotTable zcel made or
  changed is refreshed when Excel opens the file. In an `.xlsx` zcel notes
  whether you asked for that yourself; an `.xlsb` has no place for the
  note, so there PivotTable Options shows Refresh data when opening the
  file as chosen.
- **Data-loss risk: saving as `.ods`.** Much of a workbook has no place in the
  format, for Excel either. Not in the file are: form controls and embedded
  objects, PivotTables, slicers and what-if tables (their cells stay, as plain
  values), charts of the newest kinds and diagrams, sparklines, macros,
  scenarios, data connections, links to other files (the values of formulas
  with one stay) and names for them, pictures and data types in cells, errors
  such as `#SPILL!` (which become `#VALUE!`), the styles of tables, patterns
  and gradients of fills, pictures in headers and footers, checkboxes in cells
  (which stay `TRUE` and `FALSE`), a link's screen tip, links on empty cells
  past 50,000 of them, the company and the manager among the properties, the
  advice to open the workbook read-only and the password to modify it, manual
  calculation, whether an outline's summary rows are above, phonetic guides,
  custom views, the sort a table or sheet remembers, panes that are split and
  not frozen, and the ranges of a protected sheet that may be edited. Of
  shapes these are left out: glows, reflections, soft edges and 3-D looks,
  lines of several strokes, WordArt's forms and the outlines and gradients of
  its letters, columns of text, the links of shapes and pictures, and of the
  text in them, the cell a shape takes its text from, highlighted letters,
  small capitals, underlines other than one or two lines, text that runs from
  the right, what of a shape or picture is locked, the handles that change the
  form of a freeform, and that a hidden shape would not be printed if it was
  shown; an equation becomes text, a pattern a picture of it, and letters made
  smaller to fit stay as small as they are. A picture kept as drawn lines
  (SVG) is only the image beside them. Of pictures, the form one is cut to and
  recolouring other than brightness, contrast, greyscale and black and white
  at the half are left out. Of charts these are left out: glows, reflections,
  soft edges and 3-D looks, colours of marks other than their series', the
  mark that is a dot (which becomes a dash), end caps left off error bars, a
  legend entry that looks different from the others, the depth and height of
  a 3-D chart, drop lines, data tables, callouts, that a label is read from
  cells (its text stays), display units and smaller steps of an axis that the
  larger ones are no multiple of, and logarithms of another base than ten; a
  pattern becomes a picture of it. Names of tables in formulas become cells,
  conditional formats stop at the first rule that holds, formulas that spill
  become arrays of the size they had, threads of comments become notes, and a
  sheet only a macro can show becomes a hidden one. Colour scales, data bars
  and icon sets are written in LibreOffice's way, which Excel does not read.
  Saving in place asks each time, as Excel does; Save As asks only when
  something is left out, and names each of the things above that the workbook
  has, where Excel does not ask. Not named in the question, since nearly every
  workbook has them or little is lost: theme colours become plain ones; the
  title of a chart that is the name of its only series becomes words, and no
  longer changes with the series; a chart series that reads a name reads the
  cells the name stands for, or keeps its last values where the name is of no
  cells, as in Excel's `.ods`; a cell with an empty text in it is an empty one
  when the file is opened, so that COUNTA no longer counts it, and Excel reads
  a tab in a text as a space, both as in its own `.ods`. Some of a chart is
  written in words only
  LibreOffice and zcel know, and Excel passes over it as it does in
  LibreOffice's files: turned text, where a data label was moved to, a title
  or legend that lies over the plot, how far a trendline goes past the
  points, all trendlines of a series but one, that error bars are along the
  horizontal values (Excel draws them along the vertical ones), blurred shadows, and that a
  pie has a second one or a bar beside it. Marks that are triangles are
  so in LibreOffice and zcel; Excel gives the series the mark it would have
  by itself, and writes no triangles into its own `.ods` either. Not named,
  because Excel puts them into nearly every chart: how the lines from slices
  to their labels look; and because no chart shows them: the categories of
  any series but the first against its axes. Where Excel and the standard
  disagree zcel writes a chart as Excel does, so that these look in
  LibreOffice as they do in a file of Excel's: the horizontal and vertical
  values of bubbles are exchanged, a pie or doughnut that does not start at the
  top starts a quarter turn from where it should (no form of the angle was
  found that both read right: Excel reads one without a unit, counts it from
  the top and takes one with a unit for none), and a filled radar chart is one of lines
  that are not drawn (with the standard's own name for it in a file, Excel
  can no longer save the workbook). A cell with an error is written as Excel writes
  it, with a kind of value (`error`) that ODF does not list. That a shape,
  picture or chart sizes with its cells or is not printed is written for
  LibreOffice and zcel; Excel passes over it, and the drawing keeps its size.
  Pictures behind the cells of a sheet are written as Excel writes them,
  though Excel does not read them again. A workbook with a password, to open
  it or on a protected sheet, is refused, as in Excel.
- **Data-loss risk: converting `.ods` to `.xlsx`.** An `.ods` workbook is read
  much like the `.xlsx` Excel saves of it, except for these, which the `.xlsx`
  you save does not contain: form controls, the links of shapes and pictures,
  the text of lines and of pictures, tables in text boxes, reflections, 3-D
  looks, letters drawn along a path, slants, fading that is a gradient,
  columns of text and highlighted letters, that a shape is behind the cells,
  that one is only printed or that a member of a group is not, PivotTables and
  what-if tables (their cells stay, as plain values), links to other files
  (the last values stay), macros, tracked changes and the passwords of
  protected sheets, which are then protected without one. The message shown on
  opening names those the file has. Cells past Excel's last row or column are
  left out, and of cells that a file only repeats, those past about three
  million; of links, those past the 65,530 a sheet of Excel's can have. An
  `.ods` file with a password to open is refused. A shape that is neither one
  of Excel's presets by name nor a rectangle becomes a freeform, as in Excel.
  Named there too: the lines a shape is hatched with become the pattern
  nearest to them, and a gradient of LibreOffice's that is oval or square one
  that is round or rectangular. Of charts these are named and left out:
  subtitles and footers, data tables, shapes drawn in a chart, pictures that
  mark points, lines at the mean of a series, moving averages that are not of
  the points before, curves that go in steps, the ends of a date axis in a
  file of Excel's, which Excel does not read as it wrote them, and a surface
  among series of other kinds, with which Excel opens no workbook. A radar that shares the second axes with
  other series is put on the first, for the same reason. The slices of a pie of
  LibreOffice's that go round against the clock go round with it here.
- **PivotTables in `.xls` files, in Excel.** Excel shows a row that says
  "Values" over several values once it refreshes a PivotTable of an `.xls`,
  also where the workbook it was saved from left that row out: the format
  has no place for the setting. zcel does not ask about it, and keeps the
  row out when it reads the file, as the cells show it was.
- **Data-loss risk: converting `.xls` to `.xlsx`.** An `.xls` workbook is
  read like the `.xlsx` Excel saves of it, except for these, which the
  `.xlsx` you save does not contain:
  ActiveX controls, PivotTables of a connection, an OLAP cube or a built-in name, and
  tables of SharePoint or of an XML map
  (their cells stay, as plain values and formats), connections and queries, custom views,
  scenarios, how sheets were consolidated, the sort a sheet remembers,
  phonetic guides, pictures in headers and footers and behind a sheet,
  embedded objects, dialog sheets, custom document properties, custom XML
  data, XML maps, signature lines, toolbars and the history of changes
  of a shared workbook. SmartArt and linked pictures of cells become
  pictures, and a picture linked to a file does not follow the file. The
  message shown on
  opening names those the file has. Macros are kept in an `.xlsm`, but for
  those of Excel 5.0 and 95. Text properties of the document are
  read when they are in Unicode, in the Western European code page or in
  plain ASCII, and the hyperlink base and the mark as final are not read.
  A formula zcel cannot decode keeps its value. Pictures in the format of
  the first Macs (PICT) are left out. In a file no Excel since 2007 has
  saved, a shape is read from its older properties: WordArt loses the form
  of its letters, and some forms the places of their handles, and a chart
  has the plain colors, gradients and places Excel 2003 knew. Pictures and
  patterns that fill parts of a chart, and shapes drawn inside one, are
  left out, and so are the headers and page setup that a chart among cells
  has for printing it alone. Of charts that take more than 128 MB together the
  later ones are left out, and of one with more than 200,000 records,
  values not counted, or 1,000 series, what comes after; the message names
  these.
- **`.xls` files older than Excel 97.** Those of Excel 5.0 and 95 are read
  as later ones are, with the same things left out, and with their
  pictures and shapes left out too. A few colours that a
  newer Excel put beside the old ones as it saved such a file are the old
  ones, and the theme, which the format has no place for, is Office's of
  2007. The single sheets of Excel 2 to 4 are read by the format's
  published description, which could not be checked against Excel: it
  blocks them (Trust Center > File Block). Workbooks of Excel 4.0
  (`.xlw`), which hold their sheets another way, are refused.
- **Data-loss risk: converting `.xlsb` to `.xlsx`.** An `.xlsb` workbook
  is read like the `.xlsx` Excel saves of it, with its charts, pictures,
  shapes and macros, except for these, which the `.xlsx` you save does
  not contain: PivotTables of a cube or a Data Model (their cells stay,
  as plain values and formats) with their slicers and timelines, the
  connections through which a Data Model has its data, but for those to
  cells of the workbook, and which Windows accounts may edit a protected
  range without its password. Form controls of an `.xlsb` are not drawn;
  the `.xlsx` you save has them, and Excel shows them. A formula zcel
  cannot decode keeps its value. The message shown on opening names
  those the file has.
- **Data-loss risk: saving as CSV or TSV.** A delimited file holds one sheet
  of values. Saving writes the current sheet's displayed values only:
  other sheets, formulas, formatting and merges are not written. A number
  with no format of its own is written with all its fifteen digits, where
  Excel writes the eleven characters its cell shows.
- **Data-loss risk: saving an `.xlsm` as `.xlsx`.** The VBA project is
  dropped, as in Excel.
- **Named cell styles.** Home > Cell Styles gives, makes, changes,
  duplicates, deletes and merges styles as Excel does, with these
  differences. The Normal style (the book's default font) cannot be
  changed. Pointing at a style does not show it on the cells first. A
  built-in style that is deleted is gone until the book is closed; a
  saved file does not say so, and the style is offered again. A style's
  tint is kept to a millionth.
- **Cell checkboxes.** Insert > Checkbox puts FALSE in the empty cells
  of a selection of up to 100,000 cells; of a larger one, such as whole
  columns, only as far as the sheet is used, where Excel fills every row.
  The cells below still are checkboxes, and show the faint box of an
  empty one. Any `xfComplement` of a cell format is read as a checkbox,
  the only kind Excel writes.
- **A workbook not loaded from an xlsx file is written from scratch.** Only
  what zcel models is saved; there is no original package to carry other
  content over from.
- **Row and column groups** (Data > Group) are kept through a save:
  each row's and column's level, the collapsed marks, the hidden lines
  and the side the summary lines are on. They move with inserted and
  deleted rows and columns, a sort moves each outermost group with its
  summary row as Excel's does, and a copied sheet takes them along. The
  Data tab's Outline group and the outline bar beside the headers work
  them as Excel's do. zcel's collapsed marks differ from
  Excel's in three cases: a sort moves a mark with its row, where Excel
  leaves it on the row number; after a row is inserted into a collapsed
  group, Excel marks some of the hidden groups inside it and zcel does
  not; and Excel leaves one column unmarked after showing level 1 and
  then level 2. The levels and hidden lines agree in all of them. The
  outline's automatic styles (`applyStyles`) are kept from the file and
  not applied: Automatic Styles and Apply Styles are disabled in the
  Settings dialog.
- **Text to Columns**: a column break is put in and taken away with a
  click or Space, not dragged, and the wizard starts from Tab each time,
  not from the last delimiters used. A General piece is read as zcel
  reads typing, which keeps as text some entries Excel takes as numbers:
  `(5)`, `1 1/2`, `5-Jan-24`. With a decimal comma chosen, Excel also
  reads the commas of a formula among the pieces as decimal ones; zcel
  takes the formula as it is written.
- **Sort Warning.** zcel asks where Excel 16.0 was seen to, in its own
  words. Rows of a sheet that is protected are asked about before the
  sort is refused. A selection that is partly in a table is refused with
  a message, where Excel greys the commands. A lone column of text whose
  heading is text too is taken for all data, where Excel finds a heading
  such as `N` over small letters.
- **Remove Duplicates** compares text as Windows does for case and for
  the letters checked (ß and ss, æ and ae, œ and oe, the fi ligature,
  final sigma); other letters Windows takes for one another, and accents
  written as separate characters, count as different here.
- **Subtotal** (Data > Subtotal) gives Excel's rows, formulas and
  outline. On a list of five columns, one of them formulas, 20,000 rows
  in 2,000 groups take 0.3 seconds and 200,000 rows in 20,000 groups 5,
  and the window waits meanwhile. Replacing the subtotals of a list that
  has them takes 0.5 and 7 seconds, removing them 0.3 and 2 (release
  build, 2026-12-27, on a computer busy with other work). Where subtotals
  by a second column are added above their rows and the two sets of groups
  cross, Excel puts some rows a level deeper and zcel does not.
  The rows put in are plain but for their labels, where Excel's have the
  fill, number format and height of the row above.
- **Data tables** (Data > What-If Analysis > Data Table) are kept
  through a save and computed: a table's results show the values the
  file had until something they depend on changes or a calculation is
  asked for, and follow such changes from then on. A table that reads
  another table's results is computed after it; Excel computes tables
  in an order of its own and can show the other table's earlier values
  until the next recalculation. Excel recomputes every data table at
  every recalculation; zcel recomputes one when something it reads has
  changed, which shows only with volatile functions inside a table. A
  table whose formula reads the table's own results reads them all as
  they stood before, where Excel reads the ones already worked out. As in
  Excel, a table's results change
  only all at once: typing into one, clearing, pasting over or sorting
  some of them, and inserting or deleting rows, columns or cells through
  a table are refused ("Can't change part of a data table."), writing
  over all the results ends the table, and a cut moves a table only
  together with the row above it and the column to its left. Differences
  from Excel: zcel refuses to cut a table or one of its input cells to
  another sheet; and "Automatic except for data tables" is kept through
  a save but cannot be chosen.
- **Advanced filters** (Data > Advanced) give the rows Excel's do. A
  list can be filtered in place only on the sheet shown. Copying a list
  onto itself keeps the rows that pass, where Excel empties the list
  first and copies nothing. The dialog and the refusals are worded from
  memory where Excel does not tell its wording to a program.
- **Consolidate** takes ranges of the open workbook only: Browse is
  disabled, and a source in another file is kept in the file but not
  listed.
- **Scenarios** are merged from sheets of the same workbook only, and
  the Scenario PivotTable report is disabled. A scenario's cells follow
  inserted and deleted rows and columns, but not a cell that is cut to
  another place or shifted by Insert Cells. In the summary, text that a
  cell keeps as text through the Text format stays text, where Excel
  types it anew and may make a number of it.
- **Default font.** The workbook's default font (the Normal style) is
  kept and cells without a font of their own draw and print in it, but
  it cannot be changed in zcel, and a book read from CSV, ODS, XLS or
  XLSB is Calibri 11, as is a new book (Excel's is Aptos Narrow 11,
  which has the same digit width and line height). A default font that
  is not installed draws in the first installed of Aptos Narrow,
  Calibri, Carlito, Arial Narrow, Liberation Sans Narrow, Helvetica
  Neue, Arial and Liberation Sans, and the grid is sized by that font.
  Cells copied between
  books with different defaults take the other book's default. The
  default row height is written in whole pixels (12.5 points as 12.75),
  which Excel works out again from the font on opening.
- **Kept formulas.** A formula zcel cannot parse is kept as text with the
  value the file cached; it is not recalculated. Its references follow
  renamed and deleted sheets, inserted and deleted rows, columns and
  cells, cut and paste and dragging, as in Excel. A copy made by pasting
  or filling shows `#N/A` (or the original's value when every reference
  is absolute) until Excel recalculates it on opening the file. Sorting
  moves a kept formula without shifting its references as Excel would.
- **Notes and comments.** A note's box is moved and sized with the
  pointer while the note is shown, not with the arrow keys, and has no
  Format Comment. Show All Notes shows every note unless all are shown
  already, where Excel remembers what it did last. Convert to Comments
  asks nothing first (it can be undone), gives each comment the note's
  author and the time of the change, and was not compared with Excel's.
  Other people's comments cannot be edited,
  as in Excel. Only people already named in the workbook can be
  mentioned (Excel looks people up in your organisation's directory),
  and a mention is kept only while its `@Name` is still in the text.
- **Damaged parts of a file.** Excel offers to repair a damaged file and
  lists what it took out. zcel opens it with what it can read and says
  which parts are damaged. A save keeps a damaged part as it is unless
  something of what it holds is changed or it is written at every save (a
  sheet's cells, the texts, the styles, the list of sheets); then zcel
  asks first and names what is lost. Of a damaged part of another kind,
  such as a drawing or a PivotTable, nothing is shown, even if part of it
  could be read. Where a list of the file's parts is damaged or missing
  (`[Content_Types].xml`, `_rels/.rels`, `xl/_rels/workbook.xml.rels`),
  zcel works it out from the other parts, names it, and a save writes it
  whole. Excel refuses a file without either of the first two, and without
  the third repairs it to empty sheets. When several sheets are without
  their part they are told by their numbers and order, which zcel says, as
  another program may have numbered them otherwise. A sheet whose part is
  gone is empty, as in Excel. A file whose `xl/workbook.xml` cannot be
  read at all is not opened, nor is an `.xlsb` file whose
  `xl/_rels/workbook.bin.rels` is damaged. Where the workbook's part has
  another name than that, which Excel takes, zcel shows the cells but not
  what is beside them, such as column widths and notes, says so, and a save
  leaves them out. A file that names its sheets' parts in another case than
  they have opens, but cannot be saved.
- **Links to other workbooks** are typed, updated from their sources,
  led to another file and broken (Data > Workbook Links), with these
  differences from Excel:
  - A source on the web (an `http` or `https` address, such as
    OneDrive's) is not read; the values the file has stay. Nor is one
    with a password, unless it is open in zcel.
  - A source on another computer (`\\server\share`, or a drive letter
    mapped to such a folder) is read only after a question that names that
    computer or drive, once for each workbook opened. A drive the workbook
    itself was opened from is not asked about.
    Excel asks once for all of a file's links and names nothing. A source
    larger than 1 GB is not read; opened in zcel, it can be.
  - A file set to update its links without asking ("Always refresh" in
    Excel) does so in zcel only after a press of Update Links in the bar
    over the sheet, whatever the file is. The setting is the file's
    author's, and reading a path can tell another computer who asks.
  - A formula with an open workbook's file name alone
    (`=[Plan.xlsx]Sheet1!A1`) needs that workbook to be open and saved.
    Excel links to an unsaved one too, and asks for a file it cannot
    find. Cells of another workbook are typed, not pointed at: clicking
    in the other window while typing a formula writes nothing. Nor can a
    dialog's cells be pointed at in another window of the workbook, which
    waits until the dialog is closed.
  - `SUMIF`, `COUNTIF` and the other functions that take only a range
    give `#VALUE!` for another workbook's cells, as Excel does for a
    closed source; Excel calculates them while the source is open.
  - When an open source is saved under another name, the formulas that
    read it keep its old name; Excel changes them.
  - Break Links leaves what a chart or a defined name reads of the other
    workbook. For names Excel does the same.
  - Links to programs (DDE and OLE) are kept and not updated: a formula
    that reads one shows the value the file has.
- **Other kept content.** `calcChain.xml` is dropped for Excel
  to rebuild. Indexed rich-text run colours are written back as RGB.
  A link's `display` text, which Excel shows nowhere, goes; so does the
  mark that a built-in cell style was changed, though not the change.
  Notes written anew, when a note, or the rows above one, changed, are locked
  as new ones are.
  Phonetic guides are kept but not shown; their font becomes the
  workbook's first, and a cell's flag to show them is dropped.
- **Encrypted workbooks** (password to open). zcel opens Agile encryption
  (what Excel has written since 2010) and Standard encryption (Office
  2007) with the password, and writes what Excel 365 writes today: AES
  256 with SHA-512 spun 100,000 times, with new salts and keys at each
  save. A file Excel encrypted with its own password opens without asking
  and is saved without one, as in Excel. It
  does not open a book encrypted for a certificate or under rights
  management, or one with a cipher mode or hash Excel does not write. An
  `.xls` file with a password to open (RC4, as Excel 97 and later write)
  opens too, though not one only obscured as before Excel 97; that format
  has no check that shows damage. The `.xlsx` you save of it is encrypted
  with the same password. An Agile file that was changed or damaged after
  it was saved, or has lost the integrity check that would show it, opens
  if the workbook inside can still be read, as in Excel, which says
  nothing; zcel says that what it holds may not be what was saved. The
  other kinds have no such check, so damage to one of those files shows
  only if the workbook inside is broken. Setting or removing the password
  is not an undo step, as in Excel, and asks for the password twice in one
  dialog where Excel shows a second. The password to modify and the read-only recommendation of
  Excel's Save As > General Options are not offered. A CSV or TSV file
  cannot be encrypted, nor can a PDF: saving or exporting an encrypted
  workbook as one says so and writes it readable. Printing goes through a
  PDF too (on Windows only where there is no printer), in a folder of
  zcel's in your temporary folder (on Linux beside the recovery copies);
  it is deleted at the next print or start ten minutes or more later, as
  zcel is not told when the program that prints it is done. A page sent to
  a printer on Windows lies readable in Windows' own print queue until it
  is printed, as with any program.
- **Recovery copies of encrypted workbooks** are encrypted with the
  workbook's password, so they hold nothing of the workbook unprotected,
  and recovering one asks for that password. Cancelling the question
  keeps the copy for the next start. Setting a password replaces the
  copy there is at once, and after taking one off the copies stay under it
  until the file is saved without. A copy recovered then has its password
  again. The password itself is held only in
  memory, while a window has the workbook open.
- **Old files with a new name.** An `.xls` file renamed to `.xlsx` is refused with a message to rename it.
- **Signs in a row.** A formula with more than 1,024 signs that have
  another right after them (`--1`, `1%%`) is refused; Excel takes more.
  So is one with more than 1,024 spaces in a row between references
  (`A1:B9 B2:C5`), where Excel's own limit is between 1,024 and 2,000. A
  reference to more than 1,048,576 areas is `#VALUE!`.
- **Stopping a calculation.** Esc stops one that follows an entry, Undo,
  a fill, a paste, clearing, inserting or deleting cells, F9, or the opening
  of a file. One that follows another command (a sort, a filter, moving
  cells, a name, Calculation Options, a pivot table) or that Goal Seek or
  making a data table takes cannot be stopped, and the window waits for it.
  In Excel any key stops a calculation unless it is set otherwise; in zcel
  Esc ends it, typing pauses it and moving about does neither. A workbook
  saved after Esc is calculated when it is opened, in Excel too, but CSV and
  OpenDocument files hold the earlier values; for CSV zcel says so. A formula cut
  short starts from its beginning, so one that takes minutes alone needs
  them without a pause. The percentage counts formulas, not time. When
  the calculation of a file being opened is stopped, a FORECAST.ETS whose
  season zcel cannot tell loses the value the file has for it at the next
  F9, which it otherwise keeps.
- **Formulas that take too much.** Excel works at a formula for as long as
  it takes. zcel does not, as not every calculation can be stopped, so
  a formula that would take many minutes, or arrays of more than a
  gigabyte, is left unfinished. All the formulas of one calculation have
  some four times that together, and past it each still has enough to read
  every cell of the workbook once. An unfinished formula keeps the value it
  had before, or the one its file has for it, and that is what is saved; a
  new one with no value before is `#NUM!`, whatever IFERROR says. The status
  bar says how many there are ("Calculate: 3 formulas not finished (F9)"),
  though not which, and formulas that read them use the values they show.
  F9 calculates them with 32 times the time; what takes more than a
  gigabyte F9 does not finish either. A LAMBDA that calls itself more than
  5,000 deep is `#NUM!` (Excel stops between 4,000 and 6,000, sooner with
  more parameters), as are names that use one another more than 2,048 deep
  and 1,000 LAMBDAs that hold one another.
- **Very large spills.** The arrays spilled in a workbook show 16,777,216
  values together, sixteen whole columns, and one that would make it more
  is `#SPILL!`. A data table's results past 4,194,304 worked out in one
  calculation, or past the time a calculation has, are not finished, as
  above. Both are counted in the status bar.
- **Formulas of `.xls` and `.xlsb` files out of all proportion.** A
  formula of more than 16,384 bytes of tokens or 65,536 bytes of text is
  left out and its value kept, as are the formulas after the first 512
  megabytes of formula text in a file (fewer in a smaller one, though
  never under 64). Excel writes none so long, and the message shown on
  opening says when some were left out.
- **Very large array formulas in files.** The array formulas entered over
  a block (Ctrl+Shift+Enter) of a file are worked out while the blocks
  have 4,194,304 cells or fewer, all together; one that goes past that
  keeps the value the file has.
- **Data tables in files** that have more results than their sheet has
  cells, by more than 16,384, or no row above or column beside their
  results, are left out: the results stay as plain values, and the
  message shown on opening says so. Excel writes no such table.
- **Very large packages** are refused: more than 100,000 zip entries, more
  than 4 GiB uncompressed, sheets that share one content and repeat more
  than 32 MiB of it, or an entry with an extreme compression ratio.
- **CSV import** asks for the encoding, delimiter, decimal and thousands
  separators and date order for the whole file, and a type for each of
  the first 100 columns. A trailing minus (`5-`) stays text, leading zeros stay (`007`, which
  Excel's General drops), and a date with a time stays text. Only UTF-8,
  UTF-16 and Windows-1252 are offered. Saving writes UTF-8, with or
  without a byte order mark, never the system code page Excel's plain
  CSV type writes. Fields are always loaded as data, never as formulas.
- **Cell entry.** Typed numbers, dates and times are read as Excel 365 reads
  them in English (United States), whatever the computer's settings. Where
  they still differ: digits of other scripts (`٣`) stay text; an entry
  starting with a sign or `@` that makes no formula (`@ann`, `@A1`, `+49
  (0) 30 123`) is text, where Excel refuses it with a message, and so is
  one of which Excel makes a number or a formula by leaving something out:
  a telephone number with spaces (`+49 30 123`, 4930123 in Excel), `-5$`,
  `-1.2.3`, `+1,234+1`, `+SUM(A1))`; the list of functions does not open in an entry begun with
  a sign; and of the mistyped formulas Excel corrects these are refused:
  `=1**2` (100 in Excel), `=1+*2`, `=1 2`, `=A 1`, `=1A`, `=>1`, `=1.2.3`,
  `="a"b"`, `=1,2`, `=SUM(1,2)A1`, and `=SUM(A1;A3)`, of which Excel makes
  `A1:A3`. Text left open that holds more than letters, digits, spaces and
  points is closed only after a question: Excel, whose questions were not
  watched, ends it where its words do and drops the rest (`"">1` of
  `">1`). `#BUSY!`,
  `#PYTHON!` and `#TIMEOUT!` are text; and the formula bar may round a time
  that ends in exactly half a second to the other second. Every known
  difference is in `crates/zcel_core/src/entry/oracle/known.txt`.
- **Text cells.** What is typed into a cell formatted as Text is text, as
  in Excel. In a cell of the format `General;General;General;@` Excel keeps `007` as
  text and zcel makes it 7. Typed in several sheets at once, `007` is `007` in one whose cell is
  Text while the cell shown is not; Excel puts `7` there.
- **Undo inside an entry.** The `%` that is added to a number in a
  percentage cell goes with the number in one step, where Excel takes two.
  Ctrl+Backspace deletes a word, as a step; in Excel it does nothing in an
  entry. Each change of an argument in Function Arguments is a step. A
  reference F4 changed is not selected when Undo brings it back. Of an
  entry of several megabytes fewer than 200 steps are kept.
- **Number formats.** The system's long date and time (`[$-F800]`,
  `[$-F400]`) show in the English (United States) patterns, whatever the
  computer's settings. Some of what Excel shows for codes that make
  little sense is not followed: a span of time beside a date (`d
  [h]:mm`), a fraction over a fixed denominator with no whole part and a
  large number (`#/2`, which Excel gives up on), digits after a fraction
  (`# ?/?" of "0`), a comma in scientific notation (`0,0E+0`) and the
  names of days beside months after `B2`.

## Formulas and calculation

- **Evaluate Formula** does not show the newest result in italics.
  Its steps follow what Excel's dialog showed for 86 formulas. A LET
  is worked out in one step, where Excel shows the steps of its
  calculation; and for functions outside those tried, whether a cell
  reference in an argument is replaced by its value first is decided
  from a list, so a step may be shown that Excel does not show, or
  the other way round. The values are always the cell's own.
- **Error checking**: Update Formula to Include Cells grows the
  formula's range over all the numbers typed next to it at both ends,
  and Update Format gives the cell the number format of the cell its
  formula reads; neither these two nor the words of Restore to
  Calculated Column Formula were compared with Excel's menu. Circular
  References is disabled in the button's list. The rules follow what
  Excel's
  `Range.Errors` reported for 201 cells; beyond those cases, "formulas
  which omit cells" looks only at a formula with one range along a
  row or a column of typed numbers, "misleading number formats" only
  at a formula that is one cell reference, and "data entered in a
  table is invalid" marks nothing.
- **The Watch Window** is a pane docked at the right, where Excel's
  is a window that floats or docks at any side. It lists the watches
  of its own workbook, not those of every open one. One row is chosen
  at a time; the columns have fixed shares of the pane and are not
  sorted by their heads. Add Watch takes at most 1,000 cells at once. Adding and deleting a watch are steps to
  undo, which they are not in Excel.
- **Precision as displayed.** Excel cannot undo it; zcel can, until the
  workbook is closed. Formats pasted or painted onto a number do not round
  it until it is typed again, which was seen in Excel for a paste.
- **The format a formula gives its cell** when it is typed follows two
  rules read off Excel, not Excel's own code. Of 14,210 formulas watched, 25
  get another format, most of them long ones put together at random, with
  a function's result inside a quotient or beside a sum. The dates and
  currency are those of English (United States). Formulas that commands
  write (AutoSum, Fill of a table's column, Consolidate, Subtotal) follow
  the same rules; Excel was seen to do so for all of these but
  Consolidate. A formula put off by a calculation that was stopped gives
  the format it would with a value of 0, where Excel goes by the value
  calculated from cells that are out of date. F2 and Enter over a formula
  is a step to undo only where it changes the cell's format; in Excel it
  always is one.
- **R1C1 reference style** is each workbook's own. Excel has one style for
  all that are open, the first one's, and writes it into every file it
  saves. The formula bar, the cells, the name box, Go To, the Name
  Manager, the boxes of the dialogs that take a reference and the
  headings, printed ones too, are in R1C1; the names of columns in Sort
  and Filter are in A1. An A1 reference
  typed in R1C1 is understood, which Excel takes for a name. The letters
  are R and C in every formula language, where a German Excel has Z and S.
  An .ods file has no place for the style. A LAMBDA or LET name called `r`
  or `c` stays that name where it is known; the formula's own row beside it
  is written `R[0]`. Excel writes `R` for both, and refuses such a formula
  when it is typed in R1C1. In a workbook in A1 a cell, a name and Go To
  take R1C1 references as well, as in Excel; the formulas of conditional
  formats and data validation refuse them, where Excel takes them.
- **Ranges picked for a dialog.** While a box that takes a reference has
  the keyboard, the sheet under the dialog can be used: a press, a drag,
  Shift, Ctrl for one more area, a header and the arrows write into the
  box, as in Excel. A press on another sheet's tab folds the dialog away
  to that box, which Excel's does not until its button is pressed; Enter
  comes back with the reference and Escape without it. The button in the
  box folds it on the same sheet. It is not a stop of the Tab key. What is
  picked takes the place of all that a box for a plain reference holds,
  where Excel puts it at the caret; in a box for a formula it goes in at
  the caret, after a `+` when the formula was complete. Go To's Reference,
  the text of a "Specific Text" rule and a chart's title are typed. Page
  Setup opened from the Print page has no sheet to pick on. Subtotal asks
  for no reference, in Excel as here.
- **1904 dates.** EDATE, NETWORKDAYS and the other functions that Excel had
  from its Analysis ToolPak read a date given to them as text
  (`EDATE("3/4/2024",1)`) four years off in Excel when the workbook counts
  from 1904. zcel reads the date that is written. Dates copied between
  workbooks of different systems were compared with Excel for
  `Range.Copy` only (the serial stays, so the day moves by four years), not
  through the clipboard.
- **Trace arrows** go when a formula, a name or the rows and columns
  change, all of them at once. The list a double-click on an arrow
  from or to another sheet opens names the sheet without the workbook
  (`Sheet2!$A$1`, where Excel writes `[Book1]Sheet2!$A$1`), and lists
  no defined names beside them. A double-click on an arrow goes to its
  tail when the active cell is at neither end, which was not checked in
  Excel. One press draws at most 2,000 arrows. Trace
  Error follows one path. The arrows' colours and sizes are zcel's, not
  measured in Excel.
  References to other workbooks are not listed.
- **Goal Seek** has no Step and Pause in its status, as a search is done
  before it shows. Of 60 searches
  checked against Excel under 20 pairs of limits each, 52 end on
  Excel's value to 13 digits. In the others zcel's steps part from
  Excel's on the way: both end within the maximum change of the
  target on values that differ from the fourth digit or later (cubes
  sought from the far side of zero or from very near the answer), or
  both find nothing and leave different values in the cell (a target
  the formula cannot reach). From a start where the formula does not
  change in its last digit (`=A1^2` from 1E-10 for 1000), Excel finds
  a solution that zcel can run out of tries before. The texts of
  Excel's Goal Seek messages are written from memory, not read from
  Excel.
- **Solver** makes no Limits, Feasibility, Linearity or Population
  report, and does not stop at each trial solution: Show Iteration
  Results is kept in the file and disabled in the dialog. Its reports
  are headed "zcel" where Excel's name Excel and its version. A run that
  comes to its time or iteration limit ends there, where Excel asks
  whether to go on. A linear
  model with numbers twenty digits apart, which Excel's Simplex calls
  unbounded unless Use Automatic Scaling is on, is solved. With an error
  value in the cell a constraint is compared with, Excel's Solver does
  not end; zcel says that there is an error value. GRG may say that it
  found a solution where Excel's says that it converged to one, at the
  same answer, and of the best whole numbers there are it may say that
  they are within tolerance where Excel's says that it found them.
  Evolutionary
  draws other random numbers than Excel's, so that its solutions differ
  from Excel's in the last places and, for a hard model, may be others.
  A model of
  more than 200 variables is solved, which Excel's add-in refuses; GRG
  Nonlinear takes up to 1,000, and says the problem is too large
  beyond. The dialogs and messages follow Excel's documentation and
  were not read from its windows, nor was the Sensitivity report.
- **Functions.** See [functions.md](functions.md) for the supported list.
- **GROUPBY and PIVOTBY.** Checked against 84 formulas computed by Excel
  365 (header rows, labels, totals, empty cells, several column fields,
  numeric functions over empty values). Excel's quirks beyond those seen
  are not copied: a text result from a group whose values include an
  empty cell makes the whole formula `#VALUE!`, and a PIVOTBY of several
  value columns leaves its grand total columns empty. A custom LAMBDA's
  column is labelled "LAMBDA".
- **Lookups.** Checked against 805 formulas computed by Excel 365
  (exact, nearest, wildcard and binary lookups over mixed kinds, numbers
  equal to 15 digits, empty cells, criteria and database functions). Not
  compared: binary searches (approximate VLOOKUP, MATCH, LOOKUP and
  XLOOKUP's binary modes) over unsorted data with empty cells among it,
  where zcel searches the filled cells and Excel may land elsewhere.
  The database functions are checked against 638 more.
- **Odd-period bonds.** ODDFYIELD with a negative yield returns the
  exact root, where Excel's iteration can stop a little short of it or
  land on a value that is not a root (Excel's own ODDFPRICE then rejects
  that yield). Positive yields, and the other three functions, matched
  Excel in every case tried.
- **Functions checked against Excel.** The functions added for 0.4 are
  compared with results Excel 365 computed, case by case
  (`crates/zcel_core/src/formula/eval/tests/oracle/`). Where they still
  differ: MULTINOMIAL gives the whole number where Excel is off in the
  last digits (1259.999999999999 for 2, 3 and 4). AMORDEGRC with a period between 0
  and 1 gives the first period's amount; Excel returns whatever its
  previous calculation left in memory. The Bessel functions are
  computed the way Excel computes them and share its accuracy: about
  eight digits, five for BESSELJ of order 1 between 8 and 30.
- **Double-byte text functions.** LENB, LEFTB, RIGHTB, MIDB, REPLACEB,
  FINDB and SEARCHB count a character as one byte, ASC and DBCS return
  their text unchanged and PHONETIC is `#N/A`, as in an Excel whose
  default language is not Japanese, Chinese or Korean. A workbook made
  where one of those is the default counts two bytes for a full-width
  character, converts widths, and reads furigana; zcel does not, and
  has no JIS function. PHONETIC given a constant is entered and shows
  `#N/A`, where Excel refuses the formula.
- **Thai functions.** THAIDAYOFWEEK, THAIDIGIT, THAIMONTHOFYEAR,
  THAINUMSOUND, THAINUMSTRING, THAISTRINGLENGTH, THAIYEAR, ISTHAIDIGIT,
  ROUNDBAHTDOWN and ROUNDBAHTUP give `#VALUE!` for every argument, which
  is what Excel 365 in English gives; an Excel that computes them, if
  there is one, was not available to compare with. BAHTTEXT is computed.
- **FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.SEASONALITY and
  FORECAST.ETS.STAT** give Excel's numbers when the seasonality is given
  (0 for none, or a length). Excel does not document how it finds a
  season itself (seasonality 1 or left out, and always
  FORECAST.ETS.SEASONALITY); zcel knows its answer only for series with a
  clear one and gives `#N/A` for the others rather than a forecast that
  may differ from Excel's. Of 12,000 made series shaped like sales and
  counts it answered 58%; fewest where the season is a short one of four
  or five. The rule was worked out from Excel's answers, not from a
  description, and in that trial 5 of some 7,000 answers were not Excel's.
  Give the length to get the forecast. `#N/A` too for a timeline whose
  dates do not follow one constant step (a step missing here and there is
  fine), for steps of four months and of two years or more, for steps in
  days that Excel at times counts by the calendar (30, 31, 90 to 92 and
  182 to 184 days over fewer than six dates, and more than 345 days), and
  for more than 10,000 points with the season to be found. With values
  near 1E+300, with two points only, at targets between the hours of a
  timeline in hours, and for FORECAST.ETS.CONFINT far ahead of the
  series, the last digits can differ (from the ninth on in a trial of
  3,400 formulas). For a series
  that fits exactly, the parameters and errors FORECAST.ETS.STAT gives may
  differ from Excel's by rounding. A formula zcel gives `#N/A` for in a
  file Excel saved is kept with the value Excel stored, as one zcel cannot
  read is: it is shown and saved, and is not worked out again when its
  data change, until it is entered again or Excel opens the file.
- **Forecast Sheet.** The dialog shows no preview of the chart, and the
  column chart has no error bars for the confidence interval, whose column
  is in the table. Where zcel does not know the season Excel would find
  (see FORECAST.ETS above) the forecast shows `#N/A` until the seasonality
  is set; the dialog says so. The end it offers, a season or a quarter of
  the series ahead, is zcel's own choice. Dates that are neither evenly
  spaced nor months apart are refused. The sheet is made off the
  window's thread, and Stop leaves the book as it was. The work ends at
  the next 4,096 cells written; only the search for the season of a long
  series, a few seconds at most, is not broken off. Excel holds its
  window until the sheet is made and has no Stop.
- **Data Analysis (the Analysis ToolPak).**
  - The button is always on the Data tab; in Excel it comes with an add-in
    that is off at first. The labels and access keys of the dialogs are
    those of Excel's add-in; where things stand in them is zcel's own.
  - A tool writes up to 4,194,304 cells and reads up to 16,777,216 filled
    ones, and refuses more before it begins. Excel's goes on until the
    sheet is full. A tool can be stopped while it works; Excel's cannot.
  - A hypothesized mean difference below nought is refused by the three
    t-tests and the z-test with Excel's message. Excel shows it for the
    paired test; its z-test writes nothing and says nothing, and its
    other two t-tests were not tried.
  - Anova: Two-Factor Without Replication of rows that differ by the same
    amounts in every column has no error left: zcel shows 0 for it, and
    Excel what rounding leaves, 1E-30 or so, with an F of 1E+30.
  - The z-Test's P values below 1E-10 or so are more exact than Excel's,
    which loses digits in taking them from 1.
  - Random Number Generation with a seed gives Excel's numbers, normal
    ones to about four digits (Excel's inverse of the normal distribution
    is the rougher). Without a seed, and in Sampling at random, no two runs
    agree, in Excel either.
  - Blank cells in the input of Regression, Fourier Analysis and Sampling,
    and an input that is only labels, are refused with a message where
    Excel closes the dialog and does nothing. Blank cells among a
    histogram's bins are skipped.
  - Regression reads variables that lie in rows as it does those in
    columns, refuses fewer observations than it needs, and leaves out a
    variable that never changes (see LINEST further down). Where no degrees of
    freedom are left it shows the bounds of the intercept, for which Excel
    shows `#VALUE!`.
  - The F-Test of a single value gives `#DIV/0!`, where Excel gives 0 or
    `#NULL!`.
  - Standard Errors of an input that lies in a row read the cells of that
    row; Excel's formulas read others. An interval of 1, or of the whole
    input, is taken with Standard Errors too.
  - The line under the Total row of Anova: Two-Factor With Replication is
    as wide as the table; Excel's follows the number of samples.
- **Formats an entry keeps.** A number typed over `12%` keeps the
  percentage, and so does the cell once cleared; Paste and the other
  commands that write cells do not keep a format that came with an entry
  in this way. Replace does.
- **Flash Fill** runs when asked (Ctrl+E); it does not offer to fill while
  a column is typed. It takes the text cells show and learns words,
  numbers, what stands between punctuation, first letters, fixed places
  and changes of case; it does not calculate, reformat dates or numbers,
  or cut a word's last letters. Of 327 columns filled by Excel it fills
  294 the same, leaves 24 alone, and fills nine as the example meant where
  Excel's fill goes wrong further down (`one; two;three` for a list that
  should read `one; two; three`). A pattern that takes more than a set
  amount of work to find, as among a dozen columns of long text, is given
  up: the same cells on every computer.
- **GETPIVOTDATA.** It reads what the PivotTable shows, as Excel does,
  so it has the limits of zcel's PivotTables. A subtotal by one of
  several functions is `#REF!`, and the older form that names it
  (`"Region[North;Data,Sum]"`) is not read. Clicking such a subtotal
  while typing a formula writes a plain reference, where Excel writes
  that form and shows `#REF!`; so does clicking a table of a file that no
  longer matches its source. Values shown as a share were not compared
  with Excel, nor were the formulas Excel writes for items under names of
  their own, times, and dates grouped by days or hours. It is
  recalculated with every change, as NOW is, rather than only when its
  table changes.
- **FILTERXML.** A query is stopped with `#VALUE!` after fifty million node visits, which
  only one built to be slow reaches.
- **Regular expressions.** REGEXTEST, REGEXEXTRACT and REGEXREPLACE return
  `#VALUE!` for look-around and back-references.
- **Formula language.** The cell editor, formula bar, Name Manager,
  conditional formatting, data validation (list items too) and Find and
  Replace translate formulas. Function names are
  localised for German, French, Spanish, Italian, Dutch, Portuguese,
  Swedish, Danish, Norwegian, Finnish, Polish, Russian, Czech,
  Hungarian and Turkish (Japanese, Chinese and Korean keep the English
  names, as Excel does), and error values too, in formulas and in what
  cells show. The names of German, French, Spanish, Italian, Dutch and
  Portuguese are LibreOffice's, not checked against Microsoft's
  reference, and those of Swedish, Danish, Norwegian and Finnish only in
  part (`tools/formula_names/disagreements.tsv` says how far each was).
  Argument names in hints, structured-reference specifiers
  (`#Headers`), `#CALC!` where Microsoft gives it in English or not
  clearly, and TRUE/FALSE in cells stay English; error values and
  TRUE/FALSE typed as plain constants, copied as text or printed are
  English too. Plain numbers typed into cells still need a decimal
  point. Array constants split columns by `;` and rows by `\` in
  Turkish, as two of Microsoft's Turkish articles write them; Microsoft's
  articles in Russian, Italian and Norwegian show other separators than
  zcel uses there (`{1;2:3;4}`, `{1\2.3\4}`), which were left as they
  were. None of this has been checked against a localised Excel: the
  names come from LibreOffice's translations and the headings of
  Microsoft's function reference, the error values from Microsoft's
  ERROR.TYPE article and its articles on each error, and a name or
  separator may differ from what Excel accepts in that language.
  `tools/oracle/windows/formula-local.ps1` makes the comparison on a
  machine with a localised Excel.
- **Ranges between a spill or brackets and a cell.** `=SUM(E1#:E5)` and
  `=SUM(E4:(E6))` are refused when typed; Excel takes both.
- **Number formats of other languages.** A language tag changes names,
  digits and the calendar, and no separator: the decimal point and the
  thousands separator of a format are the system's in Excel whatever the
  tag, and zcel's are en-US. The calendars zcel does not have, which are
  Hebrew (`[$-8040D]`), the Gregorian calendar with French, Arabic or
  transliterated names (9 to 12), the lunar calendars, Saka and Persian
  (14 to 20 and 22), show Gregorian dates with the names of the tag's
  language, as every tag did before. `[DBNum4]` beside a language tag
  does nothing, as in Excel, which drops it. Three things Excel shows are
  not followed: `bbbb bb` under a `[DBNum]` tag, where Excel loses and
  doubles characters; the short names of days in the Taiwan calendar for
  en-SG and es-CU, which Excel alone has in English.
  The names are those Excel 365 showed on Windows 11 with English (United
  States) settings; a language id Windows does not know shows English.
  The Locale and Calendar type lists of Format Cells are not built.
- **Shared formulas.** A formula shares its parsed form with the copies
  beside it only when its text is exactly what copying a neighbour there
  writes. Copies that use defined names, LET or LAMBDA, table references
  or runs of sheets (`Sheet1:Sheet3!A1`) keep the list of what they read
  and are linked one by one rather than as a run, at about 320 bytes a
  formula in a filled column rather than 160. Copies whose formula names
  a sheet or a table are written out in full (Excel 365 will not open a
  shared formula that does), and so are formulas that call a LAMBDA in the
  cell, which are dynamic array formulas.
- **Functions of the Analysis ToolPak over a range** (`EDATE(A1:A3,1)`,
  `ISEVEN(A1:A3)`): Excel gives `#VALUE!`; zcel gives a result for each
  cell, and in a formula of an older file that of the formula's own row.
- **LINEST of an x that never changes** leaves that variable out as one
  the constant already covers, and gives the errors, F and degrees of
  freedom of the fit without it. Excel gives it a coefficient of 0 too,
  but still counts it, and the residual sum it reports is not that of the
  coefficients it reports.
- **CELL("row")** without a reference returns the formula's own cell, where
  Excel uses the last changed cell.
- **SUBTOTAL and AGGREGATE** treat every hidden row as filtered, because a
  file cannot tell them apart (Excel does the same after loading a file).
- **Iterative calculation** offers fixed choices of iteration limits rather
  than typed values. Saved results of iterative workbooks can differ from
  Excel's, which depend on how many recalculations ran before saving.
- **Accounting `_x` padding** is a plain space rather than the width of the
  character.

## Editing and UI

- **The order of texts.** Sorting, comparing with `<`, filters, criteria
  and lookups in sorted lists put texts in the order Excel has on a
  computer set to English: accents and case count after the letters, and
  hyphens and apostrophes last. Excel follows the system's language
  (Swedish has å, ä and ö after z), which zcel does not. Chinese
  characters go by their code points, where Excel goes by strokes or
  sounds. Excel takes `ß` for equal to `ss` and `é` for equal to the same
  letter written as two characters; to zcel they are neighbours, but not
  equal.
- **Filtered lists.** Delete, Clear, Ctrl+Enter, the Fill commands,
  formats and deleting rows take the rows that show, as in Excel. Copy
  and the format painter still take the hidden rows along, and rows are
  inserted for every row selected, hidden ones too, where Excel counts
  those that show. Deleting single cells across hidden rows is refused;
  Excel offers to delete the sheet's whole rows instead.
- **Sorting and copying.** Notes, sparklines and hyperlinks are copied,
  cut, filled and sorted as in Excel, but a transposed paste leaves
  sparklines out (Excel refuses it), and a copy pasted into another
  window brings no sparklines. Excel lets two links cover one cell, as
  when a cut, sort or Insert Cells moves a link onto part of one that
  stays; zcel's links never overlap, so the moved link takes those cells.
  Pasting cells whose link reaches into where they are pasted loses the
  link in Excel; zcel pastes it.
- **Several areas selected.** Insert Chart charts areas that close up
  into one block of rows and columns (`A1:A5,C1:C5`), as Excel does, and
  refuses the rest: areas that make no block, which Excel charts in
  ways of its own, and a block whose series would read cells that are
  apart (`A1:A3,C1:C3,A5,C5`), where Excel writes a reference of several
  areas into each series. Notes, Add Watch, error checking's menu and
  Ctrl+Shift+Enter work on the area with the active cell alone. While a
  formula is typed, Ctrl+click points at a cell as a plain click does
  and does not add a comma and a second reference. F4 and Ctrl+Y do not
  repeat a sort, typing, AutoSum, a size dragged with the mouse, or what
  was done to a drawing or a chart, nor anything while one is selected.
  They repeat what was done in any window on the same workbook, but not
  what was done in another workbook.
  Go To and the Name Box take several areas with commas, but not the
  cells two references share (`A1:C3 B2:D4`). F8's Extend Selection
  stays on until F8 or Escape; whether Excel ends it at other moments
  was not checked. The line round each area is Excel's grey, but Excel
  also leaves a white line inside it on every side, and draws the active
  cell's green line a pixel inside the cell.
- **Indent, Comma Style and Accounting.** Increase Indent and Decrease
  Indent step each cell from its own indent, as Excel's do, while the
  selection's cells differ in no more than 4,096 blocks; past that
  every cell takes the active cell's indent and a step. A selection
  that mixes right-aligned and distributed cells is put at the left, as
  other mixtures are in Excel; that one was not asked of Excel.
  Accounting's list offers the dollar and not Excel's other currencies.
- **Orientation.** Home > Orientation sets the angle, toggles it off
  when chosen again and writes it to the file. Wrapped text standing
  upright in a fixed-width font can give a row one line less than Excel
  does, and rows of level text keep their own rule on a screen that is not
  at 100%, where Excel's differ by a pixel. On a right-to-left sheet Excel
  365 cuts slanted text to a few letters; zcel draws the whole of it,
  leaning the other way as the borders do. Where filled cells of different
  angles stand side by side, which fill lies on top may differ.
- **AutoFit, Default Width, Move or Copy.** AutoFit Column Width gives a
  column of level or turned text the width Excel gives it on the same
  screen, or one a few pixels wider where zcel's letters are wider and a
  number would not fit; wrapped text at a slant is taken for unwrapped,
  where Excel's width goes by the row's height too. Default Width refuses 0, where Excel hides
  every column without a width of its own. A tab cannot be dragged to
  another window; Move or Copy Sheet has "To book" for that.
- **Page Layout's lists.** Size lists twelve common papers where Excel
  lists those of the printer; on Windows the Print page says when the
  printer does not list the one chosen. Margins has Normal, Wide and Narrow and no
  Last Custom Setting; the three presets' inches (0.7/0.75/0.3,
  1/1/0.5, 0.25/0.75/0.3) are Excel's as documented and were not read
  from a running Excel, whose page setup cannot be read without a
  printer. The Scale box is typed in and has no arrows.
- **Notes and comments stepped through.** Next Note and Previous Note select the cell and
  show its note; Excel puts the caret in the note's box. Previous and
  Next Comment go through the threaded comments in the same order, row
  by row and on to the next sheet; Excel's order among threads was not
  measured beyond that.
- **Fill > Justify.** A line may break a word earlier or later than
  Excel's when it comes within a few pixels of the selection's width:
  zcel measures the text with its own shaping, in the font of the first
  text alone, and leaves three pixels of the width free where Excel's
  margin is known only to lie between two and four. Excel keeps a line
  to 255 characters; zcel does not. Rich text comes out plain.
- **Grouped sheets.** With several tabs selected, what is typed,
  cleared, pasted, filled, formatted, sized, hidden, inserted or
  deleted goes to every sheet of the group, as in Excel. Not everything
  does: the Series dialog and the Wrap Text that a line break turns on
  reach the sheet shown only. The
  commands Excel greys while sheets are grouped (Sort, Filter, tables,
  PivotTables, charts, conditional formatting, data validation,
  comments, Protect Sheet, hyperlinks, pictures and shapes, print
  areas and others) are greyed in the ribbon and refused with a notice
  from a shortcut or a menu; the cell menu still lists them as
  available, and Excel says nothing where zcel shows the notice. The
  Notes menu was not read from Excel and stays on. The
  number format an entry keeps (`5` typed over `12%`) is kept on the
  sheet shown only. Hiding a group's sheets is one step to undo,
  where Excel brings them back one at a time. Rename acts on the sheet
  shown. A column fitted by a
  double-click on its edge takes the same width on every sheet; Excel
  fits each to its own cells (Format > AutoFit Column Width does). Cut
  cells are pasted on the sheet shown alone. Fill > Across Worksheets
  copies text, numbers and formulas as they read; rich text arrives
  plain. The sheets of a group keep their own selections once
  ungrouped, where Excel leaves them the group's.
- **Format Painter.** The pointer over the sheet is a crosshair, not
  Excel's brush. Only cells selected with the mouse are painted; Excel
  also paints a selection made with the keyboard. Data validation is
  not painted.
- **AutoSum.** Beside a table Excel proposes a structured reference
  (`=SUM(Table1[@[Q1]:[Q2]])`); zcel proposes the same cells as
  `=SUM(B2:C2)`. On a cell inside a table zcel proposes a formula as on
  any other cell, which was not compared with Excel. While a cell is
  being edited AutoSum first takes the entry, where Excel puts the
  function into it. With the proposed range pointed at, the arrow keys
  move from the range's far corner; where Excel's start from was not
  tried. Whole rows or columns selected are read to the last cell in use.
- **Clipboard.** Only text and images pass through the system clipboard:
  no HTML is read or written, so pasting from Excel or a browser brings
  text only, and a second zcel process receives text only. The text of a
  copy of more than 20,000 cells is made beside the window after Copy, as
  the clipboard cannot ask zcel for it later: for a moment (0.2 s for a
  million cells) another program pastes nothing, where Excel would make it
  wait. zcel itself pastes such a copy at once, and quitting waits for the
  text. A copy of more than 268 million cells, counted to the last row and
  column in use, has no text for other programs.
- **Typing the newer errors.** `#SPILL!`, `#CALC!`, `#FIELD!`,
  `#BLOCKED!`, `#CONNECT!` and `#UNKNOWN!` typed into a cell are errors in
  zcel and text in Excel.
- **Copying under manual calculation.** In Excel, Calculate Now and
  Calculate Sheet end the copy, and the moving border goes. In zcel the
  copy stays, and what is pasted shows its source as it then is.
- **The Office Clipboard** lists what is copied in zcel's sheets and
  entries, not in its dialogs or in other programs. Its pane is at the
  right, where Excel's is at the left, and has no options. Clear All
  leaves the system clipboard as it is, and pasting an item does not put
  it there. An item that was cut is pasted as a copy. The oldest go early
  when the copies together take more than about 256 MB.
- **Cut and paste.** A cut pasted over other cells changes the references
  to them as Excel does for the cases in
  `crates/zcel_core/tests/oracle/cut-over.txt` (`#REF!` for a reference
  wholly pasted over, a range cut into from its end made shorter, a range
  whose end rows or columns were cut following them); a range cut into
  from two sides at once, and references of several areas joined by a
  space or a comma, were not asked of Excel. References in charts to
  cells pasted over are left as they are. The
  question before dragged cells replace others is zcel's own
  box with Excel's words, OK and Cancel; Excel's "don't show again" has no
  counterpart, and the fill handle and a paste do not ask, as in Excel.
- **Rich text.** While a cell is edited its runs are drawn in the cell,
  a line per line break rather than wrapped; the formula bar shows the
  text plain, as Excel's does. Bold and the other toggles switch the
  selected characters on or off by the first one; Excel was asked
  through `Characters(start, length).Font`, which sets fonts outright,
  so that rule was not checked against its cell editor. A formula's entry has no runs: the font commands commit it
  and format the cell, where Excel disables them. Ctrl+Enter over a
  selection fills it with the text plain, and phonetic guides are
  dropped when the text is edited. Wrapped runs break where zcel's fonts
  end a line, which is not always where Excel's do, and Excel's fitted rows sometimes keep a
  blank line that zcel's do not. Fitted rows come out up to about 4%
  taller than Excel's.
- **Text drawing.** Turned text follows Excel's to a pixel or two; its
  letters are drawn as outlines, without the hints that sharpen level text.
  An underline of
  justified or distributed text stops between the words it spreads, and
  text distributed from the top of a cell to its bottom is drawn as
  centred. A plain double underline is drawn as one thick line under
  wrapped, shrunk or merged text, text in runs and text that runs over the
  next cell. Show Formulas draws every column twice as wide on the
  screen, as Excel does, but prints the columns at their own widths,
  where Excel prints them doubled (a sheet of two pages took five). A reading
  order (right-to-left or left-to-right) is kept but not drawn: text
  runs as its characters say. An accounting underline is drawn low and
  across the cell only under one line of plain text or a number; under
  wrapped, shrunk or merged text, text in runs and text that runs over
  the next cell it is a plain underline, and it does not make its row
  taller as Excel's does. Fill alignment repeats the text in the same
  cells and shows it once in the others. Center Across Selection does
  not centre wrapped or shrunk text over its cells. A superscript or
  subscript cell shows a number too wide for it whole, not as `###`. A
  gradient fill from a rectangle, or at a slant, is painted in bands a
  pixel wide, at most 128 of them.
- **Table headers.** Header text is not kept clear of the filter buttons,
  so right-aligned or long headers run under them.
- **Formatting gaps.** Pattern fills are painted in one colour, the
  pattern's blended into the fill's, on screen and on paper. There is no UI to edit custom
  fill-series lists. The Row Height
  dialog works in 96 dpi pixels whatever the screen: Excel rounds to its
  screen's pixels, so on a scaled screen it reads 18.8 points where zcel
  wrote 18.5. Sizing every column
  sets each column, not the sheet's default width.
- **Sizes of the grid.** Columns are sized from the default font's digit
  in the pixels of the screen, as in Excel; this was measured at 175%
  and follows Excel's rule at other scales. Rows are sized at 100% and
  multiplied by the screen's scale, so a default row is 35 pixels at
  175% where Excel's is 34. Zoomed sheets differ from Excel's by a pixel
  here and there. zcel's text is not fitted to whole pixels, so at 100%,
  125% and 150% an amount that just fills its column can be hashes
  (`1,000.00 €` in a column nobody has resized). Page Layout view and
  pictures of cells count columns as a screen at 100% does. A column
  narrower than 8 pixels is drawn 8 wide, though its file keeps the
  width. While several columns are sized together the one dragged follows
  the pointer, and the others take its width when the edge is let go.
  A `<col>` in a file with no width at all hides its column in Excel and
  not in zcel; Excel writes none. A drawing stands as far into its
  column as the file says and no further than the column's edge, as in
  Excel, so one moved to the edge of a column on one screen may stand a
  pixel off it on another. Row heights follow Excel's rule over the font's own tables
  where the font's file is found; the fonts Office downloads when a
  workbook names them (Aptos among them) and fonts that are not
  installed are measured as the system draws them, and may come out a
  pixel or two taller or shorter than Excel's (Aptos Narrow above 22
  points). Excel gives a row whose tallest font is not the
  book's default a pixel or two more than zcel does. A Calibri 8 row
  at 100% is 15 pixels where Excel's is 14 (Excel draws the smallest
  sizes, 7 to 11 pixels to the em, a pixel off its own rule). The
  selection's border, the fill
  handle, gridlines and header lines are counted in device pixels as
  measured at 175%; whether Excel thickens them at 200% is not known.
  The outline of copied cells does not move.
- **Scroll bars.** The share of the sheet-tab bar the tabs take (Excel's
  tab ratio) is not read from a file or saved; every window starts at
  60%. A held arrow button or track goes on scrolling while the pointer
  is off it, where Excel pauses until the pointer comes back.
- **Marks on the sheet.** The filter and validation dropdown buttons do
  not change on hover or press as Excel's do; the funnel of a filtered
  column and the grey of a resolved thread's mark were drawn by eye, not
  measured. The soft shadow round a spilled array runs along its sides
  and not round its corners.
- **Conditional formatting.** A rule's number format, and a pattern or
  gradient in its fill, are kept and saved; the number format shows, the
  pattern and gradient do not, and the dialog sets neither. When cells
  that a rule's formula reads are deleted, each cell still reading one
  goes on doing so, where Excel gives every cell of the rule `#REF!`; a
  rule reading across inserted lines is split at every line where that
  changes its formula, where Excel splits it once. A rule changed that
  way stays in its place in the list, where Excel puts it last. A bar's
  shortest and longest
  lengths are kept but not editable (Excel's dialog lacks them too). Bars
  "as the sheet reads" always grow left to right, as zcel draws no sheet
  right to left. Percentile ends of a bar with an automatic axis are drawn
  as zcel works them out; Excel draws them otherwise, unexplained. The
  axis is drawn dashed where Excel dots it. In the New Formatting Rule
  dialog an icon of an icon set is chosen by its name from a list where Excel shows a gallery of
  pictures. The dialog says what it cannot take in a line of its own,
  in zcel's words, where Excel raises a message box. "Automatic" at the
  top of a scale's or a bar's colour list is the colour Excel's dialog
  starts that place with. A data bar starts filled solid with no border,
  a 3-colour scale red, yellow and green, and an icon set as 3 traffic
  lights at 33 and 67 percent: those were set from memory of Excel's
  dialog, whose drop-down lists could not be driven to check them (the
  2-colour scale and the rules for ranked, average and duplicate values
  were checked). A pivot table's rule stays the table's when it is
  edited, and becomes one of its cells when it is given others in the
  Rules Manager; the dialog has no "Apply Rule To" choices.
- **Filters.** A column of stocks or other data types that is filtered or
  sorted by one of their fields is said to be left out when the file
  opens. The Custom Autofilter dialog's values are typed, not
  picked from the column's values as Excel's boxes offer. Filter by
  Color shows a colour's swatch, not its name; a colour scale's colours
  count as fills there, unchecked against Excel. Equals… writes a condition,
  where Excel ticks the one value in the list. The relative date periods are
  checked against Excel only for what it writes, not for which rows they
  hide.
- **Protection.** Allow Edit Ranges has no Permissions… (Windows
  accounts allowed to edit without the password); what a file keeps of
  them is kept. Its changes, like protecting, clear the undo history;
  whether Excel's do was not checked. A range unlocked with its password
  stays unlocked across Unprotect only until the sheet is protected
  again, as in Excel. Where only unlocked cells may be selected,
  the mouse can still drag a selection over locked cells, and Page Up,
  Page Down and Ctrl+End do nothing. A file that lets only locked cells
  be selected (no Excel dialog writes one) is treated as letting nothing
  be selected. The fill handle on a protected sheet is still checked
  only when released, since which cells it fills is not known before.
  Format Cells can still change the Locked flag where formatting is
  allowed. Protecting clears the undo history, as in Excel. Most of what
  a protected sheet refuses (fonts, fills, alignment, number formats,
  sorting and filtering, validation, outlines, tracing) is enabled in
  the ribbon and answered with a notice, where Excel greys it.
- **Tables.** With sheets grouped, an entry fills a table's column on the
  sheet in view only; what Excel does was not measured. What named a
  table or a column of it that was deleted keeps the name, shows an error
  and is saved with it, where Excel writes `#REF!`; Excel opens such a
  file without complaint. A row added at a table's end is taken in by the
  formulas of its totals row that name all of its rows by their place; Excel
  does so in every formula and name of the workbook. A table's name typed in other letters (`sales`) keeps them,
  as names do, where Excel writes the table's own. Where a
  table is to move down for its header row and a merged cell lies across its columns below, zcel refuses where Excel
  unmerges it. A table style's element takes a font style and colour, borders and a
  solid fill. What else a file's element has (a pattern or gradient
  fill, a border set to none over another element's) is saved as the
  file had it, to the letter, until that element's format is changed
  in zcel, which then writes only what it models; it is not drawn. The
  lines between an element's cells can be read and kept, not set in
  the dialog. The New
  Table Style dialog's words and the messages for a name refused are
  from memory, not read from Excel, and so are the PivotTable's.
- **The buttons and menus at the cells.** What Paste Options offers, in
  which order and by which letters, and when the three buttons go away, are
  from memory: watching Excel there takes the clipboard. In zcel a button
  goes with the next change, Undo, typing or Esc. Its choices are words,
  where Excel shows small pictures and a preview. AutoFill Options comes up
  after a drag of the handle or a double-click on it, not after Fill Down.
  Where cells dragged with Shift leave a gap in other rows or columns than
  they go to, it stays open. In the menu of the fill handle Flash Fill has
  another letter, as Excel's is also that of Fill Formatting Only, and the cells'
  menu has no Quick Analysis. With a screen reader Ctrl alone, which stops
  its speech, does not open Paste Options; Alt+Shift+F10 does. While another
  zcel makes the text of a large copy, pasting it here says to try again in
  a moment, and other programs find the clipboard empty.
- **AutoFill** gives Excel's cells for 3,900 fills watched
  (`tests/oracle/fill-kinds.txt` and `fill-more.txt`). Fill Weekdays from
  names of days that do not go forward or are of a weekend, or from dates a
  month but for a day or two apart that end in February, differs.
- **Insert and Delete Cells.** Where a merged cell lies across the moving
  cells' edge, Excel offers to unmerge it and zcel refuses. The inserted
  cells take the format of the cell above them or to their left, and of the
  borders those the cells on both sides have, as Excel's do
  (`tests/oracle/insert-formats.txt`), and so do whole rows and columns, with
  the height or width set by hand. A line between two rows that Excel keeps
  on both of them zcel keeps on one, so where only that line is there the
  row inserted has it on one side. Conditional formats and data validation
  are not spread into what is inserted after their last cell.
  Formatting past the last value or note in the moving lanes stays where
  it is. Deleting a table's totals row, or all of its
  data rows, by Delete Cells is refused, and structured references to
  table columns deleted that way are not rewritten to `#REF!`. An editable
  range all of whose cells are deleted is dropped.
- **Navigation pane.** A row has no menu (Excel's renames, deletes and
  hides), and a name whose range a formula works out, as with `OFFSET`,
  is not listed. A sheet lists its first 300 things and says how many
  more there are; the search finds those too. A hidden sheet is listed
  but has to be unhidden before it can be gone to. A sheet of more than
  20,000 cells is read behind the pane, which shows what the sheet had
  until that is done.
- **Split panes and windows.** Freeze Panes on a split view freezes from
  the sheet's first row and column. With two windows on one book, reloading
  after an outside change replaces the book in both. Excel saves the view of every window and which are hidden; zcel saves
  the first window's, and opens one window for a file with several.
- **Window commands.** Arrange All, Hide, Unhide and View Side by Side
  work on Windows only: GPUI, the toolkit zcel is drawn with, has no way
  to move or hide a window, and zcel asks the system itself only there.
  Hiding the last window opens an empty workbook, where Excel leaves a
  window without one.
- **Title bar.** zcel draws its own. On Windows the snap layouts over
  Maximize rest on the hit test Windows asks, which is answered, though
  the flyout itself was not watched appearing. The window's top edge
  resizes it within a few pixels of the top, across the caption buttons
  too, but its top corners only at the window's very corner pixel (GPUI's
  hit test); the side edges, outside the window, take their corners as
  Windows does. While a dialog or a question is open
  the title bar does not drag the window or act on its buttons, as
  Excel's does not, and a screen reader's press on them, on the ribbon
  or on the status bar waits too. The macOS and Linux title bars were written from
  GPUI's source and have not been run: on Linux the window has no
  shadow or rounded corners, and where the compositor keeps its own
  title bar the search box sits at the right end of the ribbon's tabs,
  and is left out when the tabs leave it no room or only the ribbon's
  line shows (Full-screen mode).
  `ZCEL_SYSTEM_TITLE_BAR` in the environment gives the system's title
  bar back. There are no Undo and Redo history lists, no AutoSave
  switch and no account control.
- **Search.** The search box finds commands by name, among those the
  ribbon's tabs shown, File's menu and Ribbon Display Options hold (a
  contextual tab's only while it shows); it does not search the sheet (that is Find), the help or
  recent files, and it has no suggestions before something is typed.
  Ctrl+Z and Ctrl+Y do nothing in it or in the name box: the fields
  keep no history of their own, and the sheet's is not theirs.
- **Page Layout view.** A page holds the rows and columns zcel's
  pagination gives it, which can be a column or a row more than Excel
  fits for a given printer. Rows and columns to repeat at the top and
  left (Print Titles) are not repeated on the later pages of the view,
  and the print area is not marked, as in Excel's view. A drawing, a
  merged cell or a chart that lies across two pages is drawn stretched
  over the gap between them, where Excel draws it in two parts. While a
  header or footer is typed its font and colour codes show as codes
  (`&"Arial,Bold"`, `&K`), and Excel's formatting of selected header
  text with the Home tab is not there. Format Picture of the Header &
  Footer tab has Excel's two tabs, Size and Picture, on one page, without
  "Relative to original picture size"; a crop is counted on the picture
  at its own size, as `PageSetup.CropLeft` counts it. Picture replaces a
  section's picture without asking. A header's picture stands on the
  text's baseline, where Excel's PDF has it about 2 points lower beside
  text; it is as large as `PageSetup` says, where Excel's PDF draws it
  1% wider and 5% taller than that. In Page Layout view it shows in its colours when the sheet
  prints in black and white. A picture whose code is deleted stays in
  the file, as in Excel.
  The ready-made headers and footers are Excel's without the ones that
  name the user, and were written down rather than read from Excel's
  list. The rulers measure in centimetres
  unless the system's region is the United States, Liberia or Myanmar;
  a measurement unit chosen apart from the region is not read. A
  margin is dragged on the ruler only, not on the page, and the header
  and footer margins are set in Page Setup. A custom view does not
  keep whether the white space is hidden or the rulers show. A click
  in a margin or
  between two pages selects the nearest cell.
- **Right-to-left sheets.** The window mirrors a right-to-left sheet;
  the printed page and the PDF do not, and neither does the picture
  Print Preview shows: they lay the columns out from the left. The
  sheet tabs and the horizontal scroll bar keep their places at the
  bottom of the window, where Excel swaps them. Page Layout > Sheet
  Right-to-Left is always shown, where Excel shows it only when a
  right-to-left editing language is installed; its KeyTip is zcel's
  own. There is no option for the direction of new sheets: a new sheet
  runs from left to right, Excel's default. Which way a text runs is
  the text system's: zcel has no bidirectional algorithm of its own,
  and only decides the side a text stands at, from its first letter,
  where Excel uses the first character with a strong direction, which
  comes to the same but for marks and rare scripts. An indent is kept
  at the side the text stands at. The entry box of a cell edited in
  place grows to the right. Icon sets keep their icon at the cell's
  left. Sparklines and pictures are not mirrored, as in Excel. The
  Left Border and Right Border commands set the file's left and right
  sides, which a right-to-left sheet draws at the other side, as it
  draws a file's; which side Excel's commands set there was not
  measured. Ctrl with an arrow was measured in Excel through End and
  the arrow only. The direction is not read from `.xls` workbooks, and
  a custom view does not keep it, as Excel's file has no place for it
  there.
- **Views.** In Page Break Preview the automatic breaks
  are where zcel's pagination puts them, which can be a column or a
  row from where Excel puts them for a given printer; a break dragged
  to the edge of the window scrolls the sheet only as the pointer
  moves, not while it rests there; and
  a custom view does not keep which view a sheet was in. A book has one record of each sheet's zoom,
  headings, gridlines and zeros: of two windows on it, the headings,
  gridlines and zeros follow each other, where Excel keeps them apart,
  and a save writes the zoom of the window saved from. Focus Cell offers the ten theme and ten
  standard colours by name, without the theme colours' shades, and
  its colour goes back to green when zcel is started again. Zoom to
  Selection picks a percentage a point or two
  from Excel's for some ranges, zcel's columns and rows not being
  rounded as Excel's are. A custom view keeps the size and place of the
  window for Excel, but showing it does not move zcel's window; the views
  a file has of its chart sheets stay in the file as they were. Rows and
  columns Excel froze out of sight are shown with the frozen ones, and
  the saved file has them so too. Of a split view only the selection of
  the pane in use is saved, and of a frozen one not that it was split
  before. The
  status bar has no resize grip.
- **Insert Function.** Function Arguments describes an argument by its
  kind only, with no text of its own for each; INDEX and the other
  functions of several forms show one form, without asking which; a
  whole column's value is written from its first 64
  rows. The search looks for the words in zcel's own names and
  descriptions. The Function Library's menus name the functions in
  English whatever the formula language.
- **Go To Special.** Objects, Precedents and Dependents are disabled. Last cell does not count cells that are only formatted.
- **Quick Analysis.** Its pictures are zcel's own. The choices for a
  PivotTable and those that open a dialog show nothing on the sheet first,
  nor does one that takes longer than 150 ms. Greater Than, Less Than, Equal
  To and Text Contains ask in the bar of conditional formats, not in a
  dialog. Totals replace what is under or beside the cells without asking;
  whether Excel asks was not measured. A column of totals beside a part of a
  table's rows gets zcel's name for a new column, where Excel may go on with
  the names before it (Mar after Jan and Feb). When Excel's button goes away
  beside the other buttons at the corner was not measured.
- **Keys.** Ctrl+6 hides the drawings of the window it is pressed in and
  is not saved with the workbook, where Excel saves it. Ctrl+F2 edits the
  cell as F2 does and does not go to the formula bar. Ctrl+Shift+' puts a
  date that a formula gives in as its number. Insert and Delete Cells
  offer the way that suits the selection's shape first; which one Excel
  offers was not measured. Paste Name (F3) has no Paste List. Scroll Lock does nothing (waiting
  on GPUI, which does not report it). F1, Ctrl+F7, Ctrl+F8, Ctrl+Alt+P,
  Ctrl+Shift+F10 and the keys of macros, Power Query and Copilot do
  nothing. Shift and the wheel over an outline do not fold it. On a
  French keyboard Ctrl+6 deletes cells, as Ctrl+- does: the key is the
  one of the `-`, which cannot be told from that of the numeric keypad.
- **Formula bar.** The bar grows with an entry of several lines even when it
  is not expanded, which Excel's does not, and has no scroll arrows.
- **Sheet tabs.** The tab scroll buttons move one tab; Ctrl+click and
  right-click on them do nothing.
- **Panes by keyboard.** F6 goes round the grid, the task pane while
  one is shown, the status bar, the title bar and the ribbon; the order
  was not checked against Excel's, and the formula bar and the sheet
  tabs are not stops. Split panes are not stops either.
- **The backstage view.** File has Home, New, Open, Info, Save, Save
  As, Print, Export, Close and Options; Share and Account are not
  there. The
  recent list cannot be searched, pinned or filtered, and there are no
  Favorites or shared files. Save As lists folders (the workbook's
  own, Documents, Desktop and those of the recent files) rather than
  the files of the folder, and anywhere else is reached through
  Browse. Info shows the protection of the sheet and the workbook and
  the properties, and Check for Issues as two buttons, not Excel's
  Version History. The arrows move over the navigation and Enter shows a page, where Excel shows it as the ring arrives. The
  view starts under the title bar, which keeps its search box. In a
  small window the Save As form does not scroll
  sideways and the navigation does not scroll, so part of them can be
  out of reach.
- **Printing from the backstage.** On macOS and Linux the Print page
  leaves copies, the choice of printer, a range of pages, two-sided
  printing and collation to the system's print dialog and shows them
  disabled. On Windows it has them, but not Printer Properties, so
  what only the driver knows (trays, colour, staples) is as set in
  Windows. The range of pages counts the pages as the preview does, from
  1, whatever first page number the sheet has; that Excel does the same
  was not checked. There is no Ignore Print Area, no Show Margins and no
  Zoom to Page, and the settings are one line each, without Excel's
  pictures.
- **Options.** The dialog has four of Excel's categories and only the
  settings zcel has: the ribbon's display and the Office Theme
  (General), calculation and the formula language (Formulas),
  AutoRecover (Save), and for the sheet shown formulas, page breaks
  gridlines, headings, zeros and the formula bar (Advanced). AutoRecover is every minute unless set
  otherwise, where Excel's is every 10. The page-break switch is the
  window's, not kept with the sheet.
- **Task panes.** PivotTable Fields is Excel's live pane. Ticking a
  date field puts Years, Quarters and Months in Rows, all expanded;
  Excel adds the date itself under them and shows the years collapsed,
  which zcel has no state for. In the field list's Tools menu, Expand
  All, Collapse All and Group Related Tables are disabled. The Comments pane lists the threads of the
  sheet shown with Reply, Resolve and Delete; a comment cannot be
  edited there, a reply mentions no one, and there is no filter. There
  is no Format Chart Area pane yet (the chart's options are in Edit
  Chart). A pane cannot be undocked, moved to the left or closed from
  a Task Pane Options menu, which is not there; its least width and
  the sheet's are zcel's own numbers.
- **The ribbon.** KeyTips: the title bar's badges
  are those of Save, Undo and Redo (1, 2, 3; Excel numbers AutoSave
  first and has badges on the search box and the file name too);
  Ribbon Display Options has its badge (Z R) among a tab's commands,
  where its button is. A menu opened by a KeyTip underlines access
  letters where Excel puts further badges on the items; on the Home
  tab's menus they are Excel's letters, on the other tabs' menus the
  menus' own, which may not be. Of the Excel 2003 menu
  sequences zcel takes those of commands it has (Alt+E, S; Alt+D, S;
  Alt+D, F, F; Alt+I, R; Alt+O, E; Alt+T, O; Alt+V, Z and their like).
  While a cell is edited zcel leaves
  Cut, Copy, Paste, the font commands, Clear, Find & Select, Format and
  Switch Windows enabled, as Excel does; Excel also leaves AutoSum, the
  function library and Arrange All, and Clear All in
  Clear's menu, which zcel disables since it does nothing during an
  entry. Borders' command half applies the border last chosen from its
  menu, and is disabled until one is; Excel's applies Bottom Border,
  which zcel lacks. There are no KeyTips on macOS. The
  badge is the one of Excel's light theme in both themes. Contextual
  tabs: a picture inserted selects Picture Format, which was not
  tried in Excel. The Font box takes any name typed, installed or
  not, and completes the first font that begins so; what Excel does
  with a name it does not know was not tried. Table Design's, Sparkline's and Chart Design's galleries show
  one row of styles and Cell Styles two, without scroll buttons. The
  colours Font Color, Fill Color and Borders repeat are each window's
  (in Excel all its windows share them) and are not kept between
  runs. The Font Size box takes whole and half sizes and refuses
  others in silence; Excel takes 10.2 and says "Font size must be
  between 1 and 409 points." The Number Format box applies a format
  code typed into it, which Excel's did not when tried. With the
  keyboard on the band, Left, Right and Tab go along the controls in
  the model's order, Up goes to the tab and Down opens a menu or
  list; in Excel the four arrows move by rows and columns, Down and
  Up step a combo box through its list, and Alt+Down opens. Twenty-five commands show a Fluent
  icon standing in for one still to be drawn, and a command zcel
  lacks may show its label alone. When the window is too narrow even
  for every group folded, the band scrolls under an arrow at each
  end; the arrows were not compared with Excel's. Full-screen mode
  hides the ribbon and makes the window full screen; the status bar
  and formula bar stay, and the three dots Excel shows at the top are
  a thin line (F6, F10 or Alt shows the ribbon). Hide Quick Access
  Toolbar is not in Ribbon Display Options. To a screen reader a
  split button is a group holding its two halves and a gallery a
  list; access keys and shortcuts do not reach UI Automation (an
  accesskit limit); the styles a gallery shows in the band are not
  keyboard stops. Not checked: Narrator, NVDA and Orca on the ribbon,
  and the ribbon on macOS and Linux.
- **Menus.** The in-window menu bar is drawn only when `ZCEL_MENU_BAR`
  is set. Its keyboard handling (Alt, F10, access letters, arrows) is
  tested on its state, not by keys pressed in a window.
- **Dialogs and the keyboard.** Tab goes through a dialog's controls in
  the order they are made, which follows Excel's where the dialog was
  rebuilt (see below). A dialog opens with the focus on its first text
  field, or on no control when it has none, where Excel starts on the
  first control or, in Sort, on OK. The Find, Link, Note and rule bars
  keep their own keys, and the AutoFilter menu and print preview draw
  their own controls. Questions such as the save prompt are drawn in
  the window on Windows and Linux, so they cannot be moved out of it. A
  box that scrolls (Protect Sheet's allowances) does not scroll to the
  control the keyboard reaches.
- **Rebuilt dialogs.** The dialogs follow Excel's layout as measured in
  Excel 16.0.20625; they are drawn inside the window and are not
  resizable. A control Excel has and zcel lacks is drawn disabled. By
  dialog:
  - *Sort.* The orders are Excel's for the cases in
    `crates/zcel_core/tests/oracle/sort-keys.txt`. In place of Excel's
    "Custom List…", which opens Custom Lists, the Order box lists every
    custom list, forwards and backwards; a list is made in File >
    Options. An icon is named by its place in its
    set ("Icon 1 of 3", the lowest values' first) where Excel shows the
    picture alone. Sorting left to right moves each column as a copy and
    paste would, so it is refused on a protected sheet, in a table and
    over merged cells, where Excel takes merged cells of one size.
    Column widths, hidden columns, validation and sparklines stay, as in
    Excel; sorting rows moves their validation, which Excel leaves.
    Columns are listed as
    "Name (A)" where Excel shows "Name". The selected level follows the last level
    clicked or changed, not the keyboard's focus.
  - *Data Validation.* "Apply these changes to all other cells
    with the same settings" is greyed for a cell without settings, and
    Cancel selects what was selected before it was ticked; neither was
    checked in Excel. The Error Alert page has no picture of the
    alert's icon. The labels of the Date, Time and Length fields for
    "equal to" were not measured and are zcel's guess at Excel's.
  - *Page Setup.* Print quality, Options, Comments and notes and, in
    the Header and Footer dialogs, Format Text are disabled. A header's
    sections are typed on one line each, with Excel's codes shown as
    codes. The margins' picture does not show the margins moving.
  - *Paste Special.* Paste Link is for cells copied in the same
    workbook. A copy from another window brings no merged cells.
  - *Copy as Picture, Paste > Picture.* The picture is an image of two
    dots to a pixel where Excel's is a metafile, which stays sharp at any
    size. As shown when printed, it is as large as the cells print, where
    Excel's is a little larger than they are on the screen. Whole rows and columns are pictured
    as far as the sheet is used, and cells more than 16,384 pixels wide or
    tall not at all; what Excel does with those was not measured. Controls
    are left out of a picture of drawings. Paste > Picture is for cells
    copied in the same workbook.
  - *Linked Picture.* Paste > Linked Picture is for cells copied in the
    same workbook, and there is no Camera button. The cells a linked
    picture shows cannot be changed: the formula bar does not show its
    formula. One of a file, the Camera's too, shows the image saved in it
    until something in the workbook changes. One whose cells are deleted,
    are in another workbook, or are more than sixteen million pixels
    stays as it was drawn last. On another sheet than the one shown it is
    drawn again when that sheet is shown, and before a save, a print or
    an export. An `.xlsb` file has linked pictures for Excel, but
    zcel does not show those of one it opens; an `.ods` file is saved
    without them, which the save says.
  - *Create from Selection, Define Name, Use in Formula.* A name
    that is there already is defined anew without the question Excel
    asks first. A label that makes a name with `\` or `?` in it
    (`a\b`), which Excel allows, makes none, and zcel says
    how many were left out. Paste Names (F3) is not there. The sides ticked when the dialog opens are those Excel's
    object model picks for the selection, which were not compared with
    the dialog itself.
  - *Name Manager.* One name is selected at a time. The comment's box
    is one line, and tables have none. Delete asks first; Excel's
    question was not seen, so its words were not checked. What uses a
    name follows when it is renamed, as in Excel, with these
    differences. Where the new name is one a sheet has too, what uses the
    workbook's there is written with another sheet before it
    (`=Sheet2!Tax`) and gives what it gave; Excel shows `=Tax`, gives the
    same, and reads the sheet's once the file is saved and opened again. Where
    a sheet's name comes to hide the workbook's, formulas read the nearer one
    at once; Excel does so only after saving and opening. A name that would
    make a formula longer than 8,192 characters is refused; Excel takes it,
    and then does not save the workbook as `.xlsx`. In another open workbook
    such a formula keeps the old name and shows an error, and so does one
    that Undo brings back there after the renaming. A name
    formulas already ask for (`=Tax` showing `#NAME?`) can be given, and
    they find it; Excel refuses it. Beside a variable of `LET` or
    `LAMBDA` spelt like the new name, zcel writes `Sheet1!Tax` for the
    name, where Excel shows two alike; it reads such formulas of Excel's
    files the same way. A `LAMBDA` called so, `Sheet1!AddOne(3)`, is saved
    as its value in `.xlsb` and `.ods`, and saving says so. An unqualified name in the definition of another
    is looked up from the sheet of the formula that uses it, where Excel
    always means the workbook's, so the two differ where a sheet has a name
    spelt like the workbook's. `[0]!Tax`, as Excel's files write the
    workbook's name `Tax` once typed with the workbook before it, gives
    `#REF!`. A workbook that reads a renamed
    name follows without a step of its own to undo, and only while it is
    open. A print area or titles renamed to another name, or a name
    renamed to one, leaves the formulas that use it. The names of tables
    are listed, as in Excel, and can
    be renamed, with the formulas that use them. A value of many cells is cut after 255
    characters. New Name does not take a name that is there already;
    Excel leaves such a name as it was too, and what it says then was
    not seen, so the words were not checked.
  - *Calculation Options.* A dialog of its own holding the Calculation
    options of Excel's Options. Partial and Recalculate workbook before
    saving are disabled. Maximum Iterations is a field, not a spin box,
    and both limits are disabled until iterative calculation is on.
  - *Protect Sheet, Protect Workbook, Allow Edit Ranges.* The password
    is typed again in the same dialog, where Excel asks in Confirm
    Password. Protect worksheet and contents of locked cells,
    Structure and Windows are fixed. Permissions, Paste
    permissions and Apply are disabled; each change to the ranges is
    made at once, and Cancel does not take it back (Undo does).
  - *Create Table.* The table's name is not asked. Renaming a table and
    choosing its style are dialogs, where Excel uses the ribbon.
  - *Text Import.* One page with combo boxes, where Excel has a wizard
    of three steps with a box for each delimiter.
  - *Sparklines.* Sparkline Options gathers what Excel puts on its
    Sparkline tab and in Hidden and Empty Cell Settings and Sparkline
    Date Range.
  - *Charts.* Insert Chart has Excel's two pages. Recommended Charts
    follows rules measured on some hundred and sixty blocks of cells;
    between and beyond their sizes the order may differ from Excel's. It
    leaves out maps and the PivotCharts Excel makes of a list whose names
    repeat, and Change Chart Type has no such page. All Charts has the
    types zcel draws, their subtypes without 3-D bubbles and pies of
    pies, and one preview, where Excel shows the data charted by rows and
    by columns; there is no Recent or Templates.
    The menus of Insert > Charts name the subtypes and do not picture
    them. Edit Chart is zcel's own arrangement; the chart types in its
    gallery are named, not pictured.
  - *AutoFilter.* The flyout is Excel's in content and width. Sheet
    View is shown disabled; the flyout has no resize
    grip, its list is as high as Excel opens it or as the window leaves
    room for. Ticks of dates are written in the form Excel 2007
    introduced, which every Excel reads; today's Excel writes an
    extension of it, and calls its own file damaged where blanks are
    ticked beside dates. The colour submenus hold what Excel's do in
    its order, but name a colour by its number and not as "RGB(255, 0,
    0)", nor an icon by Excel's words ("Red Down Arrow"). Their sizes and
    the Date Filters submenu were not measured: zcel's are its own arrangement of the same choices, and
    the items of a conditions submenu have no access keys. Custom
    AutoFilter's values are plain fields where Excel has combo boxes
    listing the column's values. The first condition has no blank
    choice.
  - *Find and Replace.* The tabs have no access keys. Options has no
    Format buttons: a search cannot be narrowed by format. Look in
    offers Formulas and Values, not Notes or Comments. Looking in values
    finds cells in hidden rows too, which Excel leaves out. Find All lists
    sheet, cell and value in one column where Excel has six, and the
    list is not sorted by a click on a heading. A search that finds
    nothing is said in the status bar, not in a message box. The count
    of matches under the buttons is zcel's own. Only the Replace tab
    was measured in Excel; the Find tab is laid out from it.
  - *Go To.* The list has the names that stand for cells; Excel also
    lists tables and the places gone to before. Special is disabled.
  - *Insert Hyperlink.* Text to display and Address only: no Link to
    bar, no file browser, no ScreenTip and no Bookmark. A place in the
    workbook is typed into Address.
  - *Message box.* One mark, a disc in the brand colour with "i" or
    "!", where Excel has an icon for each kind of message. The box is
    not dragged.
  - *PivotTables.* The dialogs are laid out as Excel's, and what zcel
    does not do is shown disabled in them: adding the data to the Data
    Model (PivotTable from table or range); and in
    PivotTable Options the tooltips, refreshing as the data changes, and
    what Excel itself has for OLAP sources only (subtotals of filtered
    page items, items with no data on rows and columns, editing values).
    The description under Alt Text is typed on one line.
    Connection Properties and Enable Selection are disabled too. Grouping's
    units are check boxes, not a list, and a field that is neither dates
    nor numbers opens it with its items to tick. Calculated fields and
    items already there are picked in a box of their own, not from the
    name's, and Insert Calculated Item lists the items of its own field
    only. The ribbon's PivotTable Name and Active Field boxes show the
    names and open the dialog they are changed in; nothing is typed in
    the ribbon. Group Field can be pressed on any field and says when it
    has no dates or numbers, where Excel disables it.
  - *Conditional formatting.* In the Rules Manager a wrong "Applies to"
    is said and stays to be mended, where Excel quietly puts the old one
    back. Move Up and Move Down go past the rules of the sheet that the
    list leaves out. While New Rule or Edit Rule has its dialog
    open the manager is hidden, where Excel leaves it behind the
    dialog. Duplicate Rule puts the copy just before the rule copied,
    which was not checked against Excel. The Stop If True
    box carries its words in each row.
- **Screen readers.** The window, its menus, dialogs and the cells on
  screen are read through the platform's accessibility interface,
  checked by program on Windows only; nobody has listened with Narrator
  or VoiceOver yet. The window itself is announced as a "region"
  (waiting on GPUI and AccessKit), keyboard shortcuts are not told, and
  a text field's caret and selection are not. A press of a control
  behind an open dialog, those of a dialog under another among them, or
  of a task pane behind the backstage view, does nothing, where Excel's screen reader cannot reach it at all.
- **Opening a file a window has open.** The window comes forward, and
  asks before reading the file again if it has changes, as Excel does;
  Excel also refuses to open a different file of the same name, which
  zcel opens.
- **A file somebody else has open.** Excel's File in Use, Notify and
  read-only are there, and Excel and zcel see each other's files on
  Windows. The owner file zcel leaves beside an open workbook (`~$name`,
  hidden) holds the user name of Options > General, which is the name of
  the system's account until one is typed there: whoever can read the
  folder can read it, as with Excel's. It goes when the workbook is
  closed. One that a computer left behind as it went down is replaced when
  zcel next opens the workbook, where Excel leaves it there. On macOS and
  Linux no program can keep another from writing a file: zcel sees an
  owner file and other zcels, Excel sees neither the lock nor a name, and
  an owner file left behind by somebody else keeps the workbook read-only
  until it is deleted. Excel's questions were not watched but written from
  memory, and are not in its words throughout. When Notify offers a file
  that was changed meanwhile, Read-Write reads it again and drops the
  changes made here, after saying so. There is no Open Read-Only in the
  Open page, no password to modify, and no co-authoring.
- **A file changed by another program.** What tells is its length and the
  time it was written, so one changed to the same length within the clock
  of its disk is not noticed (two seconds on FAT). Where the disk cannot
  keep a file's own access rights through a save, the file gets those of
  its folder, and the status bar says so. A file with two names (a hard
  link) is two files once one of them is saved to, as in Excel. If the
  computer stops in the middle of a save, or another program holds the old
  file for longer than half a second as it ends, a `.zcel-` file ending in
  `.tmp` can stay in the folder; the workbook itself is whole. The owner of the file, when that
  is another account, was not tested, nor was a file server that is not
  Windows.
- **After a crash.** Unsaved changes are written to the recovery copy
  only with AutoRecover on, and as the window last drew them: a change
  made by the command that crashed is lost. zcel does not tell the
  crash to anyone, and does not offer Excel's Document Recovery pane:
  each recovered workbook opens in a window with a notice. A copy holds
  what a save would have kept: of a damaged file it can be without what
  could not be read, which the notice names, and which the file itself
  has until you save over it.
- **Waiting on GPUI.** Pinch to zoom, file-type filters in the Open
  dialog and the macOS proxy icon are not available.
- **Themes.** Office Theme offers Excel's Use system setting, White and
  Black; Colorful and Dark Gray are not offered, and the dark-cells
  option of Excel's Black theme is not there, so the sheet stays white.
- **Workbook themes.** The Themes, Colors and Fonts galleries of Page
  Layout list what is installed with Excel: the themes it fetches
  online (Banded to Wood Type) are not there. A theme's picture has a
  band of the theme's dark colour where Excel has a picture of the
  theme's own. The pictures some themes fill shapes and backgrounds with
  are Microsoft's and are not in zcel: Integral, Ion, Ion Boardroom and
  Organic have a plain fill of the shape's colour there, and the Effects
  gallery is without Grunge Texture, which is such a picture. The pictures
  in a theme file a person opens are kept and written into the workbook,
  but zcel draws the plain colour for them. The shadows, glows and bevels
  of a set of effects are written and not drawn, so sets that differ in
  those alone look alike in zcel.
  Colours, fonts and themes made in zcel are kept in its configuration
  folder (`themes/Theme Colors`, `themes/Theme Fonts` and `themes`), as
  files Excel can read, not in Office's own folder: neither program lists
  the other's. A theme file is written without the preview picture Excel
  puts in. Workbooks in a set that is edited or deleted keep it as it was,
  as in Excel. A colour is chosen in Create New Theme Colors from the
  palette of the other dialogs, not from Excel's theme colours. The Font
  box of the Home tab lists the theme's two fonts first, without Excel's
  headings Theme Fonts and All Fonts and without the fonts drawn in
  themselves. Only the pointer tries a theme on the sheet; the arrow keys
  move over the gallery without it.
  Charts already there are not restyled by a new theme.
- **Contrast themes.** Only Windows' contrast themes are followed, read
  from the registry; nobody has turned one on to compare zcel with
  Excel (the mapping is `docs/design.md` section 7, and
  `ZCEL_APPEARANCE=contrast` shows it with Night sky's colours). zcel
  learns of a contrast theme turned on or off while it runs when its
  window is next activated, not at the moment of the change. An item
  under the pointer or selected is drawn in the highlight colour mixed
  into the window colour, as far as the window text still reads on it,
  where Excel draws it in the full highlight colour with the
  highlight text colour. Buttons have no border of their own in the
  window text colour, and button faces are the window colour rather
  than the system's button face. On macOS "Increase contrast" and on
  Linux the desktop's contrast setting are not read (GPUI exposes
  neither), so zcel draws its light or dark theme there.
- **Motion.** Menus, dropdowns, dialogs and panes animate as they
  open but close at once, hover and pressed colours change at once
  rather than over 100 ms, and a submenu opening inside a menu that is
  already open does not animate (waiting on GPUI; see the roadmap).
  Reduced motion is read from Windows' Animation effects setting only;
  on macOS ("Reduce motion") and Linux it is not read, and
  `ZCEL_REDUCE_MOTION=1` turns animation off on every system.

- Format Cells shows these of Excel's controls disabled, as zcel has
  not what they set: Justify and Distributed (vertical), Justify
  distributed, the Locale of dates and times, and One color and Preset in
  Fill Effects. A selection whose cells differ shows so for its borders
  only; the other boxes show the active cell's. A format deleted on the
  Number page goes when OK is pressed, with the rest, and can be undone,
  which Excel's cannot. For a conditional format there are no gradients
  and no diagonal borders. The orientation dial settles on every 15
  degrees when it is dragged; a degree between is typed. The Symbol box lists
  ten of the some 300 currencies Excel's lists (none, $, $ English
  (United States), the pound, the two yen, the two Euro forms, and the
  euro of France and Germany), in the codes Excel writes for them; a
  code with another symbol opens in Custom. The Date and Time lists are
  those of an English (United States) system, as zcel's system is.
- Access keys are always underlined in dialogs, not only while Alt is
  down as Windows does by default: zcel keeps them in sight, as Windows
  does with its "Underline access keys" setting on. A dragged dialog
  returns to its place the next time it opens. In a window too low for a
  dialog the whole dialog scrolls, title row and all.
- The Font page lists every font of the system, some 600 on a Windows
  machine, as rows drawn on every frame; the page is not virtualised
  (see the roadmap for the time it takes).
- The mini toolbar appears with the cell's context menu only, not after
  a selection with the mouse, and closes with the menu once a tool is
  used. Accounting Number Format and Comma Style are shown on it
  disabled.
- Spelling stops at the words Excel stops at but for what the two
  dictionaries differ in: zcel's (SCOWL's, with some words of
  spreadsheets and business) knows fewer names of people and places and
  fewer brands, and takes some abbreviations without their full stop
  (`etc`, `mgr`) that Excel stops at. Each change is a step to undo of
  its own, where Excel makes all of a run one step; changes to a header
  or footer are no step, as nothing of the page's setup is, and only the
  dialog's Undo Last takes them back. Undo Last also takes back every
  Ignore and Add, Excel's only some. A word typed over the wrong one is
  put in without being looked up. The cells of a PivotTable are passed
  over, and so are the captions of form controls, which Excel checks.
  The spelling of another language needs a Hunspell dictionary in UTF-8
  or Latin-1 where the system, LibreOffice or the `dictionaries` folder
  beside zcel's settings has it; the dictionaries of Windows and of
  Office are not read. There is one custom dictionary, and Excel's
  choices for French, Spanish and other languages are not there.
- Dialogs other than Format Cells have the new frame, buttons and marks
  but keep their old arrangement of rows; `ROADMAP.md` F2 lists them.
- Insert > Symbol. A symbol put in a text box or shape is in the text's
  own font, as such a text has one font in zcel, so a character of
  Wingdings is a letter there; in a formula too, as in Excel, whose
  formulas have one font. A character past U+FFFF is listed, and its code
  has five digits or six. The names are those of Unicode 17.0, so a
  character Excel's own list is older or newer than may be called
  otherwise. Which character Excel inserts for each of the special
  characters and for those of a font of symbols was not compared: zcel
  inserts Unicode's for the first, and the font's own code for the second.

## Charts, drawings and pivot tables

- **Charts** can be made from a selection (columns, bars, lines and
  areas, stacked and 100% stacked too, lines with markers, pies,
  doughnuts, scatter charts with straight and smooth lines, radars,
  bubbles, stock charts, contours and combinations), and their kind, title and legend edited, series added
  and removed, the ranges they read typed or picked on the grid, a
  series' colour and a line's width and markers set, a bar, column or
  slice given a colour of its own, the palette changed (Change Colors),
  and the axes (the secondary value axis too) given titles, written or
  read from a cell, bounds, a unit, a number format and gridlines, and
  given a style of Excel's Chart Styles gallery for its kind, which is
  written as Excel writes it (with the style's part, so Excel reports
  it). A style's fills, gradients, patterns, shadows, glows, dark
  backgrounds and the colour, size and weight of its text are drawn, but
  for these: where fills that are seen through overlap, the upper one
  hides the lower instead of mixing with it; a gradient along a line is
  one colour; an inner shadow, a bevel and the light on a contour are not
  drawn, nor is a picture used as a fill, which leaves the series' own
  colour; patterns of dots and shapes are one colour between their two;
  letters are not spaced out, and letters one under another are drawn
  level. The theme's dark 2
  and light 2 are Office's whatever the workbook's. An element shown on
  a chart that did not have it has the chart's plain text until the chart
  is saved and opened. A combination is of columns, lines and areas; Excel also lets one hold
  bars, pies, doughnuts and scatter series, which zcel keeps from a file
  and does not make. A combination of one series cannot be made. A
  combination in a style is formatted after Excel's own of columns with
  a line on the secondary axis or of stacked areas with columns,
  whichever shares more with it. A series' width
  or markers, or a colour set by hand, on a chart in a style may leave
  Excel reporting the style as 2. Not editable: the colours of single
  points of lines, areas and scatter series. An axis title keeps its own look rather than the style's;
  a new one takes the look of Excel's default style. A whole row or
  column in a series is drawn as far as the sheet has cells; Excel draws
  every one of its cells, down to the last row. A `#N/A` is always
  a gap, where a file made before Excel could draw it as a blank has it
  joined by a line. For a range with words among its values Excel takes
  every row down to the last word as a heading; zcel takes the first row
  alone. A radar's axis may step otherwise than Excel's. Of very many
  points only what can be seen at the chart's size is drawn; a scatter
  chart with smooth lines through very many points in no order is still
  slow to draw. A chart of Excel 2007's (no
  style) stays without one when its kind changes, so Excel reports its
  palette and style as 2. Removing a series whose error bars read cells leaves the chart's other
  formulas outside series not following moved cells until the file is
  opened again. Changing a chart's kind rewrites its plot area. Data labels,
  trendlines, error bars and a secondary axis stay where the new kind can
  have them; Edit Chart warns before a pie drops trendlines, error bars
  and the secondary axis, or a kind other than scatter drops horizontal
  error bars. A label position the new kind does not allow falls back to
  its default, as in Excel. The rewrite still loses the primary axes'
  formatting and the colours of single points; an axis title read from
  a cell stays one. Data labels, trendlines, error bars and a secondary
  value axis are drawn. A pie's best-fit labels that fit no slice stand
  clear of one another outside it, with leader lines, though not always
  in the places Excel finds, and a long one is not broken over lines; a
  label or trendline label, a legend or a plot moved by hand in Excel is
  drawn where it would be by itself. A bubble chart's value axis can
  start or step otherwise than Excel's. Error bars on percent-stacked
  plots are not drawn. 3-D bubbles are drawn flat. The secondary
  horizontal axis of a scatter chart is kept and not drawn, its points
  being on the primary one's scale. A base outside Excel's 2 to 1000 is
  taken as no logarithmic scale. Bubbles not above zero are left off a
  logarithmic axis. In stacked columns and bars of more than 2,000 pieces
  those too small to be told apart are drawn in the colour of one of
  them. A 3-D column chart with its series one behind another still takes
  a second or more to draw with tens of thousands of columns. A chart left without a series and changed to Line stays
  without markers when it is given one, where Excel's has them.
  Text uses the window font.
- **Charts in three dimensions** (columns, bars, lines, pies, areas and
  surfaces) are drawn close to Excel's but not to the pixel: the corners
  of the walls are up to two and a half pixels off in charts without
  axes, and other edges can be a few pixels off. What shines on cones, pyramids and surfaces, bevels and a material set by
  hand are not drawn, nor is a wall's thickness; a series with a shape of
  column of its own is drawn in its plot's. A category axis run backwards
  has its labels on the side they would have otherwise. X and Y
  Rotation, Perspective, Right Angle Axes, Autoscale, the depth, the
  height, the gap in depth and the shape of the columns are set in Edit
  Chart, not by dragging the chart or in a Format pane; the colours of
  the walls, how far slices of a pie are pulled out and the axis of the
  series are kept from a file and cannot be set. These kinds have no
  Chart Styles gallery and no Quick Layouts in zcel, and a data table is
  neither drawn nor added; a new one is in the style Excel makes it in.
  A chart in three dimensions cannot be combined with another kind, as in
  Excel.
- **Waterfalls, funnels, histograms, Paretos, box and whisker charts,
  treemaps and sunbursts** are drawn and made, and their title, legend,
  labels, ranges and colours edited. Their own options (which points are
  totals, the bins, how quartiles are counted, how a treemap names its
  groups) are drawn and kept from a file and cannot be set in zcel. They
  have no Chart Styles gallery or Switch Row/Column (Excel greys that
  too), and Change Chart Type makes them of the first column of numbers
  (a box and whisker chart of all). A map chart shows a frame saying what it is.
  Only a series' plain colour, its text and its lines are drawn of a look
  set by hand. A chart written by zcel names its cells where Excel's
  reads them through hidden names; Excel opens both. Programs that do not
  know these kinds show a box that says so.
- **Parts of a chart.** A 3-D chart, a surface chart and the kinds Excel
  2016 brought (waterfall, treemap and the rest) offer only their chart
  area, title, legend and data labels as parts to select. Tick marks, the
  category labels of a radar chart, walls and floors cannot be selected.
  Delete and Backspace take the part selected, a point its whole series,
  as in Excel; an entry taken out of a legend comes back only by Undo, or
  by taking the legend away and putting it back.
  The arrow keys go through the parts in the order of the Chart Elements
  box, which may not be the order Excel's go in. A part takes a solid
  fill, a gradient or none, an outline's colour, weight and dashes, and
  for its text bold, italics, underline, a font, a size, a colour and an
  angle: no pictures or patterns. A shadow and a glow are set on the
  chart area, the plot area, the legend, a series and a point, not on
  words or lines alone, nor on what is in three dimensions. What is seen
  through a part is the ground of the chart, not the gridlines behind it.
  A gradient of a file whose colours are not the theme's accents keeps
  them as plain colours once it is changed. A single point of a line takes no outline of its
  own. The plot area of a 3-D or a surface chart cannot be dragged, and a
  place Excel gave it is met roughly. A legend entry cannot be dragged on
  its own, as in Excel.
- **The Format pane of a chart's part** shows what Excel's does, and what
  zcel does not have there is off: soft edges and shadows inside a part,
  the effects of text, gradient lines, how much of text is seen through,
  pictures and patterns, compound lines, caps and joins, text
  outlines, letters one under another, the Top Right place
  of a legend, the units and intervals of an axis of dates or words,
  legend keys in labels, the borders of a data table, and custom error
  bars' cells. Automatic, as the choice of a fill, is offered for a series of
  bars or slices only; for other parts the pane says what is drawn, where
  Excel's says Automatic until a fill is set. What a bound of an axis is
  worked out from is a check box beside it, where Excel has a button that
  says Auto or Reset. A number format is typed or picked by its kind, with
  no list of the formats of a kind and no Add. What a label says of its
  own is typed in the pane (Label Text), and
  the cells labels are read from in a box under Value From Cells, where
  Excel has the chart itself and a dialog; a label linked to a cell shows
  what the file says of it. The explosion set on a pie is that of every
  slice. Markers have no gradients, pictures or automatic choice, and a
  single one of a line cannot be formatted. Charts of the kinds Excel 2016 brought show their options and
  cannot change them there.
- **Axes of dates** have a place for each day, month or year, whichever
  the dates are apart, in flat charts without a data table; with a table
  or in 3-D the dates stand side by side, where Excel keeps them apart. In
  a few narrow charts the labels are turned less or more than Excel turns
  them. A label with spaces stays on one line, where Excel breaks it. The
  intervals between labels and tick marks a file sets for an axis of words
  are kept and not followed, also where its cells are dates. Of the
  secondary axes' dates none are read: their points go by the primary
  axis. An exponential or power trendline over dates of today is not
  drawn, as in Excel, and its equation is not shown, where Excel shows
  one of zeros. Lines start half a category in, and areas at the edge,
  also where a file has it the other way (Axis position).
- **Chart elements.** Data Callout gives labels the rectangular callout
  alone; other shapes of labels are kept from a file and drawn as boxes.
  Data tables are drawn in the default look and leave out text
  wider than a cell. An element added to a chart in a dark style is
  written in the default style's look. Quick Layout lists the layouts by
  number and by what they show, where Excel has a picture of each; the
  sixth layout of columns, bars, lines, scatter and stock charts leaves
  out the label Excel puts on each series' last point, the layouts that
  hide only an axis' line (some of lines, stocks and radars) keep it, and
  a contour's layouts leave its depth axis as it was. The titles, labels
  and gridlines of a secondary axis are listed only while a series is on
  one. Switching rows and columns drops the formatting of the series, as
  Excel does, and bubble charts are refused.
- **Bubble, stock and surface charts.** Given an odd number of columns
  of numbers, Excel takes the headings of a new bubble chart into its
  values or reads it by rows; zcel always takes the first column as the
  x values and the rest in pairs of values and sizes, by columns or rows
  as for other kinds. The axes of a bubble chart may leave less room
  around the bubbles than Excel's. A stock chart of the wrong number of
  series is refused with a message of zcel's own. A contour's facets are
  flat where Excel shades them, and it fills the chart's area where
  Excel keeps it nearly square. Surfaces have no Chart Styles gallery in
  zcel.
- **Chart sheets** always fit the window: a zoom set in Excel is kept in
  the file and not shown, and the zoom of the window does nothing on
  one. Pictures and shapes cannot be put on one, and those a file has
  there are kept and not shown. The ribbon's commands for cells are not
  greyed on one, as Excel greys them; they say that it has no cells. The
  size of the chart in the file stays as it was when the page setup
  changes; Excel works it out again.
- **Chart ranges** follow inserted and deleted rows, columns and cells,
  cells cut and pasted or dragged, and renamed sheets, and become
  `#REF!` where their cells are lost, as in Excel; the values cached
  beside a range that changed are written afresh. Where a chart's
  categories are lost, Excel moves their formula out of the series into
  an extension and numbers the points 1, 2, 3; zcel keeps it in the
  series. The caches of a range that did not change still go stale when
  the cells it reads are edited, until Excel redraws the chart.
- **Copying a sheet** takes along what Excel's copy has, PivotTables,
  slicers, timelines, controls, printer settings and queries among it.
  The differences: the tables' new names have a number after them which is
  not always the one Excel would give. A reference over several sheets
  goes on reading those it read, where Excel's copy has `#REF!`. Sheets
  copied together read each other's tables, where in Excel they read the
  originals'. An ActiveX control is copied; the automated Excel this was
  compared with leaves a picture of it. The code of a sheet in a workbook
  with macros is not copied, and zcel says so. A table filled from an XML
  map is copied without the map.
- **Moving or copying sheets to another workbook** follows Excel, with
  these differences. It can be undone, in each of the two workbooks by
  itself. A move is undone in the workbook the sheet came from first, so
  that the sheet is never in neither, and Redo does not take it out again.
  A workbook all of whose sheets moved closes, as in Excel, but stays open
  if it has changes not saved and not all of it went along. Where
  both have a name with another meaning, Yes uses the one that is there,
  and No brings the other as `Name_2`, where Excel asks what to call it;
  Excel's question was not seen, as an Excel run by a program does not ask.
  A name called as a table there comes as `Name_2` too, and zcel says so;
  Excel asks for another.
  Conditional formats, validation and sparklines that read a sheet left
  behind do not come along, as in Excel, but zcel says so. So it does of
  slicers and timelines whose table stays behind; Excel keeps those of a
  PivotTable, filtering nothing. Dates between a workbook that counts from
  1900 and one from 1904 keep their numbers, as in Excel, which zcel says
  too; a new workbook counts as the one the sheets are from does, where
  Excel's counts from 1900. Of a reference over several sheets of which
  some come along, the whole becomes a link with its value kept, where
  Excel has `#REF!`. Links to a workbook that has no file yet give the
  name in its title, and lead to its file once it is saved while the
  others are open.
- **Shapes** are made from the gallery, typed in and changed: colour,
  line, theme style, form, size and turn. The Font and Alignment groups
  change the whole text of a shape, not the letters selected. There are
  no picture or texture fills to choose, no presets, bevels or 3-D
  rotation among the effects of a shape or of its letters, no Edit
  Points and no scribble or curve drawn by hand. In the Format Shape
  pane those are shown and off, as are Sketched style, Columns and the
  tiling of a picture fill; stacked text has no Order of lines, and goes
  from the left; the stops of a gradient are moved by their Position,
  not dragged. Measured against Excel's pane on 2026-12-25 and left as
  they are: Gradient fill always starts from the first preset, where
  Excel starts from the gradient last used in the session; Linear chosen
  after another type goes down, where Excel was seen to go from the top
  left; a gradient stop's Position has a slider; Picture or texture fill
  can be chosen only for a shape that has one, and such a shape gets no
  Picture page; the sizes of an arrow wait for an arrowhead; a text
  outline has no compound, cap or join type; the first of an effect's
  presets is named No Shadow and the like, where Excel's is None, and a
  glow is named without its colour; Depth and Contour have no colour,
  3-D Format and 3-D Rotation no bevel menus, Reset, Keep text flat or
  Distance from ground; a picture has no Artistic Effects and no presets
  on its Picture page; a timeline's first section is named as a
  slicer's; with nothing selected every control is shown, off, where
  Excel shows only the choices of fill and line. A connector is not
  joined to the shapes at its ends. The shadow, glow or reflection the
  theme gives a shape of an intense style is not drawn until another of
  the shape's effects is changed, which writes them into the shape.
  Bevels and shapes turned in depth are drawn flat, and charts, SmartArt
  and form controls inside a group are not drawn. A picture fill that is
  an SVG is left empty. Text in a font the computer does not have
  (Office downloads Aptos, its own default) is set in another, and may
  wrap elsewhere.
- **WordArt** has Excel's twenty styles, its shadows, reflections and
  glows and its forty transforms. A style, an effect or a transform is
  given to the whole text of a shape, not to the letters selected. The
  bevel of two of the styles (Soft Bevel, Sharp Bevel) is saved and not
  drawn, so their letters look flat, as does everything Bevel and 3-D
  Rotation do to letters in a file. The galleries name an accent colour
  by its number ("Accent color 1") where Excel puts the colour's name
  before it, and the ribbon shows a button for the WordArt styles where
  Excel shows three of them. Compared with the PDFs Excel makes
  (`zcel_io/tests/wordart.rs`), letters with a fill, an outline and
  effects differ by at most 5.5 of 255 on average, but for the two
  bevels (6.7) and for dashes around letters, which begin elsewhere
  (10.4); where a letter hangs below its line the reflection runs
  through it, which Excel cuts. All 40 transforms are drawn.
  Thirty-seven put the letters of a line within two points of Excel's;
  Ring: Outside, Warped Circle and Warp Up are up to 11, 6 and 5.5
  points off near the ends. Several lines in Warped Button, three in
  Deflate: Top, Inflate: Bottom, and text that wraps to more lines than
  Excel shows in a wave are spaced otherwise along the line. A transform
  zcel does not know is kept in the file and its text is set straight.
  Letters cut off at the sides of a shape are cut in plain text only,
  not with an outline, a gradient or a transform. Of one text no more
  than 20,000 letters are drawn with more than a colour, and no more
  than 200 stretches with effects; the rest is drawn plainly. Of a
  gradient 256 stops are read, and of a colour 64 changes; the file keeps
  the others until that gradient or colour is changed.
- **Equations** in text boxes and shapes are drawn and typed, and the
  Equation tab has Excel's galleries, but not Ink Equation, LaTeX to
  Math, Math to LaTeX or Equation Options, which are shown disabled. A
  gallery of the tab opens as a dialog in the window, not as a list
  under its button; its entries are Excel's, by Excel's names, drawn by
  zcel and so not line for line as Excel pictures them. The Symbols
  gallery in the ribbon shows the first rows of the set chosen and does
  not scroll; the other signs and the other sets are in the gallery
  opened. After an entry is put in the caret is after it. Normal Text
  works on letters that are selected; with nothing selected it is
  disabled, where Excel's sets what is typed next. Professional and
  Linear rewrite the whole equation. An equation is typed in
  linear form after Insert > Equation and is built up at each space, the
  caret in what was built, as in Excel; `\alpha` and the other names
  become their sign at the space after them. Excel also builds up at
  some other keys (a sign after a power, a closing bracket), which zcel
  does not: only a space builds, and it builds all that is before the
  caret in its row. What was typed and not built is saved as the letters
  typed, as Excel saves it. An equation Excel made is typed in as it is,
  with everything Excel wrote in it kept; of the looks a letter can be
  given by hand only ordinary text can be set (bold, script and the
  other alphabets are kept where a file has them).
  The arrow keys go through an equation in the order it is read
  (numerator, denominator; base, subscript, superscript; lower limit,
  upper limit, what is summed), Up and Down go to the row nearest above
  or below, and Backspace or Delete at a structure selects it before it
  is taken out. A selection that reaches from inside a structure out of
  it takes all of the structure, and one that reaches out of the equation
  all of the equation. Enter and Tab do nothing in an equation (Excel's
  Enter starts a new line of it). In equations one under another the
  caret is drawn, but where it stands is less exact than elsewhere.
  Copying text with an equation puts the equation on the clipboard in
  linear form with plain letters (`a/b`); what Excel's object model gives
  as such a text box's text is the letters of the equation in the
  mathematical alphabets with a space where each structure begins and
  ends, and what Excel itself puts on the clipboard was not measured, as
  that would have meant writing over the clipboard of the person at the
  computer.
  An equation has one size and colour, those of its first letters, is
  not broken over lines (one wider than its shape runs over the edge),
  and is spelled past. zcel carries no math font: it uses Cambria Math
  when the computer has it, else STIX Two Math, Latin Modern Math or Noto
  Sans Math, else the font of the text, in which some signs may be
  missing. Distances are those measured from
  Excel with Cambria Math and are not read from the font, so with
  another font they are a little off; radicals, brackets, bars and
  arrows over are drawn by zcel and not taken from the font, integral
  signs are the font's sign made larger and so a little heavier than
  Excel's, and a bar over is as wide as what is under it.
  The text box Insert > Equation makes is a plain one in the middle of
  the window, without Excel's "Type equation here."; an equation left
  empty is saved, and Excel leaves it out when it opens the file.
- **Form controls** work as Excel's do, but cannot be made in zcel, and
  Format Control has the Protection, Properties and Control tabs only: not
  Size, or a label's and a button's font and alignment; its Alt Text
  is the pane of that name. A
  button's macro does not run, as no macro does. A control whose linked
  cell is given text, or an error other than #N/A, shows what was last
  chosen in it, where Excel shows what its cell last said. The wheel over a list
  scrolls the sheet. ActiveX controls are kept in the file and show the
  picture they left of themselves, or a dashed outline without one.
- **Signature lines** are put in, set up, printed and kept, but nothing
  can be signed (Sign... in their menu is disabled), and a double click
  opens the setup where Excel's opens the Sign dialog. A line without a
  suggested signer shows none, as in Excel's picture. Lines are not
  copied or cut, as a picture either, except with their sheet, and zcel
  says so; they open
  in front of the sheet's other drawings, whatever the order
  they were given. An `.ods` leaves them out, and saving one says so.
- **Screenshot** lists the titles of the open windows in a dialog, where
  Excel shows small pictures of them as soon as its list opens. On
  Windows, Screen Clipping shows the screen in a dialog to drag over,
  where Excel dims the screen itself; the keyboard alone can take the
  whole screen and no part of it, and a window that is minimized is not
  listed. On macOS and Linux both items open the system's picker, and a
  Linux desktop without a screenshot portal has none; one that keeps the
  picture in a file of yours, as GNOME does, still has that file
  afterwards. A window that
  protects its content comes out black.
- **Arranging objects.** Charts and form controls cannot be put in a
  group, and a group's members are not selected or changed inside it.
  Regroup knows the groups taken apart since the workbook was opened, as
  Excel does. Snap to Grid, and Alt held, put the corner of a moved
  object, or the side pulled, on the nearest line between cells, and Snap
  to Shape an edge within 8 pixels on another object's; how near Excel
  pulls was not measured. A turned object is not snapped while it is
  sized, nor the arrow keys' steps. Select Objects selects what its
  rectangle holds whole; it does not scroll the sheet at the window's
  edge, and a press on a slicer's items still filters. Of several objects
  copied together, other applications are given the image of the last one
  selected only.
- **SmartArt** is shown from the drawing the program that saved it left in
  the file. zcel makes five layouts of its own (Block List, Vertical List,
  Process, Cycle and Hierarchy), which Excel opens and edits under those
  names; it has none of Excel's own. The text of any diagram is changed in
  a dialog and not in the shapes: a line's formatting is kept but cannot
  be changed, and Tab goes to the next control, Alt+Shift+Right setting a
  line in. The menu of a diagram gives it another layout, other colours,
  another style and the other way, and so does the SmartArt Design tab: 14
  sets of the theme's colours and four styles of zcel's own, under its own
  names and not Excel's. Reset Graphic gives a diagram zcel's own first
  colours and first style where it has neither of Excel's usual ones. On the
  tab, Layout, Add Assistant, Convert to Shapes and the recolouring of
  pictures are missing, and Text Pane opens the dialog of Edit Text. The layouts to choose from are
  zcel's five, so a diagram of Excel's given one can go back to its own
  only by Undo or in Excel. A single shape of a diagram can be selected,
  added, taken out and given another place or level, but not moved by hand,
  sized or formatted, and Excel's Format tab for it is missing; a line that
  is written in the shape of another is reached in the dialog only, or right
  after it was made. The last shape of a diagram cannot be deleted, where
  Excel leaves an empty diagram: Delete with the whole selected takes that.
  A picture is lost when a diagram gets another layout, as none of zcel's
  has a place for one; Excel, too, leaves it out of the file.
  zcel lays a changed diagram out by the rules
  in the file, and a few of Excel's layouts come out some hundredths from
  where Excel has them, or more; Excel lays them out its own way at its
  next change. Of a layout zcel does not follow (a line in the dialog says
  so), retyped text keeps the size and the shapes the old had until Excel
  opens the workbook and lays it out; lines cannot be added, removed or
  moved, nor the diagram given colours, a style or the other way. No more
  than 999 lines are taken. A diagram that is sized is laid out anew, but
  not one of a layout zcel does not follow, nor one that a filter, a group
  folded, or lines put in or taken out stretch: its shapes keep their size until its
  text is next changed, or shrink together where they no longer fit. Its
  text is made smaller where a stand-in for a font this computer lacks is
  too wide for the words to fit. Excel's "[Text]" in empty shapes is not
  shown. A
  diagram saved without that drawing shows as an outline with its name.
- **Linked pictures and backgrounds.** A picture linked to a file is read
  from this computer's disks, and from the drive the workbook is on, when
  the workbook is opened, and not again until it is opened anew. One on a
  server (`\\server\share`, or another drive letter mapped or substituted to
  such a folder) or on the web is not asked for and shows Excel's box
  for a picture that is not there, as do one that a link on the disk (a
  symbolic link or a junction) leads to on another computer, one larger
  than 64 MB, and what a workbook links to past 512 MB in all. A picture
  cannot be put in as a link. Background takes a file only, not a picture
  found online.
- **Pictures in cells.** The IMAGE function is not computed: zcel fetches
  nothing, a formula with it is kept, and its cell shows what the file says
  it last gave. The picture is told by its alternative text, or "Picture",
  in the formula bar; Excel's preview over the cell, Create Reference and
  the command that edits the text in place are not there. What was done to
  a picture becomes part of its image when it goes in a cell, as in Excel,
  so taking it out again gives the image as it looked. A picture saved to a
  delimited file is an empty field.
- **Pictures.** Remove Background, Picture Layout, the Preset, Bevel and
  3-D Rotation effects and Sketched borders are not there; what a file
  has of them is kept. Bevels and pictures turned in
  depth are drawn flat, so five of the picture styles look plainer than in
  Excel.
- **Corrections, Color and Artistic Effects** make a picture's image anew
  from the one that was, as Excel's do, and keep both in the file. The
  lights zcel makes differ from Excel's by less than one of 255 on the
  whole. zcel keeps the image that was as the PNG or JPEG it is, where Excel
  writes JPEG XR; Excel reads both. Of Artistic Effects only Blur is there.
  A picture that has another of them in the file shows as Excel left it
  until something is done to its image; then it is made without that
  effect, which stays in the file, and zcel says so. A picture whose
  background Excel removed keeps what Excel removed, whatever else is
  changed; Remove Background is disabled, since zcel has no way to
  tell a picture's subject from what is behind it that is good enough to
  offer. An image of more than 50 million dots is not made
  anew, and nor is an SVG, EMF or WMF picture, of which the last two can
  still be made lighter and darker. An image of more than 600,000 dots is made
  on another thread: the picture shows as it was until that is done, and a
  save before then is without the change. Compress Pictures and Change
  Picture drop the image that was, so that what was made of it cannot be
  taken off afterwards.
  Cropping by hand pulls one side or corner at a time (no Ctrl for two).
  SVG pictures are shown as they are: a crop or an effect set on one is
  kept and not drawn. One that takes too much time or memory to draw, or
  whose shapes reach very far off its page, shows "The picture can't be
  displayed", and one near those limits is drawn with fewer pixels. An image
  that an SVG names by a path or an address is left out; one written into
  the SVG file is drawn. Compress Pictures leaves SVG, EMF, WMF and GIF
  pictures alone. Compress Pictures measures pictures on other sheets by the size
  their file gave. A shadow, a glow or a soft edge is a picture of 200 dots
  an inch in a PDF.
  A picture pasted from
  another application comes in at its natural size.
- **EMF and WMF pictures** are played by zcel itself, not by Windows, and
  come out within a few pixels of Excel's drawing. Of a file with records
  of both kinds, GDI's and GDI+'s, the GDI+ ones are played as Excel does,
  unless they ask for a hatch, texture or path gradient brush, a curve
  through points, a line cap of their own, a picture effect or text drawn
  as a string; then the GDI ones are. A file with GDI+ records only draws
  a hatch or path gradient as one colour and such curves as straight
  lines, and leaves out line caps and effects. Printed ones are images of
  300 dots to the inch, so their text cannot be searched. Text in a font
  the computer does not have is set in another. A picture that takes very
  long to draw, or very much memory, shows what was drawn by then. Flood fills and colour
  profiles are not played. What cannot be read shows as a dashed frame.
- **Embedded objects** (Insert > Object) show the picture their program
  left and are kept in the file, moved, sized and deleted as in Excel,
  but cannot be opened, made or copied, except with their sheet.
- **Very large pictures.** A picture of more than 120 million dots is not
  drawn; Excel draws what memory allows.
- **Copying drawings.** Charts, shapes and pictures are copied within and
  between workbooks open in the same zcel, and slicers and timelines
  within their workbook; form controls are not copied. Another
  application is given an image, not a drawing it can edit, and what Excel puts on the clipboard comes into
  zcel as an image too. A chart pasted in another workbook holds the
  values it showed, where Excel links it to the first workbook, and is
  written afresh (dropping formatting zcel does not model); a shape linked
  to a cell keeps the cell's text there and is linked to nothing. Paste
  Special offers nothing for a drawing.
- **Sparklines.** Insert > Sparklines has Options…, Excel's 36 styles,
  Group and Ungroup, Edit Data for a group and for one sparkline, and
  both Clears. zcel selects one range at a time, so sparklines Excel
  would reach with a Ctrl selection have to be grouped or ungrouped in
  steps. The gallery's pictures are small columns, not Excel's lines.
  A pasted copy keeps its group's date range unshifted.
- **Pivot tables** are refreshed and rearranged in the compact, outline
  and tabular layouts, each field in a form of its own if need be (Field
  Settings), with several value fields down the rows or across the top at
  any place among the fields there, any number of column fields, and
  filters set to an item or to several from the list beside their cell,
  values shown as Excel's fifteen "Show Values As" calculations, dates,
  numbers and items grouped, calculated fields (one may name another)
  and calculated items, in the classic layout too (without dragging
  fields in the grid); the tables of 322 files Excel for Windows made
  are compared cell for cell. A table of an external source is shown and
  kept but refused a refresh. Two tables reading one cache whose
  data's headings change have a cache each when next refreshed, where
  Excel keeps them on one. The sheets of Show Report Filter Pages have a
  cache each too, and none of the table's conditional formats. Grouping
  follows Excel's English labels ("Qtr1", "Jan",
  "1/15/2024 - 3/14/2024", "1-4") whatever the system's language.
  Group (Alt+Shift+Right) groups the items whose labels are selected,
  as Excel's Group Selection does, but zcel selects one range at a time,
  so items that are not next to each other are ticked in the Grouping
  dialog instead, which Group opens on a single label (where Excel says
  "Cannot group that selection."). A name typed over a label that
  another item of the field has is refused; Excel moves that item there.
  Two or more labels of a field that is already grouped by dates or in
  ranges are not grouped by hand on top of it, nor those of a field with
  calculated items, which Excel groups (each calculated item a group of
  its own). Where two tables read one cache, a field added to it or
  taken from it in one is put in the other as Excel does. Move
  PivotTable will not put a table over cells that hold something, where
  Excel asks whether to replace them, and Select takes all the table's
  labels or values, not those of one item. Every cache zcel saves asks
  Excel to refresh it when the file opens, since its records are behind,
  so Excel shows Refresh data when opening the file ticked for it.
  A calculated item names items of its own field; Insert Calculated Item
  takes no other field's (`Region[North]`, which a file's are worked out
  from where that field is on the rows or columns), and one naming
  items by place (`Product[+1]`) shows `#NAME?`. Like Excel, zcel will
  not average (nor take deviations or variances) with calculated items;
  "Show Values As" over calculated items was not checked against Excel. "Show items with no data" is followed only on the innermost
  fields: on a field above one that does not show its own, it changes
  nothing until Excel refreshes the table. Show Details lists the
  records as the source has them now, where Excel lists those of the last
  refresh, and always in the table style new tables get (Excel uses the
  book's default table style). Double-clicking an innermost label edits it
  (Excel offers to put a field under it). Fields sort and
  filter from the buttons on the table's headings: items with equal
  values keep their field's order, where Excel leaves them in one that
  follows no rule; labels from several custom lists keep each list's
  order and go by their text between lists, where Excel's order depends on
  how they stood before; and a field of
  grouped dates has no Date Filters. A sort or filter of a kind Excel 2003
  wrote (AutoShow) is kept and not followed. A table is refreshed by
  command or when its file opens, not
  as its data changes. Typing into a
  pivot table is refused.
- Timelines: those of PivotTables are drawn, filter and are saved; those
  of a data model are kept as such slicers are. The items a slicer dims
  follow a timeline at once, where Excel waits for the next refresh. The
  keys in a timeline are Excel's but for Shift with an arrow, which
  chooses a run, and Enter on the time level, which opens its menu. Dates
  after the year 9997 among a timeline's, where Excel refuses to refresh
  the PivotTable, take the timeline away. A timeline style of the
  workbook's own is kept, and drawn as Timeline Style Light 1. Where a
  timeline is scrolled to is each window's and is not saved. Pasted in
  another workbook a timeline is a picture, where Excel puts one there
  that filters nothing. With the cursor
  in no table or PivotTable, Insert Timeline and Insert Slicer ask for one,
  where Excel lists the connections and the data model.
- Slicers: those of tables and PivotTables are drawn, filter and are
  saved. Those of a data model (an OLAP source) are kept in the file and
  shown as a frame with their name, and opening the file says so. A slicer style of
  the workbook's own is kept, and drawn as Slicer Style Light 1. One is not
  pasted in another workbook, which does not have what it filters. A
  slicer or timeline on a sheet
  that runs from right to left is mirrored on screen, and not on paper or
  in the image another application is given. A slicer whose table has no filter buttons turns them on when it
  is clicked; Excel filters without them. Position and layout, and the
  lock against moving, have no dialog: a locked slicer read from a file
  stays put. A slicer that filters no PivotTable any more keeps its items
  while the workbook is open, and is saved only if the file already had
  it. The lengths on the Slicer tab are in inches on every system.
- Recommended PivotTables offers what Excel does first for 348 of 360
  lists asked of both, mostly made-up ones; the whole list of tables is
  Excel's, in its order, for 213. zcel never puts a second field on the
  rows, as Excel does for some lists (a "(+)" in the table's name there).
  Lists of more than 1,000 rows were not compared. In a PivotTable it
  goes by the table's own data, which was not checked against Excel.
- PivotCharts draw the whole of their PivotTable without its totals, as
  Excel's do. Scatter, bubble, stock and the 2016 charts are refused, as
  in Excel. A colour given to a series stays with its item when the table
  is filtered or rearranged; one given to a single point does so only
  until the workbook is closed. How a combination chart takes a filter
  that hides some of its series was not compared with Excel. A chart whose
  file says nothing of its field buttons shows none. The PivotChart
  Analyze tab has no active field: Expand Field and Collapse Field work on
  the chart's axis. The tab after it is called Chart Design, where Excel
  calls it Design. "PivotChart & PivotTable", on the Data Model, is
  disabled.
- Formatting Excel applied to parts of a pivot table (its formats,
  conditional formats and pivot chart formats) is kept through
  rearranging and refreshing, and goes with a field or value field taken
  off as in Excel. zcel cannot apply new ones (format the cells in Excel),
  and a refresh draws them on the table's labels, values, totals, field
  headings and corner but not on its filters' cells, nor a format's
  number format, which Excel puts back when it next refreshes the table.
  A table's own captions for its grand totals and the compact form's
  "Row Labels" and "Column Labels" are shown; with several value fields
  zcel still heads each grand total "Total Sum of ...", which was not
  checked against Excel.
- PivotTable styles: the 84 built-in ones look as in Excel on the table's
  labels, values and totals (148 looks of one table were compared, and
  12 styles in the compact, outline and tabular forms with two and three
  row fields; tables with blank rows were not). A tabular table without
  subtotals, as read from a file, lacks some styles' line between two
  groups until it is refreshed. What a style says of the filters
  above the table (lines around them in some styles) is not drawn.
- PivotTable Options: a change of any of them works the table out again,
  so a new number of items to retain takes effect at once, where Excel
  waits for the next refresh. Labels are not merged over cells the user
  merged beside the table, where the change is refused. Repeating row
  labels on each printed page and printing the expand and collapse buttons
  follow Excel's description of them and were not compared with a page
  Excel printed; a label of the compact form is not repeated. Tooltips on
  values are not shown and a table set to refresh as its data changes
  waits for Refresh; both settings are kept in the file. On a sheet
  protected without the use of PivotTables every option is refused, where
  Excel still lets the print titles and refreshing when the file opens be
  set.
- A PivotTable takes a number and text that looks the same (12 and "12")
  for one item, where Excel has two, and in a column that mixes dates
  with other values its date labels show as numbers.

## Printing and PDF

- SVG pictures are left out of printed pages.
- Rich text prints as one run. There is no complex-script shaping or
  right-to-left text. CFF-outline fonts are passed over for TrueType ones.
- The sides and fills of a bordered cell with turned text print upright,
  where Excel and the sheet on the screen have them lean with the text.
- A gradient fill prints in strips of one colour, at most 64 across a
  cell.
- Dates in headers and footers print as `yyyy-mm-dd`.
- Columns print at Windows Excel's widths, so page breaks can differ
  somewhat from Excel for Mac.
- Changing page setup cannot be undone.
- A file with more than 1,024 page breaks of someone's own across the rows
  or the columns of a sheet, or with a header or footer longer than 255
  characters, opens and prints as it says, and is saved with all of them.
  Excel refuses such a file, before zcel saved it and after; take breaks
  out or shorten the header for Excel to open it. zcel does not say so
  when it opens the file.
- An `.ods` file has a print area that a formula gives as a name and not
  as the print range of its sheet.
- A formula cannot use a print area or titles that are plain ranges by
  their names (`=ROWS(Print_Area)`), as it can in Excel; one that a
  formula gives it can.
- zcel prints or exports at most 100,000 pages at a time and says so for
  more; Excel sets out to print them all, some 40 million for a sheet with
  something in its last cell. The Print page shows any of them.
- Excel also prints the pages past the used cells that a long text runs on
  to; zcel cuts the text at the last used column. Which blank pages come
  before a text that runs over is judged from its length and not measured,
  so that zcel may print a blank page more at the end.
- A theme colour in a header or footer (`&K04+000`) is kept and drawn in
  the text's own colour.
- Printing to a real printer has not been tested on any platform; zcel
  hands a PDF to Preview on macOS and to `lp` on Linux, and prints by
  itself on Windows.
- On Windows pages go to the printer as bitmaps, at its own resolution up
  to 600 dots to the inch. A printer that makes a PDF therefore makes one
  whose text cannot be searched or copied; Export as PDF writes letters. A
  job takes more room in the queue than Excel's, and what lies outside the
  part of the paper a printer reaches is cut, as in Excel. A page larger
  than the paper the printer's driver has is made smaller to fit it; a
  driver that lists the paper though another lies in the tray leaves that
  to the printer, where Excel fits A4 and Letter to each other.
- Signing out of Windows, or shutting it down, while zcel is still handing
  pages to a printer ends the job without asking.

## Platform and packaging

- **macOS.** The app is signed ad-hoc, which runs on the Mac that built it;
  release builds are not Developer ID signed or notarised, so Gatekeeper
  warns when opening a downloaded copy. The icon is a placeholder.
- **Windows.** The installer and `zcel.exe` are unsigned, so SmartScreen
  warns on first run. Files opened from Explorer go to the zcel already
  running for the user, so their windows share one process; a zcel run as
  administrator is a process of its own beside a normal one, as is one
  started with `ZCEL_SINGLE_INSTANCE=0`, and the rich clipboard between
  two processes carries text only. There is no arm64 build and no MSI for
  managed deployment.
- **Linux.** Builds are x86_64 only and need a glibc at least as new as
  Ubuntu 22.04's. zcel needs xkbcommon's X11 library and a Vulkan driver
  (`libxkbcommon-x11-0`, `libvulkan1`, `mesa-vulkan-drivers` on
  Debian/Ubuntu). The AppImage needs FUSE, or `--appimage-extract-and-run`.
- **File associations.** zcel registers as an alternative handler for the
  formats it reads and never takes over the default; double-clicking a
  file opens it in zcel only if you choose zcel as the default.
