//! From the points of a diagram to the shapes its layout makes for them:
//! the definition gone through once for the diagram, its loops run and its
//! cases chosen.

use std::collections::{HashMap, HashSet};

use super::definition::{
    Algorithm, Axis, Compare, Constraint, Definition, ForEach, Function, Item, LayoutNode, Rule,
    Select, ShapeRule, Sort, Step, Test,
};
use super::place::{LayoutError, MOST_POINTS};
use super::{Model, PointKind, Tree};

/// How deep loops, cases and shapes may stand in one another. A level of a
/// hierarchy takes five or six.
const DEEPEST: usize = 160;
/// How many points all the ways through a diagram may come to.
const MOST_STEPS: usize = 4_000_000;
/// How many points all the shapes may show, each written out for each.
const MOST_SHOWN: usize = 200_000;
/// The longest name of a shape or id of a point, which every shape made
/// for it has of its own.
const LONGEST_NAME: usize = 1_000;

/// A point of the diagram a shape can be made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum At {
    /// By its place in the tree.
    Node(usize),
    /// What leads to that node.
    Par(usize),
    /// What leads on from it.
    Sib(usize),
}

impl At {
    pub fn branch(self) -> usize {
        match self {
            Self::Node(n) | Self::Par(n) | Self::Sib(n) => n,
        }
    }
}

/// A shape or a frame made for a point.
pub(super) struct Made<'a> {
    pub node: &'a LayoutNode,
    pub at: At,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub algorithm: Option<&'a Algorithm>,
    pub shape: Option<&'a ShapeRule>,
    pub constraints: Vec<&'a Constraint>,
    pub rules: Vec<&'a Rule>,
    /// The nodes whose text it shows, in order; `None` when nothing says.
    pub shows: Option<Vec<At>>,
    settings: Vec<(&'a str, &'a str)>,
}

pub(super) struct Walk<'a> {
    pub model: &'a Model,
    pub tree: Tree,
    loops: HashMap<&'a str, &'a ForEach>,
    pub made: Vec<Made<'a>>,
    steps: usize,
    shown: usize,
}

type Done = Result<(), LayoutError>;

impl<'a> Walk<'a> {
    pub fn run(model: &'a Model, definition: &'a Definition) -> Result<Self, LayoutError> {
        let tree = model.tree().ok_or(LayoutError::Empty)?;
        if tree.branches.len() > MOST_POINTS {
            return Err(LayoutError::TooLarge);
        }
        let ids = tree
            .branches
            .iter()
            .flat_map(|b| [Some(b.point), b.par, b.sib]);
        if ids
            .flatten()
            .any(|n| model.points[n].id.len() > LONGEST_NAME)
        {
            return Err(LayoutError::TooLarge);
        }
        let mut loops = HashMap::new();
        let mut open: Vec<&Item> = definition.root.items.iter().collect();
        while let Some(item) = open.pop() {
            match item {
                Item::Node(node) => open.extend(&node.items),
                Item::ForEach(each) => {
                    loops.insert(each.name.as_str(), each);
                    open.extend(&each.items);
                }
                Item::Choose(cases) => open.extend(cases.iter().flat_map(|(_, items)| items)),
                _ => {}
            }
        }
        let mut walk = Self {
            model,
            tree,
            loops,
            made: Vec::new(),
            steps: 0,
            shown: 0,
        };
        walk.node(&definition.root, At::Node(0), None, 0)?;
        Ok(walk)
    }

    fn count(&mut self, steps: usize) -> Done {
        self.steps += steps;
        match self.steps > MOST_STEPS {
            true => Err(LayoutError::TooLarge),
            false => Ok(()),
        }
    }

