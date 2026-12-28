//! How sheets are printed: a master page for each way, with the header and
//! the footer, and a page layout.

use std::fmt::Write;

use super::super::super::model::attr;
use super::super::super::source::is_set;
use super::super::super::xml::Node;
use super::super::page::PAPERS;
use super::{inches, put_text, xml_text};

#[derive(Debug, Default)]
pub(super) struct Pages {
    /// The layout and what the master page holds, one for each number.
    list: Vec<(String, String)>,
    /// Styles of text in headers.
    texts: Vec<String>,
}

impl Pages {
    /// The name of the master page that prints as the worksheet `sheet`
    /// asks for, with the picture `background` behind its cells.
    pub(super) fn master(&mut self, sheet: &Node, background: Option<&str>) -> String {
        let empty = Node::default();
        let of = |name: &str| sheet.child(name).unwrap_or(&empty);
        let margins = of("pageMargins");
        let setup = of("pageSetup");
        let options = of("printOptions");
        let header_footer = of("headerFooter");
        let margin = |name: &str, usual: f64| {
            margins
                .get(name)
                .and_then(|m| m.parse::<f64>().ok())
                .unwrap_or(usual)
        };
        let (top, header) = (margin("top", 0.75), margin("header", 0.3));
        let (bottom, footer) = (margin("bottom", 0.75), margin("footer", 0.3));
        let mut out = String::from("<style:page-layout-properties");
        let landscape = setup.get("orientation") == Some("landscape");
        let paper = setup.get("paperSize").unwrap_or("1");
        if let Some((_, wide, tall)) = PAPERS.iter().find(|(n, _, _)| n.to_string() == paper) {
            let (wide, tall) = if landscape {
                (tall, wide)
            } else {
                (wide, tall)
            };
            out += &attr("fo:page-width", inches(*wide));
            out += &attr("fo:page-height", inches(*tall));
        }
        for (name, value) in [
            ("fo:margin-top", header.min(top)),
            ("fo:margin-bottom", footer.min(bottom)),
            ("fo:margin-left", margin("left", 0.7)),
            ("fo:margin-right", margin("right", 0.7)),
        ] {
            out += &attr(name, inches(value));
        }
        out += &attr(
            "style:print-orientation",
            if landscape { "landscape" } else { "portrait" },
        );
        let across = setup.get("pageOrder") == Some("overThenDown");
        out += &attr("style:print-page-order", if across { "ltr" } else { "ttb" });
        let first = setup
            .get("firstPageNumber")
            .filter(|_| is_set(setup, "useFirstPageNumber", false));
        out += &attr("style:first-page-number", first.unwrap_or("continue"));
        let fit = sheet
            .child("sheetPr")
            .and_then(|p| p.child("pageSetUpPr"))
            .is_some_and(|p| is_set(p, "fitToPage", false));
        if fit {
            // None is as many as there are.
            for (name, from) in [
                ("style:scale-to-X", "fitToWidth"),
                ("style:scale-to-Y", "fitToHeight"),
            ] {
                let pages = setup.get(from).unwrap_or("1");
                if pages != "0" {
                    out += &attr(name, pages);
                }
            }
        } else {
            let scale = setup.get("scale").unwrap_or("100");
            out += &attr("style:scale-to", format!("{scale}%"));
        }
        out += &attr(
            "style:table-centering",
            match (
                is_set(options, "horizontalCentered", false),
                is_set(options, "verticalCentered", false),
            ) {
                (true, true) => "both",
                (true, false) => "horizontal",
                (false, true) => "vertical",
                (false, false) => "none",
            },
        );
        let mut print = String::new();
        for (name, what) in [("gridLines", "grid "), ("headings", "headers ")] {
            if is_set(options, name, false) {
                print += what;
            }
        }
        print += "objects charts drawings";
        if setup.get("cellComments").is_some_and(|c| c != "none") {
            print += " annotations";
        }
        out += &attr("style:print", print);
        if let Some(picture) = background {
            let _ = write!(
                out,
                r#"><style:background-image{} xlink:type="simple" xlink:actuate="onLoad"/></style:page-layout-properties>"#,
                attr("xlink:href", picture)
            );
        } else {
            out += "/>";
        }
        for (part, height, gap) in [
            ("header", top - header, "fo:margin-bottom"),
            ("footer", bottom - footer, "fo:margin-top"),
        ] {
            let _ = write!(
                out,
                r#"<style:{part}-style><style:header-footer-properties fo:min-height="{}" {gap}="0in"/></style:{part}-style>"#,
                inches(height.max(0.))
            );
        }

        let text = |name: String| header_footer.child(&name).map(Node::text);
        let mut words = |name: String| self.words(&text(name).unwrap_or_default());
        let mut master = String::new();
        for (part, name) in [("header", "Header"), ("footer", "Footer")] {
            let odd = words(format!("odd{name}"));
            let _ = write!(master, "<style:{part}>{odd}</style:{part}>");
            for (set, side, from) in [
                ("differentOddEven", "left", "even"),
                ("differentFirst", "first", "first"),
            ] {
                if is_set(header_footer, set, false) {
                    let words = words(format!("{from}{name}"));
                    let _ = write!(master, "<style:{part}-{side}>{words}</style:{part}-{side}>");
                } else {
                    let _ = write!(master, r#"<style:{part}-{side} style:display="false"/>"#);
                }
            }
        }
        let made = (out, master);
        let at = match self.list.iter().position(|l| *l == made) {
            Some(at) => at,
            None => {
                self.list.push(made);
                self.list.len() - 1
            }
        };
        format!("mp{}", at + 1)
    }

    /// The automatic styles and the master pages.
    pub(super) fn xml(&self) -> (String, String) {
        let (mut layouts, mut masters) = (String::new(), String::new());
        for (i, (layout, master)) in self.list.iter().enumerate() {
            let n = i + 1;
            let _ = write!(
                layouts,
                r#"<style:page-layout style:name="pm{n}">{layout}</style:page-layout>"#
            );
            let _ = write!(
                masters,
                r#"<style:master-page style:name="mp{n}" style:page-layout-name="pm{n}">{master}</style:master-page>"#
            );
        }
        for (i, text) in self.texts.iter().enumerate() {
            let _ = write!(
                layouts,
                r#"<style:style style:name="T{}" style:family="text">{text}</style:style>"#,
                i + 1
            );
        }
        (layouts, masters)
    }

    /// A header in Excel's codes, as paragraphs in the regions it has.
    fn words(&mut self, codes: &str) -> String {
        let mut regions = [const { String::new() }; 3];
        // Text before a code for a region stands in the middle.
        let mut at = 1;
        let mut look = Font::default();
        let mut rest = codes;
        let mut plain = String::new();
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            if c != '&' {
                plain.push(c);
                continue;
            }
            let Some(code) = rest.chars().next() else {
                break;
            };
            rest = &rest[code.len_utf8()..];
            if code == '&' {
                plain.push('&');
                continue;
            }
            // What came before looks as it did.
            let before = std::mem::take(&mut plain);
            self.put(&mut regions[at], &look, &before, "");
            let field = match code.to_ascii_uppercase() {
                'P' => "<text:page-number>1</text:page-number>",
                'N' => "<text:page-count>1</text:page-count>",
                'D' => "<text:date/>",
                'T' => "<text:time/>",
                'A' => "<text:sheet-name/>",
                'F' => r#"<text:file-name text:display="name-and-extension"/>"#,
                'Z' if rest.get(..2).is_some_and(|r| r.eq_ignore_ascii_case("&F")) => {
                    rest = &rest[2..];
                    r#"<text:file-name text:display="full"/>"#
                }
                'Z' => r#"<text:file-name text:display="path"/>"#,
                _ => "",
            };
            if !field.is_empty() {
                self.put(&mut regions[at], &look, "", field);
                continue;
            }
            match code.to_ascii_uppercase() {
                region @ ('L' | 'C' | 'R') => {
                    at = "LCR".find(region).unwrap_or(1);
                    look = Font::default();
                }
                '"' => {
                    let end = rest.find('"').unwrap_or(rest.len());
                    let (family, style) = rest[..end].split_once(',').unwrap_or((&rest[..end], ""));
                    look.family = if family == "-" { "" } else { family }.to_owned();
                    look.bold = style.contains("Bold");
                    look.italic = style.contains("Italic") || style.contains("Oblique");
                    rest = rest.get(end + 1..).unwrap_or_default();
                }
                'B' => look.bold ^= true,
                'I' => look.italic ^= true,
                'U' | 'E' => look.underline ^= true,
                'S' => look.strike ^= true,
                'X' => look.position = if look.position == 33 { 0 } else { 33 },
                'Y' => look.position = if look.position == -33 { 0 } else { -33 },
                'K' => {
                    if let Some(hex) = rest.get(..6) {
                        // A theme's colour is said another way (`01+000`).
                        if hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                            look.color = format!("#{hex}");
                        }
                        rest = &rest[6..];
                    }
                }
                '0'..='9' => {
                    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                    look.size = format!("{code}{}", &rest[..rest.len() - after.len()]);
                    rest = after;
                }
                _ => {}
            }
        }
        self.put(&mut regions[at], &look, &plain, "");
        let [left, middle, right] = &regions;
        // One in the middle alone needs no region.
        if left.is_empty() && right.is_empty() {
            return if middle.is_empty() {
                String::new()
            } else {
                format!("<text:p>{middle}</text:p>")
            };
        }
        [("left", left), ("center", middle), ("right", right)]
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(side, text)| {
                format!("<style:region-{side}><text:p>{text}</text:p></style:region-{side}>")
            })
            .collect()
    }

    fn put(&mut self, out: &mut String, look: &Font, text: &str, field: &str) {
        if text.is_empty() && field.is_empty() {
            return;
        }
        let first = out.is_empty();
        let style = look.xml();
        if style.is_empty() {
            put_text(out, text, "</text:p><text:p>", first);
            out.push_str(field);
            return;
        }
        let n = match self.texts.iter().position(|t| *t == style) {
            Some(at) => at + 1,
            None => {
                self.texts.push(style);
                self.texts.len()
            }
        };
        let open = format!(r#"<text:span text:style-name="T{n}">"#);
        out.push_str(&open);
        let line = format!("</text:span></text:p><text:p>{open}");
        put_text(out, text, &line, first);
        out.push_str(field);
        out.push_str("</text:span>");
    }
}

