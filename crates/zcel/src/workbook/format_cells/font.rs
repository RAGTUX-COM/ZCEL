//! The Font page of Format Cells.

use gpui::ScrollHandle;
use zcel_core::{DefaultFont, ThemeFont};

use super::*;

/// The families the Font page lists where the system names none.
pub(super) const FAMILIES: [&str; 7] = [
    "Arial",
    "Calibri",
    "Courier New",
    "Georgia",
    "Helvetica",
    "Times New Roman",
    "Verdana",
];
/// The sizes of the Font page's list, which are Excel's.
pub(super) const SIZES: [f32; 16] = [
    8., 9., 10., 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 72.,
];
/// The sizes that can be typed, as Excel says them.
const MIN_SIZE: f32 = 1.;
const MAX_SIZE: f32 = 409.;
const FONT_W: f32 = 243.;
const FONT_STYLE_W: f32 = 119.;
const FONT_LIST_H: f32 = 5. * controls::LIST_ROW_H + 2.;
const PREVIEW_H: f32 = 60.;
const UNDERLINES: [(&str, Underline); 5] = [
    ("None", Underline::None),
    ("Single", Underline::Single),
    ("Double", Underline::Double),
    ("Single Accounting", Underline::SingleAccounting),
    ("Double Accounting", Underline::DoubleAccounting),
];
const FONT_STYLES: [&str; 4] = ["Regular", "Italic", "Bold", "Bold Italic"];

/// What the list says after the theme's heading font and its body font.
const THEME_SUFFIX: [(&str, ThemeFont); 2] = [
    (" (Headings)", ThemeFont::Major),
    (" (Body)", ThemeFont::Minor),
];

/// The theme's font `name` as the list says it: "Calibri (Body)".
pub(super) fn theme_entry(name: &str, which: ThemeFont) -> SharedString {
    let suffix = THEME_SUFFIX.iter().find(|(_, w)| *w == which);
    format!("{name}{}", suffix.map_or("", |(s, _)| s)).into()
}

/// What the boxes over the Font page's three lists hold, and what the
/// lists need.
pub(super) struct FontBoxes {
    /// The fonts listed, by name, and the book's own.
    fonts: Rc<[SharedString]>,
    default: DefaultFont,
    pub family: TextBuffer,
    pub face: TextBuffer,
    pub size: TextBuffer,
    families_scroll: ScrollHandle,
    sizes_scroll: ScrollHandle,
}

impl FontBoxes {
    pub(super) fn new(fonts: Rc<[SharedString]>, default: DefaultFont, style: &CellStyle) -> Self {
        let mut boxes = Self {
            fonts,
            default,
            family: TextBuffer::default(),
            face: TextBuffer::default(),
            size: TextBuffer::default(),
            families_scroll: ScrollHandle::new(),
            sizes_scroll: ScrollHandle::new(),
        };
        boxes.fill(style);
        boxes
    }

    /// Writes the font of `style` in the boxes, and brings it in sight in
    /// the lists.
    fn fill(&mut self, style: &CellStyle) {
        self.family = TextBuffer::new(self.family_of(style).name());
        self.face = TextBuffer::new(FONT_STYLES[face_of(style)]);
        self.size = TextBuffer::new(self.size_of(style).points().to_string());
        self.reveal();
    }

    /// Scrolls the lists to what their boxes say.
    fn reveal(&self) {
        if let Some(i) = self.family_at() {
            widgets::show_row(&self.families_scroll, FONT_LIST_H, i);
        }
        if let Some(i) = self.size_at() {
            widgets::show_row(&self.sizes_scroll, FONT_LIST_H, i);
        }
    }

    /// The rows chosen in the lists of fonts and of sizes, and how far
    /// those are scrolled.
    #[cfg(test)]
    pub(super) fn scrolled(&self) -> [(usize, f32); 2] {
        let of =
            |at: Option<usize>, scroll: &ScrollHandle| (at.unwrap(), -f32::from(scroll.offset().y));
        [
            of(self.family_at(), &self.families_scroll),
            of(self.size_at(), &self.sizes_scroll),
        ]
    }

