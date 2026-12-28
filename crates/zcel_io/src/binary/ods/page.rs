//! How a sheet of an .ods file is printed. The sheet's style names a
//! master page, which holds the header and the footer and names a page
//! layout.

use std::collections::HashMap;
use std::fmt::Write;

use super::super::formula::number;
use super::super::model::{Page, attr, flag, text_value};
use super::super::xml::{Child, Node};
use super::looks::inches;

#[derive(Debug, Default)]
pub(super) struct Pages {
    masters: HashMap<String, Node>,
    /// The page layouts and the styles of text in headers.
    styles: HashMap<String, Node>,
}

/// The elements of a worksheet that say how it is printed.
#[derive(Debug, Default)]
pub(super) struct Printing {
    pub fit: bool,
    pub options: String,
    pub margins: String,
    pub page: String,
    pub header_footer: String,
    /// Where the picture behind the cells is.
    pub background: Option<String>,
}

impl Pages {
    /// Takes the automatic styles or the master pages out of `styles.xml`.
    pub(super) fn add(&mut self, list: Node) {
        for child in list.children {
            let Child::Node(node) = child else { continue };
            let Some(name) = node.get("style:name").map(str::to_owned) else {
                continue;
            };
            if node.is("style:master-page") {
                self.masters.insert(name, node);
            } else if node.is("style:page-layout") {
                self.styles.insert(name, node);
            } else if node.get("style:family") == Some("text") {
                self.styles.insert(format!("text\0{name}"), node);
            }
        }
    }

