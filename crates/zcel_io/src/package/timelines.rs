//! Timelines in the package: the cache of each (`timelineCacheDefinition`),
//! which says what it filters and the dates chosen, and how each timeline
//! on a sheet looks (`timelines`), read into the book and written back.
//! Their frames are drawings (`drawings.rs`), and the filters they set are
//! their PivotTables' (`pivot_filters.rs`).
//!
//! As with slicers (`slicers.rs`), whose tools these are, a part that says
//! what the book does stays byte for byte as it was, one that changed is
//! changed in place, and a cache zcel cannot read stays with its timelines.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zip::ZipArchive;

use zcel_core::{
    Book, DateSystem, DrawingKind, PivotCompare, PivotLabelTest, SheetId, Timeline, TimelineCache,
    TimelineChoice, TimelineLevel,
};

use super::pivot_filters::{date_test, date_test_parts};
use super::pivots::{cache_date, cache_date_text, escape, parsed, set_flag};
use super::slicers::{
    Package, Zip, all_shown_in, as_children, cache_number, dir_of, drop_unnamed, is_na,
    list_in_ext, name_caches, named_by, numbered_cache, on, written_pivot_caches,
};
use super::{
    Child, Doc, Rels, Tag, WORKBOOK, WORKBOOK_ORDER, WORKBOOK_RELS, WORKSHEET_ORDER, children,
    local, malformed, merge_children, rels_part, required, sheet_entries, split_element, text,
    zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::charts::Node;

const CACHE_REL: &str = "http://schemas.microsoft.com/office/2011/relationships/timelineCache";
const CACHE_TYPE: &str = "application/vnd.ms-excel.timelineCache+xml";
const TIMELINES_REL: &str = "http://schemas.microsoft.com/office/2011/relationships/timeline";
const TIMELINES_TYPE: &str = "application/vnd.ms-excel.timeline+xml";
const X15_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// The extension of the workbook listing the caches, and that of a sheet
/// listing its timelines part.
const BOOK_EXT: &str = "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}";
const SHEET_EXT: &str = "{7E03D99C-DC04-49d9-9315-930204A7B6E9}";

/// What a cache part says.
#[derive(Debug, Clone, PartialEq)]
struct FileCache {
    name: String,
    field: String,
    /// The PivotTables it filters: each one's sheet id and name.
    tabs: Vec<(u32, String)>,
    pivot_cache: Option<u32>,
    test: Option<PivotLabelTest>,
    /// The first day and the first after the last, as 1900 serials.
    bounds: Option<(f64, f64)>,
}

/// The days an element's `startDate` and `endDate` name, as 1900 serials.
fn days(node: &Node) -> Option<(f64, f64)> {
    let day = |key: &str| Some(cache_date(node.attr(key)?)?.floor());
    Some((day("startDate")?, day("endDate")?))
}

impl FileCache {
    /// `None` for a cache zcel cannot read.
    fn parse(xml: &str, system: DateSystem) -> Option<Self> {
        let root = parsed(xml)?;
        let def = root.child("timelineCacheDefinition")?;
        let state = def.child("state")?;
        let number = |node: &Node, key: &str| node.attr(key)?.parse::<u32>().ok();
        let tabs = def.child("pivotTables").into_iter();
        let tabs = tabs
            .flat_map(|t| t.all("pivotTable"))
            .filter_map(|t| Some((number(t, "tabId")?, t.attr("name")?.to_owned())))
            .collect();
        let chosen = state.child("selection").and_then(days);
        let test = match (state.attr("filterType").unwrap_or("unknown"), chosen) {
            ("unknown", _) => None,
            (kind @ ("dateBetween" | "dateEqual"), Some((from, to))) => {
                Some(PivotLabelTest::Date {
                    compare: match kind {
                        "dateEqual" => PivotCompare::Equal,
                        _ => PivotCompare::Between,
                    },
                    value: system.from_1900(from),
                    high: system.from_1900(to),
                })
            }
            (kind, _) => Some(date_test(kind, def.child("timelinePivotFilter")?)?),
        };
        Some(Self {
            name: def.attr("name")?.to_owned(),
            field: def.attr("sourceName")?.to_owned(),
            tabs,
            pivot_cache: number(state, "pivotCacheId"),
            test,
            bounds: state.child("bounds").and_then(days),
        })
    }

    /// The part saying this, over the file's `old` where there is one.
    /// `field` is where its field is among those of its tables, `turn` its
    /// filter's number there and `today` a 1900 serial.
    fn write(
        &self,
        old: Option<&str>,
        (field, turn): (usize, u32),
        system: DateSystem,
        today: f64,
    ) -> Option<String> {
        let mut doc = match old {
            Some(old) => Doc::parse(old)?,
            None => Doc {
                prolog: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
                    .to_owned(),
                root: Tag {
                    name: "timelineCacheDefinition".to_owned(),
                    attrs: vec![("xmlns".to_owned(), X15_NS.to_owned())],
                },
                children: Vec::new(),
            },
        };
        doc.root.set("name", escape(&self.name));
        doc.root.set("sourceName", escape(&self.field));
        let mut out: Vec<String> = Vec::new();
        if !self.tabs.is_empty() {
            let tab = |(tab, name): &(u32, String)| {
                format!(r#"<pivotTable tabId="{tab}" name="{}"/>"#, escape(name))
            };
            let tabs: String = self.tabs.iter().map(tab).collect();
            out.push(format!("<pivotTables>{tabs}</pivotTables>"));
        }
        let mut state = match doc.child("state") {
            Some(state) => split_element(&state.xml)?.0,
            None => Tag {
                name: "state".to_owned(),
                attrs: Vec::new(),
            },
        };
        let was = doc.child("state").map(|s| children(&s.xml));
        let was = was.unwrap_or_default().into_iter();
        let dated = |name: &str, from: f64, to: f64| {
            let (from, to) = (cache_date_text(from), cache_date_text(to));
            format!(r#"<{name} startDate="{from}" endDate="{to}"/>"#)
        };
        let mut parts: Vec<String> = Vec::new();
        let (mut kind, mut filter, mut single) = ("unknown".to_owned(), None, true);
        if let Some(test) = &self.test {
            let (name, column, run) = date_test_parts(test, today)?;
            let run = match test {
                PivotLabelTest::Date { .. } => {
                    run.map(|(from, to)| (system.to_1900(from), system.to_1900(to)))
                }
                _ => run,
            };
            single = run.is_some();
            parts.extend(run.map(|(from, to)| dated("selection", from, to)));
            if !matches!(&*name, "dateBetween" | "dateEqual") {
                // The filter's elements are of the main namespace.
                let column = column.replace("</", "\u{1}").replace('<', "<x:");
                let column = column.replace('\u{1}', "</x:");
                filter = Some(format!(
                    r#"<timelinePivotFilter fld="{field}" id="{turn}"><autoFilter ref="A1"><x:filterColumn xmlns:x="{MAIN_NS}" colId="0">{column}</x:filterColumn></autoFilter></timelinePivotFilter>"#
                ));
            }
            kind = name;
        }
        for child in was {
            match local(&child.name) {
                "selection" => {}
                // Excel's first bound has the time of the first date.
                "bounds" => {
                    let node = parsed(&child.xml);
                    let node = node.as_ref().and_then(|n| n.children.first());
                    if node.and_then(days) == self.bounds {
                        parts.push(child.xml);
                    }
                }
                _ => parts.push(child.xml),
            }
        }
        let has_bounds = parts.iter().any(|p| p.contains("bounds "));
        if let (Some((from, to)), false) = (self.bounds, has_bounds) {
            let at = usize::from(parts.first().is_some_and(|p| p.starts_with("<selection")));
            parts.insert(at, dated("bounds", from, to));
        }
        set_flag(&mut state, "singleRangeFilterState", single, true);
        for version in ["minimalRefreshVersion", "lastRefreshVersion"] {
            if state.get(version).is_none() {
                state.set(version, "6");
            }
        }
        if let Some(id) = self.pivot_cache {
            state.set("pivotCacheId", id.to_string());
        }
        state.set("filterType", kind);
        out.push(state.to_xml(&parts.concat()));
        out.extend(filter);
        let ours = ["pivotTables", "state", "timelinePivotFilter"];
        let others = doc
            .children
            .iter()
            .filter(|c| !ours.contains(&local(&c.name)));
        out.extend(others.map(|c| c.xml.clone()));
        doc.children = as_children(out);
        Some(doc.to_xml())
    }
}

/// A timeline as the timelines part of its sheet has it.
fn read_timeline(node: &Node) -> Option<Timeline> {
    let name = node.attr("name")?;
    let mut timeline = Timeline::new(
        name,
        node.attr("cache")?,
        node.attr("caption").unwrap_or(name),
    );
    timeline.show_header = on(node, "showHeader", true);
    timeline.show_label = on(node, "showSelectionLabel", true);
    timeline.show_level = on(node, "showTimeLevel", true);
    timeline.show_bar = on(node, "showHorizontalScrollbar", true);
    timeline.level = level(node, "level");
    timeline.scroll = node
        .attr("scrollPosition")
        .and_then(cache_date)
        .map(f64::floor);
    timeline.style = node.attr("style").map(str::to_owned);
    timeline.file_name = Some(name.to_owned());
    Some(timeline)
}

fn level(node: &Node, key: &str) -> TimelineLevel {
    let number = node.attr(key).and_then(|v| v.parse().ok());
    number
        .and_then(TimelineLevel::from_number)
        .unwrap_or_default()
}

/// A timeline's element, over the file's `old` where there is one: that
/// one as it is when it says the same. `chosen` is the level its choice is
/// whole in, if it is a run of days.
fn timeline_xml(
    timeline: &Timeline,
    chosen: Option<TimelineLevel>,
    old: Option<&str>,
) -> Option<String> {
    let chosen = chosen.unwrap_or(timeline.level);
    let (mut tag, inner) = match old {
        Some(old) => {
            let root = parsed(old)?;
            let node = root.children.first()?;
            let now = Timeline {
                file_name: Some(timeline.name.clone()),
                ..timeline.clone()
            };
            if read_timeline(node)? == now && level(node, "selectionLevel") == chosen {
                return Some(old.to_owned());
            }
            split_element(old)?
        }
        None => (
            Tag {
                name: "timeline".to_owned(),
                attrs: Vec::new(),
            },
            "",
        ),
    };
    tag.set("name", escape(&timeline.name));
    tag.set("cache", escape(&timeline.cache));
    tag.set("caption", escape(&timeline.caption));
    set_flag(&mut tag, "showHeader", timeline.show_header, true);
    set_flag(&mut tag, "showSelectionLabel", timeline.show_label, true);
    set_flag(&mut tag, "showTimeLevel", timeline.show_level, true);
    set_flag(&mut tag, "showHorizontalScrollbar", timeline.show_bar, true);
    tag.set("level", timeline.level.number().to_string());
    tag.set("selectionLevel", chosen.number().to_string());
    if let Some(day) = timeline.scroll {
        tag.set("scrollPosition", cache_date_text(day));
    }
    match &timeline.style {
        Some(style) => tag.set("style", escape(style)),
        None => tag.remove("style"),
    }
    Some(tag.to_xml(inner))
}

/// Whether a timeline can be written: one whose PivotTables are all gone
/// and whose cache no file has yet has no data to name.
pub(super) fn is_writable(book: &Book, timeline: &Timeline) -> bool {
    book.timeline_cache(&timeline.cache)
        .is_some_and(|c| cache_is_writable(book, c))
}

fn cache_is_writable(book: &Book, cache: &TimelineCache) -> bool {
    cache.part.is_some() || !book.timeline_pivots(&cache.name).is_empty()
}

/// The numbers of the pivot caches that timelines connected to no
/// PivotTable still name.
pub(super) fn wanted_numbers(zip: &mut Zip<'_>, book: &Book) -> Vec<u32> {
    book.timeline_caches()
        .iter()
        .filter(|c| book.timeline_pivots(&c.name).is_empty())
        .filter_map(|c| {
            let root = parsed(&text(zip, c.part.as_deref()?)?)?;
            let state = root.at(&["timelineCacheDefinition", "state"])?;
            state.attr("pivotCacheId")?.parse().ok()
        })
        .collect()
}

// ---- Reading -----------------------------------------------------------

/// Puts the package's timelines in the book, whose PivotTables and drawings
/// are already in it. `None` if the package cannot be read.
pub(crate) fn read(
    archive: &Archive,
    book: &mut Book,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<()> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let parts: Vec<String> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind == CACHE_REL && !r.external)
        .map(|r| r.part("xl"))
        .collect();
    if parts.is_empty() {
        return Some(());
    }
    let sheets = sheet_entries(&workbook, &rels);
    let sheet_of = |tab: u32| {
        let entry = sheets.iter().find(|s| s.sheet_id == tab)?;
        sheet_named(&entry.name)
    };
    let mut pivots = book.pivot_tables().to_vec();
    let mut caches: Vec<TimelineCache> = Vec::new();
    for part in parts {
        let Some(xml) = archive.read_entry(&part) else {
            continue;
        };
        let known = FileCache::parse(&xml, book.date_system()).and_then(|file| {
            // Every table it names, by its place among the book's.
            let connected: Vec<usize> = file
                .tabs
                .iter()
                .map(|(tab, name)| {
                    let sheet = sheet_of(*tab)?;
                    pivots.iter().position(|p| {
                        let mut fields = p.fields.iter();
                        p.sheet == sheet
                            && p.name == *name
                            && fields.any(|f| f.name.eq_ignore_ascii_case(&file.field))
                    })
                })
                .collect::<Option<_>>()?;
            let mut cache = TimelineCache::new(&file.name, &file.field);
            cache.bounds = file.bounds;
            if connected.is_empty() {
                cache.kept = file.test;
            }
            for index in connected {
                pivots[index].timelines.push(file.name.clone());
            }
            Some(cache)
        });
        let mut cache = match known {
            Some(cache) => cache,
            None => {
                let name = Doc::parse(&xml).and_then(|d| d.root.get("name"));
                let Some(name) = name else {
                    continue;
                };
                TimelineCache::new(&name, "")
            }
        };
        cache.part = Some(part);
        cache.bare = true;
        caches.push(cache);
    }
    book.set_pivot_tables(pivots);

    for entry in &sheets {
        let Some(sheet) = sheet_named(&entry.name) else {
            continue;
        };
        let rels = archive
            .read_entry(&rels_part(&entry.part))
            .and_then(|x| Rels::parse(&x));
        let mut looks: HashMap<String, Timeline> = HashMap::new();
        for rel in rels.iter().flat_map(Rels::all) {
            if rel.kind != TIMELINES_REL || rel.external {
                continue;
            }
            let node = archive
                .read_entry(&rel.part(dir_of(&entry.part)))
                .and_then(|x| parsed(&x));
            let node = node.as_ref().and_then(|n| n.child("timelines"));
            for timeline in node.into_iter().flat_map(|n| n.all("timeline")) {
                if let Some(timeline) = read_timeline(timeline) {
                    looks.insert(timeline.name.clone(), timeline);
                }
            }
        }
        let shown: Vec<_> = book
            .drawings(sheet)
            .filter(|d| matches!(&d.kind, DrawingKind::Other(kind) if &**kind == "graphicFrame"))
            .filter_map(|d| Some((d.id, named_by("timeslicer", &d.source.as_ref()?.0)?)))
            .collect();
        for (id, name) in shown {
            let Some(timeline) = looks.get(&name).cloned() else {
                continue;
            };
            let cache = caches
                .iter_mut()
                .find(|c| c.name == timeline.cache && !c.field.is_empty());
            if let Some(cache) = cache {
                cache.bare = false;
                looks.remove(&name);
                book.set_drawing_kind(sheet, id, DrawingKind::Timeline(Arc::new(timeline)));
            }
        }
        // Those of a data model and those in groups.
        book.keep_slicer_names(looks.into_keys());
    }
    // The name each cache has in the workbook is nobody's to see.
    for cache in &caches {
        let stands_for_nothing = book
            .names()
            .iter()
            .any(|n| n.scope().is_none() && n.name() == cache.name && is_na(n.formula()));
        if stands_for_nothing {
            book.remove_name(&cache.name, None);
        }
    }
    book.set_timeline_caches(caches);
    Some(())
}

// ---- Writing -----------------------------------------------------------

/// `package`, which holds the book's PivotTables and drawings, with its
/// timelines as the book has them.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let mut workbook =
        Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    if book.timeline_caches().is_empty() && !rels.all().iter().any(|r| r.kind == CACHE_REL) {
        return Ok(package);
    }
    let mut out = Package::over(zip)?;
    let entries = sheet_entries(&workbook, &rels);
    let pivot_caches = written_pivot_caches(&mut out, &entries);
    let tab_ids: Vec<u32> = entries.iter().map(|e| e.sheet_id).collect();
    let system = book.date_system();

    let mut in_file: Vec<(String, String, Option<String>)> = Vec::new();
    for rel in rels.all().into_iter().filter(|r| r.kind == CACHE_REL) {
        let part = rel.part("xl");
        let name = out
            .read(&part)
            .and_then(|x| Doc::parse(&x)?.root.get("name"));
        in_file.push((rel.id, part, name));
    }
    let mut listed: Vec<String> = Vec::new();
    let mut written: Vec<&str> = Vec::new();
    for cache in book.timeline_caches() {
        if !cache_is_writable(book, cache) {
            continue;
        }
        let had = in_file
            .iter()
            .position(|(_, _, name)| name.as_deref() == Some(&*cache.name));
        if cache.field.is_empty() {
            if let Some(at) = had {
                listed.push(in_file.remove(at).0);
                written.push(&cache.name);
            }
            continue;
        }
        let old = had.and_then(|at| out.read(&in_file[at].1));
        let was = old.as_deref().and_then(|x| FileCache::parse(x, system));
        let Some(now) = file_cache(
            &mut out,
            book,
            cache,
            was.as_ref(),
            &tab_ids,
            &pivot_caches,
            &rels,
        ) else {
            continue;
        };
        // Where its field is, and the number of the filter on it.
        let filter = book.timeline_pivots(&cache.name).into_iter().find_map(|i| {
            let pivot = &book.pivot_tables()[i];
            let mut fields = pivot.fields.iter();
            let at = fields.position(|f| f.name.eq_ignore_ascii_case(&cache.field))?;
            let set = pivot.fields[at].label_filter.as_ref()?;
            Some((at, set.turn))
        });
        let xml = |old: Option<&str>| {
            now.write(old, filter.unwrap_or((0, 1)), system, book.today())
                .ok_or_else(|| malformed(&cache.name))
        };
        let rid = match had {
            Some(at) => {
                let (rid, part, _) = in_file.remove(at);
                if was.as_ref() != Some(&now) {
                    out.write(&part, xml(old.as_deref())?);
                }
                rid
            }
            None => {
                let part = out.add("xl/timelineCaches/timelineCache", CACHE_TYPE, xml(None)?);
                let rid = rels.fresh_id();
                rels.add(&rid, CACHE_REL, part.strip_prefix("xl/").unwrap_or(&part));
                rid
            }
        };
        listed.push(rid);
        written.push(&cache.name);
    }
    let (mut gone, mut dropped) = (Vec::new(), Vec::new());
    for (rid, part, name) in in_file {
        // A part nothing can be read of is left alone.
        let Some(name) = name else {
            continue;
        };
        rels.remove(|r| r.id == rid);
        out.remove(&part);
        gone.push(name);
        dropped.push(rid);
    }

    for (entry, sheet) in entries.iter().zip(book.sheet_ids()) {
        write_sheet(&mut out, book, sheet, &entry.part, &written)?;
    }
    let sheet_parts: Vec<&str> = entries.iter().map(|e| &*e.part).collect();
    drop_unnamed(&mut out, &sheet_parts, TIMELINES_REL, "xl/timelines/");

    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let list = with_list(
        &workbook,
        BOOK_EXT,
        ("x15:timelineCacheRefs", "x15:timelineCacheRef"),
        &listed.iter().map(String::as_str).collect::<Vec<_>>(),
        &dropped.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    replace.extend(list.map(|l| ("extLst", l)));
    name_caches(&workbook, &written, &gone, &mut replace);
    if !replace.is_empty() {
        let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
        workbook.children = as_children(body);
        out.write(WORKBOOK, workbook.to_xml());
    }
    out.write(WORKBOOK_RELS, rels.to_xml());
    Ok(out.finish()?.unwrap_or(package))
}

/// The `extLst` of a part with the relationships `add` listed in its
/// extension `uri` and `drop` not, if that is another than it has. The
/// names are the list's and that of each element in it.
fn with_list(
    doc: &Doc,
    uri: &str,
    (list, item): (&str, &str),
    add: &[&str],
    drop: &[&str],
) -> Option<Vec<String>> {
    let mut exts: Vec<Child> = doc
        .child("extLst")
        .map(|e| children(&e.xml))
        .unwrap_or_default();
    let before: Vec<String> = exts.iter().map(|e| e.xml.clone()).collect();
    list_in_ext(&mut exts, uri, (list, X15_NS), (item, X15_NS), add, drop);
    let after: Vec<String> = exts.into_iter().map(|e| e.xml).collect();
    (after != before).then(|| match after.is_empty() {
        true => Vec::new(),
        false => vec![format!("<extLst>{}</extLst>", after.concat())],
    })
}

/// What the part of `cache` is to say, `was` being what the file's says.
/// `None` if what it filters is not in the package.
fn file_cache(
    out: &mut Package<'_>,
    book: &Book,
    cache: &TimelineCache,
    was: Option<&FileCache>,
    tab_ids: &[u32],
    pivot_caches: &HashMap<(u32, String), String>,
    rels: &Rels,
) -> Option<FileCache> {
    let mut tabs: Vec<(u32, String)> = Vec::new();
    for index in book.timeline_pivots(&cache.name) {
        let pivot = &book.pivot_tables()[index];
        let tab = *tab_ids.get(book.sheet_index(pivot.sheet)?)?;
        tabs.push((tab, pivot.name.clone()));
    }
    // Tables of one cache alone, as Excel has them.
    if let Some(first) = tabs.first().and_then(|t| pivot_caches.get(t)) {
        tabs.retain(|t| pivot_caches.get(t) == Some(first));
    }
    if let Some(was) = was {
        let place = |t: &(u32, String)| was.tabs.iter().position(|w| w == t);
        tabs.sort_by_key(|t| place(t).unwrap_or(was.tabs.len()));
    }
    let part = match tabs.first() {
        Some(tab) => pivot_caches.get(tab)?.clone(),
        None => numbered_cache(out, rels, was?.pivot_cache?)?,
    };
    Some(FileCache {
        name: cache.name.clone(),
        field: cache.field.clone(),
        tabs,
        pivot_cache: Some(cache_number(out, &part, pivot_caches.values())?),
        test: book
            .timeline_test(cache)
            .filter(PivotLabelTest::is_of_dates)
            .map(|t| match t {
                // The second day of one is the first, whatever it was read as.
                PivotLabelTest::Date { compare, value, .. } if !compare.takes_two() => {
                    let high = was.and_then(|w| w.test.as_ref()).and_then(|w| match w {
                        PivotLabelTest::Date { high, .. } => Some(*high),
                        _ => None,
                    });
                    PivotLabelTest::Date {
                        compare,
                        value,
                        high: high.unwrap_or(value),
                    }
                }
                other => other,
            }),
        bounds: book.timeline_bounds(cache),
    })
}

/// Writes a sheet's timelines into its timelines part, and lists it in the
/// sheet.
fn write_sheet(
    out: &mut Package<'_>,
    book: &Book,
    sheet: SheetId,
    sheet_part: &str,
    written: &[&str],
) -> Result<(), Error> {
    let rels_name = rels_part(sheet_part);
    let rels_xml = out.read(&rels_name);
    let mut rels = match &rels_xml {
        Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&rels_name))?,
        None => Rels::empty(),
    };
    let mut ours: Vec<&Arc<Timeline>> = book
        .drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Timeline(t) if written.contains(&&*t.cache) => Some(t),
            _ => None,
        })
        .collect();
    let parts: Vec<(String, String)> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind == TIMELINES_REL && !r.external)
        .map(|r| (r.id.clone(), r.part(dir_of(sheet_part))))
        .collect();
    if ours.is_empty() && parts.is_empty() {
        return Ok(());
    }
    let chosen = |t: &Timeline| match book.timeline_shown(&t.cache)?.choice {
        TimelineChoice::Days(from, to) => Some(TimelineLevel::of_range(from, to)),
        _ => None,
    };
    let sheet_xml = out.read(sheet_part).ok_or_else(|| malformed(sheet_part))?;
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(sheet_part))?;
    // The timelines zcel does not know stay while their frames do.
    let drawn: HashSet<String> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind.ends_with("/drawing"))
        .filter_map(|r| Doc::parse(&out.read(&r.part(dir_of(sheet_part)))?))
        .flat_map(|d| d.children)
        .flat_map(|c| all_shown_in("timeslicer", &c.xml))
        .collect();
    let (mut listed, mut drop) = (None::<String>, Vec::new());
    for (rid, part) in &parts {
        let xml = out.read(part).ok_or_else(|| malformed(part))?;
        let mut timelines = Doc::parse(&xml).ok_or_else(|| malformed(part))?;
        if timelines.children.is_empty() {
            // Nothing in it is the book's: it may stand for a damaged one.
            continue;
        }
        let mut kept: Vec<String> = Vec::new();
        for child in &timelines.children {
            let name =
                parsed(&child.xml).and_then(|n| Some(n.children.first()?.attr("name")?.to_owned()));
            let Some(name) = name.filter(|_| local(&child.name) == "timeline") else {
                kept.push(child.xml.clone());
                continue;
            };
            let was = |t: &Timeline| t.file_name.as_deref() == Some(&*name);
            let own = ours
                .iter()
                .position(|t| t.name == name)
                .or_else(|| ours.iter().position(|t| was(t)));
            if let Some(at) = own {
                let timeline = ours.remove(at);
                kept.extend(timeline_xml(timeline, chosen(timeline), Some(&child.xml)));
            } else if drawn.contains(&name) && !book.timelines().any(|(_, _, t)| t.name == name) {
                kept.push(child.xml.clone());
            }
        }
        if listed.is_none() {
            // New ones go in the first part.
            let new = ours.drain(..);
            kept.extend(new.filter_map(|t| timeline_xml(t, chosen(t), None)));
        }
        if kept.is_empty() {
            rels.remove(|r| r.id == *rid);
            out.remove(part);
            drop.push(rid.clone());
            continue;
        }
        timelines.children = as_children(kept);
        out.write(part, timelines.to_xml());
        listed.get_or_insert(rid.clone());
    }
    let new: String = ours
        .iter()
        .filter_map(|t| timeline_xml(t, chosen(t), None))
        .collect();
    if !new.is_empty() {
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<timelines xmlns=\"{X15_NS}\">{new}</timelines>"
        );
        let part = out.add("xl/timelines/timeline", TIMELINES_TYPE, xml);
        let rid = rels.fresh_id();
        let file = part.rsplit('/').next().unwrap_or(&part);
        rels.add(&rid, TIMELINES_REL, &format!("../timelines/{file}"));
        listed = Some(rid);
    }
    let list = with_list(
        &doc,
        SHEET_EXT,
        ("x15:timelineRefs", "x15:timelineRef"),
        &listed.as_deref().into_iter().collect::<Vec<_>>(),
        &drop.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    if let Some(list) = list {
        let replace = BTreeMap::from([("extLst", list)]);
        doc.children = as_children(merge_children(&doc.children, &replace, WORKSHEET_ORDER));
        out.write(sheet_part, doc.to_xml());
    }
    if rels_xml.is_some() || !rels.all().is_empty() {
        out.write(&rels_name, rels.to_xml());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CACHE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<timelineCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" xmlns:xr10="http://schemas.microsoft.com/office/spreadsheetml/2016/revision10" name="NativeTimeline_When" xr10:uid="{5879D88F-6653-4EF1-8001-18E5EDDE37D1}" sourceName="When"><pivotTables><pivotTable tabId="2" name="One"/><pivotTable tabId="2" name="Two"/></pivotTables><state minimalRefreshVersion="6" lastRefreshVersion="6" pivotCacheId="264511113" filterType="dateBetween"><selection startDate="2024-02-10T00:00:00" endDate="2024-05-02T00:00:00"/><bounds startDate="2024-01-01T06:00:00" endDate="2026-01-01T00:00:00"/></state></timelineCacheDefinition>"#;
    const SYSTEM: DateSystem = DateSystem::From1900;

    #[test]
    fn a_cache_part_says_what_it_is_given_and_keeps_the_rest() {
        let write = |cache: &FileCache, old| cache.write(old, (2, 9), SYSTEM, 46380.).unwrap();
        let mut cache = FileCache::parse(CACHE, SYSTEM).unwrap();
        assert_eq!(cache.tabs.len(), 2);
        assert_eq!(cache.bounds, Some((45292., 46023.)));
        assert_eq!(write(&cache, Some(CACHE)), CACHE);
        // Without a filter, and with one that is not a run of days, which
        // has its own element.
        cache.test = None;
        let xml = write(&cache, Some(CACHE));
        assert!(
            xml.contains(r#"filterType="unknown"><bounds startDate="2024-01-01T06:00:00""#),
            "{xml}"
        );
        assert!(xml.contains("5879D88F-6653"));
        assert_eq!(FileCache::parse(&xml, SYSTEM).unwrap(), cache);
        cache.test = Some(PivotLabelTest::Date {
            compare: PivotCompare::Less,
            value: 45352.,
            high: 0.,
        });
        let xml = write(&cache, Some(&xml));
        assert!(
            xml.contains(r#"<state singleRangeFilterState="0""#)
                || xml.contains(r#" singleRangeFilterState="0""#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<timelinePivotFilter fld="2" id="9"><autoFilter ref="A1"><x:filterColumn xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" colId="0"><x:customFilters><x:customFilter operator="lessThan" val="45352"/></x:customFilters></x:filterColumn></autoFilter></timelinePivotFilter>"#),
            "{xml}"
        );
        assert_eq!(FileCache::parse(&xml, SYSTEM).unwrap(), cache);
        assert_eq!(
            FileCache::parse(&write(&cache, None), SYSTEM).unwrap(),
            cache
        );
        // The days of a book that counts from 1904.
        let early = FileCache::parse(CACHE, DateSystem::From1904).unwrap();
        let Some(PivotLabelTest::Date { value, .. }) = early.test else {
            panic!("no dates");
        };
        assert_eq!(value, 45332. - 1462.);
    }

    #[test]
    fn a_timeline_s_element_is_changed_in_place() {
        let old = r#"<timeline name="When" xr10:uid="{F53FEA8D}" cache="NativeTimeline_When" caption="When" level="2" selectionLevel="3" scrollPosition="2024-01-01T00:00:00"/>"#;
        let mut t = read_timeline(parsed(old).unwrap().children.first().unwrap()).unwrap();
        assert_eq!(t.scroll, Some(45292.));
        let days = Some(TimelineLevel::Days);
        assert_eq!(timeline_xml(&t, days, Some(old)).unwrap(), old);
        t.level = TimelineLevel::Quarters;
        t.show_bar = false;
        t.style = Some("TimeSlicerStyleDark2".to_owned());
        let new = timeline_xml(&t, None, Some(old)).unwrap();
        for part in [
            r#"{F53FEA8D}"#,
            r#"level="1" selectionLevel="1""#,
            r#"showHorizontalScrollbar="0""#,
            r#"style="TimeSlicerStyleDark2""#,
        ] {
            assert!(new.contains(part), "{new}");
        }
    }
}
