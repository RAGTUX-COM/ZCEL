use zcel_core::chart::look::Paint;
use zcel_core::chart::{ChartType, ErrorBars, Part as P};
use zcel_core::{Book, CellRef, DrawingKind};

use super::super::FormatMemory;
use super::*;

/// Three months of two regions, charted, the chart selected and in the
/// Format pane.
struct Pane {
    s: GridState,
    memory: FormatMemory,
}

impl Pane {
    fn new(kind: ChartType) -> Self {
        let mut s = GridState::new(Book::new());
        s.set_viewport(800., 600.);
        let rows = ["M N S", "Jan 10 20", "Feb 30 40", "Mar 50 60"];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
            }
        }
        s.insert_chart(kind).unwrap();
        Self {
            s,
            memory: FormatMemory::default(),
        }
    }

    fn on(&mut self, part: P) -> &mut Self {
        self.s.select_chart_part(Some(part));
        self
    }

    fn chart(&self) -> Chart {
        match &self.s.book.drawings(self.s.sheet()).next().unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Chart)) {
        let changed = self.s.set_on_chart(|c| {
            change(c);
            true
        });
        assert!(changed);
    }

    fn sections(&self, page: FormatPage) -> Vec<Section> {
        self.s.format_sections(page, &self.memory)
    }

    fn row(&self, page: FormatPage, what: What) -> Row {
        let rows = self.sections(page).into_iter().flat_map(|s| s.rows);
        let all: Vec<Row> = rows.collect();
        let found = all.iter().find(|r| r.what == what);
        found
            .unwrap_or_else(|| panic!("no {what:?} in {all:?}"))
            .clone()
    }

    fn option(&self, what: ChartWhat) -> Row {
        self.row(FormatPage::Options, What::Chart(what))
    }

    /// Sets a control, which is one step: undone, the chart is as before.
    fn set(&mut self, what: What, value: Value) -> Chart {
        let before = self.chart();
        assert!(
            self.s.set_format(&mut self.memory, what, value.clone()),
            "{what:?} {value:?}"
        );
        let after = self.chart();
        assert_ne!(before, after, "{what:?}");
        let part = self.s.chart_part();
        self.s.undo();
        assert_eq!(self.chart(), before, "{what:?} undone");
        self.s.redo();
        assert_eq!(self.chart(), after, "{what:?} redone");
        self.s.select_chart_part(part);
        after
    }

    fn put(&mut self, what: ChartWhat, value: Value) -> Chart {
        self.set(What::Chart(what), value)
    }
}

fn labels(section: &Section) -> Vec<&'static str> {
    section.rows.iter().map(|r| r.label).collect()
}

fn choice(row: &Row) -> Option<usize> {
    match &row.control {
        Control::Radios(_, at) | Control::Combo(_, at) => *at,
        other => panic!("{other:?}"),
    }
}

