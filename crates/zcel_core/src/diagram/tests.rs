//! What a made-up diagram costs. How shapes are laid out is checked against
//! Excel's own in `zcel_io`, which reads the files.

use std::time::{Duration, Instant};

use super::definition::{
    Algorithm, Axis, Constraint, Definition, ForEach, Item, LayoutNode, Quantity, Reach, Relation,
    Rule, Select, ShapeRule, Sort, Step, Target, Way,
};
use super::*;
use crate::print::ApproxMeasure;
use crate::shape::ShapeTheme;
use crate::shape::text::TextBody;

const SIZE: (f64, f64) = (4e6, 3e6);

fn point(id: &str, kind: PointKind) -> Point {
    Point {
        id: id.to_owned(),
        kind,
        text: TextBody::default().with_text(id),
    }
}

fn link(from: &str, to: &str, order: u32) -> Link {
    Link {
        from: from.to_owned(),
        to: to.to_owned(),
        order,
        ..Link::default()
    }
}

/// `count` nodes, each under the one its number is given by `parent`;
/// 0 is the diagram.
fn model(count: usize, parent: impl Fn(usize) -> usize) -> Model {
    let mut model = Model::default();
    model.points.push(point("0", PointKind::Doc));
    for n in 1..=count {
        let id = n.to_string();
        model.points.push(point(&id, PointKind::Node));
        let link = link(&parent(n).to_string(), &id, n as u32);
        model.links.push(link);
    }
    model
}

fn way(way: Way) -> Item {
    Item::Algorithm(Algorithm {
        way,
        params: Vec::new(),
    })
}

fn to(axis: Axis) -> Select {
    Select(vec![Step {
        axis,
        sort: Sort::Node,
        ..Step::default()
    }])
}

fn each(name: &str, like: Option<&str>, axis: Axis, items: Vec<Item>) -> Item {
    Item::ForEach(ForEach {
        name: name.to_owned(),
        like: like.map(str::to_owned),
        select: to(axis),
        items,
    })
}

fn node(name: &str, items: Vec<Item>) -> LayoutNode {
    LayoutNode {
        name: name.to_owned(),
        items,
        ..LayoutNode::default()
    }
}

/// A shape with the text of its point.
fn words() -> Vec<Item> {
    vec![
        way(Way::Text),
        Item::Shape(ShapeRule {
            form: Some("rect".to_owned()),
            ..ShapeRule::default()
        }),
        Item::Shows(to(Axis::DescendantOrSelf)),
        Item::Rules(vec![Rule {
            what: Quantity::FirstSize,
            of: Target::default(),
            value: Some(5.),
            factor: None,
        }]),
    ]
}

fn definition(items: Vec<Item>) -> Definition {
    Definition {
        id: "urn:test".to_owned(),
        root: node("all", items),
    }
}

fn row() -> Definition {
    let shape = Item::Node(node("node", words()));
    definition(vec![
        way(Way::Line),
        Item::Constraints(vec![Constraint {
            what: Quantity::Width,
            of: Target {
                reach: Reach::Children,
                name: "node".to_owned(),
                sort: Sort::Node,
            },
            relation: Relation::None,
            from: Some((Quantity::Width, Target::default())),
            value: 0.,
            factor: 1.,
        }]),
        each("nodes", None, Axis::Child, vec![shape]),
    ])
}

/// Lays out in a thread with the little stack a window's has, and says that
/// it took no longer than a person waits.
fn laid(model: Model, definition: Definition) -> Result<Layout, LayoutError> {
    let run = move || {
        let theme = ShapeTheme::default();
        lay_out(&model, &definition, SIZE, &ApproxMeasure, &theme)
    };
    let started = Instant::now();
    let thread = std::thread::Builder::new().stack_size(1 << 20);
    let done = thread.spawn(run).unwrap().join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(30));
    done
}

#[test]
fn a_row_has_its_shapes_side_by_side() {
    let layout = laid(model(3, |_| 0), row()).unwrap();
    assert_eq!(layout.drawn.len(), 3);
    let places: Vec<[f64; 4]> = layout
        .drawn
        .iter()
        .map(|n| layout.shapes[*n].place)
        .collect();
    for pair in places.windows(2) {
        assert!(pair[0][0] + pair[0][2] <= pair[1][0] + 1., "{places:?}");
        assert!((pair[0][2] - pair[1][2]).abs() < 1.);
    }
    let last = places[2];
    assert!(places[0][0] >= -1. && last[0] + last[2] <= SIZE.0 + 1.);
}

