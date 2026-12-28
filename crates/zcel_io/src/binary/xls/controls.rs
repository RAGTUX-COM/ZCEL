//! Form controls ([MS-XLS] 2.5.143): what the parts of an object's record
//! say of one, as the four places an .xlsx has it in (see
//! `package/controls.rs`): a `ctrlProp` part, an element of the sheet, a
//! shape of the legacy drawing and a stand-in in the drawing part, which
//! `drawings.rs` writes.

use std::fmt::Write;

use super::super::model::{Font, Rich, attr};
use super::super::reader::Bytes;
use super::Converter;
use super::drawings::lines_of;
use crate::package::controls::shape_id;

const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

const BUTTON: u16 = 0x07;
const CHECK: u16 = 0x0B;
const OPTION: u16 = 0x0C;
const LABEL: u16 = 0x0E;
const SPIN: u16 = 0x10;
const SCROLL: u16 = 0x11;
const LIST: u16 = 0x12;
const GROUP: u16 = 0x13;
const DROP: u16 = 0x14;

/// The most items a list offers.
pub(super) const MOST_ITEMS: usize = 32_767;

/// Whether a sheet can have an object of the kind `kind` as a control. The
/// two others of a dialog, a box to type in and its frame, it cannot.
pub(super) fn is_one(kind: u16) -> bool {
    matches!(
        kind,
        BUTTON | CHECK | OPTION | LABEL | SPIN | SCROLL | LIST | GROUP | DROP
    )
}

/// Whether the lines of the list an object is come at the end of its
/// record, and go on in those that continue it.
pub(super) fn has_lines(kind: u16) -> bool {
    matches!(kind, LIST | DROP)
}

/// What a record says of a control.
#[derive(Debug, Default)]
pub(super) struct Control {
    kind: u16,
    flags: u16,
    link: Option<String>,
    range: Option<String>,
    /// 1 for one that is on, 2 for one that is neither on nor off.
    checked: u16,
    /// The key that presses it together with Alt.
    key: u16,
    /// The first option button of its group.
    first: bool,
    flat: bool,
    /// The value of a bar, or the first line shown of a list; its least
    /// and its greatest, and how far a press on an arrow and one beside
    /// the box take it.
    bar: [u16; 5],
    across: bool,
    chosen: u16,
    /// 0 for one line, 1 for several, 2 for several as files are chosen.
    picks: u16,
    picked: Vec<usize>,
    items: Vec<String>,
    /// How a drop-down looks, the lines it shows and its least width.
    style: u16,
    lines: u16,
    narrowest: u16,
}

/// The text of the formula in a part of an object's record.
pub(super) fn formula(book: &mut Converter, data: &[u8]) -> Option<String> {
    let mut r = Bytes(data);
    let size = usize::from(r.u16()?);
    r.take(4)?;
    if size == 0 {
        return None;
    }
    book.formula(r.take(size)?, &[], (0, 0))
}

impl Control {
    /// The control of the kind `kind` that `record` is of, with what
    /// continues it for a list; whether it has all the lines it says.
    pub(super) fn read(book: &mut Converter, kind: u16, record: &[u8]) -> (Self, bool) {
        let mut out = Self {
            kind,
            flags: 0x11,
            lines: 8,
            bar: [0, 0, 100, 1, 10],
            ..Self::default()
        };
        let mut whole = true;
        let mut r = Bytes(record);
        while let (Some(part), Some(size)) = (r.u16(), r.u16()) {
            if part == 0 {
                break;
            }
            // The size of the lines of a list is none.
            if part == 0x13 && has_lines(kind) {
                whole = out.read_lines(book, &mut r).is_some();
                break;
            }
            let Some(data) = r.take(size.into()) else {
                break;
            };
            out.read_part(book, part, data);
        }
        (out, whole)
    }

    fn read_part(&mut self, book: &mut Converter, part: u16, data: &[u8]) -> Option<()> {
        let mut r = Bytes(data);
        match part {
            0x15 => {
                r.take(4)?;
                self.flags = r.u16()?;
            }
            0x0C => {
                r.take(4)?;
                let mut bar = [0; 5];
                for value in &mut bar {
                    *value = r.u16()?;
                }
                self.bar = bar;
                self.across = r.u16()? != 0;
            }
            0x0E | 0x14 => self.link = formula(book, data),
            0x12 => {
                self.checked = r.u16()?;
                self.key = r.u16()?;
                r.u16()?;
                self.flat = r.u16()? & 1 != 0;
            }
            0x11 => {
                r.u16()?;
                self.first = r.u16()? != 0;
            }
            0x0F => {
                self.key = r.u16()?;
                r.u16()?;
                self.flat = r.u16()? & 1 != 0;
            }
            _ => {}
        }
        Some(())
    }