fn amount(row: &Row) -> f64 {
    match &row.control {
        Control::Number(n) => n.value.unwrap(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_pane_is_called_after_the_part_and_has_its_pages() {
    use FormatPage::{Effects, FillLine, Options, Size};
    let mut p = Pane::new(ChartType::Column);
    // A chart selected as a whole is its area.
    assert_eq!(p.s.format_title(), "Format Chart Area");
    for (part, title, options, pages) in [
        (
            P::ChartArea,
            "Format Chart Area",
            "Chart Options",
            vec![FillLine, Effects, Size],
        ),
        (
            P::PlotArea,
            "Format Plot Area",
            "Plot Area Options",
            vec![FillLine, Effects],
        ),
        (
            P::Series(0),
            "Format Data Series",
            "Series Options",
            vec![FillLine, Effects, Options],
        ),
        (
            P::Axis(1),
            "Format Axis",
            "Axis Options",
            vec![FillLine, Effects, Size, Options],
        ),
        (
            P::Legend,
            "Format Legend",
            "Legend Options",
            vec![FillLine, Effects, Options],
        ),
        (
            P::Title,
            "Format Chart Title",
            "Title Options",
            vec![FillLine, Effects, Size],
        ),
    ] {
        p.on(part);
        assert_eq!(p.s.format_title(), title);
        assert_eq!(p.s.format_options(), options);
        assert_eq!(p.s.format_page_title(Options), options);
        assert_eq!(p.s.format_pages(false), pages, "{title}");
        let text = p.s.format_pages(true);
        let has_text = matches!(part, P::Axis(_) | P::Legend | P::Title);
        assert_eq!(!text.is_empty(), has_text, "{title}");
        for page in pages.into_iter().chain(text) {
            assert!(!p.sections(page).is_empty(), "{title}: {page:?}");
        }
    }
    p.s.select_drawing(None);
    assert_eq!(p.s.format_title(), "Format Shape");
}

#[test]
fn fill_and_line_format_the_part_one_step_each() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Legend);
    let titles: Vec<_> = p.sections(FormatPage::FillLine);
    let titles: Vec<_> = titles.iter().map(|s| s.title).collect();
    assert_eq!(titles, ["Fill", "Border"]);
    let fill = What::Paint(Part::Fill);
    let line = What::Paint(Part::Line);
    assert_eq!(choice(&p.row(FormatPage::FillLine, fill)), Some(0));
    let c = p.set(fill, Value::Choice(1));
    let surface = c.part_surface(P::Legend).unwrap();
    assert!(matches!(surface.fill, Paint::Solid(_)));
    let red = ShapeColor::rgb(0xFF_0000);
    p.set(What::Color(Part::Fill), Value::Color(red.clone()));
    let row = p.row(FormatPage::FillLine, What::Color(Part::Fill));
    assert_eq!(row.control, Control::Color(Some(red.clone())));
    // A colour of the theme is shown as the one picked.
    let green = ShapeColor::theme(9);
    p.set(What::Color(Part::Fill), Value::Color(green.clone()));
    let row = p.row(FormatPage::FillLine, What::Color(Part::Fill));
    assert_eq!(row.control, Control::Color(Some(green)));
    p.set(line, Value::Choice(1));
    p.set(What::LineWidth(Part::Line), Value::Number(3.));
    p.set(What::Dash(Part::Line), Value::Choice(3));
    let width = p.row(FormatPage::FillLine, What::LineWidth(Part::Line));
    assert_eq!(amount(&width), 3.);
    let dash = p.row(FormatPage::FillLine, What::Dash(Part::Line));
    assert_eq!(choice(&dash), Some(3));
    let c = p.set(line, Value::Choice(0));
    assert_eq!(c.part_surface(P::Legend).unwrap().line, None);
    let c = p.set(What::Color(Part::TextFill), Value::Color(red));
    assert_eq!(c.part_text(P::Legend).unwrap().color, 0xFF_0000);
}

#[test]
fn a_series_goes_back_to_the_colour_of_its_place() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Series(1));
    let first = p.chart().part_surface(P::Series(1)).unwrap();
    let fill = What::Paint(Part::Fill);
    assert_eq!(choice(&p.row(FormatPage::FillLine, fill)), Some(5));
    // Made solid, it is filled with that accent of the theme.
    p.set(fill, Value::Choice(1));
    assert_eq!(choice(&p.row(FormatPage::FillLine, fill)), Some(1));
    let accent = p.row(FormatPage::FillLine, What::Color(Part::Fill));
    assert_eq!(accent.control, Control::Color(Some(ShapeColor::theme(5))));
    let red = Value::Color(ShapeColor::rgb(0xFF_0000));
    p.set(What::Paint(Part::Fill), Value::Choice(0));
    p.set(What::Color(Part::Fill), red);
    assert_eq!(choice(&p.row(FormatPage::FillLine, fill)), Some(1));
    let c = p.set(fill, Value::Choice(5));
    assert_eq!(c.part_surface(P::Series(1)).unwrap().fill, first.fill);
    assert_eq!(choice(&p.row(FormatPage::FillLine, fill)), Some(5));
}

