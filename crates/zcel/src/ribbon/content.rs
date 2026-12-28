//! Every tab, group and control of the ribbon, in Excel's order, from
//! the mapping table of `docs/design-ribbon.md`: the controls zcel runs,
//! and those it lacks whose group has one it runs (drawn disabled).
//! Labels and KeyTips are Excel's, so that what a user of Excel reads
//! and types is the same here; the tooltips are zcel's own words.
//!
//! Each group's templates are the layouts Excel was measured to give it
//! (`tools/excel_ribbon/rows.ps1`), with the controls zcel leaves out
//! taken away. A tab is a file of `content/`.

use gpui::MenuItem;
use zcel_core::diagram::NodeEdit;

use super::facts::{self as st, Facts};
use super::model::{
    Cell::Field, Cell::Gap, Cell::Icon as Ico, Cell::Labeled as Lab, Cell::Text, Context, Control,
    ControlState, Group, Icon, Kind, MenuFn, Part::Gallery, Part::Large, Part::Rows,
    Part::Separator, Part::Stack, Run, Tab, Template,
};
use super::steps;
use crate::workbook as wb;
use crate::workbook::ribbon_actions as ra;

/// Runs an action.
macro_rules! act {
    ($action:expr) => {
        Run::Action(|_| Box::new($action))
    };
}

const fn fluent(name: &'static str) -> Icon {
    Icon::Fluent(name)
}

const fn zcel(name: &'static str) -> Icon {
    Icon::Zcel(name)
}

const fn new(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    kind: Kind,
    icon: Icon,
    run: Run,
) -> Control {
    Control {
        id,
        label,
        short: "",
        keytip,
        kind,
        icon,
        tip: "",
        run,
        state: st::idle,
    }
}

const fn button(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    icon: Icon,
    run: Run,
) -> Control {
    new(id, label, keytip, Kind::Button, icon, run)
}

const fn toggle(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    icon: Icon,
    run: Run,
) -> Control {
    new(id, label, keytip, Kind::Toggle, icon, run)
}

const fn split(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    icon: Icon,
    run: Run,
    menu: MenuFn,
) -> Control {
    new(id, label, keytip, Kind::Split { menu }, icon, run)
}

const fn dropdown(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    icon: Icon,
    menu: MenuFn,
) -> Control {
    new(id, label, keytip, Kind::Dropdown { menu }, icon, Run::Menu)
}

const fn check(id: &'static str, label: &'static str, keytip: &'static str, run: Run) -> Control {
    new(id, label, keytip, Kind::CheckBox, Icon::None, run)
}

/// The launcher at a group's corner.
const fn launcher(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    run: Run,
) -> Control {
    button(id, label, keytip, zcel("launcher"), run)
}

impl Control {
    /// With `tip` as its tooltip's sentence.
    const fn says(mut self, tip: &'static str) -> Self {
        self.tip = tip;
        self
    }

    /// With `state` to read the facts.
    const fn with(mut self, state: fn(&Facts) -> ControlState) -> Self {
        self.state = state;
        self
    }

    /// With `short` drawn on it in place of its label.
    const fn drawn(mut self, short: &'static str) -> Self {
        self.short = short;
        self
    }

    /// A command zcel lacks.
    const fn missing(mut self) -> Self {
        self.run = Run::Missing;
        self.state = st::missing;
        self
    }
}

/// The menu of a dropdown zcel has nothing for yet.
/// `items` as a menu shows them while a cell entry is in progress: the
/// commands Excel leaves enabled then (`keep`, by name) stay, the others
/// are disabled, so that none acts on cells whose entry is not done.
fn during_entry(f: &Facts, items: Vec<MenuItem>, keep: &[&str]) -> Vec<MenuItem> {
    if !f.editing {
        return items;
    }
    items
        .into_iter()
        .map(|item| match item {
            MenuItem::Action {
                name,
                action,
                os_action,
                checked,
                disabled,
            } => MenuItem::Action {
                disabled: disabled || !keep.contains(&name.as_ref()),
                name,
                action,
                os_action,
                checked,
            },
            MenuItem::Submenu(menu) => MenuItem::Submenu(gpui::Menu {
                disabled: true,
                ..menu
            }),
            other => other,
        })
        .collect()
}