    fn node(&mut self, node: &'a LayoutNode, at: At, parent: Option<usize>, depth: usize) -> Done {
        let is_long = |name: Option<&String>| name.is_some_and(|n| n.len() > LONGEST_NAME);
        if self.made.len() >= MOST_POINTS * 8
            || is_long(Some(&node.name))
            || is_long(node.style.as_ref())
        {
            return Err(LayoutError::TooLarge);
        }
        let new = self.made.len();
        self.made.push(Made {
            node,
            at,
            parent,
            children: Vec::new(),
            algorithm: None,
            shape: None,
            constraints: Vec::new(),
            rules: Vec::new(),
            shows: None,
            settings: Vec::new(),
        });
        if let Some(parent) = parent {
            self.made[parent].children.push(new);
        }
        // A setting may be told after a case that asks for it.
        for item in &node.items {
            if let Item::Settings(list) = item {
                self.count(list.iter().map(|(k, v)| 1 + (k.len() + v.len()) / 16).sum())?;
                let list = list.iter().map(|(k, v)| (k.as_str(), v.as_str()));
                self.made[new].settings.extend(list);
            }
        }
        self.items(&node.items, at, new, depth + 1)
    }

    fn items(&mut self, items: &'a [Item], at: At, of: usize, depth: usize) -> Done {
        if depth > DEEPEST {
            return Err(LayoutError::TooLarge);
        }
        self.count(items.len() + 1)?;
        for item in items {
            // What a shape has of its own is held, or gone through, for each.
            self.count(match item {
                Item::Constraints(list) => list.len(),
                Item::Rules(list) => list.len(),
                Item::Algorithm(a) => a.params.iter().map(|p| p.0.len() + p.1.len()).sum(),
                Item::Shape(shape) => {
                    shape.adjusts.len() + shape.form.as_ref().map_or(0, String::len)
                }
                _ => 0,
            })?;
            match item {
                Item::Node(node) => self.node(node, at, Some(of), depth)?,
                Item::ForEach(each) => {
                    let each = match &each.like {
                        Some(name) => match self.loops.get(name.as_str()) {
                            Some(found) => *found,
                            None => continue,
                        },
                        None => each,
                    };
                    for at in self.select(at, &each.select)? {
                        self.items(&each.items, at, of, depth + 1)?;
                    }
                }
                Item::Choose(cases) => {
                    for (test, items) in cases {
                        let holds = match test {
                            Some(test) => self.holds(test, at, of)?,
                            None => true,
                        };
                        if holds {
                            self.items(items, at, of, depth + 1)?;
                            break;
                        }
                    }
                }
                Item::Algorithm(algorithm) => self.made[of].algorithm = Some(algorithm),
                Item::Shape(shape) => self.made[of].shape = Some(shape),
                Item::Shows(select) => {
                    let mut shown = match select.0.is_empty() {
                        true => Vec::new(),
                        false => self.select(at, select)?,
                    };
                    // One that several ways lead to is shown once.
                    let mut seen = HashSet::new();
                    shown.retain(|at| seen.insert(*at));
                    self.shown += shown.len();
                    if self.shown > MOST_SHOWN {
                        return Err(LayoutError::TooLarge);
                    }
                    self.made[of].shows = Some(shown);
                }
                Item::Constraints(list) => self.made[of].constraints.extend(list),
                Item::Rules(list) => self.made[of].rules.extend(list),
                Item::Settings(_) => {}
            }
        }
        Ok(())
    }

    /// What a setting is for the shape `of`: as the diagram's data has it,
    /// or the definition, for that shape or the nearest it is in.
    fn setting(&mut self, name: &str, of: usize) -> Result<String, LayoutError> {
        let mut at = Some(of);
        while let Some(n) = at {
            let held = self.made[n].settings.len();
            let model = self.model;
            let made = &self.made[n];
            let key = (made.node.name.clone(), self.id_of(made.at).to_owned());
            let own = model.settings.get(&key).into_iter().flatten();
            let own = own.map(|(k, v)| (k.as_str(), v.as_str()));
            let count = 1 + held + own.clone().count();
            let mut all = own.chain(made.settings.iter().copied());
            if let Some((_, value)) = all.find(|(key, _)| *key == name) {
                let value = value.to_owned();
                self.count(value.len() / 16)?;
                return Ok(value);
            }
            at = made.parent;
            self.count(count)?;
        }
        let usual = match name {
            "dir" => "norm",
            "hierBranch" => "std",
            "animOne" => "one",
            "animLvl" => "none",
            "resizeHandles" => "rel",
            "orgChart" | "bulletEnabled" => "0",
            _ => "-1",
        };
        Ok(usual.to_owned())
    }