    pub(super) fn printing(&self, master: &str) -> Printing {
        let mut out = Printing::default();
        let Some(master) = self.masters.get(master) else {
            return out;
        };
        let layout = master
            .get("style:page-layout-name")
            .and_then(|name| self.styles.get(name));
        let properties = layout.and_then(|l| l.child("style:page-layout-properties"));
        let get = |name: &str| properties.and_then(|p| p.get(name));
        let length = |name: &str, usual: f64| {
            get(name)
                .or_else(|| get("fo:margin"))
                .and_then(inches)
                .unwrap_or(usual)
                .clamp(0., 48.)
        };
        // The space from the paper's edge to the text, past the header.
        let around = |usual: f64, side: &str, part: &str, style: &str, gap: &str| {
            let edge = length(side, usual);
            let shown = master
                .child(part)
                .is_some_and(|h| h.get("style:display") != Some("false"));
            let properties = layout
                .and_then(|l| l.child(style))
                .and_then(|s| s.child("style:header-footer-properties"));
            let part = |name: &str| {
                properties
                    .and_then(|p| p.get(name))
                    .and_then(inches)
                    .unwrap_or(0.)
                    .clamp(0., 48.)
            };
            if !shown {
                return (edge, edge.min(0.3));
            }
            let height = if part("fo:min-height") > 0. {
                part("fo:min-height")
            } else {
                part("svg:height")
            };
            (edge + height + part(gap), edge)
        };
        let (top, header) = around(
            0.75,
            "fo:margin-top",
            "style:header",
            "style:header-style",
            "fo:margin-bottom",
        );
        let (bottom, footer) = around(
            0.75,
            "fo:margin-bottom",
            "style:footer",
            "style:footer-style",
            "fo:margin-top",
        );
        if properties.is_some() {
            out.margins = String::from("<pageMargins");
            for (name, value) in [
                ("left", length("fo:margin-left", 0.7)),
                ("right", length("fo:margin-right", 0.7)),
                ("top", top),
                ("bottom", bottom),
                ("header", header),
                ("footer", footer),
            ] {
                out.margins += &attr(name, number((value * 1e6).round() / 1e6));
            }
            out.margins += "/>";
        }
        let mut page = Page {
            paper: 1,
            scale: 100,
            wide: 1,
            tall: 1,
            copies: 1,
            ..Page::default()
        };
        let size = get("fo:page-width")
            .and_then(inches)
            .zip(get("fo:page-height").and_then(inches));
        if let Some((width, height)) = size {
            page.paper = paper(width, height).unwrap_or(1);
        }
        let landscape = match get("style:print-orientation") {
            Some(orientation) => orientation == "landscape",
            None => size.is_some_and(|(width, height)| width > height),
        };
        page.flags |= u16::from(landscape) << 1;
        page.flags |= u16::from(get("style:print-page-order") == Some("ltr"));
        if let Some(first) = get("style:first-page-number").and_then(|n| n.parse().ok()) {
            page.first_page = first;
            page.flags |= 1 << 7;
        }
        let pages = |name: &str| {
            get(name)
                .and_then(|n| n.parse::<u32>().ok())
                .map(|n| n.min(32_767))
        };
        let (wide, tall) = (pages("style:scale-to-X"), pages("style:scale-to-Y"));
        if wide.or(tall).is_some() {
            out.fit = true;
            page.wide = wide.unwrap_or(0);
            page.tall = tall.unwrap_or(0);
        } else if let Some(all) = pages("style:scale-to-pages").filter(|n| *n > 0) {
            // So many pages in all, however they come: the nearest is as
            // many down and one across.
            out.fit = true;
            page.tall = all;
        } else if let Some(scale) = get("style:scale-to")
            .and_then(|s| s.trim_end_matches('%').parse::<f64>().ok())
            .filter(|s| *s > 0.)
        {
            page.scale = scale.round().clamp(10., 400.) as u32;
        }
        out.page = page.xml();
        out.background = properties
            .and_then(|p| p.child("style:background-image"))
            .and_then(|b| b.get("xlink:href"))
            .filter(|href| !href.is_empty())
            .map(str::to_owned);
        let centered = get("style:table-centering").unwrap_or_default();
        let printed = |what: &str| {
            get("style:print").is_some_and(|p| p.split_ascii_whitespace().any(|w| w == what))
        };
        let options = flag(
            "horizontalCentered",
            matches!(centered, "horizontal" | "both"),
        ) + &flag("verticalCentered", matches!(centered, "vertical" | "both"))
            + &flag("headings", printed("headers"))
            + &flag("gridLines", printed("grid"));
        if !options.is_empty() {
            out.options = format!("<printOptions{options}/>");
        }

        let shown = |name: &str| {
            master
                .child(name)
                .filter(|h| h.get("style:display") != Some("false"))
        };
        let words = |name: &str| shown(name).map(|h| self.header(h)).unwrap_or_default();
        // Another header for even pages or the first one counts when
        // there is something in it, or it takes the usual one's place.
        let differs = |header: &str, footer: &str| {
            [header, footer]
                .iter()
                .any(|n| shown(n).is_some_and(|h| h.nodes().next().is_some()))
        };
        let even = differs("style:header-left", "style:footer-left");
        let first = differs("style:header-first", "style:footer-first");
        let mut inner = String::new();
        for (set, tag, name) in [
            (true, "oddHeader", "style:header"),
            (true, "oddFooter", "style:footer"),
            (even, "evenHeader", "style:header-left"),
            (even, "evenFooter", "style:footer-left"),
            (first, "firstHeader", "style:header-first"),
            (first, "firstFooter", "style:footer-first"),
        ] {
            let text = if set { words(name) } else { String::new() };
            if !text.is_empty() {
                let _ = write!(inner, "<{tag}>{}</{tag}>", text_value(&text));
            }
        }
        if !inner.is_empty() {
            out.header_footer = format!(
                "<headerFooter{}{}>{inner}</headerFooter>",
                flag("differentOddEven", even),
                flag("differentFirst", first)
            );
        }
        out
    }

    /// A header in Excel's codes.
    fn header(&self, node: &Node) -> String {
        let mut out = String::new();
        let regions = [
            ("style:region-left", "&L"),
            ("style:region-center", "&C"),
            ("style:region-right", "&R"),
        ];
        if node.nodes().any(|n| n.is("text:p")) {
            // Without regions it stands in the middle.
            self.region(node, "&C", &mut out);
        }
        for (name, code) in regions {
            if let Some(region) = node.child(name) {
                self.region(region, code, &mut out);
            }
        }
        // Excel's longest header.
        if out.encode_utf16().count() > 255 {
            out = out.chars().take(255 / 2).collect();
        }
        out
    }