#[test]
fn the_options_of_a_series() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Series(1));
    let sections = p.sections(FormatPage::Options);
    assert_eq!(sections[0].title, "Series Options");
    assert_eq!(
        labels(&sections[0]),
        ["Plot Series On", "Series Overlap", "Gap Width"]
    );
    p.put(ChartWhat::Gap, Value::Number(80.));
    p.put(ChartWhat::Overlap, Value::Number(-10.));
    assert_eq!(amount(&p.option(ChartWhat::Gap)), 80.);
    assert_eq!(amount(&p.option(ChartWhat::Overlap)), -10.);
    let c = p.put(ChartWhat::OnAxis, Value::Choice(1));
    assert!(c.has_secondary_axis());
    assert_eq!(p.s.chart_part(), Some(P::Series(1)));
    assert_eq!(choice(&p.option(ChartWhat::OnAxis)), Some(1));
    let c = p.put(ChartWhat::OnAxis, Value::Choice(0));
    assert!(!c.has_secondary_axis());
    // A pie has no axes.
    let mut p = Pane::new(ChartType::Pie);
    p.on(P::Series(0));
    let sections = p.sections(FormatPage::Options);
    assert_eq!(
        labels(&sections[0]),
        ["Angle of first slice", "Pie Explosion"]
    );
}

#[test]
fn the_options_of_a_value_axis() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Axis(1));
    let sections = p.sections(FormatPage::Options);
    let titles: Vec<_> = sections.iter().map(|s| s.title).collect();
    assert_eq!(titles, ["Axis Options", "Tick Marks", "Labels", "Number"]);
    // What is drawn is shown while it is worked out.
    assert_eq!(amount(&p.option(ChartWhat::Low)), 0.);
    assert_eq!(amount(&p.option(ChartWhat::High)), 70.);
    assert_eq!(amount(&p.option(ChartWhat::Major)), 10.);
    assert_eq!(amount(&p.option(ChartWhat::Minor)), 2.);
    let c = p.put(ChartWhat::High, Value::Number(100.));
    assert_eq!(c.value_axis.max, Some(100.));
    let auto = p.option(ChartWhat::Auto(Bound::High));
    assert_eq!(auto.control, Control::Check(Some(false)));
    // An end past the other is not taken.
    let past = What::Chart(ChartWhat::Low);
    assert!(!p.s.set_format(&mut p.memory, past, Value::Number(200.)));
    p.put(ChartWhat::Auto(Bound::High), Value::On(true));
    p.put(ChartWhat::Major, Value::Number(25.));
    p.put(ChartWhat::Minor, Value::Number(5.));
    // Where it is crossed is said of the other axis.
    let c = p.put(ChartWhat::CrossesAt, Value::Number(20.));
    assert_eq!(c.category_axis.crosses, Crossing::At(20.));
    assert_eq!(choice(&p.option(ChartWhat::Crosses)), Some(1));
    p.put(ChartWhat::Crosses, Value::Choice(2));
    let c = p.put(ChartWhat::DisplayUnits, Value::Choice(1));
    assert_eq!(
        (c.value_axis.units, c.value_axis.units_label),
        (Some(100.), true)
    );
    p.put(ChartWhat::UnitsLabel, Value::On(false));
    let c = p.put(ChartWhat::DisplayUnits, Value::Choice(0));
    assert_eq!(c.value_axis.units, None);
    p.put(ChartWhat::Log, Value::On(true));
    let c = p.put(ChartWhat::LogBase, Value::Number(2.));
    assert_eq!(c.value_axis.log, Some(2.));
    p.put(ChartWhat::Log, Value::On(false));
    p.put(ChartWhat::Reversed, Value::On(true));
    p.put(ChartWhat::MajorTicks, Value::Choice(2));
    let c = p.put(ChartWhat::MinorTicks, Value::Choice(1));
    assert_eq!(c.value_axis.ticks, Some(TickMark::Outside));
    assert_eq!(c.value_axis.minor_ticks, Some(TickMark::Inside));
    let c = p.put(ChartWhat::LabelSide, Value::Choice(2));
    assert_eq!(c.value_axis.labels, LabelSide::Low);
}

