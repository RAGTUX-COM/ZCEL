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
//! each, from charts Excel made in each. Stacked columns and bars,
//! doughnuts and combinations have galleries of their own, stacked lines
//! and areas those of their kind; scatter charts with lines share the
//! scatter gallery, drawn with their lines. Picked from the gallery, a style
//! clears colours set by hand (COM's `ChartStyle` keeps them) and keeps
//! the palette; a change of kind keeps the style. Excel reads a chart's
//! style only when its formatting is the style's: a chart without it, or
//! without the style part, reads as style 2 (as Excel's own scatter chart
//! in style 246 does once saved).

use super::{Chart, ChartForm, ChartType, Grouping, PlotKind};

/// One of Excel's galleries of chart styles, by the charts Excel draws
/// alike in it: two may list the same numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gallery {
    Column,
    Bar,
    Line,
    Pie,
    Scatter,
    Area,
    StackedColumn,
    StackedBar,
    Doughnut,
    /// Scatter charts with lines, without markers and with them.
    ScatterLines,
    ScatterMarkers,
    /// Plots of several kinds.
    Combo,
    Bubble,
    /// Stock charts, without opening prices and with them.
    Stock,
    StockOpen,
    Radar,
    RadarMarkers,
    FilledRadar,
}

impl Gallery {
    pub const ALL: [Self; 18] = [
        Self::Column,
        Self::Bar,
        Self::Line,
        Self::Pie,
        Self::Scatter,
        Self::Area,
        Self::StackedColumn,
        Self::StackedBar,
        Self::Doughnut,
        Self::ScatterLines,
        Self::ScatterMarkers,
        Self::Combo,
        Self::Bubble,
        Self::Stock,
        Self::StockOpen,
        Self::Radar,
        Self::RadarMarkers,
        Self::FilledRadar,
    ];

    /// Its styles, in its order.
    pub const fn styles(self) -> &'static [u32] {
        match self {
            Self::Column => &[
                201, 202, 203, 205, 206, 207, 208, 209, 210, 211, 212, 213, 215, 340,
            ],
            Self::Bar => &[216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 339, 341],
            Self::Line => &[
                227, 228, 230, 231, 232, 233, 234, 235, 236, 237, 239, 332, 342,
            ],
            Self::Pie => &[251, 252, 253, 254, 255, 256, 257, 258, 259, 260, 261, 344],
            Self::Scatter | Self::ScatterLines | Self::ScatterMarkers => {
                &[240, 241, 242, 243, 244, 245, 246, 248, 249, 250, 343]
            }
            Self::Area => &[276, 277, 278, 279, 280, 281, 282, 283, 284, 346],
            Self::StackedColumn | Self::StackedBar => {
                &[297, 298, 299, 300, 301, 302, 303, 304, 305, 306, 348]
            }
            Self::Doughnut => &[251, 252, 253, 254, 255, 256, 257, 258, 261],
            Self::Combo => &[322, 323, 325, 326, 221, 328, 225, 352],
            Self::Bubble => &[269, 270, 271, 272, 246, 242, 273, 248, 274, 275, 343],
            Self::Stock | Self::StockOpen => {
                &[322, 323, 324, 325, 326, 327, 328, 329, 330, 331, 352]
            }
            Self::Radar | Self::RadarMarkers | Self::FilledRadar => {
                &[317, 318, 206, 319, 320, 207, 321, 351]
            }
        }
    }

    /// The gallery for charts of `form`. Excel gives a surface chart no
    /// style part, so it has none.
    pub fn of_form(form: ChartForm) -> Option<Self> {
        Some(match form.chart_type() {
            ChartType::Column if form.grouping() != Grouping::Standard => Self::StackedColumn,
            ChartType::Bar if form.grouping() != Grouping::Standard => Self::StackedBar,
            ChartType::Column => Self::Column,
            ChartType::Bar => Self::Bar,
            ChartType::Line => Self::Line,
            ChartType::Pie if form == ChartForm::Doughnut => Self::Doughnut,
            ChartType::Pie => Self::Pie,
            ChartType::Area => Self::Area,
            ChartType::Scatter => match form {
                ChartForm::Scatter => Self::Scatter,
                ChartForm::ScatterLines | ChartForm::ScatterSmooth => Self::ScatterLines,
                _ => Self::ScatterMarkers,
            },
            ChartType::Bubble => Self::Bubble,
            ChartType::Stock => match form {
                ChartForm::HighLowClose | ChartForm::VolumeHighLowClose => Self::Stock,
                _ => Self::StockOpen,
            },
            ChartType::Radar => match form {
                ChartForm::FilledRadar => Self::FilledRadar,
                ChartForm::RadarMarkers => Self::RadarMarkers,
                _ => Self::Radar,
            },
            // The extended kinds are drawn in the one style Excel makes
            // them in ([`super::Extended::style`]).
            _ => return None,
        })
    }

    /// The gallery for `chart`: its form's, or the combinations'. `None`
    /// for a chart of one form on both pairs of axes, or of a kind zcel
    /// has no styles for.
    pub fn of(chart: &Chart) -> Option<Self> {
        // Those of the kinds with depth are not offered.
        if chart.view.is_some() {
            return None;
        }
        match chart.plots.as_slice() {
            [plot] if !plot.secondary => Self::of_form(ChartForm::of(plot)?),
            [_, _] if chart.chart_type() == Some(ChartType::Stock) => Self::of_form(chart.form()?),
            [_, _, ..] if chart.is_combo() && !chart.series_forms().is_empty() => Some(Self::Combo),
            _ => None,
        }
    }
}

