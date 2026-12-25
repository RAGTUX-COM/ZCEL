use zcel_core::Book;
use zcel_core::shape::gallery::by_label;
use zcel_core::shape::line::Compound;
use zcel_core::shape::mark::{Cap, Join};
use zcel_core::shape::{GradientWay, PictureFill};

use super::super::Rect;
use super::*;

/// A sheet with these shapes, 96 pixels wide and 48 high, all selected.
fn state(labels: &[&str]) -> GridState {
    let mut state = GridState::new(Book::new());
    for (n, label) in labels.iter().enumerate() {
        let rect = Rect {
            x: 20. + 120. * n as f32,
            y: 40.,
            w: 96.,
            h: 48.,
        };
        assert!(state.insert_shape(by_label(label).unwrap(), rect, (false, false)));
    }
    let ids: Vec<DrawingId> = state.drawings().map(|d| d.id).collect();
    state.select_drawing(None);
    for id in ids {
        state.toggle_drawing(id);
    }
    state
}

struct Pane {
    state: GridState,
    memory: FormatMemory,
    page: FormatPage,
}

impl Pane {
    fn new(labels: &[&str], page: FormatPage) -> Self {
        let state = state(labels);
        let mut memory = FormatMemory::default();
        state.follow_format(&mut memory);
        Self {
            state,
            memory,
            page,
        }
    }

    fn rows(&self) -> Vec<Row> {
        let sections = self.state.format_sections(self.page, &self.memory);
        sections.into_iter().flat_map(|s| s.rows).collect()
    }

    fn row(&self, what: What) -> Row {
        let rows = self.rows();
        let found = rows.iter().find(|r| r.what == what);
        found
            .unwrap_or_else(|| panic!("no {what:?} in {rows:?}"))
            .clone()
    }

    fn has(&self, what: What) -> bool {
        self.rows().iter().any(|r| r.what == what)
    }

    fn number(&self, what: What) -> Option<f64> {
        match self.row(what).control {
            Control::Number(n) => n.value,
            other => panic!("{other:?}"),
        }
    }

    fn chosen(&self, what: What) -> Option<usize> {
        match self.row(what).control {
            Control::Radios(_, at) | Control::Combo(_, at) => at,
            other => panic!("{other:?}"),
        }
    }

    fn on(&self, what: What) -> Option<bool> {
        match self.row(what).control {
            Control::Check(on) => on,
            other => panic!("{other:?}"),
        }
    }

    /// Sets it, and checks that it was one step.
    fn set(&mut self, what: What, value: Value) {
        let before = self.state.undo.len();
        let picture = self.state.selected_drawing().and_then(|d| {
            let object = d.kind.object()?;
            format_effects(object.picture()?, what, &value)
        });
        let changed = match picture {
            Some(effects) => {
                let of = (self.state.sheet(), &self.state.selected_drawings()[..]);
                let work = self.state.begin_effects(of, None, &effects);
                self.state.end_pictures(work.make())
            }
            None => self.state.set_format(&mut self.memory, what, value.clone()),
        };
        assert!(changed, "{what:?} {value:?}");
        assert_eq!(self.state.undo.len(), before + 1, "{what:?}");
    }

    fn shape(&self) -> &Shape {
        self.state.format_shapes()[0]
    }
}

#[test]
fn the_pages_follow_what_is_selected() {
    let shape = state(&["Rectangle"]);
    assert_eq!(shape.format_title(), "Format Shape");
    assert_eq!(shape.format_pages(false).len(), 3);
    assert_eq!(shape.format_pages(true).len(), 3);
    // A line has no text.
    let line = state(&["Line"]);
    assert_eq!(line.format_pages(false).len(), 3);
    assert!(line.format_pages(true).is_empty());
    // With cells selected nothing can be set.
    let mut none = state(&["Rectangle"]);
    none.select_drawing(None);
    assert_eq!(none.format_pages(false).len(), 3);
    let memory = FormatMemory::default();
    for page in none.format_pages(false) {
        let sections = none.format_sections(page, &memory);
        assert!(sections.iter().flat_map(|s| &s.rows).all(|r| !r.enabled));
    }
    assert!(!none.set_format(&mut memory.clone(), What::Height, Value::Number(2.)));
}