    fn read_lines(&mut self, book: &mut Converter, r: &mut Bytes) -> Option<()> {
        let size = usize::from(r.u16()?);
        let data = r.take(size)?;
        if size > 0 {
            self.range = formula(book, data);
        }
        let count = usize::from(r.u16()?).min(MOST_ITEMS);
        self.chosen = r.u16()?;
        let flags = r.u16()?;
        self.flat = flags & 8 != 0;
        self.picks = flags >> 4 & 3;
        r.u16()?;
        if self.kind == DROP {
            self.style = r.u16()? & 3;
            self.lines = r.u16()?;
            self.narrowest = r.u16()?;
            // What is typed in its box, which only a dialog's has.
            let count = usize::from(r.u16()?);
            let before = r.0.len();
            r.chars(count)?;
            if (before - r.0.len()) % 2 == 1 {
                r.u8()?;
            }
        }
        if flags & 2 != 0 {
            for _ in 0..count {
                let count = usize::from(r.u16()?);
                let item = r.chars(count)?;
                self.items.push(item);
            }
        }
        if self.picks != 0 {
            let lines = r.take(count)?;
            let on = lines.iter().enumerate().filter(|(_, on)| **on != 0);
            self.picked = on.map(|(line, _)| line + 1).collect();
        }
        Some(())
    }

    fn picked(&self) -> String {
        // Excel has the last first.
        let lines: Vec<String> = self.picked.iter().rev().map(usize::to_string).collect();
        lines.join(", ")
    }

    pub(super) fn is_button(&self) -> bool {
        self.kind == BUTTON
    }

    fn has_text(&self) -> bool {
        matches!(self.kind, BUTTON | CHECK | OPTION | LABEL | GROUP)
    }

    fn locks_text(&self) -> bool {
        self.has_text() && self.kind != GROUP
    }