/// The styles of the gallery for charts of `kind`, in its order.
pub const fn gallery(kind: ChartType) -> &'static [u32] {
    match kind {
        ChartType::Column => Gallery::Column,
        ChartType::Bar => Gallery::Bar,
        ChartType::Line => Gallery::Line,
        ChartType::Pie => Gallery::Pie,
        ChartType::Scatter => Gallery::Scatter,
        ChartType::Area => Gallery::Area,
        ChartType::Bubble => Gallery::Bubble,
        ChartType::Stock => Gallery::Stock,
        ChartType::Radar => Gallery::Radar,
        // Excel gives a surface chart no style part.
        _ => return &[],
    }
    .styles()
}

/// The style of the line gallery that Excel makes lines with markers in.
const MARKED_LINES: u32 = 332;

impl Chart {
    /// The style Excel makes a chart of this one's kind in: the first of
    /// its gallery, but for lines with markers. `None` for a chart without
    /// a gallery ([`Gallery::of`]).
    pub fn first_style(&self) -> Option<u32> {
        if let Some(kind) = super::extended::of(self) {
            return Some(kind.style());
        }
        if self.view.is_some() {
            return Some(match self.form()?.chart_type() {
                ChartType::Column | ChartType::Bar => 286,
                ChartType::Area => 276,
                ChartType::Pie => 262,
                _ => 307,
            });
        }
        let gallery = Gallery::of(self)?;
        let marked = gallery == Gallery::Line
            && self
                .form()
                .is_some_and(|f| matches!(f.plot_kind(), PlotKind::Line { markers: true, .. }));
        Some(if marked {
            MARKED_LINES
        } else {
            gallery.styles()[0]
        })
    }

    /// The styles Edit Chart offers the chart: its gallery.
    pub fn styles(&self) -> &'static [u32] {
        Gallery::of(self).map_or(&[], Gallery::styles)
    }

    /// The style the chart is drawn in: its own when its gallery offers
    /// it, else the one Excel makes such a chart in (a chart of a new kind
    /// takes it).
    pub fn gallery_style(&self) -> Option<u32> {
        self.style
            .filter(|s| self.styles().contains(s))
            .or_else(|| self.first_style())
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
                lines: Default::default(),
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
        // Column, bar, line, pie, scatter, area, bubble, stock, surface
        // (which Excel gives no style part), radar, treemap, sunburst,
        // histogram, box and whisker, waterfall, funnel.
        assert_eq!(
            firsts,
            [
                Some(201),
                Some(216),
                Some(227),
                Some(251),
                Some(240),
                Some(276),
                Some(269),
                Some(322),
                None,
                Some(317),
                Some(410),
                Some(381),
                Some(366),
                Some(406),
                Some(395),
                Some(419)
            ]
        );
        // Excel's gallery, which skips 204.
        let columns = of(ChartType::Column.plot_kind());
        assert_eq!(columns.styles().len(), 14);
        assert_eq!(columns.styles()[..5], [201, 202, 203, 205, 206]);
    }

    #[test]
    fn stacked_plots_doughnuts_and_combinations_have_galleries_of_their_own() {
        let first = |form: ChartForm| {
            let mut chart = of(form.plot_kind());
            let mut series = crate::chart::Series::default();
            form.dress(&mut series);
            chart.plots[0].series.push(series);
            assert_eq!(chart.form(), Some(form));
            (chart.first_style(), chart.styles().len())
        };
        // As AddChart2 makes each.
        assert_eq!(first(ChartForm::StackedColumn), (Some(297), 11));
        assert_eq!(first(ChartForm::PercentBar), (Some(297), 11));
        assert_eq!(first(ChartForm::PercentLine), (Some(227), 13));
        assert_eq!(first(ChartForm::StackedLineMarkers), (Some(332), 13));
        assert_eq!(first(ChartForm::StackedArea), (Some(276), 10));
        assert_eq!(first(ChartForm::Doughnut), (Some(251), 9));
        assert_eq!(first(ChartForm::ScatterSmooth), (Some(240), 11));
        // Columns on both axes have none, columns and lines Excel's
        // combinations'.
        let mut combo = of(ChartType::Column.plot_kind());
        combo.plots[0].series.push(crate::chart::Series::default());
        combo.plots.push(combo.plots[0].clone());
        combo.plots[1].secondary = true;
        assert!(combo.styles().is_empty());
        assert_eq!(combo.gallery_style(), None);
        combo.plots[1].kind = ChartType::Line.plot_kind();
        assert_eq!(combo.first_style(), Some(322));
        assert_eq!(combo.styles().len(), 8);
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