#[test]
fn numbers_are_shown_typed_and_stepped_with_their_unit() {
    assert_eq!(Unit::Inches.show(1.2345), "1.23\"");
    assert_eq!(Unit::Points.show(0.75), "0.75 pt");
    assert_eq!(Unit::Percent.show(-0.2), "0%");
    assert_eq!(Unit::Degrees.show(22.5), "22.5\u{b0}");
    assert_eq!(Unit::Inches.parse("2.54 cm"), Some(1.));
    assert_eq!(Unit::Inches.parse(" 1,5\" "), Some(1.5));
    assert_eq!(Unit::Points.parse("1in"), Some(72.));
    assert_eq!(Unit::Percent.parse("40 %"), Some(40.));
    assert_eq!(Unit::Percent.parse("40 pt"), None);
    assert_eq!(Unit::Degrees.parse("much"), None);
    let number = |value, step| Number {
        value: Some(value),
        unit: Unit::Inches,
        least: 0.,
        most: 2.,
        step,
        slider: false,
    };
    assert_eq!(number(1.23, 0.1).stepped(true), 1.3);
    assert_eq!(number(1.23, 0.1).stepped(false), 1.2);
    assert_eq!(number(0.3, 0.1).stepped(true), 0.4);
    assert_eq!(number(2., 0.1).stepped(true), 2.);
    assert_eq!(number(0., 0.25).stepped(false), 0.);
}

#[test]
fn size_is_set_in_inches_in_shares_and_with_its_proportions_kept() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::Size);
    assert_eq!(pane.number(What::Width), Some(1.));
    assert_eq!(pane.number(What::Height), Some(0.5));
    pane.set(What::Width, Value::Number(2.));
    assert_eq!(pane.number(What::ScaleWidth), Some(200.));
    assert_eq!(pane.number(What::ScaleHeight), Some(100.));
    pane.set(What::KeepRatio, Value::On(true));
    pane.set(What::Height, Value::Number(1.));
    assert_eq!(pane.number(What::Width), Some(4.));
    pane.set(What::ScaleHeight, Value::Number(100.));
    assert_eq!(pane.number(What::Height), Some(0.5));
    assert_eq!(pane.number(What::Width), Some(2.));
    pane.set(What::Rotation, Value::Number(-30.));
    assert_eq!(pane.number(What::Rotation), Some(330.));
    // Relative to the original is for pictures.
    assert!(!pane.row(What::OfOriginal).enabled);
    pane.state.undo();
    assert_eq!(pane.number(What::Rotation), Some(0.));
}

#[test]
fn properties_are_set_for_all_and_shown_where_they_agree() {
    let mut pane = Pane::new(&["Rectangle", "Oval"], FormatPage::Size);
    assert_eq!(pane.chosen(What::Follows), Some(0));
    pane.set(What::Follows, Value::Choice(2));
    assert_eq!(pane.chosen(What::Follows), Some(2));
    for what in [What::Prints, What::Locked, What::TextLocked] {
        assert_eq!(pane.on(what), Some(true));
        pane.set(what, Value::On(false));
        assert_eq!(pane.on(what), Some(false));
    }
    // One of the two otherwise.
    let id = pane.state.drawings().next().unwrap().id;
    pane.state.select_drawing(Some(id));
    pane.set(What::Prints, Value::On(true));
    pane.set(What::Width, Value::Number(3.));
    let other = pane.state.drawings().last().unwrap().id;
    pane.state.toggle_drawing(other);
    assert_eq!(pane.on(What::Prints), None);
    assert_eq!(pane.number(What::Width), None);
    assert_eq!(pane.number(What::Height), Some(0.5));
}

