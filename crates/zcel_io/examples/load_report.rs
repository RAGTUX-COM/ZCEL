//! Loads each file given and prints its load report, so the corpus can be
//! checked by hand: `cargo run -p zcel_io --example load_report -- a.xlsx b.xlsx`.

fn main() {
    let mut failed = false;
    for arg in std::env::args_os().skip(1) {
        let path = std::path::PathBuf::from(arg);
        match zcel_io::load(&path) {
            Ok(loaded) => {
                let cells: usize = loaded
                    .book
                    .sheet_ids()
                    .iter()
                    .map(|s| loaded.book.len(*s))
                    .sum();
                println!(
                    "{}: {} sheets, {cells} cells",
                    path.display(),
                    loaded.book.sheet_count()
                );
                for warning in loaded.report.warnings() {
                    println!("  - {warning}");
                }
            }
            Err(e) => {
                failed = true;
                println!("{}: ERROR {e}", path.display());
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
