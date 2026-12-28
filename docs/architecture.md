# Architecture

An overview of how zcel is put together: the crates and what each owns,
how a sheet stores its cells, how formulas are recalculated, and how
dynamic arrays spill. Paths are relative to the repository root. The
per-milestone reasoning behind most of this is in `ROADMAP.md`.

## Layers

The workspace (`Cargo.toml`) has three crates:

```
crates/zcel      GPUI desktop app: windows, input, drawing, undo
   |      \
   |       crates/zcel_io    files: xlsx, xlsm, xlsb, xls, ods, CSV, PDF
   |      /
crates/zcel_core  UI-agnostic engine: the Book, formulas, formats, print layout
```

- **`zcel_core`** depends on no UI or file crate (only small crates such as
  `chrono`, `regex`, `spellbook` for the spelling checker and the hash
  crates used for protection passwords). It
  owns the `Book` (`crates/zcel_core/src/book.rs` and `book/*`), the formula
  language (`formula/*`), cell values (`value.rs`), number formats
  (`format.rs`), styles (`style.rs`), conditional formats, validation,
  fill, search, charts' data model and print pagination and page layout
  (`print.rs`, `print/*`). Everything is testable without a window.
- **`zcel_io`** depends on `zcel_core` and translates between a `Book` and
  files. It does not touch GPUI.
- **`zcel`** depends on both, plus `gpui`. `crates/zcel/src/main.rs` opens
  one window per file.

### App over engine

`GridState` (`crates/zcel/src/state.rs` and `state/*`) holds the `Book`
as a public field together with everything about one view of it: the
sheet on screen, selection, the cell editor, scroll origin and viewport,
zoom, panes and split, and caches of conditional-format and table looks
for the cells drawn. It is deliberately free of GPUI, so keyboard and
mouse behaviour is unit tested there. `Workbook` (`crates/zcel/src/workbook.rs`
and `workbook/*`) is the GPUI view: it owns a `GridState`, the file path,
save/load/autosave tasks and the dialogs, and translates events into calls
on the state.

Several windows can show one workbook (`state/shared.rs`). Each window has
its own `GridState`; the document parts (book, undo and redo history,
revision, copy marquee, fill lists) are handed between windows as a
`Document` after each change. This is cheap because the book's cells are
copy-on-write (see below) and history steps are `Rc`-shared.

### Undo

Undo lives in the app, not in the engine. `GridState` keeps `undo` and
`redo` as `shared::History`, a list of `Rc<Change>` (`state.rs`,
`state/shared.rs`). A `Change` records what reverses one step: cell inputs
(`Vec<(SheetId, CellRef, CellInput)>`), and optionally format/style layers,
inserted or deleted lines, sort/filter, names, validation, links, notes,
drawings, sparklines, pivots, sizes, sheet changes, plus the view to
restore. Reverting a change yields the change that redoes it.

The engine supplies the inverse data: `Book::apply` / `Book::apply_inputs`
return the previous inputs of every cell they wrote; `Book::set_style`
returns a `StyleEdit` for `Book::undo_style`; row and column edits return
a `LinesUndo`; many features expose a snapshot type (`ValidationSnapshot`,
`DrawingSnapshot`, `PivotSnapshot` and so on). `CellInput::Kept` exists so
that a formula zcel cannot evaluate can be put back exactly by undo.

### Files in and out

`zcel_io::load` (`crates/zcel_io/src/lib.rs`) picks a reader by extension
and returns a `Loaded { book, report }`. The `LoadReport`
(`crates/zcel_io/src/report.rs`) lists what the file holds that the book
does not model and what was not understood, so the user is told once.

- **xlsx/xlsm** are read by zcel's own code over the zip package
  (`archive.rs`): `cells.rs` streams each worksheet's XML in one pass,
  with shared strings, and shared formulas expanded as Excel does
  (`shared_formulas.rs`), whose cells then share one tree again as
  copies; `layout.rs`, `styles.rs`,
  `names.rs`, `conditional.rs`, `validation.rs`, `tables.rs`, `metadata.rs`
  and the `package/*` modules read the rest. Formula text has its
  `_xlfn.` prefixes stripped and `ANCHORARRAY(A1)` turned back into `A1#`
  (`arrays.rs`). A formula the engine cannot parse becomes a `KeptFormula`
  that shows the file's cached value and is written back unchanged
  (`formula_input` in `lib.rs`). Cells are written through
  `Book::apply_inputs` (constants through `Book::load_value`,
  `book/load.rs`), then the file's calculation settings are applied.
- **Links to other workbooks** are read and written by
  `package/links.rs`, which turns a link's targets into a path as text
  (no file is looked for) and the numbers in formulas (`[1]Sheet1!A1`)
  into those paths. The book keeps them with the cells it has read
  (`book/external.rs`); only `zcel/src/workbook/workbook_links.rs` opens a
  linked file, once the user has asked for it.
- **Copied sheets** get their parts from the original's. A sheet copied in
  the book, or brought from another, remembers where that was
  (`SheetOrigin` in `book/across.rs`); before a save `package/grafts.rs`
  copies the original's part, and every part it leads to, under new names
  in the package that is saved over, and from there on the copy is written
  like any sheet of the file. `Prepared::remember_in` tells the book after
  the save. A sheet of another workbook carries that workbook's package
  until then.