/// Excel refuses a workbook with a chart that has one.
#[test]
fn a_logarithmic_axis_has_no_end_at_zero_or_below() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Axis(1));
    p.put(ChartWhat::Low, Value::Number(0.));
    p.put(ChartWhat::High, Value::Number(100.));
    let c = p.put(ChartWhat::Log, Value::On(true));
    let axis = &c.value_axis;
    assert_eq!(
        (axis.min, axis.max, axis.log),
        (None, Some(100.), Some(10.))
    );
    for (end, value) in [
        (ChartWhat::Low, 0.),
        (ChartWhat::Low, -5.),
        (ChartWhat::High, 0.),
    ] {
        assert!(!p.s.set_format(&mut p.memory, What::Chart(end), Value::Number(value)));
    }
    let c = p.put(ChartWhat::Low, Value::Number(0.1));
    assert_eq!(c.value_axis.min, Some(0.1));
}

#[test]
fn the_number_format_of_an_axis_is_that_of_the_cells_until_set() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Axis(1));
    let linked = |p: &Pane| p.option(ChartWhat::FormatLinked).control;
    let code = |p: &Pane| p.option(ChartWhat::FormatCode).control;
    assert_eq!(linked(&p), Control::Check(Some(true)));
    assert_eq!(code(&p), Control::Edit("General".into()));
    p.put(ChartWhat::FormatCode, Value::Text("0.0".into()));
    assert_eq!(code(&p), Control::Edit("0.0".into()));
    assert_eq!(linked(&p), Control::Check(Some(false)));
    // One of no kind of its own is Custom.
    assert_eq!(choice(&p.option(ChartWhat::FormatKind)), Some(11));
    let c = p.put(ChartWhat::FormatKind, Value::Choice(6));
    assert_eq!(c.value_axis.format.as_deref(), Some("0.00%"));
    let c = p.put(ChartWhat::FormatLinked, Value::On(true));
    assert_eq!(c.value_axis.format, None);
}

#[test]
fn the_options_of_a_category_axis_name_its_own() {
    let mut p = Pane::new(ChartType::Bar);
    p.on(P::Axis(0));
    let sections = p.sections(FormatPage::Options);
    let rows = labels(&sections[0]);
    // The categories of bars run up the chart.
    assert!(rows.contains(&"Horizontal axis crosses"), "{rows:?}");
    assert!(rows.contains(&"Categories in reverse order"));
    let c = p.put(ChartWhat::Crosses, Value::Choice(1));
    assert_eq!(c.value_axis.crosses, Crossing::At(1.));
    let c = p.put(ChartWhat::Reversed, Value::On(true));
    assert!(c.category_axis.reversed);
}

#[test]
fn the_options_of_a_legend_and_of_a_data_table() {
    let mut p = Pane::new(ChartType::Column);
    p.on(P::Legend);
    let c = p.put(ChartWhat::LegendPlace, Value::Choice(3));
    assert_eq!(c.legend, Some(LegendPos::Right));
    let c = p.put(ChartWhat::LegendClear, Value::On(false));
    assert!(c.legend_overlay);
    let Control::Radios(places, at) = p.option(ChartWhat::LegendPlace).control else {
        panic!("radio buttons")
    };
    assert_eq!(at, Some(3));
    assert_eq!(places[4], ("Top Right", false));
    p.change(|c| c.data_table = Some(chart::DataTable { keys: true }));
    p.on(P::DataTable);
    let c = p.put(ChartWhat::TableKeys, Value::On(false));
    assert_eq!(c.data_table, Some(chart::DataTable { keys: false }));
}

