//! A layout definition part (`dgm:layoutDef`).

use std::collections::HashSet;

use zcel_core::diagram::definition::{
    Algorithm, Axis, Compare, Constraint, Definition, ForEach, Function, Item, LayoutNode,
    Quantity, Reach, Relation, Rule, Select, ShapeRule, Sort, Step, Target, Test, Way,
};

use crate::charts::Node;

/// The definition `xml` has. Its nesting is no deeper than XML is read.
pub(super) fn read(xml: &str) -> Option<Definition> {
    let root = Node::parse(xml)?;
    let root = root.child("layoutDef")?;
    Some(Definition {
        id: root.attr("uniqueId").unwrap_or_default().to_owned(),
        root: layout_node(root.child("layoutNode")?),
    })
}

/// The names of the shapes of the layout definition `xml` that are places
/// for a picture.
pub(super) fn picture_places(xml: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(root) = Node::parse(xml) else {
        return out;
    };
    // Each node with the name of the shape it is about.
    let mut left = vec![(&root, "")];
    while let Some((node, about)) = left.pop() {
        let about = match node.name.as_str() {
            "layoutNode" => node.attr("name").unwrap_or_default(),
            _ => about,
        };
        if node.name == "shape" && node.attr("blipPhldr").is_some_and(is_true) {
            out.insert(about.to_owned());
        }
        left.extend(node.children.iter().map(|child| (child, about)));
    }
    out
}

fn number(node: &Node, key: &str) -> Option<f64> {
    node.attr(key)?.trim().parse().ok()
}

fn finite(node: &Node, key: &str) -> Option<f64> {
    number(node, key).filter(|v| v.is_finite())
}

fn is_true(value: &str) -> bool {
    matches!(value, "1" | "true" | "on")
}

fn layout_node(node: &Node) -> LayoutNode {
    LayoutNode {
        name: node.attr("name").unwrap_or_default().to_owned(),
        style: node
            .attr("styleLbl")
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        backwards: node.attr("chOrder") == Some("t"),
        items: items(node),
    }
}

fn items(node: &Node) -> Vec<Item> {
    node.children.iter().filter_map(item).collect()
}

fn item(node: &Node) -> Option<Item> {
    Some(match node.name.as_str() {
        "layoutNode" => Item::Node(layout_node(node)),
        "forEach" => Item::ForEach(ForEach {
            name: node.attr("name").unwrap_or_default().to_owned(),
            like: node
                .attr("ref")
                .filter(|r| !r.is_empty())
                .map(str::to_owned),
            select: select(node),
            items: items(node),
        }),
        "choose" => {
            let cases = node.children.iter().filter_map(|case| match &*case.name {
                "if" => Some((Some(test(case)), items(case))),
                "else" => Some((None, items(case))),
                _ => None,
            });
            Item::Choose(cases.collect())
        }
        "alg" => Item::Algorithm(Algorithm {
            way: way(node.attr("type").unwrap_or_default()),
            params: node
                .all("param")
                .filter_map(|p| Some((p.attr("type")?.to_owned(), p.attr("val")?.to_owned())))
                .collect(),
        }),
        "shape" => Item::Shape(shape(node)),
        "presOf" => Item::Shows(select(node)),
        "constrLst" => Item::Constraints(node.all("constr").filter_map(constraint).collect()),
        "ruleLst" => Item::Rules(node.all("rule").filter_map(rule).collect()),
        "varLst" => Item::Settings(settings(node)),
        _ => return None,
    })
}

/// The settings a list has: each with what the standard has for one that
/// says nothing.
pub(super) fn settings(list: &Node) -> Vec<(String, String)> {
    let of = |node: &Node| {
        let usual = match node.name.as_str() {
            "dir" => "norm",
            "hierBranch" => "std",
            "chMax" | "chPref" => "-1",
            _ => "0",
        };
        let value = node.attr("val").unwrap_or(usual);
        (node.name.clone(), value.to_owned())
    };
    list.children.iter().map(of).collect()
}

fn way(name: &str) -> Way {
    match name {
        "lin" => Way::Line,
        "snake" => Way::Snake,
        "cycle" => Way::Cycle,
        "hierRoot" => Way::HierarchyRoot,
        "hierChild" => Way::HierarchyChildren,
        "pyra" => Way::Pyramid,
        "conn" => Way::Connector,
        "sp" => Way::Space,
        "tx" => Way::Text,
        _ => Way::Composite,
    }
}