- **xlsb** is turned into the xlsx package that says the same and read as
  one (`binary.rs`): `binary/xlsb.rs` rewrites each binary part as XML
  through the shared pieces of `binary/model.rs`, and
  `binary/formula.rs` writes formula tokens as text. The other parts
  (drawings, charts, media, themes, macros) are copied, so a save as
  .xlsx keeps them: `open_source` converts the file again to save into.
- **xls** goes the same way: `binary/xls.rs` reads the records of the
  `Workbook` stream, rewrites those .xlsb has too as .xlsb's and calls its
  readers, and writes the rest as XML itself. `encryption/legacy.rs`
  decrypts the stream first where it is encrypted.
- **xls** files older than Excel 97 have nearly the same records, with
  text in a code page and narrower references. `binary/older.rs` rewrites
  the stream as one of Excel 97's, which `xls.rs` then reads, so there is
  one reader to keep safe.
- **ods** goes the same way too: `binary/ods.rs` reads `content.xml` with a
  pull reader (`ods/xml.rs`) that knows no entities but XML's own, and
  writes the same package; `ods/formula.rs` turns OpenFormula into
  Excel's formulas, and the other files each write one part of it (looks,
  number formats, rules, pages, drawings, shapes and the formulas of
  their outlines, charts). Repeated rows and cells
  stay runs, clipped to the grid, and are written out up to a limit.
- The converters take their files as untrusted: every read is checked
  (`binary/reader.rs`), what a record repeats or points at is read once,
  and formula text, which a small file can ask for any amount of, comes
  out of a fixed room (`Refs::room_for`).
- **An encrypted workbook** is a compound file round the package.
  `encryption.rs` opens it before the format's reader sees it and
  encrypts it after everything else is written, both in memory, so that
  no plain copy is on disk. A `Password` is wiped when the last copy of it
  is dropped and prints as `Password(..)`; the window keeps the one for
  the next save and the one that opens the file (`workbook/encryption.rs`),
  and recovery copies are written under them (`workbook/recovery.rs`).
  Nothing is written over a file that is not the one read or saved last
  (`zcel_io/src/on_disk.rs`, `workbook/elsewhere.rs`), and while a window
  has a file others can only read it: the windows on a book share a `Held`,
  which has the file open and Excel's owner file beside it
  (`zcel_io/src/owner_file.rs`).
- **Saving as .xlsb and .ods** goes the reader's way backwards: the
  `.xlsx` package a save would write is made first, whole, and
  `binary/xlsb/write.rs` or `binary/ods/write.rs` writes the other format
  from it, a sheet at a time, so there is no second model of a workbook.
  What the format has no place for is gathered in words
  (`Written::lost`) and asked about before anything reaches the disk
  (`Prepared::left_out`). `xlsb/write/tokens.rs` parses formulas into
  Excel's tokens, with the kind of value each argument takes from
  `classes.rs`; the kinds were measured from files Excel saved, and
  `tests/fixtures/tokens` holds samples. Excel is unforgiving of an
  `.xlsb`: a rule whose tokens have another kind, a name of another
  workbook without its cells, or an array one of whose cells is missing
  makes it refuse the file, or close.
- **.xls** is made from the `.xlsx` package too (`binary/xls/write.rs` and
  the files under it): BIFF8 records in a compound file. `tokens.rs`
  shares the parser and the kinds of arguments with `.xlsb`; formats keep
  the 56 colors of old and the exact ones in the records Excel 2007 added.
  Excel refuses a file with a union in a conditional format, a data table
  whose input cell is deleted but has a place, or a watch without its last
  four bytes. A shape is in the file twice (`write/shapes.rs`): as
  properties of Excel 2003 and as a small package with the XML of the
  `.xlsx`. Excel takes the package when the checksum in it is empty, its
  property is marked as Excel marks it and it says again which cells the
  shape is over and how it moves with them; without these it passes it over
  and shows the older form. A picture has the package only for what the
  older properties cannot say, since its image is in it once more. A chart
  is a substream of records (`write/charts.rs`) with the XML of its looks
  and texts in newer ones beside them, each with a checksum over the older
  records it goes with (`chart_sums.rs`). Excel takes the older ones when
  that is wrong, so a colour or a font must be written first and summed
  after.
  A form control (`controls.rs`, `write/controls.rs`) is one object
  record; the four places an `.xlsx` has for it are made from that and
  read into it. Excel cannot open a file in which such a record runs past
  8,224 bytes, even one it wrote.
  A table (`tables.rs`, `write/tables.rs`) is a run of newer records after
  the sheet's others, over plain cells. Its total row is one only where the
  functions in it name cells of the sheet without saying the sheet; that a
  column is calculated is a flag, and its formula that of its first cell.
  The reader (`drawings.rs`) takes the package unless the older form says
  something else, as it does after an older program changed the shape.
- **CSV/TSV** become one sheet of values; fields are never formulas.
  Saving writes what the cells display.

