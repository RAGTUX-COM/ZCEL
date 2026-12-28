//! Rich text in the grid: editing a text cell's characters in fonts of
//! their own, and committing them into the cell's runs as Excel does.
//! Copies, fills and moves carry a cell's runs; typing over the cell, as
//! in Excel, leaves plain text.

use zcel_core::{
    CellInput, CellValue, Color, FontFamily, FontSize, RunFont, StylePatch, TextBuffer, VertAlign,
};

use super::{Editor, GridState};

impl GridState {
    /// The cell's own font, as a run's: what a run without a font of its
    /// own is drawn in.
    fn cell_run_font(&self) -> RunFont {
        RunFont::of_cell(&self.own_style(self.active), &self.book.default_font())
    }

    /// The entry in progress, when its characters can take fonts of their
    /// own: text, not a formula.
    fn text_entry(&self) -> Option<&Editor> {
        self.editor.as_ref().filter(|e| !e.is_formula())
    }

    /// The font typing in the entry of text in progress takes, or with
    /// characters selected the first one's: what the ribbon shows and
    /// a font command starts from while text is edited.
    pub fn entry_font(&self) -> Option<RunFont> {
        let e = self.text_entry()?;
        Some(
            e.buffer
                .typing_font()
                .unwrap_or_else(|| self.cell_run_font()),
        )
    }

    /// Changes the font of the entry's selected characters with `f`, or
    /// with none selected the font typing takes, when an entry of text is
    /// in progress, as Excel's font commands do while a cell is edited.
    /// Returns whether it did; a formula's entry is left to format the
    /// cell.
    pub fn restyle_entry(&mut self, f: impl Fn(&mut RunFont)) -> bool {
        if self.text_entry().is_none() {
            return false;
        }
        let base = self.cell_run_font();
        let Some(e) = &mut self.editor else {
            return false;
        };
        e.buffer.restyle(|font| {
            let mut font = font.cloned().unwrap_or_else(|| base.clone());
            f(&mut font);
            Some(font)
        });
        e.point = None;
        true
    }

    /// Insert > Symbol: puts `c` at the caret of the entry, in `family` if
    /// one is chosen; what is typed next has the font from before. With no
    /// entry in progress the cell is edited, as Excel does it, with the
    /// caret at the end of what it holds. A formula has one font, and takes
    /// the character alone. Says whether it was put in: a locked cell takes
    /// none.
    pub fn insert_symbol(&mut self, c: char, family: Option<FontFamily>) -> bool {
        if self.editor.is_none() {
            self.begin_edit();
        }
        let before = self.entry_font();
        let Some(e) = &mut self.editor else {
            return false;
        };
        e.buffer.insert(&c.to_string());
        e.point = None;
        let end = e.buffer.cursor();
        if let (Some(family), Some(before)) = (family, before) {
            e.buffer.select(end - c.len_utf8()..end);
            self.restyle_entry(|f| f.family = Some(family));
            if let Some(e) = &mut self.editor {
                e.buffer.move_to(end, false);
            }
            self.restyle_entry(|f| *f = before.clone());
        }
        true
    }

    /// Format Cells' Font tab while text is edited: puts the font
    /// attributes `patch` sets, and `script` when given, on the selected
    /// characters, or with none selected on what typing takes.
    pub fn format_entry_characters(
        &mut self,
        patch: &StylePatch,
        script: Option<VertAlign>,
    ) -> bool {
        let default = self.book.default_font();
        let (family, size) = (default.family, default.size);
        self.restyle_entry(|f| {
            if let Some(v) = patch.font_family {
                f.family = Some(v.unwrap_or(family));
            }
            if let Some(v) = patch.font_size {
                f.size = Some(v.unwrap_or(size));
            }
            if let Some(v) = patch.bold {
                f.bold = v;
            }
            if let Some(v) = patch.italic {
                f.italic = v;
            }
            if let Some(v) = patch.underline {
                f.underline = v;
            }
            if let Some(v) = patch.strikethrough {
                f.strikethrough = v;
            }
            if let Some(v) = patch.font_color {
                f.color = v;
            }
            if let Some(v) = script {
                f.vert_align = v;
            }
        })
    }