#[test]
fn the_options_of_data_labels() {
    let mut p = Pane::new(ChartType::Column);
    p.change(|c| {
        c.plots[0].series[0].set_labels(Some(DataLabels {
            value: true,
            ..DataLabels::default()
        }));
    });
    p.on(P::DataLabels(0));
    p.put(ChartWhat::SaysSeries, Value::On(true));
    p.put(ChartWhat::Separator, Value::Choice(1));
    // Center, Inside End, Inside Base, Outside End.
    assert_eq!(choice(&p.option(ChartWhat::LabelPlace)), Some(3));
    p.put(ChartWhat::LabelPlace, Value::Choice(1));
    let c = p.put(ChartWhat::FormatCode, Value::Text("0.0".into()));
    let labels = c.plots[0].series[0].labels().unwrap();
    assert!(labels.value && labels.series);
    assert_eq!(labels.separator.as_deref(), Some("; "));
    assert_eq!(labels.position, Some(LabelPos::InsideEnd));
    assert_eq!(labels.format.as_deref(), Some("0.0"));
    // A single one shows what all say, and takes words of its own.
    p.on(P::DataLabel {
        series: 0,
        point: 1,
    });
    assert_eq!(p.s.format_title(), "Format Data Label");
    let sections = p.sections(FormatPage::Options);
    // Of one alone, what it says.
    let set = sections.iter().flat_map(|s| &s.rows).filter(|r| r.enabled);
    let set: Vec<What> = set.map(|r| r.what).collect();
    assert_eq!(set, [What::Chart(ChartWhat::LabelText)]);
    p.on(P::DataLabels(0));
    // Labels that say nothing are none.
    p.put(ChartWhat::SaysSeries, Value::On(false));
    let c = p.put(ChartWhat::SaysValue, Value::On(false));
    assert!(c.plots[0].series[0].labels().is_none());
}

#[test]
fn the_options_of_a_trendline_and_error_bars() {
    let mut p = Pane::new(ChartType::Column);
    p.change(|c| {
        let series = &mut c.plots[0].series[0];
        series.set_trendlines(vec![Trendline::default()]);
        series.set_error_bars(vec![ErrorBars {
            along_x: false,
            plus: true,
            minus: true,
            amount: ErrorAmount::StdErr,
            no_end_cap: false,
            color: None,
            width: None,
        }]);
    });
    p.on(P::Trendline { series: 0, n: 0 });
    let name = p.option(ChartWhat::TrendName).control;
    assert_eq!(name, Control::Edit("Linear (N)".into()));
    assert!(!p.option(ChartWhat::TrendOrder).enabled);
    p.put(ChartWhat::TrendKind, Value::Choice(3));
    p.put(ChartWhat::TrendOrder, Value::Number(3.));
    p.put(ChartWhat::TrendName, Value::Text("Way".into()));
    p.put(ChartWhat::TrendForward, Value::Number(2.));
    p.put(ChartWhat::TrendCrosses, Value::On(true));
    let c = p.put(ChartWhat::TrendEquation, Value::On(true));
    let trend = &c.plots[0].series[0].trendlines()[0];
    assert_eq!(trend.kind, TrendKind::Polynomial(3));
    assert_eq!((trend.forward, trend.intercept), (2., Some(0.)));
    assert_eq!(trend.name.as_deref(), Some("Way"));
    p.on(P::TrendlineLabel { series: 0, n: 0 });
    let c = p.put(ChartWhat::FormatCode, Value::Text("0.00".into()));
    let trend = &c.plots[0].series[0].trendlines()[0];
    assert_eq!(trend.format.as_deref(), Some("0.00"));
    p.on(P::ErrorBars {
        series: 0,
        along_x: false,
    });
    let sections = p.sections(FormatPage::Options);
    assert_eq!(sections[0].title, "Vertical Error Bar");
    p.put(ChartWhat::ErrorWay, Value::Choice(2));
    p.put(ChartWhat::ErrorCap, Value::Choice(0));
    p.put(ChartWhat::ErrorKind, Value::Choice(1));
    let c = p.put(ChartWhat::ErrorPercent, Value::Number(8.));
    let bars = c.plots[0].series[0].error_bars().next().unwrap().clone();
    assert_eq!(
        (bars.plus, bars.minus, bars.no_end_cap),
        (true, false, true)
    );
    assert_eq!(bars.amount, ErrorAmount::Percent(8.));
}

