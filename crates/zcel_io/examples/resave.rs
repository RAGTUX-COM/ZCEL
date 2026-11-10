//! Loads a workbook, optionally edits it, and saves it as zcel would, so
//! the result can be checked in Excel (see `tools/oracle`):
//!
//!     cargo run -p zcel_io --example resave -- in.xlsx out.xlsx [edit...]
//!
//! Edits, applied in order: `rename=Old:New`, `add=Name`, `delete=Name`,
//! `set=Sheet!A1:text`, `note=Sheet!A1:text`, `picture=Sheet!A1:file.png`
//! (a picture with its corner at the cell), `nodrawings=Sheet` (every
//! drawing taken off the sheet), `insertrows=Sheet:3` (a blank row before
//! row 3).

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, edits @ ..] = args.as_slice() else {
        eprintln!(
            "usage: resave in.xlsx out.xlsx [rename=Old:New] [add=Name] [delete=Name] [set=Sheet!A1:text]"
        );
        return ExitCode::from(2);
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let mut book = match zcel_io::load(input) {
        Ok(loaded) => loaded.book,
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    for edit in edits {
        let Some((kind, rest)) = edit.split_once('=') else {
            eprintln!("bad edit {edit}");
            return ExitCode::from(2);
        };
        let result = match kind {
            "rename" => rest.split_once(':').map_or(Ok(()), |(old, new)| {
                let sheet = book.sheet_by_name(old).ok_or("no such sheet")?;
                book.rename_sheet(sheet, new).map_err(|e| e.to_string())
            }),
            "add" => book
                .add_sheet(Some(rest), None)
                .map(drop)
                .map_err(|e| e.to_string()),
            "delete" => book
                .sheet_by_name(rest)
                .ok_or_else(|| "no such sheet".to_owned())
                .and_then(|sheet| book.remove_sheet(sheet).map_err(|e| e.to_string())),
            "set" => rest.split_once(':').map_or(Ok(()), |(at, text)| {
                let (sheet, cell) = at.split_once('!').ok_or("Sheet!A1 expected")?;
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let cell = cell.parse().map_err(|_| "bad cell")?;
                book.set_input(sheet, cell, text).map_err(|e| e.to_string())
            }),
            "note" => rest.split_once(':').map_or(Ok(()), |(at, text)| {
                let (sheet, cell) = at.split_once('!').ok_or("Sheet!A1 expected")?;
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let cell = cell.parse().map_err(|_| "bad cell")?;
                book.set_note(sheet, cell, Some(zcel_core::Note::new(text, Some("zcel"))));
                Ok(())
            }),
            "picture" => rest.split_once(':').map_or(Ok(()), |(at, file)| {
                use zcel_core::{Anchor, DrawingKind, Marker, Picture};
                let (sheet, cell) = at.split_once('!').ok_or("Sheet!A1 expected")?;
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let cell: zcel_core::CellRef = cell.parse().map_err(|_| "bad cell")?;
                let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
                let picture =
                    Picture::from_bytes(bytes, file.rsplit('.').next()).ok_or("not an image")?;
                let (w, h) = picture.pixel_size().unwrap_or((96, 96));
                let px = zcel_core::EMU_PER_PIXEL;
                let anchor = Anchor::OneCell {
                    from: Marker::new(cell.col, 0, cell.row, 0),
                    size: (i64::from(w) * px, i64::from(h) * px),
                };
                book.add_drawing(sheet, anchor, DrawingKind::Picture(picture.into()), None);
                Ok(())
            }),
            "insertrows" => rest.split_once(':').map_or(Ok(()), |(sheet, row)| {
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let row: u32 = row.parse().map_err(|_| "bad row")?;
                let edit = zcel_core::LineEdit::insert(zcel_core::Axis::Rows, row.max(1) - 1, 1);
                book.edit_lines(sheet, edit)
                    .map(drop)
                    .map_err(|e| format!("{e:?}"))
            }),
            "nodrawings" => book
                .sheet_by_name(rest)
                .ok_or_else(|| "no such sheet".to_owned())
                .map(|sheet| {
                    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
                    for id in ids {
                        book.remove_drawing(sheet, id);
                    }
                }),
            _ => Err(format!("unknown edit {kind}")),
        };
        if let Err(e) = result {
            eprintln!("{edit}: {e}");
            return ExitCode::FAILURE;
        }
    }
    match zcel_io::save_as(&book, book.first_sheet(), output, Some(input)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {e}", output.display());
            ExitCode::FAILURE
        }
    }
}
