//! How a chart part paints its chart: the fills, lines, shadows and text
//! of its elements, for `zcel_core` to draw them ([`Look`]).

use std::collections::{BTreeMap, HashSet};

use zcel_core::chart::look::{
    AxisLook, Family, Hatch, Lettering, Look, Paint, PartLook, SeriesLook, Shade, Shadow, Stroke,
    Surface, Symbol,
};
use zcel_core::chart::palette::{Change, changed_by};
use zcel_core::chart::{Chart, Part, PlotKind, Series, of_point};

use crate::charts::Node;

/// EMUs in a pixel.
const EMU: f32 = 9525.;

/// The widest a line is and the furthest a shadow falls, in EMUs: as far
/// as Excel lets either be set, 1584 points.
const FAR: f32 = 1584. * 12_700.;

/// The number `name` of `node` says, unless it is none that can be
/// reckoned with.
fn number(node: &Node, name: &str) -> Option<f32> {
    let number = node.attr(name)?.parse::<f32>().ok()?;
    number.is_finite().then_some(number)
}

/// The colour under a fill (`solidFill`, `fgClr`, `gs`...): an RGB value
/// or one of the theme's, with the changes the file asks of it, in order.
pub(crate) fn shade(fill: &Node, accents: &[u32; 6]) -> Option<Shade> {
    let (node, base) = fill.children.iter().find_map(|node| {
        let val = node.attr("val")?;
        let base = match node.name.as_str() {
            "srgbClr" => u32::from_str_radix(val, 16).ok()?,
            "sysClr" => u32::from_str_radix(node.attr("lastClr")?, 16).ok()?,
            "prstClr" => match val {
                "black" => 0x000000,
                "white" => 0xFFFFFF,
                _ => return None,
            },
            "schemeClr" => match val {
                "accent1" => accents[0],
                "accent2" => accents[1],
                "accent3" => accents[2],
                "accent4" => accents[3],
                "accent5" => accents[4],
                "accent6" => accents[5],
                "tx1" | "dk1" => 0x000000,
                "bg1" | "lt1" => 0xFFFFFF,
                "tx2" | "dk2" => 0x44546A,
                "bg2" | "lt2" => 0xE7E6E6,
                _ => return None,
            },
            _ => return None,
        };
        Some((node, base))
    })?;
    let mut alpha = 1.;
    let changes: Vec<Change> = node
        .children
        .iter()
        .filter_map(|c| {
            let by = number(c, "val")? / 100_000.;
            Some(match c.name.as_str() {
                "lumMod" => Change::LumMod(by),
                "lumOff" => Change::LumOff(by),
                "satMod" => Change::SatMod(by),
                "shade" => Change::Shade(by),
                "tint" => Change::Tint(by),
                "alpha" => {
                    alpha = by;
                    return None;
                }
                _ => return None,
            })
        })
        .collect();
    Some(Shade {
        rgb: changed_by(base, &changes),
        alpha,
    })
}

/// What `node` (an `spPr` or `ln`) is filled with; `None` when it does not
/// say.
fn paint(node: &Node, accents: &[u32; 6]) -> Option<Paint> {
    if node.child("noFill").is_some() {
        return Some(Paint::None);
    }
    if let Some(fill) = node.child("solidFill") {
        return shade(fill, accents).map(Paint::Solid);
    }
    if let Some(fill) = node.child("gradFill") {
        let mut stops: Vec<(f32, Shade)> = fill
            .child("gsLst")?
            .all("gs")
            .filter_map(|gs| {
                let at = number(gs, "pos")? / 100_000.;
                Some((at, shade(gs, accents)?))
            })
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        if stops.is_empty() {
            return None;
        }
        return Some(match fill.child("path") {
            Some(path) => {
                let to = path.child("fillToRect");
                let side = |name: &str| {
                    let share = to.and_then(|t| number(t, name)).unwrap_or(0.) / 100_000.;
                    share.clamp(-10., 10.)
                };
                Paint::Radial {
                    center: (
                        (side("l") + 1. - side("r")) / 2.,
                        (side("t") + 1. - side("b")) / 2.,
                    ),
                    square: path.attr("path") != Some("circle"),
                    stops,
                }
            }
            None => Paint::Linear {
                angle: fill
                    .child("lin")
                    .and_then(|l| number(l, "ang"))
                    .unwrap_or(0.)
                    / 60_000.,
                stops,
            },
        });
    }
    let fill = node.child("pattFill")?;
    let fore = shade(fill.child("fgClr")?, accents)?;
    let back = shade(fill.child("bgClr")?, accents)?;
    Some(match hatch(fill.attr("prst").unwrap_or_default()) {
        Ok(hatch) => Paint::Pattern { hatch, fore, back },
        Err(share) => Paint::Solid(Shade {
            rgb: Shade {
                alpha: share,
                ..fore
            }
            .over(back.rgb),
            alpha: back.alpha,
        }),
    })
}

