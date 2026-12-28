//! Reading and writing workbooks as CSV or xlsx.
//!
//! xlsx files keep every worksheet, with defined names, number formats,
//! cell styles, conditional formats, data validation, column widths, row
//! heights, merged cells and dynamic arrays. CSV holds one sheet of values only:
//! saving writes what cells display, and loading treats every field as
//! data, never as a formula.

mod archive;
mod arrays;
mod binary;
mod cells;
mod chart_ex;
mod chart_look;
mod charts;
mod color_marks;
mod conditional;
mod consolidate;
mod custom_views;
mod data_tables;
pub mod delimited;
mod encryption;
mod ignored_errors;
mod layout;
mod line_sizes;
mod linked;
mod merges;
mod metadata;
mod metafile;
mod names;
mod numbers;
mod on_disk;
mod outline;
mod owner_file;
mod package;
mod panes;
mod pdf;
mod print;
mod protection;
mod range_picture;
pub mod raster;
mod report;
mod rich;
mod scenarios;
mod shared_formulas;
mod styles;
mod survey;
mod tables;
mod theme;
mod validation;
mod watches;

use std::fmt;
use std::io::Write;
use std::path::Path;

pub use pdf::{
    Exported, FontBook, LineTables, MAX_PAGES, export_job, export_pdf, layout_job, layout_pages,
    write_pdf,
};

use archive::Archive;
use rust_xlsxwriter::{Format as XlsxFormat, Workbook, Worksheet};
use std::collections::{HashMap, HashSet};

pub use archive::{MAX_ENTRIES, MAX_RATIO, MAX_UNCOMPRESSED, PackageLimit, RATIO_FLOOR};
pub use encryption::{MAX_PASSWORD, Password};
pub use on_disk::{Expected, Look, Stamp, Written};
pub use owner_file::{Held, Taken, is_unseen};
pub use package::properties::{package_parts, package_parts_in};
pub use package::signatures::is_signed;
pub use package::{file_has_macros, has_macros};
pub use range_picture::{LaidRange, RangePicture, picture_of_range, picture_of_rasters};
pub use raster::{Raster, picture_color, smaller_picture};
pub use report::{LoadReport, NotUnderstood, Unsupported, Warning};
use zcel_core::{
    Axis, Book, CellError, CellInput, CellRange, CellRef, CellStyle, CellValue, DateSystem,
    KeptFormula, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, SheetViewMode, SheetVisibility,
    formula,
};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The xlsx reader or writer failed.
    Xlsx(String),
    /// The file has no worksheet to read.
    NoWorksheet,
    /// The data does not fit in a sheet.
    TooLarge,
    /// The file extension is not one we read or write.
    UnsupportedFormat(String),
    /// The file is a zip archive larger than any workbook zcel can hold,
    /// as a zip bomb is.
    PackageTooLarge(PackageLimit),
    /// The workbook is encrypted and opens with a password, which was not
    /// given. From a save, the file saved into is.
    Encrypted,
    /// The password given is not the workbook's.
    WrongPassword,
    /// The workbook is encrypted in a way zcel does not read.
    UnsupportedEncryption(String),
    /// A sheet, the workbook or the file has a password, which an .ods file
    /// cannot hold.
    PasswordInOpenDocument,
    /// The workbook has a password to open it, which zcel does not write
    /// in an .xls file.
    PasswordInLegacyWorkbook,
    /// The file is an Excel 97-2003 workbook under another extension.
    LegacyWorkbook,
    /// The file is neither a zip package nor a compound file: damaged, or
    /// not a workbook at all.
    Corrupt(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Xlsx(e) => write!(f, "xlsx: {e}"),
            Self::NoWorksheet => f.write_str("the workbook has no worksheets"),
            Self::TooLarge => write!(
                f,
                "the data does not fit in {MAX_ROWS} rows by {MAX_COLS} columns"
            ),
            Self::UnsupportedFormat(ext) => write!(f, "unsupported file type \"{ext}\""),
            Self::PackageTooLarge(limit) => write!(f, "{limit}"),
            Self::Encrypted => f.write_str("the workbook is protected by a password"),
            // Excel's words.
            Self::WrongPassword => f.write_str(
                "The password you supplied is not correct. Verify that the CAPS LOCK key is off \
                 and be sure to use the correct capitalization.",
            ),
            Self::UnsupportedEncryption(detail) => {
                write!(
                    f,
                    "the workbook is encrypted in a way zcel can't open: {detail}"
                )
            }
            // Excel's words.
            Self::PasswordInOpenDocument => f.write_str(
                "The workbook you are trying to save is password protected. Password protected \
                 workbooks cannot be saved in an OpenDocument Spreadsheet. To save this file as an \
                 OpenDocument Spreadsheet, you must first remove the password.",
            ),
            Self::PasswordInLegacyWorkbook => f.write_str(
                "zcel can't save an Excel 97-2003 workbook with a password to open it; remove the \
                 password, or save as .xlsx",
            ),
            Self::LegacyWorkbook => f.write_str(
                "the file is an Excel 97-2003 workbook with an .xlsx name; rename it to .xls to \
                 open it",
            ),
            Self::Corrupt(detail) => {
                write!(f, "the file is damaged or is not a workbook ({detail})")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rust_xlsxwriter::XlsxError> for Error {
    fn from(e: rust_xlsxwriter::XlsxError) -> Self {
        Self::Xlsx(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Delimited text (.csv, .tsv, .txt): one sheet of values.
    Csv,
    Xlsx,
    /// xlsx with a VBA project, which the book does not model but a save
    /// carries over from the file it was loaded from, like every other
    /// part the book does not hold.
    Xlsm,
    /// An Excel template: an xlsx package whose workbook part says so.
    Xltx,
    /// A template with a VBA project, under the same rule as
    /// [`Format::Xlsm`].
    Xltm,
    /// Excel 97-2003, which holds less than a workbook does.
    Xls,
    /// Excel binary: a package like .xlsx with its parts in records, which
    /// may hold a VBA project under the same rule as [`Format::Xlsm`].
    Xlsb,
    /// OpenDocument spreadsheet, which holds less than a workbook does.
    Ods,
}

impl Format {
    /// The format implied by a file's extension.
    pub fn from_path(path: &Path) -> Result<Self, Error> {
        let ext = extension_of(path);
        match ext.as_str() {
            "csv" | "tsv" | "txt" => Ok(Self::Csv),
            "xlsx" => Ok(Self::Xlsx),
            "xlsm" => Ok(Self::Xlsm),
            "xltx" => Ok(Self::Xltx),
            "xltm" => Ok(Self::Xltm),
            "xls" => Ok(Self::Xls),
            "xlsb" => Ok(Self::Xlsb),
            "ods" => Ok(Self::Ods),
            _ => Err(Error::UnsupportedFormat(ext)),
        }
    }

    /// Whether a file of the format keeps macros: .xlsm, .xltm, .xlsb and
    /// .xls.
    pub fn keeps_macros(self) -> bool {
        matches!(self, Self::Xlsm | Self::Xltm | Self::Xlsb | Self::Xls)
    }

    /// Whether a file of the format is a template, which a new workbook
    /// is made from rather than opened.
    pub fn is_template(self) -> bool {
        matches!(self, Self::Xltx | Self::Xltm)
    }
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The delimiter a text file's extension implies: tabs for .tsv, else
/// commas.
fn delimiter_for(path: &Path) -> char {
    if extension_of(path) == "tsv" {
        '\t'
    } else {
        ','
    }
}

/// A loaded book, with what loading it had to leave out.
#[derive(Debug)]
pub struct Loaded {
    pub book: Book,
    pub report: LoadReport,
    /// The file is encrypted: it opened with the password given. One Excel
    /// encrypted with its own password, which opens without, is not.
    pub encrypted: bool,
}

/// Reads a CSV or xlsx file, chosen by extension. A CSV file becomes a
/// one-sheet book whose sheet is named after the file. The report says
/// what the file holds that the book does not, and what was not
/// understood; it is empty for a file zcel holds in full.
///
/// An encrypted workbook fails with [`Error::Encrypted`]; see
/// [`load_with_password`].
pub fn load(path: &Path) -> Result<Loaded, Error> {
    load_with_password(path, None)
}

/// Like [`load`], opening a workbook that is encrypted with `password`. A
/// file that is not encrypted opens whatever the password. A wrong one
/// fails with [`Error::WrongPassword`]. A file whose encrypted content was
/// damaged or changed opens, as in Excel, if a workbook is left in it, and
/// the report says so.
pub fn load_with_password(path: &Path, password: Option<&Password>) -> Result<Loaded, Error> {
    Format::from_path(path)?;
    load_bytes(path, std::fs::read(path)?, password, path.parent())
}

/// Like [`load_with_password`], with the file as it was when it was read,
/// for [`Stamp::look`] to tell whether somebody has written it since.
pub fn load_seen(
    path: &Path,
    password: Option<&Password>,
) -> Result<(Loaded, Option<Stamp>), Error> {
    Format::from_path(path)?;
    // Before it is read, so that a change meanwhile is one.
    let seen = Stamp::of(path);
    let bytes = std::fs::read(path)?;
    let seen = seen.map(|seen| seen.holding(&bytes));
    let loaded = load_bytes(path, bytes, password, path.parent())?;
    Ok((loaded, seen))
}

/// The largest file a link is updated from. One opened by hand may be as
/// large as it is; this one's size is up to whoever has the other end.
const LARGEST_SOURCE: u64 = 1 << 30;

/// Reads the workbook a link leads to. The path came from a file: only
/// what [`links::reach`] calls here or on another computer is opened (it
/// is the caller's to have asked about that one, and about a drive that is
/// none of this one's), only if it is a file,
/// and no more than a gigabyte of it is read. `stop` ends the reading
/// between two parts of it.
pub fn load_source(path: &Path, stop: &std::sync::atomic::AtomicBool) -> Result<Loaded, Error> {
    use std::io::Read;
    let refused = |why: &str| Error::Io(std::io::Error::other(why.to_owned()));
    let reach = links::reach(&path.to_string_lossy());
    if !matches!(reach, links::Reach::Here | links::Reach::Computer(_)) {
        return Err(refused("not the path of a file"));
    }
    if reach == links::Reach::Here && links::led_away(path, links::is_own_disk).is_some() {
        return Err(refused("a link on the disk leads to another computer"));
    }
    Format::from_path(path)?;
    // Before it is opened, which waits for ever on some that are no files.
    if !std::fs::metadata(path)?.is_file() {
        return Err(refused("not a file"));
    }
    let file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let too_large = || refused("the file is larger than a gigabyte");
    if size > LARGEST_SOURCE {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    // It may grow as it is read.
    let mut rest = file.take(LARGEST_SOURCE + 1);
    while (&mut rest).take(1 << 20).read_to_end(&mut bytes)? > 0 {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(refused("stopped"));
        }
    }
    if bytes.len() as u64 > LARGEST_SOURCE {
        return Err(too_large());
    }
    // Its values are all that is wanted: the pictures it links to are other
    // files, which nobody asked for.
    load_bytes(path, bytes, None, None)
}

/// Reads the workbook in `bytes`, from the file at `path`. `folder` is where
/// the pictures it links to are looked for; without one none is read.
fn load_bytes(
    path: &Path,
    bytes: Vec<u8>,
    password: Option<&Password>,
    folder: Option<&Path>,
) -> Result<Loaded, Error> {
    with_room(|| load_here(path, bytes, password, folder))
}

/// Runs `work` on a thread with the stack a main thread has. Books are
/// read and saved on the threads an application has for such work, whose
/// stack is a fraction of that on some systems, and a formula of thousands
/// of operators is a tree as deep. What stops the calculations of the
/// thread it is called on stops these.
fn with_room<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    const STACK: usize = 8 << 20;
    let run = zcel_core::CalcRun::current();
    let work = || match run {
        Some(run) => run.watch(work),
        None => work(),
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK);
        let done = thread.spawn_scoped(scope, work);
        match done.expect("a thread can be started").join() {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

fn load_here(
    path: &Path,
    bytes: Vec<u8>,
    password: Option<&Password>,
    folder: Option<&Path>,
) -> Result<Loaded, Error> {
    let format = Format::from_path(path)?;
    if format == Format::Csv {
        return load_delimited(path, &bytes, &delimited::ImportOptions::detect(&bytes));
    }
    // An encrypted workbook is a compound file whatever its extension.
    let opened = encryption::open(bytes, password)?;
    let is_signed = package::signatures::are_in(&opened.bytes);
    let mut loaded = match format {
        Format::Xls | Format::Xlsb | Format::Ods => match binary::convert(&opened.bytes)? {
            Some(package) => {
                let mut loaded = read_package_in(package.bytes, Some(path), folder)?;
                for what in package.lost {
                    loaded.report.unreadable(what);
                }
                let damaged = package.damaged;
                loaded.report.parts(Warning::PartDamaged, damaged);
                let controls = package.controls;
                loaded
                    .report
                    .unsupported(Unsupported::FormControls, controls);
                loaded
            }
            None => read_other(opened.bytes, path)?,
        },
        _ => read_package_in(opened.bytes, Some(path), folder)?,
    };
    loaded.encrypted = opened.encrypted;
    if opened.changed {
        loaded.report.changed();
    }
    if is_signed {
        loaded.report.signed();
        loaded.book.set_signed(true);
    }
    Ok(loaded)
}

/// Reads a delimited file's `bytes` with the import prompt's `options`
/// into a one-sheet book named after the file at `path`.
pub fn load_delimited(
    path: &Path,
    bytes: &[u8],
    options: &delimited::ImportOptions,
) -> Result<Loaded, Error> {
    let mut book = delimited::read(bytes, options)?;
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        // Names other spreadsheets reject just keep the default.
        let _ = book.rename_sheet(book.first_sheet(), stem);
    }
    Ok(Loaded {
        book,
        report: LoadReport::new(),
        encrypted: false,
    })
}

/// Writes a CSV or xlsx file, chosen by extension. CSV holds one sheet, so
/// only `sheet` is written; xlsx holds them all. The file is replaced only
/// once the new one is complete, so a failed save leaves it as it was.
pub fn save(book: &Book, sheet: SheetId, path: &Path) -> Result<(), Error> {
    save_as(book, sheet, path, None)
}

/// Like [`save`], also carrying over what `source`, the file the book was
/// loaded from, holds that the book does not model: the VBA project,
/// charts, pictures, comments, tables, pivot tables, print settings,
/// document properties and anything else. The saved file is that package
/// with the parts the book models replaced; sheets are matched by the ids
/// the file gave them, so a renamed sheet keeps its drawings. Without a
/// source the content comes from `path` itself, which is what saving a file
/// in place needs. A book that was not loaded from an xlsx file is written
/// from scratch. A macro-enabled file needs no macros in it: what makes it
/// one is the content type of its workbook part, and Excel opens it.
pub fn save_as(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: Option<&Path>,
) -> Result<(), Error> {
    save_with(book, sheet, path, source, SaveOptions::default())
}

/// How a file is written, beyond what the book says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveOptions {
    /// Start a delimited file with a UTF-8 byte order mark, as Excel's
    /// "CSV UTF-8" type does (its plain "CSV" writes the system code
    /// page instead; zcel always writes UTF-8). Other formats ignore it.
    pub utf8_bom: bool,
    /// Encrypt the workbook under this password, which then opens it.
    /// Delimited text cannot be encrypted and ignores it.
    pub password: Option<Password>,
    /// What opens the file the book came from, when that is encrypted;
    /// `password` is tried too. A source that neither opens fails the
    /// save, which would lose what the book does not model.
    pub source_password: Option<Password>,
}

/// Like [`save_as`], writing the file as `options` say.
pub fn save_with(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: Option<&Path>,
    options: SaveOptions,
) -> Result<(), Error> {
    prepare_with(book, sheet, path, source, options)?.write(path)
}

/// A file that is made and not written yet, for the caller to ask first
/// whether to go on without what its format cannot hold.
#[derive(Debug)]
pub struct Prepared {
    bytes: Vec<u8>,
    left_out: Vec<&'static str>,
    damaged: Vec<String>,
    missed: package::drawings::kept::Missed,
    settled: package::grafts::Settled,
}

impl Prepared {
    /// Tells `book`, which this was made of, what its drawings need and the
    /// file written has no more, or has under other numbers. Whoever goes
    /// on with the book and saves it into that file calls this once the
    /// file is written; without it copies of deleted sheets lose shapes at
    /// the save after the next, and images change places in formats that do
    /// not number them.
    ///
    /// It also says which parts of the file copied sheets have now, that the
    /// next save goes on with those.
    pub fn remember_in(&self, book: &mut Book) {
        self.settled.tell(book);
        for sheet in &self.missed.sheets {
            book.forget_file_sheet(*sheet);
        }
        for (sheet, parts) in &self.missed.drawings {
            book.keep_drawing_parts(*sheet, parts.clone());
        }
    }

    /// Whether the file the book came from is not in what is made, as it was
    /// not there, could not be read or is no workbook any more.
    /// [`Self::damaged`] says so too.
    pub fn without_source(&self) -> bool {
        self.damaged
            .iter()
            .any(|d| d == NO_PACKAGE || d == NOT_READ)
    }

    /// What the workbook has that the file does not, each in a few words;
    /// empty for the formats Excel keeps everything in.
    pub fn left_out(&self) -> &[&'static str] {
        &self.left_out
    }

    /// What the file saved into holds that zcel could not read, its parts
    /// being damaged, and that the file made is without, each in a few
    /// words. A damaged part nothing is written over is kept as it is.
    pub fn damaged(&self) -> &[String] {
        &self.damaged
    }

    /// Writes the file to `path`, which should be the one it was made for:
    /// links in it are said from there.
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        replace_file(path, &self.bytes)
    }

    /// Like [`Self::write`], unless the file there is another than
    /// `expected`: the one the book was read from, or saved as last.
    pub fn write_over(&self, path: &Path, expected: Expected) -> Result<Written, Error> {
        on_disk::replace(path, &self.bytes, expected, || ())
    }
}

/// What [`save_with`] writes, not written yet.
pub fn prepare_with(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: Option<&Path>,
    options: SaveOptions,
) -> Result<Prepared, Error> {
    prepare_over(book, sheet, path, source, options, || {
        std::fs::read(source.unwrap_or(path)).ok()
    })
}

/// What [`save_from`] writes, not written yet.
pub fn prepare_from(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: &[u8],
    options: SaveOptions,
) -> Result<Prepared, Error> {
    prepare_over(book, sheet, path, None, options, || Some(source.to_vec()))
}

/// Like [`save_with`], for a book read from a package that is not a file
/// beside it any more: `source` is that package's bytes. A new workbook
/// made from a template keeps what the template holds this way, whatever
/// becomes of the template's file before the first save.
pub fn save_from(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    source: &[u8],
    options: SaveOptions,
) -> Result<(), Error> {
    prepare_from(book, sheet, path, source, options)?.write(path)
}

/// A copy of `drawing`, on `sheet` of `book`, to be pasted on any sheet of
/// any book: it holds the parts its element names in `package`, the file
/// the book was read from. Without the file a picture or a chart is what
/// the book holds of it, and a shape that needs more has no copy.
pub fn copied_drawing(
    book: &Book,
    sheet: SheetId,
    drawing: &zcel_core::Drawing,
    package: Option<&[u8]>,
) -> Option<zcel_core::Drawing> {
    package::drawings::copies::copied(book, sheet, drawing, package)
}

/// What `sheet` of `book` has in `package`, the file the book was read from
/// as [`as_package`] gives it, to go with it to another workbook
/// ([`zcel_core::Arrival`]). `None` for a sheet the file has not.
pub fn carried_sheet(
    book: &Book,
    sheet: SheetId,
    package: Option<&std::sync::Arc<[u8]>>,
) -> Option<std::sync::Arc<zcel_core::CarriedSheet>> {
    package::grafts::carried(book, sheet, package)
}

/// The package a workbook's file is read as, opened with `password` if it
/// is encrypted; `None` for a file that is no workbook.
pub fn as_package(bytes: Vec<u8>, password: Option<Password>) -> Option<std::sync::Arc<[u8]>> {
    let options = SaveOptions {
        source_password: password,
        ..SaveOptions::default()
    };
    let (bytes, _) = open_source(bytes, &options).ok()?;
    if !package::is_package(&bytes) {
        return None;
    }
    archive::check_bytes(&bytes).ok()?;
    // What is damaged in it has a stand-in, as for a save into it: none of
    // it is to damage another workbook.
    let (bytes, _) = package::damage::Damage::of(bytes).ok()?;
    Some(bytes.into())
}

pub mod characters;

/// Excel's built-in themes whole, and the files themes are kept in.
pub mod themes {
    pub use crate::package::themes::{
        read_colors, read_fonts, read_theme, write_colors, write_fonts, write_theme,
    };
    pub use crate::theme::{
        EFFECT_LABELS, effect_sets, effects_picture, font_set, own_fonts, preset,
    };
}

/// Where links to other workbooks lead.
pub mod links {
    pub use crate::package::links::{
        IsDisk, Reach, drive_of, is_absolute, is_own_disk, is_web, led_away, reach, rooted,
    };
}

/// Making shapes and changing them, whatever the file says of them.
pub mod shapes {
    pub use crate::package::drawings::edits::*;
}

/// SmartArt diagrams changed.
pub mod diagrams {
    pub use crate::package::drawings::diagrams::{
        Design, DesignNow, DiagramError, OwnColors, OwnLayout, OwnStyle, Shown, design_of, follows,
        is_right_to_left, new_diagram, resized, shown_in, size_at, with_design, with_outline,
    };
}

/// Makes the file, into the package `source` gives when the book was
/// loaded from one, which was the file `from`.
fn prepare_over(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    from: Option<&Path>,
    options: SaveOptions,
    source: impl FnOnce() -> Option<Vec<u8>> + Send,
) -> Result<Prepared, Error> {
    with_room(|| prepare_here(book, sheet, path, from, options, source))
}

fn prepare_here(
    book: &Book,
    sheet: SheetId,
    path: &Path,
    from: Option<&Path>,
    options: SaveOptions,
    source: impl FnOnce() -> Option<Vec<u8>>,
) -> Result<Prepared, Error> {
    let format = Format::from_path(path)?;
    let mut left_out = Vec::new();
    let mut damaged = Vec::new();
    let mut missed = Default::default();
    let mut settled = package::grafts::Settled::default();
    let bytes = match format {
        Format::Csv => {
            let text = write_delimited(book, sheet, delimiter_for(path));
            let bom: &[u8] = if options.utf8_bom {
                &[0xEF, 0xBB, 0xBF]
            } else {
                &[]
            };
            [bom, text.as_bytes()].concat()
        }
        Format::Xlsx
        | Format::Xlsm
        | Format::Xltx
        | Format::Xltm
        | Format::Xls
        | Format::Xlsb
        | Format::Ods => {
            match format {
                Format::Ods if options.password.is_some() => {
                    return Err(Error::PasswordInOpenDocument);
                }
                Format::Xls if options.password.is_some() => {
                    return Err(Error::PasswordInLegacyWorkbook);
                }
                _ => {}
            }
            // Only a book loaded from a package has one to save into.
            // Of a copy whose original is deleted, the drawings are in it.
            let from_file = (book.sheet_ids().iter())
                .any(|&s| book.drawings_file_sheet(s).is_some())
                || package::grafts::from_own_file(book);
            let source = if from_file {
                source()
            } else {
                // Nothing of it goes into this one, but Undo can put its
                // sheets back.
                if book.file_sheets().next().is_some()
                    && let Some(bytes) = source()
                    && let Ok((bytes, _)) = open_source(bytes, &options)
                    && archive::check_bytes(&bytes).is_ok()
                {
                    missed = package::drawings::kept::missed(&bytes, None, book);
                }
                None
            };
            if from_file && source.is_none() {
                damaged.push(NOT_READ.to_owned());
            }
            let original = source
                .map(|bytes| open_source(bytes, &options))
                .transpose()?;
            // One that something wrote over or cut short since it was read.
            let original = original.filter(|(bytes, _)| {
                let whole = package::is_package(bytes);
                if !whole {
                    damaged.push(NO_PACKAGE.to_owned());
                }
                whole
            });
            // What reading the file had to leave out is gone from it when
            // it is saved over, which only its own kinds are.
            let (original, unread) = original.unzip();
            // Whether the package was made of a file of another kind.
            let converted = unread.as_ref().is_some_and(|u| u.converted);
            if matches!(format, Format::Xls | Format::Ods) && package::signature_lines::any(book) {
                left_out.push("signature lines");
            }
            if matches!(format, Format::Xls | Format::Xlsb | Format::Ods) {
                let unread = unread.unwrap_or_default();
                left_out.extend(unread.lost);
                package::damage::add_lost(&unread.damaged, &mut damaged);
            }
            // What is damaged in it has a stand-in until the end.
            let (original, damage) = match original {
                Some(original) => {
                    // Merging inflates the original's parts too.
                    archive::check_bytes(&original)?;
                    // They were over the file as it was.
                    let original = package::signatures::without(original)?;
                    let (original, damage) = package::damage::Damage::of(original)?;
                    (Some(original), damage)
                }
                None => (None, Default::default()),
            };
            let merged = original.is_some();
            // Copies of sheets start from the parts of their originals.
            let had_file = original.is_some();
            let original = match original {
                None if package::grafts::from_another(book) => Some(package::grafts::empty()?),
                original => original,
            };
            let original = match original {
                Some(original) => {
                    let (original, told) = package::grafts::apply(original, book, converted)?;
                    settled = told;
                    Some(original)
                }
                None => None,
            };
            let told;
            let book = match settled.is_empty() {
                true => book,
                false => {
                    let mut copy = book.clone();
                    settled.tell(&mut copy);
                    told = copy;
                    &told
                }
            };
            // What drawings name goes by the file they were read from.
            let bound = (original.as_deref())
                .and_then(|original| package::drawings::kept::bound(book, original));
            let (book, bound) = match &bound {
                Some((book, bound)) => (book, bound),
                None => (book, &Default::default()),
            };
            let file_ids: Vec<Option<u32>> = book
                .sheet_ids()
                .iter()
                .map(|&s| book.file_sheet_id(s))
                .collect();
            // A sheet from the file whose notes and threads did not change
            // keeps the file's comment parts as they were.
            let keep_notes: Vec<bool> = book
                .sheet_ids()
                .iter()
                .zip(&file_ids)
                .map(|(&s, id)| {
                    let of_file = merged && id.is_some() && !settled.has_sheet(s);
                    of_file && !book.notes_changed(s)
                })
                .collect();
            let (generated, marks) = write_xlsx(book, &keep_notes)?;
            let package = match &original {
                Some(original) => {
                    package::merge(original, &generated, &file_ids, &keep_notes, format)?
                }
                None => {
                    let generated = package::numbered(generated, &file_ids)?;
                    match format {
                        Format::Xlsx | Format::Xls | Format::Xlsb | Format::Ods => generated,
                        _ => package::of_format(&generated, format)?,
                    }
                }
            };
            // Named styles and gradient fills, which the writer cannot say.
            let package = marks.apply(&package)?;
            // The book's own table styles, which the writer cannot say.
            let package = tables::with_table_styles(&package, book)?;
            let package = package::chart_sheets::apply(package, book)?;
            let (package, shapes) = package::controls::apply(package, book)?;
            let package =
                package::drawings::apply(package, book, original.as_deref(), &shapes, bound)?;
            let package = package::cell_pictures::apply(package, book)?;
            let package = package::background::apply(package, book)?;
            let package = package::header_pictures::apply(package, book)?;
            let package = package::pivots::apply(package, book)?;
            let package = package::slicers::apply(package, book)?;
            let package = package::timelines::apply(package, book)?;
            let package = package::themes::apply(package, book.theme())?;
            let package = package::links::apply(package, book, path)?;
            let package = package::links::lead_sources(package, book, path)?;
            let package = package::links::follow_own_file(package, from, path)?;
            let package = package::properties::apply(
                package,
                book,
                &package::properties::now(),
                original.as_deref().filter(|_| had_file),
            )?;
            if let Some(original) = &original {
                let written = !matches!(format, Format::Xls | Format::Ods);
                let written = written.then_some(&package[..]);
                missed = package::drawings::kept::missed(original, written, book);
            }
            let file = match format {
                Format::Xls | Format::Ods | Format::Xlsb => {
                    let written = if format == Format::Xlsb {
                        // Its XML parts are those of an .xlsx file.
                        let mut written = binary::write_xlsb(package)?;
                        written.bytes = damage.put_back(written.bytes, &mut damaged)?;
                        written
                    } else {
                        damage.all_lost(&mut damaged);
                        match format {
                            Format::Xls => binary::write_xls(package)?,
                            _ => binary::write_ods(package)?,
                        }
                    };
                    for what in written.lost {
                        if !left_out.contains(&what) {
                            left_out.push(what);
                        }
                    }
                    written.bytes
                }
                _ => damage.put_back(package, &mut damaged)?,
            };
            match &options.password {
                Some(password) => encryption::encrypt(&file, password)?,
                None => file,
            }
        }
    };
    Ok(Prepared {
        bytes,
        left_out,
        damaged,
        missed,
        settled,
    })
}

/// What a save is without when the file it goes into is there and is no
/// workbook any more.
const NO_PACKAGE: &str =
    "what zcel does not show of the workbook, such as macros, since its file is damaged";

/// The same when that file is not there or cannot be read, as on a drive
/// that is away for the moment.
const NOT_READ: &str =
    "what zcel does not show of the workbook, such as macros, since its file could not be read";

/// The columns of a sheet that have a width of their own, with it.
type SheetWidths = Vec<(u32, zcel_core::ColWidth)>;

/// What there is to say of a file of another format.
#[derive(Default)]
struct Unread {
    /// Whether it is of another format.
    converted: bool,
    /// What of it could not be read.
    lost: Vec<&'static str>,
    /// Which of its parts are damaged.
    damaged: Vec<String>,
}

/// The package a save goes into, opened with the passwords in `options`
/// when it is encrypted, and what of a file of another format is not in it.
fn open_source(bytes: Vec<u8>, options: &SaveOptions) -> Result<(Vec<u8>, Unread), Error> {
    let bytes = decrypt_source(bytes, options)?;
    // A binary workbook is saved into as the package it was read as.
    Ok(match binary::convert(&bytes)? {
        Some(package) => {
            let unread = Unread {
                converted: true,
                lost: package.lost,
                damaged: package.damaged,
            };
            (package.bytes, unread)
        }
        None => (package::with_usual_names(bytes)?, Unread::default()),
    })
}

fn decrypt_source(bytes: Vec<u8>, options: &SaveOptions) -> Result<Vec<u8>, Error> {
    if !bytes.starts_with(&encryption::COMPOUND_FILE) {
        return Ok(bytes);
    }
    let first = options.source_password.as_ref();
    let second = options.password.as_ref().filter(|p| Some(*p) != first);
    match (first, second) {
        (Some(_), Some(_)) => match encryption::open(bytes.clone(), first) {
            Err(Error::WrongPassword) => encryption::open(bytes, second),
            opened => opened,
        },
        _ => encryption::open(bytes, first.or(second)),
    }
    .map(|opened| opened.bytes)
}

/// Puts a file with `bytes` at `path`, whatever is there.
fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    on_disk::replace(path, bytes, Expected::Anything, || ()).map(drop)
}

/// `chart`, on `sheet` of `book`, given Excel's chart style `id` (the
/// gallery of Edit Chart, [`Chart::styles`](zcel_core::chart::Chart::styles)):
/// with the style's number, and showing what Excel's chart in the style
/// shows (the legend, which axes and gridlines show, data labels) and
/// drawing its series as it does (gaps, line widths, markers), its data
/// and colours of its own kept. The style's fills, lines and text are
/// written when the chart is saved. `None` if zcel has no such style for
/// the chart's kind.
pub fn chart_in_style(
    chart: &zcel_core::chart::Chart,
    id: u32,
    book: &Book,
    sheet: SheetId,
) -> Option<zcel_core::chart::Chart> {
    package::chart_parts::styled(chart, id, true, book, sheet)
}

/// `chart` with `part` put back as the chart's style has it (Reset to
/// Match Style): its fill, outline and text as the style gives them,
/// drawn and written so. `None` when zcel has no style for the chart.
pub fn chart_part_reset(
    chart: &zcel_core::chart::Chart,
    part: zcel_core::chart::Part,
    book: &Book,
    sheet: SheetId,
) -> Option<zcel_core::chart::Chart> {
    package::chart_parts::reset(chart, part, book, sheet)
}

/// `chart` drawn as its style draws its kind (gaps, line widths,
/// markers), what it shows kept: for a chart given another kind, which
/// keeps its style ([`Chart::set_type`](zcel_core::chart::Chart::set_type)).
/// The chart as it is when it has no style zcel has.
pub fn chart_in_its_style(
    chart: &zcel_core::chart::Chart,
    book: &Book,
    sheet: SheetId,
) -> zcel_core::chart::Chart {
    chart
        .style
        .and_then(|id| package::chart_parts::styled(chart, id, false, book, sheet))
        .unwrap_or_else(|| chart.clone())
}

/// Parses delimited text into a one-sheet book, treating every field as
/// data. The delimiter is whichever of comma, semicolon, tab and pipe the
/// text uses most on its first lines.
pub fn read_csv(text: &str) -> Result<Book, Error> {
    read_delimited(text, detect_delimiter(text))
}

/// Parses text split by `delimiter` into a one-sheet book, treating every
/// field as data.
pub fn read_delimited(text: &str, delimiter: char) -> Result<Book, Error> {
    delimited::read_text(
        text,
        &delimited::ImportOptions {
            delimiter,
            ..Default::default()
        },
    )
}

/// The delimiter the text's first lines use most, outside quotes; a comma
/// when none appears.
pub fn detect_delimiter(text: &str) -> char {
    let mut counts = [(',', 0usize), (';', 0), ('\t', 0), ('|', 0)];
    let mut quoted = false;
    for (lines, c) in text.chars().scan(0usize, |lines, c| {
        if c == '\n' {
            *lines += 1;
        }
        Some((*lines, c))
    }) {
        if lines >= 20 {
            break;
        }
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && let Some(count) = counts.iter_mut().find(|(d, _)| *d == c) {
            count.1 += 1;
        }
    }
    counts
        .iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map_or(',', |(d, _)| *d)
}

/// The text of a file that may be UTF-8 (with or without a byte order
/// mark), UTF-16 with one, or Windows-1252.
pub fn decode_text(bytes: &[u8]) -> String {
    delimited::Encoding::detect(bytes).decode(bytes)
}

/// The character a Windows-1252 byte stands for.
fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}',
        '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        other => char::from(other),
    }
}

