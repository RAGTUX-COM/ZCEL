//! Keys on keyboards whose row of digits types something else without
//! Shift, the French one above all: there Windows calls the key of the 1
//! `&`, that of the 3 `"` and that of the 8 `_`, which are the names of
//! other commands' keys. Bound as they are, Ctrl+1 would draw a border and
//! Ctrl+3 fill in the value from above. As in Excel, Ctrl and a key of
//! that row go by the digit on it on every keyboard.

use std::rc::Rc;

use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, Modifiers, OperatingSystem};

/// What each key of the digits, 0 to 9, types without Shift.
type Digits = [String; 10];

/// Binds the window's keys for the keyboard in use, and again when another
/// one is chosen.
pub fn bind_keys(cx: &mut App) {
    bind(cx);
    if cfg!(target_os = "windows") {
        cx.on_keyboard_layout_change(|cx| {
            cx.clear_key_bindings();
            bind(cx);
        })
        .detach();
    }
}

fn bind(cx: &mut App) {
    let mut bindings = super::key_bindings();
    // Only Windows tells what a key types.
    if cfg!(target_os = "windows") {
        let typed: Digits = std::array::from_fn(|digit| {
            let key = Keystroke {
                modifiers: Modifiers::control(),
                key: digit.to_string(),
                key_char: None,
            };
            let mapped = cx.keyboard_mapper().map_key_equivalent(key, true);
            mapped.key().to_owned()
        });
        bindings = on_digits(bindings, &typed, |keys, binding, context| {
            KeyBinding::load(
                keys,
                binding.action().boxed_clone(),
                context,
                false,
                None,
                cx,
            )
            .ok()
        });
    }
    cx.bind_keys(bindings);
}

/// `bindings` where the keys of the digits type `typed`: those on digits go
/// to the names of these keys, and those on what the keys are called now
/// give way. All but Ctrl+-, which the numeric keypad has too: there
/// Ctrl+6 deletes cells, as nothing tells the two apart.
fn on_digits(
    bindings: Vec<KeyBinding>,
    typed: &Digits,
    load: impl Fn(&str, &KeyBinding, Option<Rc<KeyBindingContextPredicate>>) -> Option<KeyBinding>,
) -> Vec<KeyBinding> {
    if (0..10).all(|d| typed[d] == d.to_string()) {
        return bindings;
    }
    bindings
        .into_iter()
        .filter_map(|binding| {
            let [stroke] = binding.keystrokes() else {
                return Some(binding);
            };
            let (mut modifiers, key) = (*stroke.modifiers(), stroke.key().to_owned());
            if !modifiers.control && !modifiers.alt {
                return Some(binding);
            }
            let key = match key.parse::<usize>().ok().filter(|d| *d < 10) {
                // With Shift the key types its digit, and is called that.
                Some(_) if modifiers.shift => {
                    modifiers.shift = false;
                    key
                }
                Some(d) if typed[d] == "-" => return None,
                Some(d) => typed[d].clone(),
                None if !modifiers.shift && key != "-" && typed.contains(&key) => return None,
                None => return Some(binding),
            };
            let keys = Keystroke {
                modifiers,
                key,
                key_char: None,
            }
            .unparse(OperatingSystem::Windows);
            load(&keys, &binding, binding.predicate())
        })
        .collect()
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use gpui::{KeyContext, Keymap, TestAppContext};

    use super::*;
    use crate::workbook::{CONTEXT, GRID, key_bindings};

    const FRENCH: [&str; 10] = [
        "\u{e0}", "&", "\u{e9}", "\"", "'", "(", "-", "\u{e8}", "_", "\u{e7}",
    ];

    fn on(cx: &mut TestAppContext, digits: [&str; 10]) -> Keymap {
        let typed = digits.map(str::to_owned);
        cx.update(|cx| {
            Keymap::new(on_digits(key_bindings(), &typed, |keys, b, context| {
                KeyBinding::load(keys, b.action().boxed_clone(), context, false, None, cx).ok()
            }))
        })
    }

    /// The command a key runs on the grid.
    fn command(map: &Keymap, key: &str) -> String {
        let mut context = KeyContext::default();
        context.add(CONTEXT);
        context.add(GRID);
        let typed = [Keystroke::parse(key.to_owned().leak()).unwrap()];
        let (found, _) = map.bindings_for_input(&typed, &[context]);
        let name = found.first().map_or("", |b| b.action().name());
        name.rsplit("::").next().unwrap_or_default().to_owned()
    }

    #[gpui::test]
    fn ctrl_and_a_digit_go_by_the_digit_on_a_french_keyboard(cx: &mut TestAppContext) {
        let us = on(cx, std::array::from_fn(|d| &"0123456789"[d..=d]));
        let french = on(cx, FRENCH);
        for d in [0, 1, 2, 3, 4, 5, 7, 8, 9] {
            let there = command(&us, &format!("ctrl-{d}"));
            assert_eq!(
                command(&french, &format!("ctrl-{}", FRENCH[d])),
                there,
                "{d}"
            );
        }
        assert_eq!(command(&french, "ctrl-&"), "FormatCells");
        // With Shift, Windows reports what the key types.
        for (us_key, d) in [("ctrl-!", 1), ("ctrl-%", 5), ("ctrl-*", 8), ("ctrl-&", 7)] {
            assert_eq!(
                command(&french, &format!("ctrl-{d}")),
                command(&us, us_key),
                "{d}"
            );
        }
        for key in [
            "ctrl--",
            "ctrl-b",
            "ctrl-+",
            "ctrl-*",
            "ctrl-;",
            "f4",
            "ctrl-alt-l",
        ] {
            assert_eq!(command(&french, key), command(&us, key), "{key}");
        }
    }
}