    /// The theme's font `listed` names, when it is one of the two the
    /// list starts with, said as the list says them.
    fn theme_font(&self, listed: &str) -> Option<FontFamily> {
        let mut entries = self.fonts.iter().take(2);
        let entry = entries.find(|f| f.eq_ignore_ascii_case(listed.trim()))?;
        THEME_SUFFIX.iter().find_map(|(suffix, which)| {
            let name = entry.strip_suffix(suffix)?;
            Some(FontFamily::themed(*which, name))
        })
    }

    fn family_of(&self, style: &CellStyle) -> FontFamily {
        style.font_family.unwrap_or(self.default.family)
    }

    fn size_of(&self, style: &CellStyle) -> FontSize {
        style.font_size.unwrap_or(self.default.size)
    }

    /// The place in its list of the font the box names.
    fn family_at(&self) -> Option<usize> {
        let typed = self.family.text().trim();
        self.fonts
            .iter()
            .position(|f| f.to_lowercase() == typed.to_lowercase())
    }

    fn face_at(&self) -> Option<usize> {
        let typed = self.face.text().trim();
        FONT_STYLES
            .iter()
            .position(|s| s.eq_ignore_ascii_case(typed))
    }

    fn size_at(&self) -> Option<usize> {
        let typed = self.size.text().trim().parse::<f32>().ok()?;
        SIZES.iter().position(|s| *s == typed)
    }
}

/// The place in [`FONT_STYLES`] of a style's bold and italic.
fn face_of(style: &CellStyle) -> usize {
    usize::from(style.italic) + 2 * usize::from(style.bold)
}

impl FormatDialog {
    /// Gives the style the font `family`, none when it is the book's own.
    pub(super) fn set_family(&mut self, family: &str) {
        if let Some(themed) = self.font.theme_font(family) {
            let own = themed != self.font.default.family;
            self.style.font_family = own.then_some(themed);
            return;
        }
        // A font by its name is the cell's own, also where the cell is
        // in the theme's font of that name.
        let now = self.font.family_of(&self.style);
        if now.name() != family || self.style.font_family.is_some_and(|f| f.theme().is_some()) {
            let own = !family.eq_ignore_ascii_case(self.font.default.family.name());
            self.style.font_family = own.then(|| FontFamily::named(family));
        }
    }

    fn set_face(&mut self, at: usize) {
        self.style.italic = at % 2 == 1;
        self.style.bold = at >= 2;
    }

    fn set_size(&mut self, points: f32) {
        let size = FontSize::from_points(points);
        if self.font.size_of(&self.style) != size {
            self.style.font_size = (size != self.font.default.size).then_some(size);
        }
    }

    /// Takes what is typed over a list as its value once it names one:
    /// a font or a style of the list, a size there can be. The rest waits
    /// for OK ([`FormatDialog::take_font`]).
    pub(super) fn sync_font(&mut self) {
        match self.typing() {
            Some(Field::Family) => {
                if let Some(name) = self.font.family_at().map(|i| self.font.fonts[i].clone())
                    && self.font.family_of(&self.style).name() != name.as_ref()
                {
                    self.set_family(&name);
                    self.font.reveal();
                }
            }
            Some(Field::Face) => {
                if let Some(at) = self.font.face_at() {
                    self.set_face(at);
                }
            }
            Some(Field::Size) => {
                let typed = self.font.size.text().trim().parse::<f32>();
                if let Ok(points) = typed
                    && (MIN_SIZE..=MAX_SIZE).contains(&points)
                    && self.font.size_of(&self.style) != FontSize::from_points(points)
                {
                    self.set_size(points);
                    self.font.reveal();
                }
            }
            _ => {}
        }
    }