    /// Its `ctrlProp` part, `words` being the settings of its text.
    fn props(&self, words: u16) -> String {
        let name = match self.kind {
            BUTTON => "Button",
            CHECK => "CheckBox",
            OPTION => "Radio",
            LABEL => "Label",
            SPIN => "Spin",
            SCROLL => "Scroll",
            LIST => "List",
            GROUP => "GBox",
            _ => "Drop",
        };
        let mut out = format!(r#"<formControlPr xmlns="{X14}" objectType="{name}""#);
        let mut put = |set: bool, name: &str, value: &dyn std::fmt::Display| {
            if set {
                out += &attr(name, value);
            }
        };
        let has_state = matches!(self.kind, CHECK | OPTION);
        let is_list = has_lines(self.kind);
        let is_bar = matches!(self.kind, SPIN | SCROLL);
        let state = if self.checked == 1 {
            "Checked"
        } else {
            "Mixed"
        };
        let [value, least, most, step, page] = self.bar;
        let is_drop = self.kind == DROP;
        put(has_state && self.checked != 0, "checked", &state);
        put(is_drop && self.lines != 8, "dropLines", &self.lines);
        let style = ["combo", "comboedit", "simple"][usize::from(self.style.min(2))];
        put(is_drop, "dropStyle", &style);
        put(is_list || is_bar, "dx", &35);
        put(self.kind == OPTION && self.first, "firstButton", &1);
        for (name, formula) in [("fmlaLink", &self.link), ("fmlaRange", &self.range)] {
            if let Some(formula) = formula {
                put(true, name, formula);
            }
        }
        put(is_bar && self.across, "horiz", &1);
        put(is_bar && step != 1, "inc", &step);
        put(self.locks_text() && words & 0x200 != 0, "lockText", &1);
        put(is_bar, "max", &most);
        put(is_bar && least != 0, "min", &least);
        put(is_list && self.picks != 0, "multiSel", &self.picked());
        put(self.flat, "noThreeD", &1);
        put(is_bar, "page", &page);
        put(is_list, "sel", &self.chosen);
        let picks = if self.picks == 1 { "multi" } else { "extended" };
        put(is_list && self.picks != 0, "seltype", &picks);
        put(is_list || is_bar, "val", &value);
        put(is_drop && self.narrowest != 0, "widthMin", &self.narrowest);
        if self.items.is_empty() {
            return out + "/>";
        }
        let items: String = self
            .items
            .iter()
            .map(|item| format!("<item{}/>", attr("val", item)))
            .collect();
        format!("{out}><itemLst>{items}</itemLst></formControlPr>")
    }

    /// What its shape in the legacy drawing says of it.
    fn data(&self, placed: &Placed) -> String {
        let mut out = String::new();
        let mut put = |set: bool, name: &str, value: &str| {
            if !set {
            } else if value.is_empty() {
                let _ = write!(out, "<x:{name}/>");
            } else {
                let value = crate::package::escape(&super::drawings::said(value));
                let _ = write!(out, "<x:{name}>{value}</x:{name}>");
            }
        };
        let bit = |n: u16| self.flags >> n & 1 != 0;
        // The two say what does not follow the cells.
        put(
            placed.moves & 1 != 0 && placed.moves & 2 != 0,
            "MoveWithCells",
            "",
        );
        put(placed.moves & 3 != 0, "SizeWithCells", "");
        let corners: Vec<String> = placed
            .corners
            .iter()
            .map(|(cell, inside)| format!("{cell}, {}", (inside / super::drawings::EMU).round()))
            .collect();
        put(true, "Anchor", &corners.join(", "));
        put(!bit(0), "Locked", "False");
        put(!bit(4), "PrintObject", "False");
        put(!bit(13), "AutoFill", "False");
        put(!bit(14), "AutoLine", "False");
        put(
            placed.runs.is_some(),
            "FmlaMacro",
            placed.runs.unwrap_or_default(),
        );
        if self.has_text() {
            let across = match placed.words >> 1 & 7 {
                2 => "Center",
                3 => "Right",
                4 => "Justify",
                7 => "Distributed",
                _ => "",
            };
            let down = match placed.words >> 4 & 7 {
                2 => "Center",
                3 => "Bottom",
                4 => "Justify",
                7 => "Distributed",
                _ => "",
            };
            put(!across.is_empty(), "TextHAlign", across);
            put(!down.is_empty(), "TextVAlign", down);
            put(
                self.locks_text() && placed.words & 0x200 == 0,
                "LockText",
                "False",
            );
        }
        let checked = self.checked.min(2).to_string();
        put(self.checked != 0, "Checked", &checked);
        put(self.key != 0, "Accel", &self.key.to_string());
        put(
            self.link.is_some(),
            "FmlaLink",
            self.link.as_deref().unwrap_or_default(),
        );
        let is_list = has_lines(self.kind);
        if is_list || matches!(self.kind, SPIN | SCROLL) {
            for (name, value) in ["Val", "Min", "Max", "Inc", "Page"].iter().zip(self.bar) {
                put(true, name, &value.to_string());
            }
            put(self.across, "Horiz", "");
            put(true, "Dx", "35");
        }
        if is_list {
            let range = self.range.as_deref();
            put(range.is_some(), "FmlaRange", range.unwrap_or_default());
            put(true, "Sel", &self.chosen.to_string());
        }
        let flat = if is_list { "NoThreeD2" } else { "NoThreeD" };
        put(self.flat, flat, "");
        if is_list {
            let picks = ["Single", "Multi", "Extend"][usize::from(self.picks.min(2))];
            put(true, "SelType", picks);
            put(!self.picked.is_empty(), "MultiSel", &self.picked());
            put(true, "LCT", "Normal");
            for item in &self.items {
                put(true, "ListItem", item);
            }
        }
        if self.kind == DROP {
            let style = ["Combo", "ComboEdit", "Simple"][usize::from(self.style.min(2))];
            put(true, "DropStyle", style);
            put(true, "DropLines", &self.lines.to_string());
            put(self.narrowest != 0, "WidthMin", &self.narrowest.to_string());
        }
        put(self.kind == OPTION && self.first, "FirstButton", "");
        out
    }
}

/// A control where its drawing has it.
pub(super) struct Placed<'a> {
    pub control: &'a Control,
    /// The number of its shape.
    pub number: u32,
    pub name: String,
    pub about: String,
    pub hidden: bool,
    /// How it moves with the cells, as the drawing says it.
    pub moves: u16,
    /// The column and the row of the first corner and of the last, each
    /// with how far in it is.
    pub corners: [(u16, f64); 4],
    /// The macro it runs.
    pub runs: Option<&'a str>,
    /// The settings of its text, and that.
    pub words: u16,
    pub text: Option<&'a Rich>,
    /// The attributes for its inside and its outline.
    pub look: String,
    /// The colour behind that of its inside.
    pub back: String,
}

/// A control in three of its places.
pub(super) struct Written {
    pub props: String,
    /// The element of the sheet, which has the relationship `rid`.
    pub item: String,
    pub shape: String,
}

/// The name of the relationship to the part of the control `place`.
pub(super) fn relation(place: usize) -> String {
    format!("control{}", place + 1)
}

