//! The colours of a book being written, which the writer can only put
//! down by value. A colour that names the theme is given to the writer
//! as a value that stands for it, its own where nothing else in the book
//! is written with that value, and the finished package names the theme
//! in that value's place (`package::with_theme_colors`). So two theme
//! colours that show the same, and a theme colour and the same colour by
//! value, each come back as the book had them.

use std::collections::{HashMap, HashSet};

use zcel_core::{CellStyle, Color, ConditionalRule, StylePatch};

#[derive(Debug, Default)]
pub(crate) struct ColorMarks {
    /// What each value given to the writer stands for, where that is not
    /// the value itself.
    stands: HashMap<u32, Color>,
    /// The value each colour was given to the writer as.
    given: HashMap<Color, u32>,
    /// The values that stand for themselves.
    plain: HashSet<u32>,
}

impl ColorMarks {
    /// `color` as the writer is given it: a colour by value.
    pub(crate) fn mark(&mut self, color: Color) -> Color {
        if let Some(value) = self.given.get(&color) {
            return Color::rgb(*value);
        }
        let mut value = color.to_rgb();
        if color.theme().is_none() && !self.stands.contains_key(&value) {
            self.plain.insert(value);
            self.given.insert(color, value);
            return color;
        }
        // Another colour is written with this value: the next free one,
        // far from it, so that a value met later is unlikely to be it.
        // The steps visit every value before any twice.
        while self.plain.contains(&value) || self.stands.contains_key(&value) {
            value = (value.wrapping_mul(5).wrapping_add(0x9E_3779)) & 0xff_ffff;
        }
        self.stands.insert(value, color);
        self.given.insert(color, value);
        Color::rgb(value)
    }

    /// `style` with its colours as the writer is given them. Its gradient
    /// is not the writer's to write, and stays.
    pub(crate) fn style(&mut self, style: &CellStyle) -> CellStyle {
        let mut style = *style;
        style.map_colors(&mut |c| self.mark(c));
        style
    }

    /// `patch` with its colours as the writer is given them.
    pub(crate) fn patch(&mut self, patch: &StylePatch) -> StylePatch {
        let mut patch = *patch;
        patch.map_colors(&mut |c| self.mark(c));
        patch
    }

    /// `rule` with the colours of its format, its scale and its bars as
    /// the writer is given them.
    pub(crate) fn rule(&mut self, rule: &ConditionalRule) -> ConditionalRule {
        let mut rule = rule.clone();
        rule.format = self.patch(&rule.format);
        rule.rule.map_colors(&mut |c| self.mark(c));
        rule
    }

    /// What each value that does not stand for itself stands for.
    pub(crate) fn stands(&self) -> &HashMap<u32, Color> {
        &self.stands
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_that_show_the_same_are_written_apart() {
        let mut marks = ColorMarks::default();
        let text = Color::themed(1, 0., 0x000000);
        let darker = Color::themed(1, -0.5, 0x000000);
        let black = Color::rgb(0x000000);
        // The first keeps its value; the others are given values of
        // their own, the same each time.
        let written = [text, darker, black].map(|c| marks.mark(c));
        assert_eq!(written[0], Color::rgb(0));
        assert_ne!(written[1], written[0]);
        assert_ne!(written[2], written[0]);
        assert_ne!(written[2], written[1]);
        assert_eq!([text, darker, black].map(|c| marks.mark(c)), written);
        for (written, color) in written.into_iter().zip([text, darker, black]) {
            assert_eq!(marks.stands()[&written.to_rgb()], color);
        }
        // A colour nothing else shows as is written as itself, and a
        // colour by value met first keeps its value.
        let red = Color::rgb(0xFF0000);
        assert_eq!(marks.mark(red), red);
        assert!(!marks.stands().contains_key(&0xFF0000));
        let accent = Color::themed(5, 0., 0xFF0000);
        assert_ne!(marks.mark(accent), red);
        assert_eq!(marks.mark(red), red);
    }

    #[test]
    fn a_value_met_after_it_was_taken_is_given_another() {
        let mut marks = ColorMarks::default();
        let (text, darker) = (Color::themed(1, 0., 0), Color::themed(1, -0.5, 0));
        marks.mark(text);
        let taken = marks.mark(darker);
        // A colour by value that is the value standing for `darker`.
        let written = marks.mark(taken);
        assert_ne!(written, taken);
        assert_eq!(marks.stands()[&written.to_rgb()], taken);
        assert_eq!(marks.stands()[&taken.to_rgb()], darker);
    }
}