/// The displayed values of a sheet's used range, as CSV with CRLF line
/// endings.
pub fn write_csv(book: &Book, sheet: SheetId) -> String {
    write_delimited(book, sheet, ',')
}

/// The displayed values of a sheet's used range, split by `delimiter`,
/// with CRLF line endings. Text that another program could take for a
/// formula (`=`, `+`, `-`, `@`, or a leading tab or return) gets a
/// quote in front, so a file zcel writes cannot carry a formula in.
///
/// A number in the General format is written with all fifteen of its
/// digits. Excel writes the eleven characters a cell shows, which loses
/// the rest for good; zcel does not follow it there.
pub fn write_delimited(book: &Book, sheet: SheetId, delimiter: char) -> String {
    let Some(used) = book.used_range(sheet) else {
        return String::new();
    };
    let mut text = zcel_core::delimited::write(
        (used.start.row..=used.end.row).map(|row| {
            (used.start.col..=used.end.col).map(move |col| {
                let at = CellRef::new(row, col);
                let value = book.get(sheet, at);
                let shown = match value {
                    Some(CellValue::Number(n)) if book.format_at(sheet, at).is_none() => {
                        zcel_core::entry::general_edit(*n)
                    }
                    _ => book.display(sheet, at).unwrap_or_default(),
                };
                let is_text = matches!(value, Some(CellValue::Text(_)));
                if is_text && shown.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                    format!("'{shown}")
                } else {
                    shown
                }
            })
        }),
        delimiter,
        "\r\n",
    );
    text.push_str("\r\n");
    text
}

/// Creates a sheet for each of `names` in a new book, so formulas can
/// refer to any of them; a name the book refuses gets one of its own,
/// which the report mentions.
fn add_sheets(names: &[String], report: &mut LoadReport) -> Result<(Book, Vec<SheetId>), Error> {
    let mut book = Book::new();
    let mut sheets = Vec::with_capacity(names.len());
    for (i, name) in names.iter().enumerate() {
        let sheet = if i == 0 {
            let first = book.first_sheet();
            if book.rename_sheet(first, name).is_err() {
                report.sheet_renamed(name, book.sheet_name(first));
            }
            first
        } else {
            match book.add_sheet(Some(name), None) {
                Ok(sheet) => sheet,
                Err(_) => {
                    let sheet = book
                        .add_sheet(None, None)
                        .map_err(|e| Error::Xlsx(e.to_string()))?;
                    report.sheet_renamed(name, book.sheet_name(sheet));
                    sheet
                }
            }
        };
        sheets.push(sheet);
    }
    Ok((book, sheets))
}

/// How files spell the names an advanced filter gives a sheet.
const ADVANCED_FILTER_NAMES: [(&str, &str); 2] = [
    ("_xlnm.Criteria", zcel_core::CRITERIA_NAME),
    ("_xlnm.Extract", zcel_core::EXTRACT_NAME),
];

/// The name `file_name` is in the book, when it is an advanced filter's.
fn advanced_filter_name(file_name: &str) -> Option<&'static str> {
    ADVANCED_FILTER_NAMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(file_name))
        .map(|(_, name)| *name)
}

/// The name a file gives `name`.
fn name_in_file(name: &zcel_core::DefinedName) -> &str {
    ADVANCED_FILTER_NAMES
        .iter()
        .find(|(_, n)| name.scope().is_some() && n.eq_ignore_ascii_case(name.name()))
        .map_or(name.name(), |(file, _)| file)
}

/// The formula of `name` as a file has it.
fn definition_in_file(book: &Book, name: &zcel_core::DefinedName) -> String {
    let definition = package::links::numbered(book, name.formula());
    if name.is_opaque() {
        definition
    } else {
        arrays::to_file(&book.tables_to_file(&definition))
    }
}

/// Defines the file's names, before any formula, so formulas link to what
/// they name.
fn define_names(
    book: &mut Book,
    defined: Vec<names::FileName>,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
    report: &mut LoadReport,
) {
    let mut names_skipped = 0;
    // A definition means the workbook's names, which a sheet with one of its
    // own spelt alike does not see.
    let mut own: HashSet<(SheetId, String)> = HashSet::new();
    for def in &defined {
        if let Some(sheet) = def.sheet.as_deref().and_then(sheet_named) {
            own.insert((sheet, def.name.to_lowercase()));
        }
    }
    let sheets = book.sheet_ids();
    let sheet_names: Vec<String> = sheets
        .iter()
        .map(|&s| book.sheet_name(s).to_owned())
        .collect();
    let seen_from = |name: &str| {
        let name = name.to_lowercase();
        let lone = sheets
            .iter()
            .position(|&s| !own.contains(&(s, name.clone())));
        sheet_names[lone.unwrap_or_default()].clone()
    };
    for def in defined {
        // Built-in names (print areas, the filter range) are not ours to
        // keep; the writer adds the filter range itself. The ranges of an
        // advanced filter are the sheet's names, as Excel shows them, and
        // so are a print area and titles that are not plain ranges, which
        // `print::load` reads.
        let mut def = def;
        if let Some(name) = advanced_filter_name(&def.name) {
            if def.sheet.is_none() {
                continue;
            }
            def.name = name.to_owned();
        }
        if let Some(name) = print::name_of_formula(&def) {
            def.name = name.to_owned();
        }
        if def.name.starts_with("_xlnm.") {
            continue;
        }
        let scope = match &def.sheet {
            Some(name) => match sheet_named(name) {
                Some(sheet) => Some(sheet),
                None => {
                    names_skipped += 1;
                    continue;
                }
            },
            None => None,
        };
        // Definitions we cannot read, such as references to other files,
        // are kept as text; a name zcel cannot accept at all is left out.
        let formula = arrays::from_file(&def.formula, &seen_from);
        let defined = match book.define_name(&def.name, scope, &formula) {
            Ok(_) => true,
            Err(zcel_core::NameError::Formula(_)) => book
                .define_opaque_name(&def.name, scope, &def.formula)
                .is_ok(),
            Err(_) => false,
        };
        if defined {
            book.set_name_details(&def.name, scope, def.hidden, def.comment.as_deref());
        } else {
            names_skipped += 1;
        }
    }
    report.not_understood(NotUnderstood::Names, None, names_skipped);
}