/// The lines of a preset pattern, eight pixels square; or for one of dots
/// and shapes how much of it is the foreground.
fn hatch(preset: &str) -> Result<Hatch, f32> {
    let (kind, angle) = if let Some(kind) = preset.strip_suffix("UpDiag") {
        (kind, -45.)
    } else if let Some(kind) = preset.strip_suffix("DnDiag") {
        (kind, 45.)
    } else if let Some(kind) = preset.strip_suffix("Horz") {
        (kind, 0.)
    } else if let Some(kind) = preset.strip_suffix("Vert") {
        (kind, 90.)
    } else {
        let share = preset
            .strip_prefix("pct")
            .and_then(|p| p.parse::<f32>().ok());
        return Err(share.map_or(0.5, |p| p / 100.));
    };
    let (spacing, width) = match kind {
        "nar" => (2., 1.),
        "lt" => (4., 1.),
        "dk" => (4., 2.),
        "wd" => (8., 3.),
        _ => (8., 1.),
    };
    // Counted along the rows, slanting lines are closer together.
    let slant = if angle == 45. || angle == -45. {
        std::f32::consts::FRAC_1_SQRT_2
    } else {
        1.
    };
    Ok(Hatch {
        angle,
        spacing: spacing * slant,
        width: width * slant,
    })
}

/// The line `ln` draws: `None` when it does not say, `Some(None)` for
/// none.
fn stroke(ln: &Node, accents: &[u32; 6]) -> Option<Option<Stroke>> {
    let shade = match paint(ln, accents)? {
        Paint::None => return Some(None),
        Paint::Solid(shade) => shade,
        // One colour for the whole line.
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
            let last = stops.len() - 1;
            Shade {
                rgb: Shade {
                    alpha: 0.5,
                    ..stops[0].1
                }
                .over(stops[last].1.rgb),
                alpha: (stops[0].1.alpha + stops[last].1.alpha) / 2.,
            }
        }
        Paint::Pattern { fore, .. } => fore,
    };
    Some(Some(Stroke {
        shade,
        width: number(ln, "w").map_or(1., |w| w.clamp(0., FAR) / EMU),
        dash: ln
            .child("prstDash")
            .and_then(|d| d.attr("val"))
            .and_then(|d| match d {
                "sysDot" => Some((1., 1.)),
                "sysDash" => Some((3., 1.)),
                "dot" => Some((1., 3.)),
                "dash" => Some((4., 3.)),
                "lgDash" => Some((8., 3.)),
                "solid" => None,
                _ => Some((4., 3.)),
            }),
        double: matches!(ln.attr("cmpd"), Some("dbl")),
    }))
}

/// The glow of an `spPr`.
fn glow(node: &Node, accents: &[u32; 6]) -> Option<Shadow> {
    let glow = node.at(&["effectLst", "glow"])?;
    let reach = number(glow, "rad").unwrap_or(0.).clamp(0., FAR) / EMU;
    Some(Shadow {
        shade: shade(glow, accents)?,
        blur: reach * 2.,
        offset: (0., 0.),
    })
}

