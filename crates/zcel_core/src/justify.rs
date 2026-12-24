//! Fill > Justify: the text down a column joined and broken again into
//! lines no wider than the selection, one line to a cell, as Excel's
//! `Range.Justify` does it.
//!
//! The rules were read from Excel over COM: the cells of a run are
//! joined with one space, the spaces at each cell's ends dropped and
//! those inside it kept; an empty cell ends a paragraph and stays an
//! empty line; a line takes as many words as fit, and a word wider than
//! the selection has a line to itself.

/// The lines `cells`, the texts down the selection's first column (empty
/// for an empty cell), make when justified. `fits` says whether a line
/// is no wider than the selection. Empty lines past the last text are
/// left out.
pub fn justify(cells: &[&str], mut fits: impl FnMut(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut paragraph = String::new();
    let mut flush = |paragraph: &mut String, lines: &mut Vec<String>| {
        let mut line = String::new();
        // Splitting at each space keeps a run of them as empty words,
        // which go back in as the spaces they were.
        for word in paragraph.split(' ') {
            if line.is_empty() {
                line.push_str(word);
                continue;
            }
            let longer = format!("{line} {word}");
            if word.is_empty() || fits(&longer) {
                line = longer;
            } else {
                lines.push(line.trim_end().to_owned());
                line = word.to_owned();
            }
        }
        let line = line.trim_end();
        if !line.is_empty() {
            lines.push(line.to_owned());
        }
        paragraph.clear();
    };
    for cell in cells {
        let text = cell.trim_matches(' ');
        if text.is_empty() {
            flush(&mut paragraph, &mut lines);
            lines.push(String::new());
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(text);
        }
    }
    flush(&mut paragraph, &mut lines);
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of at most `width` characters.
    fn of(cells: &[&str], width: usize) -> Vec<String> {
        justify(cells, |line| line.chars().count() <= width)
    }

    #[test]
    fn text_is_joined_and_broken_as_excel_justifies_it() {
        // What `Range.Justify` made of the same cells in a column ten
        // characters wide, or thirty for the wide ones.
        assert_eq!(
            of(&["The quick brown fox jumps over the lazy dog"], 10),
            ["The quick", "brown fox", "jumps over", "the lazy", "dog"]
        );
        assert_eq!(of(&["aaa", "bbb", "ccc"], 8), ["aaa bbb", "ccc"]);
        assert_eq!(of(&["aaa", "bbb", "ccc"], 30), ["aaa bbb ccc"]);
        // An empty cell ends a paragraph and stays where the lines
        // before it end.
        assert_eq!(
            of(&["one two", "", "three", "four", "", ""], 30),
            ["one two", "", "three four"]
        );
        assert_eq!(
            of(
                &[
                    "one two three four",
                    "five",
                    "",
                    "six seven eight nine ten",
                    "eleven"
                ],
                10
            ),
            [
                "one two",
                "three four",
                "five",
                "",
                "six seven",
                "eight nine",
                "ten eleven"
            ]
        );
        assert_eq!(
            of(&["", "one two three four five six"], 10),
            ["", "one two", "three four", "five six"]
        );
        // A word too wide has a line to itself; spaces inside a cell
        // stay, those at its ends go.
        assert_eq!(
            of(&["Supercalifragilisticexpialidocious is long"], 10),
            ["Supercalifragilisticexpialidocious", "is long"]
        );
        assert_eq!(of(&["a  b   c ", " d"], 30), ["a  b   c d"]);
        assert_eq!(of(&["a", "b", "c", "d"], 30), ["a b c d"]);
        assert!(of(&["", ""], 10).is_empty());
    }
}
