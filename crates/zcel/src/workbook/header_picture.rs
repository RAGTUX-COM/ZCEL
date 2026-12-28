//! Header & Footer > Picture and Format Picture: the picture of the
//! section being typed in, put in from a file, and its size, crop and
//! colours. Excel has them on two tabs, Size and Picture; here they are
//! on one page. As typing a header they are no step to undo, which they
//! are not in Excel either. The Header and Footer dialogs of Page Setup
//! have the same two buttons, for the setup being made there.

use std::sync::Arc;

use gpui::{Context, Div, PathPromptOptions, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::print::{HeaderPicture, HeaderPictureColor, HeaderSlot};
use zcel_core::{Picture, SheetId, TextBuffer};

use super::dialog_field::{error_line, labelled, row};
use super::forms::Form;
use super::shape_tools::{inches, typed_length};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Notice, Workbook, dialog, widgets};
use crate::state::HeaderPlace;

actions!(zcel, [InsertHeaderPicture, FormatHeaderPicture]);

const DIALOG_W: f32 = 400.;
const LABEL_W: f32 = 92.;
const FIELD_W: f32 = 76.;
const COLOR_W: f32 = 140.;
/// Points to a pixel at 100%.
const POINT: f32 = 0.75;
/// The largest scale taken, in hundredths.
const MOST: f64 = 10_000.;

const NOT_A_NUMBER: &str = "Number is not valid.";
const TOO_MUCH_CUT: &str = "The crop leaves nothing of the picture.";

/// What stands in the text where the picture shows.
const CODE: &str = "&[Picture]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Height,
    Width,
    ScaleHeight,
    ScaleWidth,
    CropLeft,
    CropTop,
    CropRight,
    CropBottom,
    Brightness,
    Contrast,
}

impl Field {
    const ALL: [Self; 10] = [
        Self::Height,
        Self::Width,
        Self::ScaleHeight,
        Self::ScaleWidth,
        Self::CropLeft,
        Self::CropTop,
        Self::CropRight,
        Self::CropBottom,
        Self::Brightness,
        Self::Contrast,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Height => "H&eight:",
            Self::Width => "Wi&dth:",
            Self::ScaleHeight => "Scale &height:",
            Self::ScaleWidth => "Scale &width:",
            Self::CropLeft => "Crop &left:",
            Self::CropTop => "Crop &top:",
            Self::CropRight => "Crop &right:",
            Self::CropBottom => "Crop &bottom:",
            Self::Brightness => "Br&ightness:",
            Self::Contrast => "Co&ntrast:",
        }
    }

    /// Which edge a crop is from, as [`HeaderPicture::crop`] counts them.
    fn edge(self) -> Option<usize> {
        match self {
            Self::CropLeft => Some(0),
            Self::CropTop => Some(1),
            Self::CropRight => Some(2),
            Self::CropBottom => Some(3),
            _ => None,
        }
    }
}

/// Whose picture Format Picture changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Of {
    Sheet(SheetId, HeaderPlace),
    /// The setup being made in Page Setup, under this dialog.
    PageSetup(HeaderSlot),
}

pub(super) struct HeaderPictureDialog {
    of: Of,
    draft: HeaderPicture,
    texts: [TextBuffer; Field::ALL.len()],
    field: Field,
    error: Option<&'static str>,
}

fn percent(share: f64) -> String {
    format!("{}%", (share * 100.).round())
}

/// A percentage typed, as a share.
fn typed_percent(text: &str, most: f64) -> Option<f64> {
    let number = text.trim().trim_end_matches('%').trim().replace(',', ".");
    let value = number.parse::<f64>().ok()?;
    (0. ..=most).contains(&value).then_some(value / 100.)
}

/// How large the picture shows against its own size, across and down.
fn scale_of(picture: &HeaderPicture) -> (f64, f64) {
    let (whole, own) = (picture.whole_size(), picture.natural_size());
    let share = |whole: f32, own: f32| f64::from(whole) / f64::from(own.max(0.01));
    (share(whole.0, own.0), share(whole.1, own.1))
}

