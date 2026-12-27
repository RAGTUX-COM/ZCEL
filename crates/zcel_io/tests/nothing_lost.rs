//! Loads every fixture, saves it and looks for what went away.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zcel_core::{Axis, Book, CellRef, LineEdit};
use zcel_io::SaveOptions;

#[path = "support/kept.rs"]
mod kept;

fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files = Vec::new();
    let mut folders = vec![root];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "xlsx" || e == "xlsm") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK")
}

/// Types a number beside the cells of every sheet.
fn touch(book: &mut Book) {
    for s in book.sheet_ids().to_vec() {
        let row = book.used_range(s).map_or(0, |u| u.end.row + 3);
        let _ = book.set_input(s, CellRef::new(row, 0), "12345");
    }
}

#[test]
#[ignore = "a report"]
fn sweep() {
    let mode = std::env::var("SWEEP").unwrap_or_else(|_| "fresh".into());
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut gone: BTreeMap<String, Vec<(String, usize, usize)>> = BTreeMap::new();
    let dir = tempfile::tempdir().unwrap();
    for path in fixtures() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !path.to_string_lossy().contains(&only) {
            continue;
        }
        let source = std::fs::read(&path).unwrap();
        if !is_zip(&source) {
            continue;
        }
        let Ok(loaded) = zcel_io::load(&path) else {
            println!("NOT LOADED {name}");
            continue;
        };
        let mut book = loaded.book;
        match mode.as_str() {
            "edit" => touch(&mut book),
            "lines" => {
                for s in book.sheet_ids().to_vec() {
                    let _ = book.edit_lines(s, LineEdit::insert(Axis::Rows, 1, 1));
                    let _ = book.edit_lines(s, LineEdit::insert(Axis::Cols, 1, 1));
                }
            }
            _ => {}
        }
        let into = if mode == "fresh" {
            Vec::new()
        } else {
            source.clone()
        };
        let out = dir.path().join(&name);
        if let Err(e) = zcel_io::save_from(
            &book,
            book.first_sheet(),
            &out,
            &into,
            SaveOptions::default(),
        ) {
            println!("NOT SAVED {name}: {e}");
            continue;
        }
        let before = kept::facts(&source);
        let after = kept::facts(&std::fs::read(&out).unwrap());
        for (fact, n) in before {
            let m = after.get(&fact).copied().unwrap_or(0);
            if m < n {
                gone.entry(fact).or_default().push((name.clone(), n, m));
            }
        }
    }
    let mut last = String::from("\u{0}");
    for (fact, files) in &gone {
        // What is in something gone is not said again.
        let all_gone = files.iter().all(|f| f.2 == 0);
        if fact.starts_with(&last) && fact[last.len()..].starts_with(['/', '@', ' ']) && all_gone {
            continue;
        }
        if all_gone {
            last = fact.clone();
        }
        let whole = files.iter().filter(|f| f.2 == 0).count();
        let (name, n, m) = &files[0];
        println!(
            "{:>4} files, {whole:>4} wholly: {fact}   e.g. {name} {n}->{m}",
            files.len()
        );
    }
}