    fn holds(&mut self, test: &Test, at: At, of: usize) -> Result<bool, LayoutError> {
        self.count((test.setting.len() + test.value.len()) / 16)?;
        if test.function == Function::Setting {
            // A flag is written in either of two ways.
            let plain = |v: &str| match v {
                "true" => "1".to_owned(),
                "false" => "0".to_owned(),
                v => v.to_owned(),
            };
            let has = plain(&self.setting(&test.setting, of)?);
            let wants = plain(&test.value);
            return Ok(match (has.parse::<i64>(), wants.parse::<i64>()) {
                (Ok(a), Ok(b)) => compare(a, b, test.compare),
                _ => (has == wants) == (test.compare != Compare::NotEqual),
            });
        }
        let found = match test.select.0.is_empty() {
            true => vec![at],
            false => self.select(at, &test.select)?,
        };
        let first = found.first().copied();
        let siblings = |walk: &Self, at: At| {
            let branch = &walk.tree.branches[at.branch()];
            let all = walk.tree.branches[branch.parent].children.len();
            (branch.index + 1, all)
        };
        let has = match test.function {
            Function::Count => found.len() as i64,
            Function::Position => first.map_or(0, |a| siblings(self, a).0 as i64),
            Function::PositionFromEnd => first.map_or(0, |a| {
                let (n, all) = siblings(self, a);
                (all + 1).saturating_sub(n) as i64
            }),
            Function::IsEven => first.map_or(0, |a| i64::from(siblings(self, a).0 % 2 == 0)),
            Function::IsOdd => first.map_or(0, |a| i64::from(siblings(self, a).0 % 2 == 1)),
            Function::Depth => first.map_or(0, |a| self.depth(a) as i64),
            Function::MostDepth => {
                let most = found.iter().map(|a| self.depth(*a)).max().unwrap_or(0);
                let rooted = test.select.0.first().is_some_and(|s| s.axis == Axis::Root);
                let from = if rooted { 0 } else { self.depth(at) };
                most.saturating_sub(from) as i64
            }
            Function::Setting => 0,
        };
        let wants = match &*test.value {
            "true" => 1,
            "false" => 0,
            value => value.parse().unwrap_or(0),
        };
        Ok(compare(has, wants, test.compare))
    }

    pub fn depth(&self, at: At) -> usize {
        self.tree.branches[at.branch()].depth
    }

    pub fn kind(&self, at: At) -> PointKind {
        match at {
            At::Node(n) => self.model.points[self.tree.branches[n].point].kind,
            At::Par(_) => PointKind::ParTrans,
            At::Sib(_) => PointKind::SibTrans,
        }
    }

    /// The point of the data `at` is; a way between nodes may have none.
    pub fn point(&self, at: At) -> Option<usize> {
        let branch = &self.tree.branches[at.branch()];
        match at {
            At::Node(_) => Some(branch.point),
            At::Par(_) => branch.par,
            At::Sib(_) => branch.sib,
        }
    }

    pub fn id_of(&self, at: At) -> &str {
        self.point(at).map_or("", |p| &self.model.points[p].id)
    }

    pub fn is_of(&self, at: At, sort: Sort) -> bool {
        let kind = self.kind(at);
        match sort {
            Sort::All => true,
            Sort::Doc => kind == PointKind::Doc,
            Sort::Node => kind.is_node(),
            Sort::Normal => kind == PointKind::Node,
            Sort::NotNormal => kind != PointKind::Node,
            Sort::Assistant => kind == PointKind::Assistant,
            Sort::ParTrans => kind == PointKind::ParTrans,
            Sort::SibTrans => kind == PointKind::SibTrans,
            Sort::Pres => false,
        }
    }

