//! Loads a workbook, optionally edits it, and saves it as zcel would, so
//! the result can be checked in Excel (see `tools/oracle`):
//!
//!     cargo run -p zcel_io --example resave -- in.xlsx out.xlsx [edit...]
//!
//! Edits, applied in order: `rename=Old:New`, `add=Name`, `delete=Name`,
//! `copy=Sheet`,
//! `set=Sheet!A1:text`, `note=Sheet!A1:text`, `picture=Sheet!A1:file.png`
//! (a picture with its corner at the cell), `nodrawings=Sheet` (every
//! drawing taken off the sheet), `insertrows=Sheet:3` (a blank row before
//! row 3), `split=Sheet:x,y,A1` (the view split with bars `x` and `y`
//! twentieths of a point from its edge, the top-left pane at A1), and
//! `page=Sheet:setting;setting...` to change how a sheet prints, with
//! settings `landscape`, `portrait`, `paper=9`, `scale=75`, `fit=1x0`
//! (pages wide by tall), `margins=l,r,t,b,h,f` (inches), `area=A1:D40`,
//! `titles=1:2` (rows) or `titles=A:A` (columns), `rowbreak=20`,
//! `colbreak=5`, `header=&CPage &P`, `footer=&L&D`, `gridlines`,
//! `headings`, `center`, `order=over` and `first=3`; and for tables,
//! `table=Sheet!A1:C4` (a table with headers), `totals=Table:on` (or
//! `off`), `rows=Sheet!3:2` (insert two rows before row 3) and
//! `unlist=Table` (convert to a range); and for protection,
//! `protect=Sheet:password` (as Protect Sheet does by default; the
//! password may be empty) and `protectbook=password` (lock the structure).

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
            "copy" => book
                .sheet_by_name(rest)
                .ok_or_else(|| "no such sheet".to_owned())
                .and_then(|sheet| book.duplicate_sheet(sheet).map_err(|e| e.to_string()))
                .map(drop),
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
            "split" => rest.split_once(':').map_or(Ok(()), |(name, spec)| {
                let sheet = book.sheet_by_name(name).ok_or("no such sheet")?;
                let parts: Vec<&str> = spec.split(',').collect();
                let [x, y, at] = parts[..] else {
                    return Err("split=Sheet:x,y,A1 expected".into());
                };
                let twips = |v: &str| v.parse::<u32>().map_err(|_| format!("bad number {v}"));
                book.set_sheet_split(
                    sheet,
                    Some(zcel_core::PaneSplit {
                        x: twips(x)?,
                        y: twips(y)?,
                        top_left: at.parse().map_err(|_| "bad cell")?,
                        active: zcel_core::PaneId::BottomRight,
                    }),
                );
                Ok(())
            }),
            "page" => rest.split_once(':').map_or(Ok(()), |(name, settings)| {
                let sheet = book.sheet_by_name(name).ok_or("no such sheet")?;
                let mut setup = book.page_setup(sheet).clone();
                for setting in settings.split(';') {
                    page_setting(&mut setup, setting)?;
                }
                book.set_page_setup(sheet, setup);
                Ok(())
            }),
            "table" => (|| {
                let (sheet, range) = rest.split_once('!').ok_or("Sheet!A1:C4 expected")?;
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let (a, b) = range.split_once(':').ok_or("A1:C4 expected")?;
                let range = zcel_core::CellRange::new(
                    a.parse().map_err(|_| "bad cell")?,
                    b.parse().map_err(|_| "bad cell")?,
                );
                let (table, inputs) = book
                    .plan_table(sheet, range, true)
                    .map_err(|e| e.to_string())?;
                book.add_table(table).map_err(|e| e.to_string())?;
                let edits: Vec<_> = inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect();
                book.apply(&edits);
                Ok::<(), String>(())
            })(),
            "totals" => (|| {
                let (name, on) = rest.split_once(':').ok_or("Table:on expected")?;
                let (table, inputs) = book
                    .plan_totals_row(name, on == "on")
                    .map_err(|e| e.to_string())?;
                let sheet = table.sheet;
                book.replace_table(name, table).map_err(|e| e.to_string())?;
                let edits: Vec<_> = inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect();
                book.apply(&edits);
                Ok(())
            })(),
            "rows" => (|| {
                let (sheet, lines) = rest.split_once('!').ok_or("Sheet!3:2 expected")?;
                let sheet = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                let (row, count) = lines.split_once(':').ok_or("3:2 expected")?;
                let row: u32 = row.parse().map_err(|_| "bad row")?;
                let count: u32 = count.parse().map_err(|_| "bad count")?;
                let edit = zcel_core::LineEdit::insert(zcel_core::Axis::Rows, row - 1, count);
                book.edit_lines(sheet, edit)
                    .map(drop)
                    .map_err(|e| e.to_string())
            })(),
            "unlist" => (|| {
                let plan = book.plan_unlist(rest).map_err(|e| e.to_string())?;
                let sheet = book
                    .table_named(rest)
                    .map(|t| t.sheet)
                    .ok_or("no such table")?;
                book.remove_table(rest);
                book.apply(&plan.inputs);
                for (range, patch) in plan.formats {
                    book.set_style(sheet, range, patch);
                }
                for (name, scope, definition) in plan.names {
                    book.define_name(&name, scope, &definition)
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            })(),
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
                book.add_drawing(sheet, anchor, DrawingKind::picture(picture.into()), None);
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
            // `pivot=refresh`, `pivot=swap` (rows and columns exchanged),
            // `pivot=remove`, or `pivot=new:Sheet!A1:E13>Sheet!H2` (a
            // table of the first column by the sum of the last).
            "pivot" => (|| -> Result<(), String> {
                if rest == "swap" {
                    book.arrange_pivot(0, |p| std::mem::swap(&mut p.rows, &mut p.cols));
                } else if rest == "remove" {
                    book.remove_pivot_table(0).ok_or("no pivot table")?;
                    return Ok(());
                } else if let Some(spec) = rest.strip_prefix("new:") {
                    let (from, to) = spec.split_once('>').ok_or("source>target expected")?;
                    let cell = |text: &str| -> Result<(zcel_core::SheetId, String), String> {
                        let (sheet, rest) = text.split_once('!').ok_or("Sheet!A1 expected")?;
                        let id = book.sheet_by_name(sheet).ok_or("no such sheet")?;
                        Ok((id, rest.to_owned()))
                    };
                    let (source_sheet, range) = cell(from)?;
                    let (a, b) = range.split_once(':').ok_or("a range expected")?;
                    let range = zcel_core::CellRange::new(
                        a.parse().map_err(|_| "bad cell")?,
                        b.parse().map_err(|_| "bad cell")?,
                    );
                    let (sheet, target) = cell(to)?;
                    let mut pivot = zcel_core::PivotTable::new(
                        book.fresh_pivot_name(),
                        sheet,
                        target.parse().map_err(|_| "bad cell")?,
                    );
                    pivot.source = zcel_core::PivotSource {
                        book: None,
                        sheet: Some(book.sheet_name(source_sheet).to_owned()),
                        range: Some(range),
                        name: None,
                    };
                    pivot.fields = (range.start.col..=range.end.col)
                        .map(|col| zcel_core::PivotField {
                            name: book
                                .display(
                                    source_sheet,
                                    zcel_core::CellRef::new(range.start.row, col),
                                )
                                .unwrap_or_default(),
                            subtotal: true,
                            ..Default::default()
                        })
                        .collect();
                    let last = pivot.fields.len() - 1;
                    pivot.rows = vec![0];
                    pivot.data = vec![zcel_core::DataField {
                        field: last,
                        name: format!("Sum of {}", pivot.fields[last].name),
                        function: zcel_core::Aggregate::Sum,
                        num_fmt: None,
                        ..Default::default()
                    }];
                    let index = book.add_pivot_table(pivot);
                    return book
                        .refresh_pivot(index)
                        .map(drop)
                        .map_err(|e| e.to_string());
                } else if rest != "refresh" {
                    return Err("refresh, swap, remove or new:... expected".to_owned());
                }
                book.refresh_pivot(0).map(drop).map_err(|e| e.to_string())
            })(),
            "nodrawings" => book
                .sheet_by_name(rest)
                .ok_or_else(|| "no such sheet".to_owned())
                .map(|sheet| {
                    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
                    for id in ids {
                        book.remove_drawing(sheet, id);
                    }
                }),
            "protect" => rest.split_once(':').map_or(Ok(()), |(name, password)| {
                let sheet = book.sheet_by_name(name).ok_or("no such sheet")?;
                let protection = zcel_core::SheetProtection {
                    password: (!password.is_empty())
                        .then(|| zcel_core::PasswordHash::new(password)),
                    ..zcel_core::SheetProtection::default()
                };
                book.set_sheet_protection(sheet, Some(protection));
                Ok(())
            }),
            "protectbook" => {
                book.set_workbook_protection(Some(zcel_core::WorkbookProtection {
                    structure: true,
                    windows: false,
                    password: (!rest.is_empty()).then(|| zcel_core::PasswordHash::new(rest)),
                }));
                Ok(())
            }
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

/// Applies one `page=` setting.
fn page_setting(setup: &mut zcel_core::print::PageSetup, setting: &str) -> Result<(), String> {
    use zcel_core::print::{Orientation, PageOrder, parse_range};
    let (key, value) = setting.split_once('=').unwrap_or((setting, ""));
    let number = |v: &str| {
        v.parse::<u32>()
            .map_err(|_| format!("bad number in {setting}"))
    };
    match key {
        "landscape" => setup.orientation = Orientation::Landscape,
        "portrait" => setup.orientation = Orientation::Portrait,
        "paper" => setup.paper = number(value)?,
        "scale" => {
            setup.scale = number(value)? as u16;
            setup.fit_to_page = false;
        }
        "fit" => {
            let (w, h) = value.split_once('x').ok_or("fit=WxH expected")?;
            setup.fit_to_page = true;
            setup.fit_width = number(w)?;
            setup.fit_height = number(h)?;
        }
        "margins" => {
            let v: Vec<f64> = value.split(',').filter_map(|m| m.parse().ok()).collect();
            let [left, right, top, bottom, header, footer] = v[..] else {
                return Err("margins=l,r,t,b,h,f expected".into());
            };
            setup.margins = zcel_core::print::Margins {
                left,
                right,
                top,
                bottom,
                header,
                footer,
            };
        }
        "area" => {
            setup.print_area = value
                .split(',')
                .map(|r| parse_range(r).ok_or(format!("bad range {r}")))
                .collect::<Result<_, _>>()?;
        }
        "titles" => {
            let r = parse_range(value).ok_or(format!("bad range {value}"))?;
            if let Some(rows) = zcel_core::print::rows_of(r) {
                setup.title_rows = Some(rows);
            } else if let Some(cols) = zcel_core::print::cols_of(r) {
                setup.title_cols = Some(cols);
            }
        }
        "rowbreak" => {
            setup.row_breaks.insert(number(value)? - 1);
        }
        "colbreak" => {
            setup.col_breaks.insert(number(value)? - 1);
        }
        "header" => setup.header_footer.odd_header = value.to_owned(),
        "footer" => setup.header_footer.odd_footer = value.to_owned(),
        "gridlines" => setup.gridlines = true,
        "headings" => setup.headings = true,
        "center" => setup.center_horizontally = true,
        "order" => setup.page_order = PageOrder::OverThenDown,
        "first" => setup.first_page_number = Some(number(value)? as i32),
        _ => return Err(format!("unknown page setting {key}")),
    }
    Ok(())
}