#[test]
fn the_text_box_is_set() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::TextBox);
    pane.set(What::TextPlace, Value::Choice(5));
    assert_eq!(pane.chosen(What::TextPlace), Some(5));
    pane.set(What::TextWay, Value::Choice(2));
    assert_eq!(pane.chosen(What::TextWay), Some(2));
    pane.set(What::Margin(0), Value::Number(0.25));
    assert_eq!(pane.number(What::Margin(0)), Some(0.25));
    assert_eq!(pane.number(What::Margin(2)), Some(0.1));
    pane.set(What::Wrap, Value::On(false));
    assert_eq!(pane.on(What::Overflow), Some(false));
    pane.set(What::Overflow, Value::On(true));
    assert_eq!(pane.on(What::Wrap), Some(false));
    assert_eq!(pane.on(What::Overflow), Some(true));
    // A line has none of it.
    let line = Pane::new(&["Line"], FormatPage::Size);
    assert!(!line.row(What::Wrap).enabled);
    assert!(!line.row(What::TextLocked).enabled);
}

#[test]
fn a_shape_grows_with_its_text() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::Size);
    let id = pane.state.selected_drawing().unwrap().id;
    pane.state
        .type_in_shape(id, "one\ntwo\nthree\nfour\nfive\nsix");
    let before = pane.number(What::Height).unwrap();
    pane.set(What::Grow, Value::On(true));
    let after = pane.number(What::Height).unwrap();
    assert!(after > before + 0.3, "{before} to {after}");
}

#[test]
fn a_fill_is_chosen_and_each_way_has_its_controls() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::FillLine);
    let fill = What::Paint(Part::Fill);
    // The look of the theme, in its first accent.
    assert_eq!(pane.chosen(fill), Some(1));
    pane.set(What::Transparency(Part::Fill), Value::Number(40.));
    assert_eq!(pane.number(What::Transparency(Part::Fill)), Some(40.));
    // Another colour is as clear.
    pane.set(
        What::Color(Part::Fill),
        Value::Color(ShapeColor::rgb(0xFF_0000)),
    );
    assert_eq!(pane.number(What::Transparency(Part::Fill)), Some(40.));
    pane.set(fill, Value::Choice(0));
    assert_eq!(pane.shape().fill, Some(Fill::None));
    assert!(!pane.has(What::Color(Part::Fill)));
    pane.set(fill, Value::Choice(4));
    assert_eq!(pane.chosen(What::Paint(Part::Fill)), Some(4));
    pane.set(What::Pattern, Value::Choice(12));
    pane.set(What::Background, Value::Color(ShapeColor::rgb(0xFFFF)));
    let Some(Fill::Pattern { name, ground, .. }) = &pane.shape().fill else {
        panic!("{:?}", pane.shape().fill);
    };
    assert_eq!(
        (name.as_str(), ground),
        ("ltDnDiag", &ShapeColor::rgb(0xFFFF))
    );
    // There is no picture to fill with.
    let Control::Radios(ways, _) = pane.row(fill).control else {
        panic!()
    };
    assert_eq!(
        ways.iter().map(|w| w.1).collect::<Vec<_>>(),
        [true, true, true, false, true]
    );
    // A line is not filled.
    let line = Pane::new(&["Line"], FormatPage::FillLine);
    assert!(!line.row(fill).enabled);
    assert!(line.row(What::Paint(Part::Line)).enabled);
}