#[test]
fn connections_in_a_circle_end() {
    let mut round = model(3, |n| n - 1);
    round.links.push(link("3", "1", 0));
    round.links.push(link("3", "3", 1));
    round.links.push(link("2", "0", 1));
    let outline = round.outline();
    assert_eq!(
        outline
            .iter()
            .map(|e| (e.level, &*e.text))
            .collect::<Vec<_>>(),
        [(0, "1"), (1, "2"), (2, "3")]
    );
    assert!(laid(round, row()).is_ok());
    // One only the circle leads to is not in the diagram.
    let mut apart = model(1, |_| 0);
    apart.points.push(point("a", PointKind::Node));
    apart.links.push(link("a", "a", 0));
    assert_eq!(apart.outline().len(), 1);
}

#[test]
fn a_diagram_without_its_own_point_is_refused() {
    assert_eq!(laid(Model::default(), row()), Err(LayoutError::Empty));
    assert!(Model::default().outline().is_empty());
}

#[test]
fn many_points_are_refused_and_as_many_as_may_be_are_laid_out() {
    let many = model(100_000, |_| 0);
    assert_eq!(many.outline().len(), 100_000);
    assert_eq!(laid(many, row()), Err(LayoutError::TooLarge));
    assert!(laid(model(MOST_POINTS - 1, |_| 0), row()).is_ok());
}

#[test]
fn a_chain_of_nodes_takes_no_stack() {
    let deep = model(50_000, |n| n - 1);
    assert_eq!(deep.outline().last().unwrap().level, 49_999);
    assert!(laid(deep, row()).is_err());
    // Its words are all in one shape.
    assert!(laid(model(900, |n| n - 1), row()).is_ok());
}

#[test]
fn a_loop_that_runs_itself_ends() {
    // For ever, on the same point.
    let mut items = words();
    items.push(each("again", Some("nodes"), Axis::Itself, Vec::new()));
    let own = definition(vec![each(
        "nodes",
        None,
        Axis::DescendantOrSelf,
        vec![Item::Node(node("node", items))],
    )]);
    assert_eq!(laid(model(5, |_| 0), own), Err(LayoutError::TooLarge));
    // With no shape made on the way.
    let bare = definition(vec![each(
        "nodes",
        None,
        Axis::DescendantOrSelf,
        vec![each(
            "again",
            Some("nodes"),
            Axis::DescendantOrSelf,
            Vec::new(),
        )],
    )]);
    assert_eq!(laid(model(5, |_| 0), bare), Err(LayoutError::TooLarge));
}

#[test]
fn loops_in_loops_are_given_up() {
    // As many shapes as points, to the sixteenth power.
    let mut items = vec![Item::Node(node("node", words()))];
    for n in 0..8 {
        items = vec![each(&n.to_string(), None, Axis::AncestorOrSelf, items)];
        let around = format!("in {n}");
        items = vec![each(&around, None, Axis::DescendantOrSelf, items)];
    }
    let done = laid(model(100, |n| n / 2), definition(items));
    assert_eq!(done, Err(LayoutError::TooLarge));
}

#[test]
fn numbers_past_all_bounds_make_places_that_are_numbers() {
    let constraint = |what, factor| Constraint {
        what,
        of: Target {
            reach: Reach::Descendants,
            ..Target::default()
        },
        relation: Relation::None,
        from: Some((Quantity::Width, Target::default())),
        value: 0.,
        factor,
    };
    for factor in [1e300, -1e300, 0., f64::MIN_POSITIVE] {
        for alone in [
            Way::Line,
            Way::Snake,
            Way::Cycle,
            Way::Composite,
            Way::Pyramid,
        ] {
            let shape = Item::Node(node("node", words()));
            let definition = definition(vec![
                way(alone),
                Item::Constraints(vec![
                    constraint(Quantity::Width, factor),
                    constraint(Quantity::Height, factor),
                    constraint(Quantity::Space, factor),
                    constraint(Quantity::Left, factor),
                    constraint(Quantity::FirstSize, factor),
                    constraint(Quantity::LeftMargin, factor),
                ]),
                each("nodes", None, Axis::Child, vec![shape]),
            ]);
            let Ok(layout) = laid(model(4, |_| 0), definition) else {
                continue;
            };
            for shape in &layout.shapes {
                let place = shape.place;
                assert!(
                    place.iter().all(|v| v.is_finite()),
                    "{alone:?} {factor}: {place:?}"
                );
            }
        }
    }
}