/// The shadow of an `spPr`.
fn shadow(node: &Node, accents: &[u32; 6]) -> Option<Shadow> {
    let pixels = |n: &Node, name: &str| number(n, name).unwrap_or(0.).clamp(-FAR, FAR) / EMU;
    let cast = node.at(&["effectLst", "outerShdw"])?;
    let far = pixels(cast, "dist");
    let angle = number(cast, "dir").unwrap_or(0.) / 60_000.;
    let (sin, cos) = angle.to_radians().sin_cos();
    Some(Shadow {
        shade: shade(cast, accents)?,
        blur: pixels(cast, "blurRad"),
        offset: (far * cos, far * sin),
    })
}

/// How `owner`'s `spPr` paints it, `default` where it does not say.
fn surface(owner: &Node, accents: &[u32; 6], default: &Surface) -> Surface {
    let Some(node) = owner.child("spPr") else {
        return default.clone();
    };
    Surface {
        fill: paint(node, accents).unwrap_or_else(|| default.fill.clone()),
        line: node
            .child("ln")
            .and_then(|l| stroke(l, accents))
            .unwrap_or(default.line),
        shadow: shadow(node, accents),
        glow: glow(node, accents),
    }
}

/// How the text of `owner` (its `txPr`, or the text written in a title)
/// is set, `default` where it does not say.
fn lettering(owner: &Node, accents: &[u32; 6], default: Lettering) -> Lettering {
    fn first<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
        if node.name == name {
            return Some(node);
        }
        node.children.iter().find_map(|c| first(c, name))
    }
    let text = owner.child("txPr").or_else(|| owner.at(&["tx", "rich"]));
    let Some(text) = text else {
        return default;
    };
    let mut out = default;
    // In sixty-thousandths of a degree; what is out of range leaves
    // the turn to Excel.
    let turn = text.child("bodyPr").and_then(|b| b.attr("rot"));
    if let Some(turn) = turn.and_then(|t| t.parse::<f32>().ok()) {
        let degrees = turn / 60_000.;
        if degrees.abs() <= 90. {
            out.turn = Some(degrees);
        }
    }
    // What the paragraph says, and over it what its first run does.
    for props in [first(text, "defRPr"), first(text, "rPr")]
        .into_iter()
        .flatten()
    {
        if let Some(size) = number(props, "sz") {
            out.size = (size / 100. * 96. / 72.).clamp(4., 96.);
        }
        if let Some(bold) = props.attr("b") {
            out.face.bold = matches!(bold, "1" | "true");
        }
        if let Some(italic) = props.attr("i") {
            out.face.italic = matches!(italic, "1" | "true");
        }
        if let Some(underline) = props.attr("u") {
            out.face.underline = underline != "none";
        }
        if let Some(font) = props.child("latin").and_then(|l| l.attr("typeface")) {
            out.face.family = Family::named(font);
        }
        if let Some(caps) = props.attr("cap") {
            out.caps = caps == "all";
        }
        if let Some(shade) = props.child("solidFill").and_then(|f| shade(f, accents)) {
            out.color = shade.rgb;
        }
    }
    out
}

/// The line `node` is drawn as, one that is always there: with none it is
/// seen through.
fn rule(node: Option<&Node>, accents: &[u32; 6], default: Stroke) -> Stroke {
    match node.and_then(|n| stroke(n.at(&["spPr", "ln"])?, accents)) {
        Some(Some(line)) => line,
        Some(None) => Stroke {
            shade: Shade {
                alpha: 0.,
                ..default.shade
            },
            ..default
        },
        None => default,
    }
}

fn axis(node: &Node, accents: &[u32; 6], default: AxisLook) -> AxisLook {
    let lines = |name: &str, default: Stroke| rule(node.child(name), accents, default);
    AxisLook {
        line: node
            .at(&["spPr", "ln"])
            .and_then(|l| stroke(l, accents))
            .unwrap_or(default.line),
        text: lettering(node, accents, default.text),
        title: node
            .child("title")
            .map_or(default.title, |t| lettering(t, accents, default.title)),
        gridlines: lines("majorGridlines", default.gridlines),
        minor_gridlines: lines("minorGridlines", default.minor_gridlines),
    }
}

