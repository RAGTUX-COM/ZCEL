//! The SmartArt Design tab, shown while a diagram is selected. Its commands
//! are in `workbook/smartart_design.rs` and, those the right-click menu has
//! too, in `workbook/diagrams.rs`. Text Pane opens the dialog of Edit Text,
//! which is zcel's text pane. Excel's Format tab for a diagram is not there:
//! zcel formats no single shape of one.

use super::*;

/// The columns of small buttons of Create Graphic, with the last as `Lab` or
/// as `Ico`.
macro_rules! create_graphic {
    ($last:ident) => {
        Template(&[Stack(
            3,
            &[
                Lab("add_shape"),
                Lab("add_bullet"),
                Lab("text_pane"),
                Lab("promote"),
                Lab("demote"),
                Lab("right_to_left"),
                $last("move_before"),
                $last("move_after"),
                $last("layout"),
            ],
        )])
    };
}

pub const SMARTART_DESIGN: Tab = Tab {
    id: "smartart_design",
    label: "SmartArt Design",
    keytip: "JS",
    context: Some(Context::Diagram),
    steps: steps::SMARTART_DESIGN,
    groups: &[
        Group {
            id: "smartart_design.create_graphic",
            label: "Create Graphic",
            keytip: "ZC",
            icon: fluent("shapes"),
            controls: &[
                split(
                    "smartart_design.create_graphic.add_shape",
                    "Add Shape",
                    "O",
                    fluent("add_square"),
                    act!(ra::AddSmartArtShape),
                    ra::add_shape_menu,
                )
                .with(st::diagram_adds)
                .says("Add a shape to the diagram, after the one selected."),
                button(
                    "smartart_design.create_graphic.add_bullet",
                    "Add Bullet",
                    "B",
                    fluent("list"),
                    act!(ra::AddSmartArtBullet),
                )
                .with(st::diagram_bullet)
                .says("Add a line of text in the selected shape."),
                toggle(
                    "smartart_design.create_graphic.text_pane",
                    "Text Pane",
                    "X",
                    fluent("panel_left"),
                    act!(ra::EditSmartArt),
                )
                .with(st::diagram)
                .says("Type the text of the diagram, line by line."),
                button(
                    "smartart_design.create_graphic.promote",
                    "Promote",
                    "P",
                    fluent("text_indent_decrease"),
                    act!(ra::EditSmartArtShape {
                        edit: NodeEdit::Promote
                    }),
                )
                .with(|f| st::diagram_edit(f, NodeEdit::Promote))
                .says("Move the selected shape a level up, with all that is under it."),
                button(
                    "smartart_design.create_graphic.demote",
                    "Demote",
                    "D",
                    fluent("text_indent_increase"),
                    act!(ra::EditSmartArtShape {
                        edit: NodeEdit::Demote
                    }),
                )
                .with(|f| st::diagram_edit(f, NodeEdit::Demote))
                .says("Move the selected shape a level down, under the one before it."),
                toggle(
                    "smartart_design.create_graphic.right_to_left",
                    "Right to Left",
                    "R",
                    fluent("arrow_swap"),
                    Run::Action(|f| {
                        let is_back = f.diagram.as_ref().is_some_and(|d| d.design.right_to_left);
                        Box::new(ra::DesignSmartArt {
                            design: ra::Design::RightToLeft(!is_back),
                        })
                    }),
                )
                .with(st::diagram_right_to_left)
                .says("Lay the diagram out from right to left, or from left to right again."),
                button(
                    "smartart_design.create_graphic.move_before",
                    "Move Before",
                    "M",
                    fluent("arrow_up"),
                    act!(ra::EditSmartArtShape {
                        edit: NodeEdit::MoveUp
                    }),
                )
                .with(|f| st::diagram_edit(f, NodeEdit::MoveUp))
                .says("Move the selected shape before the one that precedes it."),
                button(
                    "smartart_design.create_graphic.move_after",
                    "Move After",
                    "A",
                    fluent("arrow_down"),
                    act!(ra::EditSmartArtShape {
                        edit: NodeEdit::MoveDown
                    }),
                )
                .with(|f| st::diagram_edit(f, NodeEdit::MoveDown))
                .says("Move the selected shape after the one that follows it."),
                dropdown(
                    "smartart_design.create_graphic.layout",
                    "Layout",
                    "G",
                    fluent("flowchart"),
                    |_| Vec::new(),
                )
                .missing(),
            ],
            launcher: None,
            templates: &[create_graphic!(Lab), create_graphic!(Ico)],
        },
        Group {
            id: "smartart_design.layouts",
            label: "Layouts",
            keytip: "ZL",
            icon: zcel("smartart"),
            controls: &[new(
                "smartart_design.layouts.change_layout",
                "Change Layout",
                "L",
                Kind::Gallery {
                    columns: &[5, 3],
                    item: 72.,
                },
                zcel("smartart"),
                act!(ra::SmartArtLayouts),
            )
            .with(st::diagram)
            .says("Put the diagram's text in another layout.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("change_layout", 0)]),
                Template(&[Gallery("change_layout", 1)]),
                Template(&[Large("change_layout")]),
            ],
        },
        Group {
            id: "smartart_design.smartart_styles",
            label: "SmartArt Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[
                dropdown(
                    "smartart_design.smartart_styles.change_colors",
                    "Change Colors",
                    "C",
                    fluent("color"),
                    ra::smartart_colors_menu,
                )
                .with(st::diagram)
                .says("Choose which of the theme's colours the diagram is in."),
                new(
                    "smartart_design.smartart_styles.quick_styles",
                    "Quick Styles",
                    "S",
                    Kind::Gallery {
                        columns: &[10, 9, 8, 7, 6, 5, 3],
                        item: 72.,
                    },
                    fluent("paint_brush"),
                    act!(ra::SmartArtStyles),
                )
                .with(st::diagram)
                .says("Choose how the shapes of the diagram are filled, lined and shaded."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("change_colors"), Gallery("quick_styles", 0)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 1)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 2)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 3)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 4)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 5)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 6)]),
                Template(&[Large("change_colors"), Large("quick_styles")]),
            ],
        },
        Group {
            id: "smartart_design.reset",
            label: "Reset",
            keytip: "ZR",
            icon: fluent("arrow_reset"),
            controls: &[
                button(
                    "smartart_design.reset.reset_graphic",
                    "Reset Graphic",
                    "E",
                    fluent("arrow_reset"),
                    act!(ra::DesignSmartArt {
                        design: ra::Design::Reset
                    }),
                )
                .with(st::diagram)
                .says("Take off the diagram all that was done to how it looks."),
                button(
                    "smartart_design.reset.convert_to_shapes",
                    "Convert to Shapes",
                    "T",
                    fluent("shapes"),
                    Run::Missing,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("reset_graphic"),
                Large("convert_to_shapes"),
            ])],
        },
    ],
};
