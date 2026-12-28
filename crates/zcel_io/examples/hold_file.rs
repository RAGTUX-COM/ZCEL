//! Takes a workbook's file as a window of zcel does, says what came of it
//! and keeps it until the input ends, so that what Excel makes of that can
//! be seen (`tools/oracle/windows/owner-file.ps1`):
//!
//!     cargo run -p zcel_io --example hold_file -- book.xlsx "Excel User" [save]
//!
//! It says `held`, `in use by NAME`, `in use`, `read-only` or `not there`.
//! With `save` it also saves the workbook into the file while it has it.

use std::io::Read;
use std::path::Path;

use zcel_io::{Expected, Held, SaveOptions, Taken, Written};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, user, rest @ ..] = args.as_slice() else {
        return Err("hold_file book.xlsx NAME [save]".into());
    };
    let path = Path::new(path);
    let taken = Held::take(path, user);
    let Taken::Held(held) = taken else {
        match taken {
            Taken::InUse(Some(by)) => println!("in use by {by}"),
            Taken::InUse(None) => println!("in use"),
            Taken::ReadOnly => println!("read-only"),
            _ => println!("not there"),
        }
        return Ok(());
    };
    if rest.iter().any(|arg| arg == "save") {
        let book = zcel_io::load(path)?.book;
        let sheet = book.first_visible_sheet();
        let file = zcel_io::prepare_with(&book, sheet, path, None, SaveOptions::default())?;
        let written = held.write(&file, path, Expected::Anything)?;
        let kept = matches!(written, Written::Done { kept: true, .. });
        println!("saved, rights kept: {kept}, file kept: {}", held.keep());
    }
    println!("held");
    std::io::stdin().read_to_end(&mut Vec::new())?;
    Ok(())
}