/// Light text on a dark chart.
const LIGHT: u32 = 0xD9D9D9;

fn dark(rgb: u32) -> bool {
    let channel = |shift: u32| (rgb >> shift) & 0xff;
    channel(16) * 3 + channel(8) * 6 + channel(0) < 128 * 10
}

/// The look of an extended chart (`cx:chartSpace`): `axes` as for
/// [`read`], and `drawn` the nodes of its series.
pub(crate) fn read_extended(
    space: &Node,
    chart: &Chart,
    axes: [Option<&Node>; 4],
    drawn: &[&Node],
) -> Look {
    let accents = &chart.accents;
    let default = Look::default();
    // Excel frames these in the grey it frames the others in, and keeps
    // their text dark on a dark ground.
    let base = lettering(space, accents, default.legend);
    let part = space.child("chart");
    let area = part.and_then(|c| c.child("plotArea"));
    let of = |name: &str| part.and_then(|c| c.child(name));
    let ground = area
        .and_then(|a| a.at(&["plotAreaRegion", "plotSurface"]))
        .map_or(Surface::NONE, |p| surface(p, accents, &Surface::NONE));
    let mut look = Look {
        area: surface(space, accents, &default.area),
        plot: ground,
        title: of("title").map_or(default.title, |t| lettering(t, accents, default.title)),
        legend: of("legend").map_or(base, |l| lettering(l, accents, base)),
        legend_box: of("legend").map_or(Surface::NONE, |l| surface(l, accents, &Surface::NONE)),
        ..default
    };
    for (look, node) in look.axes.iter_mut().zip(axes) {
        // The line of every axis shows.
        look.line = Some(Stroke::new(0xD9D9D9, 1.));
        if let Some(node) = node {
            *look = axis(node, accents, *look);
        }
    }
    for (node, series) in drawn.iter().zip(chart.all_series()) {
        let labels = node
            .child("dataLabels")
            .filter(|l| l.child("txPr").is_some());
        let labels = labels.map(|l| {
            (
                lettering(l, accents, look.label),
                surface(l, accents, &Surface::NONE),
            )
        });
        if node.child("spPr").is_some() || labels.is_some() {
            let color = series.fill;
            let plain = Surface::solid(color.unwrap_or_default());
            look.series.push(SeriesLook {
                index: series.index,
                point: None,
                color,
                body: surface(node, accents, &plain),
                marker: None,
                labels,
            });
        }
        for point in node.all("dataPt") {
            let index = point.attr("idx").and_then(|i| i.parse().ok());
            let Some((index, color)) =
                index.and_then(|i| Some((i, *of_point(&series.point_fills, i)?)))
            else {
                continue;
            };
            look.series.push(SeriesLook {
                index: series.index,
                point: Some(index),
                color: Some(color),
                body: surface(point, accents, &Surface::solid(color)),
                marker: None,
                labels: None,
            });
        }
    }
    look
}

/// Reads the looks of the trendlines and the error bars of `series`, whose
/// node is `ser`.
fn details(look: &mut Look, ser: &Node, series: &Series, accents: &[u32; 6]) {
    let line = |node: &Node| {
        let line = stroke(node.at(&["spPr", "ln"])?, accents)?;
        Some(Surface {
            line,
            ..Surface::NONE
        })
    };
    let index = series.index;
    for (n, (node, trend)) in ser
        .all("trendline")
        .zip(&series.detail.trendlines)
        .enumerate()
    {
        let n = n as u32;
        let part = Part::Trendline { series: index, n };
        look.parts.extend(line(node).map(|body| PartLook {
            body: Some(body),
            spec: (trend.color, trend.width),
            ..PartLook::new(part)
        }));
        let label = node.child("trendlineLbl");
        if let Some(label) = label.filter(|l| l.child("txPr").is_some()) {
            look.parts.push(PartLook {
                text: Some(lettering(label, accents, look.label)),
                body: Some(surface(label, accents, &Surface::NONE)),
                ..PartLook::new(Part::TrendlineLabel { series: index, n })
            });
        }
    }
    for (node, bars) in ser.all("errBars").zip(&series.detail.error_bars) {
        let part = Part::ErrorBars {
            series: index,
            along_x: bars.along_x,
        };
        look.parts.extend(line(node).map(|body| PartLook {
            body: Some(body),
            spec: (bars.color, bars.width),
            ..PartLook::new(part)
        }));
    }
}