    /// Takes what the three boxes hold when OK is pressed: a font no list
    /// has is taken as typed, an empty box changes nothing, and what
    /// cannot be is said in Excel's words, the box it is in current.
    pub(super) fn take_font(&mut self) -> Result<(), &'static str> {
        let family = self.font.family.text().trim().to_owned();
        let shown = self.font.family_of(&self.style).name();
        if !family.is_empty() && !family.eq_ignore_ascii_case(shown) {
            self.set_family(&family);
        }
        let face = self.font.face.text().trim();
        if !face.is_empty() && self.font.face_at().is_none() {
            self.field = Some(Field::Face);
            return Err("This font style name does not exist.");
        }
        let size = self.font.size.text().trim();
        if size.is_empty() {
            return Ok(());
        }
        let said = match size.parse::<f32>() {
            Ok(points) if (MIN_SIZE..=MAX_SIZE).contains(&points) => return Ok(()),
            Ok(_) => "Font size must be between 1 and 409 points.",
            Err(_) => "Your entry cannot be used. An integer or decimal number may be required.",
        };
        self.field = Some(Field::Size);
        Err(said)
    }

    /// Chooses the `i`th item of the list under `field`.
    pub(super) fn choose_font(&mut self, field: Field, i: usize) {
        match field {
            Field::Family => {
                if let Some(name) = self.font.fonts.get(i).cloned() {
                    self.set_family(&name);
                    self.font.family = TextBuffer::new(name.to_string());
                }
            }
            Field::Face => {
                self.set_face(i);
                self.font.face = TextBuffer::new(FONT_STYLES[i.min(3)]);
            }
            Field::Size => {
                let points = SIZES[i.min(SIZES.len() - 1)];
                self.set_size(points);
                self.font.size = TextBuffer::new(points.to_string());
            }
            _ => return,
        }
        self.font.reveal();
    }

    /// Goes one up or down the list under `field`: from what its box says
    /// or, where that is not in the list, from where it would be.
    pub(super) fn step_font(&mut self, field: Field, up: bool) {
        let (at, before, count) = match field {
            Field::Family => {
                let typed = self.font.family.text().trim().to_lowercase();
                let before = |f: &&SharedString| f.to_lowercase() < typed;
                let fonts = &self.font.fonts;
                let before = fonts.iter().filter(before).count();
                (self.font.family_at(), before, fonts.len())
            }
            Field::Face => (self.font.face_at(), 0, FONT_STYLES.len()),
            Field::Size => {
                let typed = self.font.size.text().trim().parse().unwrap_or(0.);
                let before = SIZES.iter().filter(|s| **s < typed).count();
                (self.font.size_at(), before, SIZES.len())
            }
            _ => return,
        };
        let to = match (at, up) {
            (Some(i), true) => i.saturating_sub(1),
            (Some(i), false) => i + 1,
            (None, true) => before.saturating_sub(1),
            (None, false) => before,
        };
        self.choose_font(field, to.min(count.saturating_sub(1)));
    }

    /// Whether the font is the Normal style's, as the Normal font box
    /// says.
    pub(super) fn normal_font(&self) -> bool {
        let s = &self.style;
        s.font_family.is_none()
            && s.font_size.is_none()
            && !s.bold
            && !s.italic
            && !s.strikethrough
            && s.underline == Underline::None
            && s.font_color.is_none()
            && s.script == Script::None
    }

    fn set_normal_font(&mut self) {
        let s = &mut self.style;
        s.font_family = None;
        s.font_size = None;
        s.bold = false;
        s.italic = false;
        s.strikethrough = false;
        s.underline = Underline::None;
        s.font_color = None;
        s.script = Script::None;
        self.font.fill(&self.style);
    }
}

