//! The settings of Excel's 3-D Rotation, and of the depth of its Format
//! Data Series, as they are typed and shown.

use super::solid::{BarShape, View3d};
use super::{Chart, ChartInputError, PlotKind};

/// A number a chart in three dimensions is turned or shaped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewField {
    /// About the upright axis, in degrees.
    X,
    /// Towards the viewer, in degrees.
    Y,
    /// How wide the view is, in degrees, as Excel's dialog has it: half
    /// of what the file says.
    Perspective,
    Depth,
    Height,
    GapDepth,
}

impl ViewField {
    pub const ALL: [Self; 6] = [
        Self::X,
        Self::Y,
        Self::Perspective,
        Self::Depth,
        Self::Height,
        Self::GapDepth,
    ];

    /// What Excel calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::X => "X Rotation",
            Self::Y => "Y Rotation",
            Self::Perspective => "Perspective",
            Self::Depth => "Depth (% of base)",
            Self::Height => "Height (% of base)",
            Self::GapDepth => "Gap Depth",
        }
    }
}

impl BarShape {
    /// In the order Excel's Format Data Series has them.
    pub const ALL: [Self; 6] = [
        Self::Box,
        Self::Pyramid,
        Self::PyramidToMax,
        Self::Cylinder,
        Self::Cone,
        Self::ConeToMax,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Pyramid => "Full Pyramid",
            Self::PyramidToMax => "Partial Pyramid",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Full Cone",
            Self::ConeToMax => "Partial Cone",
        }
    }
}

impl Chart {
    fn draws_pie(&self) -> bool {
        self.plots
            .iter()
            .any(|p| matches!(p.kind, PlotKind::Pie { .. }))
    }

    /// Whether the chart has columns or bars in three dimensions, which
    /// have a shape.
    pub fn has_bar_shape(&self) -> bool {
        let bars = |p: &super::Plot| matches!(p.kind, PlotKind::Bar { .. });
        self.view.is_some() && self.plots.iter().any(bars)
    }

    /// Whether `field` means something for the chart as it is: right angle
    /// axes have no perspective, Autoscale sets the height, a pie has no
    /// depth, and neither it nor a surface a gap in depth.
    pub fn takes_view_field(&self, field: ViewField) -> bool {
        let Some(view) = &self.view else {
            return false;
        };
        let surface = |p: &super::Plot| matches!(p.kind, PlotKind::Surface { .. });
        match field {
            ViewField::X | ViewField::Y => true,
            ViewField::Perspective => !view.right_angle,
            ViewField::Height => view.height.is_some(),
            ViewField::Depth => !self.draws_pie(),
            ViewField::GapDepth => !self.draws_pie() && !self.plots.iter().any(surface),
        }
    }

    /// A setting as text; empty for a flat chart.
    pub fn view_input(&self, field: ViewField) -> String {
        let Some(view) = &self.view else {
            return String::new();
        };
        let value = match field {
            ViewField::X => view.turn,
            ViewField::Y => view.tip,
            ViewField::Perspective => view.perspective / 2.,
            ViewField::Depth => view.depth,
            ViewField::Height => view.height.unwrap_or(100.),
            ViewField::GapDepth => view.gap_depth,
        };
        crate::format_general(f64::from(value))
    }

    /// Sets a setting from what was typed: a number between the bounds
    /// Excel holds it to, whole as the file has it (a perspective to half
    /// a degree).
    pub fn set_view_input(&mut self, field: ViewField, input: &str) -> Result<(), ChartInputError> {
        let (from, to) = match field {
            ViewField::X => (0, 360),
            // Excel tips a pie only towards the viewer.
            ViewField::Y if self.draws_pie() => (0, 90),
            ViewField::Y => (-90, 90),
            ViewField::Perspective => (0, 120),
            ViewField::Depth => (20, 2000),
            ViewField::Height => (5, 500),
            ViewField::GapDepth => (0, 500),
        };
        let value: f32 = input
            .trim()
            .trim_end_matches(['%', '°'])
            .trim_end()
            .parse()
            .ok()
            .filter(|v| (from as f32..=to as f32).contains(v))
            .ok_or(ChartInputError::NotWithin(from, to))?;
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        match field {
            ViewField::X => view.turn = value.round(),
            ViewField::Y => view.tip = value.round(),
            ViewField::Perspective => view.perspective = (value * 2.).round(),
            ViewField::Depth => view.depth = value.round(),
            ViewField::Height => view.height = Some(value.round()),
            ViewField::GapDepth => view.gap_depth = value.round(),
        }
        *view = view.held();
        Ok(())
    }