    fn region(&self, node: &Node, code: &str, out: &mut String) {
        let mut words = Line::default();
        for (i, p) in node.all("text:p").enumerate() {
            if i > 0 {
                words.out.push('\n');
            }
            words.spaced = true;
            self.line(p, "", &mut words);
        }
        if !words.out.is_empty() {
            out.push_str(code);
            out.push_str(&words.out);
        }
    }

    fn line(&self, node: &Node, look: &str, words: &mut Line) {
        for child in &node.children {
            let node = match child {
                Child::Text(text) => {
                    words.text(text, look);
                    continue;
                }
                Child::Node(node) => node,
            };
            let field = match node.tag.name.as_str() {
                "text:page-number" => "&P",
                "text:page-count" => "&N",
                "text:date" => "&D",
                "text:time" => "&T",
                "text:sheet-name" => "&A",
                "text:file-name" => match node.get("text:display") {
                    Some("name" | "name-and-extension") => "&F",
                    Some("path") => "&Z",
                    _ => "&Z&F",
                },
                "text:s" => {
                    for _ in 0..node.tag.count("text:c").min(255) {
                        words.put(" ", look);
                    }
                    continue;
                }
                "text:line-break" => "\n",
                "text:tab" => " ",
                "text:span" => {
                    let own = node
                        .get("text:style-name")
                        .and_then(|name| self.styles.get(&format!("text\0{name}")))
                        .and_then(|s| s.child("style:text-properties"))
                        .map(codes);
                    self.line(node, own.as_deref().unwrap_or(look), words);
                    continue;
                }
                _ => {
                    self.line(node, look, words);
                    continue;
                }
            };
            words.put(field, look);
        }
    }
}

/// Header text as it is gathered.
#[derive(Default)]
struct Line {
    out: String,
    /// The codes of the look the text has now.
    look: String,
    spaced: bool,
}

impl Line {
    fn text(&mut self, text: &str, look: &str) {
        for c in text.chars() {
            if c.is_ascii_whitespace() {
                if !self.spaced {
                    self.put(" ", look);
                }
                self.spaced = true;
            } else if c == '&' {
                self.put("&&", look);
            } else {
                self.put(c.encode_utf8(&mut [0; 4]), look);
            }
        }
    }

    fn put(&mut self, text: &str, look: &str) {
        if self.out.len() > 4096 {
            return;
        }
        if self.look != look {
            // Back to the usual font.
            self.out.push_str(if look.is_empty() {
                "&\"-,Regular\""
            } else {
                look
            });
            look.clone_into(&mut self.look);
            // A digit would be read as one of the size's.
            if self.out.ends_with(|c: char| c.is_ascii_digit())
                && text.starts_with(|c: char| c.is_ascii_digit())
            {
                self.out.push(' ');
            }
        }
        self.out.push_str(text);
        self.spaced = false;
    }
}

/// The codes for what a style of text sets.
fn codes(text: &Node) -> String {
    let mut out = String::new();
    let bold = text.get("fo:font-weight") == Some("bold");
    let italic = text.get("fo:font-style") == Some("italic");
    let family = text
        .get("style:font-name")
        .or_else(|| text.get("fo:font-family"))
        .map(|f| f.trim_matches('\''))
        .filter(|f| !f.contains(['"', ',', '&']));
    if family.is_some() || bold || italic {
        let _ = write!(
            out,
            "&\"{},{}\"",
            family.unwrap_or("-"),
            match (bold, italic) {
                (true, true) => "Bold Italic",
                (true, false) => "Bold",
                (false, true) => "Italic",
                (false, false) => "Regular",
            }
        );
    }
    if let Some(size) = text.get("fo:font-size").and_then(inches) {
        let _ = write!(out, "&{}", (size * 72.).round().clamp(1., 409.));
    }
    let set = |name: &str| text.get(name).is_some_and(|v| v != "none");
    if set("style:text-underline-style") {
        out.push_str("&U");
    }
    if set("style:text-line-through-style") {
        out.push_str("&S");
    }
    if let Some([r, g, b]) = text
        .get("fo:color")
        .and_then(super::looks::rgb)
        .filter(|c| *c != [0, 0, 0])
    {
        let _ = write!(out, "&K{r:02X}{g:02X}{b:02X}");
    }
    out
}

