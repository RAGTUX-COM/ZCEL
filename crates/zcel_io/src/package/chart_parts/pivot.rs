//! What a chart part says of the PivotTable its chart is of: the table
//! (`pivotSource`), how the chart draws each series the table can give it
//! (`pivotFmts`), which buttons of the table's fields it shows
//! (`pivotOptions`) and, in its series, what Excel reads of the table: the
//! whole columns in the formulas, and in the caches only what is drawn.
//! Each written as Excel 365 writes it.

use zcel_core::Book;
use zcel_core::chart::{Chart, Datum, PivotLink, Series, Source};

use super::super::{Child, Doc, children, local, split_element};
use super::edits::find;
use super::{child, declared, namespaces, num, rebuilt, shape, with_val};

const OPTIONS: &str = "{781A3756-C4B2-4CAC-9D66-4F8BD8637D16}";
const OPTIONS_16: &str = "{E28EC0CA-F0BB-4C9C-879D-F8772B89E7AC}";
const C14_NS: &str = "http://schemas.microsoft.com/office/drawing/2007/8/2/chart";
const C16_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/chart";
/// What a chart space holds after the table it is of, and what a chart
/// holds after its formats.
const AFTER_SOURCE: &[&str] = &["protection", "chart"];
const AFTER_FORMATS: &[&str] = &["view3D", "floor", "sideWall", "backWall", "plotArea"];

/// `chart`, a PivotChart, with the slots of `xml` once each series is
/// where the chart has it, and that part: a series that is shown at
/// another place than the file has it takes along all the file says of it.
/// `None` when they are where they were.
pub(super) fn arranged(xml: &str, chart: &Chart) -> Option<(String, Chart)> {
    let was = crate::charts::read(xml, chart.accents)?;
    let slot = |s: &Series| s.values.as_ref().and_then(|v| v.slot);
    // By the index of each series, the index the file has it at.
    let from: Vec<(u32, Option<u32>)> = chart
        .all_series()
        .map(|s| {
            let old = slot(s).and_then(|n| was.all_series().find(|o| slot(o) == Some(n)));
            (s.index, old.map(|o| o.index))
        })
        .collect();
    let moves = from.iter().any(|(new, old)| old.is_some_and(|o| o != *new));
    if !moves || was.plots.len() != chart.plots.len() {
        return None;
    }
    let mut doc = Doc::parse(xml)?;
    let at = find(&doc.children, "chart")?;
    let mut kids = children(&doc.children[at].xml);
    let area_at = find(&kids, "plotArea")?;
    let mut area = children(&kids[area_at].xml);
    let plots: Vec<usize> = (0..area.len())
        .filter(|&i| local(&area[i].name).ends_with("Chart"))
        .collect();
    if plots.len() != chart.plots.len() {
        return None;
    }
    let mut theirs: Vec<(u32, String)> = Vec::new();
    for &i in &plots {
        for ser in children(&area[i].xml) {
            if local(&ser.name) == "ser" {
                let parts = children(&ser.xml);
                let idx = super::val_of(&parts[find(&parts, "idx")?].xml)?;
                theirs.push((idx.parse().ok()?, ser.xml));
            }
        }
    }
    for (&i, plot) in plots.iter().zip(&chart.plots) {
        let parts = children(&area[i].xml);
        let first = find(&parts, "ser").unwrap_or_else(|| {
            let before = [
                "barDir",
                "grouping",
                "varyColors",
                "radarStyle",
                "scatterStyle",
            ];
            let last = parts.iter().rposition(|p| before.contains(&local(&p.name)));
            last.map_or(0, |l| l + 1)
        });
        let mut now: Vec<Child> = parts[..first].to_vec();
        for series in &plot.series {
            let old = from.iter().find(|(n, _)| *n == series.index)?.1;
            let Some((_, xml)) = theirs.iter().find(|(o, _)| Some(*o) == old) else {
                continue;
            };
            let mut own = children(xml);
            for part in &mut own {
                if matches!(local(&part.name), "idx" | "order") {
                    part.xml = with_val(&part.xml, &series.index.to_string());
                }
            }
            now.push(child("c:ser", rebuilt(xml, &own)?));
        }
        let rest = parts[first..].iter().filter(|p| local(&p.name) != "ser");
        now.extend(rest.cloned());
        area[i].xml = rebuilt(&area[i].xml, &now)?;
    }
    kids[area_at].xml = rebuilt(&kids[area_at].xml, &area)?;
    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
    let xml = doc.to_xml();
    // Its formulas are counted anew.
    let now = crate::charts::read(&xml, chart.accents)?;
    let mut chart = chart.clone();
    let renew = |mine: &mut Option<Source>, theirs: &Option<Source>| {
        if let Some(mine) = mine {
            mine.slot = theirs.as_ref().and_then(|t| t.slot);
        }
    };
    renew(&mut chart.title, &now.title);
    renew(&mut chart.category_axis.title, &now.category_axis.title);
    renew(&mut chart.value_axis.title, &now.value_axis.title);
    for series in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
        let kept = from
            .iter()
            .any(|(n, old)| *n == series.index && old.is_some());
        let theirs = now.all_series().find(|s| s.index == series.index);
        if let Some(theirs) = theirs.filter(|_| kept) {
            renew(&mut series.name, &theirs.name);
            renew(&mut series.categories, &theirs.categories);
            renew(&mut series.values, &theirs.values);
        }
    }
    chart.other_formulas = now.other_formulas;
    Some((xml, chart))
}