fn no_menu(_: &Facts) -> Vec<MenuItem> {
    Vec::new()
}

/// The Accessibility group of the tabs of a selected object.
macro_rules! alt_text {
    ($tab:literal) => {
        Group {
            id: concat!($tab, ".accessibility"),
            label: "Accessibility",
            keytip: "ZC",
            icon: fluent("image_alt_text"),
            controls: &[toggle(
                concat!($tab, ".accessibility.alt_text"),
                "Alt Text",
                "AT",
                fluent("image_alt_text"),
                act!(ra::AltText),
            )
            .with(st::alt_text)
            .says("Describe the object for people who cannot see it.")],
            launcher: None,
            templates: &[Template(&[Large("alt_text")])],
        }
    };
}

/// The Arrange group of Page Layout and the tabs of a selected object,
/// whose controls differ only in their ids.
macro_rules! arrange {
    ($tab:literal) => {
        Group {
            id: concat!($tab, ".arrange"),
            label: "Arrange",
            keytip: "ZA",
            icon: fluent("layer"),
            controls: &[
                split(
                    concat!($tab, ".arrange.bring_forward"),
                    "Bring Forward",
                    "AF",
                    fluent("arrow_up"),
                    act!(ra::BringForward),
                    |_| {
                        vec![
                            MenuItem::action("Bring Forward", ra::BringForward),
                            MenuItem::action("Bring to Front", ra::BringToFront),
                        ]
                    },
                )
                .with(st::drawing)
                .says("Bring the selected object in front of the next one, or of them all."),
                split(
                    concat!($tab, ".arrange.send_backward"),
                    "Send Backward",
                    "AE",
                    fluent("arrow_down"),
                    act!(ra::SendBackward),
                    |_| {
                        vec![
                            MenuItem::action("Send Backward", ra::SendBackward),
                            MenuItem::action("Send to Back", ra::SendToBack),
                        ]
                    },
                )
                .with(st::drawing)
                .says("Send the selected object behind the one before it, or behind them all."),
                toggle(
                    concat!($tab, ".arrange.selection_pane"),
                    "Selection Pane...",
                    "AP",
                    fluent("panel_right"),
                    act!(ra::ToggleSelectionPane),
                )
                .with(st::selection_pane)
                .says("List the objects of the sheet, to name, order and hide them."),
                dropdown(
                    concat!($tab, ".arrange.align"),
                    "Align",
                    "AA",
                    fluent("align_left"),
                    ra::align_menu,
                )
                .with(st::align)
                .says("Line the selected objects up with each other, or space them evenly."),
                dropdown(
                    concat!($tab, ".arrange.group"),
                    "Group",
                    "AG",
                    fluent("group"),
                    ra::group_menu,
                )
                .with(st::group)
                .says("Make the selected objects one, or take a group apart."),
                dropdown(
                    concat!($tab, ".arrange.rotate"),
                    "Rotate",
                    "AY",
                    fluent("arrow_rotate_clockwise"),
                    |_| ra::rotate_menu(),
                )
                .with(st::turned)
                .says("Turn the selected shapes and pictures, or mirror them."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("bring_forward"),
                    Large("send_backward"),
                    Large("selection_pane"),
                    Large("align"),
                    Large("group"),
                    Large("rotate"),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("bring_forward"),
                        Lab("send_backward"),
                        Lab("selection_pane"),
                        Lab("align"),
                        Lab("group"),
                        Lab("rotate"),
                    ],
                )]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("bring_forward"),
                        Lab("send_backward"),
                        Lab("selection_pane"),
                        Ico("align"),
                        Ico("group"),
                        Ico("rotate"),
                    ],
                )]),
            ],
        }
    };
}

