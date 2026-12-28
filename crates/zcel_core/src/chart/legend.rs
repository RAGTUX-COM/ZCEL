//! A chart's legend: a key and a name for each series (or slice, or band
//! of a surface) and each trendline, placed as Excel 365 places them.

use super::Face;
use super::look::{self, Lettering, Marker, Stroke, Surface};
use super::parts::{self, Part};
use super::{
    Align, Chart, ChartData, FieldButton, Grouping, LABEL_SIZE, LINE, LegendPos, MARGIN, Mark,
    Plot, PlotKind, decor, pivot, surface,
};

/// What stands before a name.
enum Key {
    /// Nothing, for a series that draws nothing of its own.
    None,
    Box(Surface),
    Line(Surface, Option<Marker>),
}

impl Key {
    /// How wide it is, with the gap to the name.
    fn width(&self) -> f32 {
        match self {
            Self::Line(Surface { line: Some(_), .. }, _) => LINE_KEY + 1.7,
            _ => KEY + 3.4,
        }
    }
}

struct Entry {
    /// Its place among all there are, those deleted too.
    n: u32,
    name: String,
    text: Lettering,
    key: Key,
}

/// The side of a square key.
pub(super) const KEY: f32 = 6.4;
/// How much a line of buttons over a legend below or above takes.
const UNDER: f32 = 22.8;
/// How long one that is a line is.
const LINE_KEY: f32 = 28.6;

fn entries(chart: &Chart, data: &ChartData) -> Vec<Entry> {
    let first = &chart.plots[0];
    let is_pie = matches!(first.kind, PlotKind::Pie { .. });
    if matches!(first.kind, PlotKind::Surface { .. }) {
        return surface::bands(chart, data)
            .into_iter()
            .map(|(name, color)| Entry {
                n: 0,
                name,
                text: chart.look().legend,
                // The wires of a sheet in depth have keys that are lines
                // round nothing.
                key: Key::Box(match first.kind {
                    PlotKind::Surface { wireframe: true } if chart.view.is_some() => Surface {
                        line: Some(Stroke::new(color, 1.)),
                        ..Surface::NONE
                    },
                    _ => Surface::solid(color),
                }),
            })
            .collect();
    }
    let count: usize = data.plots.iter().map(Vec::len).sum();
    let mut out: Vec<Entry> = if is_pie || (first.vary_colors && count == 1) {
        // A key for each point.
        let (Some(spec), Some(series)) = (first.series.first(), data.plots[0].first()) else {
            return Vec::new();
        };
        (0..series.values.len())
            .map(|i| Entry {
                n: 0,
                text: chart.look().legend,
                name: series
                    .categories
                    .get(i)
                    .filter(|c| !c.is_empty())
                    .cloned()
                    .unwrap_or_else(|| (i + 1).to_string()),
                key: Key::Box(chart.point_body(first, spec, i, series.values.len(), true)),
            })
            .collect()
    } else {
        let plots = chart.plots.iter().zip(&data.plots);
        plots
            .flat_map(|(plot, series)| {
                plot.series.iter().zip(series).map(|(s, d)| Entry {
                    n: 0,
                    text: chart.look().legend,
                    name: d.name.clone(),
                    key: key(chart, plot, s),
                })
            })
            .collect()
    };
    // Trendlines follow, as Excel lists them.
    if !is_pie && !matches!(first.kind, PlotKind::Radar { .. }) {
        for (p, (plot, series)) in chart.plots.iter().zip(&data.plots).enumerate() {
            for (n, (s, d)) in plot.series.iter().zip(series).enumerate() {
                let shown = s.extras.trendlines as usize;
                for (at, trend) in s.detail.trendlines.iter().take(shown).enumerate() {
                    let part = Part::Trendline {
                        series: s.index,
                        n: at as u32,
                    };
                    // None for one that is not seen.
                    let line = match chart.detail_line(part) {
                        Some(line) => line.map(|l| Stroke::new(l.shade.over(0xFFFFFF), 2.)),
                        None => Some(Stroke::new(decor::trend_color(chart, p, n, trend), 2.)),
                    };
                    out.push(Entry {
                        n: 0,
                        text: chart.look().legend,
                        name: decor::trend_name(trend, &d.name),
                        key: Key::Line(
                            Surface {
                                line,
                                ..Surface::NONE
                            },
                            None,
                        ),
                    });
                }
            }
        }
    }
    out
}

