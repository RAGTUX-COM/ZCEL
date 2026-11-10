//! Split panes in an xlsx package: the `<pane>` of a sheet's first view
//! when it is split rather than frozen, with where its bars are (`xSplit`,
//! `ySplit`, in twentieths of a point), where the bottom-right pane is
//! scrolled to (`topLeftCell`, the view's own `topLeftCell` being the
//! top-left pane's), which pane is active, and a `<selection>` per pane.
//! Reading is in `layout.rs`; this writes them into the generated package.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read};

use zcel_core::{Book, CellRef, PaneId, PaneSplit, SheetView};

use crate::Error;
use crate::package::{Doc, WORKSHEET_ORDER, children, merge_children, rewrite_zip, split_element};

/// The panes a split makes, by the names files give them: the top-left
/// one always, then those its bars add.
fn panes(split: &PaneSplit) -> Vec<PaneId> {
    let mut out = vec![PaneId::TopLeft];
    if split.x > 0 {
        out.push(PaneId::TopRight);
    }
    if split.y > 0 {
        out.push(PaneId::BottomLeft);
    }
    if split.x > 0 && split.y > 0 {
        out.push(PaneId::BottomRight);
    }
    out
}

/// The pane the file names for `active`, given which bars there are: a
/// split with one bar has its panes in the top row or the left column.
fn file_pane(split: &PaneSplit) -> PaneId {
    PaneId::of(
        split.active.is_right() && split.x > 0,
        split.active.is_bottom() && split.y > 0,
    )
}

/// The children of a split first `<sheetView>`: the pane, then a
/// selection for each pane, the view's own in the active one.
pub(crate) fn view_children(split: &PaneSplit, view: &SheetView) -> String {
    let active = file_pane(split);
    let mut out = String::from("<pane");
    if split.x > 0 {
        out.push_str(&format!(r#" xSplit="{}""#, split.x));
    }
    if split.y > 0 {
        out.push_str(&format!(r#" ySplit="{}""#, split.y));
    }
    out.push_str(&format!(
        r#" topLeftCell="{}" activePane="{}" state="split"/>"#,
        view.top_left,
        active.file_name()
    ));
    for pane in panes(split) {
        let named = if pane == PaneId::TopLeft {
            String::new()
        } else {
            format!(r#" pane="{}""#, pane.file_name())
        };
        if pane == active {
            out.push_str(&format!(
                r#"<selection{named} activeCell="{}" sqref="{}"/>"#,
                view.active, view.selection
            ));
        } else if pane != PaneId::TopLeft {
            out.push_str(&format!("<selection{named}/>"));
        }
    }
    out
}

/// The generated package with each split sheet's first view split as the
/// book has it. The writer names its sheet parts `sheetN.xml` in tab
/// order; a frozen sheet keeps the writer's frozen pane.
pub(crate) fn with_splits(generated: &[u8], book: &Book) -> Result<Vec<u8>, Error> {
    let split_sheets: Vec<(usize, PaneSplit)> = book
        .sheet_ids()
        .into_iter()
        .enumerate()
        .filter(|(_, s)| book.frozen(*s).is_none())
        .filter_map(|(i, s)| Some((i, book.sheet_split(s)?)))
        .collect();
    if split_sheets.is_empty() {
        return Ok(generated.to_vec());
    }
    let zip_error = |e: zip::result::ZipError| Error::Xlsx(e.to_string());
    let mut zip = zip::ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let ids = book.sheet_ids();
    for (index, split) in split_sheets {
        let part = format!("xl/worksheets/sheet{}.xml", index + 1);
        let mut xml = String::new();
        if zip
            .by_name(&part)
            .ok()
            .and_then(|mut e| e.read_to_string(&mut xml).ok())
            .is_none()
        {
            continue;
        }
        let Some(doc) = Doc::parse(&xml) else {
            continue;
        };
        let view = book.sheet_view(ids[index]).unwrap_or_default();
        let views = doc
            .child("sheetViews")
            .map(|v| children(&v.xml))
            .unwrap_or_default();
        let Some((mut tag, _)) = views.first().and_then(|v| split_element(&v.xml)) else {
            continue;
        };
        if split.top_left == CellRef::new(0, 0) {
            tag.attrs.retain(|(k, _)| k != "topLeftCell");
        } else {
            tag.set("topLeftCell", split.top_left.to_string());
        }
        let mut all = vec![tag.to_xml(&view_children(&split, &view))];
        all.extend(views.into_iter().skip(1).map(|v| v.xml));
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "sheetViews",
            vec![format!("<sheetViews>{}</sheetViews>", all.concat())],
        );
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let out = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(part, out.into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::CellRange;

    #[test]
    fn a_split_view_writes_its_pane_and_selections() {
        let split = PaneSplit {
            x: 3000,
            y: 4500,
            top_left: "B3".parse().unwrap(),
            active: PaneId::BottomRight,
        };
        let view = SheetView {
            active: "G22".parse().unwrap(),
            selection: CellRange::single("G22".parse().unwrap()),
            top_left: "F20".parse().unwrap(),
        };
        assert_eq!(
            view_children(&split, &view),
            r#"<pane xSplit="3000" ySplit="4500" topLeftCell="F20" activePane="bottomRight" state="split"/><selection pane="topRight"/><selection pane="bottomLeft"/><selection pane="bottomRight" activeCell="G22" sqref="G22"/>"#
        );
        // One bar across: the panes are the top-left and the bottom-left.
        let rows = PaneSplit { x: 0, ..split };
        assert_eq!(
            view_children(&rows, &view),
            r#"<pane ySplit="4500" topLeftCell="F20" activePane="bottomLeft" state="split"/><selection pane="bottomLeft" activeCell="G22" sqref="G22"/>"#
        );
    }
}
