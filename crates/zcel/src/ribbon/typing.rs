//! What is typed into the ribbon's boxes: the Font box completes a
//! font's name as Excel's does, and the Font Size box takes the sizes
//! Excel takes.

/// The font the Font box completes `typed` to: the first of `names`
/// (which are in the list's order) that begins with it, whatever the
/// case. Nothing typed completes to nothing.
pub fn complete<'a>(typed: &str, names: &'a [String]) -> Option<&'a str> {
    if typed.is_empty() {
        return None;
    }
    let typed = typed.to_lowercase();
    names
        .iter()
        .map(String::as_str)
        .find(|name| name.to_lowercase().starts_with(&typed))
}

/// The font named as typed, in the list's own spelling if it is there:
/// "arial" is Arial. A name the list lacks is kept as typed, as Excel
/// keeps it (the cell then draws in a fallback).
pub fn font_named<'a>(typed: &'a str, names: &'a [String]) -> &'a str {
    names
        .iter()
        .map(String::as_str)
        .find(|name| name.eq_ignore_ascii_case(typed))
        .unwrap_or(typed)
}

/// The size in points typed into the Font Size box: Excel takes 1 to
/// 409 in steps of a half, and refuses the rest.
pub fn font_size(typed: &str) -> Option<f32> {
    let points: f32 = typed.trim().replace(',', ".").parse().ok()?;
    let halves = points * 2.;
    ((1. ..=409.).contains(&points) && halves == halves.round()).then_some(points)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["Arial", "Arial Narrow", "Calibri", "Cambria", "Verdana"]
            .map(String::from)
            .to_vec()
    }

    #[test]
    fn a_fonts_name_is_completed_from_its_first_letters() {
        let names = names();
        assert_eq!(complete("a", &names), Some("Arial"));
        assert_eq!(complete("ARIAL n", &names), Some("Arial Narrow"));
        assert_eq!(complete("ca", &names), Some("Calibri"));
        assert_eq!(complete("cam", &names), Some("Cambria"));
        assert_eq!(complete("x", &names), None);
        assert_eq!(complete("", &names), None);
    }

    #[test]
    fn a_typed_font_takes_the_lists_spelling_or_stays_as_typed() {
        let names = names();
        assert_eq!(font_named("verdana", &names), "Verdana");
        assert_eq!(font_named("Comic Neue", &names), "Comic Neue");
    }

    #[test]
    fn sizes_are_1_to_409_in_halves() {
        assert_eq!(font_size("13"), Some(13.));
        assert_eq!(font_size(" 10.5 "), Some(10.5));
        assert_eq!(font_size("10,5"), Some(10.5));
        assert_eq!(font_size("409"), Some(409.));
        assert_eq!(font_size("0.5"), None);
        assert_eq!(font_size("410"), None);
        assert_eq!(font_size("10.3"), None);
        assert_eq!(font_size("big"), None);
    }
}