/// The font a header's codes ask for.
#[derive(Debug, Default)]
struct Font {
    family: String,
    size: String,
    color: String,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    position: i32,
}

impl Font {
    fn xml(&self) -> String {
        let mut out = String::new();
        if !self.family.is_empty() {
            let family = xml_text(&self.family);
            let _ = write!(
                out,
                r#" style:font-name="{family}" fo:font-family="{family}""#
            );
        }
        if !self.size.is_empty() {
            let _ = write!(out, r#" fo:font-size="{}pt""#, self.size);
        }
        if !self.color.is_empty() {
            let _ = write!(out, r#" fo:color="{}""#, self.color);
        }
        for (set, more) in [
            (self.bold, r#" fo:font-weight="bold""#),
            (self.italic, r#" fo:font-style="italic""#),
            (
                self.underline,
                r#" style:text-underline-style="solid" style:text-underline-type="single""#,
            ),
            (
                self.strike,
                r#" style:text-line-through-style="solid" style:text-line-through-type="single""#,
            ),
        ] {
            if set {
                out += more;
            }
        }
        if self.position != 0 {
            let _ = write!(out, r#" style:text-position="{}% 66%""#, self.position);
        }
        if out.is_empty() {
            return out;
        }
        format!("<style:text-properties{out}/>")
    }
}