#[test]
fn numbers_of_an_axis_are_shown_and_typed_as_they_are() {
    for (value, shown) in [(0.1 + 0.2, "0.3"), (45000., "45000"), (-0., "0")] {
        assert_eq!(Unit::Plain.show(value), shown);
    }
    assert_eq!(Unit::Plain.parse("1e6"), Some(1e6));
    assert_eq!(Unit::Plain.parse("-0.5"), Some(-0.5));
    assert_eq!(Unit::Plain.parse("much"), None);
}

#[test]
fn a_chart_of_the_kinds_of_2016_shows_what_it_cannot_set() {
    let mut p = Pane::new(ChartType::Waterfall);
    p.on(P::Series(0));
    for page in p.s.format_pages(false) {
        let sections = p.sections(page);
        let rows = sections.iter().flat_map(|s| &s.rows);
        assert!(rows.clone().all(|r| !r.enabled), "{page:?}");
    }
}

#[test]
fn the_markers_of_a_line_are_set() {
    let mut pane = Pane::new(ChartType::Line);
    pane.on(P::Series(0));
    let of = |what| What::Chart(what);
    let page = FormatPage::FillLine;
    let titles: Vec<_> = pane.sections(page).iter().map(|s| s.title).collect();
    assert_eq!(titles, ["Line", "Marker Options"]);
    let c = pane.put(ChartWhat::Markers, Value::Choice(2));
    assert_eq!(c.markers_of(0).unwrap().0, Symbol::Circle);
    let titles: Vec<_> = pane.sections(page).iter().map(|s| s.title).collect();
    assert_eq!(
        titles,
        ["Line", "Marker Options", "Marker Fill", "Marker Border"]
    );
    assert_eq!(amount(&pane.row(page, of(ChartWhat::MarkerSize))), 5.);
    let c = pane.put(ChartWhat::MarkerSize, Value::Number(12.));
    assert_eq!(c.markers_of(0).unwrap().1, 16.);
    // One of lines alone has no fill, in the same step.
    let x = MARKERS.iter().position(|m| m.1 == Symbol::X).unwrap();
    let c = pane.put(ChartWhat::MarkerKind, Value::Choice(x));
    let (symbol, _, surface) = c.markers_of(0).unwrap();
    assert_eq!((symbol, surface.fill), (Symbol::X, Paint::None));
    pane.put(ChartWhat::MarkerKind, Value::Choice(0));
    pane.put(
        ChartWhat::MarkerFillColor,
        Value::Color(ShapeColor::rgb(0xFF0000)),
    );
    let c = pane.put(ChartWhat::MarkerFillClear, Value::Number(40.));
    let Paint::Solid(shade) = c.markers_of(0).unwrap().2.fill else {
        panic!("a colour");
    };
    assert_eq!((shade.rgb, (shade.alpha * 100.).round()), (0xFF0000, 60.));
    pane.put(ChartWhat::MarkerWeight, Value::Number(3.));
    pane.put(
        ChartWhat::MarkerLineColor,
        Value::Color(ShapeColor::theme(5)),
    );
    let c = pane.put(ChartWhat::MarkerLine, Value::Choice(0));
    assert_eq!(c.markers_of(0).unwrap().2.line, None);
    let c = pane.put(ChartWhat::Markers, Value::Choice(1));
    assert_eq!(c.markers_of(0), None);
}