/// What an entry of the legend is the key of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    /// A series, by its index in the file.
    Series(u32),
    /// A point of the only series drawn, each with a colour of its own.
    Point,
    /// A series' trendline, counted from 0.
    Trendline(u32, u32),
}

/// What entry `n` of the legend is the key of, in the order [`entries`]
/// lists them; `None` for a band of a surface, or past the last.
pub(super) fn owner(chart: &Chart, n: usize) -> Option<Owner> {
    let first = chart.plots.first()?;
    if matches!(first.kind, PlotKind::Surface { .. }) {
        return None;
    }
    let is_pie = matches!(first.kind, PlotKind::Pie { .. });
    let count = chart.all_series().count();
    if is_pie || (first.vary_colors && count == 1) {
        return Some(Owner::Point);
    }
    if let Some(series) = chart.all_series().nth(n) {
        return Some(Owner::Series(series.index));
    }
    if matches!(first.kind, PlotKind::Radar { .. }) {
        return None;
    }
    let trends = chart.all_series().flat_map(|s| {
        let shown = (s.extras.trendlines as usize).min(s.detail.trendlines.len());
        (0..shown as u32).map(|k| Owner::Trendline(s.index, k))
    });
    trends.into_iter().nth(n - count)
}

impl Chart {
    /// Does `change`, after which the entries deleted from the legend are
    /// still those of the same series and trendlines, wherever they are now.
    pub(super) fn keeping_entries<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        if self.legend_hidden.is_empty() {
            return change(self);
        }
        let is_of = |o: &Option<Owner>| matches!(o, Some(Owner::Series(_) | Owner::Trendline(..)));
        let gone: Vec<Option<Owner>> = self
            .legend_hidden
            .iter()
            .map(|n| owner(self, *n as usize))
            .collect();
        let done = change(self);
        if !gone.iter().all(is_of) {
            return done;
        }
        let count = self.all_series().count();
        let trends: usize = self.all_series().map(|s| s.detail.trendlines.len()).sum();
        let hidden = (0..count + trends).filter(|n| {
            let now = owner(self, *n);
            is_of(&now) && gone.contains(&now)
        });
        self.legend_hidden = hidden.map(|n| n as u32).collect();
        done
    }
}

fn key(chart: &Chart, plot: &Plot, series: &super::Series) -> Key {
    let mut body = chart.body(plot, series);
    if matches!(plot.kind, PlotKind::Scatter { lines: false, .. }) {
        body.line = None;
    }
    if chart.view.is_some() && plot.kind.is_lined() {
        // A ribbon.
        return Key::Box(Surface::solid(chart.drawn_color(plot, series)));
    }
    if !plot.kind.is_lined() {
        return Key::Box(body);
    }
    let marker = chart.marker(plot, series, plot.kind.marked());
    if body.line.is_none() && marker.is_none() {
        return Key::None;
    }
    Key::Line(body, marker)
}

/// Where the entries of a legend `widths` wide start, and the middles of
/// their lines, in a box it was given: in one row, the room left over
/// shared between them, when they fit in one, and else in as many columns
/// alike as fit, the rows as far apart as the height allows.
fn spread(widths: &[f32], (x, y, w, h): (f32, f32, f32, f32), line: f32) -> Vec<(f32, f32)> {
    let total: f32 = widths.iter().sum();
    let widest = widths.iter().copied().fold(0., f32::max);
    let count = widths.len();
    if count > 1 && total + 10.3 * (count - 1) as f32 <= w {
        let gap = (w - total) / (count + 1) as f32;
        let mut at = x + gap;
        return widths
            .iter()
            .map(|wide| {
                let start = at;
                at += wide + gap;
                (start, y + h / 2.)
            })
            .collect();
    }
    let columns = ((w / (widest + 6.)) as usize).clamp(1, count.max(1));
    // What does not fit is not shown.
    let most = ((h / line) as usize).max(1);
    let lines = count.div_ceil(columns).min(most);
    let (cell, pitch) = (w / columns as f32, h / lines as f32);
    (0..count.min(columns * lines))
        .map(|i| {
            (
                x + cell * (i % columns) as f32 + (cell - widest).max(0.) / 2.,
                y + pitch * ((i / columns) as f32 + 0.5),
            )
        })
        .collect()
}