/// A formula's text as zcel writes it, from the text in a file:
/// the function prefixes taken off and other workbooks named rather than
/// numbered. `sheet` is the name of the one it is on.
fn formula_source(text: &str, sheet: &str, book_name: &dyn Fn(&str) -> Option<String>) -> String {
    let src = arrays::from_file(text, &|_| sheet.to_owned());
    // Only a reference in brackets can name another book.
    if src.contains('[') {
        formula::map_external_books(&src, book_name)
    } else {
        src
    }
}

/// Most cells the array formulas of a file may fill, all together, as many
/// as one formula can work out: a few bytes can ask for every cell of a
/// sheet. Those past it are kept as the file has them.
const MAX_ARRAY_CELLS: u64 = 1 << 22;

/// What a file's formula `src` at `at` becomes, and whether it is kept as
/// the file had it: a formula zcel cannot evaluate is, showing `value`
/// (the value the file stored for it). `array` is the array formula
/// starting at the cell, if any.
fn formula_input(
    book: &Book,
    sheet: SheetId,
    src: String,
    array: Option<arrays::ArrayFormula>,
    room: &mut u64,
    value: impl FnOnce() -> CellValue,
) -> (CellInput, bool) {
    let cells = array
        .filter(|a| !a.dynamic)
        .map_or(0, |a| u64::from(a.range.rows()) * u64::from(a.range.cols()));
    let fits = cells <= *room;
    if fits && book.reads_formula(&src) {
        *room -= cells;
        let input = match array {
            // Entered with Ctrl+Shift+Enter: it fills its block.
            Some(a) if !a.dynamic => CellInput::Array {
                formula: format!("={src}"),
                rows: a.range.rows(),
                cols: a.range.cols(),
            },
            Some(_) => CellInput::Typed(format!("={src}")),
            // Written before dynamic arrays: it keeps the one value it
            // showed, marked with `@`.
            None => {
                let src = book.legacy_formula(sheet, &src).unwrap_or(src);
                CellInput::Typed(format!("={src}"))
            }
        };
        return (input, false);
    }
    (CellInput::Kept(kept_as_filed(src, value(), array)), true)
}

/// A file's formula `src` kept as the file had it, showing `value`.
fn kept_as_filed(
    src: String,
    value: CellValue,
    array: Option<arrays::ArrayFormula>,
) -> KeptFormula {
    KeptFormula {
        formula: src,
        value,
        array: array.map(|a| a.range),
        dynamic: array.is_some_and(|a| a.dynamic),
    }
}

/// Whether zcel may decline to work out the formula `src`, whose file
/// value is then kept: whether it calls FORECAST.ETS or a companion, or
/// reads a name of another workbook the file says nothing of.
fn may_decline(book: &Book, src: &str) -> bool {
    src.contains("FORECAST.ETS") || book.reads_unread_name(src)
}

/// Whether working out any formula with a name in it may.
fn names_may_decline(book: &Book) -> bool {
    book.names()
        .iter()
        .any(|name| may_decline(book, name.formula()))
}

/// Blocks taller than this are checked for every cell rather than indexed
/// by row.
const TALL_ARRAY: u32 = 4096;

/// The array formulas of a sheet read so far, to tell the anchor of each
/// and the cells it spilled into, whose cached values loading leaves out
/// so it can spill there again. A formula zcel cannot evaluate is kept as
/// the file had it, with its cached value, and so are the cells it
/// spilled into.
#[derive(Default)]
struct Arrays {
    by_start: HashMap<CellRef, arrays::ArrayFormula>,
    /// Blocks of more than one cell, and which of them each row crosses.
    blocks: Vec<CellRange>,
    by_row: HashMap<u32, Vec<usize>>,
    tall: Vec<usize>,
    /// Anchors whose formula is kept.
    kept: HashSet<CellRef>,
}

impl Arrays {
    fn add(&mut self, array: arrays::ArrayFormula) {
        let range = array.range;
        self.by_start.entry(range.start).or_insert(array);
        if range.is_single() {
            return;
        }
        let index = self.blocks.len();
        self.blocks.push(range);
        if range.rows() > TALL_ARRAY {
            self.tall.push(index);
        } else {
            for row in range.start.row..=range.end.row {
                self.by_row.entry(row).or_default().push(index);
            }
        }
    }

    fn starting_at(&self, at: CellRef) -> Option<arrays::ArrayFormula> {
        self.by_start.get(&at).copied()
    }

    /// The anchor of the array formula that spilled into `at`, a cell
    /// other than the anchor, if it is a formula zcel evaluates.
    fn spilled_into(&self, at: CellRef) -> Option<CellRef> {
        self.by_row
            .get(&at.row)
            .into_iter()
            .flatten()
            .chain(&self.tall)
            .map(|&i| self.blocks[i])
            .find(|block| {
                block.contains(at) && block.start != at && !self.kept.contains(&block.start)
            })
            .map(|block| block.start)
    }
}

/// Reads an xlsx package: cells straight from the worksheet parts in one
/// pass each, then layout, styles, names, validation, conditional formats,
/// links, notes and the rest from the other parts. The file is read once
/// and each part inflated at most once. `path` is where it was read from,
/// which links to other workbooks and to pictures may start at.
fn read_package(bytes: Vec<u8>, path: Option<&Path>) -> Result<Loaded, Error> {
    read_package_in(bytes, path, path.and_then(Path::parent))
}

/// The same, with the pictures it links to looked for in `folder`, and none
/// read without one.
fn read_package_in(
    bytes: Vec<u8>,
    path: Option<&Path>,
    folder: Option<&Path>,
) -> Result<Loaded, Error> {
    let compound = bytes.starts_with(&encryption::COMPOUND_FILE);
    let archive = match Archive::from_bytes(bytes) {
        Ok(archive) => archive,
        // Not a zip archive: an old workbook, or not a workbook at all.
        Err(Error::Xlsx(e)) => {
            return Err(if compound {
                Error::LegacyWorkbook
            } else {
                Error::Corrupt(e)
            });
        }
        Err(e) => return Err(e),
    };
    let mut report = LoadReport::new();
    let mended = archive.mend();
    let file_sheets = names::workbook_sheets(&archive)?;
    if file_sheets.is_empty() {
        return Err(Error::NoWorksheet);
    }
    let names: Vec<String> = file_sheets.iter().map(|s| s.name.clone()).collect();
    let (mut book, sheets) = add_sheets(&names, &mut report)?;
    // Sheets the file hides stay hidden. Should a file hide every sheet,
    // the last one stays visible, as the book refuses to hide it.
    for (&sheet, file) in sheets.iter().zip(&file_sheets) {
        let _ = book.set_sheet_visibility(sheet, file.visibility);
        if file.chart {
            book.set_chart_sheet(sheet);
        }
    }
    // Before any value or formula, so dates are read in the file's system.
    book.set_date_system(names::read_date_system(&archive));
    book.set_properties(package::properties::read(&archive));
    // The file's sheet names, which may differ from the book's where one
    // was renamed, paired with the book's ids.
    let named: Vec<(String, SheetId)> = names.iter().cloned().zip(sheets.iter().copied()).collect();
    let mut by_name: HashMap<&str, SheetId> = HashMap::with_capacity(named.len());
    for (name, sheet) in &named {
        by_name.entry(name).or_insert(*sheet);
    }
    let sheet_named = |name: &str| by_name.get(name).copied();
    // The ids the file gave its sheets, by which a save finds their parts.
    for (name, id) in package::sheet_file_ids(&archive) {
        if let Some(sheet) = sheet_named(&name) {
            book.set_file_sheet_id(sheet, Some(id));
        }
    }
    let mut defined = names::read_defined_names(&archive).unwrap_or_default();
    custom_views::leave_out_names(&archive, &mut defined);
    // The list each sheet's filter ran over: an advanced filter's, where
    // the sheet turns out to have no AutoFilter.
    let filter_databases: HashMap<String, zcel_core::CellRange> = defined
        .iter()
        .filter(|d| d.name == package::FILTER_DATABASE)
        .filter_map(|d| Some((d.sheet.clone()?, package::name_range(&d.formula)?)))
        .collect();
    // Other workbooks and their cached cells, for external references;
    // formulas number the workbooks, zcel says where they are.
    let external_books = package::links::read(&archive, path);
    let paths: Vec<String> = external_books.iter().map(|b| b.path.clone()).collect();
    book.set_external_books(external_books);
    book.set_link_update(package::links::read_update(&archive));
    let book_name = |index: &str| -> Option<String> {
        let n: usize = index.parse().ok()?;
        paths
            .get(n.checked_sub(1)?)
            .filter(|path| !path.is_empty())
            .cloned()
    };
    for def in &mut defined {
        if def.formula.contains('[') {
            def.formula = formula::map_external_books(&def.formula, &book_name);
        }
    }
    define_names(&mut book, defined, &sheet_named, &mut report);

    // Tables, for structured references.
    for mut file_table in tables::read_tables(&archive, &sheet_named) {
        for column in &mut file_table.table.columns {
            let formulas = [&mut column.calculated_formula, &mut column.totals_formula];
            for formula in formulas.into_iter().flatten() {
                *formula = formula::map_external_books(formula, &book_name);
            }
        }
        if book.add_table(file_table.table).is_err() {
            report.not_understood(NotUnderstood::Names, None, 1);
        }
    }
    // A column's formula reads as its cells' do, with `@` where one from
    // before dynamic arrays took a single value.
    let mut read_so = Vec::new();
    for (ti, table) in book.tables().iter().enumerate() {
        for (i, c) in table.columns.iter().enumerate() {
            if let Some(src) = c
                .calculated_formula
                .as_ref()
                .filter(|_| !c.calculated_array)
                && let Some(now) = book.legacy_formula(table.sheet, src)
            {
                read_so.push((ti, i, Some(now)));
            }
        }
    }
    book.set_column_formulas(read_so);
    book.set_table_looks(tables::read_table_looks(&archive));

    // Constants go straight into the book as each sheet streams past;
    // formulas wait until every constant is in, so each one is computed
    // once, from the values it reads, and infers its format from them.
    let (_, dir) = names::workbook_part(&archive);
    let strings_part = format!("{dir}sharedStrings.xml");
    let strings = cells::read_shared_strings(&archive, &strings_part);
    if strings.cut {
        archive.note_damaged(&strings_part);
    }
    // The newer errors are saved as `#VALUE!` with metadata saying which.
    let errors = metadata::errors_by_vm(&archive);
    // So are pictures in cells.
    let pictures = metadata::pictures_by_vm(&archive);
    let mut later: Vec<(SheetId, CellRef, CellInput)> = Vec::new();
    let mut formulas: Vec<(SheetId, CellRef, CellInput)> = Vec::new();
    // Which entries the file says were typed after an apostrophe, where
    // their text says otherwise.
    let marks = styles::quoted_formats(&archive);
    let mut marked: Vec<(SheetId, CellRef, bool)> = Vec::new();
    let mut kept_count = 0;
    let mut on_file = Vec::new();
    // The file's values for formulas zcel may decline to work out.
    let mut results: Vec<zcel_core::FileResult> = Vec::new();
    let names_may_decline = names_may_decline(&book);
    let mut array_room = MAX_ARRAY_CELLS;
    let mut found: HashMap<String, cells::SheetRead> = HashMap::new();
    for (file, &sheet) in file_sheets.iter().zip(&sheets) {
        let mut arrays = Arrays::default();
        // Where in `results` the array formulas of this sheet are.
        let mut result_at: HashMap<CellRef, usize> = HashMap::new();
        let mut visit = |cell: &cells::CellRecord<'_>| -> Result<(), Error> {
            let at = cell.at().ok_or(Error::TooLarge)?;
            if let Some(range) = cell.array {
                arrays.add(arrays::ArrayFormula {
                    range,
                    dynamic: cell.dynamic,
                });
            }
            let patched;
            let value = match (
                &cell.value,
                cell.error_metadata.and_then(|vm| errors.get(&vm)),
            ) {
                (Some(cells::Value::Error(CellError::Value)), Some(e)) => {
                    patched = cells::Value::Error(*e);
                    Some(&patched)
                }
                (value, _) => value.as_ref(),
            };
            let quoted = cell.style.is_some_and(|s| marks.contains(&s));
            let picture = match value {
                Some(cells::Value::Error(CellError::Value)) => {
                    cell.error_metadata.and_then(|vm| pictures.get(&vm))
                }
                _ => None,
            };
            let stored = value.map(|v| cells::stored(v, &strings));
            if let Some(text) = &cell.formula {
                let src = formula_source(text, &file.name, &book_name);
                if !src.is_empty() {
                    let cached = || {
                        if let Some(picture) = picture {
                            return CellValue::Picture(picture.clone());
                        }
                        stored
                            .as_ref()
                            .and_then(cells::Stored::value)
                            .unwrap_or_else(|| CellValue::Text(String::new()))
                    };
                    let array = arrays.starting_at(at);
                    if stored.is_some() {
                        let block = array.map(|a| a.range);
                        let block = block.filter(|a| a.rows() > 1 || a.cols() > 1);
                        on_file.push(zcel_core::StoredValue {
                            sheet,
                            at,
                            value: cached(),
                            block: block.map(|a| (a.rows(), a.cols())),
                        });
                    }
                    if stored.is_some() && (names_may_decline || may_decline(&book, &src)) {
                        if array.is_some() {
                            result_at.insert(at, results.len());
                        }
                        results.push(zcel_core::FileResult {
                            sheet,
                            at,
                            kept: kept_as_filed(src.clone(), cached(), array),
                            spilled: Vec::new(),
                        });
                    }
                    let (input, kept) =
                        formula_input(&book, sheet, src, array, &mut array_room, cached);
                    if kept {
                        arrays.kept.insert(at);
                        kept_count += 1;
                    }
                    formulas.push((sheet, at, input));
                    if quoted {
                        marked.push((sheet, at, true));
                    }
                    return Ok(());
                }
            }
            // Text in runs keeps them.
            let rich = match &cell.value {
                Some(cells::Value::Shared(i)) => strings.rich(*i),
                Some(cells::Value::Text(_)) => cell.rich.as_ref(),
                _ => None,
            };
            let anchor = arrays.spilled_into(at);
            if let (Some(i), Some(stored)) = (anchor.and_then(|a| result_at.get(&a)), &stored) {
                results[*i].spilled.push((at, stored.to_input()));
            }
            match stored {
                _ if anchor.is_some() => {
                    if let Some(value) = stored.as_ref().and_then(cells::Stored::value) {
                        on_file.push(zcel_core::StoredValue {
                            sheet,
                            at,
                            value,
                            block: None,
                        });
                    }
                }
                _ if picture.is_some() => {
                    book.load_picture(sheet, at, picture.expect("checked"));
                }
                Some(_) if rich.is_some() => {
                    book.load_rich(sheet, at, rich.expect("checked"));
                    if book.is_quoted(sheet, at) != quoted {
                        marked.push((sheet, at, quoted));
                    }
                }
                Some(cells::Stored::Value(input, value)) => {
                    if (input.starts_with('\'') && matches!(value, CellValue::Text(_))) != quoted {
                        marked.push((sheet, at, quoted));
                    }
                    book.load_value(sheet, at, &input, value);
                }
                Some(cells::Stored::Typed(input)) => {
                    if quoted {
                        marked.push((sheet, at, true));
                    }
                    later.push((sheet, at, CellInput::Typed(input)));
                }
                None => {}
            }
            Ok(())
        };
        let read = archive.stream(&file.entry, |source| {
            cells::read_sheet(source, &strings, &mut visit)
        });
        if let Some(read) = read {
            let mut read = read?;
            if read.cut {
                archive.note_damaged(&file.entry);
            }
            archive.set_skeleton(&file.entry, std::mem::take(&mut read.skeleton));
            if read.lost_tables {
                report.unreadable("some data tables, whose results are plain values now,");
            }
            found.insert(file.name.clone(), read);
        }
        archive.check()?;
    }
    later.extend(formulas);
    // A calculation that ends before its time leaves what Excel worked out.
    book.apply_stored(&later, on_file);
    for (sheet, at, quoted) in marked {
        book.set_quoted(sheet, at, quoted);
    }
    kept_count += book.keep_declined(results);
    report.kept_formulas(kept_count);
    let (as_displayed, style) = names::read_precision_and_style(&archive);
    book.set_reference_style(style);
    // After the cells, so a manual-calculation file still computes once.
    if let Some(settings) = names::read_calc_settings(&archive) {
        book.set_calc_settings(settings);
    }
    let parts: Vec<(&str, &str, SheetId)> = file_sheets
        .iter()
        .zip(&sheets)
        .map(|(file, &sheet)| (file.name.as_str(), file.entry.as_str(), sheet))
        .collect();
    merges::read_merges(&archive, &parts, &mut book, &mut report);
    // After the cells, so each sheet's part is read without them.
    protection::read(&archive, &mut book, &sheet_named);
    ignored_errors::read(&archive, &mut book, &sheet_named);
    watches::read(&archive, &mut book, &sheet_named);
    let print_names = print::load(&archive, &mut book, &named);
    report.not_understood(NotUnderstood::Names, None, print_names);
    custom_views::load(&archive, &mut book, &named);
    validation::load(&archive, &mut book, &named, &mut report);
    match package::read_hyperlinks(&archive) {
        Some(links) => {
            for (name, links) in links {
                if let Some(sheet) = sheet_named(&name) {
                    for (range, link) in links {
                        book.set_hyperlink(sheet, range, link);
                    }
                }
            }
        }
        None => report.unreadable("hyperlinks"),
    }
    match package::read_notes(&archive) {
        Some(read) => {
            book.set_persons(read.persons);
            for (name, notes) in read.sheets {
                if let Some(sheet) = sheet_named(&name) {
                    for (at, note) in notes {
                        book.set_note(sheet, at, Some(note));
                    }
                }
            }
        }
        None => report.unreadable("notes"),
    }
    book.remember_loaded_notes();
    {
        let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
        let theme = archive.read_entry("xl/theme/theme1.xml");
        if let Some(theme) = package::themes::read(&archive, package::THEME) {
            book.set_theme(theme);
        }
        book.set_chart_accents(styles::theme_accents(theme.as_deref()));
        if let Some(theme) = theme.as_deref().and_then(package::shapes::theme) {
            book.set_shape_theme(theme);
        }
        book.set_named_styles(styles::named_styles(&styles, theme.as_deref()));
        let palette = styles::Palette::new(&styles, theme.as_deref());
        match package::sparklines::read(&archive, &palette) {
            Some(groups) => {
                for (name, groups) in groups {
                    if let Some(sheet) = sheet_named(&name) {
                        book.set_sparkline_groups(sheet, groups);
                    }
                }
            }
            None => report.unreadable("sparklines"),
        }
    }
    let mut read_pivots = 0;
    match package::pivots::read(&archive, path, &sheet_named) {
        Some(pivots) => {
            read_pivots = pivots.len();
            book.set_pivot_tables(pivots);
        }
        None => report.unreadable("pivot tables"),
    }
    let (mut drawn_charts, mut drawn_controls) = (0, 0);
    let mut previewed = HashMap::new();
    match package::drawings::read(&archive, folder) {
        Some(drawings) => {
            // A picture linked to a file that is not there, as Excel says
            // in its place, or one zcel cannot read.
            let unseen = drawings
                .values()
                .flatten()
                .filter(
                    |d| matches!(&d.kind, zcel_core::DrawingKind::Other(kind) if &**kind == "pic"),
                )
                .count();
            report.unsupported(Unsupported::Pictures, unseen);
            // Charts and form controls that are not drawn are counted by
            // the survey, from their parts.
            let shapes = drawings
                .values()
                .flatten()
                .filter(|d| match &d.kind {
                    zcel_core::DrawingKind::Other(kind) => {
                        !matches!(&**kind, "pic" | "graphicFrame" | "control")
                    }
                    zcel_core::DrawingKind::Shape(shape) => !shape.hidden && !shape.is_drawn(),
                    _ => false,
                })
                .count();
            report.unsupported(Unsupported::Shapes, shapes);
            drawn_charts = drawings
                .values()
                .flatten()
                .filter(|d| match &d.kind {
                    zcel_core::DrawingKind::Chart(chart) => !chart
                        .plots
                        .iter()
                        .any(|p| matches!(p.kind, zcel_core::chart::PlotKind::Other(_))),
                    _ => false,
                })
                .count();
            drawn_controls = drawings
                .values()
                .flatten()
                .filter(|d| matches!(d.kind, zcel_core::DrawingKind::Control(_)))
                .count();
            previewed = package::controls::previewed(&drawings);
            for (name, drawings) in drawings {
                if let Some(sheet) = sheet_named(&name) {
                    book.load_drawings(sheet, drawings);
                }
            }
        }
        None => report.unreadable("drawings"),
    }
    if package::slicers::read(&archive, &mut book, &sheet_named).is_none() {
        report.unreadable("slicers");
    }
    book.bind_pivot_charts();
    if package::timelines::read(&archive, &mut book, &sheet_named).is_none() {
        report.unreadable("timelines");
    }
    // Slicers and timelines zcel cannot read (of a data model) are frames
    // still; those of charts are counted among the charts.
    let frames = (book.sheet_ids().into_iter())
        .flat_map(|sheet| book.drawings(sheet))
        .filter(|d| {
            let chart = |xml: &str| xml.contains("/chart\"") || xml.contains("/chartex\"");
            matches!(&d.kind, zcel_core::DrawingKind::Other(kind) if &**kind == "graphicFrame")
                && !d.source.as_ref().is_some_and(|(xml, _)| chart(xml))
        })
        .count();
    report.unsupported(Unsupported::Objects, frames);

    match layout::read_layout(&archive, &mut found) {
        Some(layouts) => {
            // The default font, and the height Excel gave rows in it: a
            // sheet's default row height that nobody set.
            let (family, size) =
                styles::default_font(&archive.read_entry("xl/styles.xml").unwrap_or_default());
            let natural = names
                .iter()
                .filter_map(|name| layouts.get(name))
                .filter(|layout| !layout.custom_default_height)
                .find_map(|layout| layout.default_row_height);
            book.set_default_font(zcel_core::DefaultFont {
                family,
                size,
                row_points: natural.unwrap_or_else(|| natural_row_points(size)),
            });
            let mut parsed: HashMap<String, NumberFormat> = HashMap::new();
            for (name, &sheet) in names.iter().zip(&sheets) {
                let Some(layout) = layouts.get(name) else {
                    continue;
                };
                book.put_col_widths(sheet, layout.widths.iter().copied());
                for &(row, height) in &layout.row_heights {
                    book.set_row_height(sheet, row, Some(height));
                }
                book.set_default_row_height(
                    sheet,
                    layout
                        .default_row_height
                        .filter(|_| layout.custom_default_height),
                );
                book.set_default_col_width(sheet, layout.default_col_width);
                book.set_plain_col_width(sheet, layout.plain_col_width);
                book.set_frozen(sheet, layout.frozen);
                book.set_show_gridlines(sheet, !layout.gridlines_hidden);
                book.set_show_formulas(sheet, layout.show_formulas);
                book.set_show_zeros(sheet, !layout.zeros_hidden);
                book.set_show_headings(sheet, !layout.headings_hidden);
                book.set_right_to_left(sheet, layout.right_to_left);
                book.set_show_ruler(sheet, !layout.ruler_hidden);
                book.set_show_white_space(sheet, !layout.white_space_hidden);
                book.set_sheet_zoom(sheet, layout.zoom);
                book.set_view_mode(sheet, layout.view_mode);
                book.set_view_zoom(sheet, SheetViewMode::PageBreakPreview, layout.zoom_preview);
                book.set_view_zoom(sheet, SheetViewMode::PageLayout, layout.zoom_layout);
                book.set_consolidation(sheet, layout.consolidation.clone());
                book.set_scenarios(sheet, layout.scenarios.clone());
                book.set_show_outline_symbols(sheet, !layout.outline_symbols_hidden);
                let mut format = |code: &String| {
                    let known = parsed.entry(code.clone());
                    let format = known.or_insert_with(|| NumberFormat::new(code.as_str()));
                    Some(format.clone())
                };
                for (col, code) in &layout.col_formats {
                    book.set_line_format(sheet, Axis::Cols, *col, format(code));
                }
                for (row, code) in &layout.row_formats {
                    book.set_line_format(sheet, Axis::Rows, *row, format(code));
                }
                for (at, code) in &layout.formats {
                    book.set_cell_format(sheet, *at, format(code));
                }
                if layout.zero_height {
                    book.hide_run(sheet, Axis::Rows, 0, MAX_ROWS - 1);
                    let shown = layout.shown_rows.iter().copied();
                    book.set_lines_hidden(sheet, Axis::Rows, shown, false);
                }
                book.set_lines_hidden(
                    sheet,
                    zcel_core::Axis::Rows,
                    layout.hidden_rows.iter().copied(),
                    true,
                );
                for &col in &layout.hidden_cols {
                    book.set_col_hidden(sheet, col, true);
                }
                book.set_data_tables(sheet, layout.data_tables.clone());
                book.load_outline(
                    sheet,
                    zcel_core::Axis::Rows,
                    layout.row_levels.iter().copied(),
                    layout.collapsed_rows.iter().copied(),
                    layout.summary_above,
                );
                book.load_outline(
                    sheet,
                    zcel_core::Axis::Cols,
                    layout.col_levels.iter().copied(),
                    layout.collapsed_cols.iter().copied(),
                    layout.summary_left,
                );
                book.set_auto_filter(sheet, layout.auto_filter.clone());
                book.set_sheet_sort(sheet, layout.sheet_sort.clone());
                if layout.auto_filter.is_none()
                    && let Some(&range) = filter_databases.get(name)
                {
                    let filter = zcel_core::AdvancedFilter {
                        range,
                        active: layout.filter_mode,
                    };
                    book.set_advanced_filter(sheet, Some(filter));
                }
                report.not_understood(NotUnderstood::Filters, Some(name), layout.skipped_filters);
                // A plain style is kept for a row or a cell only where its
                // column or its row has another.
                for (col, style) in &layout.col_styles {
                    book.set_col_style(sheet, *col, Some(*style));
                }
                for (row, style) in &layout.row_styles {
                    book.set_row_style(sheet, *row, Some(*style));
                }
                for (at, style) in &layout.styles {
                    book.set_cell_style(sheet, *at, Some(*style));
                }
                book.set_tab_color(sheet, layout.tab_color);
                if let Some(id) = &layout.background {
                    let picture = package::background::read(&archive, name, id);
                    if picture.is_none() {
                        report.unsupported(Unsupported::Pictures, 1);
                    }
                    book.set_background(sheet, picture);
                }
                book.set_sheet_view(sheet, layout.view);
                book.set_selection_areas(sheet, layout.view_areas.clone());
                book.set_sheet_split(sheet, layout.split);
            }
            // CELL reads formats, styles and widths, applied just now.
            book.calculate_now();
        }
        None => report.unreadable(
            "column widths, number formats, styles, hidden rows and columns, and filters",
        ),
    }
    if let Some(index) = names::read_active_tab(&archive)
        && let Some(&sheet) = sheets.get(index)
    {
        book.set_active_sheet(Some(sheet));
    }
    match conditional::read_conditional_formats(&archive, &mut report) {
        Some(rules) => {
            for (name, rules) in rules {
                if let Some(sheet) = sheet_named(&name) {
                    book.set_conditional_rules(sheet, rules);
                }
            }
        }
        None => report.unreadable("conditional formatting"),
    }
    // Once the cells have their formats, which it rounds the formulas to.
    if as_displayed {
        book.read_precision_as_displayed();
    }
    let links = book.external_books().iter();
    let read_links = links.filter(|b| !b.path.is_empty()).count();
    survey::survey(
        &archive,
        drawn_charts,
        read_pivots,
        read_links,
        drawn_controls,
        &previewed,
        &mut report,
    );
    archive.check()?;
    let missing = (file_sheets.iter())
        .filter(|s| archive.index_of(&s.entry).is_none())
        .map(|s| s.name.clone())
        .collect();
    // Parts a reader could not read, which it took for missing, and those
    // no reader asks for: said here, once, whichever reader met them.
    archive.check_unread();
    report.parts(Warning::PartUnreadable, archive.unreadable());
    report.parts(Warning::PartDamaged, archive.damaged());
    report.parts(Warning::PartRepaired, archive.repaired());
    report.sheets(Warning::SheetsByOrder, mended.matched);
    report.sheets(Warning::SheetsMissing, missing);
    report.sheets(Warning::SheetsUnnamed, mended.unnamed);
    report.finish();
    Ok(Loaded {
        book,
        report,
        encrypted: false,
    })
}

