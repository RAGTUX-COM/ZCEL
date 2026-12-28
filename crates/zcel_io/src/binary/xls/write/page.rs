//! What a sheet has for its pages, and what its protection allows.

use super::super::super::source::{is_set, links, number, whole};
use super::super::super::xlsb::IGNORED;
use super::super::super::xml::Node;
use super::records::{Put, Records};
use super::sheet::{cell, ranges};
use super::tokens::{COLS, ROWS};
use super::{BEYOND, PASSWORDS, Writer, bytes};
use crate::cells::unescape_excel;

/// The most breaks a record of them has.
const MOST_BREAKS: usize = 1026;

/// An older kind of password, 16 bits of it.
pub(super) fn password(node: &Node, name: &str) -> u16 {
    node.get(name)
        .and_then(|p| u16::from_str_radix(p, 16).ok())
        .unwrap_or(0)
}

impl Writer<'_> {
    /// Whether the headings and the grid are printed, which comes first.
    pub(super) fn page_flags(&self, root: &Node, out: &mut Records) {
        let nothing = Node::default();
        let options = root.child("printOptions").unwrap_or(&nothing);
        for (kind, name, usual) in [
            (0x002A, "headings", false),
            (0x002B, "gridLines", false),
            (0x0082, "gridLinesSet", true),
        ] {
            out.number(kind, is_set(options, name, usual).into());
        }
    }

    pub(super) fn page(&mut self, root: &Node, part_name: &str, out: &mut Records) {
        let nothing = Node::default();
        for (kind, name, last) in [
            (0x001B, "rowBreaks", COLS - 1),
            (0x001A, "colBreaks", ROWS - 1),
        ] {
            self.breaks(root.child(name), kind, last, out);
        }
        let texts = root.child("headerFooter");
        let text = |name: &str| {
            let text = texts.and_then(|t| t.child(name)).map(Node::text);
            // Excel keeps a carriage return as one more character.
            unescape_excel(&text.unwrap_or_default()).replace("\r\n", "\n")
        };
        for (kind, name) in [(0x0014, "oddHeader"), (0x0015, "oddFooter")] {
            let text = text(name);
            let mut data = Vec::new();
            if !text.is_empty() {
                data.long(&text);
            }
            out.put(kind, &data);
        }
        let options = root.child("printOptions").unwrap_or(&nothing);
        for (kind, name) in [(0x0083, "horizontalCentered"), (0x0084, "verticalCentered")] {
            out.number(kind, is_set(options, name, false).into());
        }
        let margins = root.child("pageMargins").unwrap_or(&nothing);
        for (kind, name, usual) in [
            (0x0026, "left", 0.7),
            (0x0027, "right", 0.7),
            (0x0028, "top", 0.75),
            (0x0029, "bottom", 0.75),
        ] {
            let value = number(margins, name).unwrap_or(usual);
            out.put(kind, &value.to_le_bytes());
        }
        let setup = root.child("pageSetup");
        // What the printer says of itself, as it is.
        let printer = setup.and_then(|node| node.get("r:id")).and_then(|id| {
            let link = links(self.archive, part_name).remove(id)?;
            bytes(self.archive, &link.target)
        });
        if let Some(printer) = printer {
            out.put(0x004D, &[&[0, 0], &printer[..]].concat());
        }
        self.setup(setup, margins, out);
        // Without them Excel has headers that keep off the margins.
        let node = texts.unwrap_or(&nothing);
        let mut data = vec![0; 16];
        data.u16(
            u16::from(is_set(node, "differentOddEven", false))
                | u16::from(is_set(node, "differentFirst", false)) << 1
                | u16::from(is_set(node, "scaleWithDoc", true)) << 2
                | u16::from(is_set(node, "alignWithMargins", true)) << 3,
        );
        let more = ["evenHeader", "evenFooter", "firstHeader", "firstFooter"].map(text);
        for text in &more {
            data.u16(text.encode_utf16().count().min(255) as u16);
        }
        for text in more.iter().filter(|t| !t.is_empty()) {
            let units = super::records::limited(text, 255);
            data.u16(units.len() as u16);
            data.units(&units);
        }
        out.newer(0x089C, &data);
        if root.child("legacyDrawingHF").is_some() {
            self.lost.add("pictures in headers and footers");
        }
        if root.child("picture").is_some() {
            self.lost.add("the picture behind a sheet");
        }
    }

    fn setup(&self, node: Option<&Node>, margins: &Node, out: &mut Records) {
        let nothing = Node::default();
        let set = node.is_some();
        let node = node.unwrap_or(&nothing);
        let orientation = node.get("orientation").unwrap_or("default");
        let comments = node.get("cellComments").unwrap_or("none");
        let errors = ["displayed", "blank", "dash", "NA"];
        let shown = node.get("errors").unwrap_or("displayed");
        let mut flags = errors.iter().position(|e| *e == shown).unwrap_or(0) as u16;
        flags <<= 10;
        for (bit, set) in [
            (0, node.get("pageOrder") == Some("overThenDown")),
            (1, orientation != "landscape"),
            // Nothing is said of the page, which is the printer's.
            (2, !set),
            (3, is_set(node, "blackAndWhite", false)),
            (4, is_set(node, "draft", false)),
            (5, comments != "none"),
            (6, orientation == "default"),
            (7, is_set(node, "useFirstPageNumber", false)),
            (9, comments == "atEnd"),
        ] {
            flags |= u16::from(set) << bit;
        }
        let mut data = Vec::new();
        data.u16(whole(node, "paperSize").unwrap_or(1));
        data.u16(whole(node, "scale").unwrap_or(100));
        let first = whole::<i32>(node, "firstPageNumber").unwrap_or(1);
        data.u16(first.clamp(-32_765, 32_767) as i16 as u16);
        data.u16(whole(node, "fitToWidth").unwrap_or(1));
        data.u16(whole(node, "fitToHeight").unwrap_or(1));
        data.u16(flags);
        for name in ["horizontalDpi", "verticalDpi"] {
            data.u16(whole(node, name).unwrap_or(600));
        }
        for name in ["header", "footer"] {
            data.f64(number(margins, name).unwrap_or(0.3));
        }
        data.u16(whole(node, "copies").unwrap_or(1));
        out.put(0x00A1, &data);
    }

    fn breaks(&mut self, node: Option<&Node>, kind: u16, last: u32, out: &mut Records) {
        let most = if kind == 0x001B { ROWS } else { COLS };
        let mut list = Vec::new();
        for node in node.into_iter().flat_map(|n| n.all("brk")) {
            // Excel works out the others by itself.
            if !is_set(node, "man", false) {
                continue;
            }
            let id = whole::<u32>(node, "id").unwrap_or(0);
            if id >= most || list.len() >= MOST_BREAKS {
                self.lost.add(BEYOND);
                continue;
            }
            let end = |name: &str, usual: u32| whole(node, name).unwrap_or(usual).min(last) as u16;
            list.push([id as u16, end("min", 0), end("max", last)]);
        }
        if list.is_empty() {
            return;
        }
        let mut data = Vec::new();
        data.u16(list.len() as u16);
        list.iter().flatten().for_each(|n| data.u16(*n));
        out.put(kind, &data);
    }

    /// That a sheet is protected; what it allows then is said at its end.
    pub(super) fn protection(&mut self, root: &Node, out: &mut Records) {
        let Some(node) = root
            .child("sheetProtection")
            // That of a sheet that is a chart has another word for it.
            .filter(|p| ["sheet", "content", "objects"].map(|n| is_set(p, n, false)) != [false; 3])
        else {
            return;
        };
        if is_set(node, "sheet", false) || is_set(node, "content", false) {
            out.number(0x0012, 1);
        } else if root.tag.name == "worksheet" {
            return;
        }
        for (kind, name) in [(0x00DD, "scenarios"), (0x0063, "objects")] {
            if is_set(node, name, false) {
                out.number(kind, 1);
            }
        }
        if node.get("hashValue").is_some() {
            self.lost.add(PASSWORDS);
        }
        let password = password(node, "password");
        if password != 0 {
            out.number(0x0013, password);
        }
    }

    /// What a protected sheet allows, the ranges it lets edit and the
    /// cells spared a check.
    pub(super) fn features(&mut self, root: &Node, out: &mut Records) {
        let nothing = Node::default();
        let node = root.child("sheetProtection").unwrap_or(&nothing);
        let mut allowed = 0;
        for (bit, (name, usual)) in [
            ("objects", false),
            ("scenarios", false),
            ("formatCells", true),
            ("formatColumns", true),
            ("formatRows", true),
            ("insertColumns", true),
            ("insertRows", true),
            ("insertHyperlinks", true),
            ("deleteColumns", true),
            ("deleteRows", true),
            ("selectLockedCells", false),
            ("sort", true),
            ("autoFilter", true),
            ("pivotTables", true),
            ("selectUnlockedCells", false),
        ]
        .into_iter()
        .enumerate()
        {
            allowed |= u32::from(!is_set(node, name, usual)) << bit;
        }
        let mut data = vec![2, 0, 1];
        data.u32(u32::MAX);
        data.u32(allowed);
        out.newer(0x0867, &data);
        let editable = root.child("protectedRanges").into_iter();
        for node in editable.flat_map(|p| p.all("protectedRange")) {
            if node.child("securityDescriptor").is_some()
                || node.get("securityDescriptor").is_some()
            {
                self.lost
                    .add("which accounts may edit a range without its password");
            }
            if node.get("hashValue").is_some() {
                self.lost.add(PASSWORDS);
            }
            let mut data = Vec::new();
            data.u32(0);
            data.u32(password(node, "password").into());
            data.long(&unescape_excel(node.get("name").unwrap_or_default()));
            self.feature(node, 2, &data, out);
        }
        let Some(ignored) = root.child("ignoredErrors") else {
            return;
        };
        let mut data = vec![3, 0, 1];
        data.u32(0);
        out.newer(0x0867, &data);
        for node in ignored.all("ignoredError") {
            let flags: u32 = IGNORED
                .iter()
                .enumerate()
                .map(|(bit, name)| u32::from(is_set(node, name, false)) << bit)
                .sum();
            self.feature(node, 3, &flags.to_le_bytes(), out);
        }
    }

    /// What is said of the cells an element is for.
    fn feature(&mut self, node: &Node, kind: u16, more: &[u8], out: &mut Records) {
        let cells = ranges(node.get("sqref").unwrap_or_default());
        // As many as a record has room for with the longest name.
        for cells in cells.chunks(900) {
            let mut data = Vec::new();
            data.u16(kind);
            data.extend([0; 5]);
            data.u16(cells.len() as u16);
            data.u32(if kind == 3 { more.len() as u32 } else { 0 });
            data.u16(0);
            cells.iter().for_each(|r| data.range(*r));
            data.extend(more);
            out.newer(0x0868, &data);
        }
    }

    pub(super) fn watches(&self, root: &Node, out: &mut Records) {
        let watches = root.child("cellWatches").into_iter();
        for at in watches
            .flat_map(|w| w.all("cellWatch"))
            .filter_map(|w| cell(w, "r"))
        {
            let mut data = Vec::new();
            data.u16(0x086C);
            // That a range follows, as in every record of one.
            data.u16(1);
            data.range([at.row, at.row, at.col, at.col]);
            data.u32(0);
            out.put(0x086C, &data);
        }
    }
}
