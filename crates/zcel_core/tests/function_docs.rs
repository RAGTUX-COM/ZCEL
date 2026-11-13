//! Keeps `docs/functions.md` in step with the function table. The page is
//! generated: run `just docs` (or this test with `ZCEL_UPDATE_DOCS=1`) to
//! rewrite it after adding or changing a function.

use std::path::PathBuf;

use zcel_core::formula::{function_names, signature};

fn render() -> String {
    let names = function_names();
    let mut out = String::new();
    out.push_str(
        "# Supported functions\n\
         \n\
         <!-- Generated from crates/zcel_core/src/formula by \
         crates/zcel_core/tests/function_docs.rs; run `just docs` to update. -->\n\
         \n",
    );
    out.push_str(&format!(
        "zcel evaluates the {} worksheet functions below. Any other name \
         called like a function evaluates to `#NAME?`, unless a defined \
         name or a `LET` or `LAMBDA` parameter holds a `LAMBDA` of that \
         name. Arguments in brackets are optional, and `…` means more may \
         follow. Where Excel keeps an older name for compatibility \
         (`STDEV` beside `STDEV.S`), both are listed. What still differs \
         from Excel is on the [known limitations](limitations.md) page.\n",
        names.len()
    ));
    let mut letter = None;
    for name in names {
        let first = name.chars().next().expect("function names are not empty");
        if letter != Some(first) {
            letter = Some(first);
            out.push_str(&format!(
                "\n## {first}\n\n| Function | Arguments |\n| --- | --- |\n"
            ));
        }
        let args = signature(name)
            .map(|args| args.join(", "))
            .unwrap_or_default();
        out.push_str(&format!("| `{name}` | {} |\n", escape(&args)));
    }
    out
}

/// Escapes what Markdown would read as table syntax or emphasis.
fn escape(text: &str) -> String {
    text.replace('|', "\\|").replace('_', "\\_")
}

#[test]
fn functions_page_is_up_to_date() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/functions.md");
    let expected = render();
    if std::env::var_os("ZCEL_UPDATE_DOCS").is_some() {
        std::fs::write(&path, &expected).expect("write docs/functions.md");
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        actual == expected,
        "docs/functions.md is out of date with the function table; run `just docs`"
    );
}

#[test]
fn every_listed_function_has_a_signature() {
    let missing: Vec<_> = function_names()
        .iter()
        .filter(|name| signature(name).is_none())
        .collect();
    assert!(missing.is_empty(), "no signature for {missing:?}");
}