#[test]
fn levels_are_no_deeper_than_the_line_before_lets_them() {
    let line = |level| Entry {
        level,
        ..Entry::default()
    };
    let levels = levelled(vec![line(3), line(3), line(9), line(0), line(2)]);
    let levels: Vec<usize> = levels.iter().map(|e| e.level).collect();
    assert_eq!(levels, [0, 1, 2, 0, 1]);
}

#[test]
fn lines_typed_over_an_outline_are_the_points_they_were() {
    let old: Outline = ["a", "b", "c", "d"]
        .into_iter()
        .map(|text| Entry {
            id: Some(text.to_uppercase()),
            level: 0,
            text: text.to_owned(),
            assistant: text == "c",
        })
        .collect();
    let ids = |lines: &[&str]| -> Vec<String> {
        let lines: Vec<(usize, String)> = lines.iter().map(|l| (0, (*l).to_owned())).collect();
        let made = matched(&old, &lines).into_iter();
        made.map(|e| e.id.unwrap_or_else(|| "new".to_owned()))
            .collect()
    };
    assert_eq!(ids(&["a", "b", "c", "d"]), ["A", "B", "C", "D"]);
    assert_eq!(ids(&["a", "x", "c", "d"]), ["A", "B", "C", "D"]);
    assert_eq!(ids(&["a", "b", "x", "c", "d"]), ["A", "B", "new", "C", "D"]);
    assert_eq!(ids(&["a", "d"]), ["A", "D"]);
    assert_eq!(ids(&["c"]), ["C"]);
    assert_eq!(ids(&["x", "y", "d", "z"]), ["A", "B", "D", "new"]);
    assert_eq!(ids(&[]), [""; 0]);
    assert!(matched(&old, &[(3, "c".to_owned())])[0].assistant);
    // As many as there may be, none like another.
    let many: Vec<(usize, String)> = (0..100_000).map(|n| (0, n.to_string())).collect();
    let more = matched(&Vec::new(), &many);
    assert_eq!(matched(&more, &many[1..]).len(), 99_999);
}

/// `name`'s shape for each node of `nodes`, in a frame laid out by `alone`.
fn framed(alone: Item, items: Vec<Item>) -> Definition {
    let shape = Item::Node(node("node", items));
    definition(vec![alone, each("nodes", None, Axis::Child, vec![shape])])
}

#[test]
fn a_way_a_tree_stands_that_is_no_way_is_the_usual() {
    for said in ["", "\u{fffd}", "t\u{fffd}", "l", "\u{fffd}L"] {
        let under = LayoutNode {
            items: vec![
                way(Way::HierarchyChildren),
                each(
                    "under",
                    None,
                    Axis::Child,
                    vec![Item::Node(node("box", words()))],
                ),
            ],
            ..node("below", Vec::new())
        };
        let definition = framed(
            way(Way::HierarchyChildren),
            vec![
                Item::Algorithm(Algorithm {
                    way: Way::HierarchyRoot,
                    params: vec![("hierAlign".to_owned(), said.to_owned())],
                }),
                Item::Node(node("top", words())),
                Item::Node(under),
            ],
        );
        assert!(
            laid(model(6, |n| (n - 1) / 2), definition).is_ok(),
            "{said:?}"
        );
    }
}

#[test]
fn long_lists_for_many_shapes_are_given_up() {
    // Read once from the file, they would be held for each shape.
    let settings = (0..300_000).map(|n| (n.to_string(), String::new()));
    let constraint = Constraint {
        what: Quantity::Width,
        of: Target::default(),
        relation: Relation::None,
        from: None,
        value: 1.,
        factor: 1.,
    };
    let rule = Rule {
        what: Quantity::Width,
        of: Target::default(),
        value: None,
        factor: None,
    };
    for list in [
        Item::Settings(settings.collect()),
        Item::Constraints(vec![constraint; 300_000]),
        Item::Rules(vec![rule; 300_000]),
    ] {
        let definition = framed(way(Way::Line), vec![list]);
        let done = laid(model(900, |_| 0), definition);
        assert_eq!(done, Err(LayoutError::TooLarge));
    }
}

