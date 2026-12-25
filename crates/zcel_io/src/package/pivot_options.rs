//! What PivotTable Options sets, read from a table's definition and its
//! cache's and written into them as Excel writes it (`PivotOptions` in
//! zcel_core says what each attribute is).

use zcel_core::{PivotOptions, PivotTable};

use super::pivots::{X14_NS, escape, flag, set_flag};
use super::{Child, Doc, Tag, children, local, split_element};
use crate::cells::unescape_excel;
use crate::charts::Node;

/// The extension of a `pivotTableDefinition` of Excel 2010.
const TABLE_EXT: &str = "{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}";

/// `indent` for no indent at all, one less than none.
const NO_INDENT: u32 = 127;

/// The options a table's definition gives, and its cache's.
pub(super) fn read(def: &Node, cache: Option<&Node>) -> PivotOptions {
    let number = |node: &Node, key: &str| node.attr(key).and_then(|v| v.parse::<u32>().ok());
    let text = |key: &str| def.attr(key).map(lines).unwrap_or_default();
    let ext = def
        .at(&["extLst"])
        .into_iter()
        .flat_map(|e| e.all("ext"))
        .find_map(|e| e.child("pivotTableDefinition"));
    let alt = |key: &str| {
        let written = ext.and_then(|e| e.attr(key));
        written.map(lines).unwrap_or_default()
    };
    PivotOptions {
        merge_labels: flag(def, "mergeItem", false),
        indent: match number(def, "indent") {
            // Left out, it is 1.
            None => 2,
            Some(NO_INDENT) => 0,
            Some(n) => n.saturating_add(1).min(PivotOptions::MAX_INDENT.into()) as u8,
        },
        filters_over: flag(def, "pageOverThenDown", false),
        filters_wrap: number(def, "pageWrap")
            .unwrap_or(0)
            .min(PivotOptions::MAX_WRAP),
        errors_as_text: flag(def, "showError", false),
        error_text: text("errorCaption"),
        empty_as_text: flag(def, "showMissing", true),
        empty_text: text("missingCaption"),
        preserve_formatting: flag(def, "preserveFormatting", true),
        custom_lists: flag(def, "customListSort", true),
        tooltips: flag(def, "showDataTips", true),
        print_buttons: flag(def, "printDrill", false),
        repeat_on_pages: flag(def, "itemPrintTitles", false),
        print_titles: flag(def, "fieldPrintTitles", false),
        show_details: flag(def, "enableDrill", true),
        alt_title: alt("altText"),
        alt_text: alt("altTextSummary"),
        save_data: cache.is_none_or(|c| flag(c, "saveData", true)),
        retain_items: cache
            .and_then(|c| number(c, "missingItemsLimit"))
            .map(|n| n.min(PivotOptions::MAX_RETAINED)),
    }
}

/// Text of an attribute with its lines parted by `\n` alone.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Text as Excel writes it into an attribute.
fn written(text: &str) -> String {
    escape(&lines(text).replace('\n', "\r\n"))
}

/// Sets the text `key` of `tag`, or takes it away when empty.
fn set_text(tag: &mut Tag, key: &str, text: &str) {
    if tag
        .get(key)
        .map(|t| lines(&unescape_excel(&t)))
        .unwrap_or_default()
        == text
    {
        return;
    }
    if text.is_empty() {
        tag.remove(key);
    } else {
        tag.set(key, written(text));
    }
}

/// The table definition `xml` with the options of `pivot`, whether it
/// shows the row "Values" among them. `None` when it has them already.
pub(super) fn with_options(xml: &str, pivot: &PivotTable) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let options = &pivot.options;
    let before = doc.root.attrs.clone();
    let root = &mut doc.root;
    for (key, want, default) in [
        ("mergeItem", options.merge_labels, false),
        ("pageOverThenDown", options.filters_over, false),
        ("showError", options.errors_as_text, false),
        ("showMissing", options.empty_as_text, true),
        ("preserveFormatting", options.preserve_formatting, true),
        ("customListSort", options.custom_lists, true),
        ("showDataTips", options.tooltips, true),
        ("printDrill", options.print_buttons, false),
        ("itemPrintTitles", options.repeat_on_pages, false),
        ("fieldPrintTitles", options.print_titles, false),
        ("enableDrill", options.show_details, true),
    ] {
        set_flag(root, key, want, default);
    }
    let mut set = |key: &str, value: u32, default: u32| {
        let now = root.get(key).and_then(|v| v.parse().ok());
        if now.unwrap_or(default) != value {
            root.set(key, value.to_string());
        }
    };
    set("pageWrap", options.filters_wrap, 0);
    set(
        "indent",
        match options.indent {
            0 => NO_INDENT,
            n => u32::from(n) - 1,
        },
        1,
    );
    set_text(root, "errorCaption", &options.error_text);
    set_text(root, "missingCaption", &options.empty_text);
    let same = doc.root.attrs == before;
    match with_extension(&mut doc, pivot) {
        Some(false) if same => None,
        _ => Some(doc.to_xml()),
    }
}