    /// The buffer that edits the active cell's `text`: in the cell's runs
    /// when it holds rich text, the `'` that keeps it text in its first
    /// run's font.
    pub(super) fn edit_buffer(&self, text: &str) -> TextBuffer {
        let Some(rich) = self.book.rich_text(self.sheet, self.active) else {
            return TextBuffer::new(text);
        };
        let plain = rich.text();
        if text == plain {
            return TextBuffer::rich(rich);
        }
        if text.strip_prefix('\'') == Some(plain.as_str()) {
            let mut rich = rich.clone();
            if let Some(first) = rich.runs.iter_mut().find(|r| !r.text.is_empty()) {
                first.text.insert(0, '\'');
            }
            return TextBuffer::rich(&rich);
        }
        TextBuffer::new(text)
    }

    /// What committing `text`, the entry in progress, puts in the active
    /// cell when the entry carries runs, and the font the cell takes.
    /// As in Excel (asked through `Characters(start, len).Font`), the cell
    /// takes its first character's font and the runs keep fonts of their
    /// own only where they differ from it, so runs all in one font leave
    /// plain text in that font; an entry that is not text (a number, a
    /// date) keeps no runs and takes its first character's font. `None`
    /// for a formula or an entry without runs, typed as it is.
    pub(super) fn rich_commit(&self, text: &str) -> Option<(CellInput, StylePatch)> {
        let e = self.text_entry()?;
        let mut rich = e.buffer.rich_text()?;
        let base = self.cell_run_font();
        // Every run in a whole font: what it sets, the cell's the rest.
        for run in &mut rich.runs {
            let font = run.font.get_or_insert_with(|| base.clone());
            font.family = font.family.or(base.family);
            font.size = font.size.or(base.size);
            font.color = font.color.or(base.color);
        }
        // The `'` that keeps the entry text is not part of it. In a cell
        // formatted as Text nobody typed it.
        if e.buffer.text().starts_with('\'')
            && text.starts_with('\'')
            && let Some(first) = rich.runs.iter_mut().find(|r| !r.text.is_empty())
        {
            first.text.remove(0);
        }
        rich.runs.retain(|r| !r.text.is_empty());
        let first = rich.runs.first()?.font.clone()?;
        let patch = font_patch(&base, &first, self.book.default_font().size);
        let value = rich.text();
        let is_text = matches!(
            CellValue::parse_input(text),
            Some(CellValue::Text(t)) if t == value
        );
        if !is_text {
            return Some((CellInput::Typed(text.to_owned()), patch));
        }
        // Runs in the cell's new font take it; a raised or lowered first
        // run keeps its own, which a cell's font cannot hold in zcel.
        if first.vert_align == VertAlign::Baseline {
            for run in &mut rich.runs {
                if run.font.as_ref().is_some_and(|f| same_font(f, &first)) {
                    run.font = None;
                }
            }
        }
        rich.runs.dedup_by(|next, prev| {
            if next.font == prev.font {
                prev.text.push_str(&next.text);
                true
            } else {
                false
            }
        });
        // Guides stay only on the text they were written for.
        if let Some(now) = self.book.rich_text(self.sheet, self.active)
            && now.text() == value
        {
            rich.phonetic.clone_from(&now.phonetic);
        }
        let input = if rich.is_plain() {
            CellInput::Typed(text.to_owned())
        } else {
            CellInput::Rich(rich)
        };
        Some((input, patch))
    }
}

/// A run's colour as it is drawn: the theme's first text colour, which
/// Excel writes in every run of the default font, is the automatic one.
fn text_color(color: Option<Color>) -> Option<Color> {
    color.filter(|c| c.theme() != Some((1, 0.)))
}

/// Whether two whole fonts draw alike: what a file kept of them that
/// zcel does not model aside.
fn same_font(a: &RunFont, b: &RunFont) -> bool {
    let drawn = |f: &RunFont| RunFont {
        file_extras: String::new(),
        color: text_color(f.color),
        ..f.clone()
    };
    drawn(a) == drawn(b)
}