#[test]
fn a_long_name_is_not_held_for_each_shape() {
    let mut long = model(900, |_| 0);
    let shape = Item::Node(node(&"n".repeat(4 << 20), words()));
    let named = definition(vec![
        way(Way::Line),
        each("nodes", None, Axis::Child, vec![shape]),
    ]);
    assert_eq!(laid(long.clone(), named), Err(LayoutError::TooLarge));
    // Nor the id of a point that many shapes are for.
    long.points[0].id = "i".repeat(4 << 20);
    long.links
        .iter_mut()
        .for_each(|l| l.from = long.points[0].id.clone());
    let mut items = vec![Item::Node(node("node", Vec::new()))];
    items = vec![each(
        "nodes",
        None,
        Axis::Child,
        vec![Item::ForEach(ForEach {
            name: "top".to_owned(),
            like: None,
            select: Select(vec![Step {
                axis: Axis::Root,
                ..Step::default()
            }]),
            items,
        })],
    )];
    assert_eq!(laid(long, definition(items)), Err(LayoutError::TooLarge));
}

#[test]
fn going_from_sibling_to_sibling_is_counted() {
    // Each step looks at all the siblings and finds none.
    let last = Step {
        axis: Axis::NextSiblings,
        sort: Sort::Doc,
        ..Step::default()
    };
    let test = definition::Test {
        select: Select(vec![last]),
        function: definition::Function::Count,
        setting: String::new(),
        compare: definition::Compare::Greater,
        value: "0".to_owned(),
    };
    let cases = vec![(Some(test), Vec::new()); 3_000];
    let definition = framed(way(Way::Line), vec![Item::Choose(cases)]);
    assert_eq!(
        laid(model(999, |_| 0), definition),
        Err(LayoutError::TooLarge)
    );
    // Ways that go on when nothing is left to go from.
    let nowhere = Select(vec![last; 1_000_000]);
    let shows = vec![Item::Shows(nowhere); 4];
    let definition = framed(way(Way::Line), shows);
    assert_eq!(
        laid(model(999, |_| 0), definition),
        Err(LayoutError::TooLarge)
    );
}

#[test]
fn a_point_shown_over_and_over_is_shown_once() {
    let step = |axis| Step {
        axis,
        ..Step::default()
    };
    let again = [Axis::DescendantOrSelf, Axis::Root, Axis::Child];
    let again = again.map(step).to_vec();
    let mut items = words();
    items[2] = Item::Shows(Select(again));
    let layout = laid(model(3, |_| 0), definition(items)).unwrap();
    let text = layout.shapes[0].text.as_ref().unwrap();
    let points: std::collections::HashSet<usize> =
        text.paragraphs.iter().map(|p| p.point).collect();
    assert_eq!(points.len(), text.paragraphs.len());
}

#[test]
fn very_long_text_is_given_up() {
    let mut long = model(900, |_| 0);
    for point in &mut long.points {
        point.text = TextBody::default().with_text(&"word ".repeat(20_000));
    }
    assert_eq!(laid(long, row()), Err(LayoutError::TooLarge));
}

#[test]
fn margins_of_text_past_all_bounds_are_numbers() {
    for factor in [1e300, 1e15] {
        let mut items = words();
        let margin = |what| Constraint {
            what,
            of: Target::default(),
            relation: Relation::None,
            from: Some((Quantity::FirstSize, Target::default())),
            value: 0.,
            factor,
        };
        items.push(Item::Constraints(vec![
            margin(Quantity::LeftMargin),
            margin(Quantity::RightMargin),
            margin(Quantity::TopMargin),
            margin(Quantity::BottomMargin),
        ]));
        let layout = laid(model(2, |_| 0), framed(way(Way::Line), items)).unwrap();
        let texts = layout.shapes.iter().filter_map(|s| s.text.as_ref());
        for text in texts {
            assert!(text.margins.iter().all(|m| *m < 1e9), "{:?}", text.margins);
        }
    }
}