#[test]
fn the_stops_of_a_gradient_are_changed_added_and_removed() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::FillLine);
    let part = Part::Fill;
    pane.set(What::Paint(part), Value::Choice(2));
    let stops = |pane: &Pane| match &pane.shape().fill {
        Some(Fill::Gradient(g)) => g.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(stops(&pane).stops.len(), 4);
    assert_eq!(pane.chosen(What::GradientPreset(part)), Some(0));
    assert_eq!(pane.chosen(What::GradientDirection(part)), Some(1));
    // Which stop is chosen is the pane's to know, not the book's.
    let steps = pane.state.undo.len();
    assert!(
        !pane
            .state
            .set_format(&mut pane.memory, What::Stop(part), Value::Choice(3))
    );
    assert_eq!(pane.state.undo.len(), steps);
    assert_eq!(pane.number(What::StopPosition(part)), Some(100.));
    pane.set(What::StopBrightness(part), Value::Number(-25.));
    assert_eq!(pane.number(What::StopBrightness(part)), Some(-25.));
    pane.set(What::StopTransparency(part), Value::Number(30.));
    assert_eq!(pane.number(What::StopTransparency(part)), Some(30.));
    assert_eq!(pane.number(What::StopBrightness(part)), Some(-25.));
    // Moved before the others, it stays the one chosen.
    pane.set(What::StopPosition(part), Value::Number(50.));
    assert_eq!(pane.memory.stop, 1);
    assert_eq!(pane.number(What::StopTransparency(part)), Some(30.));
    pane.set(What::AddStop(part), Value::Press);
    assert_eq!(stops(&pane).stops.len(), 5);
    assert_eq!(pane.number(What::StopPosition(part)), Some(62.));
    pane.set(What::RemoveStop(part), Value::Press);
    pane.set(What::RemoveStop(part), Value::Press);
    pane.set(What::RemoveStop(part), Value::Press);
    assert!(!pane.row(What::RemoveStop(part)).enabled);
    assert!(
        !pane
            .state
            .set_format(&mut pane.memory, What::RemoveStop(part), Value::Press)
    );
    pane.set(What::GradientAngle(part), Value::Number(45.));
    assert_eq!(pane.chosen(What::GradientDirection(part)), Some(0));
    pane.set(What::GradientType(part), Value::Choice(1));
    assert!(!pane.row(What::GradientAngle(part)).enabled);
    pane.set(What::GradientDirection(part), Value::Choice(2));
    assert_eq!(stops(&pane).way, GradientWay::Circle([0.5; 4]));
    pane.set(What::GradientType(part), Value::Choice(3));
    assert_eq!(stops(&pane).way, GradientWay::Outline([0.5; 4]));
    assert!(!pane.row(What::GradientDirection(part)).enabled);
    pane.set(What::TurnsWithShape, Value::On(false));
    assert!(!stops(&pane).turns);
}

#[test]
fn every_preset_gradient_is_found_again() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::FillLine);
    pane.set(What::Paint(Part::Fill), Value::Choice(2));
    for n in (0..30).rev() {
        pane.set(What::GradientPreset(Part::Fill), Value::Choice(n));
        assert_eq!(pane.chosen(What::GradientPreset(Part::Fill)), Some(n));
    }
    // The accent itself at the end of a spotlight is all of it, said so,
    // as Excel writes it: <a:lumMod val="100000"/>.
    pane.set(What::GradientPreset(Part::Fill), Value::Choice(6));
    let Some(Fill::Gradient(top)) = &pane.shape().fill else {
        panic!("no gradient");
    };
    assert_eq!(
        top.stops[2].1.changes,
        [zcel_core::shape::color::ColorChange::LumMod(1.)]
    );
}

#[test]
fn a_line_is_drawn_as_the_pane_says() {
    let mut pane = Pane::new(&["Line"], FormatPage::FillLine);
    pane.set(What::LineWidth(Part::Line), Value::Number(4.5));
    pane.set(What::Compound, Value::Choice(4));
    pane.set(What::Dash(Part::Line), Value::Choice(3));
    pane.set(What::Cap, Value::Choice(1));
    pane.set(What::Join, Value::Choice(2));
    assert_eq!(pane.number(What::LineWidth(Part::Line)), Some(4.5));
    assert_eq!(pane.chosen(What::Dash(Part::Line)), Some(3));
    let line = &pane.shape().line;
    assert_eq!(line.compound, Some(Compound::Triple));
    assert_eq!(line.cap, Some(Cap::Round));
    assert_eq!(line.join, Some(Join::Miter));
    assert!(!pane.row(What::HeadSize(true)).enabled);
    pane.set(What::HeadKind(true), Value::Choice(4));
    assert_eq!(pane.chosen(What::HeadSize(true)), Some(4));
    pane.set(What::HeadSize(true), Value::Choice(2));
    let head = pane.shape().line.end.unwrap();
    assert_eq!((head.width, head.length), (0, 2));
    assert_eq!(pane.chosen(What::HeadKind(true)), Some(4));
    pane.set(What::HeadKind(true), Value::Choice(0));
    assert_eq!(pane.chosen(What::HeadKind(true)), Some(0));
    // No line, and only the choice of one is left.
    pane.set(What::Paint(Part::Line), Value::Choice(0));
    assert!(!pane.has(What::Compound));
    // What is closed has no ends.
    let closed = Pane::new(&["Oval"], FormatPage::FillLine);
    assert!(!closed.row(What::HeadKind(false)).enabled);
}

