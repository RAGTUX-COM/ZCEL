//! The Insert tab. Left out: Forms, Icons, 3D Models and Maps (online
//! services).

use zcel_core::chart::{ChartForm, ChartType};

use super::*;

/// The last item of a chart menu: the Insert Chart dialog on `page`.
fn more_charts(label: &'static str, page: ra::ChartPage) -> [MenuItem; 2] {
    [
        MenuItem::separator(),
        MenuItem::action(label, ra::InsertChartOn { page }),
    ]
}

/// A chart menu: the forms of each of `kinds`, a line between them, then
/// `more`.
fn chart_menu(kinds: &[ChartType], more: &'static str) -> Vec<MenuItem> {
    let mut items = Vec::new();
    for (n, kind) in kinds.iter().enumerate() {
        if n > 0 {
            items.push(MenuItem::separator());
        }
        items.extend(ra::form_items(ChartForm::of_type(*kind)));
    }
    items.extend(more_charts(more, ra::ChartPage::Type(kinds[0])));
    items
}

pub const INSERT: Tab = Tab {
    id: "insert",
    label: "Insert",
    keytip: "N",
    context: None,
    steps: steps::INSERT,
    groups: &[
        Group {
            id: "insert.tables",
            label: "Tables",
            keytip: "ZB",
            icon: fluent("table"),
            controls: &[
                split(
                    "insert.tables.pivottable",
                    "PivotTable",
                    "V",
                    zcel("pivot_table"),
                    act!(ra::InsertPivotTable),
                    |_| {
                        vec![
                            MenuItem::action("From Table/Range", ra::InsertPivotTable),
                            ra::missing_item("From External Data Source"),
                            ra::missing_item("From Data Model"),
                        ]
                    },
                )
                .with(st::data_tool)
                .says("Summarise the data around the active cell in a PivotTable."),
                button(
                    "insert.tables.recommended_pivottables",
                    "Recommended PivotTables",
                    "SP",
                    fluent("table_lightning"),
                    act!(ra::RecommendedPivotTables),
                )
                .says("Choose among PivotTables that suit the data."),
                button(
                    "insert.tables.table",
                    "Table",
                    "T",
                    fluent("table"),
                    act!(ra::InsertTable),
                )
                .says("Make the range a table, with headers, filters and a style."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("pivottable"),
                Large("recommended_pivottables"),
                Large("table"),
            ])],
        },
        Group {
            id: "insert.illustrations",
            label: "Illustrations",
            keytip: "ZI",
            icon: fluent("image"),
            controls: &[
                dropdown(
                    "insert.illustrations.pictures",
                    "Pictures",
                    "P",
                    fluent("image"),
                    |_| ra::insert_picture_menu(),
                )
                .says("Put a picture from a file in a cell or over the sheet."),
                dropdown(
                    "insert.illustrations.shapes",
                    "Shapes",
                    "SH",
                    fluent("shapes"),
                    |_| vec![MenuItem::action("Shapes\u{2026}", ra::ShapesGallery)],
                )
                .says("Draw a line, a rectangle, an arrow or another shape."),
                button(
                    "insert.illustrations.smartart",
                    "SmartArt...",
                    "M1",
                    zcel("smartart"),
                    act!(ra::InsertSmartArt),
                )
                .says("Show a list, a process, a cycle or a hierarchy as a diagram."),
                dropdown(
                    "insert.illustrations.screenshot",
                    "Screenshot",
                    "SC",
                    zcel("screenshot"),
                    ra::screenshot_menu,
                )
                .with(st::insert_wordart)
                .says("Put a picture of another window, or of a part of the screen, on the sheet."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("pictures"),
                    Large("shapes"),
                    Stack(3, &[Lab("smartart"), Lab("screenshot")]),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("pictures"),
                        Lab("shapes"),
                        Lab("smartart"),
                        Lab("screenshot"),
                    ],
                )]),
            ],
        },
        Group {
            id: "insert.controls",
            label: "Controls",
            keytip: "ZN",
            icon: fluent("checkbox_checked"),
            controls: &[button(
                "insert.controls.checkbox",
                "Checkbox",
                "CB",
                fluent("checkbox_checked"),
                act!(ra::InsertCheckbox),
            )
            .with(st::data_tool)
            .says("Show TRUE and FALSE in the selected cells as boxes to tick.")],
            launcher: None,
            templates: &[Template(&[Large("checkbox")])],
        },
        Group {
            id: "insert.charts",
            label: "Charts",
            keytip: "ZC",
            icon: fluent("data_bar_vertical"),
            controls: &[
                button(
                    "insert.charts.recommended_charts",
                    "Recommended Charts",
                    "R",
                    fluent("data_trending"),
                    act!(ra::InsertChartDialog),
                )
                .says("Choose a chart for the selection from every kind, each shown with it."),
                dropdown(
                    "insert.charts.column",
                    "Insert Column or Bar Chart",
                    "C1",
                    fluent("data_bar_vertical"),
                    |_| {
                        chart_menu(
                            &[ChartType::Column, ChartType::Bar],
                            "More Column Charts...",
                        )
                    },
                )
                .says("Chart the selection as columns or bars."),
                dropdown(
                    "insert.charts.line",
                    "Insert Line or Area Chart",
                    "N1",
                    fluent("data_line"),
                    |_| chart_menu(&[ChartType::Line, ChartType::Area], "More Line Charts..."),
                )
                .says("Chart the selection as lines or areas."),
                dropdown(
                    "insert.charts.pie",
                    "Insert Pie or Doughnut Chart",
                    "Q",
                    fluent("data_pie"),
                    |_| chart_menu(&[ChartType::Pie], "More Pie Charts..."),
                )
                .says("Chart the selection as the slices of a pie or the rings of a doughnut."),
                dropdown(
                    "insert.charts.hierarchy",
                    "Insert Hierarchy Chart",
                    "HI",
                    fluent("data_treemap"),
                    |_| {
                        chart_menu(
                            &[ChartType::Treemap, ChartType::Sunburst],
                            "More Hierarchy Charts...",
                        )
                    },
                )
                .says("Chart parts of a whole within parts, as rectangles or rings."),
                dropdown(
                    "insert.charts.statistic",
                    "Insert Statistic Chart",
                    "SA",
                    fluent("data_histogram"),
                    |_| {
                        chart_menu(
                            &[ChartType::Histogram, ChartType::BoxWhisker],
                            "More Statistical Charts...",
                        )
                    },
                )
                .says("Chart how the numbers of the selection are spread."),
                dropdown(
                    "insert.charts.scatter",
                    "Insert Scatter (X, Y) or Bubble Chart",
                    "D",
                    fluent("data_scatter"),
                    |_| {
                        let mut items = ra::form_items(ChartForm::of_type(ChartType::Scatter));
                        items.push(MenuItem::separator());
                        items.extend(ra::form_items([ChartForm::Bubble]));
                        items.extend(more_charts(
                            "More Scatter Charts...",
                            ra::ChartPage::Type(ChartType::Scatter),
                        ));
                        items
                    },
                )
                .says("Chart pairs of numbers as points, or bubbles of the size of a third."),
                dropdown(
                    "insert.charts.waterfall",
                    "Insert Waterfall, Funnel, Stock, Surface, or Radar Chart",
                    "I1",
                    fluent("data_waterfall"),
                    |_| {
                        let mut items: Vec<MenuItem> =
                            ra::form_items([ChartForm::Waterfall, ChartForm::Funnel]);
                        items.push(MenuItem::separator());
                        items.extend(ra::form_items(ChartForm::of_type(ChartType::Stock)));
                        items.push(MenuItem::separator());
                        items.extend(ra::form_items(ChartForm::of_type(ChartType::Surface)));
                        items.push(MenuItem::separator());
                        items.extend(ra::form_items(ChartForm::of_type(ChartType::Radar)));
                        items.extend(more_charts(
                            "More Stock Charts...",
                            ra::ChartPage::Type(ChartType::Stock),
                        ));
                        items
                    },
                )
                .says("Chart gains and losses, stages, prices, heights over a grid, or values around a middle."),
                dropdown(
                    "insert.charts.combo",
                    "Insert Combo Chart",
                    "SD",
                    fluent("chart_multiple"),
                    |_| {
                        let mut items = ra::combo_items();
                        items.extend(more_charts(
                            "Create Custom Combo Chart...",
                            ra::ChartPage::Combo,
                        ));
                        items
                    },
                )
                .says("Chart the selection as columns with lines or areas."),
                split(
                    "insert.charts.pivotchart",
                    "PivotChart",
                    "SZ",
                    fluent("data_histogram"),
                    act!(ra::InsertPivotChart),
                    |f| {
                        vec![
                            MenuItem::action("PivotChart", ra::InsertPivotChart),
                            // Away from a PivotTable the command makes one
                            // with its chart; in one it charts that.
                            MenuItem::action("PivotChart & PivotTable", ra::InsertPivotChart)
                                .disabled(
                                    f.has(Context::PivotTable) || f.has(Context::PivotChart),
                                ),
                        ]
                    },
                )
                .says("Chart the PivotTable, or the data around the active cell in a new one."),
            ],
            launcher: Some(
                launcher(
                    "insert.charts.launcher",
                    "Recommended Charts",
                    "K",
                    act!(ra::InsertChartDialog),
                )
                .says("Choose a chart for the selection from every kind, each shown with it."),
            ),
            templates: &[Template(&[
                Large("recommended_charts"),
                Stack(
                    3,
                    &[
                        Ico("column"),
                        Ico("line"),
                        Ico("pie"),
                        Ico("hierarchy"),
                        Ico("statistic"),
                        Ico("scatter"),
                        Ico("waterfall"),
                        Ico("combo"),
                    ],
                ),
                Large("pivotchart"),
            ])],
        },
        Group {
            id: "insert.sparklines",
            label: "Sparklines",
            keytip: "ZK",
            icon: fluent("data_line"),
            controls: &[
                button(
                    "insert.sparklines.line",
                    "Line",
                    "SL",
                    zcel("sparkline_line"),
                    act!(ra::LineSparklines),
                )
                .says("Draw a small line chart in a cell for each row of the selection."),
                button(
                    "insert.sparklines.column",
                    "Column",
                    "SO",
                    zcel("sparkline_column"),
                    act!(ra::ColumnSparklines),
                )
                .says("Draw a small column chart in a cell for each row of the selection."),
                button(
                    "insert.sparklines.win_loss",
                    "Win/Loss",
                    "SW",
                    zcel("sparkline_win_loss"),
                    act!(ra::WinLossSparklines),
                )
                .says("Draw a bar up for each gain and down for each loss, in a cell."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("line"), Large("column"), Large("win_loss")]),
                Template(&[Stack(3, &[Lab("line"), Lab("column"), Lab("win_loss")])]),
            ],
        },
        Group {
            id: "insert.filters",
            label: "Filters",
            keytip: "ZF",
            icon: zcel("slicer"),
            controls: &[
                button(
                    "insert.filters.slicer",
                    "Slicer...",
                    "SF",
                    zcel("slicer"),
                    act!(ra::InsertSlicer),
                )
                .says("Put buttons on the sheet that filter a table or PivotTables."),
                button(
                    "insert.filters.timeline",
                    "Timeline",
                    "ST",
                    fluent("calendar_clock"),
                    act!(ra::InsertTimeline),
                )
                .says("Put a line of dates on the sheet that filters PivotTables by them."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("slicer"), Large("timeline")]),
                Template(&[Stack(3, &[Lab("slicer"), Lab("timeline")])]),
            ],
        },
        Group {
            id: "insert.links",
            label: "Links",
            keytip: "ZL",
            icon: fluent("link"),
            controls: &[split(
                "insert.links.link",
                "Link",
                "I2",
                fluent("link"),
                act!(ra::InsertHyperlink),
                |_| {
                    vec![
                        MenuItem::action("Insert Link\u{2026}", ra::InsertHyperlink),
                        MenuItem::action("Open Link", ra::OpenHyperlink),
                        MenuItem::action("Remove Link", ra::RemoveHyperlink),
                    ]
                },
            )
            .says("Make the cell a link to a page, a file or a place in the workbook.")],
            launcher: None,
            templates: &[Template(&[Large("link")])],
        },
        Group {
            id: "insert.comments",
            label: "Comments",
            keytip: "Z2",
            icon: fluent("comment_add"),
            controls: &[button(
                "insert.comments.comment",
                "Comment",
                "CM",
                fluent("comment_add"),
                act!(ra::NewComment),
            )
            .says("Start a comment thread on the cell.")],
            launcher: None,
            templates: &[Template(&[Large("comment")])],
        },
        Group {
            id: "insert.text",
            label: "Text",
            keytip: "ZT",
            icon: fluent("textbox"),
            controls: &[
                toggle(
                    "insert.text.text_box",
                    "Text Box",
                    "X",
                    fluent("textbox"),
                    act!(ra::DrawTextBox),
                )
                .with(st::drawing_text_box)
                .says("Draw a box to type in, anywhere on the sheet."),
                button(
                    "insert.text.header_footer",
                    "Header & Footer...",
                    "H1",
                    fluent("document_header_footer"),
                    act!(ra::InsertHeaderFooter),
                )
                .with(st::cells_sheet)
                .says("Type what is printed at the top and the bottom of each page."),
                dropdown(
                    "insert.text.wordart",
                    "WordArt",
                    "W",
                    fluent("text_effects"),
                    |_| vec![MenuItem::action("WordArt\u{2026}", ra::InsertWordArt)],
                )
                .with(st::insert_wordart)
                .says("Put letters with a fill, an outline and effects on the sheet."),
                split(
                    "insert.text.signature_line",
                    "Signature Line",
                    "G",
                    fluent("signature"),
                    act!(ra::InsertSignatureLine),
                    ra::signature_menu,
                )
                .with(st::insert_wordart)
                .says("Put in a line to sign on, saying who is asked to sign."),
                button(
                    "insert.text.object",
                    "Object...",
                    "J",
                    fluent("document_add"),
                    Run::Missing,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("text_box"),
                    Large("header_footer"),
                    Large("wordart"),
                    Large("signature_line"),
                    Large("object"),
                ]),
                Template(&[
                    Large("text_box"),
                    Large("header_footer"),
                    Stack(3, &[Lab("wordart"), Lab("signature_line"), Lab("object")]),
                ]),
                Template(&[
                    Large("text_box"),
                    Large("header_footer"),
                    Stack(3, &[Ico("wordart"), Ico("signature_line"), Ico("object")]),
                ]),
            ],
        },
        Group {
            id: "insert.symbols",
            label: "Symbols",
            keytip: "ZS",
            icon: fluent("math_symbols"),
            controls: &[
                split(
                    "insert.symbols.equation",
                    "Equation",
                    "E",
                    fluent("math_formula"),
                    act!(ra::InsertEquation),
                    |_| {
                        vec![
                            MenuItem::action("Insert New Equation", ra::InsertEquation),
                            ra::missing_item("Ink Equation"),
                        ]
                    },
                )
                .says("Put an equation in a text box, typed in linear form."),
                button(
                    "insert.symbols.symbol",
                    "Symbol...",
                    "U",
                    fluent("math_symbols"),
                    act!(ra::InsertSymbol),
                )
                .with(st::always)
                .says("Put in a character that is not on the keyboard."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("equation"), Large("symbol")]),
                Template(&[Stack(2, &[Lab("equation"), Lab("symbol")])]),
            ],
        },
    ],
};