/// A box of the Size group.
macro_rules! size_box {
    ($tab:literal, $id:literal, $label:literal, $tip:literal, $short:literal, $run:expr, $state:expr, $says:literal) => {
        new(
            concat!($tab, ".size.", $id),
            $label,
            $tip,
            Kind::Spin { width: 416. / 7. },
            Icon::None,
            act!($run),
        )
        .drawn($short)
        .with($state)
        .says($says)
    };
}

/// The Size group of the same tabs. Its launcher opens the Format Shape
/// pane, but where another is given.
macro_rules! size {
    ($tab:literal) => {
        size!(
            $tab,
            Some(
                launcher(
                    concat!($tab, ".size.launcher"),
                    "Size and Properties...",
                    "SZ",
                    act!(ra::FormatObjectOn {
                        page: ra::FormatPage::Size
                    }),
                )
                .with(st::drawing)
                .says("Set the size, the turn and the place of the object by numbers."),
            )
        )
    };
    ($tab:literal, $launcher:expr) => {
        Group {
            id: concat!($tab, ".size"),
            label: "Size",
            keytip: "ZZ",
            icon: fluent("resize_image"),
            controls: &[
                size_box!(
                    $tab,
                    "shape_height",
                    "Shape Height",
                    "H",
                    "Height",
                    ra::TypeShapeHeight,
                    st::object_height,
                    "Make the object as high as you type: in inches, or with cm or pt."
                ),
                size_box!(
                    $tab,
                    "shape_width",
                    "Shape Width",
                    "W",
                    "Width",
                    ra::TypeShapeWidth,
                    st::object_width,
                    "Make the object as wide as you type: in inches, or with cm or pt."
                ),
            ],
            launcher: $launcher,
            templates: &[
                Template(&[Stack(2, &[Lab("shape_height"), Lab("shape_width")])]),
                Template(&[Stack(
                    2,
                    &[Field("shape_height", 0), Field("shape_width", 0)],
                )]),
            ],
        }
    };
}

mod chart;
mod data;
mod equation;
mod formulas;
mod header_footer;
mod home;
mod insert;
mod page_layout;
mod picture;
mod pivot;
mod pivot_chart;
mod review;
mod shape;
mod slicer;
mod smartart;
mod sparkline;
mod table;
mod timeline;
mod view;

/// Every tab, main tabs first, in the order they stand on the strip.
pub static TABS: &[Tab] = &[
    home::HOME,
    insert::INSERT,
    page_layout::PAGE_LAYOUT,
    formulas::FORMULAS,
    data::DATA,
    review::REVIEW,
    view::VIEW,
    table::TABLE_DESIGN,
    pivot::PIVOT_ANALYZE,
    pivot::PIVOT_DESIGN,
    pivot_chart::PIVOT_CHART_ANALYZE,
    chart::CHART_DESIGN,
    chart::CHART_FORMAT,
    picture::PICTURE_FORMAT,
    shape::SHAPE_FORMAT,
    smartart::SMARTART_DESIGN,
    slicer::SLICER,
    timeline::TIMELINE,
    sparkline::SPARKLINE,
    header_footer::HEADER_FOOTER,
    equation::EQUATION,
];

/// The tab with this id.
#[cfg(test)]
pub fn tab(id: &str) -> Option<&'static Tab> {
    TABS.iter().find(|t| t.id == id)
}

/// The tabs to show for `facts`: the main ones, then the contextual
/// ones of the selection.
pub fn tabs_for(facts: &Facts) -> impl Iterator<Item = &'static Tab> {
    let contexts = facts.contexts().to_vec();
    TABS.iter()
        .filter(move |t| t.context.is_none_or(|c| contexts.contains(&c)))
}

/// The control with this id, a group's launcher included.
#[cfg(test)]
pub fn control(id: &str) -> Option<&'static Control> {
    TABS.iter()
        .flat_map(|t| t.groups)
        .flat_map(|g| g.controls.iter().chain(&g.launcher))
        .find(|c| c.id == id)
}

#[cfg(test)]
mod tests;