Saving runs on a background task with a clone of the book
(`workbook/document.rs`, `save_to`). `zcel_io::save_as` builds a fresh
package with `rust_xlsxwriter` (`write_xlsx`); a run of copies down a
column, each what copying the first writes, is then marked as one shared
formula unless it names a sheet (`shared_formulas.rs`). If the book was loaded from
a package, `package::merge` (`crates/zcel_io/src/package.rs`) then puts the
generated parts into the original: shared strings, styles and cell
metadata come from the generated side; the workbook and each worksheet
are merged element by element (generated side wins for elements the book
models, original kept for the rest); every other part is copied byte for
byte with its relationships and content types. That covers charts,
pictures, pivot caches, the VBA project, printer settings and unknown
extensions. The document properties are edited in place last
(`package/properties.rs`), with the date of the save and `app.xml`'s list
of sheets and names. `xl/calcChain.xml` is dropped, since
Excel rebuilds it. A sheet whose notes and threads changed since load
(`Book::notes_changed`) gets its comments, threaded comments and note
drawing written afresh (`package/threads.rs` adds the threads, with the
placeholder note Excel pairs with each, and the persons part), keeping
each comment's mentions and unmodelled extensions, each note box's
anchor, and the drawing's form controls and other shapes
(`package/vml.rs`). A sheet whose notes did
not change keeps those parts byte for byte. Sheets are matched by the `sheetId` the file gave
them (`Book::file_sheet_id`), so a renamed sheet keeps its parts.
Drawings and pivot tables are then applied over the result
(`package/drawings.rs`, `package/pivots.rs`). A chart made in zcel gets a
whole chart part from `package/chart_parts.rs`; a chart the file had is
patched there instead (formulas in place, the title's text, the legend,
and the plot area only when its plots changed), so formatting zcel does
not model survives an edit. The file is replaced through
a temporary file and rename, so a failed save leaves it intact.

PDF export (`crates/zcel_io/src/pdf.rs`, `pdf/*`) writes the pages that
`zcel_core::print` paginates and lays out (fills, lines and text in points)
as PDF 1.7 by hand, embedding subsets of system fonts found with `fontdb`.

### Printing on Windows

zcel paints each page itself, at the printer's own resolution, and asks
the printer's driver only to put bitmaps on the paper. The ways there are
to print were compared before that was chosen:

| Way | For it | Against it |
| --- | --- | --- |
| GDI, letters and lines as GDI calls | Every driver takes it; small jobs; letters stay letters in a printer that makes a PDF | GDI finds fonts by name, so a face could differ from the one the page was laid out in; it has no transparency on printers, so pages with any need a second way; some twenty calls, each unsafe |
| GDI, bitmaps (chosen) | Every driver takes it, back to a fax; letters, clips, pictures and transparency are painted by one piece of safe code that a test can hold against the PDF; one drawing call | Larger jobs; a printer that makes a PDF gets pictures of letters, which cannot be searched (Export as PDF writes letters) |
| XPS Print API, or an XPS package handed to the spooler | Letters, fonts and transparency in the file | A second writer as large as the PDF's; COM by hand; drivers that are not XPS drivers get it turned into GDI calls by Windows, each in its way |
| Direct2D print control | The same through Direct2D | Direct3D, Direct2D, DirectWrite and WIC by COM, for the same XPS underneath |
| Windows.Data.Pdf | Reads the PDF zcel has already | It draws on a screen's surfaces or into an image and prints nothing: it still needs one of the others. It is what the test compares with |
| A program that prints PDF files | Nothing to build | Windows 11 has none: Edge does not offer the verb Print. This is what zcel did before |

`zcel_io/src/raster/paper.rs` paints a page's items a band of 256 lines at
a time and gives each band as the smallest bitmap that holds it: of what
is not white, and of 1, 4 or 8 bits a dot where the colours are few, which
on a sheet they mostly are. A page of letters is some hundred kilobytes
and not the hundred megabytes its dots would take. Edges are not
softened, because a laser printer makes specks of grey; GDI does not
soften letters on a printer either. From 1200 dots to the inch on, across
or down, a dot painted is several of the printer's, and never larger than
a 600th of an inch. A page larger than the paper the driver has settled on
is made smaller to fit. `zcel_io/tests/printed_page.rs`
compares pages with the same pages of the PDF as Windows.Data.Pdf draws
them.

