//! Compares zcel's results with the values saved in each file given, and
//! lists every cell that differs:
//!
//!     cargo run -p zcel_io --example compare_cached -- crates/zcel_io/tests/fixtures/corpus/*.xlsx
//!
//! Exits non-zero when any file has a mismatch or fails to load.

#[path = "../tests/support/compare.rs"]
mod compare;

fn main() {
    let mut failed = false;
    let (mut files, mut compared, mut formulas) = (0, 0, 0);
    for arg in std::env::args_os().skip(1) {
        let path = std::path::PathBuf::from(arg);
        match compare::compare_cached(&path) {
            Ok(result) => {
                files += 1;
                compared += result.compared;
                formulas += result.formulas;
                println!(
                    "{}: {} cells compared, {} formulas, {} mismatches",
                    path.display(),
                    result.compared,
                    result.formulas,
                    result.mismatches.len()
                );
                for m in &result.mismatches {
                    println!("  {m}");
                }
                failed |= !result.mismatches.is_empty();
            }
            Err(e) => {
                failed = true;
                println!("{}: ERROR {e}", path.display());
            }
        }
    }
    println!("{files} files, {compared} cells compared, {formulas} formulas");
    if failed {
        std::process::exit(1);
    }
}