#[test]
fn the_numbers_of_the_effects_are_set() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::Effects);
    let shadow = EffectKind::Shadow;
    assert_eq!(pane.chosen(What::EffectPreset(shadow)), Some(0));
    pane.set(What::Effect(shadow, EffectPart::Blur), Value::Number(10.));
    assert_eq!(
        pane.number(What::Effect(shadow, EffectPart::Blur)),
        Some(10.)
    );
    pane.set(What::Effect(shadow, EffectPart::Angle), Value::Number(45.));
    assert_eq!(
        pane.number(What::Effect(shadow, EffectPart::Angle)),
        Some(45.)
    );
    pane.set(
        What::EffectColor(shadow),
        Value::Color(ShapeColor::rgb(0xFF)),
    );
    // As clear in another colour.
    let clear = What::Effect(shadow, EffectPart::Transparency);
    pane.set(clear, Value::Number(30.));
    pane.set(
        What::EffectColor(shadow),
        Value::Color(ShapeColor::rgb(0xFF00)),
    );
    assert_eq!(pane.number(clear), Some(30.));
    pane.set(What::EffectPreset(shadow), Value::Choice(3));
    assert_eq!(pane.chosen(What::EffectPreset(shadow)), Some(3));
    let size = |kind| What::Effect(kind, EffectPart::Size);
    pane.set(size(EffectKind::Glow), Value::Number(12.));
    pane.set(size(EffectKind::SoftEdges), Value::Number(3.));
    pane.set(size(EffectKind::Reflection), Value::Number(40.));
    assert_eq!(pane.number(size(EffectKind::Glow)), Some(12.));
    assert_eq!(pane.number(size(EffectKind::SoftEdges)), Some(3.));
    assert_eq!(pane.number(size(EffectKind::Reflection)), Some(40.));
    pane.set(What::EffectPreset(shadow), Value::Choice(0));
    assert!(pane.shape().effects.shadow.is_none());
}

#[test]
fn the_effects_of_the_letters_are_set() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::TextEffects);
    let id = pane.state.selected_drawing().unwrap().id;
    pane.state.type_in_shape(id, "abc");
    let (shadow, glow) = (EffectKind::Shadow, EffectKind::Glow);
    assert_eq!(pane.chosen(What::TextEffectPreset(shadow)), Some(0));
    let steps = pane.state.undo_len();
    pane.set(What::TextEffectPreset(shadow), Value::Choice(1));
    assert_eq!(pane.state.undo_len(), steps + 1);
    assert_eq!(pane.chosen(What::TextEffectPreset(shadow)), Some(1));
    let blur = What::TextEffect(shadow, EffectPart::Blur);
    pane.set(blur, Value::Number(10.));
    assert_eq!(pane.number(blur), Some(10.));
    assert_eq!(pane.chosen(What::TextEffectPreset(shadow)), None);
    let clear = What::TextEffect(shadow, EffectPart::Transparency);
    pane.set(clear, Value::Number(30.));
    let red = Value::Color(ShapeColor::rgb(0xFF_0000));
    pane.set(What::TextEffectColor(shadow), red);
    assert_eq!(pane.number(clear), Some(30.), "as clear in another colour");
    let size = What::TextEffect(glow, EffectPart::Size);
    pane.set(size, Value::Number(12.));
    assert_eq!(pane.number(size), Some(12.));
    assert!(pane.shape().effects.is_none(), "the shape's own are others");
    // Letters have no soft edges.
    let soft = What::TextEffectPreset(EffectKind::SoftEdges);
    assert!(!pane.row(soft).enabled);
    pane.set(What::TextEffectPreset(shadow), Value::Choice(0));
    assert_eq!(pane.chosen(What::TextEffectPreset(shadow)), Some(0));
    assert_eq!(pane.number(size), Some(12.));
    // A line has no letters.
    let line = Pane::new(&["Line"], FormatPage::TextEffects);
    assert!(!line.row(What::TextEffectPreset(shadow)).enabled);
}