`zcel/src/workbook/printers.rs` knows printers by two traits: `Printers`
lists them, says what one can do and starts a job, and `Job` takes the
pages. What a job sends in which order (copies, collation, the back of the
last sheet of a copy, whole copies of pages that lie differently), what is
asked of the driver (`Asked`, and `Mode`,
which writes it into the driver's DEVMODE as numbers at their places) and
every message are above the traits and tested without Windows. Below them
are `printers/spooler.rs`, which is safe code, and `printers/gdi.rs`, an
audited module that allows `unsafe`. The book is copied when the button is
pressed, which costs little (see Cell storage), so the job prints what was
there then; it runs on a background thread, and Cancel is heard between two
bands.

No test can print. The functions that start a print job, and the whole of
`spooler.rs`, are not compiled into a test build or into the build that
pictures zcel (`cfg(not(any(test, feature = "shots")))`), so there is
nothing there to call by mistake; a test has the printers it made itself,
or none. A test reads the sources for a call that would start a job
anywhere else.

A shape (`crates/zcel_core/src/shape.rs`) is what its file says of it: a
geometry, a fill, a line and text, or a group of shapes, read by
`package/shapes.rs`. `Object::draw` turns it, for a size in pixels, into
marks (`shape/mark.rs`): paths filled or stroked and pieces of text, each
already where it shows. One layout serves every surface: the PDF writes
marks as vectors (`pdf/shapes.rs`), and the grid and Print Preview draw them
into images with tiny-skia (`zcel_io::raster`), the grid on a background
task (`workbook/shapes.rs`). `shape::mark::hit` says whether a press lands
on what is drawn. A shape is never written from this model: a save patches
the anchor, extent and cell link into the XML the file had.

An EMF or WMF picture is a list of drawing calls, not an image.
`crates/zcel_io/src/metafile.rs` plays it straight into pixels at the size
it is shown: `emf.rs`, `wmf.rs` and `plus.rs` read the three kinds of
records, `player.rs` keeps the state GDI would and makes outlines of its
shapes, and `canvas.rs` paints them, tiny-skia covering the edges. It goes
to pixels and not to marks because GDI's raster operations mix with what is
already drawn. In the book such a picture is one mark, a box filled with the
picture, so that the shapes' path above draws, caches and prints it; an
embedded object (`DrawingKind::Embedded`) is the same mark with the picture
its program left. No Windows API is asked, so the picture is the same on
every system. A metafile comes from anybody: each length in it is checked
against the bytes there, bitmaps have a largest size, and a page is given up
after so many pixels painted, showing what was drawn by then.

A form control (`crates/zcel_core/src/control.rs`) draws marks in the same
way. What is chosen in one is what its linked cell says, so it is asked of
`Book::control`, not of the drawing; `Book::work_control` is what a press
does to both. Its file has it three times, in its `ctrlProp` part, the
sheet's `<control>` and the VML drawing, and a save patches all three
(`package/controls.rs`). Embedded objects and ActiveX controls have the
same places but for the first, and Excel goes by the sheet's element:
`package/objects.rs` writes them. A signature line
(`crates/zcel_core/src/signature.rs`) is in the VML drawing alone
(`package/signature_lines.rs`).

Insert > Screenshot (`workbook/screenshot.rs`) knows the system by two
traits in `workbook/screen.rs`: one that lists windows and takes them
(Windows), and one whose own picker does both (macOS, the portals of
Linux). A test gives one of its own as a GPUI global and otherwise has
none, so no test captures a real screen.

## Cell storage

A `Book` (`crates/zcel_core/src/book.rs`) holds sheets in tab order as
`SheetData` (a stable `SheetId`, name, visibility, file sheet id, tab
colour, view) wrapping a `Grid`. Book-wide state includes defined names,
tables, pivots, external-book caches, calculation settings, date system,
the static dependency index and the `Calc` state described below.

Cells (`crates/zcel_core/src/book/cells.rs`) are stored by rows: rows are
grouped into pages of 64, and each row is a `Vec<(u32, Cell)>` sorted by
column. Pages and rows sit behind `Arc`, so cloning a sheet copies one
pointer per page and a later edit copies only the page and row it touches.
Reading a range touches only its rows. Per-column occupied counts are
kept alongside. Only occupied cells are stored; cells covered by a spill
are not (see below).

A `Cell` keeps:

- `text`: exactly what was typed, shown when the cell is edited (empty
  for a copy, below);
- `content`: one of `Content::Value(CellValue)`, `Content::Formula`
  (parsed `Expr`, its static references, last computed value, and for
  Ctrl+Shift+Enter arrays the fixed block size), `Content::Copy` (a
  formula sharing its tree, below), `Content::Kept` (an unevaluable
  file formula with its stored value) or `Content::Rich` (rich text runs
  and their joined value);
- `implicit`: a number format implied by the input (`12%`, a date), or
  for a formula by what it refers to.

### Copies share one tree

A filled column holds thousands of formulas that differ only in where
their relative references point (`book/copies.rs`). A formula written
beside one it is a copy of, its text being what copying the neighbour
there writes (`formula::shift_references`), becomes `Content::Copy`: an
`Arc<SharedTree>` and its distance from the formula the tree was made
from, plus its result. `SharedTree` (`formula/shared.rs`) holds that
formula's text and `Expr`, and which row and column numbers of its
references move in a copy, learnt by parsing a copy one row and column
away and comparing. A copy's text, tree and references are made from
those when asked for (`Book::input` therefore returns a `Cow`), and
equal what parsing its own text gives, since the text is what decides
that it is a copy; formulas with defined names, table references or runs
of sheets are never shared. Line edits and sorts rewrite copies' text as
they rewrite any formula's, then share the rewritten ones again;
overwriting one copy leaves the others as they are.

`CellValue` (`crates/zcel_core/src/value.rs`) is `Number(f64)`, `Text`,
`Bool` or `Error(CellError)`. There is no stored blank value.

Formatting is kept apart from cells, in the `Grid`:

- Styles resolve (`Book::style_at`, `book/styles.rs`) as the cell's own
  style, else its row's, else its column's, as files have it; then
  `StylePatch` layers applied to ranges since, in order.
- Number formats work the same way: range layers plus a per-cell map, with
  the cell's implicit format underneath.
- Range-based lists (format and style layers, merges, hyperlinks,
  validation and conditional rules) are `Indexed` (`book/spatial.rs`): a
  list plus a lazily built tile index over rows, so "which items hold this
  cell" is two binary searches. Any mutable access drops the index.
- Column widths, row heights, hidden lines, notes and similar are
  `BTreeMap`/`BTreeSet` keyed by line or cell.

`CellStyle` (`crates/zcel_core/src/style.rs`) is small and `Copy`; font
family names are interned.

## Recalculation

### Dependency graph

There are two reader indexes, both `deps::Readers`
(`crates/zcel_core/src/book/deps.rs`):

- `Book.dependents`: the references a formula's text holds, found when
  the cell is written (`Book::write`, using `Book::dependencies` in
  `book/names.rs`, which also expands defined names, sheet spans such as
  `Sheet1:Sheet3!A1` and structured references to the cells their tables
  cover now).
- `Calc.readers` (`book/calc.rs`): references only known at run time,
  resolved by OFFSET, INDIRECT, TRIMRANGE, ANCHORARRAY and `A1#`
  (`formula/eval/reference.rs`, `Eval::spill_ref` in `formula/eval.rs`). The evaluator reports them in `Evaluation::reads`
  and `Calc::record` relinks them when they change.

`Readers` indexes each referenced range in a segment tree over the
sheet's 2^14 columns, and within each column node an interval tree over
the 2^20 rows, so the readers of one cell are found in roughly
logarithmic time rather than by scanning wide ranges such as `A:A`.
Nodes are numbered implicitly and stored only when non-empty.

Copies are not indexed one by one. Copies of one tree standing in a line
down a column or across a row, each one step further from the tree's
formula, form a run (`book/runs.rs`), which is indexed once per
reference of the tree, over everything the run's copies read through it,
under an entry standing for the run. `Book::dependents_of` replaces such
an entry with the copies that read the changed cell, worked out from how
the reference moves along the run: the copy in its row for `A1`, every
copy for `$X$1:$Y$100`. A copy joins a run when written beside one and
leaves it when taken out, re-registering the run's references.

### Order and dirty tracking

There is no persistent dirty flag per cell. An edit passes the changed
addresses to `Book::recalculate` (`book/calc.rs`), which:

1. adds every formula whose last evaluation was volatile;
2. adds the anchors of spills that cover a changed cell (writing into a
   spill's area blocks it, clearing it may free it);
3. walks readers breadth-first from those seeds to collect the affected
   set and the edges between them;
4. evaluates in topological order with Kahn's algorithm.

Formulas that become ready together read nothing else in the ready set.
A batch of at least 2048 is evaluated on up to eight threads (or
`ZCEL_CALC_THREADS`) against the book as it stands, in chunks of 256, and
the results are stored in batch order so the outcome is deterministic.
Smaller batches are evaluated inline.

If a formula's run-time reads change and now hit a cell not yet
recalculated in this pass, it is deferred, at most four times per pass.
A deferred formula is *parked*: it waits for one of the cells it reads
that is not done, and when that is done looks for another
(`Book::waits_for`), which `Unsettled` finds by column and row. The same is
done for every formula once the edges of a pass number more than
`MOST_EDGES`: the edges of n running totals (`SUM(A$1:A9)`) are n² / 2.
Of many changed cells that hold no formula (a list that was sorted) no
edges are kept: they are all done at once, so each formula is asked once
whether it reads any of them (`Book::formulas_reading_any`).
Spills that grow, shrink or are unblocked feed another pass, up to eight
rounds.

### What a calculation may cost

No line of text says how much work it is, so evaluation is metered
(`formula/eval/meter.rs`). `formula::within` gives a formula a `Room` of
steps, each some nanoseconds, and of bytes; the evaluator counts a few
steps for each part of a formula, value of an array and cell read, and an
array counts the bytes it holds until it is dropped. When either runs out
the evaluation ends early and is marked `Evaluation::unfinished`. Steps are counted rather than
time measured so that a workbook gives the same on every machine. A new
function that loops over more than its arguments' cells has to `spend` for
it.

A calculation has a `Budget` (`book/budget.rs`), from which each formula's
room is taken. Once it is spent a formula still has a floor that grows with
the cells of the book, so that no number of ordinary formulas makes one of
them go without; iteration and data tables stop there. A calculation that is
asked for (F9) has 32 times the budget of one that comes by itself.

What the budget does not reach is never a value. The formula goes on
showing what it showed before (`book/unfinished.rs`): its value before the
calculation, or the one its file has for it (`Book::apply_stored`), and
`#NUM!` only when there is neither. It is listed in `Calc.unfinished`,
which the status bar counts, until a calculation finishes it. Which formulas
are left when a budget is all but used up can differ from run to run, since
formulas are worked out on several threads and the first to search a range
pays for its index; what they show is not a wrong value either way. A cache
shared between formulas must not store what was made after
`formula::is_out()`, as reads give no cells from then on.

Recursion is bounded by the stack taken. A formula starts on the thread it
was asked for on, with little of its stack, and one that wants more is
evaluated again on a thread with 128 MB, which is address space until it
is used.

The value of a defined name is kept for the rest of the evaluation it was
worked out in, for each sheet it is read from, unless it drew a random
number: Excel works a name out at each use, so with `r` for `RAND()`,
`=r-r` is not 0.

### Long calculations

A calculation must not keep the window from being used, and Excel's can be
stopped with Esc. Three ways were weighed:

- *The book calculated on another thread, the window showing it read-only.*
  The window needs the book for every frame (values, styles, sizes), and
  for typing, saving and closing. Moving it away means a second one to draw
  from, or a lock that a frame waits for.
- *Slices of work between frames.* All the state of a calculation (the
  queue, what waits on what, arrays that move, circles gone round, the
  scratch book of a data table) would have to be kept between frames, and
  edits come in between. It would use one thread, or start and end the
  others for each slice, and one formula can take longer than a frame.
- *A copy calculated and put in place.* This is what is done. A book is
  `Send` and copy-on-write, so a copy costs next to nothing, and the window
  has its own whole and consistent book all the time. The price is that what
  was calculated for a book that has changed since is thrown away.

**Stopping.** A `CalcRun` (`calc_run.rs`) is a flag several threads share,
with a time by which to end if it has one, and counts of formulas for the
progress. Calculations done inside `CalcRun::watch` belong to it, on the
threads they start too. The meter gives a formula its steps in slices of about
a millisecond when there is a run, and asks at the end of each whether to
stop; loops that spend their steps up front (matrices) ask
`meter::goes_on()`; the loops of `book/calc.rs` ask between formulas. Without
a run nothing is asked, and nothing else differs either way: the room of a
formula and the order of work are the same.

Formulas worked out by themselves (rules for entries and formats) are not
part of a run: nobody would go on with one (`meter::alone`).

A formula cut short gives nothing. What was worked out before the stop stays,
and all else goes to `Calc.pending`, as formulas do in manual mode, and to
`Calc.left` (`book/put_off.rs`), showing its earlier value. A data table or a
circle is worked out whole or not at all. `Book::go_on_calculating` works out
`left` alone and does not go through volatile formulas and circles once
more, so however often a calculation is stopped, the end is that of one
nobody stopped. The random books of `put_off.rs` hold this, stopped at
growing numbers of asks, for going on, F9, and an edit and its undoing in
between. Books in which arrays stand in circles of their own making are left
out there: what they show depends on the order of edits, stopped or not.

**The window** (`workbook/calculating.rs`). Entering, clearing, undoing,
filling, pasting, inserting and deleting cells, and F9, run where the window
is drawn with a run that ends after 300 ms. Nearly all calculations end in
that, and then everything is as it was before there were runs. When something
is left, a copy of the book goes on with it on another thread, and
`Book::take_results` puts the cells and the calculation state of the copy in
place. It does so only if the revision is the same and the cells are still
those the copy was made of; otherwise the copy is dropped and the work starts
again from the book as it is, whose `left` still names everything to do. So
no edit is lost to a calculation. As soon as the revision is another one the
copy is stopped: `settle_calculation` looks after each command and each frame.

While a book has something `left`:

- cells can be selected, scrolled and typed in, and undone. These read no
  value that is not there yet. An entry being typed pauses the calculation,
  after putting its part in place, so that the entry costs none of it;
- all other commands wait (sorting, filtering, copying, formats, printing,
  Goal Seek), as they would work on a book half calculated: `update` refuses,
  `is_modal` is true, so that no dialog opens, the root has only
  `calculating_handlers`, and the bars and panes take no press. What asks
  whether a dialog is open, and not whether commands wait, asks `is_held`;
- keys that go somewhere or select (Go To, the corners, what a formula reads,
  the next window) and those for the text of an entry are there too
  (`on_excel_keys_at_once`). Ctrl+Shift+" puts in no formula's value, as it
  would stay the earlier one; which formulas have theirs is not known before
  all are done, since a calculation stopped early lists only what changed;
- F4 and Ctrl+Y bring back what was undone, and repeat nothing. A repeat made
  when it is done has a moment like an entry, and is one step however its own
  calculation ends. Escape lets go of a heading's edge before it ends one;
- the list of a filter does not open. One that was open stays, with its
  ticks, until it can be taken;
- a press on a form control is an entry in its cell, and is let through as
  one. The end of a drag of a line's edge is too, since the line has its new
  size by then, but none begins;
- values are handed on to workbooks linked to this one when it is done;
- a save waits, and so does closing the window with a save. The recovery copy
  does not wait: it is calculated when it is opened;
- Esc clears `left` but not `pending`. The status bar says "Calculate" and
  every command is there again, as in a workbook calculated manually. F9
  or the next change that calculates (`Book::calculations`) goes on, also one
  made before the copy has noticed Esc;
- of several windows on a workbook the first calculates. Any of them can end
  it.

A file is opened inside a run without a time limit. Esc leaves the values the
file has.

Excel 365 (measured over COM, 2026-12-27, build 20625) does not answer its
window's messages while it calculates. Esc during F9 ended it within 0.3 s
with 355 of 1,500 formulas done, `CalculationState` pending, and the next F9
did the rest. `CalculationInterruptKey` starts as "any key". What it does
after a key in automatic mode was not measured and is not documented.

### Volatile functions

Volatility is a property of the last evaluation, not of the formula text:
the evaluator sets `Evaluation::volatile` when it calls NOW, TODAY, RAND,
RANDBETWEEN, RANDARRAY, OFFSET or INDIRECT. `Calc.volatile` holds those
cells, and every recalculation seeds them.

### Circular references and iteration

When Kahn's algorithm stalls, what still waits is on a circle of
references or downstream of one. `source_cycles` finds the strongly
connected groups not fed by other waiting cells (Tarjan's algorithm).
References are not reads, though: `=IF(FALSE,A1,5)` in A1 never looks at
A1, and Excel calls no circle there. So `Book::settle`
(`book/value_reads.rs`) runs the formulas of such a group against a
`CellSource` that notes the first read to meet a cell not worked out yet
(`formula::Watch`), runs each again once what it met is done, and what is
left waiting on itself is a true cycle. `tests/circular_oracle.rs` holds
the outcome against Excel's. Without iteration,
each cell on such a cycle shows 0 and is recorded in `Calc.circular`
(reported by `Book::circular_references`). With iteration on, the cycle
is evaluated round and round in cell order until every number moves by
less than `max_change` or `max_iterations` is reached, and again at every
calculation. A formula whose own
resolved reference points back at itself is treated as a cycle of one.

### Calculation settings

`CalcSettings` (`book/calc.rs`) mirrors Excel's options: `automatic`,
`iterative`, `max_iterations` (default 100) and `max_change` (default
0.001). In manual mode only the edited cells are computed and their
readers wait in `Calc.pending` until `calculate_now` or `calculate_sheet`;
`calculate_all` recomputes every formula. Settings are read from and
written to the workbook's `calcPr` (`package.rs`, `set_calc_attributes`).

### Lookup indexes

`LookupCache` (`crates/zcel_core/src/formula/eval/index.rs`) keeps
value-to-position indexes over ranges that lookups and criteria search,
built the second time a range is searched and bounded in size. It is never
checked against the cells; the book invalidates it whenever a shown value
changes (`Book::set_result`, spill changes).

A `RangeIndex` holds the range's numbers sorted, its text by case-folded
hash (and, once a search wants it, by text ignoring case), its booleans
and errors, each with the positions holding them. Exact lookups and
equality criteria find a value's run; nearest matches, comparisons
(`">=5"`) and wildcard patterns that start with fixed text find a stretch
of the sorted values by binary search (`nearest`, `select`,
`find_pattern`). A criterion's cells come back as a `Selection`; the
conditional aggregates and the database functions visit the positions of
the one passing fewest cells (or of two comparisons over one range
together, `fewest`), put back in order so sums add up as a scan does.
The approximate lookups of old (`LOOKUP`, `VLOOKUP`, `HLOOKUP`, `MATCH`)
search the filled cells of a range only, the index's `filled` list once
there is one.

Lookups compare numbers exactly and criteria to 15 significant digits,
as Excel does; nearest matches order numbers before text before
booleans.

It also holds the `GroupCache` (`eval/groupby.rs`): the groupings of
GROUPBY and PIVOTBY, keyed by their field ranges and the data rows
grouped, and dropped with the indexes when a cell of a field range
changes.

## Spill handling

Spill state lives in `Calc.spills`, a `Spills` (`book/spill.rs`):

- `by_anchor`: anchor cell to its `Spill` (the area it covers or would,
  the values row by row, and whether it is blocked);
- `covered`: each covered cell to its anchor and value index.

Covered cells hold nothing in the grid; `Book::get` falls back to the
spilled value. An evaluation returns `Evaluation::spill: Option<Spilled>`
and `Book::place` puts it on the sheet:

- if the formula reads cells inside its own spill area, the anchor shows
  0 and is a circular reference;
- the spill is blocked, and the anchor shows `#SPILL!`, when it would run
  off the sheet, overlap another active spill, cover an occupied cell or
  cover a merged cell;
- otherwise the anchor shows the first value and the rest are covered.

Cells that start or stop showing spilled values are queued as `moved` and
feed the next recalculation round, so their readers and any spill that
was blocked by them are recomputed. Rounds go on until nothing moves; an
array over a cell that has come and gone for more than eight of them
reads what it spills into by way of other cells, and is a circular
reference. Readers of an anchor also include
readers of every cell in its active area. Merging or unmerging cells calls
`Book::respill` for spills over the range.

A Ctrl+Shift+Enter array (`Formula::fixed`) does not spill: `place_fixed`
fills exactly its block, repeating a single row or column and padding with
`#N/A`, and is never blocked.

Spill references are `Expr::Spill` (`A1#`, optionally sheet-qualified).
The evaluator resolves them through `Book::spill_range` at run time and
records the area as a read, so a reference follows the array as it grows
or shrinks; a reference to a cell with no active spill gives that cell's
error or `#REF!`. Files store them as `_xlfn.ANCHORARRAY(A1)`;
`formula::spill_refs_to_file` and `spill_refs_from_file`
(`formula/parse.rs`) convert, and ANCHORARRAY is also callable directly
(`formula/eval/reference.rs`). On save a spilling formula is written as a
dynamic array formula over its area (`crates/zcel_io/src/arrays.rs`); on
load the cached values in its spill cells are skipped so it can spill
there again.

## Formula pipeline

- **Parse** (`crates/zcel_core/src/formula/parse.rs`): a tokenizer and
  recursive-descent parser produce an `Expr` tree (`formula/mod.rs`).
  Sheet names are resolved to `SheetId`s at parse time; function names
  are interned (`FnName`). Structured references are kept as
  `Expr::Structured` and resolved against tables when evaluated
  (`formula/structured.rs` rewrites them for renames and file form).
  Renaming a defined name rewrites every text that uses it
  (`formula/rename_names.rs`, `book/renames.rs`): the meaning stays, so
  only formulas the change hides or uncovers a name for are calculated.
- **Legacy formulas** (`formula/legacy.rs`): a formula from a file
  without dynamic-array marking gets `@` inserted where Excel would apply
  implicit intersection, so it keeps its old meaning.
- **Evaluate** (`formula/eval.rs`, `formula/eval/*` by function family):
  `evaluate_cell` walks the tree against a `CellSource` trait, which `Book`
  implements, and returns an `Evaluation` (value, optional spill, whether
  arrays were made, volatility, run-time reads).
- **Editing aids** (`formula/editing.rs`): reference spans for colouring,
  signatures and completion, F4 toggling; reference shifting for
  inserted lines, moves and fills lives in `parse.rs`.
- **Formula language** (`formula/locale.rs`): cells, the engine and files
  only ever hold the invariant en-US form. `FormulaLocale` translates at
  the editing boundary: `GridState` localises a cell's input when the
  editor or formula bar shows it and delocalises the entry on commit
  (decimal commas, `;` between arguments, array separators, localised
  function names, `TRUE`/`FALSE` and error values; never strings, sheet
  or defined names). The editing aids read localised text through the
  same type, and so do the dialogs that take formulas (Name Manager,
  conditional formats, validation), through `GridState::formula_locale`.
  Function names come from `formula/locale_names.rs`, written by
  `tools/formula_names/generate.py` from LibreOffice's translations
  (MPL 2.0) and the headings of Microsoft's function reference
  (`tools/formula_names/microsoft/`, written by `microsoft.py`). The language is chosen under Formulas > Formula Language,
  kept as `formula-language` in `settings.txt` in the configuration
  directory, and otherwise follows the system's. `ZCEL_FORMULA_LOCALE`
  overrides both at startup; a pick from the menu then takes over for
  the rest of the run.

## Rendering

`Workbook::render_grid` (`crates/zcel/src/workbook.rs`) sizes the viewport
in `GridState`, fits rows to wrapped text, and renders either one grid
area or the panes of a split. `render_grid_area` builds only the frozen
rows and columns plus the rows and columns on screen from the scroll
origin, skipping hidden ones. Plain cells (one line of text, perhaps a
fill) are painted by a single canvas under the rows, with a run of them
in a row reduced to one blank element for hit testing
(`workbook/plain.rs`); the active cell, merged cells, wrapped or shrunk
text, data bars, icons and links are full elements (`render_cell`). Text
overflowing into empty neighbours, borders, filter buttons, sparklines
and drawings are drawn as layers above the cells. `ZCEL_FRAME_STATS=1`
prints frame timings (`workbook/frames.rs`). Text runs on from cells out
of sight too: each pane lays a text out where it has the cell
(`workbook/run_on.rs`).

GPUI sets text level only. Turned text is placed by `zcel_core::turned`,
for the grid and the printed pages, and `workbook/turned.rs` paints it on
the plain cells' canvas letter by letter, from outlines `zcel_io::raster`
turns and that are kept as small pictures by font, size and angle; letters
too large for that are filled as paths. A text stays laid out while its
cell shows the same at the same size (`Texts`), so a frame that scrolls
lays out only the rows that come into view. It also
works out which edges between cells lean with their text; `plain.rs` fills
the cells between those, and `border_lines.rs` leaves their lines to it.

Everything is placed by four functions of `GridState`: `row_offset` and
`col_offset` (where a line starts in the cell area) and `row_span` and
`col_span` (the pixels between two lines). Page Layout view is the same
grid with space in those four: `state/page_layout.rs` lays the sheet's
rows and columns out in pages (`PageAxis`, one per axis, from the paper,
margins, print scale and breaks) and adds the margins of a page and the
gap before it to the span that crosses its first line. Drawing,
hit-testing, selection, scrolling, drags, drawings and the accessibility
frames therefore need nothing of their own in that view. What is not
cells is drawn round them: the paper under the cells and the headers and
footers over them (`workbook/page_layout.rs`), and the rulers outside the
headers (`workbook/rulers.rs`). A new layer that places things by adding
up sizes itself, and not through the four, will be wrong in Page Layout
view.