    pub fn select(&mut self, from: At, select: &Select) -> Result<Vec<At>, LayoutError> {
        let mut now = vec![from];
        for step in &select.0 {
            if now.is_empty() {
                break;
            }
            let mut next = Vec::new();
            for at in now {
                // What is looked at beside it to find those it leads to.
                if matches!(
                    step.axis,
                    Axis::NextSiblings | Axis::Following | Axis::PreviousSiblings | Axis::Preceding
                ) {
                    let branches = &self.tree.branches;
                    let beside = &branches[branches[at.branch()].parent].children;
                    self.count(beside.len() / 8)?;
                }
                let found = self.along(at, step);
                self.count(found.len() + 1)?;
                let mut found = found;
                found.retain(|a| self.is_of(*a, step.sort));
                take(&mut found, step);
                next.append(&mut found);
            }
            now = next;
        }
        Ok(now)
    }

    /// The children of a branch with the ways to them and between them.
    fn children(&self, of: usize, step: &Step, out: &mut Vec<At>) {
        let children = &self.tree.branches[of].children;
        for (n, &child) in children.iter().enumerate() {
            out.push(At::Par(child));
            out.push(At::Node(child));
            if n + 1 < children.len() || !step.hide_last {
                out.push(At::Sib(child));
            }
        }
    }

    fn along(&self, at: At, step: &Step) -> Vec<At> {
        let branches = &self.tree.branches;
        let mut out = Vec::new();
        let here = at.branch();
        let is_node = matches!(at, At::Node(_));
        match step.axis {
            Axis::None => {}
            Axis::Itself => out.push(at),
            Axis::Root => out.push(At::Node(0)),
            Axis::Child if is_node => self.children(here, step, &mut out),
            Axis::Descendant | Axis::DescendantOrSelf => {
                if step.axis == Axis::DescendantOrSelf {
                    out.push(at);
                }
                if !is_node {
                    return out;
                }
                for n in self.tree.down(here) {
                    out.push(At::Par(n));
                    out.push(At::Node(n));
                    let last = branches[n].index + 1 == branches[branches[n].parent].children.len();
                    if !last || !step.hide_last {
                        out.push(At::Sib(n));
                    }
                }
            }
            Axis::Parent if here != 0 => out.push(At::Node(branches[here].parent)),
            Axis::Ancestor | Axis::AncestorOrSelf => {
                if step.axis == Axis::AncestorOrSelf {
                    out.push(at);
                }
                let mut n = here;
                while n != 0 {
                    n = branches[n].parent;
                    out.push(At::Node(n));
                }
            }
            Axis::NextSiblings | Axis::Following | Axis::PreviousSiblings | Axis::Preceding
                if here != 0 =>
            {
                let mut all = Vec::new();
                self.children(branches[here].parent, step, &mut all);
                let Some(place) = all.iter().position(|a| *a == at) else {
                    return out;
                };
                match step.axis {
                    Axis::NextSiblings | Axis::Following => out.extend(&all[place + 1..]),
                    _ => out.extend(&all[..place]),
                }
            }
            _ => {}
        }
        out
    }
}

/// Leaves of `found` those a step begins with, counts and leaps to.
fn take(found: &mut Vec<At>, step: &Step) {
    if step.start < 0 {
        // From the last one back.
        found.reverse();
    }
    let skip = (step.start.unsigned_abs() as usize).max(1) - 1;
    let count = match step.count {
        0 => usize::MAX,
        n => n as usize,
    };
    let every = (step.every.unsigned_abs() as usize).max(1);
    let kept: Vec<At> = found.iter().copied().skip(skip).step_by(every).collect();
    found.clear();
    found.extend(kept.into_iter().take(count));
}

fn compare(a: i64, b: i64, how: Compare) -> bool {
    match how {
        Compare::Equal => a == b,
        Compare::NotEqual => a != b,
        Compare::Greater => a > b,
        Compare::Less => a < b,
        Compare::AtLeast => a >= b,
        Compare::AtMost => a <= b,
    }
}