/// What `field` of the picture says in its box.
fn said(picture: &HeaderPicture, field: Field) -> String {
    let own = picture.natural_size();
    match field {
        Field::Height => inches(picture.height / POINT),
        Field::Width => inches(picture.width / POINT),
        Field::ScaleHeight => percent(scale_of(picture).1),
        Field::ScaleWidth => percent(scale_of(picture).0),
        Field::Brightness => percent(picture.brightness),
        Field::Contrast => percent(picture.contrast),
        Field::CropLeft | Field::CropTop | Field::CropRight | Field::CropBottom => {
            let edge = field.edge().unwrap_or_default();
            let along = if edge.is_multiple_of(2) { own.0 } else { own.1 };
            inches(picture.crop[edge] as f32 * along / POINT)
        }
    }
}

/// Makes `field` of the picture what was typed for it.
fn set(picture: &mut HeaderPicture, field: Field, typed: &str) -> Result<(), &'static str> {
    let length = |typed: &str| typed_length(typed).map(|pixels| pixels * POINT);
    // Both ways when they are locked.
    let resize = |picture: &mut HeaderPicture, down: bool, by: Option<f32>| {
        let by = by
            .filter(|by| by.is_finite() && *by > 0.)
            .ok_or(NOT_A_NUMBER)?;
        if down || picture.keeps_shape {
            picture.height *= by;
        }
        if !down || picture.keeps_shape {
            picture.width *= by;
        }
        Ok(())
    };
    match field {
        Field::Height => {
            let by = length(typed).map(|to| to / picture.height);
            resize(picture, true, by)
        }
        Field::Width => {
            let by = length(typed).map(|to| to / picture.width);
            resize(picture, false, by)
        }
        Field::ScaleHeight | Field::ScaleWidth => {
            let (across, down) = scale_of(picture);
            let height = field == Field::ScaleHeight;
            let is = if height { down } else { across };
            let to = typed_percent(typed, MOST);
            resize(picture, height, to.map(|to| (to / is) as f32))
        }
        Field::Brightness => {
            picture.brightness = typed_percent(typed, 100.).ok_or(NOT_A_NUMBER)?;
            Ok(())
        }
        Field::Contrast => {
            picture.contrast = typed_percent(typed, 100.).ok_or(NOT_A_NUMBER)?;
            Ok(())
        }
        Field::CropLeft | Field::CropTop | Field::CropRight | Field::CropBottom => {
            let edge = field.edge().unwrap_or_default();
            // Less than nothing makes room beside the picture.
            let typed = typed.trim();
            let (typed, sign) = match typed.strip_prefix('-') {
                Some(rest) => (rest, -1.),
                None => (typed, 1.),
            };
            let cut = length(typed).ok_or(NOT_A_NUMBER)? * sign;
            let (own, whole) = (picture.natural_size(), picture.whole_size());
            let along = if edge.is_multiple_of(2) { own.0 } else { own.1 };
            let mut crop = picture.crop;
            crop[edge] = f64::from(cut / along.max(0.01));
            let left = |a: usize, b: usize| (1. - crop[a] - crop[b]) as f32;
            let (across, down) = (left(0, 2), left(1, 3));
            if across < 0.01 || down < 0.01 {
                return Err(TOO_MUCH_CUT);
            }
            picture.crop = crop;
            // At the scale it had.
            if edge.is_multiple_of(2) {
                picture.width = whole.0 * across;
            } else {
                picture.height = whole.1 * down;
            }
            Ok(())
        }
    }
}

impl HeaderPictureDialog {
    fn new(of: Of, picture: HeaderPicture) -> Self {
        let mut made = Self {
            of,
            texts: Field::ALL.map(|_| TextBuffer::default()),
            draft: picture,
            field: Field::Height,
            error: None,
        };
        made.write();
        made.enter(Field::Height);
        made
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        Some(&mut self.texts[self.field as usize])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        Some(&self.texts[self.field as usize])
    }

    /// Fills the boxes in from the picture.
    fn write(&mut self) {
        for field in Field::ALL {
            let text = said(&self.draft, field);
            if self.texts[field as usize].text() != text {
                self.texts[field as usize] = TextBuffer::new(text);
            }
        }
    }

    /// Takes what was typed in the box being left, or says what is wrong
    /// with it and stays there.
    fn settle(&mut self) -> bool {
        self.error = None;
        let typed = self.texts[self.field as usize].text().to_owned();
        // The boxes round what they show: one left alone changes nothing.
        if typed == said(&self.draft, self.field) {
            return true;
        }
        match set(&mut self.draft, self.field, &typed) {
            Ok(()) => {
                self.write();
                true
            }
            Err(e) => {
                self.error = Some(e);
                self.texts[self.field as usize].select_all();
                false
            }
        }
    }

