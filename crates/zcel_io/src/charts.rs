//! Reading a chart part into what zcel draws of it: the plots and their
//! series with their labels, trendlines and error bars, the title, the
//! legend and the axes. Everything else in the
//! part stays in the file, which a save carries through untouched.

use std::cell::{Cell, RefCell};

use quick_xml::Reader;
use quick_xml::events::Event;

use zcel_core::chart::solid::{BarShape, View3d};
use zcel_core::chart::{
    AxisKind, AxisOptions, Blanks, Chart, Crossing, DataLabels, DataTable, DateUnit, Datum,
    ErrorAmount, ErrorBars, FieldButtons, Grouping, LabelField, LabelPiece, LabelPos, LabelSide,
    LegendPos, PivotLink, Plot, PlotKind, PlotLines, Series, SeriesDetail, SeriesExtras, Source,
    TickMark, TrendKind, Trendline, UNITS, UpDownBars, by_point,
};

/// An element of a chart part: its local name, attributes, children and
/// the text directly inside it.
#[derive(Debug, Default)]
pub(crate) struct Node {
    pub(crate) name: String,
    pub(crate) attrs: Vec<(String, String)>,
    pub(crate) children: Vec<Node>,
    pub(crate) text: String,
    /// For a formula (`f`): its place among the part's formulas.
    slot: u32,
}

impl Node {
    /// Takes out of the caches that would take more room than `blanks`
    /// still has for points with nothing in them their counts and the
    /// points that stand after an empty place.
    pub(crate) fn limit_points(&mut self, blanks: &Cell<usize>) {
        let is_list = matches!(
            self.name.as_str(),
            "strCache" | "numCache" | "strLit" | "numLit" | "multiLvlStrCache" | "lvl"
        );
        if is_list {
            let places = self.all("pt").filter_map(|pt| {
                let place = pt.attr("idx")?.parse::<usize>().ok()?;
                (place < 1 << 20).then_some(place + 1)
            });
            let said = self.val("ptCount").and_then(|v| v.parse().ok());
            let count = said.unwrap_or(0).min(1 << 20);
            let last = places.fold(count, usize::max);
            let blank = last.saturating_sub(self.all("pt").count());
            match blanks.get().checked_sub(blank) {
                Some(left) => blanks.set(left),
                // The points that leave no place empty before them stay:
                // they are no more than the file is long.
                None => {
                    let held = self.all("pt").count();
                    self.children.retain(|c| match &*c.name {
                        "ptCount" => false,
                        "pt" => {
                            let place = c.attr("idx").and_then(|i| i.parse::<usize>().ok());
                            place.is_some_and(|i| i < held)
                        }
                        _ => true,
                    });
                }
            }
        }
        for child in &mut self.children {
            child.limit_points(blanks);
        }
    }