/// Text as Excel writes it between tags: quotes as they are.
fn esc(text: &str) -> String {
    quick_xml::escape::partial_escape(text).into_owned()
}

/// A cache's points, those that say nothing left out.
fn points(items: &[Option<Datum>]) -> String {
    let count = format!(r#"<c:ptCount val="{}"/>"#, items.len());
    items.iter().enumerate().fold(count, |out, (i, item)| {
        let text = match item {
            Some(Datum::Text(t)) => esc(t),
            Some(Datum::Number(n)) => num(*n),
            None => return out,
        };
        out + &format!(r#"<c:pt idx="{i}"><c:v>{text}</c:v></c:pt>"#)
    })
}

fn string_ref(source: &Source) -> String {
    format!(
        "<c:strRef><c:f>{}</c:f><c:strCache>{}</c:strCache></c:strRef>",
        esc(source.formula.as_deref().unwrap_or_default()),
        points(&source.cached)
    )
}

/// What a series reads, as Excel writes it: its name, its categories (each
/// level of several in a list, the innermost first) and its values.
fn reads(series: &Series, levels: &[Vec<String>]) -> [(&'static str, Option<String>); 3] {
    let name = series.name.as_ref().map(string_ref);
    let categories = series.categories.as_ref().map(|c| {
        if levels.len() < 2 {
            return string_ref(c);
        }
        let lists: String = levels
            .iter()
            .rev()
            .map(|level| {
                let items = level.iter().enumerate().filter(|(_, t)| !t.is_empty());
                let items: String = items
                    .map(|(i, t)| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, esc(t)))
                    .collect();
                format!("<c:lvl>{items}</c:lvl>")
            })
            .collect();
        format!(
            r#"<c:multiLvlStrRef><c:f>{}</c:f><c:multiLvlStrCache><c:ptCount val="{}"/>{lists}</c:multiLvlStrCache></c:multiLvlStrRef>"#,
            esc(c.formula.as_deref().unwrap_or_default()),
            levels[0].len()
        )
    });
    let values = series.values.as_ref().map(|v| {
        format!(
            "<c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>{}</c:formatCode>{}</c:numCache></c:numRef>",
            esc(v.formula.as_deref().unwrap_or_default()),
            esc(v.format.as_deref().unwrap_or("General")),
            points(&v.cached)
        )
    });
    [("tx", name), ("cat", categories), ("val", values)]
}

/// How a format draws its series (`pivotFmt`).
fn format_xml(number: u32, look: &Series, lined: bool, chart: &Chart) -> String {
    // One without a colour of its own is given the first accent, whatever
    // its place, as Excel gives it.
    let accent = r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#;
    let own = match (look.fill, look.line) {
        (None, None) if !look.no_line && lined => {
            let width = look.line_width.unwrap_or(2.25) * 12_700.;
            format!(r#"<c:spPr><a:ln w="{width:.0}" cap="rnd">{accent}<a:round/></a:ln></c:spPr>"#)
        }
        (None, None) => format!("<c:spPr>{accent}</c:spPr>"),
        _ => shape(look, lined, chart),
    };
    let marker = match look.markers {
        Some(true) => r#"<c:symbol val="circle"/><c:size val="5"/>"#,
        _ => r#"<c:symbol val="none"/>"#,
    };
    format!(r#"<c:pivotFmt><c:idx val="{number}"/>{own}<c:marker>{marker}</c:marker></c:pivotFmt>"#)
}

/// Whether two looks draw a series alike, as far as zcel changes them.
fn alike(a: &Series, b: &Series) -> bool {
    (a.fill, a.line, a.no_line) == (b.fill, b.line, b.no_line)
        && a.markers.unwrap_or(false) == b.markers.unwrap_or(false)
}

/// The `ext`s saying which buttons are shown.
fn options(link: &PivotLink, legend: bool) -> [String; 2] {
    let on = link.buttons;
    let zones: String = [
        ("Filter", on.filters),
        ("Categories", on.axis),
        ("Data", on.values),
        ("Series", on.legend && legend),
    ]
    .into_iter()
    .filter(|(_, on)| *on)
    .map(|(zone, _)| format!(r#"<c14:dropZone{zone} val="1"/>"#))
    .collect();
    let shown = if on.shown {
        r#"<c14:dropZonesVisible val="1"/>"#
    } else {
        ""
    };
    [
        format!(
            r#"<c:ext uri="{OPTIONS}" xmlns:c14="{C14_NS}"><c14:pivotOptions>{zones}{shown}</c14:pivotOptions></c:ext>"#
        ),
        format!(
            r#"<c:ext uri="{OPTIONS_16}" xmlns:c16="{C16_NS}"><c16:pivotOptions16><c16:showExpandCollapseFieldButtons val="{}"/></c16:pivotOptions16></c:ext>"#,
            u8::from(on.expand)
        ),
    ]
}

/// `xml`, a chart part showing what `chart` does, saying of its PivotTable
/// what `chart` says, or nothing for a chart that is of none. `None` when
/// it says so already.
pub(super) fn dressed(xml: &str, chart: &Chart, book: &Book) -> Option<String> {
    let was = crate::charts::read(xml, chart.accents)?;
    let mut doc = Doc::parse(xml)?;
    let Some(link) = &chart.pivot else {
        was.pivot.as_ref()?;
        doc.children.retain(|c| local(&c.name) != "pivotSource");
        let at = find(&doc.children, "chart")?;
        let mut kids = children(&doc.children[at].xml);
        kids.retain(|k| local(&k.name) != "pivotFmts");
        doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
        with_options(&mut doc, &[], "")?;
        return Some(doc.to_xml());
    };
    let decls = namespaces(xml);
    let theirs = was.pivot.as_ref();
    let source = match &link.table {
        Some((sheet, name)) => {
            // The file's own name stands before the table's; Excel goes by
            // the sheet and the table, and writes the name anew.
            let file = link
                .source
                .rfind(']')
                .map_or("[Book1.xlsx]", |i| &link.source[..=i]);
            format!("{file}{}!{name}", book.sheet_name(*sheet))
        }
        None => link.source.clone(),
    };
    let mut changed = false;
    if theirs.is_none_or(|t| t.source != source || t.id != link.id) {
        let element = declared(
            &format!(
                r#"<c:pivotSource><c:name>{}</c:name><c:fmtId val="{}"/></c:pivotSource>"#,
                esc(&source),
                link.id
            ),
            &decls,
        );
        put(
            &mut doc.children,
            "pivotSource",
            Some(element),
            AFTER_SOURCE,
        )?;
        changed = true;
    }
    let at = find(&doc.children, "chart")?;
    let mut kids = children(&doc.children[at].xml);

    // The formats, those that draw as the file says left as they are.
    let had = theirs.map_or(&[][..], |t| &t.formats);
    let now = chart.pivot_formats();
    let same = had.len() == now.len()
        && now
            .iter()
            .all(|(n, _, look)| had.iter().any(|(m, _, old)| m == n && alike(old, look)));
    if !same {
        let old: Vec<Child> = find(&kids, "pivotFmts")
            .map(|i| children(&kids[i].xml))
            .unwrap_or_default();
        let mut formats: Vec<&(u32, usize, Series)> = now.iter().collect();
        formats.sort_by_key(|f| f.0);
        let written: String = formats
            .iter()
            .map(|(n, plot, look)| {
                let kept = had.iter().any(|(m, _, l)| m == n && alike(l, look));
                let number = |c: &&Child| {
                    let parts = children(&c.xml);
                    find(&parts, "idx").and_then(|i| super::val_of(&parts[i].xml))
                        == Some(n.to_string())
                };
                match old.iter().find(number).filter(|_| kept) {
                    Some(c) => c.xml.clone(),
                    None => {
                        let lined = chart.plots.get(*plot).is_some_and(|p| p.kind.is_lined());
                        declared(&format_xml(*n, look, lined, chart), &decls)
                    }
                }
            })
            .collect();
        let list = (!written.is_empty()).then(|| {
            format!(
                "{}{written}</c:pivotFmts>",
                declared("<c:pivotFmts>", &decls)
            )
        });
        put(&mut kids, "pivotFmts", list, AFTER_FORMATS)?;
        changed = true;
    }

    // What the series read.
    let levels = theirs.map_or(&[][..], |t| &t.levels);
    let reads_same = |a: &Option<Source>, b: &Option<Source>| match (a, b) {
        (Some(a), Some(b)) => a.formula == b.formula && a.cached == b.cached,
        (a, b) => a.is_none() && b.is_none(),
    };
    let area_at = find(&kids, "plotArea")?;
    let mut area = children(&kids[area_at].xml);
    let mut read_anew = false;
    for plot in area
        .iter_mut()
        .filter(|c| local(&c.name).ends_with("Chart"))
    {
        let mut parts = children(&plot.xml);
        for ser in parts.iter_mut().filter(|c| local(&c.name) == "ser") {
            let mut own = children(&ser.xml);
            let index: u32 = super::val_of(&own[find(&own, "idx")?].xml)?.parse().ok()?;
            let Some(new) = chart.all_series().find(|s| s.index == index) else {
                continue;
            };
            let old = was.all_series().find(|s| s.index == index);
            if levels == link.levels
                && old.is_some_and(|old| {
                    reads_same(&old.name, &new.name)
                        && reads_same(&old.categories, &new.categories)
                        && reads_same(&old.values, &new.values)
                        && old.values.as_ref().map(|v| &v.format)
                            == new.values.as_ref().map(|v| &v.format)
                })
            {
                continue;
            }
            for (name, inner) in reads(new, &link.levels) {
                let after: &[&str] = match name {
                    "tx" => &[
                        "spPr",
                        "invertIfNegative",
                        "pictureOptions",
                        "marker",
                        "explosion",
                        "dPt",
                        "dLbls",
                        "trendline",
                        "errBars",
                        "cat",
                        "val",
                        "smooth",
                        "shape",
                        "extLst",
                    ],
                    "cat" => &["val", "smooth", "shape", "extLst"],
                    _ => &["smooth", "shape", "extLst"],
                };
                let element =
                    inner.map(|inner| declared(&format!("<c:{name}>{inner}</c:{name}>"), &decls));
                put(&mut own, name, element, after)?;
            }
            ser.xml = rebuilt(&ser.xml, &own)?;
            read_anew = true;
        }
        if read_anew {
            plot.xml = rebuilt(&plot.xml, &parts)?;
        }
    }
    if read_anew {
        kids[area_at].xml = rebuilt(&kids[area_at].xml, &area)?;
        changed = true;
    }
    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;

    let buttons = |c: &Chart, l: &PivotLink| {
        let mut b = l.buttons;
        b.legend &= c.legend.is_some();
        b
    };
    if theirs.is_none_or(|t| buttons(&was, t) != buttons(chart, link)) {
        let options = options(link, chart.legend.is_some());
        with_options(&mut doc, &options, &decls)?;
        changed = true;
    }
    changed.then(|| doc.to_xml())
}

/// Puts `element` where the child `name` is, or before the first of
/// `after`, or takes the child out.
fn put(kids: &mut Vec<Child>, name: &str, element: Option<String>, after: &[&str]) -> Option<()> {
    let at = find(kids, name);
    match (at, element) {
        (Some(i), Some(xml)) => kids[i].xml = xml,
        (Some(i), None) => drop(kids.remove(i)),
        (None, Some(xml)) => {
            let i = kids
                .iter()
                .position(|k| after.contains(&local(&k.name)))
                .unwrap_or(kids.len());
            kids.insert(i, child(&format!("c:{name}"), xml));
        }
        (None, None) => {}
    }
    Some(())
}

/// Puts the extensions `options` in place of those a chart space has for
/// the buttons.
fn with_options(doc: &mut Doc, options: &[String], decls: &str) -> Option<()> {
    let at = find(&doc.children, "extLst");
    let mut exts: Vec<Child> = at
        .map(|i| children(&doc.children[i].xml))
        .unwrap_or_default();
    exts.retain(|e| {
        let uri = split_element(&e.xml).and_then(|(tag, _)| tag.get("uri"));
        !matches!(uri.as_deref(), Some(OPTIONS | OPTIONS_16))
    });
    let new = options
        .iter()
        .map(|xml| child("c:ext", declared(xml, decls)));
    exts.splice(0..0, new);
    let inner: String = exts.iter().map(|e| e.xml.as_str()).collect();
    let list =
        (!inner.is_empty()).then(|| format!("{}{inner}</c:extLst>", declared("<c:extLst>", decls)));
    match (at, list) {
        (Some(i), Some(xml)) => doc.children[i].xml = xml,
        (Some(i), None) => drop(doc.children.remove(i)),
        (None, Some(xml)) => doc.children.push(child("c:extLst", xml)),
        (None, None) => {}
    }
    Some(())
}
