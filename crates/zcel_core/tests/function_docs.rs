//! Keeps `docs/functions.md` in step with the function table. The page is
//! generated: run `just docs` (or this test with `ZCEL_UPDATE_DOCS=1`) to
//! rewrite it after adding or changing a function.

use std::path::PathBuf;

use zcel_core::formula::{Category, functions};

fn render() -> String {
    let all = functions();
    let mut out = String::new();
    out.push_str(
        "# Supported functions\n\
         \n\
         <!-- Generated from crates/zcel_core/src/formula/catalog.rs by \
         crates/zcel_core/tests/function_docs.rs; run `just docs` to update. -->\n\
         \n",
    );
    out.push_str(&format!(
        "zcel evaluates the {} worksheet functions below, grouped by \
         category as Excel's Insert Function dialog groups them. Any other \
         name called like a function evaluates to `#NAME?`, unless a \
         defined name or a `LET` or `LAMBDA` parameter holds a `LAMBDA` of \
         that name. Arguments in brackets are optional, and `…` means more \
         may follow. Older names Excel keeps for compatibility (`STDEV` \
         beside `STDEV.S`) are listed under Compatibility. The same \
         descriptions show in the hint while a formula is typed. What \
         still differs from Excel is on the [known \
         limitations](limitations.md) page.\n\n",
        all.len()
    ));
    let used: Vec<Category> = Category::ALL
        .into_iter()
        .filter(|c| all.iter().any(|f| f.category == *c))
        .collect();
    for c in &used {
        let n = all.iter().filter(|f| f.category == *c).count();
        out.push_str(&format!(
            "- [{}](#{}) ({n})\n",
            c.label(),
            anchor(c.label())
        ));
    }
    for c in used {
        out.push_str(&format!(
            "\n## {}\n\n| Function | Arguments | Description |\n| --- | --- | --- |\n",
            c.label()
        ));
        for f in all.iter().filter(|f| f.category == c) {
            out.push_str(&format!(
                "| `{}` | {} | {} |\n",
                f.name,
                escape(f.args),
                escape(f.description)
            ));
        }
    }
    out
}

/// The anchor GitHub and Forgejo give a heading: lower case, spaces as
/// hyphens, other punctuation dropped.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' => Some(c),
            _ => None,
        })
        .collect()
}

/// Escapes what Markdown would read as table syntax or emphasis.
fn escape(text: &str) -> String {
    text.replace('|', "\\|")
        .replace('_', "\\_")
        .replace('*', "\\*")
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