/// Papers by the number Windows has for them, in inches.
pub(super) const PAPERS: [(u32, f64, f64); 12] = [
    (1, 8.5, 11.),
    (3, 11., 17.),
    (5, 8.5, 14.),
    (6, 5.5, 8.5),
    (7, 7.25, 10.5),
    (8, 11.693, 16.535),
    (9, 8.268, 11.693),
    (11, 5.827, 8.268),
    (12, 10.118, 14.331),
    (13, 7.165, 10.118),
    (27, 4.331, 8.661),
    (20, 4.125, 9.5),
];

/// The number Windows has for a paper of this size in inches, whichever
/// way it is turned.
fn paper(width: f64, height: f64) -> Option<u32> {
    let (short, long) = (width.min(height), width.max(height));
    PAPERS
        .iter()
        .find(|(_, w, h)| (w - short).abs() < 0.08 && (h - long).abs() < 0.08)
        .map(|(number, _, _)| *number)
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    #[test]
    fn a_master_page_is_a_page_setup() {
        let xml = r##"<a><style:page-layout style:name="pm"><style:page-layout-properties fo:page-width="11.69in" fo:page-height="8.27in" style:print-orientation="landscape" fo:margin-top="0.25in" fo:margin-bottom="1cm" fo:margin-left="0.5in" fo:margin-right="0.5in" style:print="grid headers objects" style:scale-to-X="1" style:scale-to-Y="3" style:first-page-number="5" style:print-page-order="ltr" style:table-centering="both"/><style:header-style><style:header-footer-properties fo:min-height="0.5in"/></style:header-style></style:page-layout><style:style style:name="T1" style:family="text"><style:text-properties style:font-name="Arial" fo:font-size="12pt" fo:font-weight="bold"/></style:style></a>"##;
        let masters = r##"<a><style:master-page style:name="mp" style:page-layout-name="pm"><style:header><text:p><text:span text:style-name="T1">1 &amp; 2</text:span> <text:sheet-name>???</text:sheet-name></text:p></style:header><style:header-left style:display="false"/><style:footer><style:region-left><text:p>Page <text:page-number>1</text:page-number></text:p></style:region-left><style:region-right><text:p><text:date/></text:p></style:region-right></style:footer></style:master-page></a>"##;
        let mut pages = Pages::default();
        for xml in [xml, masters] {
            let whole = Pull::new(xml.as_bytes()).all();
            let Some(Child::Node(list)) = whole.children.into_iter().next() else {
                panic!("no list");
            };
            pages.add(list);
        }
        let out = pages.printing("mp");
        assert!(out.fit);
        assert_eq!(
            out.margins,
            r#"<pageMargins left="0.5" right="0.5" top="0.75" bottom="0.393701" header="0.25" footer="0.393701"/>"#
        );
        assert_eq!(
            out.page,
            r#"<pageSetup paperSize="9" fitToHeight="3" firstPageNumber="5" useFirstPageNumber="1" pageOrder="overThenDown" orientation="landscape"/>"#
        );
        assert_eq!(
            out.options,
            r#"<printOptions horizontalCentered="1" verticalCentered="1" headings="1" gridLines="1"/>"#
        );
        assert_eq!(
            out.header_footer,
            "<headerFooter><oddHeader>&amp;C&amp;&quot;Arial,Bold&quot;&amp;12 1 &amp;&amp; 2&amp;&quot;-,Regular&quot; &amp;A</oddHeader><oddFooter>&amp;LPage &amp;P&amp;R&amp;D</oddFooter></headerFooter>"
        );
        assert!(pages.printing("none").margins.is_empty());
    }
}
