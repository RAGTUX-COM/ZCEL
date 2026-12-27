//! Header and footer strings: their three sections and the `&` codes
//! inside them, turned into runs of text for a page.
//!
//! Codes (ECMA-376 part 1, 18.8.27): `&L`, `&C`, `&R` start the left,
//! centre and right sections; `&P` (optionally `&P+2`, `&P-1`) is the page
//! number, `&N` the number of pages, `&D` the date, `&T` the time, `&F`
//! the file's name, `&Z` its folder, `&A` the sheet's name and `&G` a
//! picture; `&B`, `&I`, `&U`, `&E` (double underline) and `&S` switch
//! bold, italic, underlining and strikethrough; `&"Font,Style"` picks a
//! font, `&12` a size and `&KRRGGBB` a colour; `&&` is an ampersand.

/// What the fields of a header stand for on one page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeaderContext {
    pub page: i64,
    pub pages: i64,
    pub sheet: String,
    /// The file's name, without its folder.
    pub file: String,
    /// The folder the file is in.
    pub path: String,
    pub date: String,
    pub time: String,
    /// When several sheets print as one job, the sheet's place in it.
    pub run_on: Option<RunOn>,
}

/// Where a sheet's pages stand in a job of several sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOn {
    /// The number the sheet's first page takes.
    pub first_page: i64,
    /// The pages printed before that one.
    pub before: usize,
    /// The pages of the job in all.
    pub pages: i64,
}

impl HeaderContext {
    /// The fields for printing `sheet` of the file at `path` now, with
    /// the date as `yyyy-mm-dd` and the time as `h:mm AM/PM`, as
    /// Ctrl+; and Ctrl+Shift+; type them. The page numbers are filled in
    /// page by page.
    pub fn now(sheet: &str, path: Option<&std::path::Path>) -> Self {
        use chrono::{Datelike, Timelike};
        let now = chrono::Local::now().naive_local();
        let (hour, meridiem) = match now.hour() {
            0 => (12, "AM"),
            h @ 1..=11 => (h, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        Self {
            page: 1,
            pages: 1,
            sheet: sheet.to_owned(),
            file: path
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path
                .and_then(|p| p.parent())
                .map(|d| {
                    let mut d = d.display().to_string();
                    if !d.is_empty() && !d.ends_with(std::path::MAIN_SEPARATOR) {
                        d.push(std::path::MAIN_SEPARATOR);
                    }
                    d
                })
                .unwrap_or_default(),
            date: format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day()),
            time: format!("{hour}:{:02} {meridiem}", now.minute()),
            run_on: None,
        }
    }
}

/// A stretch of header text in one format.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeaderRun {
    pub text: String,
    /// The font the run names, when it names one.
    pub family: Option<String>,
    /// The size in points it names.
    pub size: Option<f32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// `0xRRGGBB`.
    pub color: Option<u32>,
    /// Where the section's picture shows: a run of its own with no text.
    pub picture: bool,
}

impl HeaderRun {
    fn same_format(&self, other: &Self) -> bool {
        self.family == other.family
            && self.size == other.size
            && self.bold == other.bold
            && self.italic == other.italic
            && self.underline == other.underline
            && self.strike == other.strike
            && self.color == other.color
            && self.picture == other.picture
    }
}

/// How many characters of code follow `&K` (a colour as `RRGGBB`, or a
/// theme colour and tint as `TTSNNN`).
const COLOR_CODE: usize = 6;

/// The left, centre and right sections of a header string, each with its
/// own codes. Text before any section code is the centre's, as Excel
/// reads it.
pub fn split_sections(raw: &str) -> [String; 3] {
    let mut sections: [String; 3] = Default::default();
    let mut current = 1;
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '&' || i + 1 >= chars.len() {
            sections[current].push(c);
            i += 1;
            continue;
        }
        let next = chars[i + 1];
        match next {
            'L' | 'l' => current = 0,
            'C' | 'c' => current = 1,
            'R' | 'r' => current = 2,
            '"' => {
                // A font name runs to the closing quote.
                let end = chars[i + 2..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(chars.len(), |p| i + 2 + p + 1);
                sections[current].extend(&chars[i..end]);
                i = end;
                continue;
            }
            'K' | 'k' => {
                let end = (i + 2 + COLOR_CODE).min(chars.len());
                sections[current].extend(&chars[i..end]);
                i = end;
                continue;
            }
            _ => {
                sections[current].push('&');
                sections[current].push(next);
            }
        }
        i += 2;
    }
    sections
}