impl Workbook {
    /// A font list with the box over it, which is the stop of the
    /// keyboard: what is typed there or stepped to is lit in the list.
    #[allow(clippy::too_many_arguments)]
    fn fc_font_list(
        &self,
        field: Field,
        (label, name): (&'static str, &'static str),
        rows: &[SharedString],
        at: Option<usize>,
        scroll: Option<&ScrollHandle>,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = dialog::label(label);
        let active = self.fc_active(field, d, window);
        let content = self.fc_text(field, d, active, window, cx);
        let typed = widgets::list_field(
            name,
            d.text_of(field).text(),
            content,
            active,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = Some(field)),
            move |this, up, _, cx| this.edit_format_cells(cx, |d| d.step_font(field, up)),
        );
        let rows: Vec<Stateful<Div>> = rows
            .iter()
            .enumerate()
            .map(|(i, text)| {
                widgets::shown_row(i, text.clone(), at == Some(i), cx, move |this, _, cx| {
                    this.edit_format_cells(cx, |d| {
                        d.field = Some(field);
                        d.choose_font(field, i);
                    })
                })
            })
            .collect();
        let list = widgets::list_box(name, FONT_LIST_H)
            .when_some(scroll, |el, scroll| el.track_scroll(scroll))
            .children(rows);
        stack().child(label).child(typed).child(list)
    }

    /// The font, its style and its size.
    fn fc_font_lists(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let b = &d.font;
        let font = self
            .fc_font_list(
                Field::Family,
                ("&Font:", "Font"),
                &b.fonts,
                b.family_at(),
                Some(&b.families_scroll),
                d,
                window,
                cx,
            )
            .w(px(FONT_W))
            .flex_none();
        let faces = FONT_STYLES.map(SharedString::from);
        let face = self
            .fc_font_list(
                Field::Face,
                ("F&ont style:", "Font style"),
                &faces,
                b.face_at(),
                None,
                d,
                window,
                cx,
            )
            .w(px(FONT_STYLE_W))
            .flex_none();
        let sizes = SIZES.map(|s| SharedString::from(s.to_string()));
        let size = self
            .fc_font_list(
                Field::Size,
                ("&Size:", "Size"),
                &sizes,
                b.size_at(),
                Some(&b.sizes_scroll),
                d,
                window,
                cx,
            )
            .flex_1()
            .min_w_0();
        div().flex().gap_2p5().child(font).child(face).child(size)
    }

    /// The effects: struck through, raised and lowered.
    fn fc_font_effects(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let strike = Self::fc_check("Stri&kethrough", d.style.strikethrough, cx, |d| {
            d.style.strikethrough ^= true
        });
        let superscript = Self::fc_script(d, "Sup&erscript", VertAlign::Superscript, cx);
        let subscript = Self::fc_script(d, "Su&bscript", VertAlign::Subscript, cx);
        let effects = stack()
            .gap_1()
            .child(strike)
            .child(superscript)
            .child(subscript);
        framed("Effects", effects)
    }

    fn fc_script(
        d: &FormatDialog,
        label: &'static str,
        v: VertAlign,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match d.purpose {
            Purpose::Characters => Self::fc_check(label, d.script == v, cx, move |d| {
                d.script = if d.script == v {
                    VertAlign::Baseline
                } else {
                    v
                };
            }),
            // A whole cell is raised or lowered as its characters are;
            // the two boxes are one choice, as in Excel.
            Purpose::Selection | Purpose::Style => {
                let to = match v {
                    VertAlign::Superscript => Script::Superscript,
                    _ => Script::Subscript,
                };
                Self::fc_check(label, d.style.script == to, cx, move |d| {
                    d.style.script = if d.style.script == to {
                        Script::None
                    } else {
                        to
                    };
                })
            }
            // A conditional format neither raises nor lowers, as Excel's.
            // A PivotTable's value field has no Font page.
            Purpose::Conditional | Purpose::PivotValue => dialog::disabled_checkbox(label, false),
        }
    }

    /// The underline and the colour, and the box that puts the book's
    /// font back.
    fn fc_font_line(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let style = &d.style;
        let at = UNDERLINES.iter().position(|(_, u)| *u == style.underline);
        let label = dialog::label("&Underline:");
        let names = UNDERLINES.map(|(name, _)| name);
        let underline = Self::fc_combo("Underline", &names, at, &[], FONT_W, cx, |d, i| {
            d.style.underline = UNDERLINES[i].1;
        });
        let underline = stack().flex_none().child(label).child(underline);
        let label = dialog::label("&Color:");
        let color = Self::fc_color("Color", style.font_color, FONT_STYLE_W, cx, |d, color| {
            d.style.font_color = color
        });
        let color = stack().flex_none().child(label).child(color);
        let normal = Self::fc_check("&Normal font", d.normal_font(), cx, |d| d.set_normal_font());
        div()
            .flex()
            .items_end()
            .gap_2p5()
            .child(underline)
            .child(color)
            .child(normal)
    }

    pub(super) fn fc_font_page(
        &self,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let lists = self.fc_font_lists(d, window, cx);
        // Excel's order: the effects come before the row over them.
        let effects = Self::fc_font_effects(d, cx).w(px(FONT_W)).flex_none();
        let line = Self::fc_font_line(d, cx);
        // The sample stands on the dialog, not on the cell's fill, and its
        // automatic text is the dialog's.
        let sample = zcel_core::CellStyle {
            fill: None,
            gradient: None,
            ..d.style
        };
        let preview = div()
            .h(px(PREVIEW_H))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(super::super::styling::styled_text(div(), &sample).child("AaBbCcYyZz"));
        let preview = framed("Preview", preview).flex_1().min_w_0();
        stack()
            .gap_2()
            .child(lists)
            .child(line)
            .child(div().flex().gap_2p5().child(effects).child(preview))
    }
}