/// The look of `chart`, read from `space`, its part; `axes` are the nodes
/// of its axes, in the order of [`Chart::axes`].
pub(crate) fn read(space: &Node, chart: &Chart, axes: [Option<&Node>; 4]) -> Look {
    let accents = &chart.accents;
    let mut default = Look::default();
    let part = space.child("chart");
    let ground = surface(space, accents, &default.area);
    // On a dark chart what the file says nothing of is light, as Excel
    // makes it when it is shown.
    if ground.fill.color(0xFFFFFF).is_some_and(dark) {
        default.title.color = 0xF2F2F2;
        default.legend.color = LIGHT;
        default.label.color = LIGHT;
        default.table.0.color = LIGHT;
        for axis in &mut default.axes {
            axis.text.color = LIGHT;
            axis.title.color = LIGHT;
            axis.gridlines.shade.rgb = 0x595959;
            axis.minor_gridlines.shade.rgb = 0x4D4D4D;
        }
    }
    // Text the whole chart is set in.
    let base = lettering(space, accents, default.legend);
    default.legend = base;
    default.title.color = lettering(space, accents, default.title).color;
    let area = part.and_then(|c| c.child("plotArea"));
    let legend = part.and_then(|c| c.child("legend"));
    let table = area.and_then(|a| a.child("dTable"));
    // The lines and bars between series are one plot's.
    let between = |path: &[&str]| -> Option<&Node> {
        area?
            .children
            .iter()
            .filter(|n| n.name.ends_with("Chart"))
            .find_map(|n| n.at(path))
    };
    let line = |node: Option<&Node>, default: Stroke| rule(node, accents, default);
    let bars = |name: &str, default: &Surface| {
        between(&["upDownBars", name])
            .map_or_else(|| default.clone(), |n| surface(n, accents, default))
    };
    let mut look = Look {
        area: ground,
        plot: area.map_or(Surface::NONE, |a| surface(a, accents, &default.plot)),
        title: part
            .and_then(|c| c.child("title"))
            .map_or(default.title, |t| lettering(t, accents, default.title)),
        legend: legend.map_or(default.legend, |l| lettering(l, accents, default.legend)),
        legend_box: legend.map_or(Surface::NONE, |l| surface(l, accents, &Surface::NONE)),
        axes: default.axes,
        label: default.label,
        table: (
            table.map_or(default.table.0, |t| lettering(t, accents, default.table.0)),
            line(table, default.table.1),
        ),
        drop: line(
            between(&["dropLines"]).or_else(|| between(&["serLines"])),
            default.drop,
        ),
        high_low: line(between(&["hiLowLines"]), default.high_low),
        up: bars("upBars", &default.up),
        down: bars("downBars", &default.down),
        leader: default.leader,
        walls: ["floor", "sideWall", "backWall"].map(|name| {
            part.and_then(|c| c.child(name))
                .map_or(Surface::NONE, |w| surface(w, accents, &Surface::NONE))
        }),
        series: Vec::new(),
        parts: Vec::new(),
    };
    for (look, node) in look.axes.iter_mut().zip(axes) {
        if let Some(node) = node {
            *look = axis(node, accents, *look);
        }
    }
    let own = |part: Part, node: &Node| PartLook {
        body: Some(surface(node, accents, &Surface::NONE)),
        ..PartLook::new(part)
    };
    let title = part.and_then(|c| c.child("title"));
    look.parts.extend(title.map(|t| own(Part::Title, t)));
    for (n, node) in axes.iter().enumerate() {
        let title = node.and_then(|n| n.child("title"));
        look.parts.extend(title.map(|t| own(Part::AxisTitle(n), t)));
    }
    look.parts.extend(table.map(|t| own(Part::DataTable, t)));
    for entry in legend.into_iter().flat_map(|l| l.all("legendEntry")) {
        let Some(n) = entry.val("idx").and_then(|i| i.parse().ok()) else {
            continue;
        };
        if entry.child("txPr").is_some() {
            look.parts.push(PartLook {
                text: Some(lettering(entry, accents, look.legend)),
                ..PartLook::new(Part::LegendEntry(n))
            });
        }
    }
    let plots = area.into_iter().flat_map(|a| &a.children);
    let plots = plots.filter(|n| n.name.ends_with("Chart"));
    for (node, plot) in plots.zip(&chart.plots) {
        for (ser, series) in node.all("ser").zip(&plot.series) {
            details(&mut look, ser, series, accents);
            let color = chart.drawn_color(plot, series);
            let lined = chart.is_lined(plot);
            let plain = Surface {
                line: lined.then(|| Stroke::new(color, 1.)),
                ..Surface::solid(color)
            };
            let marker = ser.child("marker").and_then(|m| {
                let symbol = match m.val("symbol")? {
                    "none" => return None,
                    name => Symbol::named(name).unwrap_or(Symbol::Circle),
                };
                // From 2 to 72, as Excel takes them.
                let size = m.child("size").and_then(|s| number(s, "val"));
                let size = size.map(|s| s.clamp(2., 72.));
                Some((
                    symbol,
                    size.unwrap_or(5.) * 96. / 72.,
                    surface(m, accents, &Surface::solid(color)),
                ))
            });
            let labels = ser.child("dLbls").map(|l| {
                (
                    lettering(l, accents, default.label),
                    surface(l, accents, &Surface::NONE),
                )
            });
            look.leader = line(
                ser.at(&["dLbls", "leaderLines"])
                    .or_else(|| ser.at(&["dLbls", "extLst", "ext", "leaderLines"])),
                look.leader,
            );
            look.series.push(SeriesLook {
                index: series.index,
                point: None,
                color: Some(color),
                body: surface(ser, accents, &plain),
                marker: marker.clone(),
                labels: labels.clone(),
            });
            // A point's label can have a look of its own.
            let mut own: BTreeMap<u32, &Node> = BTreeMap::new();
            for label in ser.child("dLbls").into_iter().flat_map(|l| l.all("dLbl")) {
                if let Some(point) = label.val("idx").and_then(|i| i.parse().ok())
                    && (label.child("txPr").is_some() || label.child("spPr").is_some())
                {
                    own.entry(point).or_insert(label);
                }
            }
            let labelled = |point: u32| {
                let label = own.get(&point)?;
                let (text, frame) = labels.clone()?;
                Some((
                    lettering(label, accents, text),
                    surface(label, accents, &frame),
                ))
            };
            let varies = matches!(plot.kind, PlotKind::Pie { .. })
                || (plot.vary_colors && plot.series.len() == 1);
            let count = series.values.as_ref().map_or(0, |v| v.cached.len());
            let from = look.series.len();
            for point in ser.all("dPt").filter(|p| p.child("spPr").is_some()) {
                let Some(index) = point.val("idx").and_then(|i| i.parse().ok()) else {
                    continue;
                };
                let color = chart.drawn_point_color(series, index, count, varies);
                look.series.push(SeriesLook {
                    index: series.index,
                    point: Some(index),
                    color: Some(color),
                    body: surface(point, accents, &Surface::solid(color)),
                    marker: marker.clone(),
                    labels: labelled(index),
                });
            }
            let known: HashSet<u32> = look.series[from..].iter().filter_map(|l| l.point).collect();
            for &index in own.keys() {
                if let (Some(labels), false) = (labelled(index), known.contains(&index)) {
                    look.series.push(SeriesLook {
                        index: series.index,
                        point: Some(index),
                        color: None,
                        body: Surface::NONE,
                        marker: None,
                        labels: Some(labels),
                    });
                }
            }
        }
    }
    look
}