/// The cell format that gives a cell in the font `from` the font `to`:
/// the family, size, emphasis and colour that differ. A size of the
/// book's `default_size` is no size of the cell's own.
fn font_patch(from: &RunFont, to: &RunFont, default_size: FontSize) -> StylePatch {
    let mut p = StylePatch::default();
    if from.family != to.family {
        p.font_family = Some(to.family);
    }
    if from.size != to.size {
        p.font_size = Some(to.size.filter(|s| *s != default_size));
    }
    if from.bold != to.bold {
        p.bold = Some(to.bold);
    }
    if from.italic != to.italic {
        p.italic = Some(to.italic);
    }
    if from.underline != to.underline {
        p.underline = Some(to.underline);
    }
    if from.strikethrough != to.strikethrough {
        p.strikethrough = Some(to.strikethrough);
    }
    if text_color(from.color) != text_color(to.color) {
        p.font_color = Some(to.color);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::super::styling::FontToggle;
    use super::super::tests::state;
    use super::super::{EditKind, GridState};
    use zcel_core::{
        Book, CellRef, Color, FontFamily, FontSize, RichText, RunFont, TextRun, VertAlign,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn runs() -> RichText {
        RichText {
            runs: vec![
                TextRun {
                    text: "big".into(),
                    font: Some(RunFont {
                        bold: true,
                        ..RunFont::default()
                    }),
                },
                TextRun {
                    text: " deal".into(),
                    font: None,
                },
            ],
            phonetic: String::new(),
        }
    }

    fn with_runs() -> GridState {
        let mut s = state();
        let sheet = s.sheet();
        s.book.load_rich(sheet, at("A1"), &runs());
        s
    }

    fn rich(s: &GridState, cell: &str) -> Option<RichText> {
        s.book.rich_text(s.sheet(), at(cell)).cloned()
    }

    #[test]
    fn copy_paste_and_fill_carry_runs_and_undo_takes_them_away() {
        let mut s = with_runs();
        s.select(at("A1"), false);
        s.copy(false);
        s.select(at("C3"), false);
        s.paste(None);
        assert_eq!(rich(&s, "C3"), Some(runs()));
        s.undo();
        assert_eq!(rich(&s, "C3"), None);
        assert_eq!(s.input(at("C3")), None);
        // Paste Values leaves the text without its runs.
        s.select(at("A1"), false);
        s.copy(false);
        s.select(at("C3"), false);
        let _ = s.try_paste_from(s.clip.clone(), None, &super::super::PasteSpecial::values());
        assert_eq!(s.display(at("C3")).as_deref(), Some("big deal"));
        assert_eq!(rich(&s, "C3"), None);
        // Fill down copies the runs.
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        s.fill_down();
        assert_eq!(rich(&s, "A3"), Some(runs()));
        s.undo();
        assert_eq!(rich(&s, "A3"), None);
    }

    #[test]
    fn typing_over_rich_text_leaves_plain_text() {
        let mut s = with_runs();
        s.select(at("A1"), false);
        s.type_text("plain");
        s.confirm(true);
        assert_eq!(rich(&s, "A1"), None);
        s.undo();
        assert_eq!(rich(&s, "A1"), Some(runs()));
        // Cutting moves the runs with the cell.
        s.select(at("A1"), false);
        s.copy(true);
        s.select(at("B5"), false);
        s.paste(None);
        assert_eq!(rich(&s, "B5"), Some(runs()));
        assert_eq!(rich(&s, "A1"), None);
    }

    /// The runs of a cell as text and whether each is bold.
    fn bolds(s: &GridState, cell: &str) -> Vec<(String, bool)> {
        let style = s.book.style_at(s.sheet(), at(cell));
        rich(s, cell)
            .unwrap()
            .runs
            .into_iter()
            .map(|r| {
                let bold = r.font.map_or(style.bold, |f| f.bold);
                (r.text, bold)
            })
            .collect()
    }

    fn pairs(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(t, b)| ((*t).to_owned(), *b)).collect()
    }

    #[test]
    fn a_symbol_goes_at_the_caret_in_its_font() {
        let mut s = GridState::new(Book::new());
        // As Excel does: the cell is edited, and the symbol goes at its end.
        s.type_text("abc");
        assert!(s.commit());
        s.select(at("A1"), false);
        let depth = s.undo.len();
        assert!(s.insert_symbol('\u{20AC}', None));
        let e = s.editor().unwrap();
        assert_eq!((e.buffer.text(), e.kind), ("abc\u{20AC}", EditKind::Edit));
        assert!(!e.buffer.is_rich());
        let wingdings = FontFamily::named("Wingdings");
        assert!(s.insert_symbol('\u{FC}', Some(wingdings)));
        s.type_text("d");
        assert!(s.commit());
        assert_eq!(s.undo.len(), depth + 1);
        let rich = s.book.rich_text(s.sheet, at("A1")).unwrap();
        let runs: Vec<_> = rich
            .runs
            .iter()
            .map(|r| {
                let family = r.font.as_ref().and_then(|f| f.family);
                (r.text.as_str(), family == Some(wingdings))
            })
            .collect();
        assert_eq!(
            runs,
            [("abc\u{20AC}", false), ("\u{FC}", true), ("d", false)]
        );
        // In a formula, the character alone.
        s.select(at("B1"), false);
        s.type_text("=\"");
        assert!(s.insert_symbol('\u{FC}', Some(wingdings)));
        s.type_text("\"");
        assert!(s.commit());
        assert_eq!(s.input(at("B1")).as_deref(), Some("=\"\u{FC}\""));
    }

    #[test]
    fn bold_while_editing_applies_to_the_selected_characters_as_one_undo_step() {
        let mut s = state();
        s.select(at("A1"), false);
        s.type_text("Hello world");
        s.confirm(true);
        s.select(at("A1"), false);
        s.begin_edit();
        s.edit_text(|b| b.select(0..5));
        s.toggle_font(FontToggle::Bold);
        assert!(s.editor().is_some(), "the entry stays open");
        assert!(s.entry_font().unwrap().bold);
        s.confirm(true);
        // As Excel stores it: the cell takes the first character's font
        // (bold) and " world" keeps a font of its own.
        assert!(s.book.style_at(s.sheet(), at("A1")).bold);
        assert_eq!(
            bolds(&s, "A1"),
            pairs(&[("Hello", true), (" world", false)])
        );
        s.undo();
        assert_eq!(rich(&s, "A1"), None);
        assert!(!s.book.style_at(s.sheet(), at("A1")).bold);
        assert_eq!(s.input(at("A1")).as_deref(), Some("Hello world"));
    }

    #[test]
    fn editing_a_rich_cell_keeps_its_runs_around_the_edit() {
        let mut s = with_runs();
        s.select(at("A1"), false);
        s.begin_edit();
        // "big| deal": typing at the end of the bold run continues it.
        s.edit_text(|b| b.move_to(3, false));
        s.type_text("ger");
        s.edit_text(|b| b.move_to_edge(true, false));
        s.type_text("s");
        s.confirm(true);
        assert_eq!(
            bolds(&s, "A1"),
            pairs(&[("bigger", true), (" deals", false)])
        );
        // Committing it unchanged changes nothing.
        let before = s.undo_len();
        s.select(at("A1"), false);
        s.begin_edit();
        s.confirm(true);
        assert_eq!(s.undo_len(), before);
    }

    #[test]
    fn runs_all_in_one_font_leave_plain_text_in_that_cell_format() {
        let mut s = with_runs();
        s.select(at("A1"), false);
        s.begin_edit();
        s.edit_text(|b| b.select(3..8));
        s.toggle_font(FontToggle::Bold);
        s.confirm(true);
        assert_eq!(rich(&s, "A1"), None);
        assert!(s.book.style_at(s.sheet(), at("A1")).bold);
        assert_eq!(s.display(at("A1")).as_deref(), Some("big deal"));
        // And unbolding all of it leaves a plain cell again.
        s.select(at("A1"), false);
        s.begin_edit();
        s.edit_text(zcel_core::TextBuffer::select_all);
        s.toggle_font(FontToggle::Bold);
        s.confirm(true);
        assert_eq!(rich(&s, "A1"), None);
        assert!(!s.book.style_at(s.sheet(), at("A1")).bold);
    }

    #[test]
    fn fonts_sizes_colours_and_scripts_go_to_the_selected_characters() {
        let mut s = state();
        s.select(at("B2"), false);
        s.type_text("E = mc2 red");
        s.edit_text(|b| b.select(6..7));
        assert!(s.restyle_entry(|f| f.vert_align = VertAlign::Superscript));
        s.edit_text(|b| b.select(8..11));
        s.set_font_family(Some(FontFamily::named("Arial")));
        s.set_font_size(Some(FontSize::from_points(14.)));
        s.set_font_color(Some(Color::rgb(0xFF0000)));
        s.toggle_font(FontToggle::Italic);
        s.toggle_font(FontToggle::Underline);
        s.toggle_font(FontToggle::Strikethrough);
        s.confirm(true);
        let r = rich(&s, "B2").unwrap();
        let texts: Vec<&str> = r.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["E = mc", "2", " ", "red"]);
        assert_eq!(r.runs[0].font, None, "the cell's font");
        assert_eq!(r.runs[2].font, None);
        let two = r.runs[1].font.as_ref().unwrap();
        assert_eq!(two.vert_align, VertAlign::Superscript);
        let red = r.runs[3].font.as_ref().unwrap();
        assert_eq!(red.family, Some(FontFamily::named("Arial")));
        assert_eq!(red.size, Some(FontSize::from_points(14.)));
        assert_eq!(red.color, Some(Color::rgb(0xFF0000)));
        assert!(red.italic && red.strikethrough);
        assert_eq!(red.underline, zcel_core::Underline::Single);
        // The cell itself kept the book's font.
        let style = s.book.style_at(s.sheet(), at("B2"));
        assert_eq!((style.font_family, style.font_size), (None, None));
    }

    #[test]
    fn a_number_keeps_no_runs_and_takes_its_first_characters_font() {
        let mut s = state();
        s.select(at("A6"), false);
        s.type_text("123");
        s.edit_text(|b| b.select(0..1));
        s.toggle_font(FontToggle::Bold);
        s.confirm(true);
        // Excel's Characters(1, 1).Font.Bold on 123 bolds the cell.
        assert_eq!(rich(&s, "A6"), None);
        assert!(s.book.style_at(s.sheet(), at("A6")).bold);
        assert_eq!(s.display(at("A6")).as_deref(), Some("123"));
        // A formula's entry is not given runs: Bold commits it and bolds
        // the cell, as before.
        s.select(at("A7"), false);
        s.type_text("=1+1");
        s.toggle_font(FontToggle::Bold);
        assert!(s.editor().is_none());
        assert!(s.book.style_at(s.sheet(), at("A7")).bold);
    }

    #[test]
    fn text_kept_as_text_by_an_apostrophe_keeps_its_runs() {
        let mut s = state();
        s.select(at("A1"), false);
        s.type_text("'12");
        s.edit_text(|b| b.select(1..2));
        s.toggle_font(FontToggle::Bold);
        s.confirm(true);
        assert_eq!(bolds(&s, "A1"), pairs(&[("1", true), ("2", false)]));
        assert_eq!(s.input(at("A1")).as_deref(), Some("'12"));
        // Editing it again shows the apostrophe, in the first run's font.
        s.select(at("A1"), false);
        s.begin_edit();
        let e = s.editor().unwrap();
        assert_eq!(e.buffer.text(), "'12");
        assert_eq!(e.buffer.spans().len(), 2);
    }

    /// How a character of a cell is drawn: what Excel's
    /// `Characters(i, 1).Font` reads of it, colours by their RGB and the
    /// theme's text colour as automatic.
    #[derive(Debug, PartialEq)]
    struct Look {
        c: char,
        family: String,
        points: f32,
        bold: bool,
        italic: bool,
        underline: zcel_core::Underline,
        strike: bool,
        color: Option<u32>,
        script: VertAlign,
    }

    /// Whether a cell holds runs, and how each of its characters is drawn.
    fn looks(book: &zcel_core::Book, cell: CellRef) -> (bool, Vec<Look>) {
        let sheet = book.first_sheet();
        let style = book.style_at(sheet, cell);
        let default = book.default_font();
        let text = book.display(sheet, cell).unwrap_or_default();
        let rich = book.rich_text(sheet, cell);
        let runs = rich.map_or_else(
            || vec![(text.clone(), None)],
            |r| {
                r.runs
                    .iter()
                    .map(|r| (r.text.clone(), r.font.as_ref()))
                    .collect()
            },
        );
        let mut out = Vec::new();
        for (text, font) in runs {
            let drawn = font.map_or(style, |f| f.over(&style));
            for c in text.chars() {
                out.push(Look {
                    c,
                    family: drawn
                        .font_family
                        .unwrap_or(default.family)
                        .name()
                        .to_owned(),
                    points: default.points_of(drawn.font_size),
                    bold: drawn.bold,
                    italic: drawn.italic,
                    underline: drawn.underline,
                    strike: drawn.strikethrough,
                    color: drawn
                        .font_color
                        .filter(|c| c.theme() != Some((1, 0.)))
                        .map(Color::to_rgb),
                    script: font.map_or(VertAlign::Baseline, |f| f.vert_align),
                });
            }
        }
        (rich.is_some(), out)
    }

    type Edit = fn(&mut GridState);

    /// The edits Excel made to column B of `rich-edit.xlsx`, as a person
    /// makes them in zcel's cell editor, row by row.
    const EXCEL_EDITS: [Edit; 11] = [
        |s| {
            s.edit_text(|b| b.select(0..5));
            s.toggle_font(FontToggle::Bold);
        },
        |s| {
            s.edit_text(|b| b.select(0..5));
            s.toggle_font(FontToggle::Bold);
        },
        |s| {
            s.edit_text(|b| b.select(6..7));
            s.format_entry_characters(
                &zcel_core::StylePatch::default(),
                Some(VertAlign::Superscript),
            );
            s.edit_text(|b| b.select(8..11));
            s.set_font_family(Some(FontFamily::named("Arial")));
            s.set_font_size(Some(FontSize::from_points(14.)));
            s.set_font_color(Some(Color::rgb(0xFF0000)));
            s.toggle_font(FontToggle::Italic);
            s.toggle_font(FontToggle::Underline);
            s.toggle_font(FontToggle::Strikethrough);
        },
        |s| {
            s.edit_text(zcel_core::TextBuffer::select_all);
            s.toggle_font(FontToggle::Bold);
        },
        |s| {
            s.edit_text(|b| {
                b.move_to(2, false);
                b.insert("XY");
                b.move_to(7, false);
                b.insert("!");
            });
        },
        |s| {
            s.edit_text(|b| b.select(0..5));
            s.toggle_font(FontToggle::Bold);
        },
        |s| {
            s.edit_text(|b| b.select(0..1));
            s.toggle_font(FontToggle::Bold);
        },
        |s| {
            s.edit_text(|b| b.select(1..2));
            s.format_entry_characters(
                &zcel_core::StylePatch::default(),
                Some(VertAlign::Subscript),
            );
        },
        |s| {
            s.edit_text(|b| {
                b.select(0..5);
                b.insert("Bye");
            })
        },
        |s| {
            s.edit_text(|b| b.select(6..11));
            s.set_font_size(Some(FontSize::from_points(16.)));
            s.set_font_color(Some(Color::rgb(0x0070C0)));
        },
        |s| {
            s.edit_text(|b| {
                b.move_to(0, false);
                b.insert(">");
            })
        },
    ];

    /// Excel formatted, typed into and replaced characters of the cells
    /// in column A of `rich-edit.xlsx` through `Characters(start,
    /// length)`, leaving column B. Made in zcel's cell editor, the same
    /// edits leave each character of A in the font Excel gave it in B,
    /// the cell plain where Excel's is plain, and they stay so through a
    /// save and a load.
    #[test]
    fn characters_edited_in_the_cell_take_the_fonts_excel_gives_them() {
        let (source, excel, s) = edited_as_excel_edited();
        for row in 0..EXCEL_EDITS.len() as u32 {
            assert_eq!(
                looks(&s.book, CellRef::new(row, 0)),
                looks(&excel, CellRef::new(row, 1)),
                "row {}",
                row + 1
            );
        }
        let folder = tempfile::tempdir().unwrap();
        let out = folder.path().join("Book.xlsx");
        for into in [None, Some(source.as_path())] {
            zcel_io::save_as(&s.book, s.sheet(), &out, into).unwrap();
            let back = zcel_io::load(&out).unwrap().book;
            for row in 0..EXCEL_EDITS.len() as u32 {
                assert_eq!(
                    looks(&back, CellRef::new(row, 0)),
                    looks(&excel, CellRef::new(row, 1)),
                    "row {} saved",
                    row + 1
                );
            }
        }
    }

    /// `rich-edit.xlsx`, Excel's book, and zcel with Excel's edits of
    /// column B made to column A in the cell editor.
    fn edited_as_excel_edited() -> (std::path::PathBuf, zcel_core::Book, GridState) {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/rich-edit.xlsx");
        let excel = zcel_io::load(&source).unwrap().book;
        let mut s = GridState::new(excel.clone());
        for (row, edit) in EXCEL_EDITS.iter().enumerate() {
            s.select(CellRef::new(row as u32, 0), false);
            s.begin_edit();
            edit(&mut s);
            s.confirm(true);
        }
        (source, excel, s)
    }

    /// Writes zcel's saves of the cell editor's edits above, written
    /// afresh and into Excel's file, into `ZCEL_ORACLE_DIR/zcel`, for
    /// `tools/oracle/windows/open-check.ps1`.
    #[test]
    #[ignore = "writes files under ZCEL_ORACLE_DIR"]
    fn write_rich_edit_files_for_excel() {
        let dir = std::path::PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").unwrap()).join("zcel");
        std::fs::create_dir_all(&dir).unwrap();
        let (source, _, s) = edited_as_excel_edited();
        // Written afresh: not into an earlier run's file.
        let fresh = dir.join("rich-edited.xlsx");
        let _ = std::fs::remove_file(&fresh);
        zcel_io::save_as(&s.book, s.sheet(), &fresh, None).unwrap();
        zcel_io::save_as(
            &s.book,
            s.sheet(),
            &dir.join("rich-edited-over.xlsx"),
            Some(&source),
        )
        .unwrap();
    }
}
