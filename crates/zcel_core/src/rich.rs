//! Rich text: a text cell's value written in runs, each in a font of its
//! own (name, size, bold, italic, underline, strike, colour, raised or
//! lowered), as spreadsheet files keep it. A run with no font of its own
//! takes the cell's.

use crate::style::{CellStyle, Color, DefaultFont, FontFamily, FontSize, Underline};

/// Whether a run sits on the line, above it or below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VertAlign {
    #[default]
    Baseline,
    Superscript,
    Subscript,
}

impl VertAlign {
    /// As a file's `vertAlign` names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Superscript => "superscript",
            Self::Subscript => "subscript",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "baseline" => Self::Baseline,
            "superscript" => Self::Superscript,
            "subscript" => Self::Subscript,
            _ => return None,
        })
    }
}

/// A run's own font: what it sets, the rest being the cell's.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunFont {
    pub family: Option<FontFamily>,
    pub size: Option<FontSize>,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strikethrough: bool,
    /// `None` is the cell's text colour.
    pub color: Option<Color>,
    pub vert_align: VertAlign,
    /// Font settings a file gave the run that zcel does not model
    /// (`family`, `charset`, `scheme`, `outline`, `shadow`, `condense`,
    /// `extend`, or a colour it could not read), as written, so a save
    /// writes them back.
    pub file_extras: String,
}

/// One run of text and its font; `None` takes the cell's font.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextRun {
    pub text: String,
    pub font: Option<RunFont>,
}

/// A text value in runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichText {
    pub runs: Vec<TextRun>,
    /// Phonetic guides (`<rPh>` and `<phoneticPr>`) as a file wrote them,
    /// kept for a save; zcel does not show them.
    pub phonetic: String,
}

impl RichText {
    /// The text of every run, joined.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// Whether the runs say nothing a plain string would not: one run (or
    /// none) with no font of its own, and no phonetic guides.
    pub fn is_plain(&self) -> bool {
        self.phonetic.is_empty()
            && self.runs.len() <= 1
            && self.runs.iter().all(|r| r.font.is_none())
    }

    /// Whether a run can make the text's line taller than its cell's font
    /// does: one with a size of its own, or raised or lowered.
    pub fn has_tall_runs(&self) -> bool {
        self.runs.iter().any(|run| {
            run.font
                .as_ref()
                .is_some_and(|f| f.size.is_some() || f.vert_align != VertAlign::Baseline)
        })
    }

    /// The runs with byte ranges into [`RichText::text`].
    pub fn spans(&self) -> Vec<(std::ops::Range<usize>, Option<&RunFont>)> {
        let mut at = 0;
        self.runs
            .iter()
            .map(|r| {
                let range = at..at + r.text.len();
                at = range.end;
                (range, r.font.as_ref())
            })
            .collect()
    }
}

impl RunFont {
    /// The font of a cell drawn in `style`, as a run's: its family and
    /// size, or `default`'s where it has none, its emphasis and colour.
    pub fn of_cell(style: &CellStyle, default: &DefaultFont) -> Self {
        Self {
            family: Some(style.font_family.unwrap_or(default.family)),
            size: Some(style.font_size.unwrap_or(default.size)),
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strikethrough: style.strikethrough,
            color: style.font_color,
            vert_align: VertAlign::Baseline,
            file_extras: String::new(),
        }
    }

    /// The cell's `style` with this run's font over it: the family, size,
    /// emphasis and colour the run's text is drawn in.
    pub fn over(&self, style: &CellStyle) -> CellStyle {
        let mut s = *style;
        if self.family.is_some() {
            s.font_family = self.family;
        }
        if self.size.is_some() {
            s.font_size = self.size;
        }
        s.bold = self.bold;
        s.italic = self.italic;
        s.underline = self.underline;
        s.strikethrough = self.strikethrough;
        if self.color.is_some() {
            s.font_color = self.color;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_join_and_know_their_spans() {
        let rich = RichText {
            runs: vec![
                TextRun {
                    text: "H".into(),
                    font: None,
                },
                TextRun {
                    text: "2".into(),
                    font: Some(RunFont {
                        vert_align: VertAlign::Subscript,
                        ..RunFont::default()
                    }),
                },
                TextRun {
                    text: "O".into(),
                    font: None,
                },
            ],
            phonetic: String::new(),
        };
        assert_eq!(rich.text(), "H2O");
        assert!(!rich.is_plain());
        let spans = rich.spans();
        assert_eq!(spans[1].0, 1..2);
        assert_eq!(spans[1].1.unwrap().vert_align, VertAlign::Subscript);
        let bold = RunFont {
            bold: true,
            color: Some(Color::rgb(0xFF0000)),
            ..RunFont::default()
        };
        let s = bold.over(&CellStyle::default());
        assert!(s.bold);
        assert_eq!(s.font_color, Some(Color::rgb(0xFF0000)));
    }
}