/// What the tests that compare zcel's results with those saved in a file
/// (`tests/support/compare.rs`) read of it with a reader of their own: the
/// file as a package, which an .xls file is first made into, and by sheet
/// the errors its cells hold but for older versions say otherwise.
#[doc(hidden)]
pub fn cached_package(path: &Path) -> Result<(Vec<u8>, metadata::SheetErrors), Error> {
    let mut bytes = std::fs::read(path)?;
    if bytes.starts_with(&encryption::COMPOUND_FILE) {
        let package = binary::convert(&bytes)?;
        bytes = package
            .ok_or_else(|| Error::Corrupt("it holds no workbook".into()))?
            .bytes;
    }
    Ok((bytes, metadata::read_error_metadata(path)))
}

/// Reads a file that none of the readers of other formats took: an .xlsx
/// file with another extension, or no workbook at all.
fn read_other(bytes: Vec<u8>, path: &Path) -> Result<Loaded, Error> {
    let none = || Error::Corrupt("it holds no workbook".into());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|_| none())?;
    archive::check_declared(&zip)?;
    if zip.by_name(package::WORKBOOK).is_err() {
        return Err(none());
    }
    drop(zip);
    read_package(bytes, Some(path))
}

/// The height of a row in a default font of `size` when the file does not
/// say: Calibri 11's 15 points scaled, in whole pixels of 0.75 points.
fn natural_row_points(size: zcel_core::FontSize) -> f32 {
    let points = zcel_core::DEFAULT_ROW_POINTS * size.points() / 11.;
    (points / 0.75).round().max(1.) * 0.75
}