#[test]
fn letters_are_filled_and_outlined() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::TextFill);
    let id = pane.state.selected_drawing().unwrap().id;
    pane.state.type_in_shape(id, "abc");
    assert_eq!(pane.chosen(What::Paint(Part::TextFill)), Some(1));
    assert_eq!(pane.chosen(What::Paint(Part::TextLine)), Some(0));
    assert!(!pane.has(What::LineWidth(Part::TextLine)));
    pane.set(
        What::Color(Part::TextFill),
        Value::Color(ShapeColor::rgb(0xFF00)),
    );
    pane.set(What::Paint(Part::TextLine), Value::Choice(1));
    pane.set(What::LineWidth(Part::TextLine), Value::Number(1.5));
    assert_eq!(pane.number(What::LineWidth(Part::TextLine)), Some(1.5));
    pane.set(What::Paint(Part::TextFill), Value::Choice(2));
    assert_eq!(pane.chosen(What::Paint(Part::TextFill)), Some(2));
    pane.set(What::Paint(Part::TextFill), Value::Choice(0));
    assert_eq!(pane.chosen(What::Paint(Part::TextFill)), Some(0));
}

#[test]
fn a_picture_is_cropped_and_corrected_by_numbers() {
    let raster = zcel_io::raster::Raster {
        width: 192,
        height: 96,
        rect: [0.; 4],
        rgba: vec![200; 192 * 96 * 4],
    };
    let image = zcel_core::Picture::from_bytes(raster.png().unwrap(), None).unwrap();
    let mut state = GridState::new(Book::new());
    assert!(state.insert_picture(image, None));
    let mut memory = FormatMemory::default();
    state.follow_format(&mut memory);
    assert_eq!(state.format_title(), "Format Picture");
    assert_eq!(state.format_pages(false).len(), 4);
    let mut pane = Pane {
        state,
        memory,
        page: FormatPage::Picture,
    };
    pane.set(What::Brightness, Value::Number(20.));
    pane.set(What::Contrast, Value::Number(-10.));
    assert_eq!(pane.number(What::Brightness), Some(20.));
    pane.set(What::Sharpness, Value::Number(50.));
    pane.set(What::Saturation, Value::Number(200.));
    pane.set(What::Temperature, Value::Number(4700.));
    assert_eq!(pane.number(What::Sharpness), Some(50.));
    assert_eq!(pane.number(What::Contrast), Some(-10.));
    pane.set(What::PictureTransparency, Value::Number(35.));
    assert_eq!(pane.number(What::PictureTransparency), Some(35.));
    pane.set(What::ResetCorrections, Value::Press);
    assert_eq!(pane.number(What::Contrast), Some(0.));
    assert_eq!(pane.number(What::Sharpness), Some(0.));
    assert_eq!(pane.number(What::Saturation), Some(200.));
    assert_eq!(pane.number(What::Temperature), Some(4700.));
    assert_eq!(pane.number(What::ImageWidth), Some(2.));
    pane.set(What::CropWidth, Value::Number(1.));
    assert_eq!(pane.number(What::ImageWidth), Some(2.));
    let crop = |pane: &Pane| {
        let of = |f: &PictureFill| f.crop;
        of(pane.state.format_drawings()[0]
            .kind
            .object()
            .unwrap()
            .picture()
            .unwrap())
    };
    assert!((crop(&pane)[2] - 0.5).abs() < 0.01, "{:?}", crop(&pane));
    // Its size is of the part that is seen.
    pane.page = FormatPage::Size;
    assert_eq!(pane.number(What::ScaleWidth), Some(100.));
    assert_eq!(pane.on(What::KeepRatio), Some(true));
    pane.set(What::ScaleWidth, Value::Number(50.));
    assert_eq!(pane.number(What::Width), Some(0.5));
    assert_eq!(pane.number(What::Height), Some(0.5));
    pane.set(What::ResetSize, Value::Press);
    assert_eq!(pane.number(What::Width), Some(1.));
}