#[test]
fn a_pie_is_turned_and_its_slices_are_pulled_out() {
    let mut pane = Pane::new(ChartType::Pie);
    pane.on(P::Series(0));
    let c = pane.put(ChartWhat::FirstAngle, Value::Number(90.));
    assert!(matches!(c.plots[0].kind, PlotKind::Pie { first_angle, .. } if first_angle == 90.));
    pane.put(ChartWhat::Explosion, Value::Number(25.));
    pane.on(P::Point {
        series: 0,
        point: 1,
    });
    assert_eq!(pane.option(ChartWhat::Explosion).label, "Point Explosion");
    let c = pane.put(ChartWhat::Explosion, Value::Number(60.));
    let detail = &c.plots[0].series[0].detail;
    assert_eq!([0, 1, 2].map(|p| detail.pulled(p)), [25, 60, 25]);
    pane.on(P::Series(0));
    let c = pane.put(ChartWhat::Explosion, Value::Number(0.));
    let detail = &c.plots[0].series[0].detail;
    assert_eq!([0, 1, 2].map(|p| detail.pulled(p)), [0; 3]);
}

#[test]
fn a_colour_is_seen_through_and_keeps_that_with_another() {
    let mut pane = Pane::new(ChartType::Column);
    let seen = |c: &Chart| {
        let Paint::Solid(shade) = c.part_surface(P::Series(0)).unwrap().fill else {
            panic!("a colour");
        };
        (shade.rgb, (shade.alpha * 100.).round())
    };
    pane.on(P::Series(0));
    let own = seen(&pane.chart()).0;
    let c = pane.set(What::Transparency(Part::Fill), Value::Number(40.));
    assert_eq!(seen(&c), (own, 60.));
    let red = Value::Color(ShapeColor::rgb(0xFF0000));
    let c = pane.set(What::Color(Part::Fill), red);
    assert_eq!(seen(&c), (0xFF0000, 60.));
    let row = pane.row(FormatPage::FillLine, What::Transparency(Part::Fill));
    assert!(row.enabled);
    assert_eq!(amount(&row), 40.);
    let c = pane.set(What::Transparency(Part::Fill), Value::Number(0.));
    assert_eq!(seen(&c), (0xFF0000, 100.));
}

#[test]
fn a_part_is_filled_with_a_gradient() {
    let mut pane = Pane::new(ChartType::Column);
    let page = FormatPage::FillLine;
    for part in [P::Series(0), P::PlotArea] {
        pane.on(part);
        let c = pane.set(What::Paint(Part::Fill), Value::Choice(2));
        assert!(matches!(
            c.part_surface(part).unwrap().fill,
            Paint::Linear { .. }
        ));
        let direction = pane.row(page, What::GradientDirection(Part::Fill));
        assert_eq!(choice(&direction), Some(1));
        let to = Value::Choice(0);
        let c = pane.set(What::GradientDirection(Part::Fill), to);
        assert!(matches!(
            c.part_surface(part).unwrap().fill,
            Paint::Linear { angle, .. } if angle == 45.
        ));
        let red = Value::Color(ShapeColor::rgb(0xFF0000));
        let c = pane.set(What::StopColor(Part::Fill), red);
        let Paint::Linear { stops, .. } = c.part_surface(part).unwrap().fill else {
            panic!("a gradient");
        };
        assert_eq!(stops[0].1.rgb, 0xFF0000);
        let c = pane.set(What::Paint(Part::Fill), Value::Choice(1));
        assert!(matches!(
            c.part_surface(part).unwrap().fill,
            Paint::Solid(_)
        ));
    }
}