impl Placed<'_> {
    pub(super) fn write(&self, place: usize, fonts: &[Font]) -> Written {
        let control = self.control;
        Written {
            props: format!(
                "{}{}",
                super::super::model::DECLARATION,
                control.props(self.words)
            ),
            item: self.item(&relation(place)),
            shape: self.shape(place, fonts),
        }
    }

    fn item(&self, relation: &str) -> String {
        let flags = self.control.flags;
        let mut about = String::from(r#" defaultSize="0""#);
        for (bit, name) in [
            (0, "locked"),
            (4, "print"),
            (13, "autoFill"),
            (14, "autoLine"),
        ] {
            if flags >> bit & 1 == 0 {
                about += &attr(name, 0);
            }
        }
        about += &attr("autoPict", 0);
        if let Some(name) = self.runs {
            about += &attr("macro", name);
        }
        if !self.about.is_empty() {
            about += &attr("altText", &self.about);
        }
        let follows = match self.moves & 3 {
            0 => r#" moveWithCells="1" sizeWithCells="1""#,
            1 | 2 => r#" moveWithCells="1""#,
            _ => "",
        };
        let corner = |[(col, x), (row, y)]: [(u16, f64); 2]| {
            format!(
                "<xdr:col>{col}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{}</xdr:rowOff>",
                x.round(),
                y.round()
            )
        };
        let [a, b, c, d] = self.corners;
        format!(
            r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice Requires="x14" xmlns:x14="{X14}"><control shapeId="{}" r:id="{relation}"{}><controlPr xmlns:xdr="{XDR}"{about}><anchor{follows}><from>{}</from><to>{}</to></anchor></controlPr></control></mc:Choice></mc:AlternateContent>"#,
            self.number,
            attr("name", &self.name),
            corner([a, b]),
            corner([c, d])
        )
    }

    fn shape(&self, place: usize, fonts: &[Font]) -> String {
        let control = self.control;
        let mut out = format!(
            r##"<v:shape id="{}" o:spid="_x0000_s{}" type="#_x0000_t201""##,
            shape_id(&super::drawings::said(&self.name)),
            self.number
        );
        if !self.about.is_empty() {
            out += &attr("alt", &self.about);
        }
        let hidden = if self.hidden {
            ";visibility:hidden"
        } else {
            ""
        };
        let _ = write!(
            out,
            r#" style="position:absolute;z-index:{}{hidden};mso-wrap-style:tight""#,
            place + 1
        );
        if self.runs.is_some() {
            out += r#" o:button="t""#;
        }
        if !matches!(control.kind, SPIN | SCROLL) {
            let _ = write!(
                out,
                r#"{} o:insetmode="auto"><v:fill color2="{}"/>"#,
                self.look, self.back
            );
        } else {
            out += r#" o:insetmode="auto">"#;
        }
        if matches!(control.kind, CHECK | OPTION) {
            out += r#"<v:path shadowok="t" strokeok="t" fillok="t"/>"#;
        }
        let object = match control.kind {
            BUTTON => "Button",
            CHECK => "Checkbox",
            OPTION => "Radio",
            LABEL => "Label",
            SPIN => "Spin",
            SCROLL => "Scroll",
            LIST => "List",
            GROUP => "GBox",
            _ => "Drop",
        };
        if control.has_text() {
            out += r#"<o:lock v:ext="edit" rotation="t"/><v:textbox style="mso-direction-alt:auto" o:singleclick="f">"#;
            out += &self.text(fonts);
            out += "</v:textbox>";
        } else {
            out += r#"<o:lock v:ext="edit" rotation="t" text="t"/>"#;
        }
        let _ = write!(
            out,
            r#"<x:ClientData ObjectType="{object}">{}</x:ClientData></v:shape>"#,
            control.data(self)
        );
        out
    }

    /// Its text in the font it starts with; the stand-in has all.
    fn text(&self, fonts: &[Font]) -> String {
        let Some(rich) = self.text else {
            return String::new();
        };
        let align = match self.words >> 1 & 7 {
            2 => "center",
            3 => "right",
            _ => "left",
        };
        let first = rich.runs.first().and_then(|(_, font)| *font);
        let look = first.and_then(|f| fonts.get(f)).map(|font| {
            let name = font.name.chars().take(255).collect::<String>();
            format!(
                r#"{} size="{}" color="auto""#,
                attr("face", name),
                font.size
            )
        });
        let look = look.unwrap_or_default();
        lines_of(&rich.text)
            .map(|line| {
                let line = super::drawings::plain(line);
                format!(r#"<div style="text-align:{align}"><font{look}>{line}</font></div>"#)
            })
            .collect()
    }
}

/// The type of the shapes of controls.
pub(super) const SHAPE_TYPE: &str = r#"<v:shapetype id="_x0000_t201" coordsize="21600,21600" o:spt="201" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path shadowok="f" o:extrusionok="f" strokeok="f" fillok="f" o:connecttype="rect"/><o:lock v:ext="edit" shapetype="t"/></v:shapetype>"#;

/// The list of controls of a sheet, of these elements.
pub(super) fn list(items: &str) -> String {
    crate::package::controls::for_newer(&format!("<controls>{items}</controls>"))
}
