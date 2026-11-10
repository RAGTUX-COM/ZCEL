//! Writes the pages a sheet of a workbook prints as a PDF file, as
//! File > Export as PDF does:
//!
//!     cargo run -p zcel_io --example export_pdf -- in.xlsx out.pdf [Sheet] [--mac]
//!
//! Without a sheet name the sheet the file was left on is printed. Prints
//! how many pages it wrote and where each page's rows and columns start;
//! with `--mac`, the pages as Excel for Mac would measure the sheet (see
//! `zcel_core::print::Geometry`), to compare with `tools/oracle/oracle
//! pages`.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mac = args.iter().any(|a| a == "--mac");
    args.retain(|a| a != "--mac");
    let [input, output, rest @ ..] = args.as_slice() else {
        eprintln!("usage: export_pdf in.xlsx out.pdf [Sheet]");
        return ExitCode::from(2);
    };
    let input = Path::new(input);
    let book = match zcel_io::load(input) {
        Ok(loaded) => loaded.book,
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    let sheet = match rest.first() {
        Some(name) => match book.sheet_by_name(name) {
            Some(sheet) => sheet,
            None => {
                eprintln!("no sheet named {name}");
                return ExitCode::FAILURE;
            }
        },
        None => book.active_sheet().unwrap_or_else(|| book.first_sheet()),
    };
    let setup = book.page_setup(sheet);
    let geometry = if mac {
        zcel_core::print::Geometry::MAC
    } else {
        zcel_core::print::Geometry::WINDOWS
    };
    let pagination = zcel_core::print::paginate_with(&book, sheet, setup, geometry);
    for (i, page) in pagination.pages.iter().enumerate() {
        println!(
            "page {}: rows {}-{}, columns {}-{}",
            i + 1,
            page.rows.0 + 1,
            page.rows.1 + 1,
            zcel_core::column_name(page.cols.0),
            zcel_core::column_name(page.cols.1)
        );
    }
    println!("scale {:.0}%", pagination.scale * 100.);
    let context = zcel_core::print::HeaderContext::now(book.sheet_name(sheet), Some(input));
    match zcel_io::export_pdf(&book, sheet, &context, Path::new(output)) {
        Ok(0) => {
            eprintln!("nothing to print");
            ExitCode::FAILURE
        }
        Ok(pages) => {
            println!("wrote {pages} pages to {output}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{output}: {e}");
            ExitCode::FAILURE
        }
    }
}