    /// Autoscale: the plot's shape sets the height, or it is as high as
    /// its base, until told otherwise, as Excel leaves it.
    pub fn set_autoscale(&mut self, on: bool) {
        if let Some(view) = &mut self.view {
            view.height = match on {
                true => None,
                false => view.height.or(Some(100.)),
            };
        }
    }

    pub fn set_right_angle_axes(&mut self, on: bool) {
        if let Some(view) = &mut self.view {
            view.right_angle = on;
        }
    }

    pub fn set_bar_shape(&mut self, shape: BarShape) {
        if self.has_bar_shape()
            && let Some(view) = &mut self.view
        {
            view.shape = shape;
        }
    }

    /// Default Rotation: turned as Excel turns a new chart of its kind,
    /// the rest as it is.
    pub fn reset_rotation(&mut self) {
        let Some(first) = self.plots.first().map(|p| View3d::of(&p.kind)) else {
            return;
        };
        if let Some(view) = &mut self.view {
            (view.turn, view.tip) = (first.turn, first.tip);
            (view.right_angle, view.perspective) = (first.right_angle, first.perspective);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, Plot};

    fn chart(form: ChartForm) -> Chart {
        Chart {
            plots: vec![Plot::new(form.plot_kind(), Vec::new())],
            view: form.view(),
            ..Chart::default()
        }
    }

    #[test]
    fn settings_are_typed_and_shown_as_excels_dialog_has_them() {
        let mut c = chart(ChartForm::Area3d);
        let shown = ViewField::ALL.map(|f| c.view_input(f));
        assert_eq!(shown, ["20", "15", "15", "100", "100", "150"]);
        c.set_view_input(ViewField::X, " 300° ").unwrap();
        c.set_view_input(ViewField::Y, "-20").unwrap();
        c.set_view_input(ViewField::Perspective, "42.5").unwrap();
        c.set_view_input(ViewField::Depth, "250%").unwrap();
        c.set_view_input(ViewField::GapDepth, "0").unwrap();
        let view = c.view.unwrap();
        assert_eq!((view.turn, view.tip, view.perspective), (300., -20., 85.));
        assert_eq!((view.depth, view.gap_depth), (250., 0.));
        for (field, wrong, bounds) in [
            (ViewField::X, "361", (0, 360)),
            (ViewField::Y, "91", (-90, 90)),
            (ViewField::Depth, "19", (20, 2000)),
            (ViewField::Height, "501", (5, 500)),
            (ViewField::Perspective, "", (0, 120)),
            (ViewField::GapDepth, "wide", (0, 500)),
            (ViewField::X, "NaN", (0, 360)),
        ] {
            let error = ChartInputError::NotWithin(bounds.0, bounds.1);
            assert_eq!(c.set_view_input(field, wrong), Err(error), "{wrong}");
        }
        assert_eq!(c.view.unwrap(), view, "nothing refused is kept");
        c.reset_rotation();
        assert_eq!(c.view.unwrap().turn, 20.);
        assert_eq!(c.view.unwrap().depth, 250.);
    }

    #[test]
    fn what_a_setting_does_not_reach_is_not_offered() {
        let offered = |c: &Chart| {
            ViewField::ALL
                .into_iter()
                .filter(|f| c.takes_view_field(*f))
                .collect::<Vec<_>>()
        };
        use ViewField::*;
        let mut column = chart(ChartForm::Clustered3dColumn);
        assert_eq!(offered(&column), [X, Y, Depth, GapDepth]);
        column.set_right_angle_axes(false);
        column.set_autoscale(false);
        assert_eq!(offered(&column), ViewField::ALL);
        assert_eq!(column.view.unwrap().height, Some(100.));
        column.set_bar_shape(BarShape::Cone);
        assert_eq!(column.view.unwrap().shape, BarShape::Cone);

        let mut pie = chart(ChartForm::Pie3d);
        assert_eq!(offered(&pie), [X, Y, Perspective]);
        assert!(pie.set_view_input(Y, "-1").is_err());
        pie.set_bar_shape(BarShape::Cone);
        assert_eq!(pie.view.unwrap().shape, BarShape::Box);
        assert_eq!(
            offered(&chart(ChartForm::Surface3d)),
            [X, Y, Perspective, Depth]
        );
        assert!(offered(&chart(ChartForm::ClusteredColumn)).is_empty());
    }
}
