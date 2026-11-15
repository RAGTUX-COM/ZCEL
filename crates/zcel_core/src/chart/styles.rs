//! Excel's numbered chart styles (`Chart.ChartStyle`, the `cs:chartStyle`
//! part beside a chart): the gallery of Chart Design > Chart Styles.
//!
//! Asked of Excel 365 for Windows: each kind's gallery, its items picked
//! through UI Automation and `ChartStyle` read after each, is the list
//! below; a new chart (`AddChart2`) takes the first (stacked columns and
//! bars take 297, lines with markers 332). The numbers do not run on: the
//! columns' Style 4 is 205, and a gallery ends with a style of the 330s
//! or 340s. Style numbers are Excel's across kinds: style 228 written by
//! a bar chart and a line chart is the same part. A style formats the
//! whole chart (fills, lines, effects, text, gridlines, labels, the
//! legend and which axes show), so zcel writes what Excel writes for
//! each, from charts Excel made in each. Picked from the gallery, a style
//! clears colours set by hand (COM's `ChartStyle` keeps them) and keeps
//! the palette; a change of kind keeps the style. Excel reads a chart's
//! style only when its formatting is the style's: a chart without it, or
//! without the style part, reads as style 2 (as Excel's own scatter chart
//! in style 246 does once saved).

use super::{Chart, ChartType, Grouping, PlotKind};

/// The styles of the gallery for charts of `kind`, in its order.
pub const fn gallery(kind: ChartType) -> &'static [u32] {
    match kind {
        ChartType::Column => &[
            201, 202, 203, 205, 206, 207, 208, 209, 210, 211, 212, 213, 215, 340,
        ],
        ChartType::Bar => &[216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 339, 341],
        ChartType::Line => &[
            227, 228, 230, 231, 232, 233, 234, 235, 236, 237, 239, 332, 342,
        ],
        ChartType::Pie => &[251, 252, 253, 254, 255, 256, 257, 258, 259, 260, 261, 344],
        ChartType::Scatter => &[240, 241, 242, 243, 244, 245, 246, 248, 249, 250, 343],
        ChartType::Area => &[276, 277, 278, 279, 280, 281, 282, 283, 284, 346],
    }
}

/// The first style of the gallery for charts of `kind`.
pub const fn gallery_start(kind: ChartType) -> u32 {
    gallery(kind)[0]
}

/// The first style of the gallery for a plot of `kind`, which a new chart
/// of it takes; `None` for a kind zcel has no styles for (stacked plots,
/// doughnuts and the rest). Lines with markers or without share the
/// gallery, as some of its styles mark the points.
pub fn first_style(kind: &PlotKind) -> Option<u32> {
    let styled = match *kind {
        PlotKind::Bar { grouping, .. }
        | PlotKind::Line { grouping, .. }
        | PlotKind::Area { grouping } => grouping == Grouping::Standard,
        PlotKind::Pie { hole, .. } => hole == 0.,
        PlotKind::Scatter { markers, .. } => markers,
        PlotKind::Other(_) => false,
    };
    styled
        .then(|| ChartType::of(kind).map(gallery_start))
        .flatten()
}

impl Chart {
    /// The first style of the chart's gallery: of its one plot's kind, or
    /// `None` for a chart of several plots (or one on the secondary axes)
    /// or of a kind zcel has no styles for.
    pub fn first_style(&self) -> Option<u32> {
        match self.plots.as_slice() {
            // A scatter chart's styles mark points without lines.
            [plot]
                if !plot.secondary
                    && (!matches!(plot.kind, PlotKind::Scatter { .. })
                        || plot.series.iter().all(|s| s.no_line)) =>
            {
                first_style(&plot.kind)
            }
            _ => None,
        }
    }

    /// The styles Edit Chart offers the chart: its kind's gallery.
    pub fn styles(&self) -> &'static [u32] {
        match self.first_style() {
            Some(_) => self
                .plots
                .first()
                .and_then(|p| ChartType::of(&p.kind))
                .map_or(&[], gallery),
            None => &[],
        }
    }

    /// The style the chart is drawn in: its own when its gallery offers
    /// it, else the gallery's first (a chart of a new kind takes it).
    pub fn gallery_style(&self) -> Option<u32> {
        let styles = self.styles();
        self.style
            .filter(|s| styles.contains(s))
            .or_else(|| styles.first().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Plot;

    fn of(kind: PlotKind) -> Chart {
        Chart {
            plots: vec![Plot {
                kind,
                series: Vec::new(),
                vary_colors: false,
                secondary: false,
            }],
            ..Chart::default()
        }
    }

    #[test]
    fn each_kind_zcel_makes_starts_from_the_style_excel_gives_it() {
        let firsts: Vec<Option<u32>> = ChartType::ALL
            .iter()
            .map(|k| of(k.plot_kind()).first_style())
            .collect();
        // Column, bar, line, pie, scatter, area.
        assert_eq!(
            firsts,
            [
                Some(201),
                Some(216),
                Some(227),
                Some(251),
                Some(240),
                Some(276)
            ]
        );
        // Excel's gallery, which skips 204.
        let columns = of(ChartType::Column.plot_kind());
        assert_eq!(columns.styles().len(), 14);
        assert_eq!(columns.styles()[..5], [201, 202, 203, 205, 206]);
    }

    #[test]
    fn kinds_without_a_gallery_and_combinations_have_no_styles() {
        let stacked = of(PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Stacked,
            gap: 1.5,
        });
        assert!(stacked.styles().is_empty());
        let doughnut = of(PlotKind::Pie {
            hole: 0.5,
            first_angle: 0.,
        });
        assert_eq!(doughnut.first_style(), None);
        let mut combo = of(ChartType::Column.plot_kind());
        combo.plots.push(combo.plots[0].clone());
        combo.plots[1].secondary = true;
        assert!(combo.styles().is_empty());
        assert_eq!(combo.gallery_style(), None);
    }

    #[test]
    fn a_style_outside_the_gallery_gives_way_to_its_first() {
        let mut chart = of(ChartType::Line.plot_kind());
        chart.style = Some(203);
        assert_eq!(chart.gallery_style(), Some(227));
        chart.style = Some(229);
        assert_eq!(chart.gallery_style(), Some(227), "not in the gallery");
        chart.style = Some(332);
        assert_eq!(chart.gallery_style(), Some(332));
        chart.style = None;
        assert_eq!(chart.gallery_style(), Some(227));
    }
}