/// A header string from its three sections, leaving out empty ones.
pub fn join_sections(sections: &[String; 3]) -> String {
    let mut out = String::new();
    for (code, text) in ["&L", "&C", "&R"].iter().zip(sections) {
        if !text.is_empty() {
            out.push_str(code);
            out.push_str(text);
        }
    }
    out
}

/// The most characters a header or footer has, its three sections and
/// their codes together: Excel does not open a file with a longer one.
pub const HEADER_LIMIT: usize = 255;

/// How long `header` is as Excel counts it, in UTF-16 units.
pub fn header_length(header: &str) -> usize {
    header.encode_utf16().count()
}

/// Whether `header`, the sections joined, is one Excel opens.
pub fn fits_header(header: &str) -> bool {
    header_length(header) <= HEADER_LIMIT
}

/// As much of `section` from its start as `room` characters hold, no
/// code cut in two.
pub fn cut_header(section: &str, room: usize) -> &str {
    let mut end = 0;
    let mut used = 0;
    let mut rest = section;
    while !rest.is_empty() {
        let mut chars = rest.chars();
        let first = chars.next().map_or(0, char::len_utf8);
        let code = chars.next().filter(|_| rest.starts_with('&'));
        let piece = match code {
            None => first,
            Some('"') => rest[2..].find('"').map_or(rest.len(), |at| at + 3),
            Some('K' | 'k') => rest
                .char_indices()
                .nth(2 + COLOR_CODE)
                .map_or(rest.len(), |(at, _)| at),
            Some(c) if c.is_ascii_digit() => rest[1..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(rest.len(), |at| at + 1),
            Some(c) => first + c.len_utf8(),
        };
        used += header_length(&rest[..piece]);
        if used > room {
            break;
        }
        end += piece;
        rest = &rest[piece..];
    }
    &section[..end]
}

/// One section's text with its fields filled in for a page, as lines of
/// runs.
pub fn render_section(section: &str, ctx: &HeaderContext) -> Vec<Vec<HeaderRun>> {
    let mut lines: Vec<Vec<HeaderRun>> = vec![Vec::new()];
    let mut format = HeaderRun::default();
    let chars: Vec<char> = section.chars().collect();
    let push = |lines: &mut Vec<Vec<HeaderRun>>, format: &HeaderRun, text: &str| {
        if text.is_empty() {
            return;
        }
        let line = lines.last_mut().expect("there is always a line");
        match line.last_mut() {
            Some(last) if last.same_format(format) => last.text.push_str(text),
            _ => line.push(HeaderRun {
                text: text.to_owned(),
                ..format.clone()
            }),
        }
    };
    let mut i = 0;
    let mut pictured = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\r' {
            i += 1;
            continue;
        }
        if c == '\n' {
            lines.push(Vec::new());
            i += 1;
            continue;
        }
        if c != '&' || i + 1 >= chars.len() {
            push(&mut lines, &format, &c.to_string());
            i += 1;
            continue;
        }
        let code = chars[i + 1];
        i += 2;
        match code {
            '&' => push(&mut lines, &format, "&"),
            'P' | 'p' => {
                // `&P+2` and `&P-1` number pages from an offset.
                let mut page = ctx.page;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    let digits: String = chars[i + 1..]
                        .iter()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if let Ok(n) = digits.parse::<i64>() {
                        page += if chars[i] == '+' { n } else { -n };
                        i += 1 + digits.len();
                    }
                }
                push(&mut lines, &format, &page.to_string());
            }
            'N' | 'n' => push(&mut lines, &format, &ctx.pages.to_string()),
            'D' | 'd' => push(&mut lines, &format, &ctx.date),
            'T' | 't' => push(&mut lines, &format, &ctx.time),
            'F' | 'f' => push(&mut lines, &format, &ctx.file),
            'Z' | 'z' => push(&mut lines, &format, &ctx.path),
            'A' | 'a' => push(&mut lines, &format, &ctx.sheet),
            'B' | 'b' => format.bold = !format.bold,
            'I' | 'i' => format.italic = !format.italic,
            'U' | 'u' | 'E' | 'e' => format.underline = !format.underline,
            'S' | 's' => format.strike = !format.strike,
            '"' => {
                let end = chars[i..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(chars.len(), |p| i + p);
                let spec: String = chars[i..end].iter().collect();
                i = (end + 1).min(chars.len());
                let (family, style) = spec.split_once(',').unwrap_or((&spec, ""));
                let family = family.trim();
                if !family.is_empty() && family != "-" {
                    format.family = Some(family.to_owned());
                }
                let style = style.to_ascii_lowercase();
                if !style.is_empty() {
                    format.bold = style.contains("bold");
                    format.italic = style.contains("italic") || style.contains("oblique");
                }
            }
            'K' | 'k' => {
                let end = (i + COLOR_CODE).min(chars.len());
                let hex: String = chars[i..end].iter().collect();
                if let Ok(rgb) = u32::from_str_radix(&hex, 16)
                    && hex.len() == COLOR_CODE
                {
                    format.color = Some(rgb);
                }
                i = end;
            }
            // A section has one picture: a second code shows nothing.
            'G' | 'g' => {
                if !std::mem::replace(&mut pictured, true)
                    && let Some(line) = lines.last_mut()
                {
                    line.push(HeaderRun {
                        picture: true,
                        ..format.clone()
                    });
                }
            }
            // Outline, shadow, superscript and subscript: not drawn.
            'O' | 'o' | 'H' | 'h' | 'X' | 'x' | 'Y' | 'y' => {}
            d if d.is_ascii_digit() => {
                let mut digits = d.to_string();
                while i < chars.len() && chars[i].is_ascii_digit() {
                    digits.push(chars[i]);
                    i += 1;
                }
                if let Ok(size) = digits.parse::<f32>()
                    && size > 0.
                {
                    format.size = Some(size);
                }
            }
            // An unknown code prints as it is.
            other => push(&mut lines, &format, &format!("&{other}")),
        }
    }
    lines
}