/// The steps of a way: lists side by side, the last of a short one going
/// on for the rest.
fn select(node: &Node) -> Select {
    let words = |key: &str| -> Vec<&str> {
        let words = node.attr(key).unwrap_or_default().split_whitespace();
        words.collect()
    };
    let (axes, sorts) = (words("axis"), words("ptType"));
    let (starts, counts, everies) = (words("st"), words("cnt"), words("step"));
    let hides = words("hideLastTrans");
    let steps = axes.iter().enumerate().map(|(n, axis)| {
        let whole = |list: &[&str]| list.get(n).and_then(|v| v.parse::<i32>().ok());
        Step {
            axis: Axis::from_name(axis),
            sort: sorts.get(n).map_or(Sort::All, |s| Sort::from_name(s)),
            start: whole(&starts).unwrap_or(1),
            count: whole(&counts).unwrap_or(0).max(0) as u32,
            every: whole(&everies).unwrap_or(1),
            hide_last: hides.get(n).is_none_or(|h| is_true(h)),
        }
    });
    let steps = steps.filter(|s| s.axis != Axis::None);
    Select(steps.collect())
}

fn test(node: &Node) -> Test {
    Test {
        select: select(node),
        function: match node.attr("func").unwrap_or_default() {
            "pos" => Function::Position,
            "revPos" => Function::PositionFromEnd,
            "posEven" => Function::IsEven,
            "posOdd" => Function::IsOdd,
            "var" => Function::Setting,
            "depth" => Function::Depth,
            "maxDepth" => Function::MostDepth,
            _ => Function::Count,
        },
        setting: node.attr("arg").unwrap_or_default().to_owned(),
        compare: match node.attr("op").unwrap_or_default() {
            "neq" => Compare::NotEqual,
            "gt" => Compare::Greater,
            "lt" => Compare::Less,
            "gte" => Compare::AtLeast,
            "lte" => Compare::AtMost,
            _ => Compare::Equal,
        },
        value: node.attr("val").unwrap_or_default().to_owned(),
    }
}

fn shape(node: &Node) -> ShapeRule {
    let adjusts = node.child("adjLst").into_iter().flat_map(|l| l.all("adj"));
    ShapeRule {
        form: node
            .attr("type")
            .filter(|t| !matches!(*t, "" | "none"))
            .map(str::to_owned),
        adjusts: adjusts
            .filter_map(|a| Some((a.attr("idx")?.parse().ok()?, finite(a, "val")?)))
            .collect(),
        turn: finite(node, "rot").unwrap_or(0.),
        raise: finite(node, "zOrderOff").unwrap_or(0.) as i32,
        hidden: node.attr("hideGeom").is_some_and(is_true),
    }
}

fn target(node: &Node, reach: &str, name: &str, sort: &str) -> Target {
    Target {
        reach: match node.attr(reach) {
            Some("ch") => Reach::Children,
            Some("des") => Reach::Descendants,
            _ => Reach::Itself,
        },
        name: node.attr(name).unwrap_or_default().to_owned(),
        sort: node.attr(sort).map_or(Sort::All, Sort::from_name),
    }
}

fn constraint(node: &Node) -> Option<Constraint> {
    let from = node
        .attr("refType")
        .filter(|t| *t != "none")
        .and_then(Quantity::from_name);
    // One about a number that is not known would be taken for none.
    if from.is_none() && node.attr("refType").is_some_and(|t| t != "none") {
        return None;
    }
    Some(Constraint {
        what: Quantity::from_name(node.attr("type")?)?,
        of: target(node, "for", "forName", "ptType"),
        relation: match node.attr("op") {
            Some("equ") => Relation::Equal,
            Some("gte") => Relation::AtLeast,
            Some("lte") => Relation::AtMost,
            _ => Relation::None,
        },
        from: from.map(|what| (what, target(node, "refFor", "refForName", "refPtType"))),
        value: finite(node, "val").unwrap_or(0.),
        factor: finite(node, "fact").unwrap_or(1.),
    })
}

fn rule(node: &Node) -> Option<Rule> {
    Some(Rule {
        what: Quantity::from_name(node.attr("type")?)?,
        of: target(node, "for", "forName", "ptType"),
        value: match node.attr("val") {
            Some("INF") => Some(f64::INFINITY),
            _ => finite(node, "val"),
        },
        factor: finite(node, "fact"),
    })
}