/// A package holding what the book models, written from scratch. Saving
/// into the file a book came from merges this into that file.
/// `keep_notes[i]` says the i-th sheet keeps the comment parts of the file
/// saved into, so its notes and threads are not written.
fn write_xlsx(book: &Book, keep_notes: &[bool]) -> Result<(Vec<u8>, styles::Marks), Error> {
    let mut workbook = Workbook::new();
    // The book's default font is the format of cells with no style, and
    // what every other format's text is in unless it says otherwise.
    let font = book.default_font();
    let base = styles::default_format(&font);
    if font != zcel_core::DefaultFont::calibri() {
        // The rows' height in it, in the whole pixels the writer keeps.
        // Widths stay in pixels of a 7-pixel digit, as below: the file's
        // widths are in characters of the default font, kept as read.
        let row_px = (font.row_points / 0.75).round().max(1.) as u32;
        workbook.set_default_format(&base, row_px, 64)?;
    }
    // The sheet in front: the one the book was left on, if it can be shown.
    let active = book
        .active_sheet()
        .filter(|s| book.sheet_visibility(*s) == SheetVisibility::Visible)
        .unwrap_or_else(|| book.first_visible_sheet());
    let mut formats: HashMap<(Option<String>, CellStyle), XlsxFormat> = HashMap::new();
    // Cells' rich text, in the order placeholders stand for it.
    let mut riches: Vec<zcel_core::RichText> = Vec::new();
    let mut empty_text = false;
    // The colours the writer is given, each as a value of its own, so the
    // package can name by theme again those the book names so.
    let colors = std::cell::RefCell::new(color_marks::ColorMarks::default());
    let mut rule_formats = styles::RuleFormats::default();
    // The formats in a named style or with a gradient fill, which the
    // writer has no setting for; see `styles::Marks`. Shared by the cells'
    // formats and the rows' and columns'.
    let marks = std::cell::RefCell::new(styles::Marks::default());
    // The writer format for a look.
    let mut format_of = |(style, format): &zcel_core::Look| {
        let code = format.as_ref().map(|f| f.code().to_owned());
        formats
            .entry((code, *style))
            .or_insert_with_key(|(code, style)| {
                let style = colors.borrow_mut().style(style);
                marks.borrow_mut().format(code.as_deref(), &style, &base)
            })
            .clone()
    };
    // The same for a row or a cell whose column, or row, would lend it
    // another: the writer takes its plain format for none, so a plain one
    // says, as it is without saying, that text sits at the bottom.
    let said = |format: &XlsxFormat, look: &zcel_core::Look| {
        let format = format.clone();
        if *look == zcel_core::Look::default() {
            format.set_align(rust_xlsxwriter::FormatAlign::Bottom)
        } else {
            format
        }
    };
    // Package entries of the sheets whose views have settings the writer
    // cannot mark, and those (see `view_flags` and `patched`).
    let mut flagged_sheets: Vec<(String, String)> = Vec::new();
    // Package entries of the sheets whose columns have a default width of
    // their own, which the writer has no setting for; see `patched`.
    let mut col_default_sheets: Vec<(String, zcel_core::DefaultColWidth)> = Vec::new();
    // Package entries of the sheets with shared formulas, and those
    // formulas; see `shared_formulas`.
    let mut shared_sheets: Vec<(String, Vec<shared_formulas::Run>)> = Vec::new();
    // Package entries of the sheets with groups, and what of them the
    // writer does not write; see `outline`.
    let mut collapsed_sheets: Vec<(String, outline::Collapsed)> = Vec::new();
    // The columns' widths by the worksheet's part, and what others have
    // there; the writer would round them.
    let mut width_sheets: Vec<(String, SheetWidths, f32)> = Vec::new();
    // And of the sheets hidden from some row on, with that row.
    let mut hidden_rests: Vec<(String, u32)> = Vec::new();
    let mut sized_sheets: Vec<(String, line_sizes::LineSizes)> = Vec::new();
    // Package entries of the sheets with data tables, which are declared
    // on their first cells once the writer has written those.
    let mut data_table_sheets: Vec<(String, Vec<zcel_core::DataTable>)> = Vec::new();
    let threads = package::threads::Plan::new(book, keep_notes);
    for (index, sheet) in book.sheet_ids().into_iter().enumerate() {
        let worksheet = workbook.add_worksheet();
        if !book.show_gridlines(sheet) {
            worksheet.set_screen_gridlines(false);
        }
        let flags = view_flags(book, sheet);
        if !flags.is_empty() {
            flagged_sheets.push((format!("xl/worksheets/sheet{}.xml", index + 1), flags));
        }
        let col_default = book.default_col_width(sheet);
        if col_default != zcel_core::DefaultColWidth::default() {
            col_default_sheets.push((format!("xl/worksheets/sheet{}.xml", index + 1), col_default));
        }
        worksheet.set_name(book.sheet_name(sheet))?;
        match book.sheet_visibility(sheet) {
            SheetVisibility::Visible => {}
            SheetVisibility::Hidden => {
                worksheet.set_hidden(true);
            }
            SheetVisibility::VeryHidden => {
                worksheet.set_very_hidden(true);
            }
        }
        // The first sheet is active by default, which a hidden one cannot be.
        if sheet == active {
            worksheet.set_active(true);
        }
        if let Some(color) = book.tab_color(sheet) {
            let color = colors.borrow_mut().mark(color);
            worksheet.set_tab_color(rust_xlsxwriter::Color::RGB(color.to_rgb()));
        }
        if let Some(view) = book.sheet_view(sheet) {
            // The writer puts the active cell at the selection's first cell;
            // `with_views` moves it where the book has it.
            let r = view.selection;
            worksheet.set_selection(
                r.start.row,
                r.start.col as u16,
                r.end.row,
                r.end.col as u16,
            )?;
            let frozen = book.frozen(sheet);
            let top_left = view.top_left;
            if frozen.is_none() {
                if top_left != CellRef::new(0, 0) {
                    worksheet.set_top_left_cell(top_left.row, top_left.col as u16)?;
                }
            } else if top_left.row >= frozen.rows && top_left.col >= frozen.cols {
                worksheet.set_freeze_panes_top_cell(top_left.row, top_left.col as u16)?;
            }
        }
        for (col, width) in book.col_widths(sheet) {
            // Only what tells the writer which columns are alike: it
            // stores pixels of a 7-pixel digit, and hides a column of none.
            // `with_widths` puts the widths in as they are.
            // MAX_COLS is 16 384, so every column fits in a u16.
            let pixels = (f64::from(width) * 7.).round().max(1.) as u32;
            worksheet.set_column_width_pixels(col as u16, pixels)?;
        }
        width_sheets.push((
            format!("xl/worksheets/sheet{}.xml", index + 1),
            book.col_width_settings(sheet).collect(),
            outline::usual_width(col_default, book.plain_col_width(sheet)),
        ));
        // Hidden after the widths, which the writer keeps for them.
        for col in book.hidden_cols(sheet) {
            worksheet.set_column_hidden(col as u16)?;
        }
        let looks = book.saved_looks(sheet);
        for (col, look) in &looks.cols {
            worksheet.set_column_format(*col as u16, &format_of(look))?;
        }
        for (row, look) in &looks.rows {
            worksheet.set_row_format(*row, &said(&format_of(look), look))?;
        }
        // The writer stores heights in whole pixels of 0.75 points and
        // marks each as custom: `line_sizes` puts the book's on the rows.
        // A sheet whose default is the font's leaves it to the font, as
        // Excel does.
        if let Some(default_height) = book.custom_default_row_height(sheet) {
            worksheet.set_default_row_height(f64::from(default_height));
        }
        for (row, height) in book.row_heights(sheet) {
            worksheet.set_row_height(row, f64::from(height.points))?;
        }

        write_filter(book, sheet, worksheet)?;
        outline::write_groups(book, sheet, worksheet)?;
        if let Some(marks) = outline::Collapsed::of(book, sheet) {
            collapsed_sheets.push((format!("xl/worksheets/sheet{}.xml", index + 1), marks));
        }
        sized_sheets.push((
            format!("xl/worksheets/sheet{}.xml", index + 1),
            line_sizes::LineSizes::of(book, sheet),
        ));
        if let Some(first) = hidden_rest(book, sheet) {
            hidden_rests.push((format!("xl/worksheets/sheet{}.xml", index + 1), first));
        }
        if !book.data_tables(sheet).is_empty() {
            data_table_sheets.push((
                format!("xl/worksheets/sheet{}.xml", index + 1),
                book.data_tables(sheet).to_vec(),
            ));
        }
        validation::write(book, sheet, worksheet)?;
        conditional::write_conditional_formats(
            book,
            sheet,
            worksheet,
            &mut colors.borrow_mut(),
            &mut rule_formats,
        )?;
        let frozen = book.frozen(sheet);
        if !frozen.is_none() {
            // Frozen columns are below MAX_COLS, so they fit in a u16.
            worksheet.set_freeze_panes(frozen.rows, frozen.cols as u16)?;
        }
        // Notes, and for each thread the placeholder note Excel pairs it
        // with, signed with the thread's id; `package::threads` writes the
        // threads themselves.
        let kept = keep_notes.get(index).copied().unwrap_or(false);
        if let Some(notes) = book.notes(sheet).filter(|_| !kept) {
            for (at, note) in notes.iter().filter(|(_, n)| !n.threaded) {
                let mut written = rust_xlsxwriter::Note::new(note.text.clone())
                    .set_visible(note.shape.is_some_and(|b| b.visible));
                written = match &note.author {
                    Some(author) => written.set_author(author),
                    None => written.set_author("").add_author_prefix(false),
                };
                worksheet.insert_note(at.row, at.col as u16, &written)?;
            }
        }
        for thread in &threads.sheets[index] {
            let written = rust_xlsxwriter::Note::new(thread.placeholder())
                .set_author(format!("tc={}", thread.id()))
                .add_author_prefix(false);
            let at = thread.at();
            worksheet.insert_note(at.row, at.col as u16, &written)?;
        }
        // The writer gives a cell in the plain format its row's or its
        // column's.
        let mut format_of = |book: &Book, sheet: SheetId, at: CellRef| {
            let look = (book.style_at(sheet, at), book.format_at(sheet, at).cloned());
            let format = format_of(&look);
            if looks.is_lent(at) {
                said(&format, &look)
            } else {
                format
            }
        };
        // Empty cells that look otherwise than their row or column says
        // are written blank, keeping their look.
        for &at in &looks.cells {
            if !book.is_occupied(sheet, at) {
                let format = format_of(book, sheet, at);
                worksheet.write_blank(at.row, at.col as u16, &format)?;
            }
        }
        let Some(used) = book.used_range(sheet) else {
            continue;
        };
        let mut shared = shared_formulas::Runs::default();
        for (at, input) in book.inputs_in(sheet, used) {
            let (row, col) = (at.row, at.col as u16);
            let value = book.get(sheet, at);
            let format = format_of(book, sheet, at);
            // An entry typed after an apostrophe is said to be, and no
            // other: Excel shows the apostrophe while the cell is edited,
            // and without it `007` becomes a number when entered again.
            let format = match book.is_quoted(sheet, at) {
                true => format.set_quote_prefix(),
                false => format,
            };
            if let Some(kept) = book.kept_formula(sheet, at) {
                arrays::write_kept(kept, at, worksheet, &format)?;
                continue;
            }
            // A table's headers are its column names, stored as text.
            if let Some(text) = package::header_text(book, sheet, at) {
                worksheet.write_string_with_format(row, col, text, &format)?;
                continue;
            }
            match input.strip_prefix('=') {
                Some(src) if book.is_formula(sheet, at) => {
                    let mut format_of = |cell| match cell == at {
                        true => format.clone(),
                        false => format_of(book, sheet, cell),
                    };
                    let written =
                        arrays::write_formula(book, sheet, at, src, worksheet, &mut format_of)?;
                    if let Some(text) = written {
                        shared.add(at, &text, book.is_shared_formula(sheet, at));
                    }
                }
                _ => match value {
                    Some(CellValue::Number(n)) => {
                        worksheet.write_number_with_format(row, col, *n, &format)?;
                    }
                    Some(CellValue::Bool(b)) => {
                        worksheet.write_boolean_with_format(row, col, *b, &format)?;
                    }
                    Some(CellValue::Text(s)) => match book.rich_text(sheet, at) {
                        // Runs go into the shared strings afterwards.
                        Some(rich) => {
                            let marker = rich::placeholder(riches.len());
                            riches.push(rich.clone());
                            worksheet.write_string_with_format(row, col, &marker, &format)?;
                        }
                        None if s.is_empty() => {
                            empty_text = true;
                            let marker = rich::EMPTY_TEXT;
                            worksheet.write_string_with_format(row, col, marker, &format)?;
                        }
                        None => {
                            worksheet.write_string_with_format(row, col, s, &format)?;
                        }
                    },
                    value @ Some(CellValue::Picture(_) | CellValue::Error(_)) => {
                        arrays::write_value(worksheet, at, value, &format)?;
                    }
                    None => {}
                },
            }
        }
        let runs = shared.finish();
        if !runs.is_empty() {
            shared_sheets.push((format!("xl/worksheets/sheet{}.xml", index + 1), runs));
        }
    }
    // The writer keeps the names of print areas to itself:
    // `print::with_print_settings` writes those.
    for name in book.names().iter().filter(|n| !print::is_name(n)) {
        let full = match name.scope() {
            Some(sheet) => format!(
                "{}!{}",
                formula::quote_sheet_name(book.sheet_name(sheet)),
                name_in_file(name)
            ),
            None => name.name().to_owned(),
        };
        let definition = definition_in_file(book, name);
        workbook.define_name(full, &format!("={definition}"))?;
    }
    let bytes = workbook.save_to_buffer()?;
    let bytes = rich::with_rich_strings(&bytes, &riches, empty_text)?;
    // The writer has no hidden flag or comment for names.
    let details: Vec<package::NameDetails> = book
        .names()
        .iter()
        .filter(|n| n.hidden() || n.comment().is_some())
        .map(|n| package::NameDetails {
            name: name_in_file(n).to_owned(),
            sheet: n.scope().and_then(|s| book.sheet_index(s)),
            hidden: n.hidden(),
            comment: n.comment().map(str::to_owned),
        })
        .collect();
    let bytes = package::with_name_details(&bytes, &details)?;
    let bytes = package::with_calc_settings(&bytes, book)?;
    // The writer has no hyperlinks for cells that hold a number or a
    // formula, nor for ranges, so they are all written into the package.
    let links: Vec<&[(zcel_core::CellRange, zcel_core::Hyperlink)]> = book
        .sheet_ids()
        .iter()
        .map(|&s| book.hyperlinks(s))
        .collect();
    let bytes = package::with_hyperlinks(&bytes, &links)?;
    let bytes = package::sparklines::with_sparklines(bytes, book)?;
    let views: Vec<Option<zcel_core::SheetView>> = book
        .sheet_ids()
        .iter()
        .map(|&s| book.sheet_view(s))
        .collect();
    let areas: Vec<&[zcel_core::CellRange]> = book
        .sheet_ids()
        .iter()
        .map(|&s| book.selection_areas(s))
        .collect();
    let bytes = package::with_views(&bytes, &views, &areas)?;
    let bytes = panes::with_splits(&bytes, book)?;
    let filters: Vec<(
        Option<&zcel_core::AutoFilter>,
        Option<&zcel_core::SortState>,
    )> = book
        .sheet_ids()
        .iter()
        .map(|&s| (book.auto_filter(s), book.sheet_sort(s)))
        .collect();
    let bytes = package::with_filters(&bytes, &filters)?;
    let advanced: Vec<package::AdvancedFilterEntry> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &s)| {
            Some(package::AdvancedFilterEntry {
                index,
                sheet: formula::quote_sheet_name(book.sheet_name(s)),
                filter: book.advanced_filter(s)?,
            })
        })
        .collect();
    let bytes = package::with_advanced_filters(&bytes, &advanced)?;
    let consolidated: Vec<(usize, String)> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &s)| Some((index, consolidate::element(book.consolidation(s)?))))
        .collect();
    let bytes = package::with_sheet_element(&bytes, "dataConsolidate", &consolidated)?;
    let scenarios: Vec<(usize, String)> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &s)| Some((index, scenarios::element(book.scenarios(s)?)?)))
        .collect();
    let bytes = package::with_sheet_element(&bytes, "scenarios", &scenarios)?;
    let merged: Vec<(usize, String)> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &s)| Some((index, merges::element(book, s)?)))
        .collect();
    let bytes = package::with_sheet_element(&bytes, "mergeCells", &merged)?;
    let bytes = print::with_print_settings(&bytes, book)?;
    let bytes = custom_views::with_custom_views(bytes, book)?;
    let bytes = package::with_tables(&bytes, book)?;
    let bytes = protection::with_protection(&bytes, book)?;
    let bytes = ignored_errors::with_ignored_errors(bytes, book)?;
    let bytes = watches::with_watches(bytes, book)?;
    let bytes = package::with_theme_colors(&bytes, colors.borrow().stands())?;
    let bytes = rule_formats.apply(&bytes)?;
    let bytes = package::threads::with_threads(bytes, &threads)?;
    let dates_1904 = book.date_system() == DateSystem::From1904;
    let bytes = patched(&bytes, |name, xml| {
        // zcel draws a new book in the Office 2013 - 2022 theme, so that is
        // the theme it is written with, as Excel 365 writes it when given
        // that theme: the writer's own is Office 2007's. Saved into a file,
        // the file's theme stays.
        if name == package::THEME {
            return Some(package::OFFICE_2013_THEME.to_owned());
        }
        if name == "xl/workbook.xml" {
            let xml = without_theme_version(xml);
            return Some(if dates_1904 {
                with_1904_dates(&xml)
            } else {
                xml
            });
        }
        let flags = flagged_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, f)| f);
        let runs = shared_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, r)| r);
        let col_default = col_default_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, d)| *d);
        let marks = collapsed_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, m)| m);
        // Only a sheet that says something of its columns.
        let widths = width_sheets
            .iter()
            .find(|(s, ..)| s == name)
            .filter(|_| {
                let head = xml.find("<sheetData").map_or("", |at| &xml[..at]);
                marks.is_some() || head.contains("<cols>")
            })
            .map(|(_, widths, usual)| (widths, *usual));
        let tables = data_table_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, t)| t);
        let sizes = sized_sheets
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, s)| s)
            .filter(|s| s.differ(xml));
        let rest = hidden_rests
            .iter()
            .find(|(s, _)| s == name)
            .map(|(_, r)| *r);
        let is_sheet = name.starts_with("xl/worksheets/");
        let settled = is_sheet.then(|| arrays::settled(xml)).flatten();
        let xml = settled.as_deref().unwrap_or(xml);
        let short = is_sheet.then(|| numbers::shorten(xml)).flatten();
        let numbered = short.is_some() || settled.is_some();
        let xml = short.as_deref().unwrap_or(xml);
        let xml = match runs {
            Some(runs) => shared_formulas::with_shared_formulas(xml, runs),
            None if flags.is_some()
                || col_default.is_some()
                || marks.is_some()
                || widths.is_some()
                || rest.is_some()
                || sizes.is_some()
                || numbered
                || tables.is_some() =>
            {
                xml.to_owned()
            }
            None => return None,
        };
        let xml = match tables {
            Some(tables) => data_tables::write(&xml, tables),
            None => xml,
        };
        let xml = match flags {
            Some(flags) => with_view_flags(&xml, flags),
            None => xml,
        };
        let xml = match sizes {
            Some(sizes) => sizes.write(&xml),
            None => xml,
        };
        let xml = match marks {
            Some(marks) => marks.write(&xml),
            None => xml,
        };
        let xml = match widths {
            Some((widths, usual)) => outline::with_widths(&xml, widths, usual),
            None => xml,
        };
        let xml = match rest {
            Some(first) => outline::hide_rest(&xml, first),
            None => xml,
        };
        Some(match col_default {
            Some(width) => with_default_col_width(&xml, width),
            None => xml,
        })
    })?;
    let mut marks = marks.into_inner();
    marks.take_styles(book);
    Ok((bytes, marks))
}

/// A worksheet's XML with the default width of its columns on its
/// `sheetFormatPr`, which the writer always writes and never with them:
/// `baseColWidth` before `defaultColWidth`, both before the row height,
/// as Excel orders them.
fn with_default_col_width(xml: &str, width: zcel_core::DefaultColWidth) -> String {
    let Some(at) = xml.find("<sheetFormatPr") else {
        return xml.to_owned();
    };
    let at = at + "<sheetFormatPr".len();
    let mut attrs = String::new();
    if let Some(base) = width.base {
        attrs.push_str(&format!(" baseColWidth=\"{base}\""));
    }
    // Widths are stored to a 256th, which `f64` prints in full.
    if let Some(width) = width.width {
        attrs.push_str(&format!(" defaultColWidth=\"{}\"", f64::from(width)));
    }
    format!("{}{attrs}{}", &xml[..at], &xml[at..])
}

/// The package with the entries `patch` rewrites (given each entry's name
/// and XML) replaced, for what the writer cannot set itself. The other
/// entries are copied as they are.
fn patched(bytes: &[u8], patch: impl Fn(&str, &str) -> Option<String>) -> Result<Vec<u8>, Error> {
    let zip_error = |e: zip::result::ZipError| Error::Xlsx(e.to_string());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(zip_error)?;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(zip_error)?;
        let name = entry.name().map_err(zip_error)?.into_owned();
        if !name.ends_with(".xml") {
            out.raw_copy_file(entry).map_err(zip_error)?;
            continue;
        }
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut entry, &mut xml)?;
        match patch(&name, &xml) {
            Some(xml) => {
                out.start_file(name, zip::write::SimpleFileOptions::default())
                    .map_err(zip_error)?;
                out.write_all(xml.as_bytes())?;
            }
            None => {
                drop(entry);
                let entry = zip.by_index(i).map_err(zip_error)?;
                out.raw_copy_file(entry).map_err(zip_error)?;
            }
        }
    }
    Ok(out.finish().map_err(zip_error)?.into_inner())
}

/// `xl/workbook.xml` without the `defaultThemeVersion` the writer gives
/// its Office 2007 theme: Excel writes none for the Office 2013 - 2022 one.
fn without_theme_version(xml: &str) -> String {
    let Some(at) = xml.find(" defaultThemeVersion=\"") else {
        return xml.to_owned();
    };
    let value = at + " defaultThemeVersion=\"".len();
    match xml[value..].find('"') {
        Some(len) => format!("{}{}", &xml[..at], &xml[value + len + 1..]),
        None => xml.to_owned(),
    }
}

/// `xl/workbook.xml` with `date1904="1"` on its `<workbookPr>`.
fn with_1904_dates(xml: &str) -> String {
    match xml.find("<workbookPr") {
        Some(i) => {
            let (head, tail) = xml.split_at(i + "<workbookPr".len());
            format!("{head} date1904=\"1\"{tail}")
        }
        None => xml.replacen("<sheets>", "<workbookPr date1904=\"1\"/><sheets>", 1),
    }
}

/// The attributes of the sheet's `<sheetView>` that the writer has no
/// setting for: formulas shown, zeros, headings and the outline bar
/// hidden, and the zoom.
fn view_flags(book: &Book, sheet: SheetId) -> String {
    let mut flags = Vec::new();
    if book.show_formulas(sheet) {
        flags.push("showFormulas=\"1\"".to_owned());
    }
    if !book.show_headings(sheet) {
        flags.push("showRowColHeaders=\"0\"".to_owned());
    }
    if !book.show_zeros(sheet) {
        flags.push("showZeros=\"0\"".to_owned());
    }
    if book.right_to_left(sheet) {
        flags.push("rightToLeft=\"1\"".to_owned());
    }
    if !book.show_ruler(sheet) {
        flags.push("showRuler=\"0\"".to_owned());
    }
    if !book.show_white_space(sheet) {
        flags.push("showWhiteSpace=\"0\"".to_owned());
    }
    if !book.show_outline_symbols(sheet) {
        flags.push("showOutlineSymbols=\"0\"".to_owned());
    }
    // As Excel writes them: the zoom of the view the sheet is in, then
    // the one each view keeps.
    let mode = book.view_mode(sheet);
    let zoom = |of: SheetViewMode| book.view_zoom(sheet, of);
    let (normal, preview, page) = (
        zoom(SheetViewMode::Normal),
        zoom(SheetViewMode::PageBreakPreview),
        zoom(SheetViewMode::PageLayout),
    );
    if mode == SheetViewMode::Normal {
        if let Some(zoom) = normal {
            flags.push(format!("zoomScale=\"{zoom}\" zoomScaleNormal=\"{zoom}\""));
        }
    } else {
        flags.push(format!("view=\"{}\"", mode.file_name()));
        let now = zoom(mode).unwrap_or(mode.first_zoom());
        if now != 100 {
            flags.push(format!("zoomScale=\"{now}\""));
        }
        flags.push(format!("zoomScaleNormal=\"{}\"", normal.unwrap_or(100)));
    }
    let own = |of: SheetViewMode, kept: Option<u16>| {
        if mode == of {
            Some(kept.unwrap_or(of.first_zoom()))
        } else {
            kept
        }
    };
    if let Some(zoom) = own(SheetViewMode::PageBreakPreview, preview) {
        flags.push(format!("zoomScaleSheetLayoutView=\"{zoom}\""));
    }
    if let Some(zoom) = own(SheetViewMode::PageLayout, page) {
        flags.push(format!("zoomScalePageLayoutView=\"{zoom}\""));
    }
    flags.join(" ")
}

/// A worksheet part with `flags` (attributes and their values, such as
/// `showFormulas="1"`) on its `<sheetView>`. The writer always writes one
/// view, with attributes.
fn with_view_flags(xml: &str, flags: &str) -> String {
    match xml.find("<sheetView ") {
        Some(i) => {
            let (head, tail) = xml.split_at(i + "<sheetView".len());
            format!("{head} {flags}{tail}")
        }
        None => xml.to_owned(),
    }
}

/// The sheet's AutoFilter and hidden rows. Rows are hidden as the book
/// has them rather than by the writer re-running the filter (hidden
/// columns are written with the widths).
fn write_filter(book: &Book, sheet: SheetId, worksheet: &mut Worksheet) -> Result<(), Error> {
    // The writer puts in the range (and the filter's defined name); the
    // columns' criteria are written into the package afterwards, since
    // the writer knows only some kinds.
    if let Some(filter) = book.auto_filter(sheet) {
        let r = filter.range;
        // MAX_COLS is 16 384, so every column fits in a u16.
        worksheet.autofilter(r.start.row, r.start.col as u16, r.end.row, r.end.col as u16)?;
        worksheet.filter_automatic_off();
    }
    let rest = hidden_rest(book, sheet).unwrap_or(MAX_ROWS);
    worksheet.hide_unused_rows(rest < MAX_ROWS);
    for (first, last) in book.hidden_runs(sheet, Axis::Rows) {
        if first < rest {
            for row in first..=last {
                worksheet.set_row_hidden(row)?;
            }
        }
    }
    Ok(())
}

/// The row from which on all are hidden, where that is most of the sheet.
/// As in Excel's files, such rows have no element of their own: the sheet
/// says rows without one are hidden, and those above all have one.
fn hidden_rest(book: &Book, sheet: SheetId) -> Option<u32> {
    let (first, last) = book.hidden_runs(sheet, Axis::Rows).next_back()?;
    (last == MAX_ROWS - 1 && first <= MAX_ROWS / 2).then_some(first)
}

fn cell_at(row: usize, col: usize) -> Option<CellRef> {
    let row = u32::try_from(row).ok().filter(|r| *r < MAX_ROWS)?;
    let col = u32::try_from(col).ok().filter(|c| *c < MAX_COLS)?;
    Some(CellRef::new(row, col))
}

