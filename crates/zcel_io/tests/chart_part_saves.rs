//! What a save writes of a chart whose parts were formatted: only what is
//! set now, whatever an earlier save wrote, and only the series changed.
//! `chart-part-formats-more.xlsx` is Excel's
//! (`tools/oracle/windows/make-chart-part-formats-more.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::{Chart, ChartElement, FormatEdit, Ink, Part};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

const RED: Ink = Ink::rgb(0xFF_0000);

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/chart-part-formats-more.xlsx")
}

fn part(path: &Path, n: usize) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("xl/charts/chart{}.xml", n + 1))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

struct Opened {
    book: Book,
    sheet: SheetId,
    id: DrawingId,
    /// Which chart part of the file it is.
    at: usize,
}

fn open(path: &Path, name: &str) -> Opened {
    let book = zcel_io::load(path).unwrap().book;
    let sheet = book.sheet_by_name(name).unwrap();
    let id = book.drawings(sheet).next().unwrap().id;
    let at = book.sheet_index(sheet).unwrap();
    Opened {
        book,
        sheet,
        id,
        at,
    }
}

impl Opened {
    fn chart(&self) -> Chart {
        match &self.book.drawing(self.sheet, self.id).unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Chart)) {
        let mut chart = self.chart();
        change(&mut chart);
        assert!(self.book.set_chart(self.sheet, self.id, chart));
    }
}

/// The `n`th series of a chart part.
fn ser(xml: &str, n: usize) -> &str {
    let from = xml.match_indices("<c:ser>").nth(n).unwrap().0;
    &xml[from..from + xml[from..].find("</c:ser>").unwrap()]
}

#[test]
fn what_was_undone_since_the_last_save_is_gone_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    let mut o = open(&source(), "TitleBoxWas");
    let plain = o.chart();
    o.change(|c| {
        assert!(c.format_part(Part::Legend, &FormatEdit::Fill(Some(RED))));
        assert!(c.format_part(Part::Series(0), &FormatEdit::Fill(Some(RED))));
    });
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    assert_ne!(part(&path, o.at), part(&source(), o.at));
    // Undone, and saved over what was saved.
    o.change(|c| *c = plain);
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&path)).unwrap();
    assert_eq!(part(&path, o.at), part(&source(), o.at));
}

#[test]
fn a_chart_made_here_is_written_the_same_save_after_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.xlsx");
    let mut o = open(&source(), "TitleBoxWas");
    o.change(|c| c.origin = Default::default());
    let plain = o.chart();
    zcel_io::save_as(&o.book, o.sheet, &path, None).unwrap();
    let first = part(&path, 0);
    // As the chart is after a save: read from no part, and in the file.
    o.change(|c| {
        c.format_part(Part::PlotArea, &FormatEdit::Fill(Some(RED)));
    });
    zcel_io::save_as(&o.book, o.sheet, &path, None).unwrap();
    assert_ne!(part(&path, 0), first);
    o.change(|c| *c = plain);
    zcel_io::save_as(&o.book, o.sheet, &path, None).unwrap();
    assert_eq!(part(&path, 0), first);
}

#[test]
fn the_outline_of_one_series_leaves_the_others_as_the_file_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bars.xlsx");
    let mut o = open(&source(), "TitleBoxWas");
    o.change(|c| {
        let s = &mut c.plots[0].series[1];
        s.line = Some(RED.rgb);
        s.no_line = false;
        s.line_width = Some(3.);
    });
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    let (was, now) = (part(&source(), o.at), part(&path, o.at));
    assert_eq!(ser(&now, 0), ser(&was, 0));
    let line = concat!(
        r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#,
        "<a:effectLst/>"
    );
    assert!(ser(&now, 1).contains(line), "{}", ser(&now, 1));
    // What is after the plot is untouched too.
    let tail = |xml: &str| xml[xml.find("<c:gapWidth").unwrap()..].to_owned();
    assert_eq!(tail(&now), tail(&was));
}

#[test]
fn a_line_turned_off_and_on_again_is_patched_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lines.xlsx");
    let mut o = open(&source(), "LineNoLineWas");
    o.change(|c| assert!(c.format_part(Part::Series(0), &FormatEdit::Line(None))));
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    let (was, now) = (part(&source(), o.at), part(&path, o.at));
    assert!(ser(&now, 0).contains(r#"<a:ln w="28575" cap="rnd"><a:noFill/><a:round/></a:ln>"#));
    assert_eq!(ser(&now, 1), ser(&was, 1));

    // Excel's own with no line gets one again, in its automatic colour.
    let mut o = open(&source(), "LineNoLine");
    o.change(|c| c.plots[0].series[0].no_line = false);
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    let now = part(&path, o.at);
    let line = concat!(
        r#"<a:ln w="28575" cap="rnd"><a:solidFill><a:schemeClr val="accent1"/>"#,
        "</a:solidFill><a:round/></a:ln>"
    );
    assert!(ser(&now, 0).contains(line), "{}", ser(&now, 0));
}

#[test]
fn a_part_added_again_does_not_take_what_was_set_on_the_one_before() {
    let mut o = open(&source(), "TitleBoxWas");
    o.change(|c| {
        assert!(c.format_part(Part::Legend, &FormatEdit::Fill(Some(RED))));
        assert!(c.format_part(Part::Series(1), &FormatEdit::Line(Some(RED))));
    });
    let legend = o.chart().legend;
    o.change(|c| c.legend = None);
    assert_eq!(o.chart().formats.len(), 1);
    o.change(|c| c.legend = legend);
    assert_eq!(o.chart().look().legend_box.fill.color(0), None);
    o.change(|c| assert!(c.remove_series(1)));
    assert!(o.chart().formats.is_empty());
}

/// On a chart area darkened by hand Excel keeps the text of what is added
/// dark, as its file says, and so is what zcel draws of it.
#[test]
fn what_is_added_to_a_dark_chart_is_drawn_as_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dark.xlsx");
    let mut o = open(&source(), "DarkTitlesWas");
    let excel = open(&source(), "DarkTitles").chart();
    o.change(|c| {
        for axis in [
            zcel_core::chart::AxisPart::Category,
            zcel_core::chart::AxisPart::Value,
        ] {
            assert!(c.pick_element(ChartElement::AxisTitle(axis)));
        }
    });
    let mine = o.chart();
    for axis in 0..2 {
        assert_eq!(
            mine.look().axes[axis].title.color,
            excel.look().axes[axis].title.color
        );
    }
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    let read = open(&path, "DarkTitlesWas").chart();
    assert_eq!(read.look().axes[0].title.color, 0x59_5959);
}

#[test]
fn a_label_deleted_is_gone_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("label.xlsx");
    let mut o = open(&source(), "LabelTextWas");
    let label = Part::DataLabel {
        series: 0,
        point: 1,
    };
    o.change(|c| assert!(c.delete_part(label)));
    zcel_io::save_as(&o.book, o.sheet, &path, Some(&source())).unwrap();
    let xml = part(&path, o.at);
    let gone = r#"<c:dLbls><c:dLbl><c:idx val="1"/><c:delete val="1"/>"#;
    assert!(xml.contains(gone), "{}", ser(&xml, 0));
    let read = open(&path, "LabelTextWas").chart();
    assert_eq!(read.plots[0].series[0].labels().unwrap().hidden, [1]);
}
