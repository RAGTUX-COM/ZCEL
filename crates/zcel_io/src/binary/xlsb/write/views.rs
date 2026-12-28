//! Custom views as records: the way back from `../views.rs`.

use super::super::super::source::{Lost, is_set, whole};
use super::super::super::xml::Node;
use super::super::views::{BOOK, COMMENTS, OBJECTS, SHEET, VIEWS};
use super::records::{Put, Records};
use super::rules::{filter, guid};
use super::sheet::print_options;
use super::sheet::{breaks, cell, chart_page, header_footer, margins, page_setup, panes};
use crate::cells::unescape_excel;
use zcel_core::{CellRef, MAX_COLS, MAX_ROWS};

fn flags(node: &Node, of: &[(u8, &str, bool)]) -> u32 {
    of.iter()
        .map(|(bit, name, usual)| u32::from(is_set(node, name, *usual)) << bit)
        .sum()
}

fn state(node: &Node) -> u32 {
    match node.get("state") {
        Some("hidden") => 1,
        Some("veryHidden") => 2,
        _ => 0,
    }
}

/// The views of the workbook.
pub(super) fn book_views(root: &Node, out: &mut Records, lost: &mut Lost) {
    let list = root.child("customWorkbookViews").into_iter();
    for node in list.flat_map(|l| l.all("customWorkbookView")) {
        let Some(id) = node.get("guid").and_then(guid) else {
            lost.add(VIEWS);
            continue;
        };
        let place = |name: &str, usual| whole::<i32>(node, name).unwrap_or(usual);
        let mut data = Vec::new();
        for (start, size, usual) in [
            ("xWindow", "windowWidth", 1920),
            ("yWindow", "windowHeight", 1032),
        ] {
            let start = place(start, 0);
            data.i32(start);
            data.i32(start.saturating_add(place(size, usual).max(0)));
        }
        data.u32(whole(node, "activeSheetId").unwrap_or(1));
        data.u32(whole(node, "tabRatio").unwrap_or(600).min(1000));
        data.extend(id);
        let mut set = flags(node, &BOOK);
        for ((bit, words), name, usual) in
            [(COMMENTS, "showComments", 1), (OBJECTS, "showObjects", 0)]
        {
            let at = words.iter().position(|w| node.get(name) == Some(*w));
            set |= (at.unwrap_or(usual) as u32) << bit;
        }
        data.u16(whole(node, "mergeInterval").unwrap_or(u16::MAX));
        data.u32(set);
        data.wide(&unescape_excel(node.get("name").unwrap_or_default()));
        out.put(397, &data);
    }
}

/// How the worksheet with the number `sheet` looks in each view.
pub(super) fn sheet_views(root: &Node, sheet: u32, out: &mut Records, lost: &mut Lost) {
    each(root, [422, 425], out, lost, |node, id, out, lost| {
        let options = node.child("printOptions");
        let mut set = flags(node, &SHEET) | state(node) << 22;
        for (bit, name) in [
            (6, "horizontalCentered"),
            (7, "verticalCentered"),
            (8, "headings"),
            (9, "gridLines"),
        ] {
            set |= u32::from(options.is_some_and(|o| is_set(o, name, false))) << bit;
        }
        if let Some(pane) = node.child("pane") {
            for (bit, name) in [(17, "ySplit"), (18, "xSplit")] {
                set |= u32::from(pane.get(name).is_some_and(|size| size != "0")) << bit;
            }
        }
        set |= match node.get("view") {
            Some("pageBreakPreview") => 1 << 26,
            Some("pageLayout") => 2 << 26,
            _ => 0,
        };
        let mut data = id;
        data.u32(sheet);
        data.u32(whole(node, "scale").unwrap_or(100));
        data.u32(whole(node, "colorId").unwrap_or(64));
        data.u32(set);
        let corner = cell(node, "topLeftCell").unwrap_or(CellRef::new(0, 0));
        data.range([corner.row, corner.row, corner.col, corner.col]);
        out.put(423, &data);
        panes(node, out);
        breaks(node.child("rowBreaks"), [392, 393], MAX_COLS - 1, out);
        breaks(node.child("colBreaks"), [394, 395], MAX_ROWS - 1, out);
        margins(node, out);
        // Without them the view says nothing of how it is printed.
        if options.is_some() || node.child("pageMargins").is_some() {
            print_options(node, out);
        }
        page_setup(node, out);
        header_footer(node, out);
        if let Some(node) = node.child("autoFilter") {
            filter(node, out, lost);
        }
        out.mark(424);
    });
}

/// How the chart sheet with the number `sheet` looks in each view.
pub(super) fn chart_views(root: &Node, sheet: u32, out: &mut Records, lost: &mut Lost) {
    each(root, [653, 654], out, lost, |node, id, out, _| {
        let mut data = id;
        data.u32(sheet);
        data.u32(whole(node, "scale").unwrap_or(100));
        data.u32(state(node) | u32::from(is_set(node, "zoomToFit", false)) << 2);
        out.put(655, &data);
        margins(node, out);
        chart_page(node, out);
        header_footer(node, out);
        out.mark(656);
    });
}

/// Writes the views of a sheet between the records `ends`, `one` writing
/// each from its element and its GUID.
fn each(
    root: &Node,
    ends: [u16; 2],
    out: &mut Records,
    lost: &mut Lost,
    one: impl Fn(&Node, Vec<u8>, &mut Records, &mut Lost),
) {
    let list = root.child("customSheetViews").into_iter();
    let list: Vec<&Node> = list.flat_map(|l| l.all("customSheetView")).collect();
    if list.is_empty() {
        return;
    }
    out.mark(ends[0]);
    for node in list {
        match node.get("guid").and_then(guid) {
            Some(id) => one(node, id, out, lost),
            None => lost.add(VIEWS),
        }
    }
    out.mark(ends[1]);
}