/// What cannot be changed on a protected sheet is not.
#[test]
fn a_protected_sheet_keeps_its_objects() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::Size);
    let sheet = pane.state.sheet();
    let protection = zcel_core::SheetProtection::default();
    pane.state
        .book
        .set_sheet_protection(sheet, Some(protection));
    let steps = pane.state.undo.len();
    for (what, value) in [
        (What::Height, Value::Number(3.)),
        (What::Locked, Value::On(false)),
        (What::Follows, Value::Choice(2)),
        (What::Wrap, Value::On(false)),
        (What::Paint(Part::Fill), Value::Choice(0)),
    ] {
        assert!(!pane.state.set_format(&mut pane.memory, what, value));
    }
    assert_eq!(pane.state.undo.len(), steps);
}

/// A workbook marked as final keeps its objects as they are, whatever page
/// of the pane asks, and so does a sheet in a group, where no object is
/// selected.
#[test]
fn a_final_workbook_and_a_group_keep_their_objects() {
    let changes = [
        (What::Height, Value::Number(3.)),
        (What::Rotation, Value::Number(30.)),
        (What::KeepRatio, Value::On(true)),
        (What::Prints, Value::On(false)),
        (What::Follows, Value::Choice(2)),
        (What::Margin(0), Value::Number(1.)),
        (What::Paint(Part::Fill), Value::Choice(2)),
        (What::LineWidth(Part::Line), Value::Number(4.)),
        (What::EffectPreset(EffectKind::Shadow), Value::Choice(1)),
        (What::Paint(Part::TextLine), Value::Choice(1)),
    ];
    let mut pane = Pane::new(&["Rectangle"], FormatPage::Size);
    let shape = pane.state.selected_drawings();
    pane.state.set_final(true);
    let (steps, was) = (pane.state.undo.len(), pane.state.book.drawing_snapshot());
    for (what, value) in changes.clone() {
        assert!(
            !pane.state.set_format(&mut pane.memory, what, value),
            "{what:?}"
        );
    }
    assert_eq!(pane.state.undo.len(), steps);
    assert!(pane.state.book.drawing_snapshot() == was);
    pane.state.set_final(false);
    // A second sheet, grouped with the first, which is shown again.
    let first = pane.state.sheet();
    pane.state.add_sheet();
    pane.state.group_toward(-1);
    assert_eq!(pane.state.sheet(), first);
    assert!(pane.state.is_grouped());
    pane.state.select_drawings(&shape);
    assert!(pane.state.selected_drawings().is_empty());
    let (steps, was) = (pane.state.undo.len(), pane.state.book.drawing_snapshot());
    for (what, value) in changes {
        assert!(
            !pane.state.set_format(&mut pane.memory, what, value),
            "{what:?}"
        );
    }
    assert_eq!(pane.state.undo.len(), steps);
    assert!(pane.state.book.drawing_snapshot() == was);
}

/// Text that is turned or stacked is placed across, under the name and
/// with the choices Excel has for each direction.
#[test]
fn turned_text_is_aligned_across_as_excel_names_it() {
    let mut pane = Pane::new(&["Rectangle"], FormatPage::TextBox);
    let mut seen = |way: usize| {
        pane.set(What::TextWay, Value::Choice(way));
        let row = pane.row(What::TextPlace);
        let Control::Combo(choices, _) = row.control else {
            panic!("{:?}", row.control);
        };
        (row.label, choices[0], choices[2], choices[5])
    };
    let down = ("Horizontal alignment", "Right", "Left", "Left Middle");
    let up = ("Horizontal alignment", "Left", "Right", "Right Middle");
    assert_eq!(seen(1), down);
    assert_eq!(seen(2), up);
    assert_eq!(seen(3), up);
    let across = ("Vertical alignment", "Top", "Bottom", "Bottom Centered");
    assert_eq!(seen(0), across);
}