    /// The part as a tree, or `None` when it is damaged or nested deeper
    /// than any part is ([`MAX_NESTING`](crate::package::MAX_NESTING)),
    /// which everything that walks a tree relies on.
    pub(crate) fn parse(xml: &str) -> Option<Self> {
        let mut reader = Reader::from_str(xml);
        let mut stack: Vec<Node> = vec![Node::default()];
        let mut formulas = 0;
        let mut open = |e: &quick_xml::events::BytesStart<'_>| Node {
            slot: if e.local_name().as_ref() == "f" {
                formulas += 1;
                formulas - 1
            } else {
                0
            },
            name: e.local_name().as_ref().to_owned(),
            attrs: crate::layout::attributes(e)
                .into_iter()
                .map(|(key, value)| (crate::package::local(&key).to_owned(), value))
                .collect(),
            ..Node::default()
        };
        loop {
            match reader.read_event().ok()? {
                Event::Start(_) if stack.len() > crate::package::MAX_NESTING => return None,
                Event::Start(e) => stack.push(open(&e)),
                Event::Empty(e) => stack.last_mut()?.children.push(open(&e)),
                Event::Text(t) => stack.last_mut()?.text.push_str(&t.xml10_content()),
                Event::CData(t) => stack.last_mut()?.text.push_str(&t.xml10_content()),
                Event::GeneralRef(r) => {
                    crate::cells::push_reference(&mut stack.last_mut()?.text, &r);
                }
                Event::End(_) => {
                    let node = stack.pop()?;
                    stack.last_mut()?.children.push(node);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        (stack.len() == 1).then(|| stack.pop())?
    }

    /// Says the colours named as the theme's lights and darks as the
    /// colours they are.
    fn color_grounds(&mut self, grounds: &[u32; 4]) {
        for node in &mut self.children {
            if node.name == "schemeClr" {
                let n = match node.attr("val") {
                    Some("bg1" | "lt1") => 0,
                    Some("tx1" | "dk1") => 1,
                    Some("bg2" | "lt2") => 2,
                    Some("tx2" | "dk2") => 3,
                    _ => continue,
                };
                node.name = "srgbClr".to_owned();
                node.attrs = vec![("val".to_owned(), format!("{:06X}", grounds[n]))];
            } else {
                node.color_grounds(grounds);
            }
        }
    }

    /// For a formula: its place among the part's formulas.
    pub(crate) fn slot(&self) -> u32 {
        self.slot
    }

    pub(crate) fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The descendant reached by following `path` child by child.
    pub(crate) fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }

    pub(crate) fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The `val` of the child `name`, as chart parts write most settings.
    pub(crate) fn val(&self, name: &str) -> Option<&str> {
        self.child(name)?.attr("val")
    }

    /// The number the child `name` says, held to what Excel takes from
    /// `low` to `high`; `None` for what is no number.
    pub(crate) fn within(&self, name: &str, low: f32, high: f32) -> Option<f32> {
        let number = self.val(name)?.parse::<f32>().ok()?;
        (!number.is_nan()).then(|| number.clamp(low, high))
    }

    /// The number the child `name` says, if it is one to reckon with.
    fn finite(&self, name: &str) -> Option<f64> {
        let number = self.val(name)?.parse::<f64>().ok()?;
        number.is_finite().then_some(number)
    }

    /// A boolean child: present without a `val` means true.
    pub(crate) fn flag(&self, name: &str) -> Option<bool> {
        self.child(name)
            .map(|c| !matches!(c.attr("val"), Some("0" | "false")))
    }

    /// All the text of the runs under this node, paragraphs joined by
    /// spaces.
    pub(crate) fn rich_text(&self) -> String {
        fn collect(node: &Node, out: &mut Vec<String>) {
            if node.name == "p" {
                let text: String = node
                    .children
                    .iter()
                    .filter(|c| c.name == "r" || c.name == "fld")
                    .filter_map(|r| r.child("t"))
                    .map(|t| t.text.as_str())
                    .collect();
                if !text.is_empty() {
                    out.push(text);
                }
            } else {
                for child in &node.children {
                    collect(child, out);
                }
            }
        }
        let mut out = Vec::new();
        collect(self, &mut out);
        out.join(" ")
    }
}

/// Where an axis has its tick marks, by the word for it.
fn tick_mark(word: &str) -> TickMark {
    match word {
        "in" => TickMark::Inside,
        "out" => TickMark::Outside,
        "none" => TickMark::None,
        _ => TickMark::Cross,
    }
}

/// The chart a chart part describes. `accents` are the theme's accent
/// colours, which the chart's automatic and scheme colours come from.
/// `None` if the part is not a chart zcel can read at all.
pub(crate) fn read(xml: &str, accents: [u32; 6]) -> Option<Chart> {
    read_in(xml, accents, Chart::default().grounds)
}

/// [`read`] in the colours `chart` was read in.
pub(crate) fn read_like(xml: &str, chart: &Chart) -> Option<Chart> {
    let (accents, grounds) = (chart.accents, chart.grounds);
    // One that is read in no time is not worth its room.
    const LONG: usize = 1 << 18;
    let keeps = xml.len() >= LONG && KEPT.with_borrow(Option::is_some);
    if !keeps {
        return read_in(xml, accents, grounds);
    }
    let known = KEPT.with_borrow(|kept| {
        let mut all = kept.iter().flatten();
        let same = all.find(|k| k.accents == accents && k.grounds == grounds && k.xml == xml);
        same.map(|k| k.chart.clone())
    });
    if known.is_some() {
        return known;
    }
    let chart = read_in(xml, accents, grounds)?;
    KEPT.with_borrow_mut(|kept| {
        if let Some(kept) = kept {
            // That of the file and what it is being made into.
            kept.truncate(1);
            kept.insert(
                0,
                Read {
                    xml: xml.to_owned(),
                    accents,
                    grounds,
                    chart: chart.clone(),
                },
            );
        }
    });
    Some(chart)
}

/// A part that was read, and what it was read as.
struct Read {
    xml: String,
    accents: [u32; 6],
    grounds: [u32; 4],
    chart: Chart,
}

thread_local! {
    static KEPT: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
}

/// While there is one, a long part that is asked for again with
/// [`read_like`] is not read again: making a part asks at each step what
/// it says by then, and one with a label for each of very many points
/// takes seconds to read.
pub(crate) struct ReadOnce {
    /// Whether it is the first, whose end is that of what was kept.
    first: bool,
}

impl ReadOnce {
    pub(crate) fn new() -> Self {
        KEPT.with_borrow_mut(|kept| {
            let first = kept.is_none();
            kept.get_or_insert_default();
            Self { first }
        })
    }
}

impl Drop for ReadOnce {
    fn drop(&mut self) {
        if self.first {
            KEPT.set(None);
        }
    }
}

/// [`read`] with the theme's lights and darks, in the order of
/// [`Chart::grounds`].
pub(crate) fn read_in(xml: &str, accents: [u32; 6], grounds: [u32; 4]) -> Option<Chart> {
    read_within(xml, accents, grounds, &Cell::new(BLANKS))
}

/// Points with nothing in them that the charts of a file may say they
/// have, together: a few bytes say there are a million. Those that name
/// cells have their points from there.
pub(crate) const BLANKS: usize = 4 << 20;

/// [`read_in`] with room for so many more points with nothing in them.
pub(crate) fn read_within(
    xml: &str,
    accents: [u32; 6],
    grounds: [u32; 4],
    blanks: &Cell<usize>,
) -> Option<Chart> {
    let mut root = Node::parse(xml)?;
    root.limit_points(blanks);
    root.color_grounds(&grounds);
    let space = root.child("chartSpace")?;
    let chart = space.child("chart")?;
    let area = chart.child("plotArea")?;
    let axes_of = |node: &Node| -> Vec<String> {
        node.all("axId")
            .filter_map(|a| a.attr("val").map(str::to_owned))
            .collect()
    };
    // The primary axes are the first plot's that has axes; a plot drawn
    // against others is on the secondary axes.
    let primary = area
        .children
        .iter()
        .filter(|n| n.name.ends_with("Chart"))
        .map(axes_of)
        .find(|axes| !axes.is_empty())
        .unwrap_or_default();
    let room = Room::new();
    let mut plots = Vec::new();
    for node in &area.children {
        let grouping = match node.val("grouping") {
            Some("stacked") => Grouping::Stacked,
            Some("percentStacked") => Grouping::PercentStacked,
            _ => Grouping::Standard,
        };
        let kind = match node.name.as_str() {
            "barChart" | "bar3DChart" => PlotKind::Bar {
                horizontal: node.val("barDir") == Some("bar"),
                grouping,
                gap: node.within("gapWidth", 0., 500.).unwrap_or(150.) / 100.,
                overlap: node.within("overlap", -100., 100.).unwrap_or(0.) / 100.,
            },
            "lineChart" | "line3DChart" => PlotKind::Line {
                grouping,
                markers: node.flag("marker").unwrap_or(false),
            },
            "areaChart" | "area3DChart" => PlotKind::Area { grouping },
            "pieChart" | "pie3DChart" | "doughnutChart" => PlotKind::Pie {
                hole: if node.name == "doughnutChart" {
                    node.within("holeSize", 1., 90.).unwrap_or(50.) / 100.
                } else {
                    0.
                },
                first_angle: node.within("firstSliceAng", 0., 360.).unwrap_or(0.),
            },
            "scatterChart" => {
                let style = node.val("scatterStyle").unwrap_or("lineMarker");
                PlotKind::Scatter {
                    lines: style != "marker",
                    markers: !matches!(style, "line" | "smooth"),
                }
            }
            "bubbleChart" => PlotKind::Bubble {
                scale: node.within("bubbleScale", 0., 300.).unwrap_or(100.) / 100.,
                by_width: node.val("sizeRepresents") == Some("w"),
                negative: node.flag("showNegBubbles").unwrap_or(false),
            },
            "radarChart" => {
                let style = node.val("radarStyle").unwrap_or("standard");
                PlotKind::Radar {
                    markers: style == "marker",
                    filled: style == "filled",
                }
            }
            "stockChart" => PlotKind::Stock,
            // Seen from right above.
            "surfaceChart" | "surface3DChart" => PlotKind::Surface {
                wireframe: node.flag("wireframe").unwrap_or(false),
            },
            name if name.ends_with("Chart") => PlotKind::Other(name.to_owned()),
            _ => continue,
        };
        let pie = matches!(kind, PlotKind::Pie { .. });
        // The plot's labels stand for those of a series with none.
        let plot_labels = node
            .child("dLbls")
            .and_then(labels)
            .filter(DataLabels::shows);
        plots.push(Plot {
            series: node
                .all("ser")
                .map(|s| series(s, &accents, plot_labels.as_ref(), &room))
                .collect(),
            // Pies vary their slices unless told not to.
            vary_colors: node.flag("varyColors").unwrap_or(pie),
            secondary: {
                let axes = axes_of(node);
                !axes.is_empty() && axes != primary
            },
            lines: plot_lines(node, &accents),
            kind,
        });
    }
    // A title is written in the chart, or read from a cell (`strRef`).
    let title_of = |t: &Node| {
        t.at(&["tx", "strRef"])
            .map(|t| source(t, &room))
            .unwrap_or_else(|| literal(&t.rich_text()))
    };
    let time_unit = |node: &Node, name: &str| match node.val(name)? {
        "days" => Some(DateUnit::Days),
        "months" => Some(DateUnit::Months),
        "years" => Some(DateUnit::Years),
        _ => None,
    };
    let axis = |node: &Node| AxisOptions {
        title: node
            .child("title")
            .map(title_of)
            // One that says nothing shows Excel's words.
            .map(|t| match t.formula.is_some() || !t.cached.is_empty() {
                true => t,
                false => Source::text("Axis Title"),
            }),
        deleted: node.flag("delete").unwrap_or(false),
        min: node.child("scaling").and_then(|n| n.finite("min")),
        max: node.child("scaling").and_then(|n| n.finite("max")),
        major_unit: node.finite("majorUnit"),
        minor_unit: node.finite("minorUnit"),
        units: node.child("dispUnits").and_then(|units| {
            let named = units.val("builtInUnit");
            match UNITS.iter().find(|u| Some(u.0) == named) {
                Some((_, _, of)) => Some(*of),
                None => units.finite("custUnit"),
            }
        }),
        units_label: node.at(&["dispUnits", "dispUnitsLbl"]).is_some(),
        gridlines: node.child("majorGridlines").is_some(),
        minor_gridlines: node.child("minorGridlines").is_some(),
        ticks: node.val("majorTickMark").map(tick_mark),
        minor_ticks: node.val("minorTickMark").map(tick_mark),
        format: node
            .child("numFmt")
            .filter(|f| !matches!(f.attr("sourceLinked"), Some("1" | "true")))
            .and_then(|f| f.attr("formatCode"))
            .map(str::to_owned),
        reversed: node
            .at(&["scaling", "orientation"])
            .and_then(|o| o.attr("val"))
            == Some("maxMin"),
        gap: None,
        log: node.child("scaling").and_then(|n| n.finite("logBase")),
        crosses: match (node.val("crossesAt").map(str::parse), node.val("crosses")) {
            (Some(Ok(at)), _) => Crossing::At(at),
            (_, Some("min")) => Crossing::Min,
            (_, Some("max")) => Crossing::Max,
            _ => Crossing::Auto,
        },
        labels: match node.val("tickLblPos") {
            Some("low") => LabelSide::Low,
            Some("high") => LabelSide::High,
            Some("none") => LabelSide::None,
            _ => LabelSide::Near,
        },
        kind: match (node.name.as_str(), node.flag("auto")) {
            // Left out it is on, as Excel reads it.
            ("dateAx", Some(false)) => AxisKind::Date,
            ("catAx", Some(false)) => AxisKind::Text,
            _ => AxisKind::Auto,
        },
        base_unit: time_unit(node, "baseTimeUnit"),
        major_time: time_unit(node, "majorTimeUnit"),
        minor_time: time_unit(node, "minorTimeUnit"),
    };
    // The category axis is the first that is not a value axis; a scatter
    // chart has two value axes, the one along the bottom standing in.
    // Only the primary axes, when the plots name them.
    let primary_axis = |n: &&Node| {
        primary.is_empty()
            || n.val("axId")
                .is_some_and(|id| primary.iter().any(|p| p == id))
    };
    let value_axes: Vec<&Node> = area.all("valAx").filter(primary_axis).collect();
    // The secondary value axis: one the primary plot does not name, and
    // not along the bottom or top when a scatter plot has two, where the
    // other stands for its categories.
    let scatter = plots.first().is_some_and(|p| p.kind.has_x_values());
    let along = |n: &&Node| scatter && matches!(n.val("axPos"), Some("b" | "t"));
    let secondary = |n: &&Node| !primary.is_empty() && !primary_axis(n);
    let secondary_value_axis = area.all("valAx").filter(secondary).find(|n| !along(n));
    let secondary_category_axis =
        area.children
            .iter()
            .filter(secondary)
            .find(|n| match n.name.as_str() {
                "catAx" | "dateAx" => true,
                "valAx" => along(n),
                _ => false,
            });
    let category = area
        .children
        .iter()
        .filter(primary_axis)
        .find(|n| matches!(n.name.as_str(), "catAx" | "dateAx" | "serAx"));
    let (category_axis, value_axis) = if scatter {
        let bottom = |n: &&&Node| matches!(n.val("axPos"), Some("b" | "t"));
        (
            value_axes.iter().find(bottom).copied(),
            value_axes.iter().find(|n| !bottom(n)).copied(),
        )
    } else {
        (category, value_axes.first().copied())
    };
    let axis_nodes = [
        category_axis,
        value_axis,
        secondary_value_axis,
        secondary_category_axis,
    ];
    let [
        category_axis,
        value_axis,
        secondary_value_axis,
        secondary_category_axis,
    ] = axis_nodes.map(|n| n.map(axis));
    let title = chart.child("title").map(title_of);
    let title_overlay = chart
        .child("title")
        .is_some_and(|t| t.flag("overlay") == Some(true));
    let legend_overlay = chart
        .child("legend")
        .is_some_and(|l| l.flag("overlay") == Some(true));
    let entries = chart.child("legend").into_iter();
    let gone = entries.flat_map(|l| l.all("legendEntry")).filter(|e| {
        let delete = e.child("delete");
        delete.is_some_and(|_| e.flag("delete") != Some(false))
    });
    let mut legend_hidden: Vec<u32> = gone.filter_map(|e| e.val("idx")?.parse().ok()).collect();
    legend_hidden.sort_unstable();
    legend_hidden.dedup();
    let mut chart = Chart {
        legend_overlay,
        legend_hidden,
        title: None,
        auto_title_deleted: chart.flag("autoTitleDeleted").unwrap_or(false),
        title_overlay,
        plots,
        legend: chart.child("legend").map(|l| match l.val("legendPos") {
            Some("l") => LegendPos::Left,
            Some("t") => LegendPos::Top,
            Some("b") => LegendPos::Bottom,
            _ => LegendPos::Right,
        }),
        category_axis: category_axis.unwrap_or_default(),
        value_axis: value_axis.unwrap_or_default(),
        secondary_value_axis: secondary_value_axis.unwrap_or_else(AxisOptions::facing),
        secondary_category_axis: secondary_category_axis.unwrap_or_else(AxisOptions::hidden),
        accents,
        grounds,
        palette: zcel_core::chart::palette::DEFAULT_PALETTE,
        style: None,
        visible_only: chart.flag("plotVisOnly").unwrap_or(true),
        blanks: match chart.val("dispBlanksAs") {
            Some("zero") => Blanks::Zero,
            Some("span") => Blanks::Joined,
            _ => Blanks::Gap,
        },
        other_formulas: Vec::new(),
        data_table: chart.at(&["plotArea", "dTable"]).map(|table| DataTable {
            keys: table.flag("showKeys").unwrap_or(true),
        }),
        painted: Default::default(),
        formats: Vec::new(),
        places: Vec::new(),
        origin: Default::default(),
        pivot: pivot_link(space, &accents, &room),
        view: view(chart, area),
    };
    // Bars, areas and slices with no outline are no lines turned off.
    let solid = chart.view.is_some();
    for plot in &mut chart.plots {
        let lined = plot.kind.is_lined() && !solid;
        plot.series.iter_mut().for_each(|s| s.no_line &= lined);
    }
    // One that says nothing shows the only series' name, or Excel's words
    // where there are several.
    chart.title = title.and_then(|t| {
        let says = t.formula.is_some() || !t.cached.is_empty();
        match says {
            true => Some(t),
            false => (!chart.takes_series_name()).then(|| Source::text("Chart Title")),
        }
    });
    crate::package::chart_parts::places::read(space, &mut chart, axis_nodes);
    let look = crate::chart_look::read(space, &chart, axis_nodes);
    chart.painted = zcel_core::chart::look::Painted::new(look);
    // The formulas nothing above took: they are kept to follow the cells.
    let taken: Vec<u32> = chart.formulas().iter().map(|(slot, _)| *slot).collect();
    fn formulas(node: &Node, out: &mut Vec<(u32, String)>) {
        if node.name == "f" {
            out.push((node.slot, node.text.trim().to_owned()));
        }
        for child in &node.children {
            formulas(child, out);
        }
    }
    let mut all = Vec::new();
    formulas(&root, &mut all);
    all.retain(|(slot, _)| !taken.contains(slot));
    chart.other_formulas = all;
    Some(chart)
}

/// How a chart with depth is turned and seen: `None` for a flat one, and
/// for a surface seen from above, which Excel has as a kind of its own.
fn view(chart: &Node, area: &Node) -> Option<View3d> {
    let solid = |n: &&Node| n.name.ends_with("3DChart");
    let plot = area.children.iter().find(solid)?;
    let view = chart.child("view3D");
    let number = |node: Option<&Node>, name: &str| -> Option<f32> {
        let val = node?.val(name)?;
        val.trim_end_matches('%').parse().ok()
    };
    let default = View3d::default();
    let shape = plot
        .val("shape")
        .or_else(|| plot.child("ser")?.val("shape"));
    Some(
        View3d {
            tip: number(view, "rotX").unwrap_or(default.tip),
            turn: number(view, "rotY").unwrap_or(default.turn),
            right_angle: view.and_then(|v| v.flag("rAngAx")).unwrap_or(false),
            perspective: number(view, "perspective").unwrap_or(default.perspective),
            height: number(view, "hPercent"),
            depth: number(view, "depthPercent").unwrap_or(default.depth),
            gap_depth: number(Some(plot), "gapDepth").unwrap_or(default.gap_depth),
            shape: match shape {
                Some("cylinder") => BarShape::Cylinder,
                Some("cone") => BarShape::Cone,
                Some("coneToMax") => BarShape::ConeToMax,
                Some("pyramid") => BarShape::Pyramid,
                Some("pyramidToMax") => BarShape::PyramidToMax,
                _ => BarShape::Box,
            },
            in_depth: plot.name == "bar3DChart" && plot.val("grouping") == Some("standard"),
            names: !area
                .child("serAx")
                .is_some_and(|a| a.flag("delete").unwrap_or(false)),
        }
        .held(),
    )
}

/// `xml`, a chart part, with the formulas `formulas` gives by slot in
/// place of the ones it has there. `None` if nothing differs.
#[cfg(test)]
pub(crate) fn with_formulas(xml: &str, formulas: &[(u32, &str)]) -> Option<String> {
    with_formulas_cached(xml, formulas, &|_, _| None)
}

/// [`with_formulas`], and where a formula changes, the cache after it
/// (`numCache`, or `strCache`) holds what `cache` gives for its slot
/// instead: the content of a number cache when told `true`, of a text
/// cache when `false`; `None` keeps the cache as it is.
pub(crate) fn with_formulas_cached(
    xml: &str,
    formulas: &[(u32, &str)],
    cache: &dyn Fn(u32, bool) -> Option<String>,
) -> Option<String> {
    let mut out = String::with_capacity(xml.len());
    let (mut rest, mut slot, mut changed) = (xml, 0u32, false);
    // Each `<c:f>text</c:f>` in turn; the prefix is whatever the part uses.
    while let Some(open) = find_formula(rest) {
        let (start, end) = open;
        out.push_str(&rest[..start]);
        let old = &rest[start..end];
        match formulas.iter().find(|(s, _)| *s == slot) {
            Some((_, new)) if crate::package::inner_text(&format!("<f>{old}</f>")) != *new => {
                // Quotes stay as they are, as Excel writes them.
                out.push_str(
                    &new.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;"),
                );
                changed = true;
                if let Some((inner, numeric)) = cache_after(&rest[end..])
                    && let Some(fresh) = cache(slot, numeric)
                {
                    out.push_str(&rest[end..end + inner.0]);
                    out.push_str(&fresh);
                    rest = &rest[end + inner.1..];
                    slot += 1;
                    continue;
                }
            }
            _ => out.push_str(old),
        }
        rest = &rest[end..];
        slot += 1;
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// Where the content of the cache that follows a formula starts and ends
/// in `xml` (which starts at the formula's closing tag), and whether it
/// holds numbers: `None` when no `numCache` or `strCache` follows.
fn cache_after(xml: &str) -> Option<((usize, usize), bool)> {
    let close = xml.find('>')? + 1;
    let open = close + xml[close..].find(|c: char| !c.is_whitespace())?;
    let tag_end = open + xml[open..].find('>')?;
    let tag = xml.get(open + 1..tag_end)?;
    if tag.ends_with('/') {
        return None;
    }
    let name = tag.split_whitespace().next()?;
    let numeric = match name.rsplit(':').next()? {
        "numCache" => true,
        "strCache" => false,
        _ => return None,
    };
    let start = tag_end + 1;
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    Some(((start, end), numeric))
}

/// Where the text of the next formula element in `xml` starts and ends.
fn find_formula(xml: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    loop {
        let at = from + xml[from..].find("f>")?;
        let open = xml[..at].rfind('<')?;
        let name = &xml[open + 1..at];
        // `<c:f>` or `<f>`, not `</c:f>` nor a longer name ending in f.
        if name.is_empty() || (name.ends_with(':') && !name.contains(['/', ' '])) {
            let start = at + 2;
            let end = start + xml[start..].find("</")?;
            return Some((start, end));
        }
        from = at + 2;
    }
}

/// Text written in the chart rather than read from cells.
pub(crate) fn literal(text: &str) -> Source {
    Source {
        cached: if text.is_empty() {
            Vec::new()
        } else {
            vec![Some(Datum::Text(text.to_owned()))]
        },
        ..Source::default()
    }
}

/// The PivotTable a chart is of (`pivotSource`), the formats its series
/// have and the buttons it shows.
fn pivot_link(space: &Node, accents: &[u32; 6], room: &Room) -> Option<PivotLink> {
    let from = space.child("pivotSource")?;
    let exts = || space.child("extLst").into_iter().flat_map(|l| l.all("ext"));
    let options = exts().find_map(|e| e.child("pivotOptions"));
    let shows = |name: &str| options.and_then(|o| o.flag(name)).unwrap_or(false);
    // Without the options, as files before Excel 2010 are, it has none.
    let buttons = FieldButtons {
        filters: shows("dropZoneFilter"),
        axis: shows("dropZoneCategories"),
        values: shows("dropZoneData"),
        legend: shows("dropZoneSeries"),
        shown: shows("dropZonesVisible"),
        expand: exts()
            .find_map(|e| e.child("pivotOptions16"))
            .and_then(|o| o.flag("showExpandCollapseFieldButtons"))
            .unwrap_or(false),
    };
    let formats = space
        .at(&["chart", "pivotFmts"])
        .into_iter()
        .flat_map(|l| l.all("pivotFmt"))
        .filter_map(|node| {
            let mut look = series(node, accents, None, room);
            // The first accent is what one without a colour of its own is
            // given.
            for color in [&mut look.fill, &mut look.line] {
                *color = color.filter(|c| *c != accents[0]);
            }
            Some((node.val("idx")?.parse().ok()?, 0, look))
        })
        .collect();
    // The series all have the table's lines for categories.
    let categories = space
        .at(&["chart", "plotArea"])?
        .children
        .iter()
        .filter(|n| n.name.ends_with("Chart"))
        .find_map(|n| n.child("ser")?.child("cat"));
    let mut levels = Vec::new();
    if let Some(cache) = categories.and_then(|c| c.at(&["multiLvlStrRef", "multiLvlStrCache"])) {
        for level in cache.all("lvl") {
            let names = points(cache, level, room, |text| text.to_owned());
            levels.insert(
                0,
                names.into_iter().map(Option::unwrap_or_default).collect(),
            );
        }
        // The levels are as long as the longest, however it was held.
        let longest = levels.iter().map(Vec::len).max().unwrap_or(0);
        for names in &mut levels {
            if room.takes(longest - names.len()) {
                names.resize(longest, String::new());
            }
        }
    } else if let Some(one) = categories.and_then(|c| data(c, room)) {
        let text = |d: Option<Datum>| match d {
            Some(Datum::Text(t)) => t,
            Some(Datum::Number(n)) => n.to_string(),
            None => String::new(),
        };
        levels.push(one.cached.into_iter().map(text).collect());
    }
    Some(PivotLink {
        source: from.child("name")?.text.clone(),
        table: None,
        id: from.val("fmtId").and_then(|v| v.parse().ok()).unwrap_or(0),
        buttons,
        formats,
        shown: Vec::new(),
        worn: Vec::new(),
        keys: Vec::new(),
        points: Vec::new(),
        point_fills: Vec::new(),
        levels,
    })
}

/// The most points a series has: as many as a sheet has rows.
const MOST_POINTS: usize = 1 << 20;

/// How many more places without a point the caches of one part may have.
/// A file can claim any count for any number of them, and give a point any
/// place: the points it has are held whatever the count, being no more
/// than the file is long, and what lies between and after them only as far
/// as this goes.
pub(crate) struct Room(Cell<usize>);

impl Room {
    /// More than Excel's charts have, and no more memory than a chart is
    /// worth.
    pub(crate) fn new() -> Self {
        Self(Cell::new(1 << 21))
    }

    /// Puts `value` in place `index` of `out`, unless that is further off
    /// than there is room for or than a sheet has rows.
    pub(crate) fn put<T: Clone>(&self, out: &mut Vec<Option<T>>, index: usize, value: T) {
        if index >= out.len() {
            if index >= MOST_POINTS || !self.takes(index - out.len()) {
                return;
            }
            out.resize(index + 1, None);
        }
        out[index] = Some(value);
    }

    /// Takes `places` of what there is, or nothing if there are not so many.
    fn takes(&self, places: usize) -> bool {
        let left = self.0.get().checked_sub(places);
        self.0.set(left.unwrap_or(self.0.get()));
        left.is_some()
    }
}

/// The points under `node`, each put through `read`, in their places; as
/// many places as `cache` says there are, while there is `room` for them.
fn points<T: Clone>(
    cache: &Node,
    node: &Node,
    room: &Room,
    read: impl Fn(&str) -> T,
) -> Vec<Option<T>> {
    let mut out: Vec<Option<T>> = Vec::new();
    for pt in node.all("pt") {
        let index = pt.attr("idx").and_then(|i| i.parse::<usize>().ok());
        if let (Some(index), Some(v)) = (index, pt.child("v")) {
            room.put(&mut out, index, read(&v.text));
        }
    }
    let count = cache.val("ptCount").and_then(|v| v.parse::<usize>().ok());
    let count = count.unwrap_or(0).min(MOST_POINTS);
    if count > out.len() && room.takes(count - out.len()) {
        out.resize(count, None);
    }
    out
}

/// A reference with its cache (`strRef`, `numRef`, `multiLvlStrRef`), or
/// literal data (`strLit`, `numLit`).
fn source(node: &Node, room: &Room) -> Source {
    let cache = node
        .children
        .iter()
        .find(|c| matches!(c.name.as_str(), "strCache" | "numCache"))
        // Several levels of labels: the innermost is the first.
        .or_else(|| node.at(&["multiLvlStrCache", "lvl"]))
        .or_else(|| matches!(node.name.as_str(), "strLit" | "numLit").then_some(node));
    let numeric = cache.is_some_and(|c| c.name.starts_with("num"));
    let read = |text: &str| match text.trim().parse::<f64>() {
        Ok(n) if numeric => Datum::Number(n),
        _ => Datum::Text(text.to_owned()),
    };
    // Of several levels, the count is given once for all.
    let counted = node.child("multiLvlStrCache").or(cache);
    let cached = match cache.zip(counted) {
        Some((cache, counted)) => points(counted, cache, room, read),
        None => Vec::new(),
    };
    Source {
        formula: node.child("f").map(|f| f.text.trim().to_owned()),
        slot: node.child("f").map(|f| f.slot),
        cached,
        format: cache
            .and_then(|c| c.child("formatCode"))
            .map(|f| f.text.clone()),
    }
}

/// The data under `tx`, `cat`, `val`, `xVal` or `yVal`.
fn data(node: &Node, room: &Room) -> Option<Source> {
    if let Some(v) = node.child("v") {
        return Some(literal(&v.text));
    }
    node.children
        .iter()
        .find(|c| {
            matches!(
                c.name.as_str(),
                "strRef" | "numRef" | "multiLvlStrRef" | "strLit" | "numLit"
            )
        })
        .map(|c| source(c, room))
}

/// The colour a fill names: an RGB value, or one of the theme's accents,
/// with the lightening and darkening the file asks of it.
fn color(fill: &Node, accents: &[u32; 6]) -> Option<u32> {
    crate::chart_look::shade(fill, accents).map(|s| s.rgb)
}

/// What a `dLbls` shows; `None` when it is deleted.
fn labels(node: &Node) -> Option<DataLabels> {
    if node.flag("delete") == Some(true) {
        return None;
    }
    let show = |name: &str| node.flag(name).unwrap_or(false);
    Some(DataLabels {
        value: show("showVal"),
        category: show("showCatName"),
        series: show("showSerName"),
        percent: show("showPercent"),
        position: node.val("dLblPos").and_then(|p| {
            Some(match p {
                "ctr" => LabelPos::Center,
                "inEnd" => LabelPos::InsideEnd,
                "inBase" => LabelPos::InsideBase,
                "outEnd" => LabelPos::OutsideEnd,
                "bestFit" => LabelPos::BestFit,
                "l" => LabelPos::Left,
                "r" => LabelPos::Right,
                "t" => LabelPos::Above,
                "b" => LabelPos::Below,
                _ => return None,
            })
        }),
        separator: node.child("separator").map(|s| s.text.clone()),
        format: own_format(node),
        hidden: in_order(
            node.all("dLbl")
                .filter(|l| l.flag("delete") == Some(true))
                .filter_map(|l| l.val("idx")?.parse().ok()),
        ),
        cells: None,
        callout: extended(node, "spPr")
            .and_then(|sp| sp.child("prstGeom"))
            .is_some_and(|shape| shape.attr("prst") == Some("wedgeRectCallout")),
        from_cells: node.child("extLst").is_some_and(|list| {
            list.all("ext")
                .any(|ext| ext.flag("showDataLabelsRange") == Some(true))
        }),
        own: by_point(
            node.all("dLbl")
                .filter(|l| l.flag("delete") != Some(true))
                .filter_map(|l| Some((l.val("idx")?.parse().ok()?, own_words(l)?)))
                .collect(),
        ),
    })
}

/// The element `name` that a later edition of the format has put among the
/// extensions of `node`.
fn extended<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    let list = node.child("extLst")?;
    list.all("ext").find_map(|ext| ext.child(name))
}

/// What the label `node` says of its own; `None` when that is what every
/// label can say, a field of it after another, which Excel writes out for
/// each once they say what cells do.
fn own_words(node: &Node) -> Option<Vec<LabelPiece>> {
    let tx = node.child("tx")?;
    let Some(rich) = tx.child("rich") else {
        // Read from a cell.
        let cache = tx.at(&["strRef", "strCache"])?;
        let text: Vec<&str> = cache
            .all("pt")
            .filter_map(|pt| Some(pt.child("v")?.text.as_str()))
            .collect();
        return Some(vec![LabelPiece::Text(text.join(" "))]);
    };
    let mut out = Vec::new();
    for (n, line) in rich.all("p").enumerate() {
        if n > 0 {
            out.push(LabelPiece::Text("\n".to_owned()));
        }
        for run in &line.children {
            let field = match (run.name.as_str(), run.attr("type")) {
                ("r", _) => None,
                ("br", _) => {
                    out.push(LabelPiece::Text("\n".to_owned()));
                    continue;
                }
                ("fld", Some("CELLRANGE")) => Some(LabelField::Cells),
                ("fld", Some("SERIESNAME")) => Some(LabelField::Series),
                ("fld", Some("CATEGORYNAME" | "XVALUE")) => Some(LabelField::Category),
                ("fld", Some("VALUE" | "YVALUE")) => Some(LabelField::Value),
                ("fld", Some("PERCENTAGE")) => Some(LabelField::Percent),
                // That of a cell, as it was last seen.
                ("fld", _) => None,
                _ => continue,
            };
            let text = || run.child("t").map(|t| t.text.clone()).unwrap_or_default();
            out.push(match field {
                Some(field) => LabelPiece::Field(field),
                None => LabelPiece::Text(text()),
            });
        }
    }
    let between = |text: &str| matches!(text, "," | ";" | "." | "" | "\n");
    let common = out.iter().any(|p| matches!(p, LabelPiece::Field(_)))
        && out.iter().all(|piece| match piece {
            LabelPiece::Text(text) => between(text) || between(text.trim_matches(' ')),
            LabelPiece::Field(_) => true,
        });
    (!common && !out.is_empty()).then_some(out)
}

/// The points of `of`, each once and in order.
pub(crate) fn in_order(of: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut points: Vec<u32> = of.collect();
    points.sort_unstable();
    points.dedup();
    points
}

/// The number format of `numFmt` under `node`, unless it follows the
/// data's or is General.
fn own_format(node: &Node) -> Option<String> {
    node.child("numFmt")
        .filter(|f| !matches!(f.attr("sourceLinked"), Some("1" | "true")))
        .and_then(|f| f.attr("formatCode"))
        .filter(|f| !f.eq_ignore_ascii_case("general"))
        .map(str::to_owned)
}

/// The lines and bars a plot has between its series.
fn plot_lines(node: &Node, accents: &[u32; 6]) -> PlotLines {
    let fill = |bars: &Node, name: &str| {
        bars.at(&[name, "spPr", "solidFill"])
            .and_then(|f| color(f, accents))
    };
    PlotLines {
        drop: node.child("dropLines").is_some(),
        high_low: node.child("hiLowLines").is_some(),
        up_down: node.child("upDownBars").map(|bars| UpDownBars {
            gap: bars.within("gapWidth", 0., 500.).unwrap_or(150.) / 100.,
            up: fill(bars, "upBars"),
            down: fill(bars, "downBars"),
        }),
        series: node.child("serLines").is_some(),
    }
}

/// The weight of the line `ln` in points, 1584 at the most.
fn weight(ln: &Node) -> Option<f32> {
    let emu = ln.attr("w")?.parse::<f32>().ok()?;
    (!emu.is_nan()).then(|| (emu / 12_700.).clamp(0., 1584.))
}

/// The colour and width (in points) of the line `spPr` gives.
fn line_style(node: &Node, accents: &[u32; 6]) -> (Option<u32>, Option<f32>) {
    let line = node.at(&["spPr", "ln"]);
    (
        line.and_then(|l| l.child("solidFill"))
            .and_then(|f| color(f, accents)),
        line.and_then(weight),
    )
}

/// A trendline, one of no kind there is being a straight line: each in the
/// file is one of the series', by which a change finds its place.
fn trendline(node: &Node, accents: &[u32; 6]) -> Trendline {
    let number = |name: &str| node.finite(name);
    let kind = match node.val("trendlineType").unwrap_or_default() {
        "exp" => TrendKind::Exponential,
        "log" => TrendKind::Logarithmic,
        "poly" => TrendKind::Polynomial(number("order").map_or(2, |o| o.clamp(2., 6.) as u8)),
        "power" => TrendKind::Power,
        "movingAvg" => {
            TrendKind::MovingAverage(number("period").map_or(2, |p| p.clamp(2., 255.) as u32))
        }
        _ => TrendKind::Linear,
    };
    let (color, width) = line_style(node, accents);
    Trendline {
        kind,
        name: node
            .child("name")
            .map(|n| n.text.clone())
            .filter(|n| !n.is_empty()),
        forward: number("forward").unwrap_or(0.),
        backward: number("backward").unwrap_or(0.),
        intercept: number("intercept"),
        color,
        width,
        dashed: node
            .at(&["spPr", "ln", "prstDash"])
            .and_then(|d| d.attr("val"))
            .is_some_and(|d| d != "solid"),
        equation: node.flag("dispEq").unwrap_or(false),
        r_squared: node.flag("dispRSqr").unwrap_or(false),
        format: node.child("trendlineLbl").and_then(own_format),
    }
}

fn error_bars(node: &Node, accents: &[u32; 6], room: &Room) -> ErrorBars {
    let value = node.finite("val").unwrap_or(1.);
    let custom = |name: &str| node.child(name).and_then(|n| data(n, room));
    let amount = match node.val("errValType").unwrap_or("fixedVal") {
        "percentage" => ErrorAmount::Percent(value),
        "stdDev" => ErrorAmount::StdDev(value),
        "stdErr" => ErrorAmount::StdErr,
        "cust" => ErrorAmount::Custom {
            plus: custom("plus"),
            minus: custom("minus"),
        },
        _ => ErrorAmount::Fixed(value),
    };
    let kind = node.val("errBarType").unwrap_or("both");
    let (color, width) = line_style(node, accents);
    ErrorBars {
        along_x: node.val("errDir") == Some("x"),
        plus: kind != "minus",
        minus: kind != "plus",
        amount,
        no_end_cap: node.flag("noEndCap").unwrap_or(false),
        color,
        width,
    }
}

fn series(
    node: &Node,
    accents: &[u32; 6],
    plot_labels: Option<&DataLabels>,
    room: &Room,
) -> Series {
    let data = |node: &Node| data(node, room);
    let shape = node.child("spPr");
    let line = shape.and_then(|s| s.child("ln"));
    Series {
        index: node
            .val("idx")
            .and_then(|v| v.parse().ok())
            .unwrap_or_default(),
        name: node.child("tx").and_then(data),
        categories: node
            .child("cat")
            .or_else(|| node.child("xVal"))
            .and_then(data),
        values: node
            .child("val")
            .or_else(|| node.child("yVal"))
            .and_then(data),
        sizes: node.child("bubbleSize").and_then(data),
        fill: shape
            .and_then(|s| s.child("solidFill"))
            .and_then(|f| color(f, accents)),
        line: line
            .and_then(|l| l.child("solidFill"))
            .and_then(|f| color(f, accents)),
        no_line: line.is_some_and(|l| l.child("noFill").is_some()),
        line_width: line.and_then(weight),
        markers: node
            .at(&["marker", "symbol"])
            .and_then(|s| s.attr("val"))
            .map(|symbol| symbol != "none"),
        smooth: node.flag("smooth").unwrap_or(false),
        point_fills: by_point(
            node.all("dPt")
                .filter_map(|pt| {
                    let index = pt.val("idx")?.parse().ok()?;
                    let fill = color(pt.at(&["spPr", "solidFill"])?, accents)?;
                    Some((index, fill))
                })
                .collect(),
        ),
        extras: SeriesExtras {
            labels: node
                .child("dLbls")
                .is_some_and(|l| !l.flag("delete").unwrap_or(false)),
            trendlines: node.all("trendline").count() as u32,
            error_bars: node
                .all("errBars")
                .filter(|e| e.val("errDir") != Some("x"))
                .count() as u32,
            x_error_bars: node
                .all("errBars")
                .filter(|e| e.val("errDir") == Some("x"))
                .count() as u32,
        },
        detail: SeriesDetail {
            labels: match node.child("dLbls") {
                Some(own) => labels(own),
                None => plot_labels.cloned(),
            }
            .map(|labels| DataLabels {
                cells: extended(node, "datalabelsRange").map(|range| {
                    let f = range.child("f");
                    let cache = range.child("dlblRangeCache");
                    let text = |t: &str| Datum::Text(t.to_owned());
                    Source {
                        formula: f.map(|f| f.text.trim().to_owned()),
                        slot: f.map(Node::slot),
                        cached: cache.map_or_else(Vec::new, |c| points(c, c, room, text)),
                        format: None,
                    }
                }),
                ..labels
            })
            .filter(DataLabels::shows),
            trendlines: node
                .all("trendline")
                .map(|t| trendline(t, accents))
                .collect(),
            error_bars: node
                .all("errBars")
                .map(|e| error_bars(e, accents, room))
                .collect(),
            explosion: node
                .val("explosion")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            exploded: by_point(
                node.all("dPt")
                    .filter_map(|p| {
                        Some((
                            p.val("idx")?.parse().ok()?,
                            p.val("explosion")?.parse().ok()?,
                        ))
                    })
                    .collect(),
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long part asked for again is not read again, in other colours it
    /// is, and nothing is kept for longer than it is asked for.
    #[test]
    fn a_long_part_is_read_once() {
        let part = |name: &str| {
            format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>{name}</c:v></c:tx></c:ser></c:barChart></c:plotArea></c:chart><!--{}--></c:chartSpace>"#,
                "x".repeat(1 << 18)
            )
        };
        let kept = || KEPT.with_borrow(|kept| kept.as_ref().map(Vec::len));
        let (a, b) = (part("a"), part("b"));
        let like = Chart::default();
        let other = Chart {
            accents: [1; 6],
            ..Chart::default()
        };
        let plain = read_like(&a, &like).unwrap();
        assert_eq!(kept(), None);
        {
            let _once = ReadOnce::new();
            assert!(read_like(&a, &like).unwrap() == plain);
            assert!(read_like(&a, &like).unwrap() == plain);
            assert_eq!(kept(), Some(1));
            assert!(read_like(&b, &like).unwrap() != plain);
            drop(ReadOnce::new());
            assert_eq!(kept(), Some(2));
            let recolored = read_like(&a, &other).unwrap();
            assert_eq!(recolored.accents, other.accents);
        }
        assert_eq!(kept(), None);
    }
    use crate::package::MAX_NESTING;
    use zcel_core::chart::OFFICE_ACCENTS;

    const HEAD: &str = r#"<?xml version="1.0"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#;

    fn chart(body: &str) -> Chart {
        read(
            &format!("{HEAD}<c:chart>{body}</c:chart></c:chartSpace>"),
            OFFICE_ACCENTS,
        )
        .unwrap()
    }

    /// A file made to use up the stack: parsing, walking and dropping a
    /// tree each go as deep as it does.
    #[test]
    fn elements_nested_without_end_are_no_chart() {
        let nested = |depth: usize| {
            let (open, close) = ("<a:x>".repeat(depth), "</a:x>".repeat(depth));
            format!(
                "{HEAD}<c:chart><c:title><c:tx><c:rich>{open}<a:p><a:r><a:t>Deep</a:t></a:r></a:p>{close}</c:rich></c:tx></c:title><c:plotArea/></c:chart></c:chartSpace>"
            )
        };
        assert_eq!(read(&nested(1_000_000), OFFICE_ACCENTS), None);
        assert_eq!(read(&nested(MAX_NESTING), OFFICE_ACCENTS), None);
        let chart = read(&nested(MAX_NESTING - 9), OFFICE_ACCENTS).unwrap();
        assert!(format!("{:?}", chart.title).contains("Deep"));
    }

    #[test]
    fn a_column_chart_is_read_with_its_series_axes_and_legend() {
        let chart = chart(
            r#"<c:title><c:tx><c:rich><a:p><a:r><a:t>Sales &amp; </a:t></a:r><a:r><a:t>costs</a:t></a:r></a:p></c:rich></c:tx></c:title>
            <c:autoTitleDeleted val="0"/>
            <c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:varyColors val="0"/>
              <c:ser><c:idx val="3"/><c:tx><c:strRef><c:f>Data!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>North</c:v></c:pt></c:strCache></c:strRef></c:tx>
                <c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:ln w="19050"><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="50000"/></a:schemeClr></a:solidFill></a:ln></c:spPr>
                <c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></c:spPr></c:dPt>
                <c:cat><c:strRef><c:f>Data!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Jan</c:v></c:pt><c:pt idx="2"><c:v>Mar</c:v></c:pt></c:strCache></c:strRef></c:cat>
                <c:val><c:numRef><c:f>Data!$B$2:$B$4</c:f><c:numCache><c:formatCode>0.0</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val>
              </c:ser><c:gapWidth val="80"/></c:barChart>
              <c:catAx><c:scaling><c:orientation val="maxMin"/></c:scaling><c:delete val="0"/><c:title><c:tx><c:rich><a:p><a:r><a:t>Month</a:t></a:r></a:p></c:rich></c:tx></c:title></c:catAx>
              <c:valAx><c:scaling><c:max val="10"/><c:min val="-2"/></c:scaling><c:delete val="1"/><c:majorGridlines/><c:numFmt formatCode="0%" sourceLinked="0"/><c:majorUnit val="4"/></c:valAx>
            </c:plotArea><c:legend><c:legendPos val="b"/></c:legend><c:plotVisOnly val="0"/>"#,
        );
        assert_eq!(
            chart.title.as_ref().map(|t| &t.cached),
            Some(&vec![Some(Datum::Text("Sales & costs".to_owned()))])
        );
        assert_eq!(chart.legend, Some(LegendPos::Bottom));
        assert!(!chart.visible_only);
        assert_eq!(
            chart.plots[0].kind,
            PlotKind::Bar {
                horizontal: false,
                grouping: Grouping::Stacked,
                gap: 0.8,
                overlap: 0.,
            }
        );
        let series = &chart.plots[0].series[0];
        assert_eq!(series.index, 3);
        let slots: Vec<u32> = chart.formulas().iter().map(|(slot, _)| *slot).collect();
        assert_eq!(slots, [0, 1, 2]);
        assert_eq!(series.fill, Some(0xFF0000));
        assert_eq!(series.line, Some(0x843C0B), "accent 2 at half its light");
        assert_eq!(series.line_width, Some(1.5));
        assert_eq!(series.point_fills, [(1, 0x00FF00)]);
        let name = series.name.as_ref().unwrap();
        assert_eq!(name.formula.as_deref(), Some("Data!$B$1"));
        let cats = series.categories.as_ref().unwrap();
        assert_eq!(
            cats.cached,
            [
                Some(Datum::Text("Jan".to_owned())),
                None,
                Some(Datum::Text("Mar".to_owned()))
            ]
        );
        let values = series.values.as_ref().unwrap();
        assert_eq!(values.format.as_deref(), Some("0.0"));
        assert_eq!(
            values.cached,
            [Some(Datum::Number(1.5)), Some(Datum::Number(2.)), None]
        );
        assert_eq!(
            chart
                .category_axis
                .title
                .as_ref()
                .map(|t| t.input())
                .as_deref(),
            Some("Month")
        );
        assert!(chart.category_axis.reversed && !chart.category_axis.deleted);
        let value = &chart.value_axis;
        assert_eq!(
            (value.min, value.max, value.major_unit),
            (Some(-2.), Some(10.), Some(4.))
        );
        assert!(value.deleted && value.gridlines);
        assert_eq!(value.format.as_deref(), Some("0%"));
    }

    #[test]
    fn the_other_kinds_are_told_apart() {
        let kind = |body: &str| {
            chart(&format!("<c:plotArea>{body}</c:plotArea>")).plots[0]
                .kind
                .clone()
        };
        assert_eq!(
            kind(
                r#"<c:barChart><c:barDir val="bar"/><c:grouping val="percentStacked"/></c:barChart>"#
            ),
            PlotKind::Bar {
                horizontal: true,
                grouping: Grouping::PercentStacked,
                gap: 1.5,
                overlap: 0.,
            }
        );
        assert_eq!(
            kind(r#"<c:lineChart><c:grouping val="standard"/><c:marker val="1"/></c:lineChart>"#),
            PlotKind::Line {
                grouping: Grouping::Standard,
                markers: true
            }
        );
        assert_eq!(
            kind(
                r#"<c:doughnutChart><c:firstSliceAng val="90"/><c:holeSize val="60"/></c:doughnutChart>"#
            ),
            PlotKind::Pie {
                hole: 0.6,
                first_angle: 90.
            }
        );
        assert_eq!(
            kind(r#"<c:scatterChart><c:scatterStyle val="marker"/></c:scatterChart>"#),
            PlotKind::Scatter {
                lines: false,
                markers: true
            }
        );
        assert_eq!(
            kind(r#"<c:radarChart><c:radarStyle val="filled"/></c:radarChart>"#),
            PlotKind::Radar {
                markers: false,
                filled: true
            }
        );
        assert_eq!(
            kind(
                r#"<c:bubbleChart><c:bubbleScale val="50"/><c:sizeRepresents val="w"/></c:bubbleChart>"#
            ),
            PlotKind::Bubble {
                scale: 0.5,
                by_width: true,
                negative: false
            }
        );
        assert_eq!(kind("<c:stockChart/>"), PlotKind::Stock);
        assert_eq!(
            kind("<c:surface3DChart/>"),
            PlotKind::Surface { wireframe: false }
        );
        assert_eq!(
            kind("<c:ofPieChart/>"),
            PlotKind::Other("ofPieChart".to_owned())
        );
        // A pie varies its slices unless told otherwise; a series can hide
        // its markers and its line; a scatter series has x and y values.
        let pie = chart("<c:plotArea><c:pieChart/></c:plotArea>");
        assert!(pie.plots[0].vary_colors);
        let scatter = chart(
            r#"<c:plotArea><c:scatterChart><c:ser><c:tx><c:v>Points</c:v></c:tx><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker><c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numRef><c:f>A!$B:$B</c:f></c:numRef></c:yVal></c:ser></c:scatterChart>
            <c:valAx><c:axPos val="b"/><c:title><c:tx><c:rich><a:p><a:r><a:t>x</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx><c:valAx><c:axPos val="l"/><c:majorGridlines/></c:valAx></c:plotArea>"#,
        );
        let series = &scatter.plots[0].series[0];
        assert!(series.no_line);
        assert_eq!(series.markers, Some(false));
        assert_eq!(
            series.name.as_ref().map(|n| &n.cached),
            Some(&vec![Some(Datum::Text("Points".to_owned()))])
        );
        assert_eq!(
            series.categories.as_ref().map(|c| &c.cached),
            Some(&vec![Some(Datum::Number(1.)), Some(Datum::Number(2.))])
        );
        assert_eq!(
            series.values.as_ref().and_then(|v| v.formula.as_deref()),
            Some("A!$B:$B")
        );
        assert_eq!(
            scatter
                .category_axis
                .title
                .as_ref()
                .map(|t| t.input())
                .as_deref(),
            Some("x")
        );
        assert!(scatter.value_axis.gridlines && !scatter.category_axis.gridlines);
        // Its formulas are numbered as the file has them, and one zcel
        // makes no use of is kept track of.
        let with_bars = chart(
            r#"<c:plotArea><c:barChart><c:ser><c:tx><c:strRef><c:f>A!$B$1</c:f></c:strRef></c:tx><c:errBars><c:plus><c:numRef><c:f>A!$D$2:$D$4</c:f></c:numRef></c:plus></c:errBars><c:val><c:numRef><c:f>A!$B$2:$B$4</c:f></c:numRef></c:val></c:ser></c:barChart></c:plotArea>"#,
        );
        assert_eq!(with_bars.other_formulas, [(1, "A!$D$2:$D$4".to_owned())]);
        assert_eq!(
            with_bars.plots[0].series[0].values.as_ref().unwrap().slot,
            Some(2)
        );
        assert!(read("<nothing/>", OFFICE_ACCENTS).is_none());
        assert!(read("<c:chartSpace", OFFICE_ACCENTS).is_none());
    }

    #[test]
    fn changed_formulas_are_written_back_in_their_places() {
        let xml = "<c:ser><c:tx><c:strRef><c:f>A!$B$1</c:f></c:strRef></c:tx><c:val><c:numRef>\
                   <c:f>A!$B$2:$B$4</c:f><c:numCache><c:formatCode>0</c:formatCode></c:numCache>\
                   </c:numRef></c:val><c:perf>x</c:perf></c:ser>";
        assert_eq!(
            with_formulas(xml, &[(0, "A!$B$1"), (1, "A!$B$2:$B$4")]),
            None
        );
        let moved = with_formulas(xml, &[(1, "'R&D'!$C$2:$C$9")]).unwrap();
        assert!(moved.contains("<c:f>A!$B$1</c:f>"));
        assert!(moved.contains("<c:f>'R&amp;D'!$C$2:$C$9</c:f><c:numCache>"));
        assert!(moved.ends_with("<c:perf>x</c:perf></c:ser>"));
        assert_eq!(moved.matches("<c:f>").count(), 2);
    }

    /// What a part says of each of very many points, in any order, is
    /// found again without going through it all for each.
    #[test]
    fn very_many_slices_each_with_a_look_of_its_own_are_drawn_without_waiting() {
        const SLICES: u32 = 100_000;
        let points: String = (0..SLICES)
            .rev()
            .map(|i| format!(r#"<c:dPt><c:idx val="{i}"/><c:explosion val="{}"/><c:spPr><a:solidFill><a:srgbClr val="{i:06X}"/></a:solidFill></c:spPr></c:dPt>"#, i % 50))
            .collect();
        let labels: String = (0..SLICES)
            .map(|i| format!(r#"<c:dLbl><c:idx val="{i}"/><c:delete val="1"/></c:dLbl>"#))
            .collect();
        let values: String = (0..SLICES)
            .map(|i| format!(r#"<c:pt idx="{i}"><c:v>1</c:v></c:pt>"#))
            .collect();
        let started = std::time::Instant::now();
        let chart = chart(&format!(
            r#"<c:plotArea><c:pieChart><c:varyColors val="1"/><c:ser><c:idx val="0"/>{points}<c:dLbls>{labels}<c:showVal val="1"/></c:dLbls><c:val><c:numLit><c:ptCount val="{SLICES}"/>{values}</c:numLit></c:val></c:ser></c:pieChart></c:plotArea>"#
        ));
        let series = &chart.plots[0].series[0];
        assert_eq!(series.detail.pulled(49), 49);
        assert_eq!(series.detail.pulled(SLICES), 0);
        assert_eq!(series.point_fills[7], (7, 7));
        let book = zcel_core::Book::new();
        let data = book.chart_data(book.first_sheet(), &chart);
        zcel_core::chart::layout(&chart, &data, (480., 288.), &|t, s, _| {
            t.len() as f32 * s / 2.
        });
        // A few seconds without optimization on a busy machine; minutes
        // when each point goes through all the others.
        assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    }

    /// A part can claim a million points for each of any number of series
    /// or levels of labels, and put a point in the last place of each: the
    /// points it has are read, and the places between them only as far as
    /// a chart has them. A real chart's are as it says.
    #[test]
    fn caches_are_no_longer_than_their_points_where_very_many_are_claimed() {
        let point = |i: u32, v: &str| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#);
        let part = |sources: usize, count: u64, last: u32| {
            let level = format!("<c:lvl>{}{}</c:lvl>", point(0, "a"), point(1, "b"));
            let values = format!(
                r#"<c:ser><c:idx val="0"/><c:val><c:numLit><c:ptCount val="{count}"/>{}{}</c:numLit></c:val></c:ser>"#,
                point(0, "1"),
                point(last, "2"),
            );
            format!(
                r#"{HEAD}<c:pivotSource><c:name>[b.xlsx]S!T</c:name><c:fmtId val="0"/></c:pivotSource><c:chart><c:plotArea><c:barChart><c:ser><c:idx val="0"/><c:cat><c:multiLvlStrRef><c:f>S!$A$2:$B$3</c:f><c:multiLvlStrCache><c:ptCount val="{count}"/>{}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat></c:ser>{}</c:barChart></c:plotArea></c:chart></c:chartSpace>"#,
                level.repeat(sources),
                values.repeat(sources),
            )
        };
        let read = |xml: &str| {
            let chart = read(xml, OFFICE_ACCENTS).unwrap();
            let levels = &chart.pivot.as_ref().unwrap().levels;
            let levels: Vec<usize> = levels.iter().map(Vec::len).collect();
            let values = chart.plots[0]
                .series
                .iter()
                .filter_map(|s| s.values.clone());
            (levels, values.map(|v| v.cached).collect::<Vec<_>>())
        };
        let (levels, values) = read(&part(2, 5, 1));
        assert_eq!(levels, [5, 5]);
        let two = [Some(Datum::Number(1.)), Some(Datum::Number(2.))];
        assert_eq!(values[0][..2], two);
        assert_eq!(values[1][2..], [None, None, None]);
        for last in [1, (1 << 20) - 1] {
            let (levels, values) = read(&part(3000, 4_000_000_000, last));
            assert!(levels.iter().all(|n| *n >= 2));
            assert!(values.iter().all(|v| v[0] == two[0]));
            let held = levels.iter().sum::<usize>() + values.iter().map(Vec::len).sum::<usize>();
            assert!(held < 1 << 22, "{held} places");
        }
    }
}