/// Input that stores `text` as data: numbers, booleans and error names stay
/// as they would be typed, while anything that would turn into a formula,
/// lose a leading `'` or lose leading zeros (`007`, `0123`) is forced to
/// text.
fn data_input(text: &str) -> String {
    let leading_zero = text.len() > 1
        && text.starts_with('0')
        && !text.starts_with("0.")
        && !text.starts_with("0,")
        && matches!(CellValue::parse_input(text), Some(CellValue::Number(_)));
    if text.starts_with(['=', '\'']) || leading_zero {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// Typed input that gives the text `s`: quoted when it would otherwise be
/// taken for a number, date, boolean, error or formula.
pub(crate) fn text_input(s: &str) -> String {
    // A number too large to type is text, but gives its cell a format.
    let is_text = CellValue::parse_input_with_format(s)
        .is_some_and(|(value, format)| format.is_none() && value == CellValue::Text(s.to_owned()));
    if is_text && !s.starts_with('=') {
        s.to_owned()
    } else {
        format!("'{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A book with sample data on its first sheet, and that sheet's id.
    fn sample() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "Item"),
            ("B1", "Qty"),
            ("A2", "Apples, red"),
            ("B2", "3"),
            ("C2", "=b2*2"),
            ("D2", "=CONCAT(A2, \"!\")"),
            ("A3", "'007"),
            ("B3", "TRUE"),
            ("C3", "=1/0"),
            ("E5", "0.1"),
            ("F1", "2026-11-07"),
            ("F2", "12.5%"),
            ("F3", "14:30"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        (book, sheet)
    }

    #[test]
    fn csv_writes_displayed_values() {
        let (book, sheet) = sample();
        assert_eq!(
            write_csv(&book, sheet),
            "Item,Qty,,,,11/7/2026\r\n\
             \"Apples, red\",3,6,\"Apples, red!\",,12.50%\r\n\
             007,TRUE,#DIV/0!,,,14:30\r\n\
             ,,,,,\r\n\
             ,,,,0.1,\r\n"
        );
        let empty = Book::new();
        assert_eq!(write_csv(&empty, empty.first_sheet()), "");
    }

    #[test]
    fn csv_keeps_the_fifteen_digits_of_a_plain_number() {
        let numbers = [
            0.333333333333333,
            -1234567.89012345,
            123456789012345.,
            1.23456789012345e20,
            0.0000123456789012345,
            -1.23456789012345e-10,
            1.23456789012345e-200,
            1.23456789012345e200,
        ];
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (row, n) in (0..).zip(numbers) {
            book.set_number(sheet, CellRef::new(row, 0), n);
        }
        // A format of its own still decides what is written.
        book.set_input(sheet, at("B1"), "12.345%").unwrap();
        let text = write_csv(&book, sheet);
        assert!(text.starts_with("0.333333333333333,12.35%\r\n"), "{text}");
        let read = read_csv(&text).unwrap();
        for (row, n) in (0..).zip(numbers) {
            let cell = CellRef::new(row, 0);
            let got = read.get(read.first_sheet(), cell);
            assert_eq!(got, Some(&CellValue::Number(n)), "{text}");
        }
    }

    #[test]
    fn csv_reads_fields_as_data() {
        let book = read_csv("\u{feff}a,1,=1+1\r\n'x,TRUE,\"q,\"\"\"\n").unwrap();
        let s = book.first_sheet();
        assert_eq!(book.get(s, at("B1")), Some(&CellValue::Number(1.0)));
        assert_eq!(book.get(s, at("C1")), Some(&CellValue::Text("=1+1".into())));
        assert!(!book.is_formula(s, at("C1")));
        assert_eq!(book.get(s, at("A2")), Some(&CellValue::Text("'x".into())));
        assert_eq!(book.get(s, at("B2")), Some(&CellValue::Bool(true)));
        assert_eq!(book.get(s, at("C2")), Some(&CellValue::Text("q,\"".into())));
        assert_eq!(book.len(s), 6);
    }

    #[test]
    fn csv_rejects_too_many_columns() {
        let wide = ",".repeat(MAX_COLS as usize) + "x";
        assert!(matches!(read_csv(&wide), Err(Error::TooLarge)));
    }

    #[test]
    fn xlsx_round_trips_values_and_formulas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        let (original, sheet) = sample();
        save(&original, sheet, &path).unwrap();
        let book = load(&path).unwrap().book;
        let s = book.first_sheet();

        assert_eq!(book.input(s, at("A2")).as_deref(), Some("Apples, red"));
        assert_eq!(book.get(s, at("B2")), Some(&CellValue::Number(3.0)));
        // Formulas come back upper-cased, and are recalculated on load.
        assert_eq!(book.input(s, at("C2")).as_deref(), Some("=B2*2"));
        assert_eq!(book.get(s, at("C2")), Some(&CellValue::Number(6.0)));
        assert_eq!(
            book.input(s, at("D2")).as_deref(),
            Some("=CONCAT(A2, \"!\")")
        );
        assert_eq!(book.input(s, at("A3")).as_deref(), Some("'007"));
        assert_eq!(book.get(s, at("B3")), Some(&CellValue::Bool(true)));
        assert_eq!(
            book.get(s, at("C3")),
            Some(&CellValue::Error(CellError::Div0))
        );
        assert_eq!(book.get(s, at("E5")), Some(&CellValue::Number(0.1)));
        // Number formats are saved with each cell and read back.
        assert_eq!(book.display(s, at("F1")).as_deref(), Some("11/7/2026"));
        assert_eq!(book.display(s, at("F2")).as_deref(), Some("12.50%"));
        assert_eq!(book.display(s, at("F3")).as_deref(), Some("14:30"));
        assert_eq!(book.get(s, at("F2")), Some(&CellValue::Number(0.125)));
        assert_eq!(book.len(s), original.len(sheet));
    }

    #[test]
    fn xlsx_round_trips_patterns_diagonals_and_spread_text() {
        use zcel_core::{
            Border, BorderStyle, CellRange, Color, Diagonal, FillPattern, HAlign, StylePatch,
            Underline,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("extras.xlsx");
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "x").unwrap();
        let patterned = StylePatch {
            fill: Some(Some(Color::rgb(0xFF0000))),
            fill_pattern: Some(FillPattern::Gray125),
            fill_background: Some(Some(Color::rgb(0xFFFF00))),
            underline: Some(Underline::Double),
            h_align: Some(HAlign::Justify),
            unlocked: Some(true),
            formula_hidden: Some(true),
            diagonal: Some(Some(Diagonal {
                border: Border {
                    style: BorderStyle::Thin,
                    color: Some(Color::rgb(0x0070C0)),
                },
                up: true,
                down: false,
            })),
            ..StylePatch::default()
        };
        book.set_style(sheet, range("A1", "A1"), patterned);
        book.set_style(
            sheet,
            range("B1", "B1"),
            StylePatch {
                h_align: Some(HAlign::Distributed),
                diagonal: Some(Some(Diagonal {
                    border: Border::thin(),
                    up: true,
                    down: true,
                })),
                ..StylePatch::default()
            },
        );
        save(&book, sheet, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("xl/styles.xml").unwrap(), &mut xml)
            .unwrap();
        for needle in [
            r#"patternType="gray125""#,
            r#"<u val="double"/>"#,
            r#"horizontal="justify""#,
            r#"horizontal="distributed""#,
            r#"diagonalUp="1""#,
            r#"diagonalDown="1""#,
            r#"<protection locked="0" hidden="1"/>"#,
        ] {
            assert!(xml.contains(needle), "{needle} in {xml}");
        }

        let loaded = load(&path).unwrap().book;
        let again = loaded.first_sheet();
        let a1 = loaded.style_at(again, at("A1"));
        let mut want = zcel_core::CellStyle::default();
        patterned.apply(&mut want);
        assert_eq!(a1, want);
        let b1 = loaded.style_at(again, at("B1"));
        assert_eq!(b1.h_align, HAlign::Distributed);
        assert_eq!(
            b1.borders.diagonal,
            Some(Diagonal {
                border: Border::thin(),
                up: true,
                down: true,
            })
        );
    }

    #[test]
    fn xlsx_round_trips_cell_styles() {
        use zcel_core::{Border, BorderStyle, CellRange, Color, HAlign, StylePatch, VAlign};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("styled.xlsx");
        let (mut book, sheet) = sample();
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let header = StylePatch {
            bold: Some(true),
            fill: Some(Some(Color::rgb(0xDDEBF7))),
            h_align: Some(HAlign::Center),
            ..StylePatch::default()
        };
        book.set_style(sheet, range("A1", "F1"), header);
        book.set_style(
            sheet,
            range("B3", "B3"),
            StylePatch {
                font_family: Some(Some(zcel_core::FontFamily::named("Arial"))),
                font_size: Some(Some(zcel_core::FontSize::from_points(14.))),
                ..StylePatch::default()
            },
        );
        book.set_style(
            sheet,
            range("A2", "A3"),
            StylePatch {
                italic: Some(true),
                underline: Some(zcel_core::Underline::Single),
                strikethrough: Some(true),
                font_color: Some(Some(Color::rgb(0xC00000))),
                v_align: Some(VAlign::Top),
                ..StylePatch::default()
            },
        );
        let blue = Border {
            style: BorderStyle::Medium,
            color: Some(Color::rgb(0x0070C0)),
        };
        book.set_style(
            sheet,
            range("B2", "C3"),
            StylePatch::borders(Some(Border::thin()))
                .with_border(&[zcel_core::Side::Bottom], Some(blue)),
        );
        // Empty cells keep their styles, and a styled column keeps its own to
        // the end of the sheet, for cells filled in later too: it is saved as
        // the column's, as Excel saves it. (It was once saved cell by cell,
        // only as far as the rest of the sheet reached.)
        book.set_style(
            sheet,
            range("H4", "H4"),
            StylePatch::borders(Some(Border::thin())),
        );
        let column_g = CellRange::new(at("G1"), CellRef::new(MAX_ROWS - 1, 6));
        book.set_style(sheet, column_g, header);
        book.set_style(sheet, range("F2", "F2"), StylePatch::clear());
        save(&book, sheet, &path).unwrap();

        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        let styled = book.styled_cells(sheet);
        assert!(styled.contains(&at("H4")));
        let column = ["G1", "G5", "G6", "G1048576"].map(at);
        for cell in styled.into_iter().chain(column) {
            assert_eq!(
                loaded.style_at(s, cell),
                book.style_at(sheet, cell),
                "{cell}"
            );
        }
        assert!(loaded.style_at(s, at("F2")).is_default());
        // Number formats still come back alongside styles.
        assert_eq!(loaded.display(s, at("F1")).as_deref(), Some("11/7/2026"));
        assert!(loaded.style_at(s, at("F1")).bold);
        assert_eq!(loaded.len(s), book.len(sheet), "blank cells stay empty");
    }

    #[test]
    fn newer_functions_get_the_prefix_excel_expects() {
        use calamine::Reader;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("newer.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("A1", "x"),
            ("B1", "7"),
            ("C1", "=xlookup(\"x\", A1:A2, B1:B2)"),
            ("C2", "=IFS(B1>5, \"big\", TRUE, \"small\")"),
            ("C3", "=SUMIF(A1:A2, \"x\", B1:B2)"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        save(&book, s, &path).unwrap();

        // Excel shows #NAME? for newer functions saved without `_xlfn.`.
        let mut raw: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        let formulas = raw.worksheet_formula("Sheet1").unwrap();
        let formula = |row: u32| formulas.get_value((row, 2)).cloned().unwrap_or_default();
        assert!(formula(0).contains("_xlfn.XLOOKUP("), "{}", formula(0));
        assert!(formula(1).starts_with("_xlfn.IFS("), "{}", formula(1));
        assert!(!formula(2).contains("_xlfn"), "{}", formula(2));

        // Loading takes the prefixes off again.
        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        assert_eq!(
            loaded.input(s, at("C1")).as_deref(),
            Some("=XLOOKUP(\"x\", A1:A2, B1:B2)")
        );
        assert_eq!(loaded.display(s, at("C1")).as_deref(), Some("7"));
        assert_eq!(loaded.display(s, at("C2")).as_deref(), Some("big"));
        assert_eq!(loaded.display(s, at("C3")).as_deref(), Some("7"));
    }

    #[test]
    fn filled_columns_are_written_and_read_as_shared_formulas() {
        use std::io::Read;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut edits = Vec::new();
        for r in 1..=50 {
            let b = match r {
                // Typed differently, it ends one run and the next starts
                // below it.
                20 => "=A20*3".to_owned(),
                r => format!("=A{r}*2+SUM($A$1:A{r})"),
            };
            edits.push((s, at(&format!("A{r}")), r.to_string()));
            edits.push((s, at(&format!("B{r}")), b));
            edits.push((
                s,
                at(&format!("C{r}")),
                format!("=IF(B{r}>50,\"big\",\"small\")"),
            ));
            // Excel refuses shared formulas that name a sheet.
            edits.push((s, at(&format!("D{r}")), format!("=Sheet1!A{r}+1")));
        }
        book.apply(&edits);
        assert_eq!(book.shared_formula_cells(s), 149);
        save(&book, s, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(r#"<f t="shared" ref="B1:B19" si="0">A1*2+SUM($A$1:A1)</f>"#));
        assert!(xml.contains(r#"<f t="shared" ref="C1:C50" si="1">"#));
        assert!(xml.contains(r#"<f t="shared" ref="B21:B50" si="2">A21*2+SUM($A$1:A21)</f>"#));
        assert!(xml.contains("<f>A20*3</f>"));
        assert!(xml.contains("<f>Sheet1!A2+1</f>"));
        assert_eq!(xml.matches(r#"<f t="shared" si="#).count(), 18 + 49 + 29);

        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        for r in 1..=50 {
            for c in ["A", "B", "C", "D"] {
                let cell = at(&format!("{c}{r}"));
                assert_eq!(loaded.input(s, cell), book.input(s, cell), "{cell}");
                assert_eq!(loaded.display(s, cell), book.display(s, cell), "{cell}");
            }
        }
        assert_eq!(loaded.shared_formula_cells(s), 149, "read back as copies");
    }

    #[test]
    fn rows_blocks_names_and_let_are_written_and_read_as_shared_formulas() {
        use std::io::Read;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared-more.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.define_name("Rate", None, "=Sheet1!$A$1").unwrap();
        let mut edits = Vec::new();
        for r in 1..=20 {
            edits.push((s, at(&format!("A{r}")), r.to_string()));
            edits.push((other, at(&format!("A{r}")), (r * 10).to_string()));
            // A name, LET and a run of sheets down columns.
            edits.push((s, at(&format!("B{r}")), format!("=A{r}*Rate")));
            edits.push((s, at(&format!("C{r}")), format!("=LET(x,A{r},x*x+$A$1)")));
            edits.push((s, at(&format!("D{r}")), format!("=SUM(Sheet1:Other!A{r})")));
        }
        // A row filled right, and a block filled right and down.
        for (i, c) in ["F", "G", "H", "I"].into_iter().enumerate() {
            let left = ["A", "B", "C", "D"][i];
            edits.push((s, at(&format!("{c}22")), format!("={left}22+{left}$1")));
            for r in 24..=27 {
                edits.push((s, at(&format!("{c}{r}")), format!("=$A{r}*{left}$1")));
            }
        }
        book.apply(&edits);
        save(&book, s, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(r#"<f t="shared" ref="B1:B20" si="0">A1*Rate</f>"#));
        assert!(xml.contains(r#"<f t="shared" ref="C1:C20" si="1">_xlfn.LET("#));
        // Excel refuses a shared formula naming sheets.
        assert!(xml.contains("<f>SUM(Sheet1:Other!A2)</f>"));
        assert!(xml.contains(r#"<f t="shared" ref="F22:I22" si="2">A22+A$1</f>"#));
        assert!(xml.contains(r#"<f t="shared" ref="F24:I27" si="3">$A24*A$1</f>"#));
        assert_eq!(
            xml.matches(r#"<f t="shared" si="#).count(),
            19 + 19 + 3 + 15
        );

        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        for r in 1..=27 {
            for c in ["A", "B", "C", "D", "F", "G", "H", "I"] {
                let cell = at(&format!("{c}{r}"));
                assert_eq!(loaded.input(s, cell), book.input(s, cell), "{cell}");
                assert_eq!(loaded.display(s, cell), book.display(s, cell), "{cell}");
            }
        }
        assert_eq!(
            loaded.shared_formula_cells(s),
            book.shared_formula_cells(s),
            "read back as copies"
        );
    }

    #[test]
    fn dynamic_arrays_spill_again_after_xlsx() {
        use std::io::Read;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arrays.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("A1", "2"),
            ("A2", "3"),
            ("A3", "1"),
            ("B1", "=SORT(A1:A3, 1, -1)"),
            ("C1", "=SUM(B1#)"),
            ("D1", "={1,2;3,4}"),
            ("F1", "=SUM(A1:A3*2)"),
            ("G1", "=UNIQUE(A1:A3)"),
            ("H1", "=SEQUENCE(2)"),
            ("H2", "in the way"),
            ("I1", "=A1:A2+10"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        save(&book, s, &path).unwrap();

        // Excel's markup for dynamic arrays: array formulas over the cells
        // they spill into, marked through the cell metadata.
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(zip.by_name("xl/metadata.xml").is_ok());
        for markup in [
            r#"<c r="B1" cm="1"><f t="array" ref="B1:B3">_xlfn._xlws.SORT(A1:A3, 1, -1)</f>"#,
            r#"<c r="B2"><v>2</v></c>"#,
            ">SUM(_xlfn.ANCHORARRAY(B1))</f>",
            r#"<f t="array" ref="D1:E2">({1,2;3,4})</f>"#,
            r#"<c r="F1" cm="1"><f t="array" ref="F1">SUM(A1:A3*2)</f>"#,
            r#"<f t="array" ref="I1:I2">A1:A2+10</f>"#,
        ] {
            assert!(xml.contains(markup), "{markup} in {xml}");
        }
        assert!(
            !xml.contains(r#"ref="H1:H2""#),
            "a blocked spill takes one cell"
        );

        let loaded = load(&path).unwrap().book;
        let ls = loaded.first_sheet();
        let show = |cell: &str| loaded.display(ls, at(cell)).unwrap_or_default();
        assert_eq!(
            loaded.input(ls, at("B1")).as_deref(),
            Some("=SORT(A1:A3, 1, -1)")
        );
        assert_eq!(loaded.input(ls, at("C1")).as_deref(), Some("=SUM(B1#)"));
        assert_eq!(loaded.input(ls, at("D1")).as_deref(), Some("={1,2;3,4}"));
        assert_eq!(loaded.input(ls, at("B2")), None, "spilled, not stored");
        assert_eq!(
            loaded.spill_range(ls, at("B2")),
            Some(zcel_core::CellRange::new(at("B1"), at("B3")))
        );
        for (cell, want) in [
            ("B1", "3"),
            ("B2", "2"),
            ("B3", "1"),
            ("C1", "6"),
            ("E2", "4"),
            ("F1", "12"),
            ("G3", "1"),
            ("H1", "#SPILL!"),
            ("H2", "in the way"),
            ("I2", "13"),
        ] {
            assert_eq!(show(cell), want, "{cell}");
        }
    }

    #[test]
    fn groupby_and_pivotby_survive_xlsx() {
        use std::io::Read;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("groupby.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for (row, (region, year, sales)) in (1..).zip([
            ("East", "2024", "10"),
            ("West", "2024", "20"),
            ("East", "2025", "30"),
        ]) {
            book.set_input(s, at(&format!("A{row}")), region).unwrap();
            book.set_input(s, at(&format!("B{row}")), year).unwrap();
            book.set_input(s, at(&format!("C{row}")), sales).unwrap();
        }
        let formulas = [
            ("E1", "=GROUPBY(A1:A3, C1:C3, SUM)"),
            (
                "H1",
                "=GROUPBY(A1:A3, C1:C3, HSTACK(PERCENTOF, STDEV.S), , 0)",
            ),
            (
                "L1",
                "=PIVOTBY(A1:A3, B1:B3, C1:C3, LAMBDA(x, MAX(x)), , 0, , 0)",
            ),
            ("P1", "=PERCENTOF(C1, C1:C3)"),
        ];
        for (cell, input) in formulas {
            book.set_input(s, at(cell), input).unwrap();
        }
        save(&book, s, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        for markup in [
            r#"<f t="array" ref="E1:F3">_xlfn.GROUPBY(A1:A3, C1:C3, _xleta.SUM)</f>"#,
            "_xlfn.GROUPBY(A1:A3, C1:C3, _xlfn.HSTACK(_xleta.PERCENTOF, _xleta.STDEV.S), , 0)",
            "_xlfn.PIVOTBY(A1:A3, B1:B3, C1:C3, _xlfn.LAMBDA(_xlpm.x, MAX(_xlpm.x)), , 0, , 0)",
            "<f>_xlfn.PERCENTOF(C1, C1:C3)</f>",
        ] {
            assert!(xml.contains(markup), "{markup} in {xml}");
        }

        let loaded = load(&path).unwrap().book;
        let ls = loaded.first_sheet();
        for (cell, input) in formulas {
            assert_eq!(loaded.input(ls, at(cell)).as_deref(), Some(input), "{cell}");
        }
        let show = |cell: &str| loaded.display(ls, at(cell)).unwrap_or_default();
        for (cell, want) in [
            ("E1", "East"),
            ("F1", "40"),
            ("E3", "Total"),
            ("F3", "60"),
            ("H1", ""),
            ("I1", "PERCENTOF"),
            ("J1", "STDEV.S"),
            ("H3", "West"),
            ("J3", "#DIV/0!"),
            ("M1", "2024"),
            ("N3", ""),
            ("M3", "20"),
            ("N2", "30"),
        ] {
            assert_eq!(show(cell), want, "{cell}");
        }
    }

    #[test]
    fn financial_statistical_and_reference_functions_survive_xlsx() {
        use calamine::Reader;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("functions.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for (row, n) in (1..).zip(["-100", "30", "40", "50", "45"]) {
            book.set_input(s, at(&format!("A{row}")), n).unwrap();
        }
        let formulas = [
            "=PMT(0.05/12, 36, 10000)",
            "=IRR(A1:A5)",
            "=DDB(2400, 300, 10, 2)",
            "=STDEV.S(A2:A5)",
            "=VAR.P(A2:A5)",
            "=RANK.EQ(40, A2:A5)",
            "=PERCENTILE.INC(A2:A5, 0.4)",
            "=QUARTILE.INC(A2:A5, 1)",
            "=MODE.SNGL(A2:A5, 30)",
            "=MAXIFS(A2:A5, A2:A5, \"<50\")",
            "=CEILING.MATH(-2.5, 2, 1)",
            "=FLOOR.MATH(7.5)",
            "=XOR(A1 > 0, A2 > 0)",
            "=UNICHAR(9731) & UNICODE(\"A\")",
            "=NUMBERVALUE(\"1.234,5\", \",\", \".\")",
            "=ISOWEEKNUM(DATE(2026, 11, 7))",
            "=ISFORMULA(B1)",
            "=SUM(OFFSET(A1, 1, 0, 4))",
            "=INDIRECT(\"A\" & 3)",
            "=ADDRESS(ROW(), COLUMN())",
            "=CHOOSE(2, \"a\", \"b\")",
            "=LOOKUP(45, A2:A5)",
            "=NETWORKDAYS(DATE(2026, 11, 1), DATE(2026, 11, 30))",
            "=YEARFRAC(DATE(2026, 1, 1), DATE(2026, 7, 1), 1)",
            "=DOLLAR(1234.5) & FIXED(2.345, 1) & CHAR(65)",
            "=ERROR.TYPE(1/0) + TYPE(\"x\")",
        ];
        for (row, src) in (1..).zip(formulas) {
            book.set_input(s, at(&format!("B{row}")), src).unwrap();
        }
        save(&book, s, &path).unwrap();

        let mut raw: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        let written = raw.worksheet_formula("Sheet1").unwrap();
        let formula = |row: u32| written.get_value((row, 1)).cloned().unwrap_or_default();
        for (row, prefixed) in [
            (3, "_xlfn.STDEV.S("),
            (5, "_xlfn.RANK.EQ("),
            (9, "_xlfn.MAXIFS("),
            (10, "_xlfn.CEILING.MATH("),
            (12, "_xlfn.XOR("),
            (13, "_xlfn.UNICHAR("),
            (15, "_xlfn.ISOWEEKNUM("),
            (16, "_xlfn.ISFORMULA("),
        ] {
            assert!(formula(row).contains(prefixed), "{}", formula(row));
        }
        for row in [0, 1, 2, 17, 18, 21, 22] {
            assert!(!formula(row).contains("_xlfn"), "{}", formula(row));
        }

        let loaded = load(&path).unwrap().book;
        let ls = loaded.first_sheet();
        for (row, src) in (1..).zip(formulas) {
            let cell = at(&format!("B{row}"));
            assert_eq!(loaded.input(ls, cell).as_deref(), Some(src));
            assert_eq!(loaded.display(ls, cell), book.display(s, cell), "{src}");
        }
    }

    #[test]
    fn xlsx_keeps_every_sheet_and_cross_sheet_formulas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multi.xlsx");
        let mut book = Book::new();
        let summary = book.first_sheet();
        book.rename_sheet(summary, "Summary").unwrap();
        let data = book.add_sheet(Some("Raw data"), None).unwrap();
        book.set_input(data, at("A1"), "5").unwrap();
        book.set_input(data, at("A2"), "7").unwrap();
        book.set_input(summary, at("A1"), "=SUM('Raw data'!A1:A2)")
            .unwrap();
        book.set_col_width(data, 2, Some(150. / 7.));
        save(&book, summary, &path).unwrap();

        let loaded = load(&path).unwrap().book;
        let names: Vec<&str> = loaded
            .sheet_ids()
            .iter()
            .map(|s| loaded.sheet_name(*s))
            .collect();
        assert_eq!(names, ["Summary", "Raw data"]);
        let summary = loaded.first_sheet();
        assert_eq!(
            loaded.input(summary, at("A1")).as_deref(),
            Some("=SUM('Raw data'!A1:A2)")
        );
        assert_eq!(loaded.display(summary, at("A1")).as_deref(), Some("12"));
        let data = loaded.sheet_by_name("Raw data").unwrap();
        // Files store widths in 256ths of a character, rounded down.
        let widths: Vec<(u32, f32)> = loaded.col_widths(data).collect();
        assert_eq!(widths.len(), 1);
        assert_eq!(widths[0].0, 2);
        assert!((widths[0].1 - 150. / 7.).abs() < 1. / 256., "{widths:?}");
        assert_eq!(loaded.col_widths(summary).count(), 0);
    }

    #[test]
    fn xlsx_round_trips_defined_names() {
        use calamine::Reader;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("names.xlsx");
        let mut book = Book::new();
        let summary = book.first_sheet();
        let data = book.add_sheet(Some("Q1 Data"), None).unwrap();
        for (cell, input) in [("A1", "5"), ("A2", "7"), ("B1", "0.5")] {
            book.set_input(data, at(cell), input).unwrap();
        }
        book.define_name("Sales", None, "'Q1 Data'!$A$1:$A$2")
            .unwrap();
        book.define_name("Rate", Some(data), "'Q1 Data'!$B$1")
            .unwrap();
        book.define_name("Rate", None, "2").unwrap();
        book.add_auto_filter(data, zcel_core::CellRange::new(at("A1"), at("A2")));
        book.set_input(summary, at("A1"), "=sum(Sales)*Rate")
            .unwrap();
        book.set_input(data, at("C1"), "=SUM(Sales)*Rate").unwrap();
        assert_eq!(book.display(summary, at("A1")).as_deref(), Some("24"));
        assert_eq!(book.display(data, at("C1")).as_deref(), Some("6"));
        save(&book, summary, &path).unwrap();

        // Other spreadsheets see the names, with the sheet each belongs to.
        let raw: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        let mut defined: Vec<(String, String)> = raw.defined_names().to_vec();
        defined.sort();
        assert!(
            defined.contains(&("Sales".into(), "'Q1 Data'!$A$1:$A$2".into())),
            "{defined:?}"
        );

        let loaded = load(&path).unwrap().book;
        let summary = loaded.first_sheet();
        let data = loaded.sheet_by_name("Q1 Data").unwrap();
        // Names keep their case in formulas; functions are upper-cased.
        assert_eq!(
            loaded.input(summary, at("A1")).as_deref(),
            Some("=SUM(Sales)*Rate")
        );
        assert_eq!(loaded.display(summary, at("A1")).as_deref(), Some("24"));
        assert_eq!(loaded.display(data, at("C1")).as_deref(), Some("6"));
        assert_eq!(
            loaded.name_formula("Sales", None),
            Some("'Q1 Data'!$A$1:$A$2")
        );
        assert_eq!(
            loaded.name_formula("Rate", Some(data)),
            Some("'Q1 Data'!$B$1")
        );
        assert_eq!(loaded.name_formula("Rate", None), Some("2"));
        // The filter's built-in name is the writer's, not one of ours.
        assert_eq!(loaded.names().len(), 3);
        assert!(loaded.auto_filter(data).is_some());
    }

    #[test]
    fn xlsx_round_trips_filters_and_hidden_rows() {
        use zcel_core::{CellRange, ColumnFilter};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("filtered.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("B2", "Region"),
            ("C2", "Sales"),
            ("B3", "East"),
            ("C3", "10"),
            ("B4", "West"),
            ("C4", "20"),
            ("B5", "North"),
            ("C5", "30"),
            ("C6", "40"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.add_auto_filter(s, CellRange::new(at("B2"), at("C6")));
        let only = |values: &[&str], blanks| ColumnFilter {
            dates: Vec::new(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            blanks,
            criteria: None,
            bounds: None,
        };
        book.set_column_filter(s, 1, Some(only(&["East", "North"], true)));
        book.set_column_filter(s, 2, Some(only(&["10", "40"], false)));
        book.set_row_hidden(s, 9, true); // outside the filter
        let hidden: Vec<u32> = book.hidden_rows(s).collect();
        assert_eq!(hidden, [3, 4, 9]);
        // A hidden column keeps its width for when it is shown again.
        book.set_col_width(s, 3, Some(20.));
        book.set_col_hidden(s, 3, true);
        book.set_col_hidden(s, 5, true);
        save(&book, s, &path).unwrap();

        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        assert_eq!(loaded.hidden_rows(s).collect::<Vec<_>>(), hidden);
        assert_eq!(loaded.hidden_cols(s).collect::<Vec<_>>(), [3, 5]);
        assert_eq!(loaded.col_width(s, 3), Some(20.));
        assert_eq!(loaded.col_width(s, 5), None);
        assert_eq!(loaded.auto_filter(s), book.auto_filter(s));
        // A column that shows nothing has no list to save.
        let mut book = loaded;
        book.set_column_filter(s, 2, Some(only(&[], false)));
        save(&book, s, &path).unwrap();
        let loaded = load(&path).unwrap().book;
        let filter = loaded.auto_filter(s).unwrap();
        assert_eq!(filter.columns.keys().copied().collect::<Vec<_>>(), [1]);
        assert_eq!(loaded.hidden_rows(s).count(), 5);
    }

    #[test]
    fn xlsx_round_trips_gridlines_and_show_formulas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("views.xlsx");
        let mut book = Book::new();
        let plain = book.first_sheet();
        let no_lines = book.add_sheet(None, None).unwrap();
        let formulas = book.add_sheet(None, None).unwrap();
        book.set_input(formulas, at("A1"), "=1+1").unwrap();
        book.set_show_gridlines(no_lines, false);
        book.set_show_formulas(formulas, true);
        save(&book, plain, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let part = |zip: &mut zip::ZipArchive<std::fs::File>, name: &str| {
            let mut xml = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut xml).unwrap();
            xml
        };
        let plain_xml = part(&mut zip, "xl/worksheets/sheet1.xml");
        assert!(!plain_xml.contains("showGridLines") && !plain_xml.contains("showFormulas"));
        assert!(part(&mut zip, "xl/worksheets/sheet2.xml").contains(r#"showGridLines="0""#));
        let formulas_xml = part(&mut zip, "xl/worksheets/sheet3.xml");
        assert!(
            formulas_xml.contains(r#"<sheetView showFormulas="1" "#),
            "{formulas_xml}"
        );

        let loaded = load(&path).unwrap().book;
        let ids = loaded.sheet_ids();
        let views: Vec<_> = ids
            .iter()
            .map(|&s| (loaded.show_gridlines(s), loaded.show_formulas(s)))
            .collect();
        assert_eq!(views, [(true, false), (false, false), (true, true)]);
        assert_eq!(loaded.input(ids[2], at("A1")).as_deref(), Some("=1+1"));
    }

    #[test]
    fn xlsx_round_trips_zeros_headings_and_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("views.xlsx");
        let mut book = Book::new();
        let plain = book.first_sheet();
        let other = book.add_sheet(None, None).unwrap();
        book.set_show_zeros(other, false);
        book.set_show_headings(other, false);
        book.set_sheet_zoom(other, Some(70));
        save(&book, plain, &path).unwrap();
        let settings = |book: &Book| -> Vec<(bool, bool, Option<u16>)> {
            book.sheet_ids()
                .into_iter()
                .map(|s| {
                    (
                        book.show_zeros(s),
                        book.show_headings(s),
                        book.sheet_zoom(s),
                    )
                })
                .collect()
        };
        let mut loaded = load(&path).unwrap().book;
        assert_eq!(
            settings(&loaded),
            [(true, true, None), (false, false, Some(70))]
        );
        // Changed and saved over the file it came from, the file says so.
        let ids = loaded.sheet_ids();
        loaded.set_show_zeros(ids[0], false);
        loaded.set_show_zeros(ids[1], true);
        loaded.set_show_headings(ids[1], true);
        loaded.set_sheet_zoom(ids[1], Some(100));
        save(&loaded, ids[0], &path).unwrap();
        assert_eq!(
            settings(&load(&path).unwrap().book),
            [(false, true, None), (true, true, Some(100))]
        );
    }

    #[test]
    fn xlsx_round_trips_frozen_panes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frozen.xlsx");
        let mut book = Book::new();
        let both = book.first_sheet();
        let top = book.add_sheet(None, None).unwrap();
        let left = book.add_sheet(None, None).unwrap();
        book.add_sheet(None, None).unwrap(); // nothing frozen
        book.set_input(both, at("A1"), "x").unwrap();
        book.set_frozen(both, zcel_core::Frozen::new(2, 3));
        book.set_frozen(top, zcel_core::Frozen::new(1, 0));
        book.set_frozen(left, zcel_core::Frozen::new(0, 1));
        save(&book, both, &path).unwrap();

        // Written the way Excel writes a frozen split.
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut xml,
        )
        .unwrap();
        assert!(
            xml.contains(r#"<pane xSplit="3" ySplit="2" topLeftCell="D3" activePane="bottomRight" state="frozen"/>"#),
            "{xml}"
        );

        let loaded = load(&path).unwrap().book;
        let frozen: Vec<_> = loaded
            .sheet_ids()
            .iter()
            .map(|s| loaded.frozen(*s))
            .collect();
        assert_eq!(
            frozen,
            [(2, 3), (1, 0), (0, 1), (0, 0)].map(|(r, c)| zcel_core::Frozen::new(r, c))
        );
    }

    #[test]
    fn csv_saves_one_sheet_and_loads_named_after_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.CSV");
        let (book, sheet) = sample();
        save(&book, sheet, &path).unwrap();
        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        assert_eq!(loaded.sheet_name(s), "data");
        assert_eq!(loaded.get(s, at("C2")), Some(&CellValue::Number(6.0)));
        assert!(
            !loaded.is_formula(s, at("C2")),
            "CSV keeps values, not formulas"
        );
    }

    #[test]
    fn xlsx_round_trips_hyperlinks_on_any_cell() {
        use zcel_core::{CellRange, Hyperlink, LinkTarget};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("links.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        let other = book.add_sheet(Some("Q1 Data"), None).unwrap();
        book.set_input(s, at("A1"), "Site").unwrap();
        book.set_input(s, at("A2"), "42").unwrap();
        book.set_input(s, at("A3"), "=A2*2").unwrap();
        book.set_input(s, at("A5"), "=HYPERLINK(\"https://example.org\", \"Docs\")")
            .unwrap();
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        book.set_hyperlink(
            s,
            range("A1", "A1"),
            Hyperlink::to("https://example.com/?a=1&b=2"),
        );
        book.set_hyperlink(s, range("A2", "A2"), Hyperlink::to("nobody@example.com"));
        let mut tipped = Hyperlink::to("'Q1 Data'!B2:C3");
        tipped.tooltip = Some("Go & see".to_owned());
        book.set_hyperlink(s, range("A3", "B4"), tipped.clone());
        book.set_hyperlink(other, range("A1", "A1"), Hyperlink::to("#Sheet1!A1"));
        save(&book, s, &path).unwrap();

        let loaded = load(&path).unwrap();
        assert!(loaded.report.is_empty(), "{:?}", loaded.report);
        let book = loaded.book;
        let s = book.first_sheet();
        let link = |cell: &str| book.hyperlink_at(s, at(cell)).cloned();
        assert_eq!(
            link("A1").map(|l| l.target),
            Some(LinkTarget::Url("https://example.com/?a=1&b=2".into()))
        );
        assert_eq!(
            link("A2").map(|l| l.target),
            Some(LinkTarget::Url("mailto:nobody@example.com".into()))
        );
        assert_eq!(book.get(s, at("A2")), Some(&CellValue::Number(42.)));
        assert_eq!(link("B4"), Some(tipped), "a range keeps all its cells");
        assert_eq!(book.input(s, at("A3")).as_deref(), Some("=A2*2"));
        assert_eq!(
            link("A5"),
            None,
            "HYPERLINK is a formula, not a stored link"
        );
        assert_eq!(
            book.link_target(s, at("A5")),
            Some(LinkTarget::Url("https://example.org".into()))
        );
        let other = book.sheet_by_name("Q1 Data").unwrap();
        assert_eq!(
            book.hyperlink_at(other, at("A1")).map(|l| l.target.clone()),
            Some(LinkTarget::Location("Sheet1!A1".into()))
        );
    }

    #[test]
    fn xlsx_round_trips_a_selection_of_several_areas() {
        use zcel_core::{CellRange, SheetView};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("areas.xlsx");
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        // What Excel wrote for B2:B3, D2:E3 and G1 selected with D3 active:
        // `<selection activeCell="D3" activeCellId="1" sqref="B2:B3 D2:E3 G1"/>`.
        let areas = vec![range("B2", "B3"), range("D2", "E3"), range("G1", "G1")];
        let view = SheetView {
            active: at("D3"),
            selection: areas[1],
            top_left: at("A1"),
        };
        book.set_sheet_view(sheet, Some(view));
        book.set_selection_areas(sheet, areas.clone());
        save(&book, sheet, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut xml,
        )
        .unwrap();
        assert!(
            xml.contains(r#"<selection activeCell="D3" sqref="B2:B3 D2:E3 G1" activeCellId="1"/>"#)
                || xml.contains(
                    r#"<selection activeCell="D3" activeCellId="1" sqref="B2:B3 D2:E3 G1"/>"#
                ),
            "{xml}"
        );
        let loaded = load(&path).unwrap().book;
        let sheet = loaded.first_sheet();
        assert_eq!(loaded.sheet_view(sheet), Some(view));
        assert_eq!(loaded.selection_areas(sheet), areas);
        // Saved again from the loaded book, through the package it kept.
        let again = dir.path().join("again.xlsx");
        save(&loaded, sheet, &again).unwrap();
        let loaded = load(&again).unwrap().book;
        assert_eq!(loaded.sheet_view(sheet), Some(view));
        assert_eq!(loaded.selection_areas(sheet), areas);
        // One area again: the others are gone from the file.
        let mut book = loaded;
        book.set_selection_areas(sheet, Vec::new());
        save(&book, sheet, &again).unwrap();
        let loaded = load(&again).unwrap().book;
        assert_eq!(loaded.sheet_view(sheet), Some(view));
        assert!(loaded.selection_areas(sheet).is_empty());
    }

    #[test]
    fn xlsx_round_trips_tab_colours_selections_and_the_active_sheet() {
        use zcel_core::{CellRange, Color, Frozen, SheetView};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("views.xlsx");
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Data"), None).unwrap();
        let third = book.add_sheet(None, None).unwrap();
        book.set_input(second, at("A1"), "x").unwrap();
        book.set_tab_color(second, Some(Color::rgb(0xFF9900)));
        // A selection made upwards: the active cell is not its first cell.
        let upwards = SheetView {
            active: at("C7"),
            selection: CellRange::new(at("B3"), at("C7")),
            top_left: at("A3"),
        };
        book.set_sheet_view(second, Some(upwards));
        // Scrolled inside frozen panes.
        book.set_frozen(third, Frozen::new(2, 1));
        let frozen_view = SheetView {
            active: at("D10"),
            selection: CellRange::single(at("D10")),
            top_left: at("B8"),
        };
        book.set_sheet_view(third, Some(frozen_view));
        book.set_active_sheet(Some(second));
        save(&book, first, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/worksheets/sheet2.xml").unwrap(),
            &mut xml,
        )
        .unwrap();
        assert!(xml.contains(r#"<tabColor rgb="FFFF9900"/>"#), "{xml}");
        assert!(
            xml.contains(r#"<selection activeCell="C7" sqref="B3:C7"/>"#),
            "{xml}"
        );
        assert!(xml.contains(r#"topLeftCell="A3""#), "{xml}");

        let loaded = load(&path).unwrap().book;
        let second = loaded.sheet_by_name("Data").unwrap();
        let third = loaded.sheet_ids()[2];
        assert_eq!(loaded.active_sheet(), Some(second));
        assert_eq!(loaded.tab_color(second), Some(Color::rgb(0xFF9900)));
        assert_eq!(loaded.tab_color(loaded.first_sheet()), None);
        assert_eq!(loaded.sheet_view(second), Some(upwards));
        assert_eq!(loaded.sheet_view(third), Some(frozen_view));
        // A sheet with no view of its own starts at A1.
        assert_eq!(
            loaded.sheet_view(loaded.first_sheet()),
            Some(SheetView::default())
        );
    }

    #[test]
    fn xlsx_round_trips_hidden_names_comments_and_external_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("names-extra.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "5").unwrap();
        book.define_name("Rate", None, "Sheet1!$A$1").unwrap();
        book.set_name_details("Rate", None, true, Some("per year & more"));
        book.define_name("Local", Some(s), "Sheet1!$A$1").unwrap();
        book.set_name_details("Local", Some(s), false, Some("on one sheet"));
        book.define_opaque_name("Elsewhere", None, "[1]Sheet1!$A$1")
            .unwrap();
        save(&book, s, &path).unwrap();

        let loaded = load(&path).unwrap();
        assert!(loaded.report.is_empty(), "{:?}", loaded.report);
        let book = loaded.book;
        let find = |name: &str| book.names().iter().find(|n| n.name() == name).unwrap();
        assert!(find("Rate").hidden());
        assert_eq!(find("Rate").comment(), Some("per year & more"));
        assert!(!find("Local").hidden());
        assert_eq!(find("Local").comment(), Some("on one sheet"));
        assert_eq!(find("Local").scope(), Some(book.first_sheet()));
        // External references are read, not kept as opaque text, and the
        // book number stays when the file names no book for it.
        assert!(!find("Elsewhere").is_opaque());
        assert_eq!(find("Elsewhere").formula(), "[1]Sheet1!$A$1");
    }

    #[test]
    fn xlsx_round_trips_notes() {
        use zcel_core::Note;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("B2"), "42").unwrap();
        book.set_note(s, at("B2"), Some(Note::new("The answer.", Some("zcel"))));
        book.set_note(
            s,
            at("C4"),
            Some(Note::new("A longer note\nover two lines & more.", None)),
        );
        save(&book, s, &path).unwrap();

        let loaded = load(&path).unwrap();
        assert!(loaded.report.is_empty(), "{:?}", loaded.report);
        let book = loaded.book;
        let s = book.first_sheet();
        let b2 = book.note_at(s, at("B2")).unwrap();
        assert_eq!(
            (b2.author.as_deref(), b2.text.as_str()),
            (Some("zcel"), "The answer.")
        );
        let c4 = book.note_at(s, at("C4")).unwrap();
        assert_eq!(c4.author, None);
        assert_eq!(c4.text, "A longer note\nover two lines & more.");
        assert!(!c4.threaded && c4.replies.is_empty());
        assert_eq!(book.notes(s).map(|n| n.len()), Some(2));
    }

    #[test]
    fn xlsx_round_trips_every_kind_of_filter_and_the_sort_state() {
        use zcel_core::{
            CellRange, Color, ColumnFilter, Condition, Criteria, DynamicKind, FilterOp, IconStyle,
            SortCondition, SortState,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("criteria.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        for col in 0..6u32 {
            book.set_input(s, CellRef::new(0, col), &format!("H{col}"))
                .unwrap();
            for row in 1..4u32 {
                book.set_input(s, CellRef::new(row, col), &(row * 10).to_string())
                    .unwrap();
            }
        }
        let range = CellRange::new(at("A1"), at("F4"));
        book.add_auto_filter(s, range);
        let custom = Criteria::Custom {
            first: Condition {
                op: FilterOp::GreaterThan,
                value: "10".into(),
            },
            second: Some(Condition {
                op: FilterOp::NotEqual,
                value: "a*&b".into(),
            }),
            and: false,
        };
        let kinds = [
            custom,
            Criteria::Top {
                top: false,
                percent: true,
                count: 25,
            },
            Criteria::Dynamic(DynamicKind::LastQuarter),
            Criteria::Color {
                color: Some(Color::rgb(0x00FF00)),
                font: false,
            },
            Criteria::Color {
                color: Some(Color::rgb(0xC00000)),
                font: true,
            },
            Criteria::Icon {
                style: IconStyle::Arrows3,
                index: None,
            },
        ];
        for (col, criteria) in kinds.iter().enumerate() {
            book.set_column_filter(s, col as u32, Some(ColumnFilter::by(criteria.clone())));
        }
        let mut filter = book.auto_filter(s).unwrap().clone();
        filter.sort_state = Some(SortState {
            keys: vec![SortCondition::by_value(
                CellRange::new(at("B2"), at("B4")),
                true,
            )],
            ..SortState::new(CellRange::new(at("A2"), at("F4")))
        });
        book.set_auto_filter(s, Some(filter.clone()));
        save(&book, s, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut xml,
        )
        .unwrap();
        for part in [
            r#"<sheetPr filterMode="1"/>"#,
            r#"<customFilters><customFilter operator="greaterThan" val="10"/><customFilter operator="notEqual" val="a*&amp;b"/></customFilters>"#,
            // With what the conditions came to, as Excel writes them: the
            // cut-off, and the quarter's first day and the next's.
            r#"<top10 top="0" percent="1" val="25" filterVal="10"/>"#,
            r#"<dynamicFilter type="lastQuarter" val=""#,
            r#"<colorFilter dxfId="0"/>"#,
            r#"<colorFilter dxfId="1" cellColor="0"/>"#,
            r#"<iconFilter iconSet="3Arrows"/>"#,
            r#"<sortState ref="A2:F4"><sortCondition descending="1" ref="B2:B4"/></sortState></autoFilter>"#,
        ] {
            assert!(xml.contains(part), "{part}\nin\n{xml}");
        }

        let loaded = load(&path).unwrap();
        assert!(loaded.report.is_empty(), "{:?}", loaded.report);
        let book = loaded.book;
        let s = book.first_sheet();
        let mut read = book.auto_filter(s).unwrap().clone();
        assert_eq!(
            read.columns[&1].bounds,
            Some(zcel_core::FilterBounds {
                val: 10.,
                max: None
            })
        );
        assert!(read.columns[&2].bounds.unwrap().max.is_some());
        for column in read.columns.values_mut().chain(filter.columns.values_mut()) {
            column.bounds = None;
        }
        assert_eq!(read, filter);
    }

    #[test]
    fn xlsx_round_trips_theme_colours_and_line_styles() {
        use zcel_core::{CellRange, Color, StylePatch};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("themed.xlsx");
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "x").unwrap();
        // Accent 1 of the Office theme, lightened 60%, as a file would name it.
        let themed = Color::themed(4, 0.5999, 0xB4C7E7);
        book.set_style(
            s,
            CellRange::new(at("A1"), at("A1")),
            StylePatch {
                fill: Some(Some(themed)),
                font_color: Some(Some(Color::rgb(0xB4C7E7))),
                ..StylePatch::default()
            },
        );
        let column = CellStyle {
            fill: Some(Color::rgb(0xFFFF00)),
            ..CellStyle::default()
        };
        let row = CellStyle {
            bold: true,
            ..CellStyle::default()
        };
        book.set_col_style(s, 2, Some(column));
        book.set_row_style(s, 4, Some(row));
        save(&book, s, &path).unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut styles = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("xl/styles.xml").unwrap(), &mut styles)
            .unwrap();
        // The fill is named by theme; the font, in the same colour by
        // value, is not.
        assert!(
            styles.contains(r#"<fgColor theme="4" tint="0.5999"/>"#),
            "{styles}"
        );
        assert!(styles.contains(r#"<color rgb="FFB4C7E7"/>"#), "{styles}");
        let mut sheet = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut sheet,
        )
        .unwrap();
        assert!(
            sheet.contains(r#"<col min="3" max="3" "#) && sheet.contains(r#"style=""#),
            "{sheet}"
        );
        assert!(
            sheet.contains(r#"<row r="5" "#) && sheet.contains(r#"customFormat="1""#),
            "{sheet}"
        );

        let loaded = load(&path).unwrap().book;
        let s = loaded.first_sheet();
        let fill = loaded.style_at(s, at("A1")).fill.unwrap();
        // Read in the theme it was written with, which zcel draws it in.
        assert_eq!(fill.to_rgb(), 0xB4C7E7);
        let (index, tint) = fill.theme().unwrap();
        assert!(index == 4 && (tint - 0.5999).abs() < 1e-6);
        assert_eq!(loaded.col_style(s, 2), Some(column));
        assert_eq!(loaded.row_style(s, 4), Some(row));
        assert_eq!(
            loaded.style_at(s, at("C9")),
            column,
            "an empty cell in the column"
        );
        assert_eq!(loaded.style_at(s, at("A5")), row);
    }

    #[test]
    fn delimited_text_detects_its_delimiter_and_encoding() {
        assert_eq!(detect_delimiter("a,b\n1,2\n"), ',');
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n"), ';');
        assert_eq!(detect_delimiter("a\tb\n1\t2\n"), '\t');
        assert_eq!(
            detect_delimiter("\"a,b;c\";d\n"),
            ';',
            "quotes hide delimiters"
        );
        assert_eq!(detect_delimiter("just text\n"), ',');
        let book = read_csv("x;y\n007;0.5\n").unwrap();
        let s = book.first_sheet();
        assert_eq!(book.get(s, at("A2")), Some(&CellValue::Text("007".into())));
        assert_eq!(
            book.input(s, at("A2")).as_deref(),
            Some("'007"),
            "leading zeros stay"
        );
        assert_eq!(book.get(s, at("B2")), Some(&CellValue::Number(0.5)));

        assert_eq!(decode_text(b"\xEF\xBB\xBFa,b"), "a,b");
        assert_eq!(decode_text(b"\xFF\xFEa\0,\0\xE9\0"), "a,\u{e9}");
        assert_eq!(decode_text(b"\xFE\xFF\0a\0,\0\xE9"), "a,\u{e9}");
        assert_eq!(
            decode_text(b"caf\xE9,\x80"),
            "caf\u{e9},\u{20AC}",
            "Windows-1252"
        );
        assert_eq!(decode_text("caf\u{e9}".as_bytes()), "caf\u{e9}");
    }

    #[test]
    fn delimited_text_saves_and_loads_by_extension_without_carrying_formulas() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "'=cmd|' /C calc'!A0").unwrap();
        book.set_input(s, at("B1"), "'+1").unwrap();
        book.set_input(s, at("C1"), "-5").unwrap();
        book.set_input(s, at("D1"), "'@tag").unwrap();
        book.set_input(s, at("A2"), "a\tb").unwrap();
        let tsv = dir.path().join("out.tsv");
        save(&book, s, &tsv).unwrap();
        let text = std::fs::read_to_string(&tsv).unwrap();
        assert_eq!(
            text, "'=cmd|' /C calc'!A0\t'+1\t-5\t'@tag\r\n\"a\tb\"\t\t\t\r\n",
            "text that could be a formula is quoted; the number is not"
        );
        let loaded = load(&tsv).unwrap().book;
        let t = loaded.first_sheet();
        assert_eq!(loaded.get(t, at("C1")), Some(&CellValue::Number(-5.)));
        assert_eq!(
            loaded.get(t, at("A2")),
            Some(&CellValue::Text("a\tb".into()))
        );
        assert!(!loaded.is_formula(t, at("A1")));
        assert!(matches!(
            Format::from_path(Path::new("x.txt")),
            Ok(Format::Csv)
        ));
    }

    #[test]
    fn unknown_extensions_are_rejected() {
        assert!(matches!(
            load(Path::new("notes.doc")),
            Err(Error::UnsupportedFormat(ext)) if ext == "doc"
        ));
    }

    /// A package of one worksheet, `sheet`, with the parts every package
    /// has and `extra` ones.
    fn package_of(sheet: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let parts: [(&str, &[u8]); 5] = [
            (
                "[Content_Types].xml",
                br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                br#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                br#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
        ];
        for (name, bytes) in parts.iter().chain(extra) {
            out.start_file(*name, options).unwrap();
            out.write_all(bytes).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn xlsx_cells_load_straight_from_the_sheet_xml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("handmade.xlsx");
        let sheet = r#"<worksheet><sheetData>
            <row r="1"><c t="inlineStr"><is><t>Qty</t></is></c><c t="s"><v>0</v></c></row>
            <row r="2"><c><v>2</v></c><c><v>5</v></c><c r="C2"><f t="shared" ref="C2:C4" si="0">A2*B2</f><v>10</v></c></row>
            <row r="3"><c><v>3</v></c><c><v>5</v></c><c r="C3"><f t="shared" si="0"/><v>15</v></c></row>
            <row r="4"><c><v>4</v></c><c><v>5</v></c><c r="C4"><f t="shared" si="0"/><v>20</v></c></row>
            <row r="6"><c r="A6" s="1"><v>45000.5</v></c><c r="B6" t="b"><v>1</v></c><c r="C6" t="e"><v>#DIV/0!</v></c></row>
            </sheetData></worksheet>"#;
        let strings = br#"<sst><si><r><t xml:space="preserve">Unit </t></r><r><rPr><b/></rPr><t>price</t></r></si></sst>"#;
        let styles =
            br#"<styleSheet><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#;
        let bytes = package_of(
            sheet,
            &[("xl/sharedStrings.xml", strings), ("xl/styles.xml", styles)],
        );
        std::fs::write(&path, bytes).unwrap();
        let loaded = load(&path).unwrap();
        let (book, s) = (&loaded.book, loaded.book.first_sheet());
        assert_eq!(book.sheet_name(s), "Data");
        assert_eq!(book.input(s, at("A1")).as_deref(), Some("Qty"));
        assert_eq!(book.input(s, at("B1")).as_deref(), Some("Unit price"));
        for (cell, formula, value) in [
            ("C2", "=A2*B2", 10.),
            ("C3", "=A3*B3", 15.),
            ("C4", "=A4*B4", 20.),
        ] {
            assert_eq!(book.input(s, at(cell)).as_deref(), Some(formula), "{cell}");
            assert_eq!(book.get(s, at(cell)), Some(&CellValue::Number(value)));
        }
        // A date is its serial, shown through its cell's format.
        assert_eq!(book.input(s, at("A6")).as_deref(), Some("45000.5"));
        assert_eq!(book.get(s, at("A6")), Some(&CellValue::Number(45000.5)));
        assert_eq!(
            book.format_at(s, at("A6")).map(|f| f.code()),
            Some("m/d/yyyy")
        );
        assert_eq!(book.display(s, at("A6")).as_deref(), Some("3/15/2023"));
        assert_eq!(book.get(s, at("B6")), Some(&CellValue::Bool(true)));
        assert_eq!(
            book.get(s, at("C6")),
            Some(&CellValue::Error(CellError::Div0))
        );
        assert_eq!(book.len(s), 14);
        // The rich string keeps its runs, and nothing needs a warning.
        let rich = book.rich_text(s, at("B1")).unwrap();
        assert_eq!(rich.runs.len(), 2);
        assert!(rich.runs[1].font.as_ref().unwrap().bold);
        assert!(
            loaded.report.warnings().is_empty(),
            "{:?}",
            loaded.report.warnings()
        );
    }

    #[test]
    fn a_sparse_sheet_loads_without_the_grid_between_its_cells() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sparse.xlsx");
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.write_number(0, 0, 1.).unwrap();
        sheet
            .write_number(MAX_ROWS - 1, (MAX_COLS - 1) as u16, 2.)
            .unwrap();
        workbook.save(&path).unwrap();
        let book = load(&path).unwrap().book;
        let s = book.first_sheet();
        assert_eq!(book.len(s), 2);
        let far = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
        assert_eq!(book.get(s, far), Some(&CellValue::Number(2.)));
    }

    /// A few bytes can ask for a table over every cell of a sheet, and for
    /// one whose formulas would be outside it.
    #[test]
    fn data_tables_excel_could_not_have_written_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tables.xlsx");
        let table = |at: &str, range: &str| {
            format!(r#"<c r="{at}"><f t="dataTable" ref="{range}" r1="A9"/><v>2</v></c>"#)
        };
        let load = |cells: &[String]| {
            let row = format!(r#"<row r="2">{}</row>"#, cells.concat());
            let sheet = format!("<worksheet><sheetData>{row}</sheetData></worksheet>");
            std::fs::write(&path, package_of(&sheet, &[])).unwrap();
            let loaded = load(&path).unwrap();
            let first = loaded.book.first_sheet();
            let value = loaded.book.get(first, "B2".parse().unwrap()).cloned();
            let tables = loaded.book.data_tables(first).len();
            (tables, value, loaded.report.summary().is_some())
        };
        let value = Some(CellValue::Number(2.));
        let huge = load(&[table("B2", "B2:XFD1048576")]);
        assert_eq!(huge, (0, value.clone(), true));
        for range in ["A2:B3", "B1:B2"] {
            assert_eq!(load(&[table("B2", range)]), (0, value.clone(), true));
        }
        // Results left to be worked out, but not again and again.
        assert_eq!(load(&[table("B2", "B2:B9")]).0, 1);
        let many = vec![table("B2", "B2:B9000"); 5];
        assert_eq!(load(&many).0, 1);
    }

    /// Thousands of sheets of one name are each given another, also where
    /// the names it would try are taken.
    #[test]
    fn many_sheets_of_one_name_are_renamed_at_once() {
        let mut names: Vec<String> = (0..1000).map(|i| format!("SHEET{}", 1001 + i)).collect();
        names.extend(vec!["Sheet1".to_owned(); 1000]);
        let started = std::time::Instant::now();
        let (book, sheets) = add_sheets(&names, &mut LoadReport::new()).unwrap();
        assert_eq!(book.sheet_name(sheets[1001]), "Sheet2001");
        assert!(started.elapsed().as_secs() < 180);
    }

    /// A few bytes can ask for every cell of a sheet, or of many.
    #[test]
    fn array_formulas_out_of_all_proportion_are_kept_as_filed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arrays.xlsx");
        let array = |at: &str, range: &str| {
            format!(r#"<c r="{at}"><f t="array" ref="{range}">1+1</f><v>2</v></c>"#)
        };
        let sheet = format!(
            r#"<worksheet><sheetData><row r="1">{}{}{}</row></sheetData></worksheet>"#,
            array("A1", "A1:A3"),
            array("C1", "C1:XFD1048576"),
            array("B1", "B1:B3"),
        );
        std::fs::write(&path, package_of(&sheet, &[])).unwrap();
        let loaded = load(&path).unwrap();
        let first = loaded.book.first_sheet();
        let get = |at: &str| loaded.book.get(first, at.parse().unwrap()).cloned();
        assert_eq!(get("A3"), Some(CellValue::Number(2.)));
        assert_eq!(get("B3"), Some(CellValue::Number(2.)));
        assert_eq!(get("C1"), Some(CellValue::Number(2.)));
        assert_eq!(get("D9"), None);
        assert!(loaded.report.summary().is_some());
    }

    #[test]
    fn a_zip_bomb_is_refused_with_what_it_exceeds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.xlsx");
        // Far more whitespace than any sheet has, which deflates about a
        // thousand times over.
        let padding = " ".repeat((archive::RATIO_FLOOR + (1 << 20)) as usize);
        let sheet = format!("<worksheet>{padding}<sheetData/></worksheet>");
        std::fs::write(&path, package_of(&sheet, &[])).unwrap();
        let err = load(&path).unwrap_err();
        assert!(
            matches!(&err, Error::PackageTooLarge(PackageLimit::Ratio(part)) if part == "xl/worksheets/sheet1.xml"),
            "{err:?}"
        );
        assert!(err.to_string().contains("zip bomb"), "{err}");
    }
}
