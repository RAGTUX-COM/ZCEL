//! Keeps `docs/shortcuts.md` in step with [`super::key_bindings`]. The
//! page is generated from the Windows and Linux bindings: run `just docs`
//! (or this test with `ZCEL_UPDATE_DOCS=1`) to rewrite it after changing a
//! shortcut. On macOS, where the bindings differ, the test does nothing;
//! the differences are written out by hand in [`MACOS`] below.

use std::path::PathBuf;

use gpui::{KeyBinding, KeybindingKeystroke, Menu, MenuItem};
use zcel_core::SpecialCells;

/// What changes on macOS. Keep this in step with the `cfg!(target_os =
/// "macos")` branches of the key bindings.
const MACOS: &str = "\
## On macOS

Shortcuts use Cmd where the tables show Ctrl, with these exceptions:

- Ctrl stays Ctrl for <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> \
(array formula), <kbd>Ctrl</kbd>+<kbd>Page Up</kbd> and \
<kbd>Ctrl</kbd>+<kbd>Page Down</kbd> (previous and next sheet), \
<kbd>Ctrl</kbd>+<kbd>`</kbd> (show formulas), \
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F9</kbd> (calculate all), \
<kbd>Ctrl</kbd>+<kbd>F3</kbd> (name manager) and \
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F5</kbd> (refresh all pivot tables).
- Paste Special is <kbd>Cmd</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> or \
<kbd>Cmd</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>.
- Replace is <kbd>Cmd</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd>, since \
<kbd>Cmd</kbd>+<kbd>H</kbd> hides the app.
- Strikethrough is <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>X</kbd>, as in \
Excel for Mac, instead of <kbd>Ctrl</kbd>+<kbd>5</kbd>.
- Delete the previous word is <kbd>Alt</kbd>+<kbd>Backspace</kbd>.
- Find Next is <kbd>Cmd</kbd>+<kbd>G</kbd>, Find Previous is \
<kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>G</kbd>, Zoom Out is \
<kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>-</kbd> and Go To is <kbd>F5</kbd>.
- <kbd>Cmd</kbd>+<kbd>-</kbd> and \
<kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>=</kbd> delete and insert whole rows \
or columns, <kbd>Cmd</kbd>+<kbd>A</kbd> selects everything, and \
<kbd>Cmd</kbd>+<kbd>Q</kbd> quits.
- <kbd>Cmd</kbd>+<kbd>Shift</kbd> with <kbd>2</kbd>, <kbd>3</kbd> and \
<kbd>4</kbd> gives the time, date and currency formats of the Format menu.
- These keys of Excel for Windows are not there: End mode, the ones for \
precedents and dependents, for what stands above the cell, for borders, \
for names to paste, for the corners of the selection and for the special \
selections, and the ones for windows and for a screen to the side.
- Search is <kbd>Cmd</kbd>+<kbd>Ctrl</kbd>+<kbd>U</kbd>, as in Excel for \
Mac, instead of <kbd>Alt</kbd>+<kbd>Q</kbd>.
";

/// One command and the keys bound to it, in the order first bound.
struct Command {
    action: &'static str,
    label: String,
    menu: Option<String>,
    keys: Vec<String>,
}

/// What a command that says more than its name is called.
fn named(binding: &KeyBinding) -> Option<&'static str> {
    let action = binding.action().as_any();
    if action.is::<super::format_cells::FormatCellsOn>() {
        return Some("Format Cells, Font page");
    }
    let select = action.downcast_ref::<super::special_dialog::SelectSpecial>()?;
    Some(match select.what {
        SpecialCells::CurrentRegion => "Select current region",
        SpecialCells::CurrentArray => "Select current array",
        SpecialCells::RowDifferences => "Select row differences",
        SpecialCells::ColumnDifferences => "Select column differences",
        SpecialCells::VisibleOnly => "Select visible cells only",
        SpecialCells::Notes => "Select cells with notes",
        _ => return None,
    })
}

fn render() -> String {
    let labels = menu_labels(&super::menus());
    let mut commands: Vec<Command> = Vec::new();
    for binding in super::key_bindings() {
        let action = short_name(binding.action().name());
        let keys = keys(&binding);
        let named = named(&binding);
        let same = |c: &&mut Command| c.action == action && named.is_none_or(|n| c.label == n);
        match commands.iter_mut().find(same) {
            Some(command) => command.keys.push(keys),
            None => {
                let (menu, label) = match labels.iter().find(|(_, _, a)| *a == action) {
                    Some((menu, label, _)) => (Some(menu.clone()), label.clone()),
                    None => (None, named.map_or_else(|| sentence(action), str::to_owned)),
                };
                commands.push(Command {
                    action,
                    label,
                    menu,
                    keys: vec![keys],
                });
            }
        }
    }
    for command in &mut commands {
        drop_shifted_aliases(&mut command.keys);
    }

    let mut out = String::from(
        "# Keyboard shortcuts\n\
         \n\
         <!-- Generated from the key bindings by \
         crates/zcel/src/workbook/shortcut_docs.rs; run `just docs` to update. -->\n\
         \n\
         These are zcel's shortcuts on Windows and Linux; macOS differences \
         are listed [at the end](#on-macos). Commands without a shortcut are \
         in the menus. Where a command has several shortcuts, any of them \
         works.\n",
    );
    // Commands with no menu entry move around the grid or edit a cell;
    // the rest follow the menu bar's order.
    let mut sections: Vec<Option<String>> = vec![None];
    for (menu, _, _) in &labels {
        if !sections.contains(&Some(menu.clone())) {
            sections.push(Some(menu.clone()));
        }
    }
    for section in sections {
        let rows: Vec<_> = commands.iter().filter(|c| c.menu == section).collect();
        if rows.is_empty() {
            continue;
        }
        let title = section
            .as_deref()
            .unwrap_or("Moving, selecting and editing");
        out.push_str(&format!(
            "\n## {title}\n\n| Command | Shortcut |\n| --- | --- |\n"
        ));
        for command in rows {
            out.push_str(&format!(
                "| {} | {} |\n",
                command.label.trim_end_matches('…'),
                command.keys.join(", ")
            ));
        }
    }
    out.push('\n');
    out.push_str(MACOS);
    out
}

/// `(menu, label, action)` for every action in the menu bar, in order.
fn menu_labels(menus: &[Menu]) -> Vec<(String, String, &'static str)> {
    fn walk(
        top: &str,
        prefix: &str,
        items: &[MenuItem],
        out: &mut Vec<(String, String, &'static str)>,
    ) {
        for item in items {
            match item {
                MenuItem::Action { name, action, .. } => {
                    // "Font Size: Increase Font Size" says it twice.
                    let topic = prefix.trim_end_matches(": ").to_lowercase();
                    let label = if !topic.is_empty() && name.to_lowercase().contains(&topic) {
                        name.to_string()
                    } else {
                        format!("{prefix}{name}")
                    };
                    out.push((top.to_owned(), label, short_name(action.name())));
                }
                MenuItem::Submenu(menu) => {
                    let name = menu.name.trim_end_matches('…');
                    walk(top, &format!("{prefix}{name}: "), &menu.items, out);
                }
                MenuItem::Separator | MenuItem::SystemMenu(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    for menu in menus {
        walk(&menu.name, "", &menu.items, &mut out);
    }
    out
}

/// `workbook::FillDown` becomes `FillDown`.
fn short_name(name: &'static str) -> &'static str {
    name.rsplit("::").next().unwrap_or(name)
}

/// `FillDown` becomes `Fill down`.
fn sentence(action: &str) -> String {
    let mut out = String::new();
    for (i, c) in action.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn keys(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(keystroke)
        .collect::<Vec<_>>()
        .join(" ")
}

fn keystroke(stroke: &KeybindingKeystroke) -> String {
    let inner = stroke.inner();
    let m = inner.modifiers;
    let mut parts = Vec::new();
    for (on, name) in [
        (m.control, "Ctrl"),
        (m.alt, "Alt"),
        (m.shift, "Shift"),
        (m.platform, "Win"),
        (m.function, "Fn"),
    ] {
        if on {
            parts.push(name.to_owned());
        }
    }
    parts.push(key_name(&inner.key));
    parts
        .iter()
        .map(|p| format!("<kbd>{p}</kbd>"))
        .collect::<Vec<_>>()
        .join("+")
}

fn key_name(key: &str) -> String {
    match key {
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        "pageup" => "Page Up".to_owned(),
        "pagedown" => "Page Down".to_owned(),
        "escape" => "Esc".to_owned(),
        "|" => "\\|".to_owned(),
        "menu" => "Menu".to_owned(),
        "control" => "Ctrl".to_owned(),
        key if key.len() > 1 && key.starts_with('f') => key.to_ascii_uppercase(),
        key => {
            let mut chars = key.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// Some platforms report Shift+1 as `!`, so a shortcut on a shifted key is
/// bound both ways. The page lists only the Shift form.
fn drop_shifted_aliases(keys: &mut Vec<String>) {
    const SHIFTED: &str = "~!@#$%^&*()_+:<>{}|\"";
    let has_shift_form = keys.iter().any(|k| k.contains("<kbd>Shift</kbd>"));
    if has_shift_form {
        keys.retain(|k| {
            let last = k.rsplit("<kbd>").next().unwrap_or("");
            let key = last.trim_end_matches("</kbd>").trim_start_matches('\\');
            !(key.chars().count() == 1 && SHIFTED.contains(key) && !k.contains("Shift"))
        });
    }
}

#[test]
fn shortcuts_page_is_up_to_date() {
    // The page records the Windows and Linux bindings.
    if cfg!(target_os = "macos") {
        return;
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/shortcuts.md");
    let expected = render();
    if std::env::var_os("ZCEL_UPDATE_DOCS").is_some() {
        std::fs::write(&path, &expected).expect("write docs/shortcuts.md");
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        actual == expected,
        "docs/shortcuts.md is out of date with the key bindings; run `just docs`"
    );
}

#[test]
fn shifted_aliases_are_dropped_only_beside_a_shift_form() {
    let mut keys = vec![
        "<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd>".to_owned(),
        "<kbd>Ctrl</kbd>+<kbd>!</kbd>".to_owned(),
    ];
    drop_shifted_aliases(&mut keys);
    assert_eq!(keys.len(), 1);
    let mut keys = vec!["<kbd>Ctrl</kbd>+<kbd>:</kbd>".to_owned()];
    drop_shifted_aliases(&mut keys);
    assert_eq!(keys.len(), 1);
    assert_eq!(sentence("FillDown"), "Fill down");
}