#[test]
fn labels_say_words_of_their_own_and_what_cells_do() {
    let mut pane = Pane::new(ChartType::Column);
    pane.change(|c| {
        c.plots[0].series[0].detail.labels = Some(DataLabels {
            value: true,
            ..DataLabels::default()
        })
    });
    let says = |pane: &Pane, point| {
        let data = pane.s.book.chart_data(pane.s.sheet(), &pane.chart());
        pane.chart().label_says(&data, 0, point).unwrap()
    };
    let one = P::DataLabel {
        series: 0,
        point: 1,
    };
    pane.on(one);
    let text = pane.option(ChartWhat::LabelText);
    assert!(text.enabled);
    assert_eq!(text.control, Control::Edit("30".to_owned()));
    assert!(!pane.option(ChartWhat::ResetText).enabled);
    pane.put(ChartWhat::LabelText, Value::Text("Peak".to_owned()));
    assert_eq!([0, 1, 2].map(|p| says(&pane, p)), ["10", "Peak", "50"]);
    pane.put(ChartWhat::ResetText, Value::Press);
    assert_eq!(says(&pane, 1), "30");

    pane.on(P::DataLabels(0));
    assert!(!pane.option(ChartWhat::SaysCells).enabled);
    let cells = Value::Text("=$A$2:$A$4".to_owned());
    pane.put(ChartWhat::LabelCells, cells);
    // With its sheet, without which Excel's labels do not follow the cells.
    let series = pane.chart().plots[0].series[0].clone();
    let read = series.labels().unwrap().cells.clone().unwrap();
    assert_eq!(read.formula.as_deref(), Some("Sheet1!$A$2:$A$4"));
    pane.put(ChartWhat::SaysValue, Value::On(false));
    assert_eq!([0, 1, 2].map(|p| says(&pane, p)), ["Jan", "Feb", "Mar"]);
    // They follow the cells.
    pane.s.set_cell(CellRef::new(2, 0), "Spring").unwrap();
    assert_eq!(says(&pane, 1), "Spring");
    let none = Value::Text("no cells".to_owned());
    let what = What::Chart(ChartWhat::LabelCells);
    assert!(!pane.s.set_format(&mut pane.memory, what, none));
}

#[test]
fn text_is_turned() {
    let mut pane = Pane::new(ChartType::Column);
    pane.on(P::Axis(0));
    let what = What::Chart(ChartWhat::TextAngle);
    assert_eq!(amount(&pane.row(FormatPage::Size, what)), 0.);
    let c = pane.set(what, Value::Number(-45.));
    assert_eq!(c.part_text(P::Axis(0)).unwrap().turn, Some(-45.));
    let way = What::Chart(ChartWhat::TextWay);
    assert_eq!(choice(&pane.row(FormatPage::Size, way)), None);
    pane.set(way, Value::Choice(1));
    assert_eq!(amount(&pane.row(FormatPage::Size, what)), 90.);
    pane.on(P::Legend);
    let legend = pane.sections(FormatPage::Size);
    let mut rows = legend.iter().flat_map(|s| &s.rows);
    assert!(rows.all(|r| r.what != what || !r.enabled));
}

#[test]
fn a_part_casts_a_shadow_and_glows() {
    let mut pane = Pane::new(ChartType::Column);
    let page = FormatPage::Effects;
    let preset = What::EffectPreset(EffectKind::Shadow);
    for part in [P::Series(0), P::ChartArea] {
        pane.on(part);
        assert_eq!(choice(&pane.row(page, preset)), Some(0));
        let c = pane.set(preset, Value::Choice(1));
        assert!(c.part_surface(part).unwrap().shadow.is_some());
        assert_eq!(choice(&pane.row(page, preset)), Some(1));
        let blur = What::Effect(EffectKind::Shadow, EffectPart::Blur);
        pane.set(blur, Value::Number(12.));
        assert_eq!(amount(&pane.row(page, blur)), 12.);
        let red = Value::Color(ShapeColor::rgb(0xFF0000));
        let c = pane.set(What::EffectColor(EffectKind::Glow), red);
        let surface = c.part_surface(part).unwrap();
        assert_eq!(surface.glow.unwrap().shade.rgb, 0xFF0000);
        assert!(surface.shadow.is_some());
        let c = pane.set(preset, Value::Choice(0));
        assert!(c.part_surface(part).unwrap().shadow.is_none());
        let soft = What::EffectPreset(EffectKind::SoftEdges);
        assert!(!pane.row(page, soft).enabled);
    }
    pane.on(P::Title);
    assert!(!pane.row(page, preset).enabled);
}