/// Draws the legend in a chart `w` by `h` and takes its room from the
/// plot's `area` (left, top, right, bottom). Gives back where the buttons
/// over it go.
pub(super) fn draw(
    chart: &Chart,
    data: &ChartData,
    (w, h): (f32, f32),
    area: &mut (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) -> Vec<FieldButton> {
    let mut placed = Vec::new();
    let Some(pos) = chart.legend else {
        return placed;
    };
    let mut entries = entries(chart, data);
    let all = entries.len();
    for (n, entry) in entries.iter_mut().enumerate() {
        entry.n = n as u32;
        entry.text = chart.entry_text(entry.n);
    }
    entries.retain(|e| chart.legend_hidden.binary_search(&e.n).is_err());
    if entries.is_empty() {
        return placed;
    }
    // The buttons of a PivotChart's fields stand over the entries.
    let buttons = data.buttons.as_ref().filter(|b| !b.legend.is_empty());
    let (wide, high) = buttons.map_or((0., 0.), |b| pivot::legend_room(b, measure));
    let look = chart.look();
    let ground = look.area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
    let under = look.legend_box.fill.color(ground).unwrap_or(ground);
    // As high as the largest text of its entries.
    let largest = entries.iter().map(|e| e.text.size).fold(0., f32::max);
    let scale = largest / LABEL_SIZE;
    let pitch = 22.4 * scale;
    // Beside keys that are lines the others are as long.
    let long = entries
        .iter()
        .any(|e| matches!(e.key, Key::Line(Surface { line: Some(_), .. }, _)))
        && entries.iter().any(|e| matches!(e.key, Key::Box(_)));
    let key_width = |key: &Key| match key {
        Key::Box(_) if long => LINE_KEY + 3.4,
        key => key.width(),
    };
    let widths: Vec<f32> = entries
        .iter()
        .map(|e| key_width(&e.key) + e.text.width(&e.name, measure))
        .collect();
    let widest = widths.iter().copied().fold(0., f32::max);
    let side = matches!(pos, LegendPos::Left | LegendPos::Right);
    // In the order the series lie: from the top of a pile beside it, and
    // the last of bars side by side first.
    if let [
        Plot {
            kind:
                PlotKind::Bar {
                    horizontal,
                    grouping,
                    ..
                },
            series,
            ..
        },
    ] = chart.plots.as_slice()
        && series.len() == all
        && series.len() > 1
        && match grouping {
            Grouping::Standard => *horizontal,
            _ => side && !horizontal,
        }
    {
        entries.reverse();
    }
    // Where each entry starts and the middle of its line.
    let mut places: Vec<(f32, f32)> = Vec::new();
    let mut frame;
    if side {
        let widest = widest.max(wide).min(w * 0.4);
        let shown = (((area.3 - area.1 - high) / pitch) as usize).clamp(1, entries.len());
        let block = shown as f32 * pitch;
        // In the middle of what the buttons at the edges leave.
        let foot = if data.buttons.is_some() {
            area.3 + MARGIN
        } else {
            h
        };
        let middle = (area.1 - MARGIN + foot + high) / 2.;
        let x = if pos == LegendPos::Right {
            area.2 -= widest + 21.;
            area.2 + 21.
        } else {
            area.0 += widest + 21.;
            MARGIN
        };
        let top = middle - block / 2.;
        places.extend((0..shown).map(|i| (x, top + pitch * (i as f32 + 0.5))));
        frame = (x - 7., top, widest + 14., block);
        if let Some(buttons) = buttons {
            pivot::over_legend(buttons, (x, top - high), widest, measure, &mut placed);
        }
    } else {
        let gap = 10.3;
        let room = w - MARGIN * 2.;
        let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
        let columns = if total <= room {
            entries.len()
        } else {
            // In columns alike, on as many lines as it takes.
            (((room + gap) / (widest + gap)) as usize).clamp(1, entries.len())
        };
        let most = ((h * 0.4 / pitch) as usize).max(1);
        let lines = entries.len().div_ceil(columns).min(most);
        let block = (lines - 1) as f32 * pitch;
        let reserved = MARGIN + 15.4 * scale + block + buttons.map_or(0., |_| UNDER);
        let first = if pos == LegendPos::Top {
            area.1 += reserved;
            area.1 - reserved + 7.5 * scale + buttons.map_or(0., |_| UNDER)
        } else {
            let foot = if data.buttons.is_some() {
                area.3 + MARGIN
            } else {
                h
            };
            area.3 -= reserved;
            foot - 20. * scale - block
        };
        if let Some(buttons) = buttons {
            let top = first - pitch / 2. - UNDER + 2.;
            pivot::abreast_legend(buttons, (w / 2., top), measure, &mut placed);
        }
        if lines == 1 {
            let widths = &widths[..entries.len().min(columns)];
            let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
            let start = (w - total) / 2.;
            let mut x = start;
            // The widths as the entries were before any was turned round.
            for entry in entries.iter().take(columns) {
                places.push((x, first));
                x += key_width(&entry.key) + entry.text.width(&entry.name, measure) + gap;
            }
            frame = (start - 7., first - pitch / 2., total + 14., pitch);
        } else {
            let total = columns as f32 * (widest + gap) - gap;
            let start = (w - total) / 2.;
            places.extend((0..entries.len().min(columns * lines)).map(|i| {
                (
                    start + (i % columns) as f32 * (widest + gap),
                    first + (i / columns) as f32 * pitch,
                )
            }));
            frame = (start - 7., first - pitch / 2., total + 14., block + pitch);
        }
    }
    if let Some(own) = chart.place(Part::Legend) {
        let (x, y) = own.from((frame.0, frame.1));
        let (w, h) = own
            .size
            .map_or((frame.2, frame.3), |(w, h)| (w as f32, h as f32));
        let widths: Vec<f32> = entries
            .iter()
            .map(|e| key_width(&e.key) + e.text.width(&e.name, measure))
            .collect();
        frame = (x, y, w, h);
        places = spread(&widths, frame, largest * LINE);
    }
    look::paint_rect(frame, &look.legend_box, ground, marks);
    parts::note_box(Part::Legend, frame);
    for (entry, (x, middle)) in entries.iter().zip(places) {
        let wide = key_width(&entry.key) + entry.text.width(&entry.name, measure);
        let place = (x - 2., middle - pitch / 2. + 1., wide + 4., pitch - 2.);
        // As the legend lists them, whichever way they are drawn.
        parts::note_box(Part::LegendEntry(entry.n), place);
        match &entry.key {
            Key::None => {}
            Key::Box(surface) => {
                let surface = Surface {
                    shadow: None,
                    glow: None,
                    // A line that only parts slices is not seen.
                    line: surface
                        .line
                        .filter(|l| l.shade.over(under) != under)
                        .map(|l| Stroke {
                            width: l.width.min(1.),
                            ..l
                        }),
                    ..surface.clone()
                };
                let wide = key_width(&entry.key) - 3.4;
                let place = (x, middle - KEY / 2., wide, KEY);
                look::paint_rect(place, &surface, under, marks);
            }
            Key::Line(body, marker) => {
                let end = x + entry.key.width() - 1.7;
                look::paint_line(&[(x, middle), (end, middle)], body, under, marks);
                if let Some((symbol, size, surface)) = marker {
                    // No larger than its line of text.
                    let marker = &(*symbol, size.min(KEY * 1.2), surface.clone());
                    let at = match body.line {
                        Some(_) => (x + end) / 2.,
                        None => x + KEY / 2.,
                    };
                    look::paint_marker((at, middle), marker, under, marks);
                }
            }
        }
        marks.push(entry.text.mark(
            x + key_width(&entry.key),
            middle - entry.text.line() / 2.,
            &entry.name,
            Align::Start,
        ));
    }
    placed
}