/// The fields a header can hold, by the code a file has for each and
/// the name Excel shows while a header is edited in place.
const FIELDS: [(char, &str); 8] = [
    ('P', "Page"),
    ('N', "Pages"),
    ('D', "Date"),
    ('T', "Time"),
    ('Z', "Path"),
    ('F', "File"),
    ('A', "Tab"),
    ('G', "Picture"),
];

/// A section as it is edited in place: its fields by name (`&[Page]`
/// for `&P`), as Excel shows them, and everything else as the file has
/// it.
pub fn section_to_edit(section: &str) -> String {
    let chars: Vec<char> = section.chars().collect();
    let mut out = String::with_capacity(section.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let Some(&code) = chars.get(i + 1).filter(|_| c == '&') else {
            out.push(c);
            i += 1;
            continue;
        };
        let field = FIELDS.iter().find(|(f, _)| f.eq_ignore_ascii_case(&code));
        match (field, code) {
            (Some((_, name)), _) => {
                out.push_str("&[");
                out.push_str(name);
                out.push(']');
                i += 2;
            }
            // A font's name may hold any letter: copied to its end.
            (None, '"') => {
                let end = chars[i + 2..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(chars.len(), |p| i + 2 + p + 1);
                out.extend(&chars[i..end]);
                i = end;
            }
            (None, 'K' | 'k') => {
                let end = (i + 2 + COLOR_CODE).min(chars.len());
                out.extend(&chars[i..end]);
                i = end;
            }
            (None, _) => {
                out.push('&');
                out.push(code);
                i += 2;
            }
        }
    }
    out
}

/// What a file holds for a section edited in place: [`section_to_edit`]
/// the other way. A name in brackets that is no field's stays as typed.
pub fn section_from_edit(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("&[") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let field = after.find(']').and_then(|end| {
            let name = &after[..end];
            FIELDS
                .iter()
                .find(|(_, n)| n.eq_ignore_ascii_case(name))
                .map(|(code, _)| (*code, end))
        });
        match field {
            Some((code, end)) => {
                out.push('&');
                out.push(code);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("&[");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_cut_between_its_codes() {
        let text = "ab&P&\"Arial,Bold\"c&K04+000&12\u{1F600}x";
        let cases = [
            (1, "a"),
            (3, "ab"),
            (4, "ab&P"),
            (16, "ab&P"),
            (17, "ab&P&\"Arial,Bold\""),
            (25, "ab&P&\"Arial,Bold\"c"),
            (28, "ab&P&\"Arial,Bold\"c&K04+000"),
            (30, "ab&P&\"Arial,Bold\"c&K04+000&12"),
            (31, "ab&P&\"Arial,Bold\"c&K04+000&12\u{1F600}"),
        ];
        for (room, cut) in cases {
            assert!(header_length(cut) <= room);
            assert_eq!(cut_header(text, room), cut, "{room}");
        }
        assert_eq!(cut_header(text, 255), text);
        assert_eq!(cut_header("a&", 255), "a&");
        assert_eq!(cut_header("&\"open", 3), "");
        assert_eq!(cut_header("&\u{e9}", 3), "&\u{e9}");
    }

    #[test]
    fn fields_are_edited_by_name() {
        let stored = "Page &P of &N, &D &T &Z&F &A&G";
        let shown = "Page &[Page] of &[Pages], &[Date] &[Time] &[Path]&[File] &[Tab]&[Picture]";
        assert_eq!(section_to_edit(stored), shown);
        assert_eq!(section_from_edit(shown), stored);
        // Formats stay as codes, a font named with a field's letter too.
        let formatted = "&\"Arial,Bold\"&14&KFF0000Total && &P+1";
        assert_eq!(
            section_to_edit(formatted),
            "&\"Arial,Bold\"&14&KFF0000Total && &[Page]+1"
        );
        assert_eq!(section_from_edit(&section_to_edit(formatted)), formatted);
        assert_eq!(
            section_from_edit("&[page] &[Nothing] &["),
            "&P &[Nothing] &["
        );
    }

    fn ctx() -> HeaderContext {
        HeaderContext {
            page: 2,
            pages: 5,
            sheet: "Budget".into(),
            file: "book.xlsx".into(),
            path: "/tmp/".into(),
            date: "2026-11-09".into(),
            time: "9:30 AM".into(),
            run_on: None,
        }
    }

    fn text(lines: &[Vec<HeaderRun>]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.iter().map(|r| r.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn sections_split_and_join() {
        let raw = "&L&D&RConfidential";
        let s = split_sections(raw);
        assert_eq!(s, ["&D".to_owned(), String::new(), "Confidential".into()]);
        assert_eq!(join_sections(&s), raw);
        // Text before a section code is the centre's.
        assert_eq!(split_sections("Report &P")[1], "Report &P");
        // A colour code starting with C is not the centre section.
        assert_eq!(split_sections("&L&KCC0000Red")[0], "&KCC0000Red");
        assert_eq!(
            split_sections("&R&\"Arial,Bold\"Left?")[2],
            "&\"Arial,Bold\"Left?"
        );
        assert_eq!(split_sections("A && B")[1], "A && B");
    }

    #[test]
    fn fields_fill_in() {
        let ctx = ctx();
        assert_eq!(
            text(&render_section("Page &P of &N", &ctx)),
            ["Page 2 of 5"]
        );
        assert_eq!(text(&render_section("&P+10", &ctx)), ["12"]);
        assert_eq!(
            text(&render_section("&A &F &D &T", &ctx)),
            ["Budget book.xlsx 2026-11-09 9:30 AM"]
        );
        assert_eq!(text(&render_section("R&&D", &ctx)), ["R&D"]);
        assert_eq!(text(&render_section("one\ntwo", &ctx)), ["one", "two"]);
        assert_eq!(text(&render_section("&G", &ctx)), [""]);
    }

    #[test]
    fn formats_switch_runs() {
        let lines = render_section("a&Bb&B&\"Times New Roman,Italic\"&14c&KFF0000d", &ctx());
        let runs = &lines[0];
        assert_eq!(runs.len(), 4);
        assert!(!runs[0].bold && runs[1].bold && !runs[2].bold);
        assert_eq!(runs[2].family.as_deref(), Some("Times New Roman"));
        assert!(runs[2].italic);
        assert_eq!(runs[2].size, Some(14.));
        assert_eq!(runs[3].color, Some(0xFF0000));
    }
}
