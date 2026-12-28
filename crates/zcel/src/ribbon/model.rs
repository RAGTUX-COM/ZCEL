//! The ribbon's types: a tab holds groups, a group holds controls and the
//! templates that lay them out, and a control says what it runs and how
//! it reads the facts of the frame. All of it is `static` data: function
//! pointers build the action and the menu when one is needed.

use gpui::{Action, MenuItem, SharedString};

use super::facts::Facts;

/// A tab of the ribbon. `context` is `None` for a main tab.
pub struct Tab {
    /// `"home"`, `"table_design"`.
    pub id: &'static str,
    pub label: &'static str,
    /// What is typed after Alt to select it: `"H"`, or two letters (`"JT"`).
    pub keytip: &'static str,
    pub context: Option<Context>,
    pub groups: &'static [Group],
    /// The order Excel folds this tab's groups in (`steps.rs`).
    pub steps: &'static [Step],
}

/// One step of folding: the groups that change together, each named by
/// its id with the template it moves to (`FOLDED` for one button).
pub struct Step(pub &'static [(&'static str, u8)]);

/// The template index a step gives a group that folds into one button.
pub const FOLDED: u8 = u8::MAX;

/// What makes a contextual tab appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Table,
    PivotTable,
    PivotChart,
    Chart,
    Picture,
    Shape,
    /// A SmartArt diagram.
    Diagram,
    Slicer,
    Timeline,
    Sparkline,
    /// A header or footer is being typed in Page Layout view.
    HeaderFooter,
    /// The caret is in an equation of a shape's text.
    Equation,
}

pub struct Group {
    /// The tab's id, a dot and its own: `"home.clipboard"`.
    pub id: &'static str,
    pub label: &'static str,
    /// The KeyTip that opens it while it is folded (`"ZC"`); empty where
    /// Excel never folds the group and so gives it none.
    pub keytip: &'static str,
    /// Shown on the button it folds into.
    pub icon: Icon,
    pub controls: &'static [Control],
    /// The dialog launcher at its corner.
    pub launcher: Option<Control>,
    /// Its layouts, widest first. Folded into one button comes after the
    /// last and is not listed.
    pub templates: &'static [Template],
}

impl Group {
    /// The control whose id ends in `.name`.
    pub fn control(&self, name: &str) -> Option<(usize, &'static Control)> {
        self.controls
            .iter()
            .enumerate()
            .find(|(_, c)| c.name() == name)
    }
}