/// Puts what Excel 2010 added into the extension of `doc`: the row
/// "Values" and the alternative text. Says whether that changed it.
fn with_extension(doc: &mut Doc, pivot: &PivotTable) -> Option<bool> {
    let put = |tag: &mut Tag| {
        let before = tag.attrs.clone();
        set_flag(tag, "hideValuesRow", !pivot.values_row, false);
        set_text(tag, "altText", &pivot.options.alt_title);
        set_text(tag, "altTextSummary", &pivot.options.alt_text);
        tag.attrs != before
    };
    let mut ours = Tag::parse("<x14:pivotTableDefinition/>")?;
    let wanted = put(&mut ours);
    let new = format!(
        r#"<ext uri="{TABLE_EXT}" xmlns:x14="{X14_NS}">{}</ext>"#,
        ours.to_xml("")
    );
    let list = doc.children.iter_mut().find(|c| local(&c.name) == "extLst");
    let Some(list) = list else {
        if wanted {
            doc.children.push(Child {
                name: "extLst".to_owned(),
                xml: format!("<extLst>{new}</extLst>"),
            });
        }
        return Some(wanted);
    };
    let (list_tag, inner) = split_element(&list.xml)?;
    let mut exts: Vec<String> = Vec::new();
    let (mut found, mut changed) = (false, false);
    for ext in children(&list.xml) {
        let (ext_tag, _) = split_element(&ext.xml)?;
        let is = ext_tag.get("uri").as_deref() == Some(TABLE_EXT);
        let Some(child) = children(&ext.xml).into_iter().next().filter(|_| is) else {
            exts.push(ext.xml);
            continue;
        };
        found = true;
        let (mut tag, within) = split_element(&child.xml)?;
        changed |= put(&mut tag);
        exts.push(ext_tag.to_xml(&tag.to_xml(within)));
    }
    if !found {
        changed = wanted;
        exts = vec![new, inner.to_owned()];
    }
    if changed {
        list.xml = list_tag.to_xml(&exts.concat());
    }
    Some(changed)
}

/// Puts the cache's options into its definition.
pub(super) fn put_in_cache(root: &mut Tag, options: &PivotOptions) {
    set_flag(root, "saveData", options.save_data, true);
    match options.retain_items {
        Some(n) => root.set("missingItemsLimit", n.to_string()),
        None => root.remove("missingItemsLimit"),
    }
}

/// Whether a cache's definition says its records are not saved.
pub(super) fn leaves_records_out(cache: &str) -> bool {
    Tag::parse(cache).is_some_and(|t| matches!(t.get("saveData").as_deref(), Some("0" | "false")))
}

/// A cache definition no longer naming its records, which go.
pub(super) fn without_records(cache: &str) -> Option<String> {
    let mut doc = Doc::parse(cache)?;
    doc.root.attrs.retain(|(k, _)| !k.ends_with(":id"));
    Some(doc.to_xml())
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    const TABLE: &str = r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P" cacheId="1" itemPrintTitles="1" indent="0"><location ref="A3"/></pivotTableDefinition>"#;

    fn table() -> PivotTable {
        let sheet = Book::new().first_sheet();
        let mut table = PivotTable::new("P", sheet, "A3".parse().unwrap());
        table.values_row = true;
        table
    }

    /// What a definition says, read back.
    fn back(xml: &str) -> PivotOptions {
        let root = super::super::pivots::parsed(xml).unwrap();
        read(root.child("pivotTableDefinition").unwrap(), None)
    }

    #[test]
    fn options_are_written_only_where_they_differ() {
        let mut pivot = table();
        assert_eq!(with_options(TABLE, &pivot), None);
        assert_eq!(back(TABLE), pivot.options);
        pivot.values_row = false;
        pivot.options = PivotOptions {
            merge_labels: true,
            indent: 0,
            filters_over: true,
            filters_wrap: 2,
            errors_as_text: true,
            error_text: "n/a & \"none\"".to_owned(),
            empty_as_text: false,
            empty_text: "-".to_owned(),
            preserve_formatting: false,
            custom_lists: false,
            tooltips: false,
            print_buttons: true,
            repeat_on_pages: false,
            print_titles: true,
            show_details: false,
            alt_title: "Sales".to_owned(),
            alt_text: "By region\nand city".to_owned(),
            ..PivotOptions::default()
        };
        let xml = with_options(TABLE, &pivot).unwrap();
        assert!(xml.contains(r#"indent="127""#), "{xml}");
        assert!(xml.contains(r#"altTextSummary="By region_x000D__x000A_and city""#));
        assert!(xml.contains(r#"hideValuesRow="1""#));
        assert!(!xml.contains("itemPrintTitles"));
        assert_eq!(back(&xml), pivot.options);
        assert_eq!(with_options(&xml, &pivot), None);
        // And off again, no attribute stays.
        let plain = with_options(&xml, &table()).unwrap();
        assert_eq!(back(&plain), PivotOptions::default());
        assert!(!plain.contains("Caption") && !plain.contains("altText"));
    }
}