    fn enter(&mut self, field: Field) {
        if self.settle() {
            self.field = field;
            self.texts[field as usize].select_all();
        }
    }

    /// The place in [`COLORS`] of the picture's.
    fn color(&self) -> usize {
        match self.draft.color {
            HeaderPictureColor::Automatic
                if (self.draft.brightness, self.draft.contrast) == HeaderPicture::WASHOUT =>
            {
                3
            }
            HeaderPictureColor::Automatic => 0,
            HeaderPictureColor::Grayscale => 1,
            HeaderPictureColor::BlackAndWhite => 2,
        }
    }

    fn set_color(&mut self, index: usize) {
        if !self.settle() {
            return;
        }
        let was_washed = self.color() == 3;
        self.draft.color = match index {
            1 => HeaderPictureColor::Grayscale,
            2 => HeaderPictureColor::BlackAndWhite,
            _ => HeaderPictureColor::Automatic,
        };
        if index == 3 {
            (self.draft.brightness, self.draft.contrast) = HeaderPicture::WASHOUT;
        } else if was_washed {
            (self.draft.brightness, self.draft.contrast) = (0.5, 0.5);
        }
        self.write();
    }

    /// The whole picture at its own size, in its own colours.
    fn reset(&mut self) {
        let fresh = HeaderPicture::new(self.draft.picture.clone(), self.draft.name.clone());
        self.draft = HeaderPicture {
            keeps_shape: self.draft.keeps_shape,
            ..fresh
        };
        self.error = None;
        self.write();
    }
}

/// Excel's list of colours.
const COLORS: [&str; 4] = ["Automatic", "Grayscale", "Black & White", "Washout"];