/// One layout of a group: its parts, left to right.
pub struct Template(pub &'static [Part]);

/// A part of a group's layout. Controls are named by the last word of
/// their id (`"bold"` for `"home.font.bold"`).
pub enum Part {
    /// A column of its own: the large icon over a label of one or two
    /// lines. A gallery here is shown as a button that opens it.
    Large(&'static str),
    /// Small controls in columns of this many rows (3, or 2 centred in
    /// the band), filled top to bottom then left to right. A column is as
    /// wide as its widest cell.
    Stack(u8, &'static [Cell]),
    /// Rows of small controls side by side (two rows, or three), each
    /// row as wide as its own cells.
    Rows(&'static [&'static [Cell]]),
    /// A gallery's band of previews, at its n-th column count.
    Gallery(&'static str, u8),
    /// A vertical line between two parts.
    Separator,
}

/// A place in a row or a column of small controls.
pub enum Cell {
    /// The small icon and the label; a check box and its label; a field
    /// with its label before it.
    Labeled(&'static str),
    /// The small icon alone (the tooltip keeps the name).
    Icon(&'static str),
    /// A combo box at its n-th width; a spin box or a text field.
    Field(&'static str, u8),
    /// Words that are not a control: the caption over a field.
    Text(&'static str),
    /// A wider gap between two cells of a row.
    Gap,
}

/// How a control is drawn where a template puts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A column of its own: 32 px icon over a one- or two-line label.
    Large,
    /// A row: 16 px icon and label.
    Labeled,
    /// A row: 16 px icon alone.
    Icon,
    /// A combo box at its n-th width, or a gallery at its n-th column
    /// count.
    Narrow(u8),
    /// A gallery shown as a large button that opens it.
    Collapsed,
}

#[derive(Clone, Copy)]
pub struct Control {
    /// `"home.font.bold"`.
    pub id: &'static str,
    /// Its name, as a screen reader and its tooltip give it; three dots
    /// at the end where it opens a dialog.
    pub label: &'static str,
    /// What is drawn beside or under its icon when that is not the label
    /// without its dots (`"View"` for `"Gridlines View"`); else empty.
    pub short: &'static str,
    /// `"1"`; `"FP"` for Format Painter.
    pub keytip: &'static str,
    pub kind: Kind,
    pub icon: Icon,
    /// The tooltip's sentence.
    pub tip: &'static str,
    pub run: Run,
    /// Enabled, toggled and value, from the facts of the frame.
    pub state: fn(&Facts) -> ControlState,
}

impl Control {
    /// The last word of its id, which templates name it by.
    pub fn name(&self) -> &'static str {
        self.id.rsplit('.').next().unwrap_or(self.id)
    }

    /// The words drawn on it.
    pub fn caption(&self) -> &'static str {
        if self.short.is_empty() {
            self.label.trim_end_matches("...")
        } else {
            self.short
        }
    }

    /// Whether a small arrow is drawn on it.
    pub fn has_arrow(&self) -> bool {
        matches!(
            self.kind,
            Kind::Split { .. } | Kind::Dropdown { .. } | Kind::Gallery { .. }
        )
    }
}

/// The items of a control's menu, built when it opens.
pub type MenuFn = fn(&Facts) -> Vec<MenuItem>;

#[derive(Clone, Copy)]
pub enum Kind {
    Button,
    Toggle,
    /// A main half that runs `run`, an arrow half that opens `menu`.
    Split {
        menu: MenuFn,
    },
    Dropdown {
        menu: MenuFn,
    },
    /// A box showing a value, with a list. `widths` are its widths,
    /// widest first.
    Combo {
        menu: MenuFn,
        widths: &'static [f32],
    },
    CheckBox,
    Spin {
        width: f32,
    },
    TextField {
        width: f32,
    },
    /// A band of previews. `columns` are the counts it shows, widest
    /// first, each `item` px wide; `run` opens the whole gallery.
    Gallery {
        columns: &'static [u8],
        item: f32,
    },
}

#[derive(Clone, Copy)]
pub enum Run {
    /// Runs the action this builds. It is given the facts because a few
    /// controls run the way back while they are on (Unprotect Sheet).
    Action(fn(&Facts) -> Box<dyn Action>),
    /// Pressing it opens its menu: a dropdown, a combo box.
    Menu,
    /// zcel has no such command: drawn disabled, with "Not available in
    /// zcel yet" as its accessible description. On a split button it is
    /// the main half that is missing; the arrow still opens the menu.
    Missing,
}

/// Where a control's or a group's icon comes from. Size and variant are
/// chosen when it is drawn (`icons::file`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A Fluent UI System Icon by its base name: `"clipboard_paste"`.
    Fluent(&'static str),
    /// A Fluent icon with a colour bar drawn in the current colour.
    Accent {
        base: &'static str,
        accent: &'static str,
    },
    /// Composed or drawn by zcel (`assets/icons/zcel/`).
    Zcel(&'static str),
    None,
}

/// What a control shows this frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlState {
    pub enabled: bool,
    pub toggled: Option<bool>,
    /// A combo box's text, a field's text.
    pub value: Option<SharedString>,
    /// A label that depends on the state ("Unprotect Sheet").
    pub label: Option<&'static str>,
}

impl ControlState {
    pub fn enabled(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn label(mut self, label: &'static str) -> Self {
        self.label = Some(label);
        self
    }
}

impl Control {
    /// What it shows with these facts: its state function's answer, and
    /// never enabled when zcel lacks its command (a split button whose
    /// main half is missing keeps its arrow).
    pub fn state_in(&self, facts: &Facts) -> ControlState {
        let mut state = (self.state)(facts);
        if matches!(self.run, Run::Missing) && !matches!(self.kind, Kind::Split { .. }) {
            state.enabled = false;
        }
        // Excel greys it while sheets are grouped.
        if facts.grouped && super::group_off::off_in_group(self.id) {
            state.enabled = false;
        }
        state
    }
}