impl Workbook {
    pub(super) fn on_header_picture_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertHeaderPicture, window, cx| {
            this.choose_header_picture(window, cx);
        }))
        .on_action(cx.listener(|this, _: &FormatHeaderPicture, window, cx| {
            this.format_header_picture(window, cx);
        }))
    }

    /// Asks for an image file for the section being typed in.
    fn choose_header_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((place, page)) = self.header_target(window, cx) else {
            return;
        };
        let sheet = self.state.sheet();
        self.ask_for_picture(window, cx, move |wb, picture, name, window, cx| {
            // Another sheet may have come to the front meanwhile.
            if wb.state.sheet() == sheet {
                wb.put_header_picture(place, page, picture, &name, window, cx);
            }
        });
    }

    /// Asks for an image file, and does `then` with the picture in it and
    /// its name.
    fn ask_for_picture(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Picture, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Insert".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |wb, window, cx| {
                match super::drawings::read_picture(&path) {
                    Ok(picture) => {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        then(wb, picture, name.into_owned(), window, cx);
                    }
                    Err(e) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let text = format!("Couldn't insert {name}: {e}");
                        wb.notice = Some(Notice::error(text));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Makes `picture` the one of the section at `place`, shown where its
    /// code stands: at the caret when the text has none yet.
    fn put_header_picture(
        &mut self,
        place: HeaderPlace,
        page: (usize, usize),
        picture: Picture,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        let picture = HeaderPicture::new(Arc::new(picture), name.to_owned());
        let sheet = self.state.sheet();
        self.state.set_header_picture(sheet, place, picture);
        if self.page_layout.section() != Some((place, page)) {
            self.edit_header(place, page, window, cx);
        }
        let typed = self.page_layout.text.text().to_lowercase();
        if !typed.contains(&CODE.to_lowercase()) {
            self.edit_text_of(TextTarget::HeaderFooter, cx, |b| b.insert(CODE));
        }
        self.sync_siblings(cx);
        cx.notify();
    }

    fn format_header_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((place, _)) = self.header_target(window, cx) else {
            return;
        };
        let Some(picture) = self.state.header_picture(place).cloned() else {
            return;
        };
        let sheet = self.state.sheet();
        self.keep_header(cx);
        let of = Of::Sheet(sheet, place);
        let form = Form::HeaderPicture(Box::new(HeaderPictureDialog::new(of, picture)));
        self.open_form(form, window, cx);
    }

    /// Format Picture of the Header and Footer dialogs of Page Setup.
    pub(super) fn format_setup_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self.print_ui.dialog.as_ref();
        let Some((slot, picture)) = dialog.and_then(|d| d.section_picture()) else {
            return;
        };
        let of = Of::PageSetup(slot);
        let form = HeaderPictureDialog::new(of, picture.clone());
        self.open_form_over(Form::HeaderPicture(Box::new(form)), window, cx);
    }

    /// Insert Picture of the Header and Footer dialogs of Page Setup: asks
    /// for an image file for the section the caret is in.
    pub(super) fn choose_setup_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self.print_ui.dialog.as_ref();
        let Some(slot) = dialog.and_then(|d| d.section_slot()) else {
            return;
        };
        self.ask_for_picture(window, cx, move |wb, picture, name, _, cx| {
            // The dialog may have been closed meanwhile.
            if let Some(d) = &mut wb.print_ui.dialog {
                d.put_picture(slot, HeaderPicture::new(Arc::new(picture), name));
                cx.notify();
            }
        });
    }

    /// Whether the section being typed in shows a picture, for Format
    /// Picture.
    pub(super) fn header_is_pictured(&self, place: HeaderPlace) -> bool {
        let typed = self.page_layout.text.text().to_lowercase();
        typed.contains(&CODE.to_lowercase()) && self.state.header_picture(place).is_some()
    }

    fn edit_header_picture(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut HeaderPictureDialog),
    ) {
        if let Some(Form::HeaderPicture(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_header_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::HeaderPicture(d)) = &mut self.forms.dialog else {
            return;
        };
        if !d.settle() {
            cx.notify();
            return;
        }
        let (of, picture) = (d.of, d.draft.clone());
        self.close_form(window, cx);
        match of {
            Of::Sheet(sheet, place) => {
                self.state.set_header_picture(sheet, place, picture);
                self.sync_siblings(cx);
            }
            Of::PageSetup(slot) => {
                if let Some(d) = &mut self.print_ui.dialog {
                    d.set_picture(slot, picture);
                }
            }
        }
        cx.notify();
    }

    #[track_caller]
    fn header_picture_field(
        &self,
        d: &HeaderPictureDialog,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = labelled(dialog::label(field.label()), LABEL_W);
        let name = field.label().replace('&', "");
        let el = self.dialog_field(
            TextTarget::Form,
            &name,
            d.texts[field as usize].text(),
            d.field == field,
            false,
            window,
            cx,
            move |this, _, cx| this.edit_header_picture(cx, |d| d.enter(field)),
        );
        row().child(label).child(el.w(px(FIELD_W)))
    }

    pub(super) fn header_picture_panel(
        &self,
        d: &HeaderPictureDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pair = |a: Field, b: Field, cx: &mut Context<Self>| {
            let first = self.header_picture_field(d, a, window, cx);
            let second = self.header_picture_field(d, b, window, cx);
            div().flex().justify_between().child(first).child(second)
        };
        let sizes = [
            pair(Field::Height, Field::Width, cx),
            pair(Field::ScaleHeight, Field::ScaleWidth, cx),
        ];
        let lock = dialog::checkbox(
            "Lock &aspect ratio",
            d.draft.keeps_shape,
            cx,
            |this, _, cx| {
                this.edit_header_picture(cx, |d| d.draft.keeps_shape ^= true);
            },
        );
        let crops = [
            pair(Field::CropLeft, Field::CropTop, cx),
            pair(Field::CropRight, Field::CropBottom, cx),
        ];
        let color_label = labelled(dialog::label("&Color:"), LABEL_W);
        let color = widgets::combo(
            "Color:",
            &COLORS.map(Into::into),
            Some(d.color()),
            &[],
            COLOR_W,
            cx,
            |this, index, _, cx| this.edit_header_picture(cx, |d| d.set_color(index)),
        );
        let light = pair(Field::Brightness, Field::Contrast, cx);
        self.form_panel("Format Picture", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(sizes)
                    .child(lock)
                    .children(crops)
                    .child(row().child(color_label).child(color))
                    .child(light),
            )
            .children(error_line(d.error))
            .child(dialog::buttons([
                dialog::button("Re&set", cx, |this, _, cx| {
                    this.edit_header_picture(cx, HeaderPictureDialog::reset);
                }),
                dialog::default_button("OK", cx, Self::apply_header_picture),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_header_picture(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, accesskit::Role};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;
    use crate::workbook::page_layout::{GoToFooter, InsertHeaderFooter};

    /// 24 pixels square: 18 points.
    fn dot() -> Picture {
        let bytes = include_bytes!("../../../zcel_io/examples/data/dot.png");
        Picture::from_bytes(bytes.to_vec(), Some("png")).unwrap()
    }

    #[test]
    fn the_boxes_change_the_picture_as_excels_do() {
        let mut p = HeaderPicture::new(Arc::new(dot()), "dot".into());
        assert_eq!((p.width, p.height), (18., 18.));
        assert_eq!(said(&p, Field::Height), "0.25\"");
        set(&mut p, Field::Height, "36 pt").unwrap();
        assert_eq!((p.width, p.height), (36., 36.));
        assert_eq!(said(&p, Field::ScaleWidth), "200%");
        p.keeps_shape = false;
        set(&mut p, Field::ScaleWidth, "100").unwrap();
        assert_eq!((p.width, p.height), (18., 36.));
        // A crop is of the picture at its own size, and keeps the scale.
        set(&mut p, Field::CropTop, "9pt").unwrap();
        assert_eq!((p.width, p.height), (18., 18.));
        assert_eq!(p.crop, [0., 0.5, 0., 0.]);
        assert_eq!(said(&p, Field::ScaleHeight), "200%");
        set(&mut p, Field::CropLeft, "-9pt").unwrap();
        assert_eq!((p.width, p.crop[0]), (27., -0.5));
        assert_eq!(set(&mut p, Field::CropBottom, "9pt"), Err(TOO_MUCH_CUT));
        for (field, typed) in [
            (Field::Height, "0"),
            (Field::Width, "wide"),
            (Field::ScaleHeight, "0%"),
            (Field::Brightness, "101"),
        ] {
            assert_eq!(set(&mut p, field, typed), Err(NOT_A_NUMBER), "{field:?}");
        }
        assert_eq!(p.crop, [-0.5, 0.5, 0., 0.]);
    }

    #[gpui::test]
    fn a_picture_goes_in_the_section_typed_in_and_is_formatted(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, "A1".parse().unwrap(), "x").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| window.focus(&wb.focus, cx));
            window.activate_window();
        });
        vcx.dispatch_action(InsertHeaderFooter);
        vcx.run_until_parked();
        vcx.simulate_input("Us ");
        let pictured = |wb: &Workbook| wb.header_facts().unwrap().pictured;
        wb.read_with(vcx, |wb, _| assert!(!pictured(wb)));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let (place, page) = wb.page_layout.section().unwrap();
                wb.put_header_picture(place, page, dot(), "dot", window, cx);
                // Another in its place adds no second code.
                wb.put_header_picture(place, page, dot(), "dot2", window, cx);
            });
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(pictured(wb));
            assert_eq!(wb.page_layout.text.text(), "Us &[Picture]");
        });

        vcx.dispatch_action(FormatHeaderPicture);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
        let field = |name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == Role::TextInput && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        assert_eq!(field("Height").value.as_deref(), Some("0.25\""));
        vcx.simulate_input("nothing");
        vcx.dispatch_action(Confirm);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
        vcx.simulate_input("0.5");
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        assert_eq!(field("Width").value.as_deref(), Some("0.5\""));
        vcx.dispatch_action(Confirm);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(!wb.is_modal());
            let hf = &wb.state.page_setup().header_footer;
            assert_eq!(hf.odd_header, "&CUs &G");
            let picture = hf.pictures.values().next().unwrap();
            assert_eq!((picture.width, picture.height), (36., 36.));
            assert_eq!(picture.name, "dot2");
            // It is drawn on the page, right of its text.
            let paper = &wb.state.papers()[0];
            let [(_, [x, _, w, h])] = wb.header_pictures(paper)[..] else {
                panic!("not one picture");
            };
            assert!((w - h).abs() < 0.01 && x > paper.rect[0] + paper.rect[2] / 2. - w);
        });
        let header = field("Center header");
        assert_eq!(header.value.as_deref(), Some("Us Picture"));

        // The footer has none.
        vcx.dispatch_action(InsertHeaderFooter);
        vcx.dispatch_action(GoToFooter);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert!(!pictured(wb)));
        vcx.dispatch_action(FormatHeaderPicture);
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.is_modal()));
    }
}
